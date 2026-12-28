use iced::widget::image;
use iced::{Point, Theme};
use iced_test::simulator::{Simulator, click};
use jiff::Zoned;
use jiff::civil::Weekday;
use std::path::Path;
use std::time::{Duration, Instant};
use winfinite_platform::icons::Icon;
use winfinite_platform::media::{MediaCommand, Track};
use winfinite_platform::power::Battery;
use winfinite_theme::{Color, Environment, HighContrast, Library, resolve};
use winfinite_ui::island::timer::Timer;
use winfinite_ui::look::Look;
use winfinite_ui::view::panels::{self, Facts, TimerEvent, cover_image};
use winfinite_ui::view::widgets::{Event, size, view};
use winfinite_ui::widget::Kind;

struct Stage {
    look: Look,
    track: Option<Track>,
    timer: Timer,
    battery: Option<Battery>,
    cover: Option<image::Handle>,
    week_start: Weekday,
    now: Instant,
    time: Zoned,
}

impl Stage {
    fn new(environment: &Environment) -> Stage {
        let theme = Library::new("missing").load("midnight").unwrap();
        let accent = Color {
            red: 242,
            green: 150,
            blue: 200,
            alpha: 255,
        };
        let now = Instant::now();
        Stage {
            look: Look::new(resolve(&theme, environment)).on_island(Some(accent)),
            track: Some(Track {
                title: "Slow Sunset over the Quiet Harbour at Night".to_owned(),
                artist: "Evening Waves".to_owned(),
                album: String::new(),
                app: None,
                is_playing: true,
                length: Duration::from_secs(214),
                position: Duration::from_secs(83),
                reported: now,
                cover: None,
            }),
            timer: Timer::default().toggle(now),
            battery: Some(Battery {
                percent: 82,
                is_charging: true,
            }),
            cover: Some(cover_image(&Icon {
                width: 192,
                height: 192,
                pixels: [200, 90, 60, 255].repeat(192 * 192),
            })),
            week_start: Weekday::Monday,
            now,
            time: "2026-12-26T13:57:20[UTC]".parse().unwrap(),
        }
    }

    /// Draws a widget and returns what a click on this point, counted from the bottom right
    /// corner, caused.
    fn show(&self, name: &str, kind: Kind, point: Point) -> Vec<Event> {
        let facts = Facts {
            track: self.track.as_ref(),
            timer: &self.timer,
            battery: self.battery,
            cover: self.cover.as_ref(),
            seek: None,
            bands: None,
            beat: 0.7,
            now: self.now,
            time: &self.time,
        };
        let size = size(kind, &self.look);
        let widget = view(kind, facts, self.week_start, &self.look);
        let mut ui = Simulator::with_size(iced::Settings::default(), size, widget);
        let desktop = iced::theme::Palette {
            background: iced::Color::from_rgb8(92, 120, 150),
            ..iced::theme::Palette::DARK
        };
        let picture = ui.snapshot(&Theme::custom("Desktop", desktop)).unwrap();
        if let Some(folder) = std::env::var_os("WINFINITE_SNAPSHOTS") {
            let path = Path::new(&folder).join(format!("widget {name}{kind:?}"));
            assert!(picture.matches_image(path).unwrap());
        }
        ui.point_at(Point::new(size.width - point.x, size.height - point.y));
        ui.simulate(click());
        ui.into_messages().collect()
    }
}

/// Set `WINFINITE_SNAPSHOTS` to a folder to get pictures of every widget.
#[test]
fn every_widget_is_drawn_and_can_be_held_at_its_edge() {
    let contrast = HighContrast {
        background: Color::BLACK,
        text: Color::WHITE,
        muted: Color::WHITE,
        accent: Color::WHITE,
    };
    let large = Environment {
        text_scale: 1.75,
        ..Environment::default()
    };
    let contrast = Environment {
        high_contrast: Some(contrast),
        ..Environment::default()
    };
    let normal = Environment::default();
    for (name, environment) in [("", normal), ("large ", large), ("contrast ", contrast)] {
        let mut stage = Stage::new(&environment);
        for kind in Kind::ALL {
            let seen = stage.show(name, kind, Point::new(5.0, 60.0));
            assert_eq!(seen, [Event::Held, Event::Released], "{kind:?}");
        }
        stage.track = None;
        stage.battery = None;
        stage.cover = None;
        stage.timer = Timer::default();
        stage.week_start = Weekday::Sunday;
        // A month that needs six rows.
        stage.time = "2026-08-31T00:01:00[UTC]".parse().unwrap();
        for kind in Kind::ALL {
            stage.show(&format!("{name}empty "), kind, Point::new(5.0, 60.0));
        }
    }
}

#[test]
fn buttons_work_without_moving_the_widget() {
    let stage = Stage::new(&Environment::default());
    let width = size(Kind::Music, &stage.look).width;
    let pause = stage.show("pause ", Kind::Music, Point::new(width / 2.0, 33.0));
    let expected = panels::Event::Media(MediaCommand::Toggle);
    assert_eq!(pause, [Event::Panel(expected)]);
    let preset = stage.show("preset ", Kind::Timer, Point::new(40.0, 30.0));
    let expected = panels::Event::Timer(TimerEvent::Minutes(45));
    assert_eq!(preset, [Event::Panel(expected)]);
}
