use crate::icons::Icon;

/// A small copy of the picture on the desktop. Slow, so call it on a background thread.
pub fn load(side: u32) -> Option<Icon> {
    system::load(side)
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::Icon;
    use crate::picture;
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use std::path::Path;
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};

    const LONGEST_PATH: usize = 1024;

    pub fn load(side: u32) -> Option<Icon> {
        let mut path = [0_u16; LONGEST_PATH];
        // SAFETY: `path` has room for as many characters as are announced.
        unsafe {
            SystemParametersInfoW(
                SPI_GETDESKWALLPAPER,
                LONGEST_PATH as u32,
                Some(path.as_mut_ptr().cast()),
                Default::default(),
            )
        }
        .ok()?;
        let length = path.iter().position(|unit| *unit == 0)?;
        let path = OsString::from_wide(&path[..length]);
        // Without a picture, the desktop has a plain colour.
        (length > 0).then(|| picture::from_file(Path::new(&path), side))?
    }
}

#[cfg(not(windows))]
mod system {
    pub fn load(_: u32) -> Option<super::Icon> {
        None
    }
}
