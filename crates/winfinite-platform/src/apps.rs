use std::io;
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct App {
    pub name: String,
    /// What [`crate::shell::Action::LaunchApp`] expects.
    pub id: String,
}

/// Lists what the Start menu offers. Can take a while, so call it on a background thread.
pub fn installed() -> io::Result<Vec<App>> {
    let mut apps = system::installed()?;
    apps.retain(|app| is_worth_showing(&app.name));
    apps.sort_by(|a, b| (&a.name, &a.id).cmp(&(&b.name, &b.id)));
    apps.dedup_by(|a, b| a.name == b.name && a.id == b.id);
    Ok(apps)
}

fn is_worth_showing(name: &str) -> bool {
    let name = name.to_lowercase();
    !name.is_empty() && !name.starts_with("uninstall ") && !name.ends_with(" uninstaller")
}

/// Where an app's icon comes from.
pub fn icon_path(app_id: &str) -> PathBuf {
    if cfg!(windows) {
        PathBuf::from(format!(r"shell:AppsFolder\{app_id}"))
    } else {
        PathBuf::from(app_id)
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::App;
    use crate::com::{Com, take_string};
    use std::io;
    use windows::Win32::UI::Shell::{
        BHID_EnumItems, FOLDERID_AppsFolder, IEnumShellItems, IShellItem, KF_FLAG_DEFAULT,
        SHGetKnownFolderItem, SIGDN_NORMALDISPLAY, SIGDN_PARENTRELATIVEPARSING,
    };

    pub fn installed() -> io::Result<Vec<App>> {
        let _com = Com::start()?;
        // SAFETY: COM is ready on this thread, and the id is a valid constant.
        let items: IEnumShellItems = unsafe {
            let folder: IShellItem =
                SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None)?;
            folder.BindToHandler(None, &BHID_EnumItems)?
        };
        let mut apps = Vec::new();
        loop {
            let mut next = [None];
            let mut fetched = 0;
            // SAFETY: `next` and `fetched` are writable for one item.
            unsafe { items.Next(&mut next, Some(&raw mut fetched)) }?;
            let [Some(item)] = next else {
                return Ok(apps);
            };
            apps.extend(describe(&item));
        }
    }

    fn describe(item: &IShellItem) -> Option<App> {
        // SAFETY: the item is valid. Both strings are owned by the caller.
        unsafe {
            Some(App {
                name: take_string(item.GetDisplayName(SIGDN_NORMALDISPLAY).ok()?),
                id: take_string(item.GetDisplayName(SIGDN_PARENTRELATIVEPARSING).ok()?),
            })
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::App;
    use std::{fs, io};

    pub fn installed() -> io::Result<Vec<App>> {
        let apps = ["/Applications", "/System/Applications"]
            .iter()
            .filter_map(|folder| fs::read_dir(folder).ok())
            .flatten()
            .flatten()
            .filter_map(|entry| {
                let path = entry.path();
                Some(App {
                    name: path
                        .to_str()?
                        .strip_suffix(".app")?
                        .rsplit('/')
                        .next()?
                        .to_owned(),
                    id: path.to_str()?.to_owned(),
                })
            })
            .collect();
        Ok(apps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_apps_that_can_be_launched() {
        let apps = installed().unwrap();
        assert!(!apps.is_empty());
        assert!(
            apps.iter()
                .all(|app| !app.name.is_empty() && !app.id.is_empty())
        );
        assert!(!is_worth_showing("Uninstall Something"));
    }
}
