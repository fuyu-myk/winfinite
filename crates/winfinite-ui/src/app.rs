mod board;
mod island_window;
mod live;
mod pages;
mod settings_window;
mod widget_windows;
mod windows;

use self::board::{Board, News};
use self::island_window::{Drag, IslandWindow};
use self::live::Live;
use self::pages::week_start;
use self::settings_window::needs_live;
use self::widget_windows::Widgets;
use self::windows::{open_main_window, with_handle};
use crate::icon_store::IconStore;
use crate::item::{Command, Item, Ranking};
use crate::keys::Press;
use crate::launcher::{Context, Escape, Launcher};
use crate::look::Look;
use crate::page::{self, Page};
use crate::searcher::{Found, Searcher};
use crate::settings::{ServiceChoice, Settings};
use crate::view::island as island_view;
use crate::view::launcher as launcher_view;
use crate::view::widgets as widgets_view;
use crate::watch::FileWatch;
use crate::{store, system};
use iced::animation::{Animation, Easing};
use iced::futures::channel::mpsc::{UnboundedSender, unbounded};
use iced::widget::operation;
use iced::{Element, Size, Subscription, Task, Theme, clipboard, theme, window};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, io, thread};
use winfinite_core::usage::UsageHistory;
use winfinite_core::{BackendStatus, Capabilities, DISPLAY_NAME, SearchBackend};
use winfinite_platform::apps::{self, App as InstalledApp};
use winfinite_platform::desktop::{Desktop, DesktopEvent};
use winfinite_platform::folders::{known_folder, settings_folder};
use winfinite_platform::hotkey::Hotkey;
use winfinite_platform::icons::Icon;
use winfinite_platform::media::Track;
use winfinite_platform::preferences::{self, Preferences};
use winfinite_platform::shell::{self, Action, ShellError};
use winfinite_platform::spectrum::Bands;
use winfinite_platform::window::{Handle, activate, apply_surface, place_under_cursor};
use winfinite_theme::{Library, resolve};

/// Installed apps are listed again when the launcher opens after this long.
const APPS_AGE: Duration = Duration::from_secs(300);
/// Enough for sharp icons on screens scaled up to 200 %.
const ICON_SCALE: f32 = 2.0;

#[derive(Debug, Clone)]
pub enum Message {
    Desktop(DesktopEvent),
    Found(Found),
    Icon(String, Option<Icon>),
    Apps(Option<Vec<InstalledApp>>),
    Launcher(launcher_view::Event),
    Page(page::Event),
    Window(window::Id, window::Event),
    Frame(Instant),
    ThemeFileSaved,
    Island(island_view::Event),
    Widget(window::Id, widgets_view::Event),
    /// The window of the island or a widget is open.
    Ready(window::Id, Handle),
    /// The island or a widget asked to be woken up now.
    Paced,
    /// The mouse moved to this height while it holds something, or let it go.
    Dragged(window::Id, Drag),
    Escape(window::Id),
    /// The mouse came or left.
    Hovered(window::Id, bool),
    Track(Option<Track>),
    /// The tones that play now.
    Bands(Bands),
    News(News),
    Accent(Option<winfinite_theme::Color>),
    Opened(String),
    NotOpened(NotOpened),
    ServiceConfigured(ServiceChoice, Result<(), String>),
}

#[derive(Debug, Clone)]
pub struct NotOpened {
    key: String,
    is_gone: bool,
    error: String,
}

/// Lets background threads talk to the app.
#[derive(Clone)]
pub struct Mailbox(UnboundedSender<Message>);

impl Mailbox {
    /// Messages that arrive while the app is closing are dropped.
    fn send(&self, message: Message) {
        self.0.unbounded_send(message).ok();
    }
}

pub struct App {
    folder: PathBuf,
    settings: Settings,
    library: Library,
    preferences: Preferences,
    look: Look,
    /// Replaces the look of the launcher while it fades in.
    faded: Option<Look>,
    launcher: Launcher,
    window: window::Id,
    window_size: Size,
    is_visible: bool,
    /// Windows can take the focus away for a moment before it is given.
    had_focus: bool,
    fade: Animation<bool>,
    /// Only while the island or a widget is on.
    live: Option<Live>,
    /// Takes the place of the launcher's own window when it is on.
    island: Option<IslandWindow>,
    widgets: Widgets,
    settings_window: Option<window::Id>,
    page: Page,
    sample: Launcher,
    apps: Vec<InstalledApp>,
    apps_listed: Option<Instant>,
    usage: UsageHistory,
    icons: IconStore,
    searcher: Searcher,
    watch: FileWatch,
    desktop: Option<Desktop>,
    mailbox: Mailbox,
}

