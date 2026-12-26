#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

use iced::Font;
use std::process::ExitCode;
use winfinite_platform::desktop::{is_only_instance, quit_running_copy};
use winfinite_platform::startup::BACKGROUND_FLAG;
use winfinite_ui::app::App;
use winfinite_ui::cleanup;

const FONT: Font = if cfg!(windows) {
    Font::with_name("Segoe UI")
} else {
    Font::DEFAULT
};

fn main() -> ExitCode {
    let argument = std::env::args().nth(1);
    let succeeded = match argument.as_deref() {
        // For the installer.
        Some("--quit") => quit_running_copy().is_ok(),
        // Does the same as the button in the settings.
        Some("--clean-up") => cleanup::run().is_ok(),
        _ if !is_only_instance() => true,
        argument => run(argument == Some(BACKGROUND_FLAG)).is_ok(),
    };
    if succeeded {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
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
