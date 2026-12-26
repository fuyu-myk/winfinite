use crate::icon_store::IconStore;
use crate::item::{Command, Item, Ranking};
use crate::keys::Press;
use crate::launcher::{Context, Escape, Launcher};
use crate::look::Look;
use crate::page::{self, Page};
use crate::searcher::{Found, Searcher};
use crate::settings::Settings;
use crate::view::launcher as launcher_view;
use crate::watch::FileWatch;
use crate::{store, system};
use iced::animation::{Animation, Easing};
use iced::futures::channel::mpsc::{UnboundedSender, unbounded};
use iced::widget::operation;
use iced::window::raw_window_handle::RawWindowHandle;
use iced::{Element, Size, Subscription, Task, Theme, clipboard, theme, window};
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use winfinite_core::usage::UsageHistory;
use winfinite_core::{BackendStatus, DISPLAY_NAME, SearchBackend};
use winfinite_platform::apps::{self, App as InstalledApp};
use winfinite_platform::desktop::{Desktop, DesktopEvent};
use winfinite_platform::folders::{known_folder, settings_folder};
use winfinite_platform::icons::Icon;
use winfinite_platform::preferences::{self, Preferences};
use winfinite_platform::shell;
use winfinite_platform::window::{
    Handle, activate, apply_surface, place_under_cursor, remove_buttons, set_app_icon,
};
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
    Apps(Vec<InstalledApp>),
    Launcher(launcher_view::Event),
    Page(page::Event),
    Window(window::Id, window::Event),
    Frame(Instant),
    ThemeFileSaved,
    /// Something was opened, or couldn't be.
    Opened(String, Result<(), String>),
    ServiceConfigured(Result<(), String>),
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
    launcher: Launcher,
    window: window::Id,
    window_size: Size,
    is_visible: bool,
    /// Windows can take the focus away for a moment before it is given.
    had_focus: bool,
    fade: Animation<bool>,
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
        let launcher = Launcher::new(backend.capabilities());
        let window_size = launcher_view::size(&launcher, &look);
        let (window, opened) = window::open(launcher_window(window_size));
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
            launcher,
            window,
            window_size,
            is_visible: false,
            had_focus: false,
            settings_window: None,
            page,
            apps: Vec::new(),
            apps_listed: None,
            usage,
            mailbox,
        };
        app.list_apps();
        let problems = [
            settings_error,
            usage_error,
            theme_error.map(|e| e.to_string()),
            app.start_desktop().err(),
        ];
        let first = app.first_window(problems, is_first_run, in_background);
        let messages = Task::stream(messages);
        let prepared = with_handle(window, |handle| {
            remove_buttons(handle);
        });
        let opened = opened.discard().chain(prepared).chain(first);
        (app, Task::batch([messages, opened]))
    }

    /// Problems open the settings, where they can be fixed.
    fn first_window(
        &mut self,
        problems: [Option<String>; 4],
        is_first_run: bool,
        in_background: bool,
    ) -> Task<Message> {
        let problems: Vec<String> = problems.into_iter().flatten().collect();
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

    fn start_desktop(&mut self) -> Result<(), String> {
        let mailbox = self.mailbox.clone();
        let desktop = Desktop::start(move |event| mailbox.send(Message::Desktop(event)))
            .map_err(|e| format!("The hotkey and tray icon can't be used: {e}"))?;
        desktop.pause_in(self.settings.paused_apps.clone());
        let result = desktop.set_hotkey(self.settings.hotkey);
        self.desktop = Some(desktop);
        result.map_err(|e| format!("Choose another hotkey: {e}."))
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Desktop(event) => self.on_desktop(event),
            Message::Found(found) => self.on_found(found),
            Message::Icon(key, icon) => {
                self.icons.loaded(&key, icon);
                Task::none()
            }
            Message::Apps(apps) => {
                self.apps = apps;
                self.search(self.launcher.text().to_owned())
            }
            Message::Launcher(event) => self.on_launcher(event),
            Message::Page(event) => self.on_page(event),
            Message::Window(id, event) => self.on_window(id, &event),
            Message::Frame(now) => {
                self.look.strength = self.fade.interpolate(0.0, 1.0, now);
                Task::none()
            }
            Message::ThemeFileSaved => {
                self.load_theme();
                self.fit()
            }
            Message::Opened(key, Ok(())) => {
                self.remember(&key);
                Task::none()
            }
            Message::Opened(key, Err(error)) => self.report_failure(&key, error),
            Message::ServiceConfigured(result) => {
                match result {
                    Ok(()) => {
                        self.settings.service = self.page.service.clone();
                        self.save_settings();
                        self.page.tell("The service uses the new settings.");
                    }
                    Err(e) => self.page.complain(format!("Nothing was changed: {e}")),
                }
                Task::none()
            }
        }
    }

    fn on_desktop(&mut self, event: DesktopEvent) -> Task<Message> {
        match event {
            DesktopEvent::Show if self.is_visible && self.had_focus => self.hide(),
            DesktopEvent::Show => self.show(),
            DesktopEvent::OpenSettings => self.open_settings(),
            DesktopEvent::Quit => iced::exit(),
            DesktopEvent::HotkeyLost(error) => {
                let task = self.open_settings();
                self.page
                    .complain(format!("Choose another hotkey: {error}."));
                task
            }
            DesktopEvent::PreferencesChanged => {
                let now = preferences::read();
                if now == self.preferences {
                    return Task::none();
                }
                self.preferences = now;
                self.load_theme();
                Task::batch([self.fit(), self.dress()])
            }
        }
    }

    fn on_found(&mut self, found: Found) -> Task<Message> {
        match found {
            Found::Files(response) => {
                let context = context(&self.apps, &self.usage, &self.settings);
                if !self.is_visible || !self.launcher.receive(response, &context) {
                    return Task::none();
                }
            }
            Found::Failed {
                generation,
                message,
            } => self.launcher.fail(generation, message),
            Found::Status(status) => self.launcher.set_status(status),
        }
        self.request_icons();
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
                Escape::Close => self.hide(),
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
            if matches!(event, window::Event::Closed) {
                self.close_page();
            }
            return Task::none();
        }
        match event {
            window::Event::Focused => self.had_focus = true,
            window::Event::Unfocused if self.is_visible && self.had_focus => return self.hide(),
            // Alt+F4 would leave the program running without a window.
            window::Event::CloseRequested => return self.hide(),
            _ => {}
        }
        Task::none()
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
        let size = launcher_view::size(&self.launcher, &self.look);
        if size == self.window_size {
            return Task::none();
        }
        self.window_size = size;
        window::resize(self.window, size)
    }

    fn show(&mut self) -> Task<Message> {
        self.is_visible = true;
        self.had_focus = false;
        self.searcher.wake();
        self.launcher.reset();
        self.list_apps();
        self.watch.watch(Some(self.theme_file()));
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
        self.look.strength = if duration == 0 { 1.0 } else { 0.0 };
        self.fade = Animation::new(false)
            .easing(Easing::EaseOut)
            .duration(Duration::from_millis(duration))
            .go(true, Instant::now());
    }

    fn hide(&mut self) -> Task<Message> {
        self.is_visible = false;
        self.searcher.rest();
        self.launcher.reset();
        if self.settings_window.is_none() {
            self.watch.watch(None);
        }
        let hide = window::set_mode(self.window, window::Mode::Hidden);
        hide.chain(self.fit())
    }

    /// Applies the theme's window material.
    fn dress(&self) -> Task<Message> {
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
                    Task::batch([clipboard::write(path), self.hide()])
                }
                Item::App(_) => Task::none(),
            };
        }
        let Some(action) = item.action(command) else {
            return Task::none();
        };
        let mailbox = self.mailbox.clone();
        thread::spawn(move || {
            let result = shell::perform(&action).map_err(|e| e.to_string());
            mailbox.send(Message::Opened(item.key(), result));
        });
        self.hide()
    }

    fn remember(&mut self, key: &str) {
        if self.settings.remember_opened {
            self.usage.record(key, unix_now());
            self.save_usage();
        }
    }

    fn report_failure(&mut self, key: &str, error: String) -> Task<Message> {
        self.usage.forget(key);
        self.save_usage();
        let task = self.show();
        self.launcher
            .show_error(format!("That didn't open: {error}"));
        Task::batch([task, self.fit()])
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
        thread::spawn(move || mailbox.send(Message::Apps(apps::installed())));
    }

    fn theme_id(&self) -> &str {
        self.settings.theme_id(self.preferences.prefers_dark)
    }

    fn theme_file(&self) -> PathBuf {
        self.library.path(self.theme_id())
    }

    fn load_theme(&mut self) {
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

    fn apply_draft(&mut self) {
        let resolved = resolve(&self.page.draft.theme, &self.preferences.environment);
        self.look = Look::new(resolved);
    }

    fn open_settings(&mut self) -> Task<Message> {
        if let Some(window) = self.settings_window {
            return window::gain_focus(window);
        }
        let draft = self.page.draft.clone();
        self.page = Page::new(&self.settings, &self.library, draft);
        self.page.tweaks = system::tweaks(&self.folder);
        self.page.starts_with_windows =
            winfinite_platform::startup::is_enabled().unwrap_or_default();
        self.watch.watch(Some(self.theme_file()));
        let (id, opened) = window::open(window::Settings {
            size: Size::new(820.0, 760.0),
            min_size: Some(Size::new(640.0, 480.0)),
            position: window::Position::Centered,
            ..window::Settings::default()
        });
        self.settings_window = Some(id);
        opened
            .discard()
            .chain(with_handle(id, set_app_icon))
            .chain(window::gain_focus(id))
    }

    /// Edits that weren't saved are dropped.
    fn close_page(&mut self) {
        self.settings_window = None;
        if self.page.draft.is_changed {
            self.load_theme();
        }
        if !self.is_visible {
            self.watch.watch(None);
        }
    }

    fn on_page(&mut self, event: page::Event) -> Task<Message> {
        use page::Effect;
        let backend = self.settings.backend;
        let effect = self.page.update(event, &mut self.settings, &self.library);
        match effect {
            Effect::None => {}
            Effect::Changed => {
                let notice = self.page.notice.take();
                self.save_settings();
                if let Some(desktop) = &self.desktop {
                    desktop.pause_in(self.settings.paused_apps.clone());
                }
                if backend != self.settings.backend {
                    let backend = system::backend(self.settings.backend);
                    self.launcher.set_capabilities(backend.capabilities());
                    self.searcher.set_backend(backend);
                }
                self.load_theme();
                self.watch.watch(Some(self.theme_file()));
                self.page.notice = self.page.notice.take().or(notice);
                return self.fit();
            }
            Effect::Preview => {
                self.apply_draft();
                return self.fit();
            }
            Effect::Hotkey(hotkey) => self.set_hotkey(hotkey),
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
            Effect::Tweak(id, wanted) => {
                if let Err(e) = system::set_tweak(&self.folder, id, wanted) {
                    self.page.complain(format!("Nothing was changed: {e}."));
                }
                self.page.tweaks = system::tweaks(&self.folder);
            }
        }
        Task::none()
    }

    fn set_hotkey(&mut self, hotkey: winfinite_platform::hotkey::Hotkey) {
        let result = match &self.desktop {
            Some(desktop) => desktop.set_hotkey(hotkey).map_err(|e| e.to_string()),
            None => self.start_desktop(),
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
        thread::spawn(move || {
            let result = std::env::current_exe()
                .map(|program| program.with_file_name("winfinite.exe"))
                .and_then(|program| shell::run_elevated(&program, &arguments));
            mailbox.send(Message::ServiceConfigured(
                result.map_err(|e| e.to_string()),
            ));
        });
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
        launcher_view::view(&self.launcher, &self.icons, &self.look).map(Message::Launcher)
    }

    pub fn title(&self, id: window::Id) -> String {
        if self.settings_window == Some(id) {
            format!("{DISPLAY_NAME} settings")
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
        if self.is_visible && self.look.strength < 1.0 {
            return Subscription::batch([events, window::frames().map(Message::Frame)]);
        }
        events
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

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs() as i64)
}

/// What the preview on the settings page shows.
fn sample() -> Launcher {
    let backend = winfinite_core::mock::MockBackend::sample(SystemTime::now());
    let mut launcher = Launcher::new(backend.capabilities());
    let usage = UsageHistory::default();
    let context = context(&[], &usage, &Settings::default());
    if let Some(request) = launcher.search("report".to_owned(), &context)
        && let Ok(response) = backend.search(&request, &Default::default())
    {
        launcher.receive(response, &context);
    }
    launcher.set_status(BackendStatus::Ready);
    launcher
}

fn launcher_window(size: Size) -> window::Settings {
    window::Settings {
        size,
        visible: false,
        resizable: false,
        decorations: false,
        transparent: true,
        level: window::Level::AlwaysOnTop,
        exit_on_close_request: false,
        #[cfg(windows)]
        platform_specific: window::settings::PlatformSpecific {
            skip_taskbar: true,
            drag_and_drop: false,
            ..Default::default()
        },
        ..window::Settings::default()
    }
}

fn with_handle(id: window::Id, act: impl FnOnce(Handle) + Send + 'static) -> Task<Message> {
    window::run(id, move |window| {
        if let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            act(Handle(handle.hwnd.get()));
        }
    })
    .discard()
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
