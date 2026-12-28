use crate::island::Tab;
use crate::{dock, store, widget};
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
    /// Shows the clock, music and timers at the top of the desktop, and opens the search there.
    pub island: bool,
    pub backend: Backend,
    /// Treats hiragana and katakana as the same.
    pub fold_kana: bool,
    /// Programs that get the hotkey for themselves while they are in front.
    pub paused_apps: Vec<String>,
    /// Ranks things higher that were opened before.
    pub remember_opened: bool,
    /// What was last chosen here. The service keeps its own copy, which only administrators can
    /// change.
    pub service: ServiceChoice,
    pub pages: Pages,
    #[serde(deserialize_with = "widget::read_choices")]
    pub widgets: widget::Choices,
    #[serde(deserialize_with = "dock::options::read")]
    pub dock: dock::options::Options,
}

/// What the open island offers.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pages {
    #[serde(deserialize_with = "store::read_known")]
    pub hidden: Vec<Tab>,
    /// Opens the island without a click.
    pub opens_on_hover: bool,
    /// Remembers what is copied until the program ends, and pinned entries for longer.
    pub keeps_clipboard: bool,
    /// Reads the notifications that Windows holds.
    pub shows_notifications: bool,
    /// Asks lrclib.net for the lyrics of what plays.
    pub finds_lyrics: bool,
    /// A folder with `.lrc` files.
    pub lyrics_folder: String,
}

/// One change to [`Pages`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PageChoice {
    Show(Tab, bool),
    OpenOnHover(bool),
    KeepClipboard(bool),
    ShowNotifications(bool),
    FindLyrics(bool),
    LyricsFolder(String),
}

impl Pages {
    pub fn shown(&self) -> Vec<Tab> {
        let is_shown = |tab: &Tab| !self.hidden.contains(tab);
        Tab::ALL.into_iter().filter(is_shown).collect()
    }

