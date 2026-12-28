//! Starting with Windows, through the per-user list that Task Manager also shows.

use std::io;

#[cfg(windows)]
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// What the person chose in Task Manager or the settings of Windows. It is only read here.
#[cfg(windows)]
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";

/// Passed to the program when Windows starts it.
pub const BACKGROUND_FLAG: &str = "--background";

#[cfg(windows)]
pub fn is_enabled() -> io::Result<bool> {
    use crate::tweaks::{CurrentUser, Registry};
    Ok(CurrentUser
        .read(RUN, winfinite_core::DISPLAY_NAME)?
        .is_some())
}

/// The first byte is odd for programs that are switched off.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_off(choice: &[u8]) -> bool {
    choice.first().is_some_and(|state| state % 2 == 1)
}

/// Whether Windows was told not to start the program, even if it is in the list.
#[cfg(windows)]
pub fn is_blocked() -> io::Result<bool> {
    use crate::tweaks::{CurrentUser, Registry};
    let choice = CurrentUser.read(APPROVED, winfinite_core::DISPLAY_NAME)?;
    Ok(choice.is_some_and(|choice| is_off(&choice.data)))
}

/// Whether the program really starts with Windows.
#[cfg(windows)]
pub(crate) fn is_expected() -> io::Result<bool> {
    Ok(is_enabled()? && !is_blocked()?)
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
pub fn is_blocked() -> io::Result<bool> {
    Ok(false)
}

#[cfg(not(windows))]
pub fn set_enabled(_: bool) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_chosen_in_task_manager_is_read() {
        assert!(is_off(&[3, 0, 0, 0, 1, 2, 3, 4, 5, 6, 7, 8]));
        assert!(is_off(&[7]));
        for on in [&[2, 0, 0, 0][..], &[6], &[]] {
            assert!(!is_off(on), "{on:?}");
        }
    }
}
