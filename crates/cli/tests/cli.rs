use serde_json::Value;
use std::fs;
use std::path::Path;
use std::process::{Command, Output};

/// Runs `basira` with an empty settings file, so this laptop's setup and tools
/// don't matter. Scans here use `--fast`, so no real tool runs.
fn basira(dir: &Path, args: &[&str]) -> Output {
    let config = dir.join("empty.toml");
    fs::write(&config, "").unwrap();
    Command::new(env!("CARGO_BIN_EXE_basira"))
        .args(args)
        .env("BASIRA_CONFIG", config)
        .output()
        .expect("basira starts")
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8(bytes.to_vec()).unwrap()
}

#[test]
fn prints_its_version() {
    let dir = tempfile::tempdir().unwrap();
    let out = basira(dir.path(), &["--version"]);
    assert!(out.status.success());
    assert_eq!(
        text(&out.stdout).trim(),
        format!("basira {}", basira_core::version())
    );
}

#[test]
fn scan_prints_a_summary_or_json() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("عينة note.txt");
    fs::write(&file, "see http://example.com/page").unwrap();
    let rules = dir.path().join("rules");
    fs::create_dir(&rules).unwrap();
    fs::write(rules.join("a.yar"), "rule Found { condition: true }").unwrap();
    let (file, rules) = (file.to_str().unwrap(), rules.to_str().unwrap());

    let out = basira(dir.path(), &["scan", file, "--fast", "--rules", rules]);
    let shown = text(&out.stdout);
    assert!(out.status.success(), "{}", text(&out.stderr));
    for part in [
        "عينة note.txt",
        "Risk score: ",
        "http://example.com/page",
        "Found",
    ] {
        assert!(shown.contains(part), "{part} is missing in:\n{shown}");
    }
    assert!(!shown.contains('\x1b'), "no colour codes in saved output");

    let out = basira(dir.path(), &["scan", file, "--fast", "--json"]);
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["schema_version"], "basira.report/1");
    assert_eq!(report["file"]["name"], "عينة note.txt");
    assert_eq!(report["tools"], Value::Array(vec![]));
}

#[test]
fn problems_give_a_sentence_and_exit_code_1() {
    let dir = tempfile::tempdir().unwrap();
    for args in [
        &["scan", "missing.bin", "--fast"][..],
        &["scan", "x", "--config", "missing.toml"],
        &["rules", "check", "missing"],
    ] {
        let out = basira(dir.path(), args);
        assert_eq!(out.status.code(), Some(1), "{args:?}");
        let error = text(&out.stderr);
        assert!(
            error.starts_with("Error: ") && error.contains("missing"),
            "{error}"
        );
    }
}

