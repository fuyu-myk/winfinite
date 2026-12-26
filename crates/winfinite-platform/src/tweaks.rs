//! Optional changes to Windows. Each one saves the previous value first, so that it can be undone.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::{fs, io};

/// One value below `HKEY_CURRENT_USER`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Tweak {
    pub id: &'static str,
    pub title: &'static str,
    pub note: &'static str,
    pub key: &'static str,
    pub value: &'static str,
    pub wanted: u32,
}

pub const TWEAKS: [Tweak; 3] = [
    Tweak {
        id: "taskbar-search",
        title: "Hide the search box on the taskbar",
        note: "Win+S still opens Windows search.",
        key: r"Software\Microsoft\Windows\CurrentVersion\Search",
        value: "SearchboxTaskbarMode",
        wanted: 0,
    },
    Tweak {
        id: "web-results",
        title: "Turn off web results in Windows search",
        note: "Takes effect after you sign in again.",
        key: r"Software\Policies\Microsoft\Windows\Explorer",
        value: "DisableSearchBoxSuggestions",
        wanted: 1,
    },
    Tweak {
        id: "widgets",
        title: "Hide Widgets on the taskbar",
        note: "Newer Windows versions protect this setting.",
        key: r"Software\Microsoft\Windows\CurrentVersion\Explorer\Advanced",
        value: "TaskbarDa",
        wanted: 0,
    },
];

/// Shown instead of a switch, because other programs depend on the service.
pub const WINDOWS_SEARCH_GUIDANCE: &str = "WinFinite doesn't need the Windows Search service. If \
    you turn it off in the Services app, searching in Outlook and File Explorer gets slower or \
    stops working. WinFinite never changes it for you.";

/// A registry value of any type, as Windows stores it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RawValue {
    pub kind: u32,
    pub data: Vec<u8>,
}

const DWORD: u32 = 4;

impl RawValue {
    pub fn number(value: u32) -> RawValue {
        RawValue {
            kind: DWORD,
            data: value.to_le_bytes().to_vec(),
        }
    }

    fn describe(&self) -> String {
        match (self.kind, <[u8; 4]>::try_from(self.data.as_slice())) {
            (DWORD, Ok(bytes)) => u32::from_le_bytes(bytes).to_string(),
            _ => format!("{} bytes of type {}", self.data.len(), self.kind),
        }
    }
}

/// Access to `HKEY_CURRENT_USER`.
pub trait Registry {
    fn read(&self, key: &str, value: &str) -> io::Result<Option<RawValue>>;
    fn write(&self, key: &str, value: &str, content: &RawValue) -> io::Result<()>;
    fn remove_value(&self, key: &str, value: &str) -> io::Result<()>;
    fn key_exists(&self, key: &str) -> io::Result<bool>;
    /// Removes a key only if it holds nothing.
    fn remove_empty_key(&self, key: &str) -> io::Result<()>;
}

/// What a tweak replaced.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Saved {
    /// `None` when the value wasn't set.
    before: Option<RawValue>,
    /// Keys that didn't exist, outermost first.
    #[serde(default)]
    new_keys: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum TweakError {
    #[error("Windows doesn't allow programs to change this setting on this version")]
    Protected,
    #[error("Windows changed the setting back")]
    NotKept,
    #[error("the previous value can't be saved, so nothing was changed: {0}")]
    CantSave(String),
    #[error("the setting has been changed by something else since, so it was left alone")]
    ChangedSince,
    #[error("the setting can't be read or written: {0}")]
    Io(io::Error),
}

