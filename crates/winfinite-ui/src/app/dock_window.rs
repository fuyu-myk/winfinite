//! The parts of the app that belong to the dock.

mod mouse;

use super::windows::{open_window, with_handle};
use super::{App, Mailbox, Message};
use crate::dock::colors::Colors;
use crate::dock::icons::{Icons, Loaded, Sides};
use crate::dock::layout::{Layout, Sizes, Slot, Texts, reserved_depth, slots, window_depth};
use crate::dock::options::{Edge, Growth, Options};
use crate::dock::programs::{self, Button, first_pins};
use crate::dock::state::{Next, State};
use crate::island::pacer::{Pace, Pacer};
use crate::look::Look;
use crate::view::dock::{Event as MouseEvent, Scene, Wakes};
use crate::view::panels::scale;
use iced::{Element, Point, Rectangle, Size, Task, window};
use jiff::Zoned;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use std::{io, thread};
use winfinite_platform::bar::{self, Bar, BarEvent};
use winfinite_platform::clock::clock;
use winfinite_platform::desktop::DesktopEvent;
use winfinite_platform::pinned::{self, Frame, Room};
use winfinite_platform::programs::{Pinned, Program, Window, pinned_to_taskbar};
use winfinite_platform::window::{self as native, Area, Handle};
use winfinite_platform::{power, startup, taskbar, wallpaper};
use winfinite_theme::{Color, accent_of};

/// Enough to find the main colour.
const WALLPAPER_SIDE: u32 = 96;
/// Other windows and the icons follow a slider only once it rests.
const SETTLING: Duration = Duration::from_millis(250);

#[derive(Debug, Clone)]
pub enum Event {
    Bar(BarEvent),
    Ready(Handle),
    /// The dock asked to be woken up now.
    Paced,
    Mouse(MouseEvent),
    Loaded(Loaded),
    Accent(Option<Color>),
    Pinned(Vec<Pinned>),
}

/// The part of the window that shows something and reacts to the mouse.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Cut {
    Bar(Rectangle),
    Doorstep(Rectangle),
    Whole,
}

pub(super) struct Dock {
    id: window::Id,
    handle: Option<Handle>,
    room: Option<Room>,
    open: Vec<Window>,
    front: Option<Handle>,
    buttons: Vec<Button>,
    state: State,
    now: Instant,
    icons: Icons,
    texts: Texts,
    accent: Option<Color>,
    badges: BTreeMap<String, u32>,
    /// The program that the open menu is about.
    asked: Option<Button>,
    is_covered: bool,
    cut: Option<Cut>,
    /// When the clock shows something else.
    minute: Instant,
    /// When other windows and the icons follow the options.
    settles: Option<Instant>,
    pacer: Pacer,
    /// Ends first, so that the taskbar is back before the dock goes.
    bar: Bar,
}

impl Dock {
    fn start(folder: PathBuf, id: window::Id, mailbox: &Mailbox) -> io::Result<Dock> {
        let send = |mailbox: &Mailbox| {
            let mailbox = mailbox.clone();
            move |event| mailbox.send(Message::Dock(event))
        };
        let pacer = Pacer::start({
            let send = send(mailbox);
            move || send(Event::Paced)
        })?;
        let bar = Bar::start(folder, {
            let send = send(mailbox);
            move |event| send(Event::Bar(event))
        })?;
        let now = Instant::now();
        Ok(Dock {
            id,
            handle: None,
            room: None,
            open: Vec::new(),
            front: None,
            buttons: Vec::new(),
            state: State::new(now),
            now,
            icons: Icons::default(),
            texts: Texts::default(),
            accent: None,
            badges: BTreeMap::new(),
            asked: None,
            is_covered: false,
            cut: None,
            minute: now,
            settles: None,
            pacer,
            bar,
        })
    }