impl App {
    /// `in_background` is set when Windows starts the program after signing in.
    pub fn boot(in_background: bool) -> (App, Task<Message>) {
        let (sender, messages) = unbounded();
        let mailbox = Mailbox(sender);
        let folder = settings_folder().unwrap_or_else(|_| std::env::temp_dir().join(DISPLAY_NAME));
        let settings_file = folder.join("settings.toml");
        let is_first_run = !settings_file.exists();
        let (settings, settings_error) = store::load::<Settings>(&settings_file);
        let (usage, usage_error) = store::load::<UsageHistory>(&folder.join("history.toml"));
        let library = Library::new(folder.join("themes"));
        let preferences = preferences::read();
        let id = settings.theme_id(preferences.prefers_dark).to_owned();
        let (chosen, theme_error) = library.load_or_default(&id);
        let look = Look::new(resolve(&chosen, &preferences.environment));
        let backend = system::backend(settings.backend);
        // The backend says what it can really do once it is asked for its status.
        let launcher = Launcher::new(Capabilities::ALL);
        let window_size = launcher_view::size(&launcher, &look);
        // The launcher still works without the threads that the island and the widgets need.
        let live = needs_live(&settings).then(|| Live::start(&look, &mailbox).ok());
        let live = live.flatten();
        let start = |live| {
            let board = Board::start(&folder, &settings, week_start(&preferences), &mailbox);
            IslandWindow::new(live, board)
        };
        let island = live.as_ref().filter(|_| settings.island).map(start);
        let (window, opened) = open_main_window(island.as_ref(), window_size, &mailbox);
        let page = Page::new(&settings, &library, page::Draft::new(&id, chosen));
        let mut app = App {
            searcher: Searcher::start(backend, {
                let mailbox = mailbox.clone();
                move |found| mailbox.send(Message::Found(found))
            }),
            icons: IconStore::start({
                let mailbox = mailbox.clone();
                move |key, icon| mailbox.send(Message::Icon(key, icon))
            }),
            watch: FileWatch::start({
                let mailbox = mailbox.clone();
                move || mailbox.send(Message::ThemeFileSaved)
            }),
            desktop: None,
            sample: sample(),
            fade: Animation::new(false).easing(Easing::EaseOut),
            folder,
            settings,
            library,
            preferences,
            look,
            faded: None,
            launcher,
            window,
            window_size,
            is_visible: false,
            had_focus: false,
            live,
            island,
            widgets: Widgets::default(),
            settings_window: None,
            page,
            apps: Vec::new(),
            apps_listed: None,
            usage,
            mailbox,
        };
        app.list_apps();
        let mut problems = app.take_problems();
        let desktop_error = app.start_desktop(app.settings.hotkey).err();
        let theme_error = theme_error.map(|e| e.to_string());
        let errors = [settings_error, usage_error, theme_error, desktop_error];
        problems.extend(errors.into_iter().flatten());
        let first = app.first_window(problems, is_first_run, in_background);
        let messages = Task::stream(messages);
        let widgets = app.update_widgets();
        (app, Task::batch([messages, opened.chain(first), widgets]))
    }

    /// Problems open the settings, where they can be fixed.
    fn first_window(
        &mut self,
        problems: Vec<String>,
        is_first_run: bool,
        in_background: bool,
    ) -> Task<Message> {
        if !problems.is_empty() {
            let task = self.open_settings();
            self.page.complain(problems.join("\n"));
            return task;
        }
        if is_first_run {
            self.save_settings();
        }
        if in_background {
            Task::none()
        } else {
            self.show()
        }
    }

