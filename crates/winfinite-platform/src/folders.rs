use std::io;
use std::path::PathBuf;
use winfinite_core::{DISPLAY_NAME, KnownFolder};

/// Finds a folder of the current user, wherever they moved it.
pub fn known_folder(folder: KnownFolder) -> Option<PathBuf> {
    system::known_folder(folder)
}

/// Where this program keeps the user's settings and history.
pub fn settings_folder() -> io::Result<PathBuf> {
    system::app_data()
        .map(|folder| folder.join(DISPLAY_NAME))
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no folder for settings"))
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{KnownFolder, PathBuf};
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt;
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::Win32::UI::Shell::{
        FOLDERID_Desktop, FOLDERID_Documents, FOLDERID_Downloads, FOLDERID_LocalAppData,
        FOLDERID_Music, FOLDERID_Pictures, FOLDERID_Profile, FOLDERID_Videos, KF_FLAG_DEFAULT,
        SHGetKnownFolderPath,
    };
    use windows::core::GUID;

    pub fn known_folder(folder: KnownFolder) -> Option<PathBuf> {
        path_of(match folder {
            KnownFolder::Home => &FOLDERID_Profile,
            KnownFolder::Desktop => &FOLDERID_Desktop,
            KnownFolder::Documents => &FOLDERID_Documents,
            KnownFolder::Downloads => &FOLDERID_Downloads,
            KnownFolder::Pictures => &FOLDERID_Pictures,
            KnownFolder::Music => &FOLDERID_Music,
            KnownFolder::Videos => &FOLDERID_Videos,
        })
    }

    pub fn app_data() -> Option<PathBuf> {
        path_of(&FOLDERID_LocalAppData)
    }

    fn path_of(id: &GUID) -> Option<PathBuf> {
        // SAFETY: `id` is valid. The returned string is copied and then freed once.
        unsafe {
            let path = SHGetKnownFolderPath(id, KF_FLAG_DEFAULT, None).ok()?;
            let folder = PathBuf::from(OsString::from_wide(path.as_wide()));
            CoTaskMemFree(Some(path.0.cast()));
            Some(folder)
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::{KnownFolder, PathBuf};

    pub fn known_folder(folder: KnownFolder) -> Option<PathBuf> {
        let home = std::env::home_dir()?;
        Some(match folder {
            KnownFolder::Home => home,
            KnownFolder::Desktop => home.join("Desktop"),
            KnownFolder::Documents => home.join("Documents"),
            KnownFolder::Downloads => home.join("Downloads"),
            KnownFolder::Pictures => home.join("Pictures"),
            KnownFolder::Music => home.join("Music"),
            KnownFolder::Videos => home.join("Movies"),
        })
    }

    pub fn app_data() -> Option<PathBuf> {
        Some(std::env::home_dir()?.join("Library/Application Support"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_folders_are_absolute() {
        for folder in KnownFolder::ALL {
            assert!(known_folder(folder).is_none_or(|path| path.is_absolute()));
        }
        assert!(known_folder(KnownFolder::Home).is_some());
        assert!(settings_folder().unwrap().ends_with(DISPLAY_NAME));
    }
}
