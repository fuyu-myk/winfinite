//! Window effects and placement that the UI toolkit doesn't offer.

/// A native window handle: `HWND` on Windows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Handle(pub isize);

pub use system::{activate, apply_surface, place_under_cursor, remove_buttons, set_app_icon};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::Handle;
    use std::ffi::c_void;
    use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Dwm::{
        DWM_SYSTEMBACKDROP_TYPE, DWM_WINDOW_CORNER_PREFERENCE, DWMSBT_MAINWINDOW, DWMSBT_NONE,
        DWMSBT_TRANSIENTWINDOW, DWMWA_SYSTEMBACKDROP_TYPE, DWMWA_USE_IMMERSIVE_DARK_MODE,
        DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND, DWMWCP_ROUND, DWMWCP_ROUNDSMALL,
        DWMWINDOWATTRIBUTE, DwmExtendFrameIntoClientArea, DwmSetWindowAttribute,
    };
    use windows::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows::Win32::UI::Controls::MARGINS;
    use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
    use windows::Win32::UI::Shell::{DefSubclassProc, SetWindowSubclass};
    use windows::Win32::UI::WindowsAndMessaging::{
        GWL_STYLE, GetCursorPos, GetWindowLongPtrW, ICON_BIG, ICON_SMALL, STYLESTRUCT,
        SWP_NOACTIVATE, SWP_NOSIZE, SWP_NOZORDER, SendMessageW, SetForegroundWindow,
        SetWindowLongPtrW, SetWindowPos, WM_SETICON, WM_STYLECHANGING, WS_MAXIMIZEBOX,
        WS_MINIMIZEBOX, WS_SYSMENU,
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
    /// of windows with a material. The UI toolkit asks for them again every time it shows the
    /// window, so the request is changed on its way. Call this on the window's own thread.
    pub fn remove_buttons(window: Handle) -> bool {
        let window = hwnd(window);
        // SAFETY: the window belongs to this thread and `without_buttons` keeps no data.
        unsafe {
            let is_set = SetWindowSubclass(window, Some(without_buttons), 1, 0).as_bool();
            SetWindowLongPtrW(window, GWL_STYLE, GetWindowLongPtrW(window, GWL_STYLE));
            is_set
        }
    }

    unsafe extern "system" fn without_buttons(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
        _: usize,
        _: usize,
    ) -> LRESULT {
        if message == WM_STYLECHANGING && wparam.0 as i32 == GWL_STYLE.0 {
            let buttons = WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX;
            // SAFETY: for this message Windows passes a writable `STYLESTRUCT`.
            unsafe { (*(lparam.0 as *mut STYLESTRUCT)).styleNew &= !buttons.0 };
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
        let mut info = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        let (mut dpi, mut ignored) = (0, 0);
        // SAFETY: all outputs are writable and correctly sized.
        unsafe {
            GetCursorPos(&raw mut cursor).ok()?;
            let monitor = MonitorFromPoint(cursor, MONITOR_DEFAULTTONEAREST);
            GetMonitorInfoW(monitor, &raw mut info).ok().ok()?;
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &raw mut dpi, &raw mut ignored).ok()?;
        }
        let work = info.rcWork;
        let pixels = |logical: f32| (logical * dpi as f32 / NORMAL_DPI) as i32;
        let free = work.bottom - work.top;
        let from_top = ((free as f32 * FROM_TOP) as i32).min(free - pixels(tallest));
        let x = work.left + (work.right - work.left - pixels(width)) / 2;
        let y = work.top + from_top.max(0);
        let flags = SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE;
        // SAFETY: the window handle came from the UI toolkit.
        unsafe { SetWindowPos(hwnd(window), None, x, y, 0, 0, flags) }.ok()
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

    fn hwnd(window: Handle) -> HWND {
        HWND(window.0 as *mut c_void)
    }
}

#[cfg(not(windows))]
mod system {
    use super::Handle;
    use winfinite_theme::Surface;

    pub fn apply_surface(_: Handle, _: Surface, _: bool, _: f32) -> bool {
        false
    }

    pub fn place_under_cursor(_: Handle, _: f32, _: f32) -> Option<()> {
        None
    }

    pub fn activate(_: Handle) -> bool {
        false
    }

    pub fn remove_buttons(_: Handle) -> bool {
        false
    }

    pub fn set_app_icon(_: Handle) {}
}
