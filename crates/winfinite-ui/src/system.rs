//! The parts that differ between Windows and a development machine.

use crate::page::TweakRow;
use crate::settings::Backend;
use std::path::Path;
use std::sync::Arc;
use winfinite_core::SearchBackend;

#[cfg(windows)]
pub fn backend(choice: Backend) -> Arc<dyn SearchBackend> {
    match choice {
        Backend::BuiltIn => Arc::new(winfinite_ipc::ServiceBackend::new()),
        Backend::Everything => Arc::new(winfinite_everything::EverythingBackend::new()),
    }
}

/// Example files, so that the launcher can be tried on other systems.
#[cfg(not(windows))]
pub fn backend(_: Backend) -> Arc<dyn SearchBackend> {
    let now = std::time::SystemTime::now();
    Arc::new(winfinite_core::mock::MockBackend::sample(now))
}

#[cfg(windows)]
pub fn tweaks(folder: &Path) -> Vec<TweakRow> {
    use winfinite_platform::tweaks::{CurrentUser, TWEAKS, Tweaks};
    let tweaks = Tweaks::new(CurrentUser, folder);
    TWEAKS
        .iter()
        .map(|tweak| TweakRow {
            tweak,
            state: tweaks
                .state(tweak)
                .and_then(|state| Ok((state, tweaks.preview(tweak)?)))
                .map_err(|e| e.to_string()),
        })
        .collect()
}

#[cfg(not(windows))]
pub fn tweaks(_: &Path) -> Vec<TweakRow> {
    Vec::new()
}

#[cfg(windows)]
pub fn set_tweak(folder: &Path, id: &str, wanted: bool) -> Result<(), String> {
    use winfinite_platform::tweaks::{CurrentUser, Tweaks};
    let tweak = crate::page::Page::tweak(id).ok_or("unknown setting")?;
    let tweaks = Tweaks::new(CurrentUser, folder);
    let result = if wanted {
        tweaks.apply(tweak)
    } else {
        tweaks.undo(tweak)
    };
    result.map_err(|e| e.to_string())
}

#[cfg(not(windows))]
pub fn set_tweak(_: &Path, _: &str, _: bool) -> Result<(), String> {
    Err("This is only available on Windows.".to_owned())
}

/// Undoes every change to Windows, except those that something else has changed since.
#[cfg(windows)]
pub fn undo_tweaks(folder: &Path) -> Result<(), String> {
    use winfinite_platform::tweaks::{CurrentUser, TWEAKS, TweakError, Tweaks};
    let tweaks = Tweaks::new(CurrentUser, folder);
    for tweak in &TWEAKS {
        match tweaks.undo(tweak) {
            Ok(()) | Err(TweakError::ChangedSince) => {}
            Err(e) => return Err(format!("{}: {e}", tweak.title)),
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn undo_tweaks(_: &Path) -> Result<(), String> {
    Ok(())
}
