//! What the mouse does on the dock, and its menus.

use super::super::{App, Message, NotOpened};
use crate::dock::layout::Slot;
use crate::dock::programs::{self, Button, Click, move_pin, toggle_pin};
use crate::view::dock::Event as MouseEvent;
use iced::{Point, Task};
use std::thread;
use std::time::Instant;
use winfinite_platform::desktop::DesktopEvent;
use winfinite_platform::keys;
use winfinite_platform::menu::Item;
use winfinite_platform::pinned;
use winfinite_platform::programs as native_programs;

const MENU_PIN: usize = 1001;
const MENU_NEW: usize = 1002;
const MENU_CLOSE: usize = 1003;
const MENU_SETTINGS: usize = 1004;

impl App {
    /// Looks at the mouse again while it is on the dock, and at the clock.
    pub(super) fn follow_mouse(&mut self) {
        // The end of a drag can get lost, for example when Windows asks for a password.
        let is_dragged = |app: &App| {
            let dock = app.dock.as_ref();
            dock.is_some_and(|dock| dock.state.dragged().is_some())
        };
        if is_dragged(self) && !pinned::is_button_down() {
            self.let_go();
        }
        let Some(dock) = &self.dock else {
            return;
        };
        let (is_followed, mouse) = (dock.state.point().is_some(), dock.mouse());
        if !is_followed || dock.minute <= Instant::now() {
            self.refresh_dock();
        }
        if is_followed {
            self.point_at(mouse);
        }
    }

    /// Keeps the new order if a program was dragged, and returns whether it was.
    fn let_go(&mut self) -> bool {
        let Some(dock) = &mut self.dock else {
            return false;
        };
        let was_dragged = dock.state.dragged().is_some();
        dock.state.hold = None;
        if was_dragged {
            self.save_settings();
        }
        was_dragged
    }

    fn point_at(&mut self, mouse: Option<Point>) {
        let (options, look) = (&mut self.settings.dock, &self.look);
        let Some(dock) = &mut self.dock else {
            return;
        };
        dock.now = Instant::now();
        let layout = dock.layout(options, look);
        let is_held = dock.state.hold.is_some();
        let mouse = mouse.filter(|point| is_held || layout.contains(*point));
        dock.state.point_at(mouse, dock.now);
        // A pin that is dragged takes the place of the one under the mouse.
        let from = dock.state.dragged().and_then(|key| {
            let is_dragged = |button: &Button| button.is_pinned && button.key() == key;
            dock.buttons.iter().position(is_dragged)
        });
        let to = mouse.and_then(|point| dock.at(point, options, look)?.1);
        if let (Some(from), Some(to), Some(pins)) = (from, to, &mut options.pins)
            && move_pin(pins, from, to)
        {
            dock.sort(options);
        }
        dock.cut(options, look);
        dock.sleep(options);
    }

    pub(super) fn on_dock_mouse(&mut self, event: MouseEvent) -> Task<Message> {
        let (options, look) = (&self.settings.dock, &self.look);
        let Some(dock) = &mut self.dock else {
            return Task::none();
        };
        let at = |point| dock.at(point, options, look);
        match event {
            MouseEvent::Moved(point) => self.point_at(Some(point)),
            // The window still hears of the mouse while a button is held down.
            MouseEvent::Left if dock.state.hold.is_some() && pinned::is_button_down() => {}
            MouseEvent::Left => {
                self.let_go();
                self.point_at(None);
            }
            MouseEvent::Pressed(point) => {
                let program = at(point).and_then(|(_, index)| dock.buttons.get(index?));
                let key = program.map(Button::key);
                dock.state.press(key, point);
                self.point_at(Some(point));
            }
            MouseEvent::Released(point) => return self.release(point),
            MouseEvent::Middle(point) => {
                let index = at(point).and_then(|(_, index)| index);
                let button = index.and_then(|index| dock.buttons.get(index));
                if let Some(button) = button.cloned() {
                    self.start_program(&button);
                }
            }
            MouseEvent::Menu(point) => {
                let index = at(point).and_then(|(_, index)| index);
                let button = index.and_then(|index| dock.buttons.get(index)).cloned();
                let items = match &button {
                    Some(button) => about(button),
                    None => vec![choice(MENU_SETTINGS, "Dock settings")],
                };
                self.ask(items, point, button);
            }
        }
        Task::none()
    }

