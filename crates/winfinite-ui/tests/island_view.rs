mod stage;

use self::stage::Stage;
use std::time::Duration;
use winfinite_theme::{Color, Environment, HighContrast};
use winfinite_ui::app::sample;
use winfinite_ui::island::motion::{Motion, Shape};
use winfinite_ui::island::{Face, Island, Tab};
use winfinite_ui::view::island::{Event, GAP, gone, window};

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
        for tab in Tab::ALL {
            stage.island.open(Some(tab), stage.now);
            stage.show(&format!("{kind}{tab:?}"), stage.goal(), &[]);
            let motion = Motion::resting(pill).towards(stage.goal(), stage.now);
            let halfway = motion.shape(stage.now + Duration::from_millis(60));
            stage.show(&format!("{kind}{tab:?} opening"), halfway, &[]);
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
    fits(&|island| island.open(Some(Tab::Music), now));
    fits(&|island| island.open(Some(Tab::Timer), now));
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
            [Event::Pressed, Event::Released, Event::Open(Tab::Timer)]
        ),
        "{events:?}"
    );
}

#[test]
fn covered_content_cant_be_clicked() {
    let mut stage = Stage::with_music_and_timer(&Environment::default());
    stage.island.open(Some(Tab::Timer), stage.now);
    let whole = stage.goal();
    let below = [(-150.0, whole.height - 20.0)];
    assert_eq!(stage.show("whole", whole, &below).len(), 1);
    let small = Shape::new(whole.width, 60.0, 20.0);
    assert_eq!(stage.show("covered", small, &below).len(), 0);
}

#[test]
fn the_pill_keeps_its_width_while_time_passes() {
    let mut stage = Stage::with_music_and_timer(&Environment::default());
    stage.island.open(Some(Tab::Timer), stage.now);
    stage.island.close();
    assert_eq!(stage.island.face(), Face::Pill);
    let first = stage.goal();
    stage.now += Duration::from_secs(7);
    assert!((stage.goal().width - first.width).abs() < 6.0);
}
