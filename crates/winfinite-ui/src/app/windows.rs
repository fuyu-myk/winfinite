use super::island_window::IslandWindow;
use super::{Mailbox, Message};
use iced::window::raw_window_handle::RawWindowHandle;
use iced::{Size, Task, window};
use winfinite_platform::window::{Handle, remove_buttons};

/// Opens the window for the launcher or the island. It stays hidden until it is needed.
pub(super) fn open_main_window(
    island: Option<&IslandWindow>,
    launcher: Size,
    mailbox: &Mailbox,
) -> (window::Id, Task<Message>) {
    let size = island.map_or(launcher, IslandWindow::size);
    let (id, opened) = open_window(size, window::Level::AlwaysOnTop, island.is_some());
    let prepared = if island.is_some() {
        announce(id, mailbox)
    } else {
        with_handle(id, |handle| {
            remove_buttons(handle);
        })
    };
    (id, opened.chain(prepared))
}

/// Opens a hidden window without a frame.
pub(super) fn open_window(
    size: Size,
    level: window::Level,
    accepts_files: bool,
) -> (window::Id, Task<Message>) {
    #[cfg(not(windows))]
    let _ = accepts_files;
    let (id, opened) = window::open(window::Settings {
        size,
        visible: false,
        resizable: false,
        decorations: false,
        transparent: true,
        level,
        exit_on_close_request: false,
        #[cfg(windows)]
        platform_specific: window::settings::PlatformSpecific {
            skip_taskbar: true,
            drag_and_drop: accepts_files,
            ..Default::default()
        },
        ..window::Settings::default()
    });
    (id, opened.discard())
}

/// Sends the native handle of a new window.
pub(super) fn announce(id: window::Id, mailbox: &Mailbox) -> Task<Message> {
    let mailbox = mailbox.clone();
    with_handle(id, move |handle| mailbox.send(Message::Ready(id, handle)))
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
