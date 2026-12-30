//! Fake tools: small `.cmd` files that print prepared text. No real tool runs.

use super::*;
use crate::config::{Search, Timeouts};
use crate::testfiles::Pe;
use crate::{Options, analyze_bytes};
use std::fs;
use tempfile::TempDir;

struct Lab {
    dir: TempDir,
    config: Config,
}

impl Lab {
    fn new() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let config = Config {
            timeouts: Timeouts {
                normal_seconds: 30,
                deep_seconds: 30,
            },
            search: Search {
                path: vec![dir.path().join("bin")],
                tools_root: dir.path().join("Tools"),
                programs: None,
                temp: dir.path().join("Basira").join("tmp"),
            },
            ..Config::default()
        };
        fs::create_dir_all(dir.path().join("bin")).unwrap();
        Self { dir, config }
    }

    fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.dir.path().join(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    /// A tool in the PATH folder that prints `out` and exits with `code`.
    fn tool(&self, name: &str, out: &str, code: i32) -> PathBuf {
        self.write(&format!("bin/{name}.out"), out);
        self.write(
            &format!("bin/{name}.cmd"),
            &format!("@echo %*>\"%~dp0{name}.args\"\r\n@type \"%~dp0{name}.out\"\r\n@echo note 1>&2\r\n@exit /b {code}\r\n"),
        )
    }

    fn args(&self, name: &str) -> String {
        // Written in the old DOS code page, so not always valid UTF-8.
        let bytes = fs::read(self.dir.path().join(format!("bin/{name}.args"))).unwrap();
        String::from_utf8_lossy(&bytes).into_owned()
    }

    /// A fake npm install of REA. Each command prints `<command>.json`.
    fn rea(&self, version: &str) {
        self.write(
            "bin/rea.cmd",
            "@set \"P=%~dp0node_modules\\rea-agents\\\"\r\n@echo %TEMP%;%TMP%>>\"%P%temp.txt\"\r\n@echo %1>>\"%P%calls.txt\"\r\n@type \"%P%%1.json\"\r\n@if exist \"%P%%1.fails\" exit /b 1\r\n@exit /b 0\r\n",
        );
        self.write(
            "bin/node_modules/rea-agents/package.json",
            &format!(r#"{{"name":"rea-agents","version":"{version}","repository":{{"url":"git+https://github.com/morluto/rea.git"}}}}"#),
        );
        self.rea_says(
            "doctor",
            r#"{"healthy":false,"providerInspections":[]}"#,
            false,
        );
    }

    fn rea_says(&self, command: &str, json: &str, ok: bool) {
        self.write(&format!("bin/node_modules/rea-agents/{command}.json"), json);
        if !ok {
            self.write(&format!("bin/node_modules/rea-agents/{command}.fails"), "");
        }
    }

    fn sample(&self) -> PathBuf {
        self.write("sample.bin", "harmless")
    }
}

const DIE: &str = r#"{"detects":[{"filetype":"PE64","values":[
  {"type":"compiler","name":"MSVC","version":"19","info":"","string":"Compiler: MSVC (19)"},
  {"type":"~packer","name":"Generic","version":"","info":"","string":"(Heur) Packer: Generic"}]}]}"#;
const CAPA: &str = r#"{"meta":{"version":"10.0.0"},"rules":{
  "delay":{"meta":{"lib":true,"is_subscope_rule":false},"matches":[]},
  "modify access privileges":{"meta":{"lib":false,"is_subscope_rule":false,"namespace":"host/process",
    "attack":[{"tactic":"Privilege Escalation","technique":"Access Token Manipulation","subtechnique":"","id":"T1134"}],
    "mbc":[{"objective":"Anti-Behavioral Analysis","behavior":"Evasion","method":"Delay","id":"B0003.003"}]},"matches":[1,2]}}}"#;
const INSPECT: &str =
    r#"{"normalized_result":{"subject":{"root_format":"pe"},"next_probes":[1,2]}}"#;

