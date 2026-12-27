//! The parts of the app that belong to the island.

use super::windows::with_handle;
use super::{App, Mailbox, Message};
use crate::island::motion::{Fade, Motion, Shape};
use crate::island::pacer::{Pace, Pacer};
use crate::island::{Activity, Face, Front, Island};
use crate::look::Look;
use crate::view::island::{self as island_view, Event, GAP, Pill, Scene, TimerEvent};
use crate::view::launcher as launcher_view;
use iced::widget::{image, operation};
use iced::{Element, Size, Subscription, Task, event, keyboard, mouse, window};
use jiff::Zoned;
use std::time::{Duration, Instant};
use std::{io, thread};
use winfinite_platform::desktop::DesktopEvent;
use winfinite_platform::media::{Media, MediaCommand, Track, play_alarm};
use winfinite_platform::power::{self, Battery};
use winfinite_platform::wallpaper;
use winfinite_platform::window::{self as native, Area, Handle, Screen};
use winfinite_theme::accent_of;

const BEAT: Duration = Duration::from_millis(100);
/// Enough to find the main colour.
const WALLPAPER_SIDE: u32 = 96;
/// The bars start over after this long, because small steps get lost in large numbers.
const LAP: u128 = 3_600_000;

pub(super) struct IslandWindow {
    pub(super) rules: Island,
    handle: Option<Handle>,
    size: Size,
    motion: Motion,
    fade: Fade,
    leaving: Option<Face>,
    now: Instant,
    time: Zoned,
    pill: Pill,
    pacer: Pacer,
    media: Media,
    battery: Option<Battery>,
    cover: Option<image::Handle>,
    accent: Option<winfinite_theme::Color>,
    wallpaper: Reading,
    ground: Look,
    entering_look: Look,
    leaving_look: Look,
    seek: Option<u16>,
    is_pressed: bool,
    asked: Option<Activity>,
    /// What gets the keyboard back when the island closes.
    behind: Option<Handle>,
    started: Instant,
    is_shown: bool,
    is_away: bool,
    limit: Option<Area>,
}

/// Only one thread reads the wallpaper at a time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Idle,
    Busy,
    /// It changed while it was read.
    Outdated,
}

impl IslandWindow {
    pub(super) fn start(look: &Look, mailbox: &Mailbox) -> io::Result<IslandWindow> {
        let pacer = Pacer::start({
            let mailbox = mailbox.clone();
            move || mailbox.send(Message::Paced)
        })?;
        let media = Media::start({
            let mailbox = mailbox.clone();
            move |track| mailbox.send(Message::Track(track))
        })?;
        let ground = look.on_island(None);
        let now = Instant::now();
        let mut island = IslandWindow {
            rules: Island::default(),
            handle: None,
            size: island_view::window(look),
            motion: Motion::resting(island_view::gone(look)),
            fade: Fade::default(),
            leaving: None,
            now,
            time: Zoned::now(),
            pill: Pill::default(),
            pacer,
            media,
            battery: power::battery(),
            cover: None,
            accent: None,
            wallpaper: Reading::Idle,
            entering_look: ground.clone().without_background(),
            leaving_look: ground.clone().without_background(),
            ground,
            seek: None,
            is_pressed: false,
            asked: None,
            behind: None,
            started: now,
            is_shown: false,
            is_away: false,
            limit: None,
        };
        island.read_wallpaper(mailbox);
        Ok(island)
    }

    fn read_wallpaper(&mut self, mailbox: &Mailbox) {
        if self.wallpaper != Reading::Idle {
            self.wallpaper = Reading::Outdated;
            return;
        }
        let mailbox = mailbox.clone();
        let started = thread::Builder::new().spawn(move || {
            let picture = wallpaper::load(WALLPAPER_SIDE);
            let accent = picture.and_then(|picture| accent_of(&picture.pixels));
            mailbox.send(Message::Accent(accent));
        });
        if started.is_ok() {
            self.wallpaper = Reading::Busy;
        }
    }

    pub(super) fn size(&self) -> Size {
        self.size
    }

    fn dress(&mut self, look: &Look) {
        self.ground = look.on_island(self.accent);
        self.entering_look = self.ground.clone().without_background();
        self.leaving_look = self.entering_look.clone();
        self.strengthen();
    }

    fn is_animated(&self) -> bool {
        self.ground.resolved.theme.motion.milliseconds > 0
    }