    /// The size of the window in logical pixels.
    fn window(&self, options: &Options) -> Size {
        let Some(Room { frame, scale }) = self.room else {
            return Size::new(1.0, 1.0);
        };
        if options.edge == Edge::Bottom {
            Size::new(frame.width as f32 / scale, window_depth(options))
        } else {
            Size::new(window_depth(options), frame.height as f32 / scale)
        }
    }

    fn sizes(&self, options: &Options, look: &Look) -> (Sizes, Vec<Slot>) {
        let slots = slots(options, self.buttons.len(), self.texts.battery.is_some());
        let window = self.window(options);
        let sizes = Sizes::fitting(options, window, scale(look), &slots, &self.texts);
        (sizes, slots)
    }

    fn layout(&self, options: &Options, look: &Look) -> Layout {
        let (sizes, slots) = self.sizes(options, look);
        let touch = self.state.touch(self.now);
        let shown = self.state.shown(self.now);
        Layout::new(sizes, &slots, &self.texts, touch, shown)
    }

    /// Reads the clock and the battery.
    fn read(&mut self) {
        let (time, date) = clock().unwrap_or_else(|| {
            let now = Zoned::now();
            let part = |format| now.strftime(format).to_string();
            (part("%H:%M"), part("%d-%m-%Y"))
        });
        self.texts = Texts {
            time,
            date,
            battery: power::battery(),
        };
        let now = Zoned::now();
        let past = now.second() as u64 * 1000 + now.millisecond() as u64;
        let rest = 60_000_u64.saturating_sub(past).max(1);
        self.minute = Instant::now() + Duration::from_millis(rest);
    }

    fn read_wallpaper(&self, mailbox: &Mailbox) {
        let mailbox = mailbox.clone();
        let read = move || {
            let picture = wallpaper::load(WALLPAPER_SIDE);
            let accent = picture.and_then(|picture| accent_of(&picture.pixels));
            mailbox.send(Message::Dock(Event::Accent(accent)));
        };
        // Without another thread it keeps the colour that it has.
        thread::Builder::new().spawn(read).ok();
    }

    fn sort(&mut self, options: &Options) {
        let pins = options.pins.as_deref().unwrap_or_default();
        self.buttons = programs::buttons(pins, &self.open, &self.icons.names);
    }

    /// Puts the window at its edge.
    fn place(&mut self, options: &Options) {
        let (Some(handle), Some(Room { frame, scale })) = (self.handle, self.room) else {
            return;
        };
        let depth = (window_depth(options) * scale).ceil() as i32;
        let place = match options.edge {
            Edge::Bottom => Frame {
                y: frame.bottom() - depth,
                height: depth,
                ..frame
            },
            Edge::Left => Frame {
                width: depth,
                ..frame
            },
            Edge::Right => Frame {
                x: frame.right() - depth,
                width: depth,
                ..frame
            },
        };
        bar::put(handle, place);
    }

    /// Lets clicks beside the dock through to other windows.
    fn cut(&mut self, options: &Options, look: &Look) {
        let Some(handle) = self.handle.filter(|_| self.room.is_some()) else {
            return;
        };
        let layout = self.layout(options, look);
        let is_resting = self.state.point().is_none() && self.state.touch(self.now).is_none();
        let cut = match self.state.shown(self.now) {
            0.0 => Cut::Doorstep(layout.sizes.doorstep(layout.bar)),
            1.0 if is_resting && self.asked.is_none() => Cut::Bar(layout.bar),
            _ => Cut::Whole,
        };
        if self.cut.replace(cut) != Some(cut) {
            let area = match cut {
                Cut::Bar(area) | Cut::Doorstep(area) => area,
                Cut::Whole => layout.sizes.whole(),
            };
            native::limit_to(
                handle,
                Area {
                    x: area.x,
                    y: area.y,
                    width: area.width,
                    height: area.height,
                },
            );
        }
    }

    /// Shows the window as soon as it has its place, unless something else has it.
    fn show(&mut self) {
        let Some(handle) = self.handle.filter(|_| self.room.is_some()) else {
            return;
        };
        if self.is_covered {
            native::hide(handle);
        } else {
            native::show(handle);
            self.bar.keep_on_top(handle);
        }
    }