#[test]
fn a_missing_tool_is_reported_as_not_installed() {
    let mut lab = Lab::new();
    for report in status(&lab.config) {
        assert_eq!(report.status, Status::NotInstalled, "{}", report.tool);
    }
    lab.config.tools.diec_path = Some(lab.dir.path().join("gone.exe"));
    let report = scanners::die(&lab.sample(), &lab.config);
    assert_eq!(report.status, Status::NotInstalled);
    assert!(report.message.contains("gone.exe"));
}

#[test]
fn tools_are_found_in_settings_then_path_then_the_tools_folder() {
    let mut lab = Lab::new();
    let look = |config: &Config| find("x", config.tools.diec_path.as_ref(), &["x.cmd"], config);
    let in_tools = lab.write("Tools/x/x.cmd", "");
    assert_eq!(look(&lab.config).unwrap(), in_tools);
    let in_path = lab.write("bin/x.cmd", "");
    assert_eq!(look(&lab.config).unwrap(), in_path);
    let named = lab.write("else/y.cmd", "");
    lab.config.tools.diec_path = Some(named.clone());
    assert_eq!(look(&lab.config).unwrap(), named);
}

#[test]
fn capa_is_only_asked_about_large_files_in_a_deep_scan() {
    let lab = Lab::new();
    lab.tool("capa", CAPA, 0);
    let sample = lab.sample();
    let mut report = crate::analyze_bytes("sample.exe", b"MZ", &crate::Options::default());
    report.identity.format = Format::Pe32;
    let mut ask = |size, deep| {
        report.file.size = size;
        let answers = run_all(&sample, &report, &lab.config, deep, &|_| {});
        answers
            .into_iter()
            .find(|t| t.tool == "capa")
            .unwrap()
            .status
    };
    assert_eq!(ask(CAPA_LIMIT, false), Status::Ok);
    assert_eq!(ask(CAPA_LIMIT + 1, false), Status::Skipped);
    assert_eq!(ask(CAPA_LIMIT + 1, true), Status::Ok);
    assert_eq!(ask(CAPA_NEVER + 1, true), Status::Skipped);
}

#[test]
fn files_inside_a_setup_file_are_listed() {
    let lab = Lab::new();
    let head = "Path = x.exe\r\nType = Nsis\r\n\r\n----------\r\n";
    let list = "Path = $PLUGINSDIR\\a.dll\r\nSize = 1\r\n\r\nPath = app\\Qt6Core.dll\r\n";
    lab.tool("7z", &format!("{head}{list}"), 0);
    let report = scanners::seven_zip(&lab.sample(), &lab.config);
    assert_eq!(report.status, Status::Ok, "{report:?}");
    let data = report.data.unwrap();
    assert_eq!(data["total"], 2);
    assert_eq!(data["files"][1], "app/Qt6Core.dll");
    assert!(lab.args("7z").starts_with("l -slt"));
    lab.tool("7z", &format!("{}{list}", head.replace("Nsis", "PE")), 0);
    let report = scanners::seven_zip(&lab.sample(), &lab.config);
    assert_eq!(report.status, Status::Failed);
}

#[test]
fn die_results_mark_guesses() {
    let lab = Lab::new();
    lab.tool("diec", DIE, 0);
    let report = scanners::die(&lab.sample(), &lab.config);
    assert_eq!(report.status, Status::Ok, "{report:?}");
    let items = &report.data.unwrap()["items"];
    assert_eq!(items[0]["guess"], false);
    assert_eq!(
        (&items[1]["guess"], &items[1]["kind"]),
        (&json_true(), &"packer".into())
    );
    assert_eq!(report.stderr_tail, "note");
}

fn json_true() -> Value {
    Value::Bool(true)
}

#[test]
fn unreadable_output_is_a_failure() {
    let lab = Lab::new();
    lab.tool("diec", "Cannot find: x", 1);
    let report = scanners::die(&lab.sample(), &lab.config);
    assert_eq!((report.status, report.data), (Status::Failed, None));
}