    /// Changes what is shown and fades from one to the other.
    fn change(&mut self, act: impl FnOnce(&mut Island)) {
        let before = self.rules.face();
        act(&mut self.rules);
        if self.rules.face() == before {
            return;
        }
        self.seek = None;
        self.is_pressed = false;
        if self.is_animated() {
            self.fade = Fade::start(Instant::now());
            // Drawing a list of results again and again would take too long for a smooth motion.
            self.leaving = Some(before).filter(|face| *face != Face::Search);
        }
    }

    fn strengthen(&mut self) {
        // Nothing new should appear while the island leaves.
        let is_leaving = self.fade.is_moving() && !self.rules.is_visible();
        self.entering_look.strength = if is_leaving {
            0.0
        } else {
            self.fade.entering(self.now)
        };
        self.leaving_look.strength = self.fade.leaving(self.now);
        if self.leaving_look.strength <= 0.0 {
            self.leaving = None;
        }
    }

    fn move_to(&mut self, shape: Shape) {
        let is_growing_list = self.rules.face() == Face::Search && !self.fade.is_moving();
        self.motion = if self.is_animated() && !is_growing_list {
            self.motion.towards(shape, self.now)
        } else {
            Motion::resting(shape)
        };
    }

    /// Only does what is needed for the next picture. Returns whether that is all.
    fn is_only_moving(&mut self) -> bool {
        let was_moving = self.motion.is_moving() || self.fade.is_moving();
        self.motion = self.motion.advance(self.now);
        self.fade = self.fade.advance(self.now);
        self.strengthen();
        was_moving && (self.motion.is_moving() || self.fade.is_moving())
    }

    fn pace(&self) -> Pace {
        if self.motion.is_moving() || self.fade.is_moving() {
            return Pace::Screen;
        }
        let past = self.time.second() as u64 * 1000 + self.time.millisecond() as u64;
        let minute = self.now + Duration::from_millis(60_000_u64.saturating_sub(past).max(1));
        let next = self.rules.next_change(self.now, minute);
        let beat = self.has_moving_bars().then(|| self.now + BEAT);
        next.into_iter()
            .chain(beat)
            .min()
            .map_or(Pace::Never, Pace::At)
    }

    fn has_moving_bars(&self) -> bool {
        let is_playing = self.rules.track().is_some_and(|track| track.is_playing);
        let has_bars = match self.rules.face() {
            Face::Pill => self.pill.has_bars(),
            Face::Panel(activity) => activity == Activity::Music,
            Face::Search => false,
        };
        is_playing && has_bars && self.is_animated() && self.rules.is_visible()
    }

    /// Lets clicks through wherever nothing is drawn, and hides the window when it is empty.
    fn arrange(&mut self) {
        let Some(handle) = self.handle else { return };
        // The search opens where the cursor is, and the pill returns to the main screen.
        if self.is_away && self.rules.face() == Face::Pill && !self.motion.is_moving() {
            self.place(Screen::Main);
        }
        let is_needed = self.rules.is_visible() || self.motion.is_moving();
        let shape = self.motion.bounds();
        let area = Area {
            x: (self.size.width - shape.width) / 2.0,
            y: 0.0,
            width: shape.width + shape.bubble,
            height: shape.height + GAP,
        };
        if is_needed && self.limit != Some(area) {
            native::limit_to(handle, area);
            self.limit = Some(area);
        }
        if is_needed == self.is_shown {
            return;
        }
        self.is_shown = is_needed;
        if is_needed {
            native::show(handle);
        } else {
            native::hide(handle);
        }
    }

    fn place(&mut self, screen: Screen) {
        match screen {
            Screen::Main => self.is_away = false,
            Screen::WithCursor => self.is_away = true,
            Screen::Same => {}
        }
        // The other screen may enlarge things more or less.
        self.limit = None;
        if let Some(handle) = self.handle {
            native::place_at_top(handle, self.size.width, screen);
        }
    }

    /// Without a mouse button or a finger on it.
    fn let_go(&mut self) {
        self.is_pressed = false;
        self.seek = None;
    }

    fn take_focus(&self) {
        if let Some(handle) = self.handle {
            native::activate(handle);
        }
    }

    pub(super) fn give_focus_back(&self) {
        if let Some(behind) = self.behind {
            native::activate(behind);
        }
    }
}

