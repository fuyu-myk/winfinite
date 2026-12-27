use super::island_window::{IslandWindow, announce};
use super::{Mailbox, Message};
use iced::window::raw_window_handle::RawWindowHandle;
use iced::{Size, Task, window};
use winfinite_platform::window::{Handle, remove_buttons};

/// Opens the window for the launcher or the island. It stays hidden until it is needed.
pub(super) fn open_window(
    island: Option<&IslandWindow>,
    launcher: Size,
    mailbox: &Mailbox,
) -> (window::Id, Task<Message>) {
    let size = island.map_or(launcher, IslandWindow::size);
    let (id, opened) = window::open(window_settings(size));
    let prepared = if island.is_some() {
        announce(id, mailbox.clone())
    } else {
        with_handle(id, |handle| {
            remove_buttons(handle);
        })
    };
    (id, opened.discard().chain(prepared))
}

fn window_settings(size: Size) -> window::Settings {
    window::Settings {
        size,
        visible: false,
        resizable: false,
        decorations: false,
        transparent: true,
        level: window::Level::AlwaysOnTop,
        exit_on_close_request: false,
        #[cfg(windows)]
        platform_specific: window::settings::PlatformSpecific {
            skip_taskbar: true,
            drag_and_drop: false,
            ..Default::default()
        },
        ..window::Settings::default()
    }
}

pub(super) fn with_handle(
    id: window::Id,
    act: impl FnOnce(Handle) + Send + 'static,
) -> Task<Message> {
    window::run(id, move |window| {
        if let Ok(handle) = window.window_handle()
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            act(Handle(handle.hwnd.get()));
        }
    })
    .discard()
}
