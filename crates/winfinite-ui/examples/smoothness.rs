//! Opens and closes the island again and again, and prints how evenly the pictures came.
//! Usage: smoothness <panel|search|bars> <scale>

use iced::futures::channel::mpsc::{UnboundedReceiver, unbounded};
use iced::widget::{Space, button, column, container, image, row, text};
use iced::window::raw_window_handle::RawWindowHandle;
use iced::{Background, Center, Color, Element, Fill, Size, Task, Theme, border, theme, window};
use std::time::{Duration, Instant};
use winfinite_platform::window::{Area, Handle, limit_to, place_at_top};
use winfinite_theme::{Environment, Library, Surface, resolve};
use winfinite_ui::app::sample;
use winfinite_ui::icon_store::IconStore;
use winfinite_ui::island::motion::{Motion, Shape};
use winfinite_ui::island::pacer::{Pace, Pacer};
use winfinite_ui::launcher::Launcher;
use winfinite_ui::look::Look;
use winfinite_ui::view::launcher as launcher_view;

const PILL: Shape = Shape {
    width: 300.0,
    height: 36.0,
    radius: 18.0,
};
const PANEL: Shape = Shape {
    width: 440.0,
    height: 210.0,
    radius: 28.0,
};
const GAP: f32 = 8.0;
const ROUNDS: usize = 12;
const PAUSE: Duration = Duration::from_millis(250);
const BARS: Duration = Duration::from_secs(10);

#[derive(Debug, Clone)]
enum Message {
    Ready,
    Turn,
    Picture,
    /// Anything that happens inside the views.
    Ignored,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Panel,
    Search,
    Bars,
}

struct Test {
    mode: Mode,
    scale: f32,
    window: window::Id,
    size: Size,
    open: Shape,
    motion: Motion,
    now: Instant,
    pacer: Pacer,
    content: Look,
    launcher: Launcher,
    icons: IconStore,
    cover: image::Handle,
    turns: usize,
    last: Option<Instant>,
    gaps: Vec<Duration>,
}

impl Test {
    fn start(mode: Mode, scale: f32) -> (Test, Task<Message>) {
        let (sender, pictures): (_, UnboundedReceiver<Message>) = unbounded();
        let pacer = Pacer::start(move || {
            sender.unbounded_send(Message::Picture).ok();
        });
        let look = island_look();
        let launcher = sample();
        let size = launcher_view::size(&launcher, &look);
        let open = match mode {
            Mode::Search => Shape {
                width: size.width,
                height: size.height,
                radius: 28.0,
            },
            _ => PANEL,
        };
        let size = Size::new(size.width + 24.0, size.height + 24.0);
        let (window, opened) = window::open(window::Settings {
            size,
            decorations: false,
            transparent: true,
            resizable: false,
            level: window::Level::AlwaysOnTop,
            ..window::Settings::default()
        });
        let test = Test {
            mode,
            scale,
            window,
            size,
            open,
            motion: Motion::resting(PILL),
            now: Instant::now(),
            pacer: pacer.expect("the thread starts"),
            content: look,
            launcher,
            icons: IconStore::start(|_, _| {}),
            cover: cover(),
            turns: 0,
            last: None,
            gaps: Vec::new(),
        };
        let place = test.with_window(move |handle| {
            place_at_top(handle, size.width * scale, size.height * scale);
        });
        let begin = opened.discard().chain(place).chain(test.limit());
        let begin = begin.chain(after(Duration::from_secs(2), Message::Ready));
        (test, Task::batch([Task::stream(pictures), begin]))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        self.now = Instant::now();
        match message {
            Message::Ready if self.mode == Mode::Bars => {
                self.pacer.set(Pace::Screen);
                after(BARS, Message::Turn)
            }
            Message::Ready => self.turn(),
            Message::Turn if self.mode == Mode::Bars || self.turns == ROUNDS * 2 => {
                self.report();
                iced::exit()
            }
            Message::Turn => self.turn(),
            Message::Picture => self.picture(),
            Message::Ignored => Task::none(),
        }
    }