#[test]
fn a_file_name_cannot_inject_a_command() {
    let lab = Lab::new();
    lab.tool("diec", DIE, 0);
    let bait = lab.dir.path().join("pwned.txt");
    let sample = lab.write(
        "a&echo x>pwned.txt&%TEMP% ^é.bin"
            .replace('>', "+")
            .as_str(),
        "x",
    );
    let report = scanners::die(&sample, &lab.config);
    assert_eq!(report.status, Status::Ok, "{report:?}");
    assert!(lab.args("diec").contains("&echo x+pwned.txt&%TEMP%"));
    assert!(!bait.exists());
}

#[test]
fn a_slow_tool_is_stopped_with_everything_it_started() {
    let mut lab = Lab::new();
    // The tool starts a helper that waits for `go`, then answers with `late`.
    lab.write(
        "bin/helper.cmd",
        "@echo up>\"%~dp0up\"\r\n:again\r\n@if not exist \"%~dp0go\" goto again\r\n@echo late>\"%~dp0late\"\r\n",
    );
    lab.write("bin/diec.cmd", "@cmd /c \"%~dp0helper.cmd\"\r\n");
    // On a busy computer the helper can need longer to start.
    for seconds in [3, 30] {
        lab.config.timeouts.normal_seconds = seconds;
        let started = Instant::now();
        let report = scanners::die(&lab.sample(), &lab.config);
        assert_eq!(report.status, Status::Timeout);
        // The helper never ends by itself, so any end means that it was stopped.
        assert!(started.elapsed().as_secs() < seconds + 30);
        if lab.dir.path().join("bin/up").exists() {
            break;
        }
    }
    assert!(
        lab.dir.path().join("bin/up").exists(),
        "the helper never ran"
    );
    lab.write("bin/go", "");
    std::thread::sleep(std::time::Duration::from_secs(1));
    assert!(!lab.dir.path().join("bin/late").exists());
}

