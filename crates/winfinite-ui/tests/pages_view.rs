mod stage;

use self::stage::Stage;
use jiff::SignedDuration;
use jiff::civil::date;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};
use winfinite_platform::apps::App;
use winfinite_platform::clipboard::{Copied, CopiedPicture};
use winfinite_platform::icons::Icon;
use winfinite_platform::media::MediaCommand;
use winfinite_platform::notifications::{Access, Notice};
use winfinite_platform::volume::Level;
use winfinite_theme::Environment;
use winfinite_ui::island::Tab;
use winfinite_ui::item::Item as AppItem;
use winfinite_ui::reminders::calendar::Zoom;
use winfinite_ui::reminders::when::Draft;
use winfinite_ui::shelf::Item;
use winfinite_ui::view::island::Event;
use winfinite_ui::view::pages::{
    ClipboardEvent, Event as Page, NoticeEvent, OverviewEvent, ReminderEvent, ShelfEvent,
};
use winfinite_ui::view::panels;

fn picture(side: u32, color: impl Fn(u32, u32) -> [u8; 3]) -> Icon {
    let pixels = (0..side * side).flat_map(|index| {
        let [red, green, blue] = color(index % side, index / side);
        [red, green, blue, 255]
    });
    Icon {
        width: side,
        height: side,
        pixels: pixels.collect(),
    }
}

fn app(stage: &mut Stage, name: &str, color: [u8; 3]) -> AppItem {
    let app = AppItem::App(App {
        name: name.to_owned(),
        id: name.to_owned(),
    });
    stage.icons.request([&app].into_iter(), 48);
    let icon = picture(48, |x, y| if (x + y) % 24 < 3 { [255; 3] } else { color });
    stage.icons.loaded(&app.key(), Some(icon));
    app
}

fn root() -> PathBuf {
    std::env::temp_dir()
}

fn notice(id: u32, app: &str, title: &str, text: &str) -> Notice {
    Notice {
        id,
        app: app.to_owned(),
        app_id: app.to_owned(),
        title: title.to_owned(),
        text: text.to_owned(),
        arrived: SystemTime::UNIX_EPOCH + Duration::from_secs(1_798_293_000 - u64::from(id) * 700),
    }
}

/// Everything has something to show.
fn full() -> Stage {
    let mut stage = Stage::with_music_and_timer(&Environment::default());
    let cover = picture(160, |x, y| [(80 + x) as u8, 90, (120 + y / 2) as u8]);
    stage.cover = Some(panels::cover_image(&cover));
    stage.bands = Some(std::array::from_fn(|index| {
        (index as f32 * 0.9).sin().abs() * (1.0 - index as f32 / 30.0)
    }));
    let player = app(&mut stage, "Player", [30, 180, 90]);
    let apps = [
        [40, 110, 220],
        [220, 90, 40],
        [130, 70, 200],
        [30, 150, 140],
    ];
    let apps = apps.map(|color| app(&mut stage, &format!("App {color:?}"), color));
    let pages = &mut stage.pages;
    pages.apps = apps.to_vec();
    pages.music.app = Some(player);
    pages.music.level = Some(Level {
        share: 0.6,
        is_muted: false,
    });
    pages.music.lyrics =
        Some(["This line is sung now", "And this one comes next"].map(str::to_owned));
    let day = date(2026, 12, 26);
    for (text, at) in [
        ("Stand-up", day.at(9, 30, 0, 0)),
        ("Dentist at the other end of the town", day.at(16, 0, 0, 0)),
        ("Call Mum", day.at(18, 0, 0, 0)),
        ("Trip", date(2026, 12, 30).at(8, 0, 0, 0)),
    ] {
        assert!(pages.reminders.add(Draft {
            text: text.to_owned(),
            at,
        }));
    }
    pages.reminders.ring(day.at(13, 57, 0, 0));
    pages.access = Some(Access::Allowed);
    pages.notices = vec![
        notice(
            3,
            "Mail",
            "Your tickets are ready",
            "Two seats for Friday evening",
        ),
        notice(2, "Mail", "Weekly summary", ""),
        notice(
            1,
            "Calendar",
            "Lunch in 15 minutes",
            "Corner table, near the window",
        ),
    ];
    copy_and_collect(&mut stage);
    stage
}