#[test]
fn other_apps_get_json_for_everything() {
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("تطبيق app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("main.js"), "autoUpdater.checkForUpdates()").unwrap();
    let app = app.to_str().unwrap();
    let json = |args: &[&str]| -> (Option<i32>, Value) {
        let out = basira(dir.path(), args);
        let answer = serde_json::from_slice(&out.stdout);
        (out.status.code(), answer.expect("nothing but JSON"))
    };

    let about = ["--about", "It keeps my notes"];
    let (code, answer) = json(&[&["blueprint", app, "--fast", "--json"], &about[..]].concat());
    assert_eq!(code, Some(0));
    assert_eq!(answer["schema_version"], "basira.blueprint/2");
    assert!(answer["prompt"].as_str().unwrap().contains(about[1]));
    let (code, answer) = json(&["compare", app, app, "--fast", "--json"]);
    assert_eq!(code, Some(0));
    assert_eq!(answer["schema_version"], "basira.compare/1");

    for args in [
        &["scan", "missing", "--fast", "--json"][..],
        &["blueprint", "missing", "--fast", "--json"],
        &["compare", app, "missing", "--fast", "--json"],
    ] {
        let (code, answer) = json(args);
        assert_eq!(code, Some(1), "{args:?}");
        assert!(answer["error"].as_str().unwrap().contains("missing"));
    }
}

#[test]
fn rules_check_lists_broken_rules() {
    let dir = tempfile::tempdir().unwrap();
    let rules = dir.path().join("rules");
    fs::create_dir(&rules).unwrap();
    fs::write(rules.join("good.yar"), "rule A { condition: true }").unwrap();
    let folder = rules.to_str().unwrap();
    let out = basira(dir.path(), &["rules", "check", folder]);
    assert!(out.status.success());
    assert!(text(&out.stdout).contains("Working rules: 1"));

    fs::write(rules.join("bad.yar"), "rule B { condition: nope }").unwrap();
    let out = basira(dir.path(), &["rules", "check", folder, "--json"]);
    assert_eq!(out.status.code(), Some(1));
    let answer: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(answer["rules"], 1);
    assert!(
        answer["broken"][0]["file"]
            .as_str()
            .unwrap()
            .ends_with("bad.yar")
    );
}

#[test]
fn blueprint_and_compare_print_or_save() {
    let dir = tempfile::tempdir().unwrap();
    for (name, code) in [("one", "autoUpdater.checkForUpdates()"), ("two", "1 + 1")] {
        let app = dir.path().join(name);
        fs::create_dir(&app).unwrap();
        fs::write(app.join("main.js"), code).unwrap();
        fs::write(app.join("package.json"), r#"{"name":"x","main":"main.js"}"#).unwrap();
    }
    let place = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    let (one, two, out) = (place("one"), place("two"), place("out"));

    let shown = basira(dir.path(), &["blueprint", &one, "--fast"]);
    assert!(shown.status.success(), "{}", text(&shown.stderr));
    let shown = text(&shown.stdout);
    for part in ["Auto-update", "Unknowns", "Prompt for an AI"] {
        assert!(shown.contains(part), "{part} is missing in:\n{shown}");
    }

    assert!(
        basira(dir.path(), &["blueprint", &one, "--fast", "--out", &out])
            .status
            .success()
    );
    assert!(
        basira(
            dir.path(),
            &["compare", &one, &two, "--fast", "--out", &out]
        )
        .status
        .success()
    );
    for name in ["report", "blueprint", "compare"] {
        assert!(
            Path::new(&out).join(format!("{name}.md")).is_file(),
            "{name}"
        );
        let json = fs::read(Path::new(&out).join(format!("{name}.json"))).unwrap();
        let json: Value = serde_json::from_slice(&json).unwrap();
        assert!(
            json["schema_version"]
                .as_str()
                .unwrap()
                .starts_with("basira.")
        );
    }
}

/// Sends messages to `basira mcp`, closes its input after `answers` answers,
/// and returns them by id.
fn talk(
    dir: &Path,
    messages: &[Value],
    answers: usize,
) -> std::collections::HashMap<String, Value> {
    use std::io::{BufRead, BufReader, Write};
    let config = dir.join("empty.toml");
    fs::write(&config, "").unwrap();
    let mut server = Command::new(env!("CARGO_BIN_EXE_basira"))
        .arg("mcp")
        .env("BASIRA_CONFIG", config)
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = server.stdin.take().unwrap();
    for message in messages {
        writeln!(input, "{message}").unwrap();
    }
    let out = BufReader::new(server.stdout.take().unwrap());
    // A missing answer must not make the test wait for ever.
    let id = server.id().to_string();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    std::thread::spawn(move || {
        let late = std::sync::mpsc::RecvTimeoutError::Timeout;
        if wait.recv_timeout(std::time::Duration::from_secs(60)) == Err(late) {
            let _ = Command::new("taskkill").args(["/F", "/PID", &id]).output();
        }
    });
    let found = out
        .lines()
        .map(|l| serde_json::from_str::<Value>(&l.unwrap()).unwrap())
        .filter(|m| m.get("method").is_none())
        .take(answers)
        .map(|m| (m["id"].to_string(), m))
        .collect();
    drop((input, done));
    assert!(server.wait().unwrap().success());
    found
}

fn modern(id: u32, method: &str, mut params: Value) -> Value {
    params["_meta"] = serde_json::json!({
        "io.modelcontextprotocol/protocolVersion": "2026-07-28",
        "io.modelcontextprotocol/clientCapabilities": {},
    });
    serde_json::json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params })
}

