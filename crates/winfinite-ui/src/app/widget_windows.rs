//! The parts of the app that belong to the widgets.

use super::live::Live;
use super::windows::{announce, open_window};
use super::{App, Message};
use crate::island::{Front, Shown};
use crate::look::Look;
use crate::view::island as island_view;
use crate::view::panels::scale;
use crate::view::widgets::{self as widgets_view, Event};
use crate::widget::layout::{Carried, carry_over, first_free, snap, untangle};
use crate::widget::{Kind, Place, is_on};
use iced::{Element, Size, Task, window};
use jiff::civil::Weekday;
use std::time::{Duration, Instant};
use winfinite_platform::desktop::Subject;
use winfinite_platform::pinned::{self, Frame, Room};
use winfinite_platform::window::{self as native, Handle};

/// How close a widget has to be to line up with others, in logical pixels.
const REACH: f32 = 10.0;
/// How long the end of a drag can take to arrive.
const LONGEST_DELAY: Duration = Duration::from_secs(1);

#[derive(Default)]
pub(super) struct Widgets {
    windows: Vec<WidgetWindow>,
    /// Its menu was opened last.
    asked: Option<Kind>,
}

struct WidgetWindow {
    kind: Kind,
    id: window::Id,
    size: Size,
    handle: Option<Handle>,
    held: Option<Hold>,
}

struct Hold {
    /// Where the mouse holds the widget, counted from its corner.
    at: (i32, i32),
    is_moved: bool,
    /// When the button was still down.
    seen: Instant,
}

impl Hold {
    /// Nobody holds it, but the end was never reported. The lock screen keeps that to itself.
    fn is_lost(&self) -> bool {
        !pinned::is_button_down() && self.seen.elapsed() > LONGEST_DELAY
    }
}

impl WidgetWindow {
    /// Moves to the mouse, and returns the new place with its screen.
    fn follow(&mut self, others: &[Frame]) -> Option<(Frame, Room)> {
        let (hold, handle) = (self.held.as_mut()?, self.handle?);
        let frame = pinned::frame(handle)?;
        if hold.is_lost() {
            return Some((frame, pinned::room_near(frame.x, frame.y)?));
        }
        hold.seen = Instant::now();
        let (x, y) = pinned::cursor()?;
        let room = pinned::room_near(x, y)?;
        let moved = Frame {
            // It is smaller on some screens.
            x: x - hold.at.0.min(frame.width),
            y: y - hold.at.1.min(frame.height),
            ..frame
        };
        // A click alone doesn't line it up.
        if moved == frame {
            return Some((frame, room));
        }
        let (gap, reach) = (pixels(widgets_view::GAP, room), pixels(REACH, room));
        let place = snap(moved, others, room.frame, gap, reach);
        if place != frame {
            hold.is_moved = true;
            pinned::move_to(handle, place.x, place.y);
        }
        Some((place, room))
    }
}

impl Widgets {
    pub(super) fn shown(&self, is_on_desktop: bool) -> Shown {
        let shown = self
            .windows
            .iter()
            .map(|widget| widget.kind.shown())
            .fold(Shown::default(), Shown::and);
        Shown {
            // Something moving would only distract from the program in front.
            bars: shown.bars && is_on_desktop,
            ..shown
        }
    }

    pub(super) fn is_dragged(&self) -> bool {
        self.windows.iter().any(|widget| widget.held.is_some())
    }

    pub(super) fn stay_on_desktop(&self, front: Front) {
        for handle in self.windows.iter().filter_map(|widget| widget.handle) {
            match front {
                Front::App => pinned::send_back(handle),
                Front::Desktop => pinned::settle(handle),
            }
        }
    }

    fn find(&self, id: window::Id) -> Option<&WidgetWindow> {
        self.windows.iter().find(|widget| widget.id == id)
    }

    fn find_mut(&mut self, id: window::Id) -> Option<&mut WidgetWindow> {
        self.windows.iter_mut().find(|widget| widget.id == id)
    }

    fn others(&self, id: window::Id) -> Vec<Frame> {
        let others = self.windows.iter().filter(|widget| widget.id != id);
        others
            .filter_map(|widget| pinned::frame(widget.handle?))
            .collect()
    }
}

fn pixels(logical: f32, room: Room) -> i32 {
    (logical * room.scale).round() as i32
}