fn copy_and_collect(stage: &mut Stage) {
    let pages = &mut stage.pages;
    pages.clips.is_on = true;
    let landscape = picture(200, |x, y| {
        let is_hill = y as f32 > 120.0 + 20.0 * (x as f32 / 30.0).sin();
        if is_hill {
            [30, 80, 80]
        } else {
            [90, 150, (120 + y / 2) as u8]
        }
    });
    let copied = [
        Copied::Files(
            ["Plan.pdf", "Notes.txt"]
                .map(|name| root().join(name))
                .to_vec(),
        ),
        Copied::Text("https://github.com/iced-rs/iced/releases".to_owned()),
        Copied::Picture(CopiedPicture {
            png: Vec::new().into(),
            width: 200,
            height: 200,
            preview: landscape.clone(),
        }),
        Copied::Text("Bread, olive oil, tomatoes and two lemons for Friday".to_owned()),
    ];
    for (minutes, copied) in [50, 14, 6, 1].into_iter().zip(copied) {
        let at = stage.time.timestamp() - SignedDuration::from_mins(minutes);
        pages.clips.add(copied, at);
    }
    let link = pages.clips.shown().nth(2).unwrap().id;
    assert!(pages.clips.toggle_pin(link));
    let names = [
        "Holiday photo.jpg",
        "Report 2026.docx",
        "Budget.xlsx",
        "Song.mp3",
        "Trip plan.pdf",
        "Project",
        "A very long name for a file.xyz",
        "Backup.zip",
    ];
    let files = names.map(|name| root().join(name));
    pages.tray.shelf.add(files.clone());
    let items = files.iter().map(|path| Item {
        path: path.clone(),
        is_folder: path.ends_with("Project"),
        is_missing: path.ends_with("Backup.zip"),
    });
    pages.tray.shelf.update(items.collect());
    let thumbnail = panels::cover_image(&landscape);
    pages.tray.set_thumbnail(files[0].clone(), Some(thumbnail));
}

/// What clicks at these places on a page cause, counted from the middle of its upper edge.
fn clicks<const N: usize>(tab: Tab, places: [(f32, f32); N]) -> Vec<Page> {
    let mut stage = full();
    stage.island.open(Some(tab), stage.now);
    let events = stage.show(&format!("clicks {tab:?}"), stage.goal(), &places);
    events.into_iter().map(page).collect()
}

fn page(event: Event) -> Page {
    match event {
        Event::Page(event) => event,
        other => panic!("{other:?}"),
    }
}

#[test]
fn every_page_is_drawn_with_content() {
    let mut stage = full();
    for tab in Tab::ALL {
        stage.island.open(Some(tab), stage.now);
        stage.show(&format!("full {tab:?}"), stage.goal(), &[]);
    }
    stage.island.open(Some(Tab::Overview), stage.now);
    stage.pages.is_arranging = true;
    stage.show("full Overview arranging", stage.goal(), &[]);
    stage.island.open(Some(Tab::Reminders), stage.now);
    stage.pages.draft = "tea tomorrow 4pm".to_owned();
    stage.pages.calendar.zoom = Zoom::Months;
    stage.show("full Reminders months", stage.goal(), &[]);
    stage.pages.draft = "tea".to_owned();
    stage.pages.calendar.zoom = Zoom::Years;
    stage.show("full Reminders years", stage.goal(), &[]);
    stage.island.open(Some(Tab::Notifications), stage.now);
    for access in [
        None,
        Some(Access::Missing),
        Some(Access::Unasked),
        Some(Access::Denied),
    ] {
        stage.pages.access = access;
        let events = stage.show(
            &format!("Notifications {access:?}"),
            stage.goal(),
            &[(0.0, 170.0)],
        );
        let expected = match access {
            None => Some(NoticeEvent::SwitchOn),
            Some(Access::Missing) => None,
            Some(_) => Some(NoticeEvent::Ask),
        };
        let expected: Vec<_> = expected.into_iter().map(Page::Notices).collect();
        let events: Vec<_> = events.into_iter().map(page).collect();
        assert_eq!(events, expected, "{access:?}");
    }
}