    fn turn(&mut self) -> Task<Message> {
        let to = if self.motion.target() == PILL {
            self.open
        } else {
            PILL
        };
        self.turns += 1;
        self.motion = self.motion.towards(to, self.now);
        self.last = None;
        self.pacer.set(Pace::Screen);
        self.limit()
    }

    fn picture(&mut self) -> Task<Message> {
        self.pacer.handled();
        // One more can be on its way when the island comes to rest.
        if self.mode != Mode::Bars && !self.motion.is_moving() {
            return Task::none();
        }
        if let Some(last) = self.last.replace(self.now) {
            self.gaps.push(self.now - last);
        }
        if self.mode == Mode::Bars {
            return Task::none();
        }
        let progress = self.motion.progress(self.now);
        self.content.strength = ((progress - 0.25) / 0.5).clamp(0.0, 1.0);
        if self.motion.target() == PILL {
            self.content.strength = 1.0 - (progress / 0.4).min(1.0);
        }
        self.motion = self.motion.advance(self.now);
        if self.motion.is_moving() {
            return Task::none();
        }
        self.pacer.set(Pace::Never);
        self.limit().chain(after(PAUSE, Message::Turn))
    }

    fn report(&mut self) {
        self.gaps.sort_unstable();
        let at = |share: f32| {
            let index = ((self.gaps.len() - 1) as f32 * share).round() as usize;
            self.gaps[index].as_secs_f32() * 1000.0
        };
        let median = at(0.5);
        let is_late = |gap: &&Duration| gap.as_secs_f32() * 1000.0 > median * 1.5;
        let late = self.gaps.iter().filter(is_late).count();
        println!(
            "turns={} pictures={} median_ms={median:.1} p95_ms={:.1} p99_ms={:.1} longest_ms={:.1} late={late}",
            self.turns,
            self.gaps.len() + self.turns,
            at(0.95),
            at(0.99),
            at(1.0),
        );
    }

    fn limit(&self) -> Task<Message> {
        let bounds = self.motion.bounds();
        let (size, scale) = (self.size, self.scale);
        self.with_window(move |handle| {
            let area = Area {
                x: (size.width - bounds.width) / 2.0 * scale,
                y: 0.0,
                width: bounds.width * scale,
                height: (bounds.height + GAP) * scale,
            };
            limit_to(handle, area);
        })
    }

    fn with_window(&self, act: impl FnOnce(Handle) + Send + 'static) -> Task<Message> {
        window::run(self.window, move |window| {
            if let Ok(handle) = window.window_handle()
                && let RawWindowHandle::Win32(handle) = handle.as_raw()
            {
                act(Handle(handle.hwnd.get()));
            }
        })
        .discard()
    }

