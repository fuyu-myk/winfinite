use serde::{Deserialize, Serialize};
use winfinite_core::DISPLAY_NAME;
use winfinite_platform::hotkey::Hotkey;
use winfinite_theme::Library;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub hotkey: Hotkey,
    pub theme: String,
    /// Used while Windows is set to light colours, if `match_windows` is on.
    pub light_theme: String,
    pub match_windows: bool,
    pub backend: Backend,
    /// Treats hiragana and katakana as the same.
    pub fold_kana: bool,
    /// Programs that get the hotkey for themselves while they are in front.
    pub paused_apps: Vec<String>,
    /// Ranks things higher that were opened before.
    pub remember_opened: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Backend {
    #[default]
    BuiltIn,
    Everything,
}

impl Backend {
    pub const ALL: [Backend; 2] = [Backend::BuiltIn, Backend::Everything];
}

impl std::fmt::Display for Backend {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Backend::BuiltIn => write!(f, "{DISPLAY_NAME} index"),
            Backend::Everything => f.write_str("Everything (installed separately)"),
        }
    }
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            hotkey: Hotkey::default(),
            theme: Library::DEFAULT.to_owned(),
            light_theme: "daylight".to_owned(),
            match_windows: false,
            backend: Backend::default(),
            fold_kana: false,
            paused_apps: Vec::new(),
            remember_opened: true,
        }
    }
}

impl Settings {
    pub fn theme_id(&self, prefers_dark: bool) -> &str {
        if self.match_windows && !prefers_dark {
            &self.light_theme
        } else {
            &self.theme
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store;

    #[test]
    fn settings_survive_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new folder").join("settings.toml");
        assert_eq!(store::load(&path), (Settings::default(), None));
        let changed = Settings {
            hotkey: "Ctrl+Space".parse().unwrap(),
            backend: Backend::Everything,
            paused_apps: vec!["Discord".to_owned()],
            ..Settings::default()
        };
        store::save(&path, &changed).unwrap();
        assert_eq!(store::load(&path), (changed, None));
        std::fs::write(&path, "theme = \"slate\"\nunknown = 1").unwrap();
        let (partial, error) = store::load::<Settings>(&path);
        assert_eq!((partial.theme.as_str(), error), ("slate", None));
    }

    #[test]
    fn damaged_settings_are_kept_and_reported() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.toml");
        std::fs::write(&path, "hotkey = \"A\"").unwrap();
        let (settings, error) = store::load::<Settings>(&path);
        assert_eq!(settings, Settings::default());
        assert!(error.unwrap().contains("damaged"));
        let aside = folder.path().join("settings.damaged.toml");
        assert_eq!(std::fs::read_to_string(aside).unwrap(), "hotkey = \"A\"");
    }

    #[test]
    fn the_light_theme_is_only_used_when_asked_for() {
        let mut settings = Settings::default();
        assert_eq!(settings.theme_id(false), "midnight");
        settings.match_windows = true;
        assert_eq!(settings.theme_id(false), "daylight");
        assert_eq!(settings.theme_id(true), "midnight");
    }
}