#[test]
fn the_player_can_be_controlled() {
    let places = [(190.0, 86.0), (140.0, 86.0), (137.0, 129.0), (0.0, 165.0)];
    let events = clicks(Tab::Music, places);
    let media = |command| Page::Panel(panels::Event::Media(command));
    assert_eq!(events[0], media(MediaCommand::Toggle));
    assert_eq!(events[1], media(MediaCommand::Previous));
    assert_eq!(events[2], Page::Panel(panels::Event::Mute));
    let [
        Page::Panel(panels::Event::SeekTo(share)),
        Page::Panel(panels::Event::SeekDone),
    ] = events[3..]
    else {
        panic!("{events:?}");
    };
    assert!((495..=505).contains(&share), "{share}");
    let volume = clicks(Tab::Music, [(207.0, 129.0)]);
    let [Page::Panel(panels::Event::Volume(share)), ..] = volume[..] else {
        panic!("{volume:?}");
    };
    assert!((0.4..0.6).contains(&share), "{share}");
}

#[test]
fn the_calendar_can_be_turned_and_reminders_removed() {
    let places = [
        (-55.0, 133.0),
        (78.0, 243.0),
        (35.0, 70.0),
        (218.0, 72.0),
        (245.0, 72.0),
    ];
    let events = clicks(Tab::Reminders, places);
    let [Page::Reminders(ReminderEvent::Remove(reminder)), rest @ ..] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(reminder.text, "Stand-up");
    let turn = |is_forward| Page::Reminders(ReminderEvent::Turn { is_forward });
    assert_eq!(
        rest,
        [
            Page::Reminders(ReminderEvent::Choose(date(2026, 12, 30))),
            Page::Reminders(ReminderEvent::ZoomOut),
            turn(false),
            turn(true),
        ]
    );
}

#[test]
fn notifications_open_and_go_away() {
    let places = [(234.0, 140.0), (0.0, 140.0), (225.0, 73.0)];
    let events = clicks(Tab::Notifications, places);
    let expected = [
        NoticeEvent::Remove(3),
        NoticeEvent::Open(3),
        NoticeEvent::Clear,
    ];
    assert_eq!(events, expected.map(Page::Notices));
}

#[test]
fn tiles_lead_to_their_page() {
    let places = [(190.0, 72.0), (59.0, 211.0), (-250.0, 80.0), (240.0, 34.0)];
    let events = clicks(Tab::Overview, places);
    assert_eq!(
        events,
        [
            Page::Open(Tab::Music),
            Page::Overview(OverviewEvent::Launch(0)),
            Page::Overview(OverviewEvent::Arrange),
        ]
    );
}

#[test]
fn files_can_be_dragged_from_the_shelf() {
    let events = clicks(Tab::Shelf, [(-100.0, 150.0)]);
    let [Page::Shelf(ShelfEvent::Drag(Some(file))), ..] = &events[..] else {
        panic!("{events:?}");
    };
    assert_eq!(*file, root().join("Report 2026.docx"));
}

#[test]
fn fields_keep_the_keyboard_while_typing() {
    let mut stage = full();
    let now = stage.now;
    stage.island.open(Some(Tab::Reminders), now);
    stage.type_into((-120.0, 275.0), "tea in 5 min", |stage, event| {
        if let Event::Page(Page::Reminders(ReminderEvent::Typed(text))) = event {
            stage.pages.draft = text;
        }
    });
    assert_eq!(stage.pages.draft, "tea in 5 min");

    stage.island.open(Some(Tab::Clipboard), now);
    stage.type_into((120.0, 73.0), "olive xyz", |stage, event| {
        if let Event::Page(Page::Clipboard(ClipboardEvent::Typed(text))) = event {
            stage.pages.clips.look_for(text);
        }
    });
    assert_eq!(stage.pages.clips.search(), "olive xyz");
}
