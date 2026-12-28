//! A window like the island. Files are dragged out of it and into it, and it prints what happens.
//! Usage: shelf <copy|move> <x> <y> <file>...
//! With ANIMATE set, the window never stops changing.

use iced::widget::{button, container, text};
use iced::window::raw_window_handle::RawWindowHandle;
use iced::{Element, Event, Fill, Point, Subscription, Task, event, mouse, window};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use winfinite_platform::drag::{Effect, drag_files};
use winfinite_platform::window::{Area, Handle, limit_to, pin};

const SIDE: f32 = 200.0;
/// As far as a press has to move to become a drag.
const FAR: f32 = 6.0;

#[derive(Debug, Clone)]
enum Message {
    Opened,
    Happened(Event),
    Frame,
    Clicked,
    Dragged(String),
}

struct Shelf {
    window: window::Id,
    effect: Effect,
    files: Vec<PathBuf>,
    start: Instant,
    mouse: Point,
    pressed: Option<Point>,
}

impl Shelf {
    fn open(effect: Effect, place: Point, files: Vec<PathBuf>) -> (Shelf, Task<Message>) {
        let (window, opened) = window::open(window::Settings {
            size: iced::Size::new(SIDE, SIDE),
            position: window::Position::Specific(place),
            decorations: false,
            transparent: true,
            resizable: false,
            level: window::Level::AlwaysOnTop,
            ..window::Settings::default()
        });
        let shelf = Shelf {
            window,
            effect,
            files,
            start: Instant::now(),
            mouse: Point::ORIGIN,
            pressed: None,
        };
        (shelf, opened.map(|_| Message::Opened))
    }

    fn say(&self, what: &str) {
        println!("{} {what}", self.start.elapsed().as_millis());
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Opened => {
                let area = Area {
                    x: 20.0,
                    y: 0.0,
                    width: SIDE - 40.0,
                    height: SIDE - 20.0,
                };
                self.say("ready");
                self.with_window(move |handle| {
                    pin(handle);
                    limit_to(handle, area);
                })
                .discard()
            }
            Message::Clicked => {
                self.say("clicked");
                Task::none()
            }
            Message::Dragged(result) => {
                self.say(&result);
                Task::none()
            }
            Message::Happened(event) => self.follow(event),
            Message::Frame => Task::none(),
        }
    }

    fn follow(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::Mouse(mouse::Event::ButtonPressed(mouse::Button::Left)) => {
                self.say("pressed");
                self.pressed = Some(self.mouse);
            }
            Event::Mouse(mouse::Event::ButtonReleased(mouse::Button::Left)) => {
                self.say("released");
                self.pressed = None;
            }
            Event::Mouse(mouse::Event::CursorMoved { position }) => {
                self.mouse = position;
                if self
                    .pressed
                    .is_some_and(|from| from.distance(position) > FAR)
                {
                    self.pressed = None;
                    return self.drag();
                }
            }
            Event::Mouse(mouse::Event::CursorLeft) => self.say("left"),
            Event::Mouse(mouse::Event::CursorEntered) => self.say("entered"),
            Event::Window(window::Event::FileHovered(path)) => {
                self.say(&format!("hovered {}", path.display()));
            }
            Event::Window(window::Event::FileDropped(path)) => {
                self.say(&format!("dropped {}", path.display()));
            }
            Event::Window(window::Event::FilesHoveredLeft) => self.say("files left"),
            _ => {}
        }
        Task::none()
    }

    fn drag(&self) -> Task<Message> {
        self.say("drag");
        let (files, effect) = (self.files.clone(), self.effect);
        self.with_window(move |handle| {
            let started = Instant::now();
            if std::env::var_os("PROBE_THREAD").is_some() {
                std::thread::spawn(move || {
                    let result = drag_files(handle, &files, effect);
                    println!("0 result {result:?} after {:?}", started.elapsed());
                });
                return "started".to_owned();
            }
            let result = drag_files(handle, &files, effect);
            format!("result {result:?} after {:?}", started.elapsed())
        })
        .map(Message::Dragged)
    }

    fn with_window<T: Default + Send + 'static>(
        &self,
        act: impl FnOnce(Handle) -> T + Send + 'static,
    ) -> Task<T> {
        window::run(self.window, move |window| match window.window_handle() {
            Ok(handle) => match handle.as_raw() {
                RawWindowHandle::Win32(handle) => act(Handle(handle.hwnd.get())),
                _ => T::default(),
            },
            Err(_) => T::default(),
        })
    }

    fn view(&self, _: window::Id) -> Element<'_, Message> {
        let content = text(self.start.elapsed().as_secs()).size(30);
        button(container(content).center(Fill))
            .width(Fill)
            .height(Fill)
            .on_press(Message::Clicked)
            .into()
    }

    /// Everything, also what the button takes for itself.
    fn subscription(&self) -> Subscription<Message> {
        let events = event::listen_with(|event, _, _| Some(Message::Happened(event)));
        if std::env::var_os("ANIMATE").is_none() {
            return events;
        }
        Subscription::batch([events, window::frames().map(|_| Message::Frame)])
    }
}

fn main() -> iced::Result {
    let mut arguments = std::env::args().skip(1);
    let effect = match arguments.next().as_deref() {
        Some("move") => Effect::Move,
        _ => Effect::Copy,
    };
    let mut number = || arguments.next().and_then(|text| text.parse::<f32>().ok());
    let place = Point::new(number().unwrap_or(0.0), number().unwrap_or(0.0));
    let files: Vec<PathBuf> = arguments.map(PathBuf::from).collect();
    std::thread::spawn(|| {
        // A test that forgets about this window doesn't keep it.
        std::thread::sleep(Duration::from_secs(180));
        std::process::exit(1);
    });
    iced::daemon(
        move || Shelf::open(effect, place, files.clone()),
        Shelf::update,
        Shelf::view,
    )
    .subscription(Shelf::subscription)
    .run()
}
