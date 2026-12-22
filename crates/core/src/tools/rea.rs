//! REA (Reverse Engineer Anything) by morluto, through its command line.
//! Basira never updates REA and only accepts the npm package `rea-agents`.

use super::runner::{End, Output, Run};
use super::{Status, ToolReport, absolute, execute, find, finish, json, plural};
use crate::config::Config;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The oldest REA these adapters were tried with.
const OLDEST: [u64; 3] = [7, 1, 0];
const UPDATE: &str = "Update REA with: npm.cmd update -g rea-agents";
const BLOCKED: &str =
    "Windows blocked REA's native add-on (Smart App Control). Basira's own results still work.";
const TOO_BIG: &str = "REA's reader has a fixed size limit for this file";

struct Rea {
    program: PathBuf,
    version: String,
}

impl Rea {
    fn find(tool: &str, config: &Config) -> Result<Self, ToolReport> {
        let program = find(tool, config.tools.rea_path.as_ref(), &["rea.cmd"], config).map_err(
            |mut report| {
                if config.tools.rea_path.is_none() {
                    report.message =
                        "Not installed. For deep analysis: npm.cmd i -g rea-agents".to_owned();
                }
                report
            },
        )?;
        let program = absolute(&program);
        match genuine_version(&program) {
            Some(version) => Ok(Self { program, version }),
            None => {
                let mut report = ToolReport::new(
                    tool,
                    Status::Failed,
                    "This rea.cmd isn't from the npm package rea-agents, so Basira didn't run it.",
                );
                report.program = Some(program);
                Err(report)
            }
        }
    }

    fn is_old(&self) -> bool {
        let mut parts = self
            .version
            .split(['.', '-'])
            .map(|p| p.parse::<u64>().unwrap_or(0));
        let version = [(); 3].map(|()| parts.next().unwrap_or(0));
        version < OLDEST
    }

    fn request(&self, config: &Config, timeout: Duration) -> std::io::Result<Run> {
        let temp = config
            .tools
            .rea_temp
            .as_ref()
            .unwrap_or(&config.search.temp);
        std::fs::create_dir_all(temp)?;
        Ok(Run::new(&self.program, timeout)
            .env("TEMP", temp)
            .env("TMP", temp))
    }
}

/// `rea.cmd` made by npm sits next to `node_modules\rea-agents`.
fn genuine_version(program: &Path) -> Option<String> {
    let script = std::fs::read_to_string(program).ok()?;
    if !script.contains(r"node_modules\rea-agents\") {
        return None;
    }
    let package = program
        .parent()?
        .join("node_modules")
        .join("rea-agents")
        .join("package.json");
    let package: Value = serde_json::from_slice(&std::fs::read(package).ok()?).ok()?;
    let repository = package["repository"]["url"]
        .as_str()
        .or(package["repository"].as_str())?;
    if package["name"] != "rea-agents" || !repository.contains("github.com/morluto/rea") {
        return None;
    }
    package["version"].as_str().map(str::to_owned)
}

fn call(
    tool: &str,
    config: &Config,
    deep: bool,
    args: &[OsString],
    summarize: impl Fn(&Value) -> String,
) -> ToolReport {
    let rea = match Rea::find(tool, config) {
        Ok(rea) => rea,
        Err(report) => return report,
    };
    let version = Some(rea.version.clone());
    let mut request = match rea.request(config, config.timeout(deep)) {
        Ok(request) => request,
        Err(error) => {
            return ToolReport {
                version,
                ..ToolReport::new(
                    tool,
                    Status::Failed,
                    format!("Could not create REA's temporary folder: {error}"),
                )
            };
        }
    };
    request.args = args.to_vec();
    // `--no-retain` keeps REA from saving large answers in its own cache.
    let request = request.arg("--json").arg("--no-retain");
    let output = match execute(tool, &request) {
        Ok(output) => output,
        Err(report) => return ToolReport { version, ..report },
    };
    let answer = match json(&output) {
        Some(value) if output.end == End::Exited(Some(0)) => {
            let mut message = summarize(&value);
            if rea.is_old() {
                message = format!("{message} {UPDATE}");
            }
            Ok((message, value))
        }
        value => {
            let mut message = problem(value.as_ref(), &output)
                .or_else(|| add_on_blocked(&rea, config).then(|| BLOCKED.to_owned()))
                .or_else(|| {
                    let value = value?;
                    let issue = &value["details"]["issues"][0]["message"];
                    Some(issue.as_str().or(value["message"].as_str())?.to_owned())
                })
                .unwrap_or_else(|| "REA did not return a readable answer.".to_owned());
            if rea.is_old() {
                message = format!("{message} {UPDATE}");
            }
            Err(message)
        }
    };
    let refusal = answer.is_err().then(|| json(&output)).flatten();
    let mut report = finish(tool, &request, version, output, answer);
    // REA explains its refusals in detail, so keep that answer too.
    report.data = report.data.or(refusal);
    report
}

