#![forbid(unsafe_code)]
#![windows_subsystem = "windows"]

use winfinite_platform::desktop::is_only_instance;
use winfinite_platform::startup::BACKGROUND_FLAG;
use winfinite_ui::app::App;

fn main() -> iced::Result {
    if !is_only_instance() {
        return Ok(());
    }
    let in_background = std::env::args().any(|argument| argument == BACKGROUND_FLAG);
    iced::daemon(move || App::boot(in_background), App::update, App::view)
        .title(App::title)
        .theme(App::theme)
        .style(App::style)
        .subscription(App::subscription)
        .run()
}