    fn start_desktop(&mut self, hotkey: Hotkey) -> Result<(), String> {
        let mailbox = self.mailbox.clone();
        let desktop = Desktop::start(move |event| mailbox.send(Message::Desktop(event)))
            .map_err(|e| format!("The hotkey and tray icon can't be used: {e}"))?;
        desktop.pause_in(self.settings.paused_apps.clone());
        desktop.follow_front(self.live.is_some());
        let result = desktop.set_hotkey(hotkey);
        self.desktop = Some(desktop);
        result.map_err(|e| format!("Choose another hotkey: {e}."))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Desktop(event) => self.on_desktop(event),
            Message::Found(found) => self.on_found(found),
            Message::Icon(key, icon) => {
                let has_failed = icon.is_none();
                self.icons.loaded(&key, icon);
                if has_failed {
                    self.request_icons();
                }
                Task::none()
            }
            Message::Apps(Some(apps)) => {
                self.apps = apps;
                self.list_favourites();
                self.refresh()
            }
            Message::Apps(None) => {
                self.apps_listed = None;
                Task::none()
            }
            Message::Launcher(event) => self.on_launcher(event),
            Message::Page(event) => self.on_page(event),
            Message::Window(id, event) => self.on_window(id, &event),
            Message::Frame(now) => {
                let strength = self.fade.interpolate(0.0, 1.0, now);
                self.faded = (strength < 1.0).then(|| Look {
                    strength,
                    ..self.look.clone()
                });
                Task::none()
            }
            Message::ThemeFileSaved => {
                self.refresh_theme();
                self.refit()
            }
            Message::Opened(key) => {
                self.remember(&key);
                Task::none()
            }
            Message::NotOpened(failure) => self.report_failure(&failure),
            Message::Island(event) => self.on_island(event),
            Message::Widget(id, event) => self.on_widget(id, event),
            Message::Ready(id, handle) if id == self.window => self.island_ready(handle),
            Message::Ready(id, handle) => self.widget_ready(id, handle),
            Message::Paced => self.on_pace(),
            Message::Dragged(id, drag) if id == self.window => self.on_drag(drag),
            Message::Dragged(id, drag) => self.drag_widget(id, matches!(drag, Drag::At(_))),
            Message::Escape(id) if id == self.window => self.leave(),
            Message::Hovered(id, is_inside) if id == self.window => self.on_hover(is_inside),
            Message::Escape(_) | Message::Hovered(..) => Task::none(),
            Message::Track(track) => self.on_track(track),
            Message::Bands(bands) => {
                if let Some(live) = &mut self.live {
                    live.hear(bands);
                }
                Task::none()
            }
            Message::News(news) => self.on_news(news),
            Message::Accent(accent) => self.on_accent(accent),
            Message::ServiceConfigured(choice, result) => {
                match result {
                    Ok(()) => {
                        self.settings.service = choice;
                        self.save_settings();
                        self.page.tell("The service uses the new settings.");
                    }
                    Err(message) => self.page.complain(message),
                }
                Task::none()
            }
        }
    }

    fn on_desktop(&mut self, event: DesktopEvent) -> Task<Message> {
        match event {
            DesktopEvent::Show if self.is_visible && self.had_focus => self.leave(),
            DesktopEvent::Show => self.show(),
            DesktopEvent::OpenSettings => self.open_settings(),
            DesktopEvent::Quit => iced::exit(),
            DesktopEvent::HotkeyLost(error) => {
                let task = self.open_settings();
                self.page
                    .complain(format!("Choose another hotkey: {error}."));
                task
            }
            DesktopEvent::WallpaperChanged => self.on_wallpaper(),
            DesktopEvent::PowerChanged => self.on_power(),
            DesktopEvent::TimeChanged => self.settle(),
            DesktopEvent::FrontChanged { window, is_app } => self.on_front(window, is_app),
            DesktopEvent::HideActivity => self.hide_activity(),
            DesktopEvent::RemoveWidget => self.remove_widget(),
            DesktopEvent::MenuClosed => self.leave(),
            DesktopEvent::PreferencesChanged => {
                let now = preferences::read();
                if now == self.preferences {
                    // The screens or the taskbar may have changed.
                    return self.dress_live();
                }
                self.preferences = now;
                self.refresh_theme();
                if self.is_visible || self.settings_window.is_some() {
                    self.watch.watch(Some(self.theme_file()));
                }
                Task::batch([self.dress_live(), self.fit(), self.dress()])
            }
        }
    }

    fn on_found(&mut self, found: Found) -> Task<Message> {
        let first = self.launcher.first();
        let rows = self.rows();
        let context = context(&self.apps, &self.usage, &self.settings);
        match found {
            Found::Files(response) => {
                if !self.is_visible || !self.launcher.receive(response, &context, rows) {
                    return Task::none();
                }
            }
            Found::Failed {
                generation,
                message,
            } => self.launcher.fail(generation, message),
            Found::Status(status, capabilities) => {
                self.launcher.set_status(status);
                let again = capabilities
                    .and_then(|known| self.launcher.set_capabilities(known, &context))
                    .filter(|_| self.is_visible);
                if let Some(request) = again {
                    self.searcher.search(request);
                }
            }
        }
        self.after_news(first)
    }

    fn refresh(&mut self) -> Task<Message> {
        let first = self.launcher.first();
        let rows = self.rows();
        let context = context(&self.apps, &self.usage, &self.settings);
        self.launcher.refresh(&context, rows);
        self.after_news(first)
    }

    /// Only scrolls when the rows moved from where they were, or the wheel could never win against
    /// results that keep coming.
    fn after_news(&mut self, first: usize) -> Task<Message> {
        self.request_icons();
        if self.launcher.first() == first {
            return self.fit();
        }
        Task::batch([self.fit(), self.follow_selection()])
    }

    fn on_launcher(&mut self, event: launcher_view::Event) -> Task<Message> {
        use launcher_view::Event;
        match event {
            Event::Typed(text) => self.search(text),
            Event::ChipClicked(text) => Task::batch([
                self.search(text),
                operation::move_cursor_to_end(launcher_view::INPUT),
            ]),
            Event::SortBy(sort) => {
                let context = context(&self.apps, &self.usage, &self.settings);
                if let Some(request) = self.launcher.set_sort(sort, &context) {
                    self.searcher.search(request);
                }
                self.after_search()
            }
            Event::RowClicked(index) => {
                self.launcher.select(index, self.rows());
                self.run(Command::Open)
            }
            Event::Run(command) => self.run(command),
            Event::Scrolled(offset) => {
                let row = self.look.resolved.theme.layout.row_height;
                self.launcher.scrolled_to((offset / row).round() as usize);
                self.request_icons();
                Task::none()
            }
            Event::OpenSettings => Task::batch([self.hide(), self.open_settings()]),
            Event::Pressed(press) => self.on_press(press),
        }
    }

    fn on_press(&mut self, press: Press) -> Task<Message> {
        match press {
            Press::Escape => match self.launcher.escape() {
                Escape::Cleared => self.search(String::new()),
                Escape::Close => self.leave(),
            },
            Press::Step { down } => {
                self.launcher.step(down, self.rows());
                self.request_icons();
                Task::batch([self.fit(), self.follow_selection()])
            }
            Press::Page { down } => {
                self.launcher.page(down, self.rows());
                self.request_icons();
                Task::batch([self.fit(), self.follow_selection()])
            }
            Press::Run(command) => self.run(command),
            Press::OpenSettings => Task::batch([self.hide(), self.open_settings()]),
        }
    }

    fn on_window(&mut self, id: window::Id, event: &window::Event) -> Task<Message> {
        if self.settings_window == Some(id) {
            match event {
                window::Event::Closed => self.close_page(),
                window::Event::Focused => return self.on_settings_in_front(id),
                window::Event::Unfocused if self.live.is_some() => {
                    if let Some(desktop) = &self.desktop {
                        desktop.look_again();
                    }
                }
                _ => {}
            }
            return Task::none();
        }
        if id != self.window {
            self.on_widget_window(id, event);
            return Task::none();
        }
        match event {
            window::Event::Focused => self.had_focus = true,
            window::Event::Rescaled(_) => return self.on_rescaled(),
            window::Event::FileHovered(_)
            | window::Event::FileDropped(_)
            | window::Event::FilesHoveredLeft => return self.on_files(event),
            window::Event::Unfocused if self.had_focus => {
                self.had_focus = self.island.is_none();
                return self.collapse();
            }
            // Alt+F4 would leave the program running without a window.
            window::Event::CloseRequested => return self.leave(),
            _ => {}
        }
        Task::none()
    }

    /// Closes whatever is open without choosing what gets the keyboard next.
    fn collapse(&mut self) -> Task<Message> {
        if self.is_visible {
            self.hide()
        } else {
            self.close_island()
        }
    }

    /// Closes whatever is open and goes back to what was in front before. Windows only allows that
    /// to the program in front, so it comes first.
    fn leave(&mut self) -> Task<Message> {
        // Windows chooses the next one itself when the launcher's own window closes.
        let is_own_window = self.island.is_none() && self.is_visible;
        if let Some(live) = self.live.as_ref().filter(|_| !is_own_window) {
            live.give_focus_back();
        }
        self.collapse()
    }

    fn search(&mut self, text: String) -> Task<Message> {
        let context = context(&self.apps, &self.usage, &self.settings);
        match self.launcher.search(text, &context) {
            Some(request) if self.is_visible => self.searcher.search(request),
            _ => {}
        }
        self.after_search()
    }

    fn after_search(&mut self) -> Task<Message> {
        self.request_icons();
        Task::batch([self.fit(), self.follow_selection()])
    }

    fn rows(&self) -> usize {
        usize::from(self.look.resolved.theme.layout.rows)
    }

    fn request_icons(&mut self) {
        let size = (self.look.resolved.theme.layout.icon * ICON_SCALE).ceil() as u32;
        if self.is_visible && size > 0 {
            let near = self.launcher.items().iter();
            let near = near.skip(self.launcher.first()).take(self.rows() + 1);
            self.icons.request(near, size);
        }
    }

    fn follow_selection(&self) -> Task<Message> {
        let row = self.look.resolved.theme.layout.row_height;
        let offset = iced::widget::scrollable::AbsoluteOffset {
            x: 0.0,
            y: self.launcher.first() as f32 * row,
        };
        operation::scroll_to(launcher_view::RESULTS, offset)
    }

    /// Makes the window as tall as its content.
    fn fit(&mut self) -> Task<Message> {
        if self.island.is_some() {
            return self.settle();
        }
        let size = launcher_view::size(&self.launcher, &self.look);
        if size == self.window_size {
            return Task::none();
        }
        self.window_size = size;
        window::resize(self.window, size)
    }

    fn show(&mut self) -> Task<Message> {
        self.is_visible = true;
        self.searcher.wake();
        self.launcher.reset();
        self.list_apps();
        self.watch.watch(Some(self.theme_file()));
        if self.island.is_some() {
            let opened = self.open_search();
            return Task::batch([self.search(String::new()), opened]);
        }
        self.had_focus = false;
        self.start_fade();
        let search = self.search(String::new());
        let tallest = launcher_view::tallest(&self.look);
        let window = self.window;
        let place = with_handle(window, move |handle| {
            place_under_cursor(handle, tallest.width, tallest.height);
        });
        let activate = with_handle(window, |handle| {
            activate(handle);
        });
        Task::batch([
            search,
            self.dress()
                .chain(place)
                .chain(window::set_mode(window, window::Mode::Windowed))
                .chain(activate)
                .chain(operation::focus(launcher_view::INPUT)),
        ])
    }

    fn start_fade(&mut self) {
        let duration = u64::from(self.look.resolved.theme.motion.milliseconds);
        self.faded = (duration > 0).then(|| Look {
            strength: 0.0,
            ..self.look.clone()
        });
        self.fade = Animation::new(false)
            .easing(Easing::EaseOut)
            .duration(Duration::from_millis(duration))
            .go(true, Instant::now());
    }

    fn hide(&mut self) -> Task<Message> {
        self.is_visible = false;
        self.faded = None;
        self.searcher.rest();
        if self.settings_window.is_none() {
            self.watch.watch(None);
        }
        if self.island.is_some() {
            return self.close_island();
        }
        self.launcher.reset();
        let hide = window::set_mode(self.window, window::Mode::Hidden);
        hide.chain(self.fit())
    }

    /// Applies the theme's window material.
    fn dress(&mut self) -> Task<Message> {
        if self.island.is_some() {
            return Task::none();
        }
        let surface = self.look.resolved.theme.surface;
        let radius = self.look.resolved.theme.shape.radius;
        let is_dark = self.look.palette().is_dark;
        with_handle(self.window, move |handle| {
            apply_surface(handle, surface, is_dark, radius);
        })
    }

    fn run(&mut self, command: Command) -> Task<Message> {
        let Some(item) = self.launcher.current().cloned() else {
            return Task::none();
        };
        if command == Command::CopyPath {
            return match &item {
                Item::File(hit) => {
                    let path = hit.path.to_string_lossy().into_owned();
                    Task::batch([clipboard::write(path), self.leave()])
                }
                Item::App(_) => Task::none(),
            };
        }
        let Some(action) = item.action(command) else {
            return Task::none();
        };
        self.perform(item, action);
        self.hide()
    }

    fn perform(&self, item: Item, action: Action) {
        let mailbox = self.mailbox.clone();
        thread::spawn(move || match shell::perform(&action) {
            Ok(()) => mailbox.send(Message::Opened(item.key())),
            Err(ShellError::Declined) => {}
            Err(ShellError::Failed(error)) => mailbox.send(Message::NotOpened(NotOpened {
                key: item.key(),
                is_gone: matches!(&item, Item::File(hit) if is_gone(&hit.path)),
                error: error.to_string(),
            })),
        });
    }

    fn remember(&mut self, key: &str) {
        if self.settings.remember_opened {
            self.usage.record(key, unix_now());
            self.save_usage();
            self.list_favourites();
        }
    }

    fn report_failure(&mut self, failure: &NotOpened) -> Task<Message> {
        if failure.is_gone {
            self.usage.forget(&failure.key);
            self.save_usage();
        }
        // Someone may be typing again by now.
        let shown = if self.is_visible {
            self.refresh()
        } else {
            self.show()
        };
        self.launcher
            .show_error(format!("That didn't open: {}", failure.error));
        Task::batch([shown, self.fit()])
    }

    fn save_usage(&mut self) {
        if let Err(e) = store::save(&self.folder.join("history.toml"), &self.usage) {
            self.launcher
                .show_error(format!("The history can't be saved: {e}"));
        }
    }

    fn save_settings(&mut self) {
        if let Err(e) = store::save(&self.folder.join("settings.toml"), &self.settings) {
            self.page
                .complain(format!("The settings can't be saved: {e}"));
        }
    }

    fn list_apps(&mut self) {
        if self.apps_listed.is_some_and(|at| at.elapsed() < APPS_AGE) {
            return;
        }
        self.apps_listed = Some(Instant::now());
        let mailbox = self.mailbox.clone();
        thread::spawn(move || mailbox.send(Message::Apps(apps::installed().ok())));
    }

    fn theme_id(&self) -> &str {
        self.settings.theme_id(self.preferences.prefers_dark)
    }

    fn theme_file(&self) -> PathBuf {
        self.library.path(self.theme_id())
    }

    pub fn view(&self, id: window::Id) -> Element<'_, Message> {
        if self.settings_window == Some(id) {
            let sample = crate::view::settings::Sample {
                launcher: &self.sample,
                icons: &self.icons,
            };
            return crate::view::settings::view(&self.page, &self.settings, &sample, &self.look)
                .map(Message::Page);
        }
        if let Some(widget) = self.widget_view(id) {
            return widget;
        }
        if let Some((island, live)) = self.island.as_ref().zip(self.live.as_ref()) {
            return self.island_view(island, live);
        }
        let look = self.faded.as_ref().unwrap_or(&self.look);
        launcher_view::view(&self.launcher, &self.icons, look).map(Message::Launcher)
    }

    pub fn title(&self, id: window::Id) -> String {
        if self.settings_window == Some(id) {
            format!("{DISPLAY_NAME} settings")
        } else if let Some(widget) = self.widget_title(id) {
            format!("{DISPLAY_NAME} {widget}")
        } else {
            DISPLAY_NAME.to_owned()
        }
    }

    pub fn theme(&self, _: window::Id) -> Theme {
        self.look.widget_theme()
    }

    /// Every view draws its own background, so that the launcher can be translucent.
    pub fn style(&self, theme: &Theme) -> theme::Style {
        theme::Style {
            background_color: iced::Color::TRANSPARENT,
            text_color: theme.palette().text,
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        let events = window::events().map(|(id, event)| Message::Window(id, event));
        if self.is_visible && self.faded.is_some() {
            let frames = window::frames().map(Message::Frame);
            return Subscription::batch([events, frames, self.island_events()]);
        }
        Subscription::batch([events, self.island_events()])
    }
}

fn context<'a>(
    apps: &'a [InstalledApp],
    usage: &'a UsageHistory,
    settings: &Settings,
) -> Context<'a> {
    Context {
        ranking: Ranking {
            apps,
            usage,
            now: unix_now(),
        },
        folders: &known_folder,
        fold_kana: settings.fold_kana,
    }
}

/// A file on a drive that is only unplugged may come back.
fn is_gone(path: &Path) -> bool {
    let is_missing = |path: &Path| {
        fs::symlink_metadata(path).is_err_and(|e| e.kind() == io::ErrorKind::NotFound)
    };
    is_missing(path)
        && path
            .ancestors()
            .last()
            .is_some_and(|root| !is_missing(root))
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// What the preview on the settings page shows.
pub fn sample() -> Launcher {
    let backend = winfinite_core::mock::MockBackend::sample(SystemTime::now());
    let mut launcher = Launcher::new(backend.capabilities());
    let usage = UsageHistory::default();
    let context = context(&[], &usage, &Settings::default());
    if let Some(request) = launcher.search("report".to_owned(), &context)
        && let Ok(response) = backend.search(&request, &Default::default())
    {
        launcher.receive(response, &context, usize::MAX);
    }
    launcher.set_status(BackendStatus::Ready);
    launcher
}