/// Failures Basira can name without asking REA again.
fn problem(value: Option<&Value>, output: &Output) -> Option<String> {
    let blocked = |text: &str| {
        text.contains("refused to load the verified") || text.contains("Application Control policy")
    };
    if blocked(&output.text()) || blocked(&output.stderr_tail) {
        return Some(BLOCKED.to_owned());
    }
    let value = value?;
    let details = &value["details"];
    if value["code"] == "resource_constraint"
        && (details["boundary"] == "file-size" || details["resource"] == "file-size")
    {
        return Some(TOO_BIG.to_owned());
    }
    // A problem with the file, so REA's own health doesn't matter.
    if value["category"] == "unsupported_target" || value["code"] == "resource_constraint" {
        return Some(value["message"].as_str()?.to_owned());
    }
    None
}

/// Asks `rea doctor` whether Windows refused REA's native add-on.
fn add_on_blocked(rea: &Rea, config: &Config) -> bool {
    let Ok(request) = rea.request(config, config.timeout(false)) else {
        return false;
    };
    // `doctor` exits with 1 for any small complaint, so only the JSON counts.
    execute("rea", &request.arg("doctor").arg("--json"))
        .ok()
        .and_then(|output| json(&output))
        .is_some_and(|value| blocked_in(&value))
}

fn blocked_in(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            let refused = map.get("ok") == Some(&Value::Bool(false))
                && map
                    .get("detail")
                    .and_then(Value::as_str)
                    .is_some_and(|d| d.contains("refused to load the verified"));
            refused || map.values().any(blocked_in)
        }
        Value::Array(list) => list.iter().any(blocked_in),
        _ => false,
    }
}

pub fn status(config: &Config) -> ToolReport {
    let rea = match Rea::find("rea", config) {
        Ok(rea) => rea,
        Err(report) => return report,
    };
    let (status, message) = if add_on_blocked(&rea, config) {
        (Status::Failed, BLOCKED)
    } else if rea.is_old() {
        (Status::Ok, UPDATE)
    } else {
        (Status::Ok, "Installed.")
    };
    let mut report = ToolReport::new("rea", status, message);
    report.program = Some(rea.program);
    report.version = Some(rea.version);
    report
}

fn args(list: &[&dyn AsRef<std::ffi::OsStr>]) -> Vec<OsString> {
    list.iter().map(|a| a.as_ref().to_owned()).collect()
}

fn count(value: &Value) -> usize {
    value.as_array().map_or(0, Vec::len)
}

/// Quick look at one file. Data is REA's answer, unchanged.
pub fn inspect_artifact(path: &Path, config: &Config) -> ToolReport {
    let args = args(&[&"inspect-artifact", &path, &"--detail", &"complete"]);
    call("rea", config, false, &args, |value| {
        let result = &value["normalized_result"];
        format!(
            "REA reads this as {} and suggests {}.",
            result["subject"]["root_format"]
                .as_str()
                .unwrap_or("an unknown format"),
            plural(count(&result["next_probes"]), "next step"),
        )
    })
}

/// Full overview of a program, usually through Ghidra. Can take minutes.
/// REA refuses `--detail` here for native programs.
pub fn analyze(path: &Path, config: &Config) -> ToolReport {
    let args = args(&[&"analyze", &path]);
    call("rea_analyze", config, true, &args, |value| {
        let result = &value["normalized_result"];
        match (
            result["procedure_count"].as_u64(),
            result["string_count"].as_u64(),
        ) {
            (Some(functions), Some(strings)) => {
                format!("REA found {functions} functions and {strings} strings.")
            }
            _ => "REA finished its overview.".to_owned(),
        }
    })
}

/// Works out what an installed app is built with.
pub fn inspect_desktop_application(folder: &Path, config: &Config) -> ToolReport {
    let folder = absolute(folder);
    let args = args(&[
        &"inspect-desktop-application",
        &folder,
        &"--detail",
        &"complete",
    ]);
    call("rea_desktop", config, true, &args, |_| {
        "REA looked through the app's folder.".to_owned()
    })
}

pub fn compare_artifacts(left: &Path, right: &Path, config: &Config) -> ToolReport {
    let side = |path: &Path| json!({ "kind": "path", "path": absolute(path) });
    let input = json!({ "left": side(left), "right": side(right) });
    with_input("rea_compare", "compare-artifacts", &input, config, |_| {
        "REA compared the two.".to_owned()
    })
}

/// `input` is REA's own workflow JSON for this command.
pub fn trace_application_feature(input: &Value, config: &Config) -> ToolReport {
    with_input(
        "rea_trace",
        "trace-application-feature",
        input,
        config,
        |_| "REA traced the feature.".to_owned(),
    )
}

pub fn guided_workflows(config: &Config) -> ToolReport {
    let args = args(&[&"guided-workflows"]);
    call("rea_workflows", config, false, &args, |value| {
        format!(
            "REA offers {}.",
            plural(count(&value["workflows"]), "guided workflow")
        )
    })
}

/// REA takes this JSON as a file too, which avoids quoting it on a command line.
fn with_input(
    tool: &str,
    command: &str,
    input: &Value,
    config: &Config,
    summarize: impl Fn(&Value) -> String,
) -> ToolReport {
    let write = || -> std::io::Result<_> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("input.json");
        std::fs::write(&path, input.to_string())?;
        Ok((folder, path))
    };
    match write() {
        Ok((_folder, path)) => call(tool, config, true, &args(&[&command, &path]), summarize),
        Err(error) => ToolReport::new(
            tool,
            Status::Failed,
            format!("Could not write REA's input file: {error}"),
        ),
    }
}