    fn request_icons(&mut self, options: &Options, look: &Look, mailbox: &Mailbox) {
        let Some(room) = self.room else {
            return;
        };
        let (sizes, _) = self.sizes(options, look);
        let side = |factor: f32| (sizes.icon * factor * room.scale).round() as u32;
        let sides = Sides {
            rest: side(1.0),
            grown: side(options.growth.factor()),
        };
        let mailbox = mailbox.clone();
        let loaded = move |loaded| mailbox.send(Message::Dock(Event::Loaded(loaded)));
        // Without another thread there are letters in place of the icons.
        self.icons.request(&self.buttons, sides, loaded).ok();
    }

    /// Wakes the app up when something that is shown changes next.
    fn sleep(&self, options: &Options) {
        let minute = (!self.is_covered).then_some(self.minute);
        let follows = options.growth != Growth::Off;
        let next = match self.state.next(self.now, follows) {
            Next::Now if !self.is_covered => return self.pacer.set(Pace::Screen),
            Next::At(time) => Some(time),
            _ => None,
        };
        let times = [minute, next, self.settles];
        let soonest = times.into_iter().flatten().min();
        self.pacer.set(soonest.map_or(Pace::Never, Pace::At));
    }

    /// Asks Windows where the mouse is.
    fn mouse(&self) -> Option<Point> {
        let (x, y) = pinned::cursor()?;
        let corner = pinned::frame(self.handle?)?;
        let scale = self.room?.scale;
        let part = |length: i32| length as f32 / scale;
        Some(Point::new(part(x - corner.x), part(y - corner.y)))
    }

    /// The button at a point, and its slot.
    fn at(&self, point: Point, options: &Options, look: &Look) -> Option<(Slot, Option<usize>)> {
        let layout = self.layout(options, look);
        let slot = layout.spots[layout.hit(point)?].slot;
        Some(match slot {
            Slot::Program(index) => (slot, Some(index)),
            _ => (slot, None),
        })
    }

    fn badge(&self, program: &Program) -> u32 {
        let counts = self.badges.iter();
        counts
            .filter(|(id, _)| program.has_id(id))
            .fold(0, |all, (_, count)| all.saturating_add(*count))
    }

    fn scene<'a>(&'a self, options: &'a Options, look: &Look) -> Scene<'a> {
        let layout = self.layout(options, look);
        let hovered = self.state.point().and_then(|point| layout.hit(point));
        let dragged = self.state.dragged().zip(self.state.point());
        let dragged = dragged.and_then(|(key, mouse)| {
            let index = self.buttons.iter().position(|button| button.key() == key)?;
            Some((index, mouse))
        });
        let is_away = self.state.shown(self.now) < 1.0;
        let is_growing = options.growth != Growth::Off;
        let is_awake = (is_growing && self.state.is_followed()) || dragged.is_some();
        let badges = self.buttons.iter();
        Scene {
            hovered,
            dragged,
            buttons: &self.buttons,
            texts: &self.texts,
            icons: &self.icons,
            options,
            colors: Colors::new(
                options,
                look.palette(),
                self.accent,
                look.is_high_contrast(),
            ),
            front: self.front,
            badges: badges.map(|button| self.badge(&button.program)).collect(),
            has_label: options.has_labels && self.asked.is_none(),
            wakes: if is_awake {
                Wakes::Never
            } else if is_growing || is_away || self.state.hold.is_some() {
                Wakes::Always
            } else {
                Wakes::ForSlots
            },
            font: look.font,
            scale: self.room.map_or(1.0, |room| room.scale),
            layout,
        }
    }
}

