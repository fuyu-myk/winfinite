use iced::Size;
use iced_test::simulator::Simulator;
use std::path::Path;
use std::time::SystemTime;
use winfinite_core::mock::MockBackend;
use winfinite_core::usage::UsageHistory;
use winfinite_core::{BackendStatus, CancelToken, Capabilities, KnownFolder, SearchBackend};
use winfinite_platform::tweaks::{Preview, TWEAKS, TweakState};
use winfinite_theme::{Environment, Library, resolve};
use winfinite_ui::dock::page::Event as DockEvent;
use winfinite_ui::icon_store::IconStore;
use winfinite_ui::item::Ranking;
use winfinite_ui::launcher::{Context, Launcher};
use winfinite_ui::look::Look;
use winfinite_ui::page::{Draft, Event, Page, Tab, TweakRow};
use winfinite_ui::settings::Settings;
use winfinite_ui::view::settings::{Sample, view};
use winfinite_ui::widget::Kind;

fn sample() -> Launcher {
    let usage = UsageHistory::default();
    let context = Context {
        ranking: Ranking {
            apps: &[],
            usage: &usage,
            now: 0,
        },
        folders: &|_: KnownFolder| None,
        fold_kana: false,
    };
    let backend = MockBackend::sample(SystemTime::now());
    let mut launcher = Launcher::new(Capabilities::ALL);
    let request = launcher.search("report".to_owned(), &context).unwrap();
    let response = backend.search(&request, &CancelToken::new()).unwrap();
    launcher.receive(response, &context, usize::MAX);
    launcher.set_status(BackendStatus::Ready);
    launcher
}

fn page(settings: &Settings, library: &Library) -> Page {
    let draft = Draft::new(&settings.theme, library.load(&settings.theme).unwrap());
    let mut page = Page::new(settings, library, draft);
    let states = [TweakState::Off, TweakState::On, TweakState::AlreadySet];
    page.tweaks = TWEAKS
        .iter()
        .zip(states)
        .map(|(tweak, state)| TweakRow {
            tweak,
            state: Ok((
                state,
                Preview {
                    place: format!(r"HKEY_CURRENT_USER\{}\{}", tweak.key, tweak.value),
                    before: "not set".to_owned(),
                    after: tweak.wanted.to_string(),
                },
            )),
        })
        .collect();
    page
}

/// Set `WINFINITE_SNAPSHOTS` to a folder to get pictures of every tab.
const BLOCKED: &str = "WinFinite is switched off in the startup apps of Windows, so you get the \
                       Windows taskbar after you sign in. Switch it on in Task Manager, under \
                       Startup apps.";

#[test]
fn every_tab_draws_and_changes_need_a_second_click() {
    let mut settings = Settings {
        paused_apps: vec!["Discord".to_owned()],
        ..Settings::default()
    };
    // Everything else about the dock only shows while it is on.
    settings.dock.is_on = true;
    let library = Library::new("missing");
    let mut page = page(&settings, &library);
    page.is_start_blocked = true;
    let theme = library.load("midnight").unwrap();
    let look = Look::new(resolve(&theme, &Environment::default()));
    let launcher = sample();
    let icons = IconStore::start(|_, _| {});
    for tab in Tab::ALL {
        page.tab = tab;
        let sample = Sample {
            launcher: &launcher,
            icons: &icons,
        };
        let height = if tab == Tab::Dock { 1300.0 } else { 760.0 };
        let mut ui = Simulator::with_size(
            iced::Settings::default(),
            Size::new(820.0, height),
            view(&page, &settings, &sample, &look),
        );
        let picture = ui.snapshot(&look.widget_theme()).unwrap();
        if let Some(folder) = std::env::var_os("WINFINITE_SNAPSHOTS") {
            let path = Path::new(&folder).join(format!("settings {}", tab.label()));
            assert!(picture.matches_image(path).unwrap());
        }
        if tab == Tab::Desktop {
            // On the second switch, whose label can't be searched for.
            ui.point_at(iced::Point::new(40.0, 165.0));
            ui.simulate(iced_test::simulator::click());
            let seen: Vec<Event> = ui.into_messages().collect();
            assert!(matches!(seen[..], [Event::Widget(Kind::Calendar, true)]));
        } else if tab == Tab::Dock {
            assert!(ui.find(BLOCKED).is_ok());
            ui.click("Back to the usual style").unwrap();
            let seen: Vec<Event> = ui.into_messages().collect();
            assert!(matches!(seen[..], [Event::Dock(DockEvent::Reset)]));
        } else if tab == Tab::Windows {
            assert!(ui.find("Make this change").is_err());
            ui.click("Show the change").unwrap();
            let seen: Vec<Event> = ui.into_messages().collect();
            assert!(matches!(seen[..], [Event::ShowTweak("taskbar-search")]));
        }
    }
}