    fn view(&self, _: window::Id) -> Element<'_, Message> {
        let shape = self.motion.shape(self.now);
        let is_open = self.content.strength > 0.0 && self.motion != Motion::resting(PILL);
        let content: Element<'_, Message> = match self.mode {
            Mode::Search if is_open => {
                launcher_view::view(&self.launcher, &self.icons, &self.content)
                    .map(|_| Message::Ignored)
            }
            Mode::Panel if is_open => self.panel(),
            _ => self.pill(),
        };
        let island = container(content)
            .width(shape.width)
            .height(shape.height)
            .clip(true)
            .style(move |_| container::Style {
                background: Some(Background::Color(Color::from_rgba8(12, 12, 15, 0.97))),
                border: border::rounded(shape.radius),
                ..container::Style::default()
            });
        container(island)
            .padding(iced::padding::top(GAP))
            .center_x(Fill)
            .into()
    }

    fn pill(&self) -> Element<'_, Message> {
        let beat = self.now.elapsed().as_secs_f32();
        let bars = row((0..6).map(|bar| {
            let phase = self.turns as f32 + beat + bar as f32 * 1.3 + self.gaps.len() as f32 * 0.2;
            container(Space::new().width(3).height(4.0 + 10.0 * phase.sin().abs()))
                .style(|_| container::background(Color::from_rgb8(230, 150, 200)))
                .into()
        }))
        .spacing(2)
        .align_y(Center);
        let label = |content| text(content).size(13).color(Color::WHITE);
        container(
            row![
                label("Slow Planets"),
                bars,
                Space::new().width(Fill),
                label("82%"),
                label("13:57")
            ]
            .spacing(10)
            .align_y(Center),
        )
        .padding([0, 16])
        .center_y(Fill)
        .into()
    }

    fn panel(&self) -> Element<'_, Message> {
        let strength = self.content.strength;
        let ink = Color::from_rgba(1.0, 1.0, 1.0, strength);
        let accent = Color::from_rgba8(230, 150, 200, strength);
        let label = move |content, size: u32| text(content).size(size).color(ink);
        let bar = move |share: f32| {
            let part = move |width: f32, color| {
                container(Space::new().width(width).height(4)).style(move |_| container::Style {
                    background: Some(Background::Color(color)),
                    border: border::rounded(2),
                    ..container::Style::default()
                })
            };
            row![
                part(400.0 * share, accent),
                part(400.0 * (1.0 - share), ink.scale_alpha(0.2))
            ]
        };
        let control = move |content| {
            button(label(content, 14))
                .padding([10, 14])
                .style(move |_, _| button::Style {
                    background: Some(Background::Color(accent.scale_alpha(0.4))),
                    text_color: ink,
                    border: border::rounded(20),
                    ..button::Style::default()
                })
                .on_press(Message::Ignored)
        };
        let cover = image(self.cover.clone())
            .width(72)
            .height(72)
            .opacity(strength);
        column![
            row![
                label("Now playing", 12),
                Space::new().width(Fill),
                label("13:57", 12)
            ],
            row![
                cover,
                column![label("Slow Sunset", 18), label("Evening Waves", 13)].spacing(4)
            ]
            .spacing(14)
            .align_y(Center),
            bar(0.4),
            row![control("Back"), control("Pause"), control("Next")].spacing(12),
        ]
        .spacing(12)
        .padding(20)
        .width(PANEL.width)
        .into()
    }
}

fn island_look() -> Look {
    let folder = std::env::temp_dir().join("winfinite-smoothness");
    let (mut chosen, _) = Library::new(folder).load_or_default(Library::DEFAULT);
    chosen.surface = Surface::Transparent;
    chosen.shape.border = 0.0;
    chosen.opacity = 0.0;
    Look::new(resolve(&chosen, &Environment::default()))
}

fn cover() -> image::Handle {
    let side = 300_u32;
    let pixels = (0..side * side)
        .flat_map(|at| [(at % side) as u8, (at / side) as u8, 160, 255])
        .collect::<Vec<u8>>();
    image::Handle::from_rgba(side, side, pixels)
}

fn after(time: Duration, message: Message) -> Task<Message> {
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        std::thread::sleep(time);
        sender.send(message)
    });
    Task::future(receiver).then(|sent| sent.map_or_else(|_| Task::none(), Task::done))
}

fn main() -> iced::Result {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let mode = match arguments.first().map(String::as_str) {
        Some("search") => Mode::Search,
        Some("bars") => Mode::Bars,
        _ => Mode::Panel,
    };
    let scale = arguments.get(1).and_then(|scale| scale.parse().ok());
    let scale = scale.unwrap_or(1.0);
    iced::daemon(move || Test::start(mode, scale), Test::update, Test::view)
        .style(|_: &Test, theme: &Theme| theme::Style {
            background_color: Color::TRANSPARENT,
            text_color: theme.palette().text,
        })
        .scale_factor(|test, _| test.scale)
        .run()
}
