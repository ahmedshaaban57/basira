//! Detect It Easy, capa (or capa-rs) and FLOSS.

use super::runner::{End, Run};
use super::{Status, ToolReport, execute, find, finish, json, plural};
use crate::config::Config;
use regex::Regex;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

// Detect It Easy

fn find_die(config: &Config) -> Result<PathBuf, ToolReport> {
    find(
        "die",
        config.tools.diec_path.as_ref(),
        &["diec.exe", "diec.cmd"],
        config,
    )
}

pub fn die(path: &Path, config: &Config) -> ToolReport {
    let program = match find_die(config) {
        Ok(program) => program,
        Err(report) => return report,
    };
    let version = file_version(&program);
    let request = Run::new(program, config.timeout(false)).arg("-j").arg(path);
    let output = match execute("die", &request) {
        Ok(output) => output,
        Err(report) => return ToolReport { version, ..report },
    };
    let answer = json(&output)
        .and_then(|value| die_items(&value))
        .map(|items| {
            let message = match items.as_slice() {
                [] => "Found nothing it knows.".to_owned(),
                items => items
                    .iter()
                    .filter_map(|item| item["text"].as_str())
                    .take(4)
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            (message, json!({ "items": items }))
        })
        .ok_or_else(|| "Detect It Easy did not return a readable answer.".to_owned());
    finish("die", &request, version, output, answer)
}

fn die_items(value: &Value) -> Option<Vec<Value>> {
    let mut items = Vec::new();
    for part in value["detects"].as_array()? {
        for found in part["values"].as_array().into_iter().flatten() {
            let kind = found["type"].as_str().unwrap_or_default();
            items.push(json!({
                "kind": kind.trim_start_matches('~'),
                "name": found["name"],
                "version": found["version"],
                "info": found["info"],
                "text": found["string"],
                // Detect It Easy marks its guesses with `~`.
                "guess": kind.starts_with('~'),
                "file_type": part["filetype"],
            }));
        }
    }
    Some(items)
}

pub fn die_status(config: &Config) -> ToolReport {
    installed("die", find_die(config), file_version)
}

/// Detect It Easy prints no version without a window, so read it from the file.
fn file_version(program: &Path) -> Option<String> {
    let data = std::fs::read(program).ok()?;
    let structure = crate::structure::parse(&data)?;
    structure.version_info.get("FileVersion").cloned()
}

fn installed(
    tool: &str,
    found: Result<PathBuf, ToolReport>,
    version: impl Fn(&Path) -> Option<String>,
) -> ToolReport {
    match found {
        Err(report) => report,
        Ok(program) => {
            let mut report = ToolReport::new(tool, Status::Ok, "Installed.");
            report.version = version(&program);
            report.program = Some(program);
            report
        }
    }
}

// 7-Zip

/// Most names to keep from one setup file.
const MAX_NAMES: usize = 5000;

fn find_seven_zip(config: &Config) -> Result<PathBuf, ToolReport> {
    find("7zip", None, &["7z.exe", "7z.cmd"], config).or_else(|missing| {
        // 7-Zip doesn't add itself to PATH.
        let folder = config.search.programs.as_ref();
        let usual = folder.map(|p| p.join(r"7-Zip\7z.exe"));
        usual.filter(|p| p.is_file()).ok_or(missing)
    })
}

/// Lists the files inside a setup file. Nothing is unpacked or run.
pub fn seven_zip(path: &Path, config: &Config) -> ToolReport {
    const TOOL: &str = "7zip";
    let program = match find_seven_zip(config) {
        Ok(program) => program,
        Err(report) => return report,
    };
    let version = file_version(&program);
    let request = Run::new(program, config.timeout(false))
        .arg("l")
        .arg("-slt")
        .arg("-sccUTF-8")
        .arg(path);
    let output = match execute(TOOL, &request) {
        Ok(output) => output,
        Err(report) => return ToolReport { version, ..report },
    };
    let answer = packed_files(&output.text())
        .ok_or_else(|| "7-Zip could not list what is inside.".to_owned());
    finish(TOOL, &request, version, output, answer)
}

/// Unpacks a package into a folder, unless its files need more than `most` bytes.
///
/// `raw` keeps 7-Zip from going straight to the largest archive inside an MSI file.
pub fn unpack(
    path: &Path,
    into: &Path,
    most: u64,
    raw: bool,
    config: &Config,
) -> Result<(), String> {
    const TOOL: &str = "7zip";
    let program = find_seven_zip(config).map_err(|_| {
        "this kind of package needs 7-Zip, which isn't on this computer.".to_owned()
    })?;
    let ask = |order: &str| {
        let run = Run::new(program.clone(), config.timeout(true)).arg(order);
        if raw { run.arg("-tCompound") } else { run }
    };
    let list = ask("l").arg("-slt").arg("-sccUTF-8").arg("-p").arg(path);
    let list = execute(TOOL, &list).map_err(|report| report.message)?;
    let size: u64 = list
        .text()
        .lines()
        .filter_map(|l| l.trim_end().strip_prefix("Size = ")?.parse::<u64>().ok())
        .sum();
    if size > most {
        return Err("it needs more room than Basira allows.".into());
    }
    let mut to = std::ffi::OsString::from("-o");
    to.push(into);
    // An empty password, so that 7-Zip doesn't wait for one.
    let run = ask("x").arg("-y").arg("-bd").arg("-p").arg(to).arg(path);
    match execute(TOOL, &run).map_err(|report| report.message)?.end {
        // 1 means that a few files could not be unpacked.
        End::Exited(Some(0..=2)) => Ok(()),
        End::Exited(_) => Err("7-Zip could not open it.".into()),
        _ => Err("7-Zip took too long.".into()),
    }
}

fn packed_files(text: &str) -> Option<(String, Value)> {
    let (head, list) = text.split_once("\n----------")?;
    // For an unknown kind of setup file it only lists the program's own parts.
    if head.lines().any(|l| l.trim() == "Type = PE") {
        return None;
    }
    let names: Vec<String> = list
        .lines()
        .filter_map(|l| l.trim_end().strip_prefix("Path = "))
        .map(|p| p.replace('\\', "/"))
        .collect();
    let message = format!(
        "{} inside. Nothing was unpacked.",
        plural(names.len(), "file")
    );
    let kept = &names[..names.len().min(MAX_NAMES)];
    (!names.is_empty()).then(|| (message, json!({ "total": names.len(), "files": kept })))
}

// capa

/// capa itself, or capa-x: the same rules and the same answers in a faster program.
fn find_capa(config: &Config) -> Result<PathBuf, ToolReport> {
    find(
        "capa",
        config.tools.capa_path.as_ref(),
        &["capa-x.exe", "capa-x.cmd", "capa.exe", "capa.cmd"],
        config,
    )
}

/// capa and FLOSS are Python programs. Without this, Windows' own code page
/// would garble file names and strings that aren't English.
fn python(run: Run) -> Run {
    run.env("PYTHONUTF8", "1")
}

/// Uses capa-rs when the settings file names it, else capa.
pub fn capa(path: &Path, config: &Config, deep: bool) -> ToolReport {
    if config.tools.capa_rs_path.is_some() {
        return capa_rs(path, config, deep);
    }
    let program = match find_capa(config) {
        Ok(program) => program,
        Err(report) => return report,
    };
    let mut request = python(Run::new(program.clone(), config.timeout(deep)))
        .arg("-j")
        .arg("-q");
    let is_capa_x = program
        .file_stem()
        .is_some_and(|n| n.eq_ignore_ascii_case("capa-x"));
    // By itself capa-x prefers any folder named `rules` in the place where
    // Basira was started, over the rules that came with it.
    let its_own = program.with_file_name("rules");
    let its_own = (is_capa_x && its_own.is_dir()).then_some(its_own);
    if let Some(rules) = config.tools.capa_rules.as_ref().or(its_own.as_ref()) {
        request = request.arg("-r").arg(rules);
    }
    // A capa installed with pip has no library signatures and stops without
    // them. An empty folder lets it go on, without naming library functions.
    let no_signatures = tempfile::tempdir();
    let from_pip = program
        .parent()
        .is_some_and(|dir| dir.join("python.exe").is_file());
    let mut without_signatures = false;
    if let Some(signatures) = &config.tools.capa_signatures {
        request = request.arg("-s").arg(signatures);
    } else if let (true, Ok(empty)) = (from_pip, &no_signatures) {
        request = request.arg("-s").arg(empty.path());
        without_signatures = true;
    }
    let request = request.arg(path);
    let output = match execute("capa", &request) {
        Ok(output) => output,
        Err(report) => return report,
    };
    let value = json(&output);
    let version = value
        .as_ref()
        .and_then(|v| v["meta"]["version"].as_str())
        .map(str::to_owned);
    let answer = match value.as_ref().and_then(capa_capabilities) {
        Some(found) => {
            let mut message = summary(&found);
            if without_signatures {
                message.push_str(
                    " It ran without its library signatures, so some of this may come from standard library code.",
                );
            }
            Ok((
                message,
                json!({
                    "engine": if is_capa_x { "capa-x" } else { "capa" },
                    "library_signatures": !without_signatures,
                    "capabilities": found,
                }),
            ))
        }
        None => Err(capa_problem(output.end).to_owned()),
    };
    finish("capa", &request, version, output, answer)
}

fn summary(capabilities: &[Value]) -> String {
    let techniques: std::collections::BTreeSet<&str> = capabilities
        .iter()
        .flat_map(|c| c["attack"].as_array().into_iter().flatten())
        .filter_map(|a| a["id"].as_str())
        .collect();
    format!(
        "Found {} and {}.",
        plural(capabilities.len(), "capability"),
        plural(techniques.len(), "ATT&CK technique"),
    )
}

/// capa's own exit codes, from its `main.py`.
fn capa_problem(end: End) -> &'static str {
    match end {
        End::Exited(Some(10)) => {
            "capa has no rules. Set capa_rules in the settings file to a capa-rules folder."
        }
        End::Exited(Some(12)) => "capa could not read its rules folder.",
        End::Exited(Some(13)) => "capa says the file is damaged.",
        End::Exited(Some(14)) => {
            "capa can't see inside this file. It may be packed, an installer, or a script turned into a program."
        }
        End::Exited(Some(15)) => "capa could not read its library signatures.",
        End::Exited(Some(16..=18)) => "capa doesn't read this kind of file.",
        _ => "capa did not return a readable answer.",
    }
}