impl App {
    /// Starts or ends the dock to match the settings.
    pub(super) fn update_dock(&mut self) -> Task<Message> {
        match (&self.dock, self.settings.dock.is_on) {
            (None, true) => self.start_dock(),
            (Some(_), false) => self.stop_dock(),
            (Some(_), true) => {
                self.dress_dock();
                Task::none()
            }
            (None, false) => {
                if self.settings.dock.started_before.is_some() {
                    self.start_as_before();
                    self.save_settings();
                }
                // The program may have ended without bringing the taskbar back.
                let folder = self.folder.clone();
                thread::spawn(move || taskbar::restore(&folder).ok());
                Task::none()
            }
        }
    }

    fn start_dock(&mut self) -> Task<Message> {
        let (id, opened) = open_window(Size::new(1.0, 1.0), window::Level::AlwaysOnTop, false);
        let dock = match Dock::start(self.folder.clone(), id, &self.mailbox) {
            Ok(dock) => dock,
            Err(e) => {
                self.page.complain(format!("The dock can't be shown: {e}"));
                return opened.chain(window::close(id));
            }
        };
        dock.read_wallpaper(&self.mailbox);
        self.dock = Some(dock);
        self.start_at_sign_in();
        if self.settings.dock.pins.is_none() {
            let mailbox = self.mailbox.clone();
            thread::spawn(move || {
                mailbox.send(Message::Dock(Event::Pinned(pinned_to_taskbar())));
            });
        }
        self.refresh_dock();
        let mailbox = self.mailbox.clone();
        opened.chain(with_handle(id, move |handle| {
            mailbox.send(Message::Dock(Event::Ready(handle)));
        }))
    }

    /// Switches the dock off and brings the taskbar back.
    pub(super) fn stop_dock(&mut self) -> Task<Message> {
        let closed = self.dock.take().map(|dock| window::close(dock.id));
        self.settings.dock.is_on = false;
        self.start_as_before();
        self.save_settings();
        closed.unwrap_or_else(Task::none)
    }

    /// The taskbar is hidden from the start, so the dock has to be there from the start.
    fn start_at_sign_in(&mut self) {
        let was_enabled = startup::is_enabled().unwrap_or_default();
        if self.settings.dock.started_before.is_none() {
            self.settings.dock.started_before = Some(was_enabled);
            self.save_settings();
        }
        if !was_enabled && let Err(e) = startup::set_enabled(true) {
            let message = format!("WinFinite can't start when you sign in: {e}");
            self.page.complain(message);
        }
        self.page.starts_with_windows = true;
        self.page.is_start_blocked = startup::is_blocked().unwrap_or_default();
    }

    fn start_as_before(&mut self) {
        let Some(was_enabled) = self.settings.dock.started_before.take() else {
            return;
        };
        if !was_enabled {
            match startup::set_enabled(false) {
                Ok(()) => self.page.starts_with_windows = false,
                Err(e) => {
                    let message = format!("WinFinite still starts when you sign in: {e}");
                    self.page.complain(message);
                }
            }
        }
    }

    /// Follows changed options, another theme or another screen.
    pub(super) fn dress_dock(&mut self) {
        if let Some(dock) = &mut self.dock {
            dock.settles = Some(Instant::now() + SETTLING);
            dock.place(&self.settings.dock);
        }
        self.refresh_dock();
    }

    /// Call this after every change to what the dock shows.
    fn refresh_dock(&mut self) {
        let (options, look) = (&self.settings.dock, &self.look);
        let Some(dock) = &mut self.dock else {
            return;
        };
        dock.now = Instant::now();
        let is_animated = look.resolved.theme.motion.milliseconds > 0;
        let grows = options.growth != Growth::Off;
        dock.state
            .set_up(grows, options.hides_itself, is_animated, dock.now);
        dock.read();
        dock.sort(options);
        dock.cut(options, look);
        dock.sleep(options);
    }

    /// Other windows make room, and the icons get their size.
    fn settle_dock(&mut self) {
        let (options, look) = (&self.settings.dock, &self.look);
        if let Some(dock) = &mut self.dock {
            dock.settles = None;
            dock.bar
                .reserve(options.edge.into(), reserved_depth(options));
            dock.request_icons(options, look, &self.mailbox);
        }
    }

