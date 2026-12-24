//! Outside tools. Each one is optional, and one failing never fails the report.

// These errors are finished reports, made at most a few times per scan.
#![allow(clippy::result_large_err)]

pub mod kuna;
pub mod rea;
pub mod runner;
pub mod scanners;

#[cfg(all(test, windows))]
mod tests;

use crate::config::Config;
use crate::report::{Format, Report};
use runner::{End, Output, Run};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    Ok,
    NotInstalled,
    Timeout,
    Failed,
    /// Left out on purpose. `message` says why.
    Skipped,
}

/// What one tool answered.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ToolReport {
    /// `die`, `capa`, `floss`, `rea`, `rea_analyze`, `kuna` and so on.
    pub tool: String,
    pub status: Status,
    /// The program that ran.
    pub program: Option<PathBuf>,
    pub version: Option<String>,
    /// One plain sentence: a short summary, or what went wrong.
    pub message: String,
    pub data: Option<Value>,
    /// The end of the tool's own error output.
    pub stderr_tail: String,
    pub elapsed_ms: u64,
}

impl ToolReport {
    pub(crate) fn new(tool: &str, status: Status, message: impl Into<String>) -> Self {
        Self {
            tool: tool.to_owned(),
            status,
            program: None,
            version: None,
            message: message.into(),
            data: None,
            stderr_tail: String::new(),
            elapsed_ms: 0,
        }
    }
}

pub use scanners::unpack;

/// On larger files capa gave no answer within 5 minutes (see `bench`).
const CAPA_LIMIT: u64 = 10 * 1024 * 1024;

/// capa-x took 5.4 GB of memory for a program of 30 MB (see `bench`).
const CAPA_NEVER: u64 = 25 * 1024 * 1024;

/// Runs every tool that suits this file, at the same time. `on_done` is called
/// as each one finishes. Tools that don't read this kind of file are left out.
pub fn run_all(
    path: &Path,
    report: &Report,
    config: &Config,
    deep: bool,
    on_done: &(dyn Fn(&ToolReport) + Sync),
) -> Vec<ToolReport> {
    let path = &absolute(path);
    let format = report.identity.format;
    let is_pe = format.is_pe();
    let is_program = format.is_program();
    let entry = report
        .structure
        .as_ref()
        .map(|s| s.image_base.unwrap_or(0).wrapping_add(s.entry_point));

    type Job<'a> = Box<dyn Fn() -> ToolReport + Send + Sync + 'a>;
    let mut jobs: Vec<Job> = vec![Box::new(|| scanners::die(path, config))];
    if is_pe || format == Format::Elf {
        jobs.push(Box::new(|| {
            if !deep && report.file.size > CAPA_LIMIT {
                let why = "Left out, because capa needs many minutes and a lot of memory for a file this large. A deep scan asks it.";
                return ToolReport::new("capa", Status::Skipped, why);
            }
            if report.file.size > CAPA_NEVER {
                let why = "Left out, because capa needs more memory than most computers have for a file this large.";
                return ToolReport::new("capa", Status::Skipped, why);
            }
            scanners::capa(path, config, deep)
        }));
    }
    // REA can't read these either.
    if !matches!(format, Format::Text | Format::Script | Format::Msi) {
        jobs.push(Box::new(|| rea::inspect_artifact(path, config)));
    }
    // 7-Zip can't look into Inno Setup.
    if matches!(report.identity.installer.as_deref(), Some("NSIS" | "MSI")) {
        jobs.push(Box::new(|| scanners::seven_zip(path, config)));
    }
    if deep && is_program {
        jobs.push(Box::new(|| rea::analyze(path, config)));
    }
    if deep && report.identity.is_dotnet {
        jobs.push(Box::new(|| rea::managed(path, config)));
    }
    if deep && is_pe {
        jobs.push(Box::new(|| scanners::floss(path, config)));
        jobs.push(Box::new(move || {
            kuna::look(path, entry, report.file.size, config)
        }));
    }
    std::thread::scope(|scope| {
        let running: Vec<_> = jobs
            .iter()
            .map(|job| {
                scope.spawn(move || {
                    let started = Instant::now();
                    let mut result = job();
                    result.elapsed_ms = started.elapsed().as_millis() as u64;
                    on_done(&result);
                    result
                })
            })
            .collect();
        running
            .into_iter()
            .map(|thread| {
                thread.join().unwrap_or_else(|_| {
                    ToolReport::new("unknown", Status::Failed, "Basira's own adapter crashed.")
                })
            })
            .collect()
    })
}