fn capa_capabilities(value: &Value) -> Option<Vec<Value>> {
    let ids = |list: &Value, fields: [&str; 3]| -> Vec<Value> {
        list.as_array()
            .into_iter()
            .flatten()
            .map(|entry| {
                let name: Vec<&str> = fields[1..]
                    .iter()
                    .filter_map(|f| entry[f].as_str())
                    .filter(|s| !s.is_empty())
                    .collect();
                json!({ "id": entry["id"], "group": entry[fields[0]], "name": name.join(": ") })
            })
            .collect()
    };
    let mut found: Vec<Value> = value["rules"]
        .as_object()?
        .iter()
        .filter(|(_, rule)| {
            // Building blocks for other rules, not findings.
            rule["meta"]["lib"] != true && rule["meta"]["is_subscope_rule"] != true
        })
        .map(|(name, rule)| {
            let meta = &rule["meta"];
            json!({
                "name": name,
                "namespace": meta["namespace"],
                "attack": ids(&meta["attack"], ["tactic", "technique", "subtechnique"]),
                "mbc": ids(&meta["mbc"], ["objective", "behavior", "method"]),
                "places": rule["matches"].as_array().map_or(0, Vec::len),
            })
        })
        .collect();
    found.sort_by(|a, b| a["name"].as_str().cmp(&b["name"].as_str()));
    Some(found)
}

