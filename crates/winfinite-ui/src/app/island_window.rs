//! The parts of the app that belong to the island.

use super::board::Board;
use super::live::Live;
use super::windows::with_handle;
use super::{App, Message};
use crate::island::hover::Hover;
use crate::island::motion::{Fade, Motion, Shape};
use crate::island::{Activity, Face, Front, Island, Shown, Tab};
use crate::launcher::Launcher;
use crate::look::Look;
use crate::view::island::{self as island_view, Event, GAP, Pill, Scene};
use crate::view::launcher as launcher_view;
use iced::widget::operation;
use iced::{Element, Size, Subscription, Task, event, keyboard, mouse, touch, window};
use std::time::Instant;
use winfinite_platform::desktop::{DesktopEvent, Subject};
use winfinite_platform::media::Track;
use winfinite_platform::pinned;
use winfinite_platform::power;
use winfinite_platform::window::{self as native, Area, Handle, Screen};

/// What a mouse or a finger that holds something does, counted from the upper edge of the window.
#[derive(Debug, Clone, Copy)]
pub enum Drag {
    At(f32),
    /// The mouse doesn't tell where.
    LetGo(Option<f32>),
}

pub(super) struct IslandWindow {
    pub(super) board: Board,
    pub(super) hover: Hover,
    handle: Option<Handle>,
    size: Size,
    motion: Motion,
    fade: Fade,
    leaving: Option<Face>,
    pill: Pill,
    entering_look: Look,
    leaving_look: Look,
    is_pressed: bool,
    asked: Option<Activity>,
    is_shown: bool,
    is_away: bool,
    limit: Option<Area>,
}

impl IslandWindow {
    pub(super) fn new(live: &Live, board: Board) -> IslandWindow {
        let content = live.look.clone().without_background();
        IslandWindow {
            board,
            hover: Hover::default(),
            handle: None,
            size: island_view::window(&live.look),
            motion: Motion::resting(island_view::gone(&live.look)),
            fade: Fade::default(),
            leaving: None,
            pill: Pill::default(),
            entering_look: content.clone(),
            leaving_look: content,
            is_pressed: false,
            asked: None,
            is_shown: false,
            is_away: false,
            limit: None,
        }
    }

    pub(super) fn size(&self) -> Size {
        self.size
    }

    fn dress(&mut self, live: &Live) {
        self.entering_look = live.look.clone().without_background();
        self.leaving_look = self.entering_look.clone();
        self.strengthen(live);
    }

    /// Changes what is shown and fades from one to the other.
    fn change(&mut self, live: &mut Live, act: impl FnOnce(&mut Island)) {
        let before = live.rules.face();
        act(&mut live.rules);
        if live.rules.face() == before {
            return;
        }
        live.seek = None;
        self.is_pressed = false;
        if live.is_animated() {
            self.fade = Fade::start(Instant::now());
            // Drawing a list of results again and again would take too long for a smooth motion.
            self.leaving = Some(before).filter(|face| *face != Face::Search);
        }
    }

    /// How far down the mouse is, counted from the upper edge of the window.
    fn pointer(&self) -> Option<f32> {
        let frame = pinned::frame(self.handle?)?;
        let (_, y) = pinned::cursor()?;
        Some((y - frame.y) as f32 * self.size.height / frame.height as f32)
    }

    fn strengthen(&mut self, live: &Live) {
        // Nothing new should appear while the island leaves.
        let is_leaving = self.fade.is_moving() && !live.rules.is_visible();
        self.entering_look.strength = if is_leaving {
            0.0
        } else {
            self.fade.entering(live.now)
        };
        self.leaving_look.strength = self.fade.leaving(live.now);
        if self.leaving_look.strength <= 0.0 {
            self.leaving = None;
        }
    }

    fn move_to(&mut self, shape: Shape, live: &Live) {
        let is_growing_list = live.rules.face() == Face::Search && !self.fade.is_moving();
        self.motion = if live.is_animated() && !is_growing_list {
            self.motion.towards(shape, live.now)
        } else {
            Motion::resting(shape)
        };
    }

    pub(super) fn is_moving(&self) -> bool {
        self.motion.is_moving() || self.fade.is_moving()
    }

    /// Only does what is needed for the next picture. Returns whether that is all.
    fn is_only_moving(&mut self, live: &Live) -> bool {
        let was_moving = self.is_moving();
        self.motion = self.motion.advance(live.now);
        self.fade = self.fade.advance(live.now);
        self.strengthen(live);
        was_moving && self.is_moving()
    }

    pub(super) fn shown(&self, live: &Live) -> Shown {
        live.rules.shown(self.pill.has_bars())
    }

