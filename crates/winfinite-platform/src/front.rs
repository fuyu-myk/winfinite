//! Tells the desktop and programs apart.

/// What a window in front means.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) enum Kind {
    Desktop,
    App,
    /// The taskbar, Start, the task switcher and the like. They come and go above either.
    Shell,
}

/// Windows shows the icons in either of these.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn is_desktop(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW")
}

#[cfg_attr(not(windows), allow(dead_code))]
fn kind(class: &str, program: &str) -> Kind {
    const SHELL_CLASSES: [&str; 10] = [
        "Shell_TrayWnd",
        "Shell_SecondaryTrayWnd",
        "NotifyIconOverflowWindow",
        "TopLevelWindowForOverflowXamlIsland",
        "XamlExplorerHostIslandWindow",
        "XamlExplorerHostIslandWindow_WASDK",
        "MultitaskingViewFrame",
        "ForegroundStaging",
        "TaskListThumbnailWnd",
        "#32768",
    ];
    const SHELL_PROGRAMS: [&str; 4] = [
        "StartMenuExperienceHost.exe",
        "SearchHost.exe",
        "ShellExperienceHost.exe",
        "ShellHost.exe",
    ];
    let program = program.rsplit('\\').next().unwrap_or(program);
    if is_desktop(class) {
        Kind::Desktop
    } else if class.is_empty()
        || SHELL_CLASSES.contains(&class)
        || SHELL_PROGRAMS
            .iter()
            .any(|shell| shell.eq_ignore_ascii_case(program))
    {
        Kind::Shell
    } else {
        Kind::App
    }
}

#[cfg(windows)]
pub(crate) use system::{class_of, first_app, front, is_open_app, is_part_of_shell, program_of};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Kind, kind};
    use std::ffi::c_void;
    use windows::Win32::Foundation::{CloseHandle, HANDLE, HWND, LPARAM};
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
        QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, GWL_EXSTYLE, GetClassNameW, GetForegroundWindow, GetWindowLongPtrW,
        GetWindowThreadProcessId, IsIconic, IsWindowVisible, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    };
    use windows::core::{BOOL, PWSTR};

    /// The window in front and whether it is a program instead of the desktop. Nothing if that
    /// can't be told, such as while Start is open above a program.
    pub fn front() -> Option<(HWND, bool)> {
        // SAFETY: takes no arguments.
        let window = unsafe { GetForegroundWindow() };
        let kind = if !is_own(window) {
            kind_of(window)
        } else if is_minimised(window) {
            Kind::Shell
        } else {
            return None;
        };
        let is_app = match kind {
            Kind::Desktop => false,
            Kind::App if is_minimised(window) => is_any_app_open(),
            Kind::App => true,
            // After the last program was minimised, the taskbar can stay in front.
            Kind::Shell if is_any_app_open() => return None,
            Kind::Shell => false,
        };
        Some((window, is_app))
    }

    fn is_own(window: HWND) -> bool {
        let mut process = 0;
        // SAFETY: the output is writable.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut process));
            process == GetCurrentProcessId()
        }
    }

    fn is_minimised(window: HWND) -> bool {
        // SAFETY: a window that is gone isn't minimised.
        unsafe { IsIconic(window) }.as_bool()
    }

    fn kind_of(window: HWND) -> Kind {
        kind(&class_of(window), &program_of(window).unwrap_or_default())
    }

    pub fn is_part_of_shell(window: HWND) -> bool {
        kind_of(window) == Kind::Shell
    }

    pub fn class_of(window: HWND) -> String {
        let mut class = [0; 256];
        // SAFETY: the output is writable. A window that is gone has no class.
        let length = unsafe { GetClassNameW(window, &mut class) };
        String::from_utf16_lossy(&class[..usize::try_from(length).unwrap_or(0)])
    }

    /// The full path of the program that a window belongs to.
    pub fn program_of(window: HWND) -> Option<String> {
        let mut process = 0;
        let mut name = [0u16; 1024];
        let mut len = name.len() as u32;
        // SAFETY: the outputs are writable. The process is only opened to ask for its name.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut process));
            let handle: HANDLE =
                OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
            let text = PWSTR(name.as_mut_ptr());
            let result = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, text, &raw mut len);
            CloseHandle(handle).ok()?;
            result.ok()?;
        }
        Some(String::from_utf16_lossy(&name[..len as usize]))
    }

    fn is_any_app_open() -> bool {
        first_app().is_some()
    }

    /// The program that is above all others.
    pub fn first_app() -> Option<HWND> {
        let mut found = None;
        // SAFETY: `visit` only uses the pointer to `found` while this call runs. It returns an
        // error when `visit` stops early, which is no failure.
        unsafe { EnumWindows(Some(visit), LPARAM(&raw mut found as isize)) }.ok();
        found
    }

    extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
        let is_app = is_open_app(window);
        if is_app {
            // SAFETY: points to the variable of the caller, which waits for this.
            unsafe { *(found.0 as *mut Option<HWND>) = Some(window) };
        }
        BOOL::from(!is_app)
    }

    pub fn is_open_app(window: HWND) -> bool {
        is_shown(window) && kind_of(window) == Kind::App
    }

    fn is_shown(window: HWND) -> bool {
        let mut cloaked = 0_u32;
        // SAFETY: the output is writable and correctly sized.
        unsafe {
            if !IsWindowVisible(window).as_bool() || is_minimised(window) {
                return false;
            }
            let size = size_of::<u32>() as u32;
            let output = (&raw mut cloaked).cast::<c_void>();
            // Windows on other virtual desktops and suspended apps count as visible otherwise.
            DwmGetWindowAttribute(window, DWMWA_CLOAKED, output, size).ok();
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            cloaked == 0 && style & (WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE).0 == 0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_are_told_apart() {
        let start = r"C:\Windows\SystemApps\x\StartMenuExperienceHost.exe";
        let cases = [
            ("Progman", r"C:\Windows\explorer.exe", Kind::Desktop),
            ("WorkerW", r"C:\Windows\explorer.exe", Kind::Desktop),
            ("Shell_TrayWnd", r"C:\Windows\explorer.exe", Kind::Shell),
            ("Windows.UI.Core.CoreWindow", start, Kind::Shell),
            ("", "", Kind::Shell),
            ("CabinetWClass", r"C:\Windows\explorer.exe", Kind::App),
            ("Chrome_WidgetWin_1", r"C:\a\chrome.exe", Kind::App),
            ("ApplicationFrameWindow", "", Kind::App),
            // Nobody sees the desktop behind the lock screen.
            ("Windows.UI.Core.CoreWindow", "LockApp.exe", Kind::App),
        ];
        for (class, program, expected) in cases {
            assert_eq!(kind(class, program), expected, "{class}");
        }
    }
}
