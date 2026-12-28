use iced::Theme;
use iced_test::simulator::Simulator;
use jiff::Zoned;
use std::time::{Duration, Instant};
use winfinite_core::Capabilities;
use winfinite_platform::media::Track;
use winfinite_platform::power::Battery;
use winfinite_theme::{Color, Environment, HighContrast, Library, resolve};
use winfinite_ui::app::sample;
use winfinite_ui::icon_store::IconStore;
use winfinite_ui::island::motion::{Motion, Shape};
use winfinite_ui::island::{Activity, Face, Island};
use winfinite_ui::launcher::Launcher;
use winfinite_ui::look::Look;
use winfinite_ui::view::island::{Event, GAP, Pill, Scene, gone, shape, view, window};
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

struct Stage {
    island: Island,
    launcher: Launcher,
    icons: IconStore,
    ground: Look,
    now: Instant,
    time: Zoned,
}

impl Stage {
    fn new(environment: &Environment) -> Stage {
        Stage {
            island: Island::default(),
            launcher: Launcher::new(Capabilities::ALL),
            icons: IconStore::start(|_, _| {}),
            ground: look(environment),
            now: Instant::now(),
            time: "2026-12-26T13:57:20[UTC]".parse().unwrap(),
        }
    }

    fn with_music_and_timer(environment: &Environment) -> Stage {
        let mut stage = Stage::new(environment);
        let now = stage.now;
        stage.island.set_track(Some(track(now)), now);
        let timer = stage.island.timer().set_minutes(25).toggle(now);
        stage.island.set_timer(timer);
        stage
    }

    fn pill(&self) -> Pill {
        Pill::new(&self.island, BATTERY, &self.time, self.now, &self.ground)
    }

    fn goal(&self) -> Shape {
        shape(
            self.island.face(),
            &self.pill(),
            &self.launcher,
            &self.ground,
        )
    }

    /// Draws the island in this shape and returns what the clicks on these points caused.
    fn show(&self, name: &str, shape: Shape, clicks: &[(f32, f32)]) -> Vec<Event> {
        let content = self.ground.clone().without_background();
        let pill = self.pill();
        let size = window(&self.ground);
        let scene = Scene {
            island: &self.island,
            shape,
            goal: self.goal(),
            window: size,
            ground: &self.ground,
            look: &content,
            leaving: None,
            pill: &pill,
            facts: Facts {
                track: self.island.track(),
                timer: self.island.timer(),
                battery: BATTERY,
                cover: None,
                seek: None,
                beat: 0.7,
                now: self.now,
                time: &self.time,
            },
            launcher: &self.launcher,
            icons: &self.icons,
        };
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
            ui.point_at(iced::Point::new(size.width / 2.0 + x, *y));
            ui.simulate(iced_test::simulator::click());
        }
        ui.into_messages().collect()
    }
}

/// Set `WINFINITE_SNAPSHOTS` to a folder to get pictures of every state.
#[test]
fn every_face_is_drawn_while_resting_and_moving() {
    let large = Environment {
        text_scale: 1.75,
        ..Environment::default()
    };
    let contrast = Environment {
        high_contrast: Some(HighContrast {
            background: Color::BLACK,
            text: Color::WHITE,
            muted: Color::WHITE,
            accent: Color::WHITE,
        }),
        ..Environment::default()
    };
    for (kind, environment) in [
        ("", Environment::default()),
        ("large ", large),
        ("contrast ", contrast),
    ] {
        let mut stage = Stage::new(&environment);
        stage.show(&format!("{kind}idle"), stage.goal(), &[]);
        stage = Stage::with_music_and_timer(&environment);
        let pill = stage.goal();
        stage.show(&format!("{kind}pill"), pill, &[]);
        for activity in Activity::ALL {
            stage.island.open(Some(activity), stage.now);
            stage.show(&format!("{kind}{activity:?}"), stage.goal(), &[]);
            let motion = Motion::resting(pill).towards(stage.goal(), stage.now);
            let halfway = motion.shape(stage.now + Duration::from_millis(60));
            stage.show(&format!("{kind}{activity:?} opening"), halfway, &[]);
        }
        stage.island.search();
        stage.show(&format!("{kind}search"), stage.goal(), &[]);
        stage.launcher = sample();
        stage.show(&format!("{kind}results"), stage.goal(), &[]);
        stage.show(&format!("{kind}gone"), gone(&stage.ground), &[]);
    }
}

#[test]
fn every_shape_fits_into_the_window() {
    let mut stage = Stage::with_music_and_timer(&Environment::default());
    let size = window(&stage.ground);
    let pill = stage.goal();
    stage.launcher = sample();
    let now = stage.now;
    let mut fits = |act: &dyn Fn(&mut Island)| {
        act(&mut stage.island);
        let goal = stage.goal();
        for motion in [(pill, goal), (goal, pill)] {
            let motion = Motion::resting(motion.0).towards(motion.1, now);
            for step in 0..=420 {
                let shape = motion.shape(now + Duration::from_millis(step));
                assert!(shape.width + 2.0 * shape.bubble <= size.width, "{shape:?}");
                assert!(shape.height + GAP <= size.height, "{shape:?}");
            }
        }
    };
    fits(&|island| island.open(Some(Activity::Music), now));
    fits(&|island| island.open(Some(Activity::Timer), now));
    fits(&Island::search);
}

#[test]
fn the_pill_opens_and_its_bubble_chooses_the_other_activity() {
    let stage = Stage::with_music_and_timer(&Environment::default());
    let pill = stage.goal();
    assert!(pill.bubble > 0.0);
    let bubble = pill.width / 2.0 + pill.bubble / 2.0 + 4.0;
    let clicks = [(0.0, 26.0), (bubble, 26.0), (0.0, 200.0)];
    let events = stage.show("clicks", pill, &clicks);
    assert!(
        matches!(
            events[..],
            [
                Event::Pressed,
                Event::Released,
                Event::Open(Activity::Timer)
            ]
        ),
        "{events:?}"
    );
}

#[test]
fn covered_content_cant_be_clicked() {
    let mut stage = Stage::with_music_and_timer(&Environment::default());
    stage.island.open(Some(Activity::Timer), stage.now);
    let whole = stage.goal();
    let below = [(-150.0, whole.height - 20.0)];
    assert_eq!(stage.show("whole", whole, &below).len(), 1);
    let small = Shape::new(whole.width, 60.0, 20.0);
    assert_eq!(stage.show("covered", small, &below).len(), 0);
}

#[test]
fn the_pill_keeps_its_width_while_time_passes() {
    let mut stage = Stage::with_music_and_timer(&Environment::default());
    stage.island.open(Some(Activity::Timer), stage.now);
    stage.island.close();
    assert_eq!(stage.island.face(), Face::Pill);
    let first = stage.goal();
    stage.now += Duration::from_secs(7);
    assert!((stage.goal().width - first.width).abs() < 6.0);
}