impl App {
    /// Opens and closes windows until they match the settings.
    pub(super) fn update_widgets(&mut self) -> Task<Message> {
        let Some(live) = &self.live else {
            self.widgets.asked = None;
            let gone = std::mem::take(&mut self.widgets.windows);
            return Task::batch(gone.into_iter().map(|widget| window::close(widget.id)));
        };
        let mut tasks = Vec::new();
        for kind in Kind::ALL {
            let known = self.widgets.windows.iter().position(|w| w.kind == kind);
            match (known, is_on(&self.settings.widgets, kind)) {
                (None, true) => {
                    let size = widgets_view::size(kind, &live.look);
                    let (id, opened) = open_window(size, window::Level::Normal);
                    self.widgets.windows.push(WidgetWindow {
                        kind,
                        id,
                        size,
                        handle: None,
                        held: None,
                    });
                    tasks.push(opened.chain(announce(id, &self.mailbox)));
                }
                (Some(index), false) => {
                    tasks.push(window::close(self.widgets.windows.remove(index).id));
                }
                _ => {}
            }
        }
        // Nobody could stop its alarm.
        let has_timer = self.island.is_some() || is_on(&self.settings.widgets, Kind::Timer);
        if let Some(live) = self.live.as_mut().filter(|_| !has_timer) {
            live.rules.set_timer(live.rules.timer().cancel());
        }
        tasks.push(self.settle());
        Task::batch(tasks)
    }

    pub(super) fn widget_ready(&mut self, id: window::Id, handle: Handle) -> Task<Message> {
        if let Some(widget) = self.widgets.find_mut(id) {
            native::pin(handle);
            widget.handle = Some(handle);
            self.place_widget(id);
            pinned::send_back(handle);
            native::show(handle);
            if self.live.as_ref().is_some_and(Live::is_on_desktop) {
                pinned::settle(handle);
            }
        }
        self.settle()
    }

    /// Puts a widget where it was left, or finds a place for a new one.
    fn place_widget(&mut self, id: window::Id) {
        let Some((kind, handle)) = self
            .widgets
            .find(id)
            .filter(|widget| widget.held.is_none() || !pinned::is_button_down())
            .and_then(|widget| Some((widget.kind, widget.handle?)))
        else {
            return;
        };
        if let Some(kept) = self.kept_place(kind) {
            pinned::move_to(handle, kept.x, kept.y);
            return;
        }
        let Some((live, room)) = self.live.as_ref().zip(main_room()) else {
            return;
        };
        let mut others = self.widgets.others(id);
        if self.settings.island {
            others.push(island_place(room, &live.look));
        }
        let widget = frame_of(kind, (0, 0), room, &live.look);
        let free = first_free(widget, &others, room.frame, pixels(widgets_view::GAP, room));
        let place = Place::new(free, room.frame, percent(room, &live.look));
        self.settings.widgets.entry(kind).or_default().place = Some(place);
        pinned::move_to(handle, free.x, free.y);
        self.save_settings();
    }

    /// Where a widget that has a place goes on the screens of today.
    fn kept_place(&self, kind: Kind) -> Option<Frame> {
        let look = &self.live.as_ref()?.look;
        let widgets = &self.settings.widgets;
        let last = carry(kind, widgets.get(&kind)?.place?, look)?;
        let earlier = widgets
            .iter()
            .filter(|(other, choice)| **other < kind && choice.is_on)
            .filter_map(|(other, choice)| carry(*other, choice.place?, look));
        let island = main_room().filter(|_| self.settings.island);
        let island = island.map(|room| island_place(room, look));
        untangle(earlier.chain([last]), island).pop()
    }

    pub(super) fn dress_widgets(&mut self) -> Task<Message> {
        let Some(live) = &self.live else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        for widget in &mut self.widgets.windows {
            let size = widgets_view::size(widget.kind, &live.look);
            if size != widget.size {
                widget.size = size;
                tasks.push(window::resize(widget.id, size));
            }
        }
        let ids: Vec<window::Id> = self.widgets.windows.iter().map(|w| w.id).collect();
        for id in ids {
            self.place_widget(id);
        }
        Task::batch(tasks)
    }

    pub(super) fn on_widget_window(&mut self, id: window::Id, event: &window::Event) {
        if let window::Event::Resized(_) | window::Event::Rescaled(_) = event {
            self.place_widget(id);
        }
    }

