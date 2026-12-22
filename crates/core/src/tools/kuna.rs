//! Kuna, a Rust port of Ghidra's decompiler. It only runs when `kuna_path` is
//! set, because REA can't use Kuna on Windows yet (REA issue #15048).
//!
//! The flags come from Kuna's `docs/cli.md` and `docs/modes.md`.

use super::runner::{End, Run};
use super::{Status, ToolReport, execute, find, finish, json, plural};
use crate::config::Config;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Kuna's own default. It picks a preset from the file size, so both are recorded.
const MODE: &str = "auto";

fn find_kuna(config: &Config) -> Result<PathBuf, ToolReport> {
    match &config.tools.kuna_path {
        Some(path) => find("kuna", Some(path), &[], config),
        None => Err(ToolReport::new(
            "kuna",
            Status::NotInstalled,
            "Not set up. Basira uses Kuna only when kuna_path is in the settings file. REA can't use Kuna on Windows yet (REA issue #15048).",
        )),
    }
}

fn version(program: &Path) -> Option<String> {
    let request = Run::new(program, Duration::from_secs(15)).arg("--version");
    let text = execute("kuna", &request).ok()?.text();
    Some(text.trim().strip_prefix("kuna ")?.to_owned())
}

/// Lists the functions, then decompiles the one at `entry`.
pub fn look(path: &Path, entry: Option<u64>, size: u64, config: &Config) -> ToolReport {
    let program = match find_kuna(config) {
        Ok(program) => program,
        Err(report) => return report,
    };
    let version = version(&program);
    let request = Run::new(program, config.timeout(true))
        .arg("functions")
        .arg(path)
        .arg("--json")
        .arg("--mode")
        .arg(MODE);
    let output = match execute("kuna", &request) {
        Ok(output) => output,
        Err(report) => return ToolReport { version, ..report },
    };
    let functions = json(&output)
        .filter(|_| output.end == End::Exited(Some(0)))
        .and_then(|mut value| match value["functions"].take() {
            Value::Array(list) => Some(list),
            _ => None,
        });
    let answer = functions
        .map(|functions| {
            let entry = entry.map(|address| {
                let part = decompile(path, address, config);
                json!({
                    "address": format!("{address:#x}"),
                    "status": part.status,
                    "message": part.message,
                    "code": part.data.map(|mut data| data["code"].take()),
                })
            });
            let list: Vec<Value> = functions
                .iter()
                .map(|f| json!({ "name": f["name"], "address": f["address_hex"], "size": f["size"] }))
                .collect();
            (
                format!("Kuna found {}.", plural(list.len(), "function")),
                json!({ "mode": MODE, "file_size": size, "functions": list, "entry_point": entry }),
            )
        })
        .ok_or_else(|| "Kuna did not return a readable answer.".to_owned());
    finish("kuna", &request, version, output, answer)
}

/// Turns the function at one address into readable C-like code.
pub fn decompile(path: &Path, address: u64, config: &Config) -> ToolReport {
    let program = match find_kuna(config) {
        Ok(program) => program,
        Err(report) => return report,
    };
    let request = Run::new(program, config.timeout(true))
        .arg("decompile")
        .arg(path)
        .arg(format!("{address:#x}"))
        .arg("--addr")
        .arg("--mode")
        .arg(MODE);
    let output = match execute("kuna", &request) {
        Ok(output) => output,
        Err(report) => return report,
    };
    let code = output.text();
    let answer = if output.end == End::Exited(Some(0)) && !code.trim().is_empty() {
        Ok((
            "Kuna decompiled the function.".to_owned(),
            json!({ "mode": MODE, "address": format!("{address:#x}"), "code": code }),
        ))
    } else {
        Err("Kuna could not decompile this address.".to_owned())
    };
    finish("kuna", &request, None, output, answer)
}

pub fn status(config: &Config) -> ToolReport {
    let program = match find_kuna(config) {
        Ok(program) => program,
        Err(report) => return report,
    };
    let version = version(&program);
    let mut report = match version {
        Some(_) => ToolReport::new("kuna", Status::Ok, "Installed."),
        None => ToolReport::new(
            "kuna",
            Status::Failed,
            "The program at kuna_path didn't say it is Kuna.",
        ),
    };
    report.program = Some(program);
    report.version = version;
    report
}
