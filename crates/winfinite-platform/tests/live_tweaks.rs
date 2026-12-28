//! Changes the current user's registry, so it only runs on disposable machines.
#![cfg(windows)]

use std::process::Command;
use winfinite_platform::tweaks::{CurrentUser, TWEAKS, TweakError, TweakState, Tweaks};

/// Whether the key exists, and what it holds. Windows changes other keys all the time.
fn everything_below(key: &str) -> (bool, String) {
    let key = format!(r"HKCU\{key}");
    let output = Command::new("reg").args(["query", &key, "/s"]).output();
    let output = output.unwrap();
    let text = String::from_utf8_lossy(&output.stdout).into_owned();
    (output.status.success(), text)
}

#[test]
#[ignore = "changes the registry"]
fn every_change_can_be_undone_exactly() {
    let is_disposable = std::env::var("GITHUB_ACTIONS").is_ok_and(|value| value == "true");
    assert!(is_disposable, "run this only on disposable machines");
    let folder = tempfile::tempdir().unwrap();
    let tweaks = Tweaks::new(CurrentUser, folder.path());
    for tweak in &TWEAKS {
        let before = everything_below(tweak.key);
        println!("{}: {:?}", tweak.id, tweaks.preview(tweak).unwrap());
        match tweaks.apply(tweak) {
            Ok(()) => {
                assert_ne!(tweaks.state(tweak).unwrap(), TweakState::Off);
                assert_ne!(everything_below(tweak.key), before, "{}", tweak.id);
                tweaks.undo(tweak).unwrap();
                println!("{}: changed and undone", tweak.id);
            }
            Err(e @ (TweakError::Protected | TweakError::NotKept)) => {
                println!("{}: blocked, {e}", tweak.id);
            }
            Err(e) => panic!("{}: {e}", tweak.id),
        }
        assert_eq!(everything_below(tweak.key), before, "{}", tweak.id);
    }
}