fn capa_rs(path: &Path, config: &Config, deep: bool) -> ToolReport {
    let program = match find("capa", config.tools.capa_rs_path.as_ref(), &[], config) {
        Ok(program) => program,
        Err(report) => return report,
    };
    let Some(rules) = &config.tools.capa_rules else {
        return ToolReport::new(
            "capa",
            Status::Failed,
            "capa-rs needs rules. Set capa_rules in the settings file.",
        );
    };
    let folder = match tempfile::tempdir() {
        Ok(folder) => folder,
        Err(error) => {
            return ToolReport::new(
                "capa",
                Status::Failed,
                format!("Could not create a temporary folder: {error}"),
            );
        }
    };
    let answer_file = folder.path().join("capa.json");
    let mut request = Run::new(program, config.timeout(deep))
        .arg("--rules-path")
        .arg(rules)
        .arg("--output")
        .arg(&answer_file);
    if let Some(signatures) = &config.tools.capa_signatures {
        request = request.arg("--signatures").arg(signatures);
    }
    let request = request.arg(path);
    let output = match execute("capa", &request) {
        Ok(output) => output,
        Err(report) => return report,
    };
    let answer = std::fs::read(&answer_file)
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| capa_rs_capabilities(&value))
        .ok_or_else(|| "capa-rs did not return a readable answer.".to_owned())
        .map(|(names, attack, mbc)| {
            (
                format!(
                    "Found {} and {}.",
                    plural(names.len(), "capability"),
                    plural(attack.len(), "ATT&CK technique")
                ),
                json!({
                    "engine": "capa-rs",
                    "library_signatures": config.tools.capa_signatures.is_some(),
                    "capabilities": names,
                    "attack": attack,
                    "mbc": mbc,
                }),
            )
        });
    finish("capa", &request, None, output, answer)
}

