use iced_test::simulator::{Simulator, tap_key};
use std::time::SystemTime;
use winfinite_core::mock::MockBackend;
use winfinite_core::usage::UsageHistory;
use winfinite_core::{BackendStatus, CancelToken, Capabilities, KnownFolder, SearchBackend};
use winfinite_platform::apps::App;
use winfinite_theme::{Environment, Library, resolve};
use winfinite_ui::icon_store::IconStore;
use winfinite_ui::item::{Command, Ranking};
use winfinite_ui::keys::Press;
use winfinite_ui::launcher::{Context, Launcher};
use winfinite_ui::look::Look;
use winfinite_ui::view::launcher::{Event, size, view};

fn searched(text: &str) -> Launcher {
    let apps = [App {
        name: "Report Builder".to_owned(),
        id: "builder".to_owned(),
    }];
    let usage = UsageHistory::default();
    let context = Context {
        ranking: Ranking {
            apps: &apps,
            usage: &usage,
            now: 0,
        },
        folders: &|_: KnownFolder| None,
        fold_kana: false,
    };
    let mut launcher = Launcher::new(Capabilities::ALL);
    launcher.set_status(BackendStatus::Ready);
    if let Some(request) = launcher.search(text.to_owned(), &context) {
        let backend = MockBackend::sample(SystemTime::now());
        let response = backend.search(&request, &CancelToken::new()).unwrap();
        launcher.receive(response, &context, usize::MAX);
    }
    launcher
}

fn look(id: &str) -> Look {
    let theme = Library::new("missing").load(id).unwrap();
    Look::new(resolve(&theme, &Environment::default()))
}

/// Set `WINFINITE_SNAPSHOTS` to a folder to get pictures of every theme.
#[test]
fn every_theme_draws_every_state() {
    let icons = IconStore::start(|_, _| {});
    let folder = std::env::var_os("WINFINITE_SNAPSHOTS");
    for theme in Library::new("missing").list() {
        let look = look(&theme.id);
        for text in ["", "report", "report kind:", "report ext:pdf", "zzzzzz"] {
            let launcher = searched(text);
            let size = size(&launcher, &look);
            let mut ui = Simulator::with_size(
                iced::Settings::default(),
                size,
                view(&launcher, &icons, &look),
            );
            let picture = ui.snapshot(&look.widget_theme()).unwrap();
            if let Some(folder) = &folder {
                let name = format!("{} {}", theme.id, text.replace(':', " "));
                let path = std::path::Path::new(folder).join(name.trim());
                assert!(picture.matches_image(path).unwrap());
            }
        }
    }
}

#[test]
fn keys_reach_the_launcher_and_letters_the_field() {
    use iced::keyboard::key::Named;
    let icons = IconStore::start(|_, _| {});
    let look = look("midnight");
    let launcher = searched("report");
    let mut ui = Simulator::with_size(
        iced::Settings::default(),
        size(&launcher, &look),
        view(&launcher, &icons, &look),
    );
    ui.click(iced_test::selector::id("search")).unwrap();
    ui.simulate(tap_key(Named::ArrowDown, None));
    ui.simulate(tap_key(Named::Enter, None));
    ui.simulate(tap_key(Named::Escape, None));
    ui.click("report.rs").unwrap();
    ui.typewrite("s");
    let seen: Vec<Event> = ui.into_messages().collect();
    assert!(matches!(
        seen[..],
        [
            Event::Pressed(Press::Step { down: true }),
            Event::Pressed(Press::Run(Command::Open)),
            Event::Pressed(Press::Escape),
            Event::RowClicked(_),
            Event::Typed(_),
        ]
    ));
}
