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

/// What a .NET program is made of: its libraries, built-in files and windows.
/// REA only reads the program's own lists for this.
pub fn managed(path: &Path, config: &Config) -> ToolReport {
    const TOOL: &str = "rea_managed";
    let ask = |command: &str| {
        let args = args(&[&command, &path, &"--detail", &"complete"]);
        call(TOOL, config, true, &args, |_| String::new())
    };
    let (mut report, members) = std::thread::scope(|scope| {
        let members = scope.spawn(|| ask("inspect-managed-members"));
        let first = ask("inspect-managed-artifact");
        (first, members.join().ok())
    });
    let Some(data) = report.data.take_if(|_| report.status == Status::Ok) else {
        return report;
    };
    let empty = Vec::new();
    let texts = |list: &Value, key: &str| -> Vec<Value> {
        let list = list.as_array().unwrap_or(&empty);
        list.iter().map(|x| x[key].clone()).collect()
    };
    let result = &data["normalized_result"];
    let references: Vec<Value> = result["references"]
        .as_array()
        .unwrap_or(&empty)
        .iter()
        .map(|r| json!({ "name": r["name"], "version": r["version"] }))
        .collect();
    let types = members
        .filter(|m| m.status == Status::Ok)
        .and_then(|m| m.data)
        .map_or_else(Vec::new, |d| {
            texts(&d["normalized_result"]["types"], "full_name")
        });
    // Names of windows and pages say what people can open.
    const SCREENS: [&str; 7] = [
        "Window",
        "Form",
        "Page",
        "Dialog",
        "View",
        "Screen",
        "UserControl",
    ];
    let screens: Vec<&Value> = types
        .iter()
        .filter(|t| {
            let name = t.as_str().unwrap_or_default();
            SCREENS.iter().any(|s| name.ends_with(s)) && !name.contains('<')
        })
        .take(200)
        .collect();
    report.message = format!(
        "REA found {}, {} and {} in this .NET program.",
        plural(references.len(), "library"),
        plural(screens.len(), "window or page"),
        plural(types.len(), "type"),
    );
    report.data = Some(json!({
        "framework": result["target_frameworks"][0],
        "references": references,
        "resources": texts(&result["resources"], "name"),
        "screens": screens,
        "types": types.len(),
    }));
    report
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
    with_input(
        "rea_compare",
        "compare-artifacts",
        &input,
        &[],
        config,
        |_| "REA compared the two.".to_owned(),
    )
}

/// `input` is REA's own workflow JSON for this command. `bundle` holds an
/// earlier answer that the input points to.
pub fn trace_application_feature(
    input: &Value,
    bundle: Option<&Path>,
    config: &Config,
) -> ToolReport {
    let extra = bundle.map_or_else(Vec::new, |b| args(&[&"--evidence-bundle", &b]));
    with_input(
        "rea_trace",
        "trace-application-feature",
        input,
        &extra,
        config,
        |_| "REA traced the feature.".to_owned(),
    )
}

/// Reads all web code of an app and saves what REA learned in `bundle`.
fn analyze_web_app(app: &Path, bundle: &Path, config: &Config) -> ToolReport {
    let app = absolute(app);
    let format = if app.is_dir() { "directory" } else { "asar" };
    let args = args(&[
        &"analyze-javascript-application",
        &app,
        &"--artifact-format",
        &format,
        // Signing after packing changes files, which is normal. Nothing runs.
        &"--integrity-policy",
        &"record-and-continue",
        &"--semantic-analysis",
        &"structure-only",
        &"--detail",
        &"summary",
        &"--evidence_output",
        &bundle,
    ]);
    call("rea_trace", config, true, &args, |_| {
        "REA read the app's code.".to_owned()
    })
}

/// Looks for words in the names an app's web code gives its messages, modules
/// and functions.
pub fn find_feature(app: &Path, words: &[String], cache: &Path, config: &Config) -> ToolReport {
    let bundle = cache.join("rea-app.json");
    let id_file = cache.join("rea-app.id");
    let known = std::fs::read_to_string(&id_file)
        .ok()
        .filter(|_| bundle.is_file());
    let id = match known {
        Some(id) => id,
        None => {
            // REA never overwrites, so a half-written file must go first.
            let _ = std::fs::remove_file(&bundle);
            let report = analyze_web_app(app, &bundle, config);
            if report.status != Status::Ok {
                return report;
            }
            let id = report
                .data
                .as_ref()
                .and_then(|d| d["summary"]["normalized_result"]["parent_evidence_id"].as_str());
            let Some(id) = id else {
                return ToolReport::new(
                    "rea_trace",
                    Status::Failed,
                    "REA's answer has a new layout that Basira doesn't know yet.",
                );
            };
            let _ = std::fs::write(&id_file, id);
            id.to_owned()
        }
    };
    const KINDS: [&str; 4] = ["channel", "module", "api", "route"];
    let questions: Vec<Value> = words
        .iter()
        .flat_map(|word| {
            KINDS.map(|kind| {
                json!({
                    "seed": { "kind": kind, "value": word, "match": "contains" },
                    "application": { "kind": "retained-evidence", "evidence_id": id },
                })
            })
        })
        .collect();
    let mut answers = Vec::new();
    // Each question starts a Node process, so only four at a time.
    for group in questions.chunks(4) {
        std::thread::scope(|scope| {
            let running: Vec<_> = group
                .iter()
                .map(|q| scope.spawn(|| trace_application_feature(q, Some(&bundle), config)))
                .collect();
            answers.extend(running.into_iter().filter_map(|t| t.join().ok()));
        });
    }
    let Some(good) = answers.iter().position(|a| a.status == Status::Ok) else {
        return answers.into_iter().next().unwrap_or_else(|| {
            ToolReport::new("rea_trace", Status::Failed, "There is no word to look for.")
        });
    };
    // REA also follows connections, and large libraries bring many of those.
    let has_word = |name: &Value| {
        let name = name.as_str().unwrap_or_default().to_lowercase();
        words.iter().any(|w| name.contains(&w.to_lowercase()))
    };
    let mut places: Vec<Value> = Vec::new();
    for answer in &answers {
        let data = answer.data.as_ref();
        let nodes = data.and_then(|d| d["normalized_result"]["graph"]["nodes"].as_array());
        for node in nodes.into_iter().flatten() {
            let seen = &node["observations"][0];
            let at = &seen["evidence"]["location"]["value"];
            let place = json!({
                "kind": node["kind"],
                "name": seen["label"],
                "place": at["source"],
                "line": at["start"]["line"],
                "direct": has_word(&seen["label"]),
            });
            if !places.contains(&place) {
                places.push(place);
            }
        }
    }
    places.sort_by_key(|p| p["direct"] != true);
    let direct = places.iter().filter(|p| p["direct"] == true).count();
    let message = match direct {
        0 => {
            "REA found nothing with these words. The feature can still be there under another name."
                .to_owned()
        }
        n => format!("REA found {} with these words.", plural(n, "place")),
    };
    let mut report = answers.swap_remove(good);
    report.message = message;
    report.data = Some(json!({ "words": words, "places": places }));
    report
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
    extra: &[OsString],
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
        Ok((_folder, path)) => {
            let mut args = args(&[&command, &path]);
            args.extend_from_slice(extra);
            call(tool, config, true, &args, summarize)
        }
        Err(error) => ToolReport::new(
            tool,
            Status::Failed,
            format!("Could not write REA's input file: {error}"),
        ),
    }
}