#[test]
fn capa_keeps_findings_with_attack_and_mbc_ids() {
    let mut lab = Lab::new();
    lab.tool("capa", CAPA, 0);
    lab.config.tools.capa_rules = Some(PathBuf::from(r"C:\some rules"));
    let report = scanners::capa(&lab.sample(), &lab.config, false);
    assert_eq!(report.status, Status::Ok, "{report:?}");
    assert_eq!(report.version.as_deref(), Some("10.0.0"));
    assert_eq!(report.message, "Found 1 capability and 1 ATT&CK technique.");
    let data = report.data.unwrap();
    assert_eq!(data["engine"], "capa");
    let found = &data["capabilities"];
    assert_eq!(found.as_array().unwrap().len(), 1);
    assert_eq!(found[0]["attack"][0]["id"], "T1134");
    assert_eq!(found[0]["mbc"][0]["id"], "B0003.003");
    assert!(lab.args("capa").contains(r#"-r "C:\some rules""#));
}

#[test]
fn capa_exit_codes_become_sentences() {
    let lab = Lab::new();
    lab.tool("capa", "", 10);
    let report = scanners::capa(&lab.sample(), &lab.config, false);
    assert_eq!(report.status, Status::Failed);
    assert!(report.message.contains("capa_rules"));
    lab.tool("capa", "", 14);
    let report = scanners::capa(&lab.sample(), &lab.config, false);
    assert!(report.message.contains("packed"));
}

#[test]
fn capa_from_pip_gets_an_empty_signature_folder() {
    let lab = Lab::new();
    lab.tool("capa", CAPA, 0);
    lab.write("bin/python.exe", "");
    let report = scanners::capa(&lab.sample(), &lab.config, false);
    assert!(lab.args("capa").contains(" -s "));
    assert_eq!(report.data.unwrap()["library_signatures"], false);
}

#[test]
fn capa_x_needs_no_signatures() {
    let lab = Lab::new();
    lab.tool("capa-x", CAPA, 0);
    let report = scanners::capa(&lab.sample(), &lab.config, false);
    assert!(!lab.args("capa-x").contains(" -s "));
    assert!(!lab.args("capa-x").contains("-r "));
    let data = report.data.unwrap();
    assert_eq!(data["engine"], "capa-x");
    assert_eq!(data["library_signatures"], true);
}

/// Else it would take a folder named `rules` where Basira was started.
#[test]
fn capa_x_gets_the_rules_that_came_with_it() {
    let mut lab = Lab::new();
    lab.tool("capa-x", CAPA, 0);
    lab.write("bin/rules/a.yml", "");
    scanners::capa(&lab.sample(), &lab.config, false);
    let own = lab.dir.path().join("bin").join("rules");
    let args = lab.args("capa-x");
    assert!(
        args.contains("-r ") && args.contains(&*own.to_string_lossy()),
        "{args}"
    );
    lab.config.tools.capa_rules = Some(PathBuf::from(r"C:\my rules"));
    scanners::capa(&lab.sample(), &lab.config, false);
    assert!(lab.args("capa-x").contains(r#"-r "C:\my rules""#));
}

#[test]
fn capa_rs_is_used_when_the_settings_name_it() {
    let mut lab = Lab::new();
    lab.tool("capa", CAPA, 0);
    lab.write(
        "rs/answer.json",
        r#"{"capability_namespaces":{"create process":"host/process"},"attacks":{"Execution":["Shared Modules T1129"]},"mbc":{"Process":["Create Process C0017"]}}"#,
    );
    // Arguments: --rules-path R --output FILE sample
    lab.config.tools.capa_rs_path =
        Some(lab.write("rs/capa_cli.cmd", "@copy \"%~dp0answer.json\" %4 >nul\r\n"));
    let report = scanners::capa(&lab.sample(), &lab.config, false);
    assert!(report.message.contains("needs rules"));
    lab.config.tools.capa_rules = Some(PathBuf::from(r"C:\rules"));
    let report = scanners::capa(&lab.sample(), &lab.config, false);
    assert_eq!(report.status, Status::Ok, "{report:?}");
    let data = report.data.unwrap();
    assert_eq!(data["engine"], "capa-rs");
    assert_eq!(data["attack"][0]["id"], "T1129");
    assert_eq!(data["mbc"][0]["id"], "C0017");
}

#[test]
fn floss_keeps_only_hidden_strings() {
    let lab = Lab::new();
    lab.tool(
        "floss",
        r#"{"metadata":{"version":"4.0.0"},"strings":{"static_strings":[1,2,3],"stack_strings":[{"string":"a"}],"tight_strings":[],"decoded_strings":[{"string":"b"}]}}"#,
        0,
    );
    let report = scanners::floss(&lab.sample(), &lab.config);
    assert_eq!(report.message, "Found 2 hidden strings.");
    assert_eq!(report.version.as_deref(), Some("4.0.0"));
    assert!(report.data.unwrap().get("static_strings").is_none());
}

#[test]
fn rea_gets_its_own_temp_folder_and_its_json_is_kept() {
    let lab = Lab::new();
    lab.rea("7.1.0");
    lab.rea_says("inspect-artifact", INSPECT, true);
    let report = rea::inspect_artifact(&lab.sample(), &lab.config);
    assert_eq!(report.status, Status::Ok, "{report:?}");
    assert_eq!(report.version.as_deref(), Some("7.1.0"));
    assert_eq!(
        report.message,
        "REA reads this as pe and suggests 2 next steps."
    );
    assert_eq!(report.data, serde_json::from_str(INSPECT).ok());
    let temp = lab.dir.path().join(r"Basira\tmp");
    let seen = fs::read_to_string(lab.dir.path().join("bin/node_modules/rea-agents/temp.txt"));
    assert_eq!(
        seen.unwrap().trim(),
        format!("{0};{0}", temp.display()),
        "REA must see Basira's folder as TEMP and TMP"
    );
    assert!(temp.is_dir());
}

#[test]
fn an_old_rea_gets_an_update_hint_and_is_never_updated() {
    let lab = Lab::new();
    lab.rea("6.9.9");
    lab.rea_says("inspect-artifact", INSPECT, true);
    let report = rea::inspect_artifact(&lab.sample(), &lab.config);
    assert!(report.message.ends_with("npm.cmd update -g rea-agents"));
    let calls = fs::read_to_string(lab.dir.path().join("bin/node_modules/rea-agents/calls.txt"));
    assert_eq!(calls.unwrap().trim(), "inspect-artifact");
}

#[test]
fn a_smart_app_control_block_is_explained() {
    let blocked = "Basira's own results still work.";
    let lab = Lab::new();
    lab.rea("7.1.0");
    // The failure itself says nothing useful, so Basira asks the doctor.
    lab.rea_says(
        "analyze",
        r#"{"code":"capability_unavailable","message":"no provider"}"#,
        false,
    );
    let report = rea::analyze(&lab.sample(), &lab.config);
    assert_eq!(report.message, "no provider");
    lab.rea_says(
        "doctor",
        r#"{"providerInspections":[{"checks":[{"name":"native_authority","ok":false,"detail":"Windows refused to load the verified native/windows/build/rea-windows-x64.node"}]}]}"#,
        false,
    );
    let report = rea::analyze(&lab.sample(), &lab.config);
    assert_eq!(report.status, Status::Failed);
    assert!(report.message.ends_with(blocked) && report.message.contains("Smart App Control"));
    assert_eq!(rea::status(&lab.config).status, Status::Failed);
    // Some failures already carry the reason.
    lab.rea_says(
        "analyze",
        r#"{"message":"An Application Control policy has blocked this file"}"#,
        false,
    );
    assert!(
        rea::analyze(&lab.sample(), &lab.config)
            .message
            .ends_with(blocked)
    );
}

#[test]
fn a_size_limit_refusal_is_explained() {
    let lab = Lab::new();
    lab.rea("7.1.0");
    // Copied from what REA 7.1.0 really answers for a 40 MB Lua file.
    lab.rea_says(
        "inspect-artifact",
        r#"{"error":"Analysis failed","code":"resource_constraint","category":"resource_constraint","message":"the chunk is 41943040 bytes","details":{"boundary":"file-size","refusal":{"kind":"fixed_ceiling"}}}"#,
        false,
    );
    let report = rea::inspect_artifact(&lab.sample(), &lab.config);
    assert_eq!(report.status, Status::Failed);
    assert_eq!(
        report.message,
        "REA's reader has a fixed size limit for this file"
    );
}

#[test]
fn a_copycat_rea_is_not_run() {
    let lab = Lab::new();
    lab.rea("7.1.0");
    lab.rea_says("inspect-artifact", INSPECT, true);
    lab.write(
        "bin/node_modules/rea-agents/package.json",
        r#"{"name":"rea-agents","version":"9.0.0","repository":"https://github.com/someone/rea"}"#,
    );
    let report = rea::inspect_artifact(&lab.sample(), &lab.config);
    assert_eq!(report.status, Status::Failed);
    assert!(report.message.contains("didn't run it"));
    assert!(
        !lab.dir
            .path()
            .join("bin/node_modules/rea-agents/calls.txt")
            .exists()
    );
}

#[test]
fn the_other_rea_commands_work() {
    let lab = Lab::new();
    lab.rea("7.1.0");
    for command in [
        "inspect-desktop-application",
        "compare-artifacts",
        "trace-application-feature",
        "guided-workflows",
    ] {
        lab.rea_says(command, r#"{"workflows":[1]}"#, true);
    }
    let file = lab.sample();
    for report in [
        rea::inspect_desktop_application(lab.dir.path(), &lab.config),
        rea::compare_artifacts(&file, &file, &lab.config),
        rea::trace_application_feature(&Value::Null, None, &lab.config),
        rea::guided_workflows(&lab.config),
    ] {
        assert_eq!(report.status, Status::Ok, "{report:?}");
    }
}

#[test]
fn rea_reads_an_app_once_and_lists_the_places_it_finds() {
    let lab = Lab::new();
    lab.rea("7.1.0");
    lab.rea_says(
        "analyze-javascript-application",
        r#"{"summary":{"normalized_result":{"parent_evidence_id":"ev_1"}}}"#,
        true,
    );
    lab.rea_says(
        "trace-application-feature",
        r#"{"normalized_result":{"graph":{"nodes":[{"kind":"channel","observations":[
            {"label":"check-update","evidence":{"location":{"value":{"source":"main.js","start":{"line":3}}}}}]},
            {"kind":"module","observations":[{"label":"841"}]}]}}}"#,
        true,
    );
    let app = lab.write("app.asar", "harmless");
    let cache = lab.dir.path().join("case");
    fs::create_dir_all(&cache).unwrap();
    // The fake REA saves nothing, so the test does it.
    let ask = || rea::find_feature(&app, &["update".to_owned()], &cache, &lab.config);
    let report = ask();
    assert_eq!(report.status, Status::Ok, "{report:?}");
    // Every kind of question gave the same place, which counts once.
    let places = report.data.unwrap()["places"].clone();
    assert_eq!(
        places,
        serde_json::json!([
            {"kind":"channel","name":"check-update","place":"main.js","line":3,"direct":true},
            {"kind":"module","name":"841","place":null,"line":null,"direct":false},
        ])
    );
    lab.write("case/rea-app.json", "{}");
    assert_eq!(ask().status, Status::Ok);
    let calls =
        fs::read_to_string(lab.dir.path().join("bin/node_modules/rea-agents/calls.txt")).unwrap();
    assert_eq!(calls.matches("analyze-javascript-application").count(), 1);
}

