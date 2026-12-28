//! The parts of the app that belong to the settings window.

use super::board::Board;
use super::island_window::IslandWindow;
use super::live::Live;
use super::pages::week_start;
use super::windows::{open_main_window, with_handle};
use super::{App, Message};
use crate::island::Front;
use crate::look::Look;
use crate::page::{self, Page};
use crate::settings::{PageChoice, Settings};
use crate::view::launcher as launcher_view;
use crate::widget::{Kind, is_on};
use crate::{cleanup, system};
use iced::{Size, Task, window};
use std::{io, thread};
use winfinite_platform::hotkey::Hotkey;
use winfinite_platform::shell::{self, ShellError};
use winfinite_platform::window::set_app_icon;
use winfinite_theme::resolve;

impl App {
    pub(super) fn load_theme(&mut self) {
        let id = self.theme_id().to_owned();
        let (chosen, error) = self.library.load_or_default(&id);
        self.page.draft = page::Draft::new(&id, chosen);
        self.apply_draft();
        if let Some(error) = error {
            let message = format!("The theme \"{id}\" can't be used: {error}");
            self.launcher.show_error(message.clone());
            self.page.complain(message);
        }
    }

    /// Follows changes from outside without dropping edits that weren't saved.
    pub(super) fn refresh_theme(&mut self) {
        if self.page.draft.is_changed {
            self.apply_draft();
        } else {
            self.load_theme();
        }
    }

    fn apply_draft(&mut self) {
        let resolved = resolve(&self.page.draft.theme, &self.preferences.environment);
        self.look = Look::new(resolved);
    }

    pub(super) fn open_settings(&mut self) -> Task<Message> {
        if let Some(window) = self.settings_window {
            return window::gain_focus(window);
        }
        let draft = self.page.draft.clone();
        self.page = Page::new(&self.settings, &self.library, draft);
        self.read_system();
        self.watch.watch(Some(self.theme_file()));
        let (id, opened) = window::open(window::Settings {
            size: Size::new(820.0, 760.0),
            min_size: Some(Size::new(640.0, 480.0)),
            position: window::Position::Centered,
            ..window::Settings::default()
        });
        self.settings_window = Some(id);
        self.show_problems();
        opened
            .discard()
            .chain(with_handle(id, set_app_icon))
            .chain(window::gain_focus(id))
    }

    fn read_system(&mut self) {
        self.page.tweaks = system::tweaks(&self.folder);
        self.page.starts_with_windows =
            winfinite_platform::startup::is_enabled().unwrap_or_default();
        self.page.is_start_blocked = winfinite_platform::startup::is_blocked().unwrap_or_default();
    }

    /// Edits that weren't saved are dropped.
    pub(super) fn close_page(&mut self) {
        self.settings_window = None;
        if self.page.draft.is_changed {
            self.load_theme();
        }
        if !self.is_visible {
            self.watch.watch(None);
        }
    }

    pub(super) fn on_page(&mut self, event: page::Event) -> Task<Message> {
        use page::Effect;
        let backend = self.settings.backend;
        let theme = self.theme_id().to_owned();
        let effect = self.page.update(event, &mut self.settings, &self.library);
        match effect {
            Effect::None => {}
            Effect::Changed | Effect::ThemeSaved => {
                let notice = self.page.notice.take();
                self.save_settings();
                if let Some(desktop) = &self.desktop {
                    desktop.pause_in(self.settings.paused_apps.clone());
                }
                if backend != self.settings.backend {
                    self.searcher
                        .set_backend(system::backend(self.settings.backend));
                }
                let now = self.theme_id();
                let is_other = now != theme && now != self.page.draft.id;
                if effect == Effect::ThemeSaved || is_other {
                    self.load_theme();
                }
                self.watch.watch(Some(self.theme_file()));
                self.page.notice = self.page.notice.take().or(notice);
                return Task::batch([self.follow_choices(), self.refit()]);
            }
            Effect::Preview => {
                self.apply_draft();
                return self.refit();
            }
            Effect::Hotkey(hotkey) => self.set_hotkey(hotkey),
            Effect::StartWithWindows(false) if self.dock.is_some() => self
                .page
                .complain("The dock needs this. Switch it off first."),
            Effect::StartWithWindows(wanted) => {
                match winfinite_platform::startup::set_enabled(wanted) {
                    Ok(()) => self.page.starts_with_windows = wanted,
                    Err(e) => self.page.complain(format!("This can't be changed: {e}")),
                }
            }
            Effect::ClearHistory => {
                self.usage.clear();
                self.save_usage();
                self.page.tell("The history is empty now.");
            }
            Effect::ConfigureService(arguments) => self.configure_service(arguments),
            Effect::PickImport => return pick(false),
            Effect::PickExport => return pick(true),
            Effect::PickLyricsFolder => return pick_lyrics_folder(),
            Effect::Tweak(id, wanted) => {
                if let Err(e) = system::set_tweak(&self.folder, id, wanted) {
                    self.page.complain(format!("Nothing was changed: {e}."));
                }
                self.page.tweaks = system::tweaks(&self.folder);
            }
            Effect::CleanUp => {
                let closed = self.stop_dock();
                if let Some(island) = &mut self.island {
                    island.board.finish_saving();
                }
                match cleanup::run() {
                    Ok(()) => return iced::exit(),
                    Err(e) => {
                        self.read_system();
                        self.page
                            .complain(format!("Not everything was removed: {e}"));
                        return closed;
                    }
                }
            }
        }
        Task::none()
    }