    fn settle(&mut self, live: &Live, launcher: &Launcher) {
        let (rules, look) = (&live.rules, &live.look);
        self.pill = Pill::new(rules, live.battery, &live.time, live.now, look);
        let shape = if rules.is_visible() {
            island_view::shape(rules.face(), &self.pill, &self.board.pages, launcher, look)
        } else {
            island_view::gone(look)
        };
        self.move_to(shape, live);
        self.strengthen(live);
        self.arrange(rules);
    }

    /// Lets clicks through wherever nothing is drawn, and hides the window when it is empty.
    fn arrange(&mut self, rules: &Island) {
        let Some(handle) = self.handle else { return };
        // The search opens where the cursor is, and the pill returns to the main screen.
        if self.is_away && rules.face() == Face::Pill && !self.motion.is_moving() {
            self.place(Screen::Main);
        }
        let is_needed = rules.is_visible() || self.motion.is_moving();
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

    fn take_focus(&self) {
        if let Some(handle) = self.handle {
            native::activate(handle);
        }
    }
}

impl App {
    /// The island together with what it shows.
    fn parts(&mut self) -> Option<(&mut IslandWindow, &mut Live)> {
        self.island.as_mut().zip(self.live.as_mut())
    }

    pub(super) fn change_rules(&mut self, act: impl FnOnce(&mut Island)) {
        match (&mut self.island, &mut self.live) {
            (Some(island), Some(live)) => island.change(live, act),
            (None, Some(live)) => act(&mut live.rules),
            _ => {}
        }
    }

    /// Brings the island and the widgets in line with what they should show now.
    pub(super) fn settle(&mut self) -> Task<Message> {
        let problems = self.take_problems();
        if !problems.is_empty() {
            self.page.complain(problems.join("\n"));
        }
        let Some(live) = &mut self.live else {
            return Task::none();
        };
        live.advance();
        let mut shown = self.widgets.shown(live.is_on_desktop());
        let mut is_moving = false;
        let mut also = None;
        if let Some(island) = &mut self.island {
            if let Some(reminder) = island.board.ring(&live.time) {
                live.remind(reminder.text);
            }
            let track = live.rules.track();
            island.board.sing(track, live.now);
            let line = island.board.next_line(track, live.now);
            let line = line.filter(|_| live.rules.face() == Face::Open(Tab::Music));
            island.settle(live, &self.launcher);
            shown = shown.and(island.shown(live));
            is_moving = island.is_moving();
            let next = island.board.next_change(&live.time, live.now);
            also = next.into_iter().chain(line).chain(island.hover.due()).min();
        }
        live.sleep(shown, is_moving, also);
        Task::none()
    }

