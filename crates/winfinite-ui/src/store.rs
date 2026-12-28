use serde::de::value::{Error, StringDeserializer};
use serde::de::{DeserializeOwned, IntoDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeSet;
use std::io::ErrorKind::{InvalidData, NotFound};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use std::{fs, io, thread};

/// Files that exist but couldn't be read. Saving would destroy what is in them.
static UNREADABLE: Mutex<BTreeSet<PathBuf>> = Mutex::new(BTreeSet::new());

/// Reads a TOML file. A missing one counts as empty. A damaged one is set aside, so that the
/// next save doesn't destroy it, and reported.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> (T, Option<String>) {
    let error = match read(path) {
        Ok(text) => match toml::from_str(&text) {
            Ok(value) => return (value, None),
            Err(error) => error.to_string(),
        },
        Err(e) if e.kind() == NotFound => return (T::default(), None),
        Err(e) => e.to_string(),
    };
    let aside = path.with_extension("damaged.toml");
    let kept = match fs::rename(path, &aside) {
        Ok(()) => format!("It was kept as {}.", aside.display()),
        Err(e) => {
            let mut unreadable = UNREADABLE.lock().unwrap_or_else(PoisonError::into_inner);
            unreadable.insert(path.to_owned());
            format!("It couldn't be set aside: {e}. Nothing is saved there until the next start.")
        }
    };
    let reason = format!("{} can't be read. {kept} {error}", path.display());
    (T::default(), Some(reason))
}

/// Backups and virus scanners may use a file for a moment.
fn read(path: &Path) -> io::Result<String> {
    for _ in 0..5 {
        match fs::read_to_string(path) {
            Err(e) if !matches!(e.kind(), NotFound | InvalidData) => {
                thread::sleep(Duration::from_millis(40));
            }
            result => return result,
        }
    }
    fs::read_to_string(path)
}

/// Reads a list of names. Those that only another version knows are left out.
pub fn read_known<'de, D: Deserializer<'de>, T: DeserializeOwned>(
    source: D,
) -> Result<Vec<T>, D::Error> {
    let known = |name: String| {
        let name: StringDeserializer<Error> = name.into_deserializer();
        T::deserialize(name).ok()
    };
    let names = Vec::<String>::deserialize(source)?;
    Ok(names.into_iter().filter_map(known).collect())
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let unreadable = UNREADABLE.lock().unwrap_or_else(PoisonError::into_inner);
    if unreadable.contains(path) {
        return Err(io::Error::other("it couldn't be read at the start"));
    }
    drop(unreadable);
    let text = toml::to_string(value).map_err(io::Error::other)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text)?;
    fs::rename(temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    type Values = BTreeMap<String, u32>;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("winfinite-store-{name}"));
        fs::remove_dir_all(&folder).ok();
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_damaged_file_is_set_aside() {
        let folder = folder("damaged");
        let path = folder.join("values.toml");
        for content in [&b"a = "[..], b"a = 1 # \xfcber", b"\xff\xfea\0=\x001\0"] {
            fs::write(&path, content).unwrap();
            let (values, error) = load::<Values>(&path);
            assert!(values.is_empty() && error.is_some());
            let kept = fs::read(folder.join("values.damaged.toml")).unwrap();
            assert_eq!(kept, content);
            save(&path, &Values::from([("b".to_owned(), 2)])).unwrap();
            assert_eq!(load::<Values>(&path).0["b"], 2);
        }
    }

    #[test]
    fn a_file_that_nobody_can_read_or_move_is_left_alone() {
        let folder = folder("locked");
        let path = folder.join("values.toml");
        // Neither a file nor movable, because its new place is taken.
        fs::create_dir_all(path.join("inside")).unwrap();
        fs::create_dir_all(folder.join("values.damaged.toml/taken")).unwrap();
        assert!(load::<Values>(&path).1.is_some());
        fs::remove_dir_all(&path).unwrap();
        fs::write(&path, "a = 1").unwrap();
        assert!(save(&path, &Values::new()).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "a = 1");
    }
}