#[test]
fn kuna_runs_only_when_the_settings_name_it() {
    let mut lab = Lab::new();
    let script = "@if \"%1\"==\"--version\" echo kuna 1.1000\r\n@if \"%1\"==\"functions\" echo {\"functions\":[{\"name\":\"main\",\"address_hex\":\"0x401000\",\"size\":16,\"aliases\":[]}]}\r\n@if \"%1\"==\"decompile\" echo int %3(void) { }\r\n";
    let program = lab.write("bin/kuna.cmd", script);
    let report = kuna::look(&lab.sample(), Some(0x401000), 8, &lab.config);
    assert_eq!(report.status, Status::NotInstalled);
    lab.config.tools.kuna_path = Some(program);
    let report = kuna::look(&lab.sample(), Some(0x401000), 8, &lab.config);
    assert_eq!(report.status, Status::Ok, "{report:?}");
    assert_eq!(report.version.as_deref(), Some("1.1000"));
    let data = report.data.unwrap();
    assert_eq!(
        (&data["file_size"], &data["mode"]),
        (&8.into(), &"auto".into())
    );
    assert_eq!(data["functions"][0]["address"], "0x401000");
    assert!(
        data["entry_point"]["code"]
            .as_str()
            .unwrap()
            .contains("0x401000")
    );
}

#[test]
fn slow_tools_run_only_in_deep_mode_and_failures_stay_separate() {
    let lab = Lab::new();
    lab.tool("diec", DIE, 0);
    lab.tool("capa", "broken", 1);
    let path = lab.dir.path().join("a.exe");
    let data = Pe::default().build();
    fs::write(&path, &data).unwrap();
    let report = analyze_bytes("a.exe", &data, &Options::default());
    let names = |deep| -> Vec<(String, Status)> {
        run_all(&path, &report, &lab.config, deep, &|_| {})
            .into_iter()
            .map(|r| (r.tool, r.status))
            .collect()
    };
    let expected = [
        ("die", Status::Ok),
        ("capa", Status::Failed),
        ("rea", Status::NotInstalled),
        ("rea_analyze", Status::NotInstalled),
        ("floss", Status::NotInstalled),
        ("kuna", Status::NotInstalled),
    ]
    .map(|(name, status)| (name.to_owned(), status));
    assert_eq!(names(false), expected[..3]);
    assert_eq!(names(true), expected);
}
