//! Windows that stay on the desktop, behind every program. Positions are in pixels.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Frame {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

impl Frame {
    pub fn right(&self) -> i32 {
        self.x + self.width
    }

    pub fn bottom(&self) -> i32 {
        self.y + self.height
    }
}

/// The free area of a screen, and how much things are enlarged on it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Room {
    pub frame: Frame,
    pub scale: f32,
}

#[cfg(windows)]
pub(crate) use system::to_frame;
pub use system::{cursor, frame, is_button_down, move_to, room_near, send_back, settle};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Frame, Room};
    use crate::front::{class_of, is_desktop, is_open_app};
    use crate::window::{Handle, hwnd, work_area};
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{MONITOR_DEFAULTTONEAREST, MonitorFromPoint};
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_LBUTTON};
    use windows::Win32::UI::WindowsAndMessaging::{
        GET_WINDOW_CMD, GW_HWNDNEXT, GW_HWNDPREV, GetCursorPos, GetWindow, GetWindowRect,
        HWND_BOTTOM, HWND_NOTOPMOST, HWND_TOPMOST, IsWindowVisible, SET_WINDOW_POS_FLAGS,
        SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
    };

    pub fn frame(window: Handle) -> Option<Frame> {
        let mut rect = RECT::default();
        // SAFETY: the output is writable.
        unsafe { GetWindowRect(hwnd(window), &raw mut rect) }.ok()?;
        Some(to_frame(rect))
    }

    /// The screen that holds this position, or the nearest one.
    pub fn room_near(x: i32, y: i32) -> Option<Room> {
        // SAFETY: takes no pointers.
        let monitor = unsafe { MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST) };
        let (work, scale) = work_area(monitor)?;
        Some(Room {
            frame: to_frame(work),
            scale,
        })
    }

    pub fn cursor() -> Option<(i32, i32)> {
        let mut cursor = POINT::default();
        // SAFETY: the output is writable.
        unsafe { GetCursorPos(&raw mut cursor) }.ok()?;
        Some((cursor.x, cursor.y))
    }

    /// Whether the left mouse button was held at the time of the current message.
    pub fn is_button_down() -> bool {
        // SAFETY: takes no pointers.
        unsafe { GetKeyState(i32::from(VK_LBUTTON.0)) < 0 }
    }

    pub fn move_to(window: Handle, x: i32, y: i32) {
        put(hwnd(window), None, (x, y), SWP_NOSIZE | SWP_NOZORDER);
    }

    /// Puts the window behind all programs.
    pub fn send_back(window: Handle) {
        put(hwnd(window), Some(HWND_BOTTOM), (0, 0), STAY);
    }

    /// Puts the window right above the desktop, wherever that is. Win+D brings the desktop in front
    /// of everything, also of the windows that belong on it, and takes it back the next time.
    pub fn settle(window: Handle) {
        let handle = hwnd(window);
        let is_below_desktop = neighbours(handle, GW_HWNDPREV).any(is_open_desktop);
        if is_below_desktop {
            // Windows only lets one pass the desktop that was topmost before.
            put(handle, Some(HWND_TOPMOST), (0, 0), STAY);
            put(handle, Some(HWND_NOTOPMOST), (0, 0), STAY);
        } else if neighbours(handle, GW_HWNDNEXT)
            .take_while(|other| !is_open_desktop(*other))
            .any(is_open_app)
        {
            send_back(window);
        }
    }

    /// The order can change while it is walked, and then the walk may never end.
    const MOST_WINDOWS: usize = 10_000;
    const STAY: SET_WINDOW_POS_FLAGS = SET_WINDOW_POS_FLAGS(SWP_NOMOVE.0 | SWP_NOSIZE.0);

    /// The windows above or below this one, the nearest first.
    fn neighbours(window: HWND, side: GET_WINDOW_CMD) -> impl Iterator<Item = HWND> {
        // SAFETY: asks for handles only. A window that is gone in the meantime ends the walk.
        let next = move |window: &HWND| unsafe { GetWindow(*window, side) }.ok();
        std::iter::successors(next(&window), next).take(MOST_WINDOWS)
    }

    fn is_open_desktop(window: HWND) -> bool {
        // SAFETY: a window that is gone isn't visible.
        unsafe { IsWindowVisible(window) }.as_bool() && is_desktop(&class_of(window))
    }

    fn put(window: HWND, after: Option<HWND>, (x, y): (i32, i32), flags: SET_WINDOW_POS_FLAGS) {
        // SAFETY: the window handle came from the UI toolkit. If the window can't be moved, it
        // stays where it is.
        unsafe { SetWindowPos(window, after, x, y, 0, 0, flags | SWP_NOACTIVATE) }.ok();
    }

    pub fn to_frame(rect: RECT) -> Frame {
        Frame {
            x: rect.left,
            y: rect.top,
            width: rect.right - rect.left,
            height: rect.bottom - rect.top,
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Frame, Room};
    use crate::window::Handle;

    pub fn frame(_: Handle) -> Option<Frame> {
        None
    }

    pub fn room_near(_: i32, _: i32) -> Option<Room> {
        None
    }

    pub fn cursor() -> Option<(i32, i32)> {
        None
    }

    pub fn is_button_down() -> bool {
        true
    }

    pub fn move_to(_: Handle, _: i32, _: i32) {}

    pub fn send_back(_: Handle) {}

    pub fn settle(_: Handle) {}
}