static ATTACK_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\bT\d{4}(\.\d{3})?\b").expect("valid pattern"));
static MBC_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[BCEF]\d{4}(\.\w?\d{2,3})?\b").expect("valid pattern"));

/// capa-rs lists techniques for the whole file, not for each capability.
fn capa_rs_capabilities(value: &Value) -> Option<(Vec<Value>, Vec<Value>, Vec<Value>)> {
    let names = value["capability_namespaces"]
        .as_object()?
        .iter()
        .map(|(name, namespace)| json!({ "name": name, "namespace": namespace }))
        .collect();
    let list = |groups: &Value, pattern: &Regex| -> Vec<Value> {
        groups
            .as_object()
            .into_iter()
            .flatten()
            .flat_map(|(group, texts)| {
                texts
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(move |text| {
                        let id = pattern.find(text).map(|m| m.as_str());
                        json!({ "id": id, "group": group, "name": text })
                    })
            })
            .collect()
    };
    Some((
        names,
        list(&value["attacks"], &ATTACK_ID),
        list(&value["mbc"], &MBC_ID),
    ))
}

pub fn capa_status(config: &Config) -> ToolReport {
    if let Some(path) = &config.tools.capa_rs_path {
        return installed("capa", find("capa", Some(path), &[], config), |_| None);
    }
    let mut report = installed("capa", find_capa(config), |program| {
        let request = python(Run::new(program, config.timeout(false))).arg("--version");
        let text = execute("capa", &request).ok()?.text();
        let text = text.trim();
        let version = text
            .strip_prefix("capa ")
            .or(text.starts_with("capa-x ").then_some(text));
        Some(version?.to_owned())
    });
    let from_pip = report
        .program
        .as_ref()
        .and_then(|p| p.parent())
        .is_some_and(|dir| dir.join("python.exe").is_file());
    if from_pip && config.tools.capa_rules.is_none() {
        report.message = "Installed, but it needs capa_rules in the settings file.".into();
    }
    report
}

// FLOSS

fn find_floss(config: &Config) -> Result<PathBuf, ToolReport> {
    find(
        "floss",
        config.tools.floss_path.as_ref(),
        &["floss.exe", "floss.cmd"],
        config,
    )
}

pub fn floss(path: &Path, config: &Config) -> ToolReport {
    let program = match find_floss(config) {
        Ok(program) => program,
        Err(report) => return report,
    };
    // `-j` and `-q` are spelled the same in FLOSS 3 and 4. The options that pick
    // string types are not, so plain strings are dropped below instead.
    let request = python(Run::new(program, config.timeout(true)))
        .arg("-j")
        .arg("-q")
        .arg("--")
        .arg(path);
    let output = match execute("floss", &request) {
        Ok(output) => output,
        Err(report) => return report,
    };
    let value = json(&output);
    let version = value
        .as_ref()
        .and_then(|v| v["metadata"]["version"].as_str())
        .map(str::to_owned);
    let answer = value
        .filter(|v| v["strings"].is_object())
        .map(|mut value| {
            let mut total = 0;
            let mut kept = serde_json::Map::new();
            for kind in ["stack_strings", "tight_strings", "decoded_strings"] {
                let list = value["strings"][kind].take();
                total += list.as_array().map_or(0, Vec::len);
                kept.insert(kind.to_owned(), list);
            }
            (
                format!("Found {}.", plural(total, "hidden string")),
                Value::Object(kept),
            )
        })
        .ok_or_else(|| "FLOSS did not return a readable answer.".to_owned());
    finish("floss", &request, version, output, answer)
}

pub fn floss_status(config: &Config) -> ToolReport {
    installed("floss", find_floss(config), |_| None)
}
