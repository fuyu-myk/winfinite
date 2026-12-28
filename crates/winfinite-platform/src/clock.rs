//! The time and the date as texts.

pub use system::clock;

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use windows::Win32::Globalization::{
        DATE_SHORTDATE, GetDateFormatEx, GetTimeFormatEx, TIME_NOSECONDS,
    };
    use windows::core::PCWSTR;

    /// The time and the date as the user's region writes them.
    pub fn clock() -> Option<(String, String)> {
        let (mut time, mut date) = ([0; 80], [0; 80]);
        let user = PCWSTR::null();
        // SAFETY: the outputs are writable, and without a name Windows takes the user's region.
        let (time_length, date_length) = unsafe {
            (
                GetTimeFormatEx(user, TIME_NOSECONDS, None, None, Some(&mut time)),
                GetDateFormatEx(user, DATE_SHORTDATE, None, None, Some(&mut date), None),
            )
        };
        // The lengths count the end of the text.
        let text = |units: &[u16], length: i32| {
            let length = usize::try_from(length).ok()?.checked_sub(1)?;
            Some(String::from_utf16_lossy(&units[..length]))
        };
        Some((text(&time, time_length)?, text(&date, date_length)?))
    }
}

#[cfg(not(windows))]
mod system {
    /// Other systems aren't asked.
    pub fn clock() -> Option<(String, String)> {
        None
    }
}
