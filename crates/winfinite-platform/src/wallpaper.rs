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
    use std::path::{Component, Path, Prefix};
    use windows::Win32::Storage::FileSystem::GetDriveTypeW;
    use windows::Win32::UI::WindowsAndMessaging::{SPI_GETDESKWALLPAPER, SystemParametersInfoW};
    use windows::core::HSTRING;

    const LONGEST_PATH: usize = 1024;
    const DRIVE_REMOTE: u32 = 4;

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
        let path = Path::new(&path);
        // Without a picture, the path is empty and the desktop has a plain colour.
        is_on_this_computer(path).then(|| picture::from_file(path, side))?
    }

    /// Reading a picture from a server would mean signing in there.
    fn is_on_this_computer(path: &Path) -> bool {
        let Some(Component::Prefix(prefix)) = path.components().next() else {
            return false;
        };
        let Prefix::Disk(letter) = prefix.kind() else {
            return false;
        };
        let drive = HSTRING::from(format!(r"{}:\", char::from(letter)));
        // SAFETY: the name is null-terminated.
        unsafe { GetDriveTypeW(&drive) != DRIVE_REMOTE }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn pictures_on_servers_are_left_alone() {
            assert!(is_on_this_computer(Path::new(r"C:\Windows\Web\a.jpg")));
            for path in [
                "",
                r"\\server\share\a.jpg",
                r"\\?\UNC\server\share\a.jpg",
                "a.jpg",
            ] {
                assert!(!is_on_this_computer(Path::new(path)), "{path}");
            }
        }
    }
}

#[cfg(not(windows))]
mod system {
    pub fn load(_: u32) -> Option<super::Icon> {
        None
    }
}