    pub(super) fn on_pace(&mut self) -> Task<Message> {
        let Some(live) = &mut self.live else {
            return Task::none();
        };
        live.wake();
        if let Some(island) = &mut self.island
            && island.is_only_moving(live)
        {
            return Task::none();
        }
        if !self.is_visible && self.island.is_some() {
            self.launcher.reset();
        }
        self.follow_hover().unwrap_or_else(|| self.settle())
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
        self.change_rules(Island::search);
        if let Some(island) = &mut self.island {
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
        if let Some((island, live)) = self.parts() {
            // Without a mouse button or a finger on it.
            island.is_pressed = false;
            live.seek = None;
            island.change(live, Island::close);
        }
        self.settle()
    }

    pub(super) fn dress_island(&mut self) -> Task<Message> {
        let window = self.window;
        let Some((island, live)) = self.parts() else {
            return Task::none();
        };
        island.dress(live);
        let size = island_view::window(&live.look);
        let mut resized = Task::none();
        if size != island.size {
            island.size = size;
            resized = window::resize(window, size);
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
        if let Some(live) = &mut self.live {
            let is_other = live.set_cover(track.as_ref());
            if let Some(island) = &mut self.island {
                island.board.set_track(track.as_ref(), is_other);
            }
        }
        self.change_rules(|rules| rules.set_track(track, Instant::now()));
        self.request_page_icons();
        self.settle()
    }

    pub(super) fn on_accent(&mut self, accent: Option<winfinite_theme::Color>) -> Task<Message> {
        if let Some(live) = &mut self.live {
            live.set_accent(accent, &self.look, &self.mailbox);
            if let Some(island) = &mut self.island {
                island.dress(live);
            }
        }
        Task::none()
    }

    pub(super) fn on_front(&mut self, window: Handle, is_app: bool) -> Task<Message> {
        if let Some(live) = &mut self.live {
            live.behind = Some(window);
        }
        let front = if is_app { Front::App } else { Front::Desktop };
        self.change_rules(|rules| rules.set_front(front));
        self.widgets.stay_on_desktop(front);
        self.settle()
    }

    /// The own settings window is a program like any other for the island. Windows doesn't report
    /// own windows.
    pub(super) fn on_settings_in_front(&self, settings: window::Id) -> Task<Message> {
        if self.live.is_none() {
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
        if let Some(live) = &mut self.live {
            live.battery = power::battery();
        }
        self.settle()
    }

    pub(super) fn on_wallpaper(&mut self) -> Task<Message> {
        if let Some(live) = &mut self.live {
            live.read_wallpaper(&self.mailbox);
        }
        Task::none()
    }

    pub(super) fn hide_activity(&mut self) -> Task<Message> {
        if let Some((island, live)) = self.parts()
            && let Some(asked) = island.asked.take()
        {
            island.change(live, |rules| rules.hide(asked));
        }
        self.settle()
    }

    pub(super) fn on_island(&mut self, event: Event) -> Task<Message> {
        let Some(island) = &mut self.island else {
            return Task::none();
        };
        match event {
            Event::Launcher(event) => return self.on_launcher(event),
            Event::Pressed => island.is_pressed = true,
            Event::Released if island.is_pressed => return self.open_page(None),
            Event::Released => {}
            Event::Open(tab) => return self.open_page(Some(tab)),
            Event::AskToHide(activity) => {
                island.asked = Some(activity);
                if let Some(desktop) = &self.desktop {
                    desktop.ask_about(Subject::Activity);
                }
            }
            Event::Search => return self.show(),
            Event::Settings => {
                return Task::batch([self.close_island(), self.open_settings()]);
            }
            Event::Page(event) => return self.on_page_of_island(event),
        }
        self.settle()
    }

    /// Pulling the pill down opens the search.
    pub(super) fn on_drag(&mut self, drag: Drag) -> Task<Message> {
        let Some(island) = self.island.as_ref().filter(|island| island.is_pressed) else {
            return Task::none();
        };
        let reached = match drag {
            Drag::At(y) | Drag::LetGo(Some(y)) => Some(y),
            // On a busy machine, the whole movement can arrive at once.
            Drag::LetGo(None) => island.pointer(),
        };
        if reached.is_some_and(|y| y > GAP + island.motion.target().height) {
            return self.show();
        }
        match drag {
            Drag::At(_) => Task::none(),
            Drag::LetGo(_) => self.on_island(Event::Released),
        }
    }

    pub(super) fn island_view<'a>(
        &'a self,
        island: &'a IslandWindow,
        live: &'a Live,
    ) -> Element<'a, Message> {
        let rules = &live.rules;
        let look = &live.look;
        let pages = &island.board.pages;
        let goal = island_view::shape(rules.face(), &island.pill, pages, &self.launcher, look);
        let scene = Scene {
            island: rules,
            facts: live.facts(),
            shape: island.motion.shape(live.now),
            goal,
            window: island.size,
            ground: look,
            look: &island.entering_look,
            leaving: island.leaving.map(|face| (face, &island.leaving_look)),
            pill: &island.pill,
            pages,
            launcher: &self.launcher,
            icons: &self.icons,
        };
        island_view::view(&scene).map(Message::Island)
    }

    pub(super) fn island_events(&self) -> Subscription<Message> {
        let Some(live) = &self.live else {
            return Subscription::none();
        };
        // This can't wait for the press, because both may come at once.
        let mut events = vec![event::listen_with(let_go)];
        let is_pressed = self.island.as_ref().is_some_and(|island| island.is_pressed);
        if is_pressed || self.widgets.is_dragged() {
            events.push(event::listen_with(drag));
        }
        if matches!(live.rules.face(), Face::Open(_)) {
            events.push(event::listen_with(escape));
        }
        if self.settings.pages.opens_on_hover {
            events.push(event::listen_with(hover));
        }
        Subscription::batch(events)
    }
}

fn let_go(event: iced::Event, _: event::Status, window: window::Id) -> Option<Message> {
    let y = match event {
        iced::Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => None,
        iced::Event::Touch(
            touch::Event::FingerLifted { position, .. } | touch::Event::FingerLost { position, .. },
        ) => Some(position.y),
        _ => return None,
    };
    Some(Message::Dragged(window, Drag::LetGo(y)))
}

fn drag(event: iced::Event, _: event::Status, window: window::Id) -> Option<Message> {
    match event {
        iced::Event::Mouse(mouse::Event::CursorMoved { position })
        | iced::Event::Touch(touch::Event::FingerMoved { position, .. }) => {
            Some(Message::Dragged(window, Drag::At(position.y)))
        }
        _ => None,
    }
}

fn hover(event: iced::Event, _: event::Status, window: window::Id) -> Option<Message> {
    match event {
        iced::Event::Mouse(mouse::Event::CursorEntered) => Some(Message::Hovered(window, true)),
        iced::Event::Mouse(mouse::Event::CursorLeft) => Some(Message::Hovered(window, false)),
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
