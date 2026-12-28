#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

use iced::Font;
use std::io;
use std::process::ExitCode;
use winfinite_platform::desktop::{is_only_instance, quit_running_copy};
use winfinite_platform::folders::settings_folder;
use winfinite_platform::startup::BACKGROUND_FLAG;
use winfinite_platform::{guard, taskbar};
use winfinite_ui::app::App;
use winfinite_ui::cleanup;

const FONT: Font = if cfg!(windows) {
    Font::with_name("Segoe UI")
} else {
    Font::DEFAULT
};

fn main() -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let argument = arguments.first().map(String::as_str);
    let succeeded = match argument {
        // For the installer.
        Some("--quit") => quit().is_ok(),
        Some(guard::GUARD_FLAG) => settings_folder()
            .and_then(|folder| guard::guard(&folder, &arguments))
            .is_ok(),
        // Does the same as the button in the settings. A running copy would save everything again.
        Some("--clean-up") => quit_running_copy().is_ok() && cleanup::run().is_ok(),
        _ if !is_only_instance() => true,
        argument => run(argument == Some(BACKGROUND_FLAG)).is_ok(),
    };
    if succeeded {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// Afterwards nothing uses the program's files, and Windows has its taskbar back.
fn quit() -> io::Result<()> {
    quit_running_copy()?;
    let waited = guard::wait_for_guard();
    taskbar::restore(&settings_folder()?).and(waited)
}

fn run(in_background: bool) -> iced::Result {
    iced::daemon(move || App::boot(in_background), App::update, App::view)
        .default_font(FONT)
        .title(App::title)
        .theme(App::theme)
        .style(App::style)
        .subscription(App::subscription)
        .run()
}