#[test]
fn an_ai_app_can_call_basira() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let app = dir.path().join("مشروع tidybox");
    fs::create_dir_all(app.join("src")).unwrap();
    let cargo =
        "[package]\nname = \"tidybox\"\ndescription = \"Sorts a crowded downloads folder.\"\n";
    fs::write(app.join("Cargo.toml"), cargo).unwrap();
    fs::write(
        app.join("src/main.rs"),
        "//! Waits for new files.\nfn main() {}\n",
    )
    .unwrap();
    let call = |id, name: &str, arguments: Value| {
        modern(
            id,
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        )
    };
    let old = json!({ "jsonrpc": "2.0", "id": 9, "method": "tools/list" });
    let mut future = modern(8, "tools/list", json!({}));
    future["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = "2099-01-01".into();
    let found = talk(
        dir.path(),
        &[
            modern(1, "server/discover", json!({})),
            modern(2, "tools/list", json!({})),
            call(3, "study_app", json!({ "path": app })),
            call(4, "find_in_app", json!({ "path": app, "text": "crowded" })),
            call(5, "study_app", json!({ "path": "tidybox" })),
            call(6, "scan_file", json!({ "path": app.join("gone.exe") })),
            call(7, "run_it", json!({})),
            future,
            old,
        ],
        9,
    );
    let text = |id: &str| found[id]["result"]["content"][0]["text"].as_str().unwrap();
    assert_eq!(
        found["1"]["result"]["supportedVersions"],
        json!(["2026-07-28"])
    );
    assert_eq!(found["1"]["result"]["resultType"], "complete");
    let tools = found["2"]["result"]["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 6);
    assert!(
        tools
            .iter()
            .all(|t| t["annotations"]["readOnlyHint"] == true)
    );
    assert!(
        text("3").contains("Sorts a crowded downloads folder."),
        "{}",
        text("3")
    );
    assert!(text("4").contains("Cargo.toml"), "{}", text("4"));
    for id in ["5", "6"] {
        assert_eq!(found[id]["result"]["isError"], true, "{id}");
    }
    assert!(text("5").contains("full path"));
    assert_eq!(found["7"]["error"]["code"], -32602);
    assert_eq!(found["8"]["error"]["code"], -32022);
    assert_eq!(found["9"]["error"]["code"], -32602);
}

#[test]
fn older_ai_apps_and_broken_messages_are_understood() {
    use serde_json::json;
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("note.txt");
    fs::write(&file, "hello").unwrap();
    let ask = |id: u32, method: &str, params: Value| json!({ "jsonrpc": "2.0", "id": id, "method": method, "params": params });
    let found = talk(
        dir.path(),
        &[
            ask(1, "server/discover", json!({})),
            ask(
                2,
                "initialize",
                json!({ "protocolVersion": "2025-06-18", "capabilities": {},
                "clientInfo": { "name": "t", "version": "1" } }),
            ),
            json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
            ask(3, "tools/list", json!({})),
            ask(
                4,
                "tools/call",
                json!({ "name": "scan_file", "arguments": { "path": file } }),
            ),
            ask(5, "resources/list", json!({})),
            json!("not a request"),
        ],
        6,
    );
    // Asks an older app to go on with `initialize`.
    assert!(found["1"]["error"]["code"].is_i64());
    assert_eq!(found["2"]["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(found["2"]["result"]["serverInfo"]["name"], "basira");
    assert!(found["3"]["result"].get("resultType").is_none());
    assert_eq!(found["4"]["result"]["isError"], false);
    assert_eq!(found["5"]["error"]["code"], -32601);
    assert_eq!(found["null"]["error"]["code"], -32600);
}