    pub fn choose(&mut self, choice: PageChoice) {
        match choice {
            PageChoice::Show(tab, is_shown) => {
                self.hidden.retain(|hidden| *hidden != tab);
                if !is_shown {
                    self.hidden.push(tab);
                }
            }
            PageChoice::OpenOnHover(wanted) => self.opens_on_hover = wanted,
            PageChoice::KeepClipboard(wanted) => self.keeps_clipboard = wanted,
            PageChoice::ShowNotifications(wanted) => self.shows_notifications = wanted,
            PageChoice::FindLyrics(wanted) => self.finds_lyrics = wanted,
            PageChoice::LyricsFolder(folder) => self.lyrics_folder = folder,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct ServiceChoice {
    pub idle_minutes: u32,
    pub always_on: bool,
    /// Drives separated by commas, such as `E:, F:`.
    pub extra_drives: String,
}

impl Default for ServiceChoice {
    fn default() -> Self {
        ServiceChoice {
            idle_minutes: 5,
            always_on: false,
            extra_drives: String::new(),
        }
    }
}

impl ServiceChoice {
    /// Arguments for `winfinite.exe` that make the service follow this choice.
    pub fn arguments(&self) -> Result<Vec<String>, String> {
        let mut drives = Vec::new();
        for drive in self
            .extra_drives
            .split([',', ' '])
            .filter(|part| !part.is_empty())
        {
            let letter = drive.trim_end_matches(['\\', ':']);
            match letter.as_bytes() {
                [letter] if letter.is_ascii_alphabetic() => {
                    drives.push(format!("{}:", letter.to_ascii_uppercase() as char));
                }
                _ => return Err(format!("\"{drive}\" isn't a drive such as E:")),
            }
        }
        let drives = if drives.is_empty() {
            "none".to_owned()
        } else {
            drives.join(",")
        };
        let arguments = [
            "service",
            "configure",
            "--idle-minutes",
            &self.idle_minutes.to_string(),
            "--always-on",
            &self.always_on.to_string(),
            "--extra-drives",
            &drives,
        ];
        Ok(arguments.map(str::to_owned).to_vec())
    }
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
            island: true,
            backend: Backend::default(),
            fold_kana: false,
            paused_apps: Vec::new(),
            remember_opened: true,
            service: ServiceChoice::default(),
            pages: Pages::default(),
            widgets: widget::Choices::new(),
            dock: dock::options::Options::default(),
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
    use crate::widget::{Choice, Kind, Place};

    #[test]
    fn settings_survive_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new folder").join("settings.toml");
        assert_eq!(store::load(&path), (Settings::default(), None));
        let place = Place {
            x: -1200,
            y: 40,
            scale: 150,
            screen: (-1920, 0, 1920, 1040),
        };
        let changed = Settings {
            hotkey: "Ctrl+Space".parse().unwrap(),
            backend: Backend::Everything,
            paused_apps: vec!["Discord".to_owned()],
            pages: Pages {
                hidden: vec![Tab::Timer],
                opens_on_hover: true,
                keeps_clipboard: true,
                shows_notifications: true,
                finds_lyrics: true,
                lyrics_folder: "D:\\Lyrics".to_owned(),
            },
            widgets: Kind::ALL
                .into_iter()
                .zip([None, Some(place)].into_iter().cycle())
                .map(|(kind, place)| (kind, Choice { is_on: true, place }))
                .collect(),
            ..Settings::default()
        };
        store::save(&path, &changed).unwrap();
        assert_eq!(store::load(&path), (changed, None));
        std::fs::write(&path, "theme = \"slate\"\nunknown = 1").unwrap();
        let (partial, error) = store::load::<Settings>(&path);
        assert_eq!((partial.theme.as_str(), error), ("slate", None));
    }

    #[test]
    fn pages_can_be_hidden_and_shown_again() {
        let mut pages = Pages::default();
        assert_eq!(pages.shown(), Tab::ALL);
        pages.choose(PageChoice::Show(Tab::Shelf, false));
        pages.choose(PageChoice::Show(Tab::Shelf, false));
        assert!(!pages.shown().contains(&Tab::Shelf));
        pages.choose(PageChoice::Show(Tab::Shelf, true));
        assert_eq!(pages, Pages::default());
        let newer = "[pages]\nhidden = [\"music\", \"weather\"]";
        let read: Settings = toml::from_str(newer).unwrap();
        assert_eq!(read.pages.hidden, [Tab::Music]);
    }

    #[test]
    fn widgets_from_another_version_are_skipped() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.toml");
        let text = "remember_opened = false\n[widgets.weather]\nis_on = true\n[widgets.clock]\nis_on = true";
        std::fs::write(&path, text).unwrap();
        let (settings, error) = store::load::<Settings>(&path);
        assert_eq!((settings.remember_opened, error), (false, None));
        assert_eq!(
            settings.widgets.into_keys().collect::<Vec<_>>(),
            [Kind::Clock]
        );
    }

    #[test]
    fn a_damaged_dock_costs_no_other_setting() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("settings.toml");
        for text in ["dock = 3", "[dock]\nicon = \"big\"\npins = 4\nedge = [1]"] {
            std::fs::write(&path, format!("theme = \"slate\"\n{text}")).unwrap();
            let (settings, error) = store::load::<Settings>(&path);
            assert_eq!((settings.theme.as_str(), error), ("slate", None));
            assert_eq!(settings.dock.icon, 30);
        }
    }

    #[test]
    fn drives_are_checked_before_they_reach_the_service() {
        let arguments = |drives: &str| {
            let choice = ServiceChoice {
                extra_drives: drives.to_owned(),
                ..ServiceChoice::default()
            };
            choice.arguments().map(|list| list.last().unwrap().clone())
        };
        assert_eq!(arguments(""), Ok("none".to_owned()));
        assert_eq!(arguments("e:, F:\\ g"), Ok("E:,F:,G:".to_owned()));
        for wrong in ["EE:", "E:&calc", "1:", "\"", "\\\\server"] {
            assert!(arguments(wrong).is_err(), "{wrong}");
        }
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
