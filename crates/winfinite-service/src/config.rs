use serde::{Deserialize, Serialize};
use std::path::Path;
use std::time::Duration;
use std::{fs, io};

pub const CONFIG_FILE: &str = "service.toml";
pub const LOG_FILE: &str = "service.log";

const MAX_IDLE_MINUTES: u32 = 24 * 60;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ServiceConfig {
    pub idle_minutes: u32,
    /// Starts with Windows and never exits by itself.
    pub always_on: bool,
    /// Drives to index in addition to fixed NTFS drives, such as `E:\`.
    pub extra_drives: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("the service settings can't be read or written: {0}")]
    Io(#[from] io::Error),
    #[error("the service settings are damaged: {0}")]
    Syntax(#[from] toml::de::Error),
    #[error("the idle time must be between 1 minute and {MAX_IDLE_MINUTES} minutes")]
    IdleMinutes,
    #[error("\"{0}\" is not a drive such as E:")]
    Drive(String),
    #[error("the service settings can't be saved: {0}")]
    Format(#[from] toml::ser::Error),
}

impl Default for ServiceConfig {
    fn default() -> Self {
        ServiceConfig {
            idle_minutes: 5,
            always_on: false,
            extra_drives: Vec::new(),
        }
    }
}

impl ServiceConfig {
    /// A missing file means default settings.
    pub fn load(path: &Path) -> Result<ServiceConfig, ConfigError> {
        match fs::read_to_string(path) {
            Ok(text) => toml::from_str::<ServiceConfig>(&text)?.checked(),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(ServiceConfig::default()),
            Err(e) => Err(e.into()),
        }
    }

    pub fn save(&self, path: &Path) -> Result<(), ConfigError> {
        let text = toml::to_string(&self.clone().checked()?)?;
        let temporary = path.with_extension("tmp");
        fs::write(&temporary, text)?;
        fs::rename(&temporary, path)?;
        Ok(())
    }

    /// Validates the values and writes drives as `E:\`.
    pub fn checked(mut self) -> Result<ServiceConfig, ConfigError> {
        if !(1..=MAX_IDLE_MINUTES).contains(&self.idle_minutes) {
            return Err(ConfigError::IdleMinutes);
        }
        self.extra_drives = self
            .extra_drives
            .iter()
            .map(|drive| drive_root(drive).ok_or_else(|| ConfigError::Drive(drive.clone())))
            .collect::<Result<_, _>>()?;
        self.extra_drives.sort();
        self.extra_drives.dedup();
        Ok(self)
    }

    /// `None` when always on.
    pub fn idle_timeout(&self) -> Option<Duration> {
        (!self.always_on).then(|| Duration::from_secs(u64::from(self.idle_minutes) * 60))
    }
}

fn drive_root(drive: &str) -> Option<String> {
    let letter = match drive.as_bytes() {
        [letter] | [letter, b':'] | [letter, b':', b'\\' | b'/'] => *letter,
        _ => return None,
    };
    letter
        .is_ascii_alphabetic()
        .then(|| format!("{}:\\", char::from(letter.to_ascii_uppercase())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_survive_a_round_trip_in_normal_form() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE);
        assert_eq!(
            ServiceConfig::load(&path).unwrap(),
            ServiceConfig::default()
        );
        let config = ServiceConfig {
            idle_minutes: 20,
            always_on: true,
            extra_drives: ["f:", "E", "f:\\"].map(String::from).to_vec(),
        };
        config.save(&path).unwrap();
        let loaded = ServiceConfig::load(&path).unwrap();
        assert_eq!(loaded.extra_drives, [r"E:\", r"F:\"]);
        assert_eq!(loaded.idle_timeout(), None);
    }

    #[test]
    fn bad_settings_are_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(CONFIG_FILE);
        for text in [
            "idle_minutes = 0",
            "idle_minutes = 100000",
            "extra_drives = ['\\\\server\\share']",
            "extra_drives = ['1:']",
            "surprise = 1",
            "idle_minutes = ",
        ] {
            fs::write(&path, text).unwrap();
            assert!(ServiceConfig::load(&path).is_err(), "{text}");
        }
    }
}
