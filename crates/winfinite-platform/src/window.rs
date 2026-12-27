//! Window effects and placement that the UI toolkit doesn't offer.

/// A native window handle: `HWND` on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle(pub isize);

/// A part of a window, measured from its top left corner in logical pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

/// Where to put a window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Screen {
    Main,
    WithCursor,
    /// Where the window already is.
    Same,
}

pub use system::{
    activate, apply_surface, float, hide, limit_to, pin, place_at_top, place_under_cursor,
    remove_buttons, set_app_icon, show, wait_for_screen,
};
#[cfg(windows)]
pub(crate) use system::{hwnd, work_area};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Area, Handle, Screen};
    use std::ffi::c_void;
    use std::thread;
    use std::time::Duration;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE,
        DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_TRANSITIONS_FORCEDISABLED,
        DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
        DWMWCP_ROUND, DWMWCP_ROUNDSMALL, DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea,
        DwmFlush, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        CreateRectRgn, DeleteObject, GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST,
        MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MonitorFromPoint, MonitorFromWindow, SetWindowRgn,
    };
    use windows::Win32::UI::Controls::{MARGINS, WM_MOUSELEAVE};
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWL_STYLE, GetCursorPos, GetWindowLongPtrW, ICON_BIG, ICON_SMALL, STYLESTRUCT,
        SW_HIDE, SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW,
        SetForegroundWindow, SetWindowLongPtrW, SetWindowPos, ShowWindow, WM_MOUSEMOVE, WM_SETICON,
        WM_STYLECHANGING, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_MAXIMIZEBOX, WS_MINIMIZEBOX,
        WS_SYSMENU,
    };
    use windows::core::{BOOL, Result};
    use winfinite_theme::Surface;

    const NORMAL_DPI: f32 = 96.0;
    /// Where the top of the window goes, as a share of the free height.
    const FROM_TOP: f32 = 0.3;

    /// Sets the material behind the window. The corners follow for the materials that Windows
    /// clips itself. Returns whether Windows accepted it.
    pub fn apply_surface(window: Handle, surface: Surface, is_dark: bool, radius: f32) -> bool {
        let window = hwnd(window);
        let (backdrop, corners) = match surface {
            Surface::Acrylic => (DWMSBT_TRANSIENTWINDOW, corners(radius)),
            Surface::Mica => (DWMSBT_MAINWINDOW, corners(radius)),
            Surface::Transparent | Surface::Flat => (DWMSBT_NONE, DWMWCP_DONOTROUND),
        };
        let has_backdrop = backdrop != DWMSBT_NONE;
        let margin = if has_backdrop { -1 } else { 0 };
        let margins = MARGINS {
            cxLeftWidth: margin,
            cxRightWidth: margin,
            cyTopHeight: margin,
            cyBottomHeight: margin,
        };
        let dark = BOOL::from(is_dark);
        // Rounded corners are a detail that older versions may not support.
        set(window, DWMWA_WINDOW_CORNER_PREFERENCE, &corners).ok();
        set(window, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark).ok();
        // SAFETY: the window handle came from the UI toolkit and `margins` outlives the call.
        unsafe { DwmExtendFrameIntoClientArea(window, &raw const margins) }
            .and_then(|()| set(window, DWMWA_SYSTEMBACKDROP_TYPE, &backdrop))
            .is_ok()
    }

    /// Keeps the minimise, maximise and close buttons away, which Windows draws over the content
    /// of windows with a material. Call this on the window's own thread.
    pub fn remove_buttons(window: Handle) -> bool {
        keep_style(hwnd(window), 0)
    }

    /// Makes a window part of the desktop: it isn't listed among the open windows, stays on every
    /// virtual desktop, and appears without the animation of Windows. Call this on the window's
    /// own thread.
    pub fn float(window: Handle) -> bool {
        be_plain(window);
        keep_style(hwnd(window), WS_EX_TOOLWINDOW.0)
    }

    /// As [`float`], and clicks don't give the window the keyboard.
    pub fn pin(window: Handle) -> bool {
        be_plain(window);
        keep_style(hwnd(window), (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0)
    }

    /// This only looks better.
    fn be_plain(window: Handle) {
        let window = hwnd(window);
        set(window, DWMWA_TRANSITIONS_FORCEDISABLED, &BOOL::from(true)).ok();
        set(window, DWMWA_WINDOW_CORNER_PREFERENCE, &DWMWCP_DONOTROUND).ok();
    }

    /// The UI toolkit asks for its own styles again whenever something changes, so its requests
    /// are changed on their way. It also needs help with a mouse that rests.
    fn keep_style(window: HWND, extended: u32) -> bool {
        // SAFETY: the window belongs to this thread and `adjust` keeps no data.
        unsafe {
            let is_set = SetWindowSubclass(window, Some(adjust), 1, extended as usize).as_bool();
            for part in [GWL_STYLE, GWL_EXSTYLE] {
                SetWindowLongPtrW(window, part, GetWindowLongPtrW(window, part));
            }
            is_set
        }
    }

    unsafe extern "system" fn adjust(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        extended: usize,
    ) -> LRESULT {
        if message == WM_STYLECHANGING {
            let buttons = WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
            // SAFETY: for this message Windows passes a writable `STYLESTRUCT`.
            let style = unsafe { &mut (*(lparam.0 as *mut STYLESTRUCT)).styleNew };
            if wparam.0 as i32 == GWL_STYLE.0 {
                *style &= !buttons.0;
            } else {
                *style |= extended as u32;
            }
        }
        if message == WM_MOUSELEAVE {
            // The toolkit ignores the mouse if it returns to the point that it left, and with it
            // the next click there. So it leaves from outside.
            let outside = LPARAM(0xFFFF_FFFF);
            // SAFETY: this message carries a position and no pointers.
            unsafe { DefSubclassProc(window, WM_MOUSEMOVE, WPARAM(0), outside) };
        }
        // SAFETY: passes on what Windows sent.
        unsafe { DefSubclassProc(window, message, wparam, lparam) }
    }

    fn corners(radius: f32) -> DWM_WINDOW_CORNER_PREFERENCE {
        match radius {
            r if r < 1.0 => DWMWCP_DONOTROUND,
            r if r < 6.0 => DWMWCP_ROUNDSMALL,
            _ => DWMWCP_ROUND,
        }
    }

    trait Attribute {}
    impl Attribute for BOOL {}
    impl Attribute for DWM_SYSTEMBACKDROP_TYPE {}
    impl Attribute for DWM_WINDOW_CORNER_PREFERENCE {}

    fn set<T: Attribute>(window: HWND, attribute: DWMWINDOWATTRIBUTE, value: &T) -> Result<()> {
        let size = size_of::<T>() as u32;
        // SAFETY: `value` is a plain 4-byte value of the type each attribute documents.
        unsafe {
            DwmSetWindowAttribute(
                window,
                attribute,
                std::ptr::from_ref(value).cast::<c_void>(),
                size,
            )
        }
    }

    /// Centres a window of this logical width on the monitor with the cursor. It goes up as far as
    /// needed to fit on the screen when it grows to the tallest height.
    pub fn place_under_cursor(window: Handle, width: f32, tallest: f32) -> Option<()> {
        let mut cursor = POINT::default();
        // SAFETY: the output is writable.
        let monitor = unsafe {
            GetCursorPos(&raw mut cursor).ok()?;
            MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST)
        };
        let (work, scale) = work_area(monitor)?;
        let pixels = |logical: f32| (logical * scale) as i32;
        let free = work.bottom - work.top;
        let from_top = ((free as f32 * FROM_TOP) as i32).min(free - pixels(tallest));
        let x = work.left + (work.right - work.left - pixels(width)) / 2;
        let y = work.top + from_top.max(0);
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: the window handle came from the UI toolkit.
        unsafe { SetWindowPos(hwnd(window), None, x, y, 0, 0, flags) }.ok()
    }

    /// Puts a window of this logical width at the top of a screen, in the middle.
    pub fn place_at_top(window: Handle, width: f32, screen: Screen) -> Option<()> {
        let mut spot = POINT::default();
        // SAFETY: the output is writable, and the window handle came from the UI toolkit. The main
        // screen starts at zero.
        let monitor = unsafe {
            if screen == Screen::WithCursor {
                GetCursorPos(&raw mut spot).ok()?;
            }
            if screen == Screen::Same {
                MonitorFromWindow(hwnd(window), MONITOR_DEFAULTTOPRIMARY)
            } else {
                MonitorFromPoint(spot, MONITOR_DEFAULTTOPRIMARY)
            }
        };
        let (work, scale) = work_area(monitor)?;
        let x = work.left + (work.right - work.left - (width * scale).round() as i32) / 2;
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: the window handle came from the UI toolkit.
        unsafe { SetWindowPos(hwnd(window), None, x, work.top, 0, 0, flags) }.ok()
    }

    /// Shows a window without taking the keyboard away from another one.
    pub fn show(window: Handle) {
        // SAFETY: the window handle came from the UI toolkit. This returns whether it was visible.
        unsafe { ShowWindow(hwnd(window), SW_SHOWNOACTIVATE) }
            .ok()
            .ok();
    }

    pub fn hide(window: Handle) {
        // SAFETY: the window handle came from the UI toolkit. This returns whether it was visible.
        unsafe { ShowWindow(hwnd(window), SW_HIDE) }.ok().ok();
    }

    /// Shows only this part of the window. Clicks anywhere else reach what is behind it.
    pub fn limit_to(window: Handle, area: Area) -> bool {
        let window = hwnd(window);
        // SAFETY: the window handle came from the UI toolkit. Windows owns the region once it
        // accepted it, and it is deleted here otherwise.
        unsafe {
            let scale = GetDpiForWindow(window) as f32 / NORMAL_DPI;
            let start = |logical: f32| (logical * scale).floor() as i32;
            let end = |logical: f32| (logical * scale).ceil() as i32;
            let region = CreateRectRgn(
                start(area.x),
                start(area.y),
                end(area.x + area.width),
                end(area.y + area.height),
            );
            let is_set = SetWindowRgn(window, Some(region), true) != 0;
            if !is_set {
                DeleteObject(region.into()).ok().ok();
            }
            is_set
        }
    }

    /// Returns when the screen starts to show the next picture.
    pub fn wait_for_screen() {
        // SAFETY: takes no arguments.
        if unsafe { DwmFlush() }.is_err() {
            thread::sleep(Duration::from_millis(16));
        }
    }

    /// The free area of a screen in pixels, and how much things are enlarged on it.
    pub(crate) fn work_area(monitor: HMONITOR) -> Option<(RECT, f32)> {
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut ignored) = (0, 0);
        // SAFETY: all outputs are writable and correctly sized.
        unsafe {
            GetMonitorInfoW(monitor, &raw mut info).ok().ok()?;
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut ignored).ok()?;
        }
        Some((info.rcWork, dpi as f32 / NORMAL_DPI))
    }

    /// Gives the window the keyboard. Windows allows this right after the hotkey was pressed.
    pub fn activate(window: Handle) -> bool {
        // SAFETY: the window handle came from the UI toolkit.
        unsafe { SetForegroundWindow(hwnd(window)) }.as_bool()
    }

    /// Shows the program's own icon in the title bar.
    pub fn set_app_icon(window: Handle) {
        let icon = LPARAM(crate::desktop::app_icon().0 as isize);
        for size in [ICON_SMALL, ICON_BIG] {
            let size = WPARAM(size as usize);
            // SAFETY: the window handle came from the UI toolkit and the icon is never destroyed.
            unsafe { SendMessageW(hwnd(window), WM_SETICON, Some(size), Some(icon)) };
        }
    }

    pub(crate) fn hwnd(window: Handle) -> HWND {
        HWND(window.0 as *mut c_void)
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Area, Handle, Screen};
    use std::thread;
    use std::time::Duration;
    use winfinite_theme::Surface;

    pub fn apply_surface(_: Handle, _: Surface, _: bool, _: f32) -> bool {
        false
    }

    pub fn place_under_cursor(_: Handle, _: f32, _: f32) -> Option<()> {
        None
    }

    pub fn place_at_top(_: Handle, _: f32, _: Screen) -> Option<()> {
        None
    }

    pub fn show(_: Handle) {}

    pub fn hide(_: Handle) {}

    pub fn float(_: Handle) -> bool {
        false
    }

    pub fn pin(_: Handle) -> bool {
        false
    }

    pub fn limit_to(_: Handle, _: Area) -> bool {
        false
    }

    pub fn wait_for_screen() {
        thread::sleep(Duration::from_millis(16));
    }

    pub fn activate(_: Handle) -> bool {
        false
    }

    pub fn remove_buttons(_: Handle) -> bool {
        false
    }

    pub fn set_app_icon(_: Handle) {}
}
