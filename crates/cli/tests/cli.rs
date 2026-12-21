use std::process::Command;

#[test]
fn prints_its_version() {
    let out = Command::new(env!("CARGO_BIN_EXE_basira"))
        .arg("--version")
        .output()
        .expect("basira starts");
    assert!(out.status.success());
    assert_eq!(
        String::from_utf8_lossy(&out.stdout).trim(),
        format!("basira {}", basira_core::version())
    );
}