    pub(super) fn on_dock(&mut self, event: Event) -> Task<Message> {
        let (options, look) = (&self.settings.dock, &self.look);
        let Some(dock) = &mut self.dock else {
            return Task::none();
        };
        match event {
            Event::Bar(event) => return self.on_bar(event),
            Event::Mouse(event) => return self.on_dock_mouse(event),
            Event::Paced => {
                dock.pacer.handled();
                if dock.settles.is_some_and(|time| time <= Instant::now()) {
                    self.settle_dock();
                }
                self.follow_mouse();
            }
            Event::Ready(handle) => {
                native::pin(handle);
                dock.handle = Some(handle);
                dock.bar
                    .reserve(options.edge.into(), reserved_depth(options));
                dock.place(options);
                dock.cut(options, look);
                dock.show();
            }
            Event::Loaded(loaded) => {
                dock.icons.loaded(loaded);
                dock.sort(options);
            }
            Event::Accent(accent) => dock.accent = accent,
            Event::Pinned(pinned) => {
                self.settings.dock.pins = Some(first_pins(pinned));
                self.save_settings();
                self.refresh_dock();
                self.settle_dock();
            }
        }
        Task::none()
    }

    fn on_bar(&mut self, event: BarEvent) -> Task<Message> {
        let options = &self.settings.dock;
        let Some(dock) = &mut self.dock else {
            return Task::none();
        };
        match event {
            BarEvent::Placed(room) => {
                let is_first = dock.room.is_none();
                dock.room = Some(room);
                dock.cut = None;
                dock.place(options);
                self.refresh_dock();
                if let Some(dock) = self.dock.as_mut().filter(|_| is_first) {
                    dock.show();
                }
                self.settle_icons();
            }
            BarEvent::Windows { open, front } => {
                let is_same = dock.open == open;
                dock.open = open;
                dock.front = front;
                if !is_same {
                    self.refresh_dock();
                    self.settle_icons();
                }
            }
            BarEvent::Covered(is_covered) => {
                dock.is_covered = is_covered;
                dock.state.point_at(None, Instant::now());
                self.refresh_dock();
                if let Some(dock) = &mut self.dock {
                    dock.show();
                }
            }
            BarEvent::Chosen(number) => return self.on_menu(number),
            BarEvent::Failed(reason) => {
                let stopped = self.stop_dock();
                let opened = self.open_settings();
                let message = format!("The dock can't take the place of the taskbar: {reason}");
                self.page.complain(message);
                return Task::batch([stopped, opened]);
            }
        }
        Task::none()
    }

    fn settle_icons(&mut self) {
        if let Some(dock) = &mut self.dock {
            dock.request_icons(&self.settings.dock, &self.look, &self.mailbox);
        }
    }

    /// Passes on what the whole program is told about Windows.
    pub(super) fn tell_dock(&mut self, event: &DesktopEvent) {
        match (event, &self.dock) {
            (DesktopEvent::WallpaperChanged, Some(dock)) => dock.read_wallpaper(&self.mailbox),
            (DesktopEvent::PowerChanged | DesktopEvent::TimeChanged, Some(_)) => {
                self.refresh_dock();
            }
            _ => {}
        }
    }

    /// Shows how many news every app has. The ids are those that Windows uses in notifications.
    pub fn set_badges(&mut self, counts: BTreeMap<String, u32>) {
        if let Some(dock) = &mut self.dock {
            dock.badges = counts;
        }
    }

    pub(super) fn dock_view(&self, id: window::Id) -> Option<Element<'_, Message>> {
        let dock = self.dock.as_ref().filter(|dock| dock.id == id)?;
        let scene = dock.scene(&self.settings.dock, &self.look);
        Some(Element::from(scene).map(|event| Message::Dock(Event::Mouse(event))))
    }

    pub(super) fn dock_title(&self, id: window::Id) -> Option<&'static str> {
        let dock = self.dock.as_ref()?;
        (dock.id == id).then_some("Dock")
    }
}