    pub(super) fn on_widget(&mut self, id: window::Id, event: Event) -> Task<Message> {
        let Some(widget) = self.widgets.find_mut(id) else {
            return Task::none();
        };
        match event {
            Event::Held => {
                let corner = widget.handle.and_then(pinned::frame);
                widget.held = pinned::cursor().zip(corner).map(|((x, y), corner)| Hold {
                    at: (x - corner.x, y - corner.y),
                    is_moved: false,
                    seen: Instant::now(),
                });
            }
            Event::Released => return self.drag_widget(id, false),
            Event::AskToRemove => {
                self.widgets.asked = Some(widget.kind);
                if let Some(desktop) = &self.desktop {
                    desktop.ask_about(Subject::Widget);
                }
            }
            Event::Panel(event) => {
                if let Some(live) = &mut self.live {
                    live.on_panel(event);
                }
            }
        }
        self.settle()
    }

    /// Follows the mouse until the button is let go.
    pub(super) fn drag_widget(&mut self, id: window::Id, is_held: bool) -> Task<Message> {
        let hold = self
            .widgets
            .find(id)
            .and_then(|widget| widget.held.as_ref());
        let is_lost = hold.is_some_and(Hold::is_lost);
        // It was let go already, which is reported next.
        if is_held && !is_lost && !pinned::is_button_down() {
            return Task::none();
        }
        let others = self.widgets.others(id);
        let place = self
            .widgets
            .find_mut(id)
            .and_then(|widget| widget.follow(&others));
        let Some(widget) = self.widgets.find_mut(id).filter(|_| !is_held || is_lost) else {
            return Task::none();
        };
        let is_moved = widget.held.take().is_some_and(|hold| hold.is_moved);
        let kind = widget.kind;
        if let (true, Some((frame, room)), Some(live)) = (is_moved, place, &self.live) {
            let choice = self.settings.widgets.entry(kind).or_default();
            choice.place = Some(Place::new(frame, room.frame, percent(room, &live.look)));
            self.save_settings();
        }
        Task::none()
    }

    /// Chosen from the menu of a widget.
    pub(super) fn remove_widget(&mut self) -> Task<Message> {
        if let Some(kind) = self.widgets.asked.take() {
            self.settings.widgets.entry(kind).or_default().is_on = false;
            self.save_settings();
        }
        // The menu took the keyboard, and nobody remembers from whom after the last widget.
        if let Some(live) = &self.live {
            live.give_focus_back();
        }
        self.follow_choices()
    }

    pub(super) fn widget_view(&self, id: window::Id) -> Option<Element<'_, Message>> {
        let (widget, live) = self.widgets.find(id).zip(self.live.as_ref())?;
        let start = Weekday::from_monday_zero_offset(self.preferences.week_start)
            .unwrap_or(Weekday::Monday);
        let view = widgets_view::view(widget.kind, live.facts(), start, &live.look);
        Some(view.map(move |event| Message::Widget(id, event)))
    }

    pub(super) fn widget_title(&self, id: window::Id) -> Option<&'static str> {
        self.widgets.find(id).map(|widget| widget.kind.label())
    }
}

fn main_room() -> Option<Room> {
    // The main screen starts at zero.
    pinned::room_near(0, 0)
}

/// Windows may not have changed the size of the window for this screen yet.
fn frame_of(kind: Kind, (x, y): (i32, i32), room: Room, look: &Look) -> Frame {
    let size = widgets_view::size(kind, look);
    Frame {
        x,
        y,
        width: pixels(size.width, room),
        height: pixels(size.height, room),
    }
}

fn carry(kind: Kind, place: Place, look: &Look) -> Option<Carried> {
    let room = pinned::room_near(place.x, place.y)?;
    let scale = percent(room, look);
    let widget = frame_of(kind, (place.x, place.y), room, look);
    let factor = place.factor_to(scale);
    Some(Carried {
        frame: carry_over(widget, place.screen(), room.frame, factor),
        room: room.frame,
        gap: pixels(widgets_view::GAP, room),
        is_changed: place.scale != scale || place.screen() != room.frame,
    })
}

fn island_place(room: Room, look: &Look) -> Frame {
    let size = island_view::reach(look);
    let width = pixels(size.width, room);
    Frame {
        x: room.frame.x + (room.frame.width - width) / 2,
        y: room.frame.y,
        width,
        height: pixels(size.height, room),
    }
}

fn percent(room: Room, look: &Look) -> u32 {
    (room.scale * scale(look) * 100.0).round() as u32
}