impl App {
    /// Brings everything about the island in line with what it should show now.
    pub(super) fn settle(&mut self) -> Task<Message> {
        let Some(island) = &mut self.island else {
            return Task::none();
        };
        island.now = Instant::now();
        island.time = Zoned::now();
        if island.rules.advance(island.now) {
            // Without another thread it stays silent, but it still shows.
            thread::Builder::new().spawn(play_alarm).ok();
        }
        let (rules, look) = (&island.rules, &island.ground);
        island.pill = Pill::new(rules, island.battery, &island.time, island.now, look);
        let shape = if rules.is_visible() {
            island_view::shape(rules.face(), &island.pill, &self.launcher, look)
        } else {
            island_view::gone(look)
        };
        island.move_to(shape);
        island.strengthen();
        island.arrange();
        island.pacer.set(island.pace());
        Task::none()
    }

    pub(super) fn on_pace(&mut self) -> Task<Message> {
        let Some(island) = &mut self.island else {
            return Task::none();
        };
        island.pacer.handled();
        island.now = Instant::now();
        if island.is_only_moving() {
            return Task::none();
        }
        if !self.is_visible {
            self.launcher.reset();
        }
        self.settle()
    }

    pub(super) fn island_ready(&mut self, handle: Handle) -> Task<Message> {
        if let Some(island) = &mut self.island {
            native::float(handle);
            island.handle = Some(handle);
            island.place(Screen::Main);
        }
        let settled = self.settle();
        if self.is_visible {
            return settled.chain(self.open_search());
        }
        settled
    }

    pub(super) fn open_search(&mut self) -> Task<Message> {
        if let Some(island) = &mut self.island {
            island.change(Island::search);
            island.place(Screen::WithCursor);
        }
        let settled = self.settle();
        if let Some(island) = &self.island {
            island.take_focus();
        }
        settled.chain(operation::focus(launcher_view::INPUT))
    }

    /// Back to the pill, or out of sight while a program is in front.
    pub(super) fn close_island(&mut self) -> Task<Message> {
        if let Some(island) = &mut self.island {
            island.let_go();
            island.change(Island::close);
        }
        self.settle()
    }

    pub(super) fn dress_island(&mut self) -> Task<Message> {
        let Some(island) = &mut self.island else {
            return Task::none();
        };
        island.dress(&self.look);
        let size = island_view::window(&island.ground);
        let mut resized = Task::none();
        if size != island.size {
            island.size = size;
            resized = window::resize(self.window, size);
        }
        island.place(if island.is_away {
            Screen::Same
        } else {
            Screen::Main
        });
        resized.chain(self.settle())
    }

    /// The window is on a screen that enlarges things more or less than before.
    pub(super) fn on_rescaled(&mut self) -> Task<Message> {
        if let Some(island) = &mut self.island {
            island.place(Screen::Same);
        }
        self.settle()
    }

    pub(super) fn on_track(&mut self, track: Option<Track>) -> Task<Message> {
        if let Some(island) = &mut self.island {
            let now = Instant::now();
            let cover = track.as_ref().and_then(|track| track.cover.as_ref());
            let known = island.rules.track().and_then(|track| track.cover.as_ref());
            if cover != known {
                island.cover = cover.map(|cover| {
                    image::Handle::from_rgba(cover.width, cover.height, cover.pixels.clone())
                });
            }
            island.change(|rules| rules.set_track(track, now));
        }
        self.settle()
    }

    pub(super) fn on_accent(&mut self, accent: Option<winfinite_theme::Color>) -> Task<Message> {
        if let Some(island) = &mut self.island {
            island.accent = accent;
            island.dress(&self.look);
            if std::mem::replace(&mut island.wallpaper, Reading::Idle) == Reading::Outdated {
                island.read_wallpaper(&self.mailbox);
            }
        }
        Task::none()
    }

    pub(super) fn on_front(&mut self, window: Handle, is_app: bool) -> Task<Message> {
        if let Some(island) = &mut self.island {
            island.behind = Some(window);
            let front = if is_app { Front::App } else { Front::Desktop };
            island.change(|rules| rules.set_front(front));
        }
        self.settle()
    }

    /// The own settings window is a program like any other for the island. Windows doesn't report
    /// own windows.
    pub(super) fn on_settings_in_front(&self, settings: window::Id) -> Task<Message> {
        if self.island.is_none() {
            return Task::none();
        }
        let mailbox = self.mailbox.clone();
        with_handle(settings, move |window| {
            mailbox.send(Message::Desktop(DesktopEvent::FrontChanged {
                window,
                is_app: true,
            }));
        })
    }

    pub(super) fn on_power(&mut self) -> Task<Message> {
        if let Some(island) = &mut self.island {
            island.battery = power::battery();
        }
        self.settle()
    }