    /// The left button was let go.
    fn release(&mut self, point: Point) -> Task<Message> {
        let (options, look) = (&self.settings.dock, &self.look);
        let Some(dock) = &self.dock else {
            return Task::none();
        };
        let Some(hold) = &dock.state.hold else {
            return Task::none();
        };
        let (start, end) = (
            dock.at(hold.start, options, look),
            dock.at(point, options, look),
        );
        let was_dragged = self.let_go();
        self.point_at(Some(point));
        if was_dragged {
            return Task::none();
        }
        // The mouse went to another button before it was let go.
        match end.filter(|_| start == end) {
            Some((slot, index)) => self.click(slot, index, point),
            None => Task::none(),
        }
    }

    fn click(&mut self, slot: Slot, index: Option<usize>, point: Point) -> Task<Message> {
        let Some(dock) = &self.dock else {
            return Task::none();
        };
        match slot {
            Slot::Start => keys::open_start(),
            Slot::Search => return self.on_desktop(DesktopEvent::Show),
            Slot::Arrow => dock.bar.peek(),
            Slot::Clock => keys::open_notifications(),
            Slot::Battery | Slot::Divider | Slot::Program(_) => {}
        }
        let Some(button) = index.and_then(|index| dock.buttons.get(index)) else {
            return Task::none();
        };
        match programs::click(button, dock.front, native_programs::is_minimised) {
            Click::Start => self.start_program(button),
            Click::Show(window) => {
                native_programs::bring_to_front(window);
            }
            Click::Minimise(window) => native_programs::minimise(window),
            Click::Choose => {
                let windows = button.windows.iter().enumerate();
                let items = windows.map(|(index, window)| {
                    let title = native_programs::title(*window);
                    let title = Some(title).filter(|title| !title.is_empty());
                    choice(index + 1, title.as_ref().unwrap_or(&button.name))
                });
                let (items, button) = (items.collect(), button.clone());
                self.ask(items, point, Some(button));
            }
        }
        Task::none()
    }

    fn start_program(&self, button: &Button) {
        let mailbox = self.mailbox.clone();
        let (program, link) = (button.program.clone(), button.link.clone());
        thread::spawn(move || {
            if let Err(error) = native_programs::start(&program, link.as_deref()) {
                mailbox.send(Message::NotOpened(NotOpened {
                    key: String::new(),
                    is_gone: false,
                    error: error.to_string(),
                }));
            }
        });
    }

    fn ask(&mut self, items: Vec<Item>, point: Point, about: Option<Button>) {
        let (options, look) = (&self.settings.dock, &self.look);
        let Some(dock) = &mut self.dock else {
            return;
        };
        let layout = dock.layout(options, look);
        let place = layout
            .hit(point)
            .map_or(point, |index| layout.beside(&layout.spots[index]));
        let corner = dock.handle.and_then(pinned::frame);
        let Some((corner, room)) = corner.zip(dock.room) else {
            return;
        };
        let pixels = |length: f32| (length * room.scale).round() as i32;
        let place = (corner.x + pixels(place.x), corner.y + pixels(place.y));
        dock.asked = about;
        dock.state.hold = None;
        dock.state.set_menu(true, Instant::now());
        dock.bar.ask(items, options.edge.into(), place);
    }

    pub(super) fn on_menu(&mut self, number: Option<usize>) -> Task<Message> {
        let Some(dock) = &mut self.dock else {
            return Task::none();
        };
        dock.state.set_menu(false, Instant::now());
        let (asked, mouse) = (dock.asked.take(), dock.mouse());
        self.point_at(mouse);
        if number == Some(MENU_SETTINGS) {
            return self.open_settings();
        }
        let Some((number, button)) = number.zip(asked) else {
            return Task::none();
        };
        match number {
            MENU_NEW => self.start_program(&button),
            MENU_CLOSE => button.windows.into_iter().for_each(native_programs::close),
            MENU_PIN => {
                toggle_pin(self.settings.dock.pins.get_or_insert_default(), &button);
                self.save_settings();
                self.refresh_dock();
                self.settle_icons();
            }
            number => {
                let window = button.windows.get(number.wrapping_sub(1));
                window.copied().map(native_programs::bring_to_front);
            }
        }
        Task::none()
    }
}

fn choice(number: usize, label: &str) -> Item {
    Item::Choice {
        number,
        label: label.to_owned(),
    }
}

/// The menu of a program.
fn about(button: &Button) -> Vec<Item> {
    let pin = if button.is_pinned {
        "Unpin from the dock"
    } else {
        "Pin to the dock"
    };
    let mut items = vec![
        choice(MENU_NEW, "Open a new window"),
        choice(MENU_PIN, pin),
        Item::Line,
    ];
    match button.windows.len() {
        0 => {}
        1 => items.push(choice(MENU_CLOSE, "Close")),
        _ => items.push(choice(MENU_CLOSE, "Close all windows")),
    }
    items.push(choice(MENU_SETTINGS, "Dock settings"));
    items
}
