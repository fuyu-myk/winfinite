//! The parts of the app that belong to the widgets.

use super::live::Live;
use super::windows::{announce, open_window};
use super::{App, Message};
use crate::island::{Front, Shown};
use crate::look::Look;
use crate::view::island as island_view;
use crate::view::panels::scale;
use crate::view::widgets::{self as widgets_view, Event};
use crate::widget::layout::{enlarge, first_free, keep_inside, snap};
use crate::widget::{Kind, Place, is_on};
use iced::{Element, Size, Task, window};
use jiff::civil::Weekday;
use winfinite_platform::desktop::Subject;
use winfinite_platform::pinned::{self, Frame, Room};
use winfinite_platform::window::{self as native, Handle};

/// How close a widget has to be to line up with others, in logical pixels.
const REACH: f32 = 10.0;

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
                Front::Desktop => pinned::raise_above_desktop(handle),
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
                pinned::raise_above_desktop(handle);
            }
        }
        self.settle()
    }

    /// Puts a widget where it was left, or finds a place for a new one.
    fn place_widget(&mut self, id: window::Id) {
        let Some((kind, size, handle)) = self
            .widgets
            .find(id)
            .filter(|widget| widget.held.is_none())
            .and_then(|widget| Some((widget.kind, widget.size, widget.handle?)))
        else {
            return;
        };
        let choice = self.settings.widgets.entry(kind).or_default();
        // The main screen starts at zero.
        let (x, y) = choice.place.map_or((0, 0), |place| (place.x, place.y));
        let Some((live, room)) = self.live.as_ref().zip(pinned::room_near(x, y)) else {
            return;
        };
        // Windows may not have changed the size for this screen yet.
        let frame = Frame {
            x,
            y,
            width: pixels(size.width, room),
            height: pixels(size.height, room),
        };
        let scale = percent(room, &live.look);
        if let Some(place) = choice.place {
            let kept = if place.scale == scale {
                keep_inside(frame, room.frame)
            } else {
                enlarge(frame, room.frame, place.factor_to(scale))
            };
            pinned::move_to(handle, kept.x, kept.y);
            return;
        }
        let mut others = self.widgets.others(id);
        if self.settings.island {
            others.push(island_place(room, &live.look));
        }
        let free = first_free(frame, &others, room.frame, pixels(widgets_view::GAP, room));
        choice.place = Some(Place {
            x: free.x,
            y: free.y,
            scale,
        });
        pinned::move_to(handle, free.x, free.y);
        self.save_settings();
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
        let others = self.widgets.others(id);
        let Some(widget) = self.widgets.find_mut(id) else {
            return Task::none();
        };
        let (Some(hold), Some(handle)) = (&mut widget.held, widget.handle) else {
            return Task::none();
        };
        let Some(frame) = pinned::frame(handle) else {
            return Task::none();
        };
        // The lock screen, for example, keeps the end of a drag to itself.
        if !is_held || !pinned::is_button_down() {
            let is_moved = widget.held.take().is_some_and(|hold| hold.is_moved);
            let room = pinned::room_near(frame.x, frame.y);
            if let (true, Some(live), Some(room)) = (is_moved, &self.live, room) {
                let choice = self.settings.widgets.entry(widget.kind).or_default();
                choice.place = Some(Place {
                    x: frame.x,
                    y: frame.y,
                    scale: percent(room, &live.look),
                });
                self.save_settings();
            }
            return Task::none();
        }
        if let Some((x, y)) = pinned::cursor()
            && let Some(room) = pinned::room_near(x, y)
        {
            let moved = Frame {
                // It is smaller on some screens.
                x: x - hold.at.0.min(frame.width),
                y: y - hold.at.1.min(frame.height),
                ..frame
            };
            let (gap, reach) = (pixels(widgets_view::GAP, room), pixels(REACH, room));
            let place = snap(moved, &others, room.frame, gap, reach);
            if place != frame {
                hold.is_moved = true;
                pinned::move_to(handle, place.x, place.y);
            }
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