impl From<io::Error> for TweakError {
    fn from(error: io::Error) -> Self {
        match error.kind() {
            io::ErrorKind::PermissionDenied => TweakError::Protected,
            _ => TweakError::Io(error),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TweakState {
    /// Windows as it is.
    Off,
    /// Already set the same way, but not by this program.
    AlreadySet,
    /// Set by this program and can be undone.
    On,
}

/// The exact change, for people to check first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Preview {
    pub place: String,
    pub before: String,
    pub after: String,
}

/// Applies and undoes tweaks, remembering previous values in a file.
pub struct Tweaks<R> {
    registry: R,
    file: PathBuf,
}

type SavedValues = BTreeMap<String, Saved>;

impl<R: Registry> Tweaks<R> {
    pub fn new(registry: R, folder: &Path) -> Tweaks<R> {
        Tweaks {
            registry,
            file: folder.join("windows-changes.toml"),
        }
    }

    pub fn state(&self, tweak: &Tweak) -> Result<TweakState, TweakError> {
        let is_wanted = self.read(tweak)? == Some(RawValue::number(tweak.wanted));
        let is_ours = self.load()?.contains_key(tweak.id);
        Ok(match (is_wanted, is_ours) {
            (true, true) => TweakState::On,
            (true, false) => TweakState::AlreadySet,
            (false, _) => TweakState::Off,
        })
    }

    pub fn preview(&self, tweak: &Tweak) -> Result<Preview, TweakError> {
        let before = self.read(tweak)?;
        Ok(Preview {
            place: format!(r"HKEY_CURRENT_USER\{}\{}", tweak.key, tweak.value),
            before: before.map_or_else(|| "not set".to_owned(), |value| value.describe()),
            after: tweak.wanted.to_string(),
        })
    }

    pub fn apply(&self, tweak: &Tweak) -> Result<(), TweakError> {
        let wanted = RawValue::number(tweak.wanted);
        let before = self.read(tweak)?;
        if before.as_ref() == Some(&wanted) {
            return Ok(());
        }
        let saved = Saved {
            before,
            new_keys: self.missing_keys(tweak.key)?,
        };
        let mut all = self.load()?;
        all.insert(tweak.id.to_owned(), saved.clone());
        self.store(&all)
            .map_err(|e| TweakError::CantSave(e.to_string()))?;
        let result = self
            .registry
            .write(tweak.key, tweak.value, &wanted)
            .map_err(TweakError::from)
            .and_then(|()| match self.read(tweak)? {
                Some(now) if now == wanted => Ok(()),
                _ => Err(TweakError::NotKept),
            });
        if result.is_err() {
            self.restore(tweak, &saved)?;
            all.remove(tweak.id);
            self.store(&all).map_err(TweakError::Io)?;
        }
        result
    }

    pub fn undo(&self, tweak: &Tweak) -> Result<(), TweakError> {
        let mut all = self.load()?;
        let Some(saved) = all.remove(tweak.id) else {
            return Ok(());
        };
        let changed_since = self.read(tweak)? != Some(RawValue::number(tweak.wanted));
        if !changed_since {
            self.restore(tweak, &saved)?;
        }
        self.store(&all).map_err(TweakError::Io)?;
        if changed_since {
            return Err(TweakError::ChangedSince);
        }
        Ok(())
    }

    fn read(&self, tweak: &Tweak) -> Result<Option<RawValue>, TweakError> {
        Ok(self.registry.read(tweak.key, tweak.value)?)
    }

    fn restore(&self, tweak: &Tweak, saved: &Saved) -> Result<(), TweakError> {
        if self.read(tweak)? != saved.before {
            match &saved.before {
                Some(value) => self.registry.write(tweak.key, tweak.value, value)?,
                None => self.registry.remove_value(tweak.key, tweak.value)?,
            }
        }
        for key in saved.new_keys.iter().rev() {
            if self.registry.key_exists(key)? {
                self.registry.remove_empty_key(key)?;
            }
        }
        Ok(())
    }

    fn missing_keys(&self, key: &str) -> Result<Vec<String>, TweakError> {
        let ends = key.match_indices('\\').map(|(at, _)| at).chain([key.len()]);
        let mut missing = Vec::new();
        for end in ends {
            let key = &key[..end];
            if !missing.is_empty() || !self.registry.key_exists(key)? {
                missing.push(key.to_owned());
            }
        }
        Ok(missing)
    }

    fn load(&self) -> Result<SavedValues, TweakError> {
        match fs::read_to_string(&self.file) {
            Ok(text) => toml::from_str(&text)
                .map_err(|e| TweakError::Io(io::Error::new(io::ErrorKind::InvalidData, e))),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(SavedValues::new()),
            Err(e) => Err(TweakError::Io(e)),
        }
    }

    fn store(&self, all: &SavedValues) -> io::Result<()> {
        let text = toml::to_string(all).map_err(io::Error::other)?;
        if let Some(folder) = self.file.parent() {
            fs::create_dir_all(folder)?;
        }
        let temporary = self.file.with_extension("tmp");
        fs::write(&temporary, text)?;
        fs::rename(temporary, &self.file)
    }
}

#[cfg(windows)]
pub use current_user::CurrentUser;

#[cfg(windows)]
#[allow(unsafe_code)]
mod current_user {
    use super::{RawValue, Registry};
    use std::io;
    use windows::Win32::Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR};
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, RegDeleteKeyW};
    use windows::core::HSTRING;
    use windows_registry::{CURRENT_USER, Type, Value};

