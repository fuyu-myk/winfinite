use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::Path;
use std::{fs, io};

/// Reads a TOML file. A missing one counts as empty. A damaged one is set aside, so that the
/// next save doesn't destroy it, and reported.
pub fn load<T: DeserializeOwned + Default>(path: &Path) -> (T, Option<String>) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (T::default(), None),
        Err(e) => return (T::default(), Some(e.to_string())),
    };
    match toml::from_str(&text) {
        Ok(value) => (value, None),
        Err(error) => {
            let aside = path.with_extension("damaged.toml");
            let kept = match fs::rename(path, &aside) {
                Ok(()) => format!("It was kept as {}.", aside.display()),
                Err(e) => format!("It couldn't be set aside: {e}."),
            };
            let reason = format!("{} can't be read. {kept} {error}", path.display());
            (T::default(), Some(reason))
        }
    }
}

pub fn save<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let text = toml::to_string(value).map_err(io::Error::other)?;
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, text)?;
    fs::rename(temporary, path)
}
