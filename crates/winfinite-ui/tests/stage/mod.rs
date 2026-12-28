//! Shows the island without a window.
#![allow(dead_code)]

use iced::advanced::clipboard::Null;
use iced::advanced::renderer::Headless;
use iced::futures::executor::block_on;
use iced::mouse::Cursor;
use iced::widget::image::Handle;
use iced::{Point, Theme};
use iced_test::runtime::user_interface::{Cache, UserInterface};
use iced_test::simulator::{self, Simulator};
use jiff::Zoned;
use jiff::civil::{Weekday, date};
use std::time::{Duration, Instant};
use winfinite_core::Capabilities;
use winfinite_platform::media::Track;
use winfinite_platform::power::Battery;
use winfinite_platform::spectrum::Bands;
use winfinite_theme::{Color, Environment, Library, resolve};
use winfinite_ui::icon_store::IconStore;
use winfinite_ui::island::Island;
use winfinite_ui::island::motion::Shape;
use winfinite_ui::island::pages::Pages;
use winfinite_ui::launcher::Launcher;
use winfinite_ui::look::Look;
use winfinite_ui::view::island::{Event, Pill, Scene, shape, view, window};
use winfinite_ui::view::panels::Facts;

const BATTERY: Option<Battery> = Some(Battery {
    percent: 82,
    is_charging: false,
});

fn look(environment: &Environment) -> Look {
    let theme = Library::new("missing").load("midnight").unwrap();
    let accent = Color {
        red: 242,
        green: 150,
        blue: 200,
        alpha: 255,
    };
    Look::new(resolve(&theme, environment)).on_island(Some(accent))
}

fn track(now: Instant) -> Track {
    Track {
        title: "Slow Sunset over the Quiet Harbour".to_owned(),
        artist: "Evening Waves".to_owned(),
        album: String::new(),
        app: None,
        is_playing: true,
        length: Duration::from_secs(214),
        position: Duration::from_secs(83),
        reported: now,
        cover: None,
    }
}

pub struct Stage {
    pub island: Island,
    pub launcher: Launcher,
    pub icons: IconStore,
    pub ground: Look,
    pub pages: Pages,
    pub cover: Option<Handle>,
    pub bands: Option<Bands>,
    pub now: Instant,
    pub time: Zoned,
}

impl Stage {
    pub fn new(environment: &Environment) -> Stage {
        Stage {
            island: Island::default(),
            launcher: Launcher::new(Capabilities::ALL),
            icons: IconStore::start(|_, _| {}),
            ground: look(environment),
            pages: Pages::new(date(2026, 12, 26), Weekday::Monday),
            cover: None,
            bands: None,
            now: Instant::now(),
            time: "2026-12-26T13:57:20[UTC]".parse().unwrap(),
        }
    }

    pub fn with_music_and_timer(environment: &Environment) -> Stage {
        let mut stage = Stage::new(environment);
        let now = stage.now;
        stage.island.set_track(Some(track(now)), now);
        let timer = stage.island.timer().set_minutes(25).toggle(now);
        stage.island.set_timer(timer);
        stage
    }

    pub fn pill(&self) -> Pill {
        Pill::new(&self.island, BATTERY, &self.time, self.now, &self.ground)
    }

    pub fn goal(&self) -> Shape {
        shape(
            self.island.face(),
            &self.pill(),
            &self.pages,
            &self.launcher,
            &self.ground,
        )
    }

    fn scene<'a>(&'a self, shape: Shape, content: &'a Look, pill: &'a Pill) -> Scene<'a> {
        Scene {
            island: &self.island,
            shape,
            goal: self.goal(),
            window: window(&self.ground),
            ground: &self.ground,
            look: content,
            leaving: None,
            pill,
            pages: &self.pages,
            facts: Facts {
                track: self.island.track(),
                timer: self.island.timer(),
                battery: BATTERY,
                cover: self.cover.as_ref(),
                seek: None,
                beat: 0.7,
                bands: self.bands,
                now: self.now,
                time: &self.time,
            },
            launcher: &self.launcher,
            icons: &self.icons,
        }
    }

    /// Clicks on a point and types. The island is drawn again after each letter, as in the app.
    pub fn type_into(
        &mut self,
        (x, y): (f32, f32),
        text: &str,
        mut react: impl FnMut(&mut Stage, Event),
    ) {
        let size = window(&self.ground);
        let cursor = Cursor::Available(Point::new(size.width / 2.0 + x, y));
        let backend = Some("tiny-skia");
        let renderer = <iced::Renderer as Headless>::new(self.ground.font, 14.0.into(), backend);
        let mut renderer = block_on(renderer).unwrap();
        let mut cache = Cache::default();
        let click = simulator::click().collect();
        let letters = text.chars();
        let letters = letters.map(|letter| simulator::typewrite(&letter.to_string()).collect());
        for events in std::iter::once(click).chain(letters) {
            let events: Vec<iced::Event> = events;
            let mut messages = Vec::new();
            let content = self.ground.clone().without_background();
            let pill = self.pill();
            let scene = self.scene(self.goal(), &content, &pill);
            let mut ui: UserInterface<'_, Event, Theme, iced::Renderer> =
                UserInterface::build(view(&scene), size, cache, &mut renderer);
            ui.update(&events, cursor, &mut renderer, &mut Null, &mut messages);
            cache = ui.into_cache();
            for message in messages {
                react(self, message);
            }
        }
    }

    /// Draws the island in this shape and returns what the clicks on these points caused.
    pub fn show(&self, name: &str, shape: Shape, clicks: &[(f32, f32)]) -> Vec<Event> {
        let content = self.ground.clone().without_background();
        let pill = self.pill();
        let size = window(&self.ground);
        let scene = self.scene(shape, &content, &pill);
        let mut ui = Simulator::with_size(iced::Settings::default(), size, view(&scene));
        // Lighter than the island, so that its outline shows.
        let desktop = iced::theme::Palette {
            background: iced::Color::from_rgb8(92, 120, 150),
            ..iced::theme::Palette::DARK
        };
        let picture = ui.snapshot(&Theme::custom("Desktop", desktop)).unwrap();
        if let Some(folder) = std::env::var_os("WINFINITE_SNAPSHOTS") {
            let path = std::path::Path::new(&folder).join(format!("island {name}"));
            assert!(picture.matches_image(path).unwrap());
        }
        for (x, y) in clicks {
            ui.point_at(Point::new(size.width / 2.0 + x, *y));
            ui.simulate(simulator::click());
        }
        ui.into_messages().collect()
    }
}