    /// Follows a changed theme.
    pub(super) fn refit(&mut self) -> Task<Message> {
        let dressed = self.dress_live();
        if self.island.is_some() {
            return dressed;
        }
        Task::batch([dressed, self.fit()])
    }

    /// Follows a changed theme or screen on the desktop.
    pub(super) fn dress_live(&mut self) -> Task<Message> {
        if let Some(live) = &mut self.live {
            live.dress(&self.look);
        }
        self.dress_dock();
        Task::batch([self.dress_widgets(), self.dress_island()])
    }

    /// Shows the island and the widgets that are switched on, and nothing else.
    pub(super) fn follow_choices(&mut self) -> Task<Message> {
        let mut tasks = Vec::new();
        if needs_live(&self.settings) != self.live.is_some() {
            self.switch_live();
            // Windows doesn't report own windows.
            tasks.extend(self.settings_window.map(|id| self.on_settings_in_front(id)));
        }
        let has_island = self.settings.island && self.live.is_some();
        if has_island != self.island.is_some() {
            tasks.push(self.switch_island());
        }
        if let Some(island) = &mut self.island {
            island.board.follow(&self.settings);
        }
        tasks.push(self.update_widgets());
        tasks.push(self.update_dock());
        self.count_notices();
        Task::batch(tasks)
    }

    fn switch_live(&mut self) {
        self.live = None;
        if needs_live(&self.settings) {
            match Live::start(&self.look, &self.mailbox) {
                Ok(mut live) => {
                    if self.settings_window.is_some() {
                        live.rules.set_front(Front::App);
                    }
                    self.live = Some(live);
                }
                Err(e) => self
                    .page
                    .complain(format!("Nothing can be shown on the desktop: {e}")),
            }
        }
        if let Some(desktop) = &self.desktop {
            desktop.follow_front(self.live.is_some());
        }
    }

    /// The launcher and the island need different windows.
    fn switch_island(&mut self) -> Task<Message> {
        let start = |live| {
            let (settings, mailbox) = (&self.settings, &self.mailbox);
            let board = Board::start(
                &self.folder,
                settings,
                week_start(&self.preferences),
                mailbox,
            );
            let mut island = IslandWindow::new(live, board);
            // What plays is only reported when it changes.
            island.board.set_track(live.rules.track(), true);
            island
        };
        let live = self.live.as_ref().filter(|_| self.settings.island);
        self.island = live.map(start);
        self.list_favourites();
        self.is_visible = false;
        self.had_focus = false;
        let close = window::close(self.window);
        self.window_size = launcher_view::size(&self.launcher, &self.look);
        let (window, opened) =
            open_main_window(self.island.as_ref(), self.window_size, &self.mailbox);
        self.window = window;
        Task::batch([close, opened])
    }

    fn set_hotkey(&mut self, hotkey: Hotkey) {
        let result = match &self.desktop {
            Some(desktop) => desktop.set_hotkey(hotkey).map_err(|e| e.to_string()),
            None => self.start_desktop(hotkey),
        };
        match result {
            Ok(()) => {
                self.settings.hotkey = hotkey;
                self.save_settings();
                self.page.tell(format!("{hotkey} opens the launcher now."));
            }
            Err(e) => self
                .page
                .complain(format!("This hotkey can't be used: {e}.")),
        }
    }

    /// Only administrators may change the service, so Windows asks for consent.
    fn configure_service(&mut self, arguments: Vec<String>) {
        let mailbox = self.mailbox.clone();
        let choice = self.page.service.clone();
        thread::spawn(move || {
            let result = std::env::current_exe()
                .map_err(ShellError::from)
                .and_then(|program| {
                    shell::run_elevated(&program.with_file_name("winfinite.exe"), &arguments)
                });
            let result = result.map_err(|error| match error {
                ShellError::Failed(e) if e.kind() == io::ErrorKind::TimedOut => {
                    "This takes longer than expected. The change may still happen.".to_owned()
                }
                error => format!("Nothing was changed: {error}."),
            });
            mailbox.send(Message::ServiceConfigured(choice, result));
        });
    }
}

/// Whether anything is shown that follows the time and what is going on.
pub(super) fn needs_live(settings: &Settings) -> bool {
    settings.island || Kind::ALL.iter().any(|kind| is_on(&settings.widgets, *kind))
}

fn pick_lyrics_folder() -> Task<Message> {
    Task::perform(rfd::AsyncFileDialog::new().pick_folder(), |folder| {
        let folder = folder.map(|folder| folder.path().to_string_lossy().into_owned());
        Message::Page(match folder {
            Some(folder) => page::Event::Page(PageChoice::LyricsFolder(folder)),
            None => page::Event::Ignored,
        })
    })
}

fn pick(is_export: bool) -> Task<Message> {
    let dialog = rfd::AsyncFileDialog::new().add_filter("Theme", &["toml"]);
    let path = |file: Option<rfd::FileHandle>| file.map(|file| file.path().to_owned());
    if is_export {
        let dialog = dialog.set_file_name("theme.toml").save_file();
        Task::perform(dialog, move |file| {
            Message::Page(page::Event::ExportTo(path(file)))
        })
    } else {
        Task::perform(dialog.pick_file(), move |file| {
            Message::Page(page::Event::ImportFrom(path(file)))
        })
    }
}
