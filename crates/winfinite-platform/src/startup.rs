//! Starting with Windows, through the per-user list that Task Manager also shows.

use std::io;

#[cfg(windows)]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Passed to the program when Windows starts it.
pub const BACKGROUND_FLAG: &str = "--background";

#[cfg(windows)]
pub fn is_enabled() -> io::Result<bool> {
    use crate::tweaks::{CurrentUser, Registry};
    Ok(CurrentUser
        .read(RUN, winfinite_core::DISPLAY_NAME)?
        .is_some())
}

#[cfg(windows)]
pub fn set_enabled(enabled: bool) -> io::Result<()> {
    use crate::tweaks::{CurrentUser, RawValue, Registry};
    const TEXT: u32 = 1;
    if !enabled {
        return if is_enabled()? {
            CurrentUser.remove_value(RUN, winfinite_core::DISPLAY_NAME)
        } else {
            Ok(())
        };
    }
    let program = std::env::current_exe()?;
    let command = format!("\"{}\" {BACKGROUND_FLAG}\0", program.display());
    let data = command.encode_utf16().flat_map(u16::to_le_bytes).collect();
    CurrentUser.write(
        RUN,
        winfinite_core::DISPLAY_NAME,
        &RawValue { kind: TEXT, data },
    )
}

#[cfg(not(windows))]
pub fn is_enabled() -> io::Result<bool> {
    Ok(false)
}

#[cfg(not(windows))]
pub fn set_enabled(_: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}