/// Which tools are installed, without scanning anything.
pub fn status(config: &Config) -> Vec<ToolReport> {
    std::thread::scope(|scope| {
        let jobs = [
            scope.spawn(|| scanners::die_status(config)),
            scope.spawn(|| scanners::capa_status(config)),
            scope.spawn(|| scanners::floss_status(config)),
            scope.spawn(|| rea::status(config)),
            scope.spawn(|| kuna::status(config)),
        ];
        jobs.into_iter().filter_map(|job| job.join().ok()).collect()
    })
}

fn absolute(path: &Path) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| path.to_owned())
}

/// Finds a program: the settings file, then PATH, then `C:\Tools` and the
/// folders directly inside it.
fn find(
    tool: &str,
    configured: Option<&PathBuf>,
    names: &[&str],
    config: &Config,
) -> Result<PathBuf, ToolReport> {
    if let Some(path) = configured {
        return if path.is_file() {
            Ok(path.clone())
        } else {
            Err(ToolReport::new(
                tool,
                Status::NotInstalled,
                format!(
                    "The settings file points to {}, but there is no such file.",
                    path.display()
                ),
            ))
        };
    }
    let look_in = |dir: &Path| {
        names
            .iter()
            .map(|name| dir.join(name))
            .find(|p| p.is_file())
    };
    // Relative PATH entries would let a program next to the sample run.
    if let Some(found) = config
        .search
        .path
        .iter()
        .filter(|dir| dir.is_absolute())
        .find_map(|dir| look_in(dir))
    {
        return Ok(found);
    }
    let root = &config.search.tools_root;
    let mut folders: Vec<PathBuf> = std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    look_in(root)
        .or_else(|| folders.iter().find_map(|dir| look_in(dir)))
        .ok_or_else(|| {
            ToolReport::new(
                tool,
                Status::NotInstalled,
                "Not installed. Basira's own results don't need it.",
            )
        })
}

/// Runs a tool and turns timeouts and start errors into a finished report.
fn execute(tool: &str, request: &Run) -> Result<Output, ToolReport> {
    let fail = |status, message: String, stderr_tail| {
        let mut report = ToolReport::new(tool, status, message);
        report.program = Some(request.program.clone());
        report.stderr_tail = stderr_tail;
        report
    };
    match runner::run(request) {
        Err(error) => Err(fail(
            Status::Failed,
            format!("Windows could not start it: {error}"),
            String::new(),
        )),
        Ok(output) => match output.end {
            End::Exited(_) => Ok(output),
            End::TimedOut => Err(fail(
                Status::Timeout,
                format!(
                    "Stopped after {} seconds without an answer.",
                    request.timeout.as_secs()
                ),
                output.stderr_tail,
            )),
            End::TooMuchOutput => Err(fail(
                Status::Failed,
                "Stopped because it printed too much output.".into(),
                output.stderr_tail,
            )),
        },
    }
}

fn json(output: &Output) -> Option<Value> {
    let text = output.text();
    serde_json::from_str(text.trim_start_matches('\u{feff}').trim()).ok()
}

/// A report for a tool that ran: `Ok` text and data, or a failure sentence.
fn finish(
    tool: &str,
    request: &Run,
    version: Option<String>,
    output: Output,
    answer: Result<(String, Value), String>,
) -> ToolReport {
    let (status, message, data) = match answer {
        Ok((message, data)) => (Status::Ok, message, Some(data)),
        Err(message) => (Status::Failed, message, None),
    };
    ToolReport {
        tool: tool.to_owned(),
        status,
        program: Some(request.program.clone()),
        version,
        message,
        data,
        stderr_tail: output.stderr_tail,
        elapsed_ms: 0,
    }
}

fn plural(count: usize, word: &str) -> String {
    match (count, word.strip_suffix('y')) {
        (1, _) => format!("1 {word}"),
        (_, Some(stem)) => format!("{count} {stem}ies"),
        _ => format!("{count} {word}s"),
    }
}
