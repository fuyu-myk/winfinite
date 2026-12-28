//! What lies on the main screen.

use crate::pinned::Frame;

/// Whether a window covers the whole screen. Maximised windows do as well if nothing keeps them
/// away from the edge, but they have a title bar.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_full_screen(window: Frame, screen: Frame, has_title_bar: bool) -> bool {
    !has_title_bar
        && window.x <= screen.x
        && window.y <= screen.y
        && window.right() >= screen.right()
        && window.bottom() >= screen.bottom()
}

#[cfg(windows)]
pub use system::{is_full, is_mouse_on_shell, is_on, main_screen, whole};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::is_full_screen;
    use crate::front::{is_open_app, is_part_of_shell};
    use crate::pinned::{Frame, to_frame};
    use windows::Win32::Foundation::{HWND, POINT, RECT};
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONULL, MONITOR_DEFAULTTOPRIMARY, MONITORINFO,
        MonitorFromPoint, MonitorFromWindow,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        GA_ROOT, GWL_STYLE, GetAncestor, GetCursorPos, GetWindowLongPtrW, GetWindowRect,
        WS_CAPTION, WindowFromPoint,
    };

    pub fn main_screen() -> HMONITOR {
        // SAFETY: takes no pointers. The main screen starts at zero.
        unsafe { MonitorFromPoint(POINT::default(), MONITOR_DEFAULTTOPRIMARY) }
    }

    pub fn whole(screen: HMONITOR) -> Option<Frame> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the output is writable and knows its size.
        unsafe { GetMonitorInfoW(screen, &raw mut info) }
            .ok()
            .ok()?;
        Some(to_frame(info.rcMonitor))
    }

    pub fn is_on(window: HWND, screen: HMONITOR) -> bool {
        // SAFETY: a window that is gone is on no screen.
        unsafe { MonitorFromWindow(window, MONITOR_DEFAULTTONULL) == screen }
    }

    pub fn is_full(window: HWND) -> bool {
        let mut rect = RECT::default();
        // SAFETY: the output is writable. A window that is gone has no size.
        let style = unsafe {
            if GetWindowRect(window, &raw mut rect).is_err() {
                return false;
            }
            GetWindowLongPtrW(window, GWL_STYLE) as u32
        };
        let has_title_bar = style & WS_CAPTION.0 == WS_CAPTION.0;
        whole(main_screen()).is_some_and(|screen| {
            is_full_screen(to_frame(rect), screen, has_title_bar) && is_open_app(window)
        })
    }

    pub fn is_mouse_on_shell() -> bool {
        let mut cursor = POINT::default();
        // SAFETY: the output is writable. Without a window there the class is empty.
        let window = unsafe {
            if GetCursorPos(&raw mut cursor).is_err() {
                return false;
            }
            GetAncestor(WindowFromPoint(cursor), GA_ROOT)
        };
        !window.is_invalid() && is_part_of_shell(window)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Frame = Frame {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    #[test]
    fn full_screen_is_told_from_maximised() {
        assert!(is_full_screen(SCREEN, SCREEN, false));
        assert!(!is_full_screen(SCREEN, SCREEN, true));
        let larger = Frame {
            x: -8,
            y: -8,
            width: 1936,
            height: 1096,
        };
        assert!(is_full_screen(larger, SCREEN, false));
        let shorter = Frame {
            height: 1079,
            ..SCREEN
        };
        assert!(!is_full_screen(shorter, SCREEN, false));
        assert!(!is_full_screen(Frame { x: 1920, ..SCREEN }, SCREEN, false));
    }
}
