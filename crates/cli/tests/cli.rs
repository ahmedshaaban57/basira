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
