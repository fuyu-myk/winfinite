use std::fs;
use std::process::{Command, Output};

fn winfinite(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_winfinite"))
        .args(args)
        .output()
        .unwrap()
}

#[test]
fn searches_a_folder() {
    let dir = tempfile::tempdir().unwrap();
    fs::create_dir(dir.path().join("sub")).unwrap();
    fs::write(dir.path().join("sub/Annual Report.pdf"), b"12345").unwrap();
    fs::write(dir.path().join("notes.txt"), b"1").unwrap();
    let folder = dir.path().to_str().unwrap();
    let found = winfinite(&["query", "--folder", folder, "--long", "report", "ext:pdf"]);
    let text = String::from_utf8(found.stdout).unwrap();
    assert!(found.status.success());
    assert_eq!(text.lines().count(), 1, "{text}");
    assert!(text.contains("Annual Report.pdf") && text.contains(" 5 "));

    let scanned = winfinite(&["scan", folder]);
    let text = String::from_utf8(scanned.stdout).unwrap();
    assert!(text.starts_with("3 files and folders"), "{text}");
}

#[test]
fn mistakes_are_reported() {
    assert!(!winfinite(&["query"]).status.success());
    assert!(!winfinite(&["service", "configure"]).status.success());
    let missing = winfinite(&["query", "--folder", "does/not/exist", "x"]);
    assert!(!missing.status.success());
    let message = String::from_utf8(missing.stderr).unwrap();
    assert!(
        message.starts_with("winfinite: the folder can't be read"),
        "{message}"
    );
}