    /// The registry of the person using this program.
    #[derive(Debug, Default, Clone, Copy)]
    pub struct CurrentUser;

    impl Registry for CurrentUser {
        fn read(&self, key: &str, value: &str) -> io::Result<Option<RawValue>> {
            let found = optional(CURRENT_USER.open(key).and_then(|key| key.get_value(value)))?;
            Ok(found.map(|found| RawValue {
                kind: found.ty().into(),
                data: found.to_vec(),
            }))
        }

        fn write(&self, key: &str, value: &str, content: &RawValue) -> io::Result<()> {
            let mut raw = Value::from(content.data.as_slice());
            raw.set_ty(Type::from(content.kind));
            let key = CURRENT_USER.create(key).map_err(to_io)?;
            key.set_value(value, &raw).map_err(to_io)
        }

        fn remove_value(&self, key: &str, value: &str) -> io::Result<()> {
            let key = CURRENT_USER.options().write().open(key).map_err(to_io)?;
            key.remove_value(value).map_err(to_io)
        }

        fn key_exists(&self, key: &str) -> io::Result<bool> {
            Ok(optional(CURRENT_USER.open(key))?.is_some())
        }

        fn remove_empty_key(&self, key: &str) -> io::Result<()> {
            let is_empty = {
                let key = CURRENT_USER.open(key).map_err(to_io)?;
                key.keys().map_err(to_io)?.next().is_none()
                    && key.values().map_err(to_io)?.next().is_none()
            };
            if is_empty {
                // SAFETY: the name is null-terminated. Windows refuses if there are subkeys.
                unsafe { RegDeleteKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)) }
                    .ok()
                    .map_err(to_io)?;
            }
            Ok(())
        }
    }

    fn optional<T>(result: windows::core::Result<T>) -> io::Result<Option<T>> {
        match result {
            Ok(found) => Ok(Some(found)),
            Err(e) if WIN32_ERROR::from_error(&e) == Some(ERROR_FILE_NOT_FOUND) => Ok(None),
            Err(e) => Err(to_io(e)),
        }
    }

    /// Keeps the plain Win32 code, from which `io::Error` derives its kind.
    fn to_io(error: windows::core::Error) -> io::Error {
        match WIN32_ERROR::from_error(&error) {
            Some(code) => io::Error::from_raw_os_error(code.0 as i32),
            None => io::Error::other(error),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeSet;

    #[derive(Default, Debug, Clone, PartialEq)]
    struct Hive {
        keys: BTreeSet<String>,
        values: BTreeMap<(String, String), RawValue>,
    }

    #[derive(Default)]
    struct Fake {
        hive: RefCell<Hive>,
        protected: Cell<bool>,
        reverts: Cell<bool>,
    }

    impl Registry for &Fake {
        fn read(&self, key: &str, value: &str) -> io::Result<Option<RawValue>> {
            let place = (key.to_owned(), value.to_owned());
            Ok(self.hive.borrow().values.get(&place).cloned())
        }

        fn write(&self, key: &str, value: &str, content: &RawValue) -> io::Result<()> {
            if self.protected.get() {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let mut hive = self.hive.borrow_mut();
            let parts: Vec<&str> = key.split('\\').collect();
            for count in 1..=parts.len() {
                hive.keys.insert(parts[..count].join("\\"));
            }
            if !self.reverts.get() {
                let place = (key.to_owned(), value.to_owned());
                hive.values.insert(place, content.clone());
            }
            Ok(())
        }

        fn remove_value(&self, key: &str, value: &str) -> io::Result<()> {
            let place = (key.to_owned(), value.to_owned());
            self.hive.borrow_mut().values.remove(&place);
            Ok(())
        }

        fn key_exists(&self, key: &str) -> io::Result<bool> {
            Ok(self.hive.borrow().keys.contains(key))
        }

        fn remove_empty_key(&self, key: &str) -> io::Result<()> {
            let mut hive = self.hive.borrow_mut();
            let below = format!("{key}\\");
            let used = hive.keys.iter().any(|other| other.starts_with(&below))
                || hive.values.keys().any(|(holder, _)| holder == key);
            if !used {
                hive.keys.remove(key);
            }
            Ok(())
        }
    }

    fn tweak(id: &str) -> &'static Tweak {
        TWEAKS.iter().find(|tweak| tweak.id == id).unwrap()
    }

    #[test]
    fn undo_restores_the_exact_state() {
        let folder = tempfile::tempdir().unwrap();
        let fake = Fake::default();
        fake.hive.borrow_mut().keys.insert("Software".to_owned());
        let search = tweak("taskbar-search");
        let odd = RawValue {
            kind: 1,
            data: vec![1, 0, 0],
        };
        (&fake).write(search.key, search.value, &odd).unwrap();
        let original = fake.hive.borrow().clone();
        for tweak in &TWEAKS {
            // A new instance each time stands for a restarted program.
            let tweaks = || Tweaks::new(&fake, folder.path());
            assert_eq!(tweaks().state(tweak).unwrap(), TweakState::Off);
            tweaks().apply(tweak).unwrap();
            tweaks().apply(tweak).unwrap();
            assert_eq!(tweaks().state(tweak).unwrap(), TweakState::On);
            tweaks().undo(tweak).unwrap();
            assert_eq!(*fake.hive.borrow(), original, "{}", tweak.id);
            tweaks().undo(tweak).unwrap();
            assert_eq!(*fake.hive.borrow(), original);
        }
    }

    #[test]
    fn previews_show_the_exact_change() {
        let folder = tempfile::tempdir().unwrap();
        let fake = Fake::default();
        let tweaks = Tweaks::new(&fake, folder.path());
        let widgets = tweak("widgets");
        let preview = tweaks.preview(widgets).unwrap();
        assert!(preview.place.ends_with(r"Advanced\TaskbarDa"));
        assert_eq!(
            (preview.before.as_str(), preview.after.as_str()),
            ("not set", "0")
        );
        (&fake)
            .write(widgets.key, widgets.value, &RawValue::number(1))
            .unwrap();
        assert_eq!(tweaks.preview(widgets).unwrap().before, "1");
    }

    #[test]
    fn blocked_changes_leave_nothing_behind() {
        let folder = tempfile::tempdir().unwrap();
        let fake = Fake::default();
        let tweaks = Tweaks::new(&fake, folder.path());
        fake.protected.set(true);
        assert!(matches!(
            tweaks.apply(&TWEAKS[1]),
            Err(TweakError::Protected)
        ));
        fake.protected.set(false);
        fake.reverts.set(true);
        assert!(matches!(tweaks.apply(&TWEAKS[1]), Err(TweakError::NotKept)));
        assert_eq!(*fake.hive.borrow(), Hive::default());
        assert!(tweaks.load().unwrap().is_empty());
    }

    #[test]
    fn values_changed_by_others_are_left_alone() {
        let folder = tempfile::tempdir().unwrap();
        let fake = Fake::default();
        let tweaks = Tweaks::new(&fake, folder.path());
        let search = tweak("taskbar-search");
        let theirs = RawValue::number(search.wanted);
        (&fake).write(search.key, search.value, &theirs).unwrap();
        assert_eq!(tweaks.state(search).unwrap(), TweakState::AlreadySet);
        tweaks.apply(search).unwrap();
        tweaks.undo(search).unwrap();
        assert_eq!(
            (&fake).read(search.key, search.value).unwrap(),
            Some(theirs)
        );

        let widgets = tweak("widgets");
        tweaks.apply(widgets).unwrap();
        let later = RawValue::number(7);
        (&fake).write(widgets.key, widgets.value, &later).unwrap();
        assert!(matches!(
            tweaks.undo(widgets),
            Err(TweakError::ChangedSince)
        ));
        assert_eq!(
            (&fake).read(widgets.key, widgets.value).unwrap(),
            Some(later)
        );
    }
}