    pub(super) fn on_wallpaper(&mut self) -> Task<Message> {
        if let Some(island) = &mut self.island {
            island.read_wallpaper(&self.mailbox);
        }
        Task::none()
    }

    pub(super) fn hide_activity(&mut self) -> Task<Message> {
        if let Some(island) = &mut self.island
            && let Some(asked) = island.asked.take()
        {
            island.change(|rules| rules.hide(asked));
        }
        self.settle()
    }

    pub(super) fn on_island(&mut self, event: Event) -> Task<Message> {
        let Some(island) = &mut self.island else {
            return Task::none();
        };
        let now = Instant::now();
        match event {
            Event::Launcher(event) => return self.on_launcher(event),
            Event::Pressed => island.is_pressed = true,
            Event::Released if island.is_pressed => {
                island.change(|rules| rules.open(None, now));
            }
            Event::Released => {}
            Event::Open(activity) => island.change(|rules| rules.open(Some(activity), now)),
            Event::AskToHide(activity) => {
                island.asked = Some(activity);
                if let Some(desktop) = &self.desktop {
                    desktop.ask_to_hide();
                }
            }
            Event::Search => return self.show(),
            Event::Settings => {
                return Task::batch([self.close_island(), self.open_settings()]);
            }
            Event::Media(command) => island.media.send(command),
            Event::SeekTo(share) => island.seek = Some(share),
            Event::SeekDone => {
                if let Some(share) = island.seek.take() {
                    island.media.send(MediaCommand::Seek(share));
                }
            }
            Event::Timer(event) => {
                let timer = *island.rules.timer();
                island.rules.set_timer(match event {
                    TimerEvent::Minutes(minutes) => timer.set_minutes(minutes),
                    TimerEvent::Add(minutes) => timer.add_minutes(minutes, now),
                    TimerEvent::Toggle => timer.toggle(now),
                    TimerEvent::Cancel => timer.cancel(),
                });
            }
        }
        self.settle()
    }

    /// Pulling the pill down opens the search.
    pub(super) fn on_drag(&mut self, y: Option<f32>) -> Task<Message> {
        let Some(y) = y else {
            return self.on_island(Event::Released);
        };
        let is_pulled = self
            .island
            .as_ref()
            .is_some_and(|island| island.is_pressed && y > GAP + island.motion.target().height);
        if is_pulled { self.show() } else { Task::none() }
    }

    pub(super) fn island_view<'a>(&'a self, island: &'a IslandWindow) -> Element<'a, Message> {
        let rules = &island.rules;
        let look = &island.ground;
        let goal = island_view::shape(rules.face(), &island.pill, &self.launcher, look);
        let scene = Scene {
            island: rules,
            shape: island.motion.shape(island.now),
            goal,
            window: island.size,
            ground: look,
            look: &island.entering_look,
            leaving: island.leaving.map(|face| (face, &island.leaving_look)),
            pill: &island.pill,
            battery: island.battery,
            cover: island.cover.as_ref(),
            seek: island.seek,
            beat: (island.now.duration_since(island.started).as_millis() % LAP) as f32 / 1000.0,
            now: island.now,
            time: &island.time,
            launcher: &self.launcher,
            icons: &self.icons,
        };
        island_view::view(&scene).map(Message::Island)
    }

    pub(super) fn island_events(&self) -> Subscription<Message> {
        match &self.island {
            Some(island) if island.is_pressed => event::listen_with(drag),
            Some(island) if matches!(island.rules.face(), Face::Panel(_)) => {
                event::listen_with(escape)
            }
            _ => Subscription::none(),
        }
    }
}

fn drag(event: iced::Event, _: event::Status, window: window::Id) -> Option<Message> {
    match event {
        iced::Event::Mouse(mouse::Event::CursorMoved { position }) => {
            Some(Message::Dragged(window, Some(position.y)))
        }
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
            Some(Message::Dragged(window, None))
        }
        _ => None,
    }
}

fn escape(event: iced::Event, _: event::Status, window: window::Id) -> Option<Message> {
    use keyboard::key::Named;
    match event {
        iced::Event::Keyboard(keyboard::Event::KeyPressed {
            key: keyboard::Key::Named(Named::Escape),
            ..
        }) => Some(Message::Escape(window)),
        _ => None,
    }
}

/// Sends the native handle of a new window.
pub(super) fn announce(id: window::Id, mailbox: Mailbox) -> Task<Message> {
    with_handle(id, move |handle| {
        mailbox.send(Message::IslandReady(id, handle))
    })
}
