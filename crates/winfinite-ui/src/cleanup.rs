use crate::system;
use std::path::Path;
use std::{fs, io};
use winfinite_platform::folders::settings_folder;
use winfinite_platform::{guard, startup, taskbar};

/// Removes everything this program keeps for the current user. The folder stays if a change to
/// Windows can't be undone, because it holds the previous value.
pub fn run() -> Result<(), String> {
    let folder = settings_folder().map_err(|e| e.to_string())?;
    // Restoring has a lock of its own, so it is safe even if the other process hangs.
    guard::wait_for_guard().ok();
    taskbar::restore(&folder).map_err(|e| e.to_string())?;
    if startup::is_enabled().map_err(|e| e.to_string())? {
        startup::set_enabled(false).map_err(|e| e.to_string())?;
    }
    system::undo_tweaks(&folder)?;
    remove(&folder).map_err(|e| e.to_string())
}

fn remove(folder: &Path) -> io::Result<()> {
    match fs::remove_dir_all(folder) {
        Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
        _ => Ok(()),
    }
}
