//! The state of the settings window. Anything that reaches outside it is returned as an [`Effect`].

use crate::dock;
use crate::settings::{Backend, PageChoice, ServiceChoice, Settings};
use crate::widget::Kind;
use std::path::{Path, PathBuf};
use winfinite_platform::hotkey::Hotkey;
use winfinite_platform::tweaks::{Preview, TWEAKS, Tweak, TweakState};
use winfinite_theme::{COLOR_SLOTS, Library, LibraryError, NUMBERS, Surface, Theme, ThemeInfo};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Tab {
    #[default]
    General,
    Look,
    Island,
    Desktop,
    Dock,
    Files,
    Windows,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::General,
        Tab::Look,
        Tab::Island,
        Tab::Desktop,
        Tab::Dock,
        Tab::Files,
        Tab::Windows,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Look => "Look",
            Tab::Island => "Island",
            Tab::Desktop => "Widgets",
            Tab::Dock => "Dock",
            Tab::Files => "Files",
            Tab::Windows => "Windows",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Event {
    Tab(Tab),
    HotkeyTyped(String),
    HotkeyChosen(Hotkey),
    HotkeySubmitted,
    PausedAppTyped(String),
    PausedAppAdded,
    PausedAppRemoved(usize),
    StartWithWindows(bool),
    RememberOpened(bool),
    ClearHistory,
    Backend(Backend),
    FoldKana(bool),
    IdleMinutes(u32),
    AlwaysOn(bool),
    ExtraDrives(String),
    ApplyService,
    Theme(ThemeChoice),
    LightTheme(ThemeChoice),
    MatchWindows(bool),
    Island(bool),
    Page(PageChoice),
    PickLyricsFolder,
    Widget(Kind, bool),
    Dock(dock::page::Event),
    ThemeName(String),
    ThemeFont(String),
    Surface(Surface),
    Number(usize, f32),
    Color(usize, String),
    SaveTheme,
    RevertTheme,
    ImportTheme,
    ExportTheme,
    /// The file dialog was closed.
    ImportFrom(Option<PathBuf>),
    ExportTo(Option<PathBuf>),
    ShowTweak(&'static str),
    Tweak(&'static str, bool),
    /// Asks before everything is deleted, or takes the question back.
    AskCleanUp(bool),
    CleanUp,
    /// Clicks inside the preview do nothing.
    Ignored,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Effect {
    None,
    /// The settings changed and should be saved and applied.
    Changed,
    /// As above, and the theme should be read from its file again.
    ThemeSaved,
    Hotkey(Hotkey),
    /// The theme being edited changed.
    Preview,
    StartWithWindows(bool),
    ClearHistory,
    ConfigureService(Vec<String>),
    PickImport,
    PickExport,
    PickLyricsFolder,
    Tweak(&'static str, bool),
    CleanUp,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeChoice {
    pub id: String,
    pub name: String,
}

impl std::fmt::Display for ThemeChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.name)
    }
}

impl From<ThemeInfo> for ThemeChoice {
    fn from(theme: ThemeInfo) -> Self {
        ThemeChoice {
            id: theme.id,
            name: theme.name,
        }
    }
}

/// A theme that is being edited.
#[derive(Debug, Clone, PartialEq)]
pub struct Draft {
    pub id: String,
    pub theme: Theme,
    /// What was typed, which may not be a colour yet.
    pub colors: Vec<String>,
    pub is_changed: bool,
}

impl Draft {
    pub fn new(id: &str, theme: Theme) -> Draft {
        Draft {
            id: id.to_owned(),
            colors: COLOR_SLOTS
                .iter()
                .map(|slot| (slot.get)(&theme.colors).to_string())
                .collect(),
            theme,
            is_changed: false,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub text: String,
    pub is_error: bool,
}

/// One optional change to Windows as shown on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TweakRow {
    pub tweak: &'static Tweak,
    pub state: Result<(TweakState, Preview), String>,
}

pub struct Page {
    pub tab: Tab,
    pub hotkey: String,
    pub paused_app: String,
    /// What was typed, which may not be a colour yet.
    pub dock_color: String,
    pub starts_with_windows: bool,
    /// It is switched off in the startup list of Windows, which counts more.
    pub is_start_blocked: bool,
    pub service: ServiceChoice,
    pub themes: Vec<ThemeChoice>,
    pub draft: Draft,
    pub tweaks: Vec<TweakRow>,
    /// The tweak whose exact change is shown, waiting for a yes.
    pub asking: Option<&'static str>,
    /// Waiting for a yes before everything is deleted.
    pub is_cleaning_up: bool,
    pub notice: Option<Notice>,
}

impl Page {
    pub fn new(settings: &Settings, library: &Library, draft: Draft) -> Page {
        Page {
            tab: Tab::default(),
            hotkey: settings.hotkey.to_string(),
            paused_app: String::new(),
            dock_color: settings.dock.color.map(String::from).unwrap_or_default(),
            starts_with_windows: false,
            is_start_blocked: false,
            service: settings.service.clone(),
            themes: list(library),
            draft,
            tweaks: Vec::new(),
            asking: None,
            is_cleaning_up: false,
            notice: None,
        }
    }

    pub fn tell(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            is_error: false,
        });
    }

    pub fn complain(&mut self, text: impl Into<String>) {
        self.notice = Some(Notice {
            text: text.into(),
            is_error: true,
        });
    }

    pub fn update(&mut self, event: Event, settings: &mut Settings, library: &Library) -> Effect {
        self.notice = None;
        match event {
            Event::Tab(tab) => {
                self.tab = tab;
                self.asking = None;
                self.is_cleaning_up = false;
                Effect::None
            }
            Event::HotkeyTyped(text) => {
                self.hotkey = text;
                Effect::None
            }
            Event::HotkeyChosen(hotkey) => {
                self.hotkey = hotkey.to_string();
                Effect::Hotkey(hotkey)
            }
            Event::HotkeySubmitted => match self.hotkey.parse() {
                Ok(hotkey) => Effect::Hotkey(hotkey),
                Err(e) => self.refuse(e.to_string()),
            },
            Event::PausedAppTyped(text) => {
                self.paused_app = text;
                Effect::None
            }
            Event::PausedAppAdded => self.add_paused_app(settings),
            Event::PausedAppRemoved(index) => {
                if index < settings.paused_apps.len() {
                    settings.paused_apps.remove(index);
                }
                Effect::Changed
            }
            Event::StartWithWindows(wanted) => Effect::StartWithWindows(wanted),
            Event::Island(wanted) => changed(&mut settings.island, wanted),
            Event::Page(choice) => {
                settings.pages.choose(choice);
                Effect::Changed
            }
            Event::PickLyricsFolder => Effect::PickLyricsFolder,
            Event::Widget(kind, wanted) => {
                changed(&mut settings.widgets.entry(kind).or_default().is_on, wanted)
            }
            Event::Dock(event) => {
                if dock::page::update(event, &mut settings.dock, &mut self.dock_color) {
                    Effect::Changed
                } else {
                    Effect::None
                }
            }
            Event::RememberOpened(wanted) => changed(&mut settings.remember_opened, wanted),
            Event::ClearHistory => Effect::ClearHistory,
            Event::Backend(backend) => changed(&mut settings.backend, backend),
            Event::FoldKana(wanted) => changed(&mut settings.fold_kana, wanted),
            Event::IdleMinutes(minutes) => {
                self.service.idle_minutes = minutes;
                Effect::None
            }
            Event::AlwaysOn(wanted) => {
                self.service.always_on = wanted;
                Effect::None
            }
            Event::ExtraDrives(text) => {
                self.service.extra_drives = text;
                Effect::None
            }
            Event::ApplyService => match self.service.arguments() {
                Ok(arguments) => Effect::ConfigureService(arguments),
                Err(e) => self.refuse(e),
            },
            Event::ShowTweak(id) => {
                self.asking = Some(id);
                Effect::None
            }
            Event::Tweak(id, wanted) => {
                self.asking = None;
                Effect::Tweak(id, wanted)
            }
            Event::AskCleanUp(is_asking) => {
                self.is_cleaning_up = is_asking;
                Effect::None
            }
            Event::CleanUp => {
                self.is_cleaning_up = false;
                Effect::CleanUp
            }
            Event::Ignored => Effect::None,
            theme_event => self.update_theme(theme_event, settings, library),
        }
    }

    fn update_theme(&mut self, event: Event, settings: &mut Settings, library: &Library) -> Effect {
        match event {
            Event::Theme(choice) => changed(&mut settings.theme, choice.id),
            Event::LightTheme(choice) => changed(&mut settings.light_theme, choice.id),
            Event::MatchWindows(wanted) => changed(&mut settings.match_windows, wanted),
            Event::ThemeName(name) => self.edit(|theme| theme.name = name),
            Event::ThemeFont(font) => self.edit(|theme| theme.text.font = font),
            Event::Surface(surface) => self.edit(|theme| theme.surface = surface),
            Event::Number(index, value) => match NUMBERS.get(index) {
                Some(number) => self.edit(|theme| (number.set)(theme, value)),
                None => Effect::None,
            },
            Event::Color(index, text) => self.edit_color(index, text),
            Event::SaveTheme => self.save_theme(settings, library),
            Event::RevertTheme => Effect::ThemeSaved,
            Event::ImportTheme => Effect::PickImport,
            Event::ExportTheme => Effect::PickExport,
            Event::ImportFrom(Some(file)) => match library.import(&file) {
                Ok(id) => {
                    self.themes = list(library);
                    self.tell("The theme was imported.");
                    changed(&mut settings.theme, id)
                }
                Err(e) => self.refuse(e.to_string()),
            },
            Event::ExportTo(Some(file)) => match self.export(&file) {
                Ok(()) => {
                    self.tell(format!("The theme was saved as {}.", file.display()));
                    Effect::None
                }
                Err(e) => self.refuse(e.to_string()),
            },
            _ => Effect::None,
        }
    }

    fn refuse(&mut self, text: String) -> Effect {
        self.complain(text);
        Effect::None
    }

    fn add_paused_app(&mut self, settings: &mut Settings) -> Effect {
        let app = std::mem::take(&mut self.paused_app).trim().to_owned();
        if app.is_empty() || settings.paused_apps.contains(&app) {
            return Effect::None;
        }
        settings.paused_apps.push(app);
        Effect::Changed
    }

    fn edit(&mut self, edit: impl FnOnce(&mut Theme)) -> Effect {
        edit(&mut self.draft.theme);
        self.draft.is_changed = true;
        Effect::Preview
    }

    fn edit_color(&mut self, index: usize, text: String) -> Effect {
        let (Some(slot), Some(typed)) = (COLOR_SLOTS.get(index), self.draft.colors.get_mut(index))
        else {
            return Effect::None;
        };
        let color = text.parse();
        *typed = text;
        match color {
            Ok(color) => self.edit(|theme| (slot.set)(&mut theme.colors, color)),
            Err(_) => Effect::None,
        }
    }

    /// Built-in themes stay as they are: changes to them become a new theme.
    fn save_theme(&mut self, settings: &mut Settings, library: &Library) -> Effect {
        let is_own = library
            .list()
            .iter()
            .any(|theme| theme.id == self.draft.id && !theme.is_builtin);
        let original = library.load(&self.draft.id).map(|theme| theme.name);
        let mut theme = self.draft.theme.clone();
        // An own theme that can't be read was replaced by a default one. Its file is kept, because
        // it may only have a typo.
        let id = if is_own && original.is_ok() {
            self.draft.id.clone()
        } else {
            if original.is_ok_and(|name| name == theme.name) {
                theme.name = format!("My {}", theme.name);
            }
            library.unused_id(&theme.name)
        };
        if let Err(e) = library.save(&id, &theme) {
            return self.refuse(e.to_string());
        }
        self.themes = list(library);
        self.tell(format!("Saved as \"{}\".", theme.name));
        if settings.light_theme == self.draft.id && settings.theme != self.draft.id {
            settings.light_theme = id;
        } else {
            settings.theme = id;
        }
        Effect::ThemeSaved
    }

    fn export(&self, file: &Path) -> Result<(), LibraryError> {
        let text = self.draft.theme.clone().checked()?.to_toml()?;
        Ok(std::fs::write(file, text)?)
    }

    pub fn tweak(id: &str) -> Option<&'static Tweak> {
        TWEAKS.iter().find(|tweak| tweak.id == id)
    }
}

fn changed<T>(place: &mut T, value: T) -> Effect {
    *place = value;
    Effect::Changed
}

fn list(library: &Library) -> Vec<ThemeChoice> {
    library.list().into_iter().map(ThemeChoice::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{Place, is_on};

    struct Fixture {
        _folder: tempfile::TempDir,
        library: Library,
        settings: Settings,
        page: Page,
    }

    impl Fixture {
        fn new() -> Fixture {
            let folder = tempfile::tempdir().unwrap();
            let library = Library::new(folder.path().join("themes"));
            let settings = Settings::default();
            let theme = library.load(&settings.theme).unwrap();
            let draft = Draft::new(&settings.theme, theme);
            let page = Page::new(&settings, &library, draft);
            Fixture {
                _folder: folder,
                library,
                settings,
                page,
            }
        }

        fn send(&mut self, event: Event) -> Effect {
            self.page.update(event, &mut self.settings, &self.library)
        }

        fn has_error(&self) -> bool {
            self.page
                .notice
                .as_ref()
                .is_some_and(|notice| notice.is_error)
        }
    }

    #[test]
    fn editing_a_built_in_theme_makes_a_copy() {
        let mut fixture = Fixture::new();
        let opacity = NUMBERS.iter().position(|n| n.name == "opacity").unwrap();
        assert_eq!(fixture.send(Event::Number(opacity, 0.5)), Effect::Preview);
        assert_eq!(fixture.send(Event::Color(3, "#ff".into())), Effect::None);
        assert_eq!(
            fixture.send(Event::Color(3, "#ff8800".into())),
            Effect::Preview
        );
        assert_eq!(fixture.send(Event::SaveTheme), Effect::ThemeSaved);
        assert_eq!(fixture.settings.theme, "my-midnight");
        let saved = fixture.library.load("my-midnight").unwrap();
        assert_eq!((saved.name.as_str(), saved.opacity), ("My Midnight", 0.5));
        assert_eq!(saved.colors.accent.to_string(), "#ff8800");
        assert_ne!(fixture.library.load("midnight").unwrap().opacity, 0.5);

        fixture.page.draft = Draft::new("my-midnight", saved);
        fixture.send(Event::Number(opacity, 0.9));
        fixture.send(Event::SaveTheme);
        assert_eq!(fixture.settings.theme, "my-midnight");
        assert_eq!(fixture.library.load("my-midnight").unwrap().opacity, 0.9);
    }

    #[test]
    fn a_theme_file_with_a_mistake_is_not_overwritten() {
        let mut fixture = Fixture::new();
        let file = fixture.library.path("handmade");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(&file, "opacity = oops").unwrap();
        let (theme, error) = fixture.library.load_or_default("handmade");
        assert!(error.is_some());
        fixture.settings.theme = "handmade".to_owned();
        fixture.page.draft = Draft::new("handmade", theme);
        fixture.send(Event::Number(0, NUMBERS[0].min));
        assert_eq!(fixture.send(Event::SaveTheme), Effect::ThemeSaved);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "opacity = oops");
        assert_ne!(fixture.settings.theme, "handmade");
    }

    #[test]
    fn themes_travel_as_single_files() {
        let mut fixture = Fixture::new();
        let file = fixture.library.folder().with_file_name("Sunset.toml");
        fixture.send(Event::ThemeName("Sunset".into()));
        fixture.send(Event::ExportTo(Some(file.clone())));
        assert!(!fixture.has_error());
        assert_eq!(
            fixture.send(Event::ImportFrom(Some(file.clone()))),
            Effect::Changed
        );
        assert_eq!(fixture.settings.theme, "sunset");
        std::fs::write(&file, "surface = \"glass\"").unwrap();
        fixture.send(Event::ImportFrom(Some(file)));
        assert!(fixture.has_error());
        assert_eq!(fixture.settings.theme, "sunset");
    }

    #[test]
    fn mistakes_are_explained_and_change_nothing() {
        let mut fixture = Fixture::new();
        fixture.send(Event::HotkeyTyped("Alt".into()));
        assert_eq!(fixture.send(Event::HotkeySubmitted), Effect::None);
        assert!(fixture.has_error());
        fixture.send(Event::HotkeyTyped("ctrl+space".into()));
        let hotkey = "Ctrl+Space".parse().unwrap();
        assert_eq!(fixture.send(Event::HotkeySubmitted), Effect::Hotkey(hotkey));
        fixture.send(Event::ExtraDrives("E:, somewhere".into()));
        assert_eq!(fixture.send(Event::ApplyService), Effect::None);
        assert!(fixture.has_error());
        assert_eq!(fixture.settings, Settings::default());
    }

    #[test]
    fn widgets_keep_their_place_while_they_are_off() {
        let mut fixture = Fixture::new();
        assert_eq!(
            fixture.send(Event::Widget(Kind::Clock, true)),
            Effect::Changed
        );
        assert!(is_on(&fixture.settings.widgets, Kind::Clock));
        assert!(!is_on(&fixture.settings.widgets, Kind::Music));
        let clock = fixture.settings.widgets.get_mut(&Kind::Clock).unwrap();
        let place = Place {
            x: -300,
            y: 40,
            scale: 100,
            screen: (-1920, 0, 1920, 1040),
        };
        clock.place = Some(place);
        fixture.send(Event::Widget(Kind::Clock, false));
        assert!(!is_on(&fixture.settings.widgets, Kind::Clock));
        let clock = fixture.settings.widgets[&Kind::Clock];
        assert_eq!(clock.place, Some(place));
    }

    #[test]
    fn paused_apps_can_be_added_once_and_removed() {
        let mut fixture = Fixture::new();
        for _ in 0..2 {
            fixture.send(Event::PausedAppTyped(" Discord ".into()));
            fixture.send(Event::PausedAppAdded);
        }
        assert_eq!(fixture.settings.paused_apps, ["Discord"]);
        fixture.send(Event::PausedAppRemoved(5));
        fixture.send(Event::PausedAppRemoved(0));
        assert!(fixture.settings.paused_apps.is_empty());
    }
}
