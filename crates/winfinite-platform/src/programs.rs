//! The open windows as a taskbar lists them, and the programs that they belong to.

use crate::shell::{Action, ShellError, perform};
use crate::window::Handle;
use std::path::{Path, PathBuf};

/// What tells one program from another.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Program {
    /// What Windows knows it by. Not every program has one.
    pub id: Option<String>,
    /// Its file. Empty if that isn't known.
    pub path: String,
}

/// A window that belongs on a taskbar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Window {
    pub handle: Handle,
    pub program: Program,
}

/// A program that was pinned to Windows' taskbar.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Pinned {
    pub name: String,
    pub program: Program,
    pub link: PathBuf,
}

impl Program {
    pub fn is_known(&self) -> bool {
        self.id.is_some() || !self.path.is_empty()
    }

    /// Whether both share a button. A web app has the file of its browser but an id of its own.
    pub fn is_same(&self, other: &Program) -> bool {
        match (&self.id, &other.id) {
            (Some(id), Some(other)) => id.eq_ignore_ascii_case(other),
            _ => !self.path.is_empty() && home(&self.path) == home(&other.path),
        }
    }

    /// Whether Windows uses this id for it, for example in a notification.
    pub fn has_id(&self, id: &str) -> bool {
        self.id
            .as_deref()
            .is_some_and(|own| own.eq_ignore_ascii_case(id))
            || (id.eq_ignore_ascii_case(EXPLORER_ID) && self.is_same(&explorer()))
    }
}

const EXPLORER_ID: &str = "Microsoft.Windows.Explorer";
const MOST_LETTERS: usize = 260;

/// File Explorer, whose windows don't tell its id.
pub fn explorer() -> Program {
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| r"C:\Windows".to_owned());
    Program {
        id: None,
        path: format!(r"{windows}\explorer.exe"),
    }
}

/// The part of the path that stays the same with updates. Some programs live in a new folder for
/// every version, beside the one that starts them.
fn home(path: &str) -> String {
    let path = path.to_lowercase();
    let mut parts: Vec<&str> = path.split('\\').collect();
    let is_version = |folder: &str| {
        folder
            .strip_prefix("app-")
            .is_some_and(|version| version.starts_with(|c: char| c.is_ascii_digit()))
    };
    let count = parts.len();
    if count > 2 && is_version(parts[count - 2]) {
        parts.truncate(count - 2);
    } else if count > 1 && parts[count - 1] == "update.exe" {
        parts.truncate(count - 1);
    }
    parts.join("\\")
}

/// Starts the program, or opens another window of it. Can take a while, so call it on a background
/// thread.
pub fn start(program: &Program, link: Option<&Path>) -> Result<(), ShellError> {
    let mut result = Err(ShellError::Failed(std::io::ErrorKind::NotFound.into()));
    for action in ways_to_start(program, link) {
        result = perform(&action);
        if !matches!(result, Err(ShellError::Failed(_))) {
            break;
        }
    }
    result
}

/// The best one first.
fn ways_to_start(program: &Program, link: Option<&Path>) -> Vec<Action> {
    let link = link.filter(|link| link.is_file());
    let link = link.map(|link| Action::Open(link.to_owned()));
    let app = program.id.clone().map(Action::LaunchApp);
    let file = Some(Path::new(&program.path)).filter(|path| path.is_absolute());
    let file = file.map(|path| Action::Open(path.to_owned()));
    link.into_iter().chain(app).chain(file).collect()
}

/// What decides whether a window gets a button.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
#[expect(
    clippy::struct_excessive_bools,
    reason = "these are what Windows tells"
)]
struct Traits {
    is_visible: bool,
    /// On another virtual desktop, or an app that is asleep.
    is_cloaked: bool,
    has_owner: bool,
    is_tool: bool,
    /// It wants a button in any case.
    is_app: bool,
    /// Start, search and other parts of Windows.
    is_part_of_windows: bool,
    /// It took its button away.
    is_withdrawn: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
fn belongs_on_taskbar(window: Traits) -> bool {
    window.is_visible
        && !window.is_cloaked
        && !window.is_part_of_windows
        && !window.is_withdrawn
        && (window.is_app || (!window.has_owner && !window.is_tool))
}

/// Text of other programs, made fit for one line.
#[cfg_attr(not(windows), allow(dead_code))]
fn tidy(text: &str) -> String {
    text.chars()
        .filter(|c| !c.is_control())
        .take(MOST_LETTERS)
        .collect::<String>()
        .trim()
        .to_owned()
}

pub use system::{
    bring_to_front, close, is_minimised, minimise, name_of, open, pinned_to_taskbar, title,
};
#[cfg(windows)]
pub(crate) use system::{is_own_without_buttons, root_owner};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{EXPLORER_ID, Pinned, Program, Traits, Window, belongs_on_taskbar, tidy};
    use crate::apps::icon_path;
    use crate::com::{Com, take_string};
    use crate::front::{class_of, program_of};
    use crate::window::{Handle, hwnd};
    use std::ffi::c_void;
    use std::path::{Path, PathBuf};
    use windows::Win32::Foundation::{
        CloseHandle, ERROR_SUCCESS, HWND, LPARAM, PROPERTYKEY, WPARAM,
    };
    use windows::Win32::Graphics::Dwm::{DWMWA_CLOAKED, DwmGetWindowAttribute};
    use windows::Win32::Storage::EnhancedStorage::{
        PKEY_AppUserModel_ID, PKEY_FileDescription, PKEY_Link_TargetParsingPath,
    };
    use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
    use windows::Win32::System::Threading::{OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    use windows::Win32::UI::Shell::PropertiesSystem::{
        IPropertyStore, SHGetPropertyStoreForWindow,
    };
    use windows::Win32::UI::Shell::{
        IShellItem2, SHCreateItemFromParsingName, SIGDN_NORMALDISPLAY,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        EnumWindows, FindWindowExW, GA_ROOTOWNER, GW_OWNER, GWL_EXSTYLE, GWL_STYLE, GetAncestor,
        GetLastActivePopup, GetPropW, GetWindow, GetWindowLongPtrW, GetWindowTextLengthW,
        GetWindowThreadProcessId, InternalGetWindowText, IsIconic, IsWindowVisible, PostMessageW,
        SC_CLOSE, SW_MINIMIZE, SW_RESTORE, SetForegroundWindow, ShowWindowAsync, WM_SYSCOMMAND,
        WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_SYSMENU,
    };
    use windows::core::{BOOL, BSTR, HSTRING, PWSTR, w};

    const MOST_WINDOWS: usize = 500;
    const MOST_PINS: usize = 60;
    /// The longest id that Windows allows, and its end.
    const ID_LENGTH: usize = 131;

    /// The windows that belong on a taskbar, the oldest handle first. Needs COM on this thread.
    pub fn open() -> Vec<Window> {
        let mut found: Vec<HWND> = Vec::new();
        // SAFETY: `visit` only uses the pointer to `found` while this call runs.
        unsafe { EnumWindows(Some(visit), LPARAM(&raw mut found as isize)) }.ok();
        found
            .into_iter()
            .filter(|window| belongs_on_taskbar(traits(*window)))
            .take(MOST_WINDOWS)
            .map(|window| Window {
                handle: Handle(window.0 as isize),
                program: program(window),
            })
            .collect()
    }

    extern "system" fn visit(window: HWND, found: LPARAM) -> BOOL {
        // SAFETY: a window that is gone isn't visible. The pointer leads to the list of the
        // caller, which waits for this.
        unsafe {
            if IsWindowVisible(window).as_bool() {
                (*(found.0 as *mut Vec<HWND>)).push(window);
            }
        }
        true.into()
    }

    fn traits(window: HWND) -> Traits {
        // SAFETY: only asks about the window. One that is gone isn't visible any more.
        unsafe {
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            let has = |part: u32| style & part != 0;
            Traits {
                is_visible: IsWindowVisible(window).as_bool(),
                is_cloaked: is_cloaked(window),
                has_owner: GetWindow(window, GW_OWNER).is_ok(),
                is_tool: has(WS_EX_TOOLWINDOW.0) || has(WS_EX_NOACTIVATE.0),
                is_app: has(WS_EX_APPWINDOW.0),
                is_part_of_windows: matches!(
                    class_of(window).as_str(),
                    "Windows.UI.Core.CoreWindow" | "Progman" | "WorkerW"
                ),
                is_withdrawn: !GetPropW(window, w!("ITaskList_Deleted")).is_invalid()
                    || is_own_without_buttons(window),
            }
        }
    }

    /// Our own windows ask Explorer for no button on the taskbar, which fails while it isn't
    /// running. All of them have a title bar as their style, but only real ones keep its buttons.
    pub fn is_own_without_buttons(window: HWND) -> bool {
        let mut process = 0;
        // SAFETY: the output is writable. A window that is gone belongs to no process.
        let style = unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut process));
            GetWindowLongPtrW(window, GWL_STYLE) as u32
        };
        process == std::process::id() && style & WS_SYSMENU.0 == 0
    }

    fn is_cloaked(window: HWND) -> bool {
        let mut cloaked = 0_u32;
        let output = (&raw mut cloaked).cast::<c_void>();
        // SAFETY: the output is writable and correctly sized.
        unsafe { DwmGetWindowAttribute(window, DWMWA_CLOAKED, output, size_of::<u32>() as u32) }
            .ok();
        cloaked != 0
    }

    fn program(window: HWND) -> Program {
        // The frame of a packaged app belongs to Windows. The app itself is inside of it.
        let inside = if class_of(window) == "ApplicationFrameWindow" {
            // SAFETY: the name is a constant.
            unsafe { FindWindowExW(Some(window), None, w!("Windows.UI.Core.CoreWindow"), None) }
                .ok()
        } else {
            None
        };
        let window = inside.unwrap_or(window);
        let id = chosen_id(window).or_else(|| package_id(window));
        Program {
            id: id.filter(|id| !id.eq_ignore_ascii_case(EXPLORER_ID)),
            path: program_of(window).unwrap_or_default(),
        }
    }

    /// The id that a window chose for itself.
    fn chosen_id(window: HWND) -> Option<String> {
        // SAFETY: COM is ready on this thread, and the key is a valid constant.
        let value = unsafe {
            let store: IPropertyStore = SHGetPropertyStoreForWindow(window).ok()?;
            store.GetValue(&PKEY_AppUserModel_ID).ok()?
        };
        let id = tidy(&String::from_utf16_lossy(&BSTR::try_from(&value).ok()?));
        (!id.is_empty()).then_some(id)
    }

    fn package_id(window: HWND) -> Option<String> {
        let mut process = 0;
        let mut id = [0_u16; ID_LENGTH];
        let mut length = ID_LENGTH as u32;
        // SAFETY: the outputs are writable, and `length` tells the size of `id`. The process is
        // only opened to ask for its id, and its handle is closed once.
        unsafe {
            GetWindowThreadProcessId(window, Some(&raw mut process));
            let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process).ok()?;
            let text = PWSTR(id.as_mut_ptr());
            let result = GetApplicationUserModelId(handle, &raw mut length, Some(text));
            CloseHandle(handle).ok()?;
            if result != ERROR_SUCCESS {
                return None;
            }
        }
        let end = id.iter().position(|unit| *unit == 0)?;
        Some(tidy(&String::from_utf16_lossy(&id[..end])))
    }

    /// The window that a dialog belongs to in the end.
    pub fn root_owner(window: HWND) -> HWND {
        // SAFETY: a window that is gone has no owner.
        unsafe { GetAncestor(window, GA_ROOTOWNER) }
    }

    pub fn title(window: Handle) -> String {
        let window = hwnd(window);
        // SAFETY: the output is writable. This doesn't wait for the other program.
        unsafe {
            let length = usize::try_from(GetWindowTextLengthW(window)).unwrap_or(0);
            let mut text = vec![0; length.min(super::MOST_LETTERS) + 1];
            let length = InternalGetWindowText(window, &mut text);
            tidy(&String::from_utf16_lossy(
                &text[..usize::try_from(length).unwrap_or(0)],
            ))
        }
    }

    pub fn is_minimised(window: Handle) -> bool {
        // SAFETY: a window that is gone isn't minimised.
        unsafe { IsIconic(hwnd(window)) }.as_bool()
    }

    /// Works while this program was the last one to be clicked.
    pub fn bring_to_front(window: Handle) -> bool {
        let window = hwnd(window);
        // SAFETY: both only ask Windows, which refuses windows that are gone. A dialog of the
        // window takes the keyboard in its place.
        unsafe {
            if IsIconic(window).as_bool() {
                ShowWindowAsync(window, SW_RESTORE).ok().ok();
            }
            SetForegroundWindow(GetLastActivePopup(window)).as_bool()
        }
    }

    pub fn minimise(window: Handle) {
        // SAFETY: only asks. A program that hangs does it later.
        unsafe { ShowWindowAsync(hwnd(window), SW_MINIMIZE) }
            .ok()
            .ok();
    }

    /// As the button in the corner does. The program may ask whether to save.
    pub fn close(window: Handle) {
        let close = WPARAM(SC_CLOSE as usize);
        // SAFETY: the message carries no pointers.
        unsafe { PostMessageW(Some(hwnd(window)), WM_SYSCOMMAND, close, LPARAM(0)) }.ok();
    }

    /// The name for people. Can take a while, so call it on a background thread.
    pub fn name_of(program: &Program) -> Option<String> {
        let _com = Com::start().ok()?;
        let app = program.id.as_deref().and_then(|id| {
            let item = item(&icon_path(id))?;
            // SAFETY: the string is owned by the caller.
            Some(take_string(
                unsafe { item.GetDisplayName(SIGDN_NORMALDISPLAY) }.ok()?,
            ))
        });
        app.or_else(|| text(&item(Path::new(&program.path))?, &PKEY_FileDescription))
            .map(|name| tidy(&name))
            .filter(|name| !name.is_empty())
    }

    fn item(path: &Path) -> Option<IShellItem2> {
        // SAFETY: COM is ready on this thread, and the name is null-terminated.
        unsafe { SHCreateItemFromParsingName(&HSTRING::from(path), None) }.ok()
    }

    fn text(item: &IShellItem2, key: &PROPERTYKEY) -> Option<String> {
        // SAFETY: the key is valid, and the string is owned by the caller.
        let text = take_string(unsafe { item.GetString(key) }.ok()?);
        (!text.is_empty()).then_some(text)
    }

    /// Windows keeps a link for every program that was pinned by hand. It doesn't tell their
    /// order. Can take a while, so call it on a background thread.
    pub fn pinned_to_taskbar() -> Vec<Pinned> {
        let Ok(_com) = Com::start() else {
            return Vec::new();
        };
        let folder = std::env::var_os("APPDATA").map(|folder| {
            PathBuf::from(folder)
                .join(r"Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar")
        });
        let mut links: Vec<PathBuf> = folder
            .and_then(|folder| std::fs::read_dir(folder).ok())
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.extension()
                    .is_some_and(|kind| kind.eq_ignore_ascii_case("lnk"))
            })
            .take(MOST_PINS)
            .collect();
        links.sort_by_cached_key(|link| {
            std::fs::metadata(link).and_then(|data| data.created()).ok()
        });
        links.into_iter().filter_map(pinned).collect()
    }

    fn pinned(link: PathBuf) -> Option<Pinned> {
        let item = item(&link)?;
        let id = text(&item, &PKEY_AppUserModel_ID).map(|id| tidy(&id));
        let target = text(&item, &PKEY_Link_TargetParsingPath).unwrap_or_default();
        let program = if id
            .as_deref()
            .is_some_and(|id| id.eq_ignore_ascii_case(EXPLORER_ID))
        {
            super::explorer()
        } else {
            Program {
                id,
                path: tidy(&target),
            }
        };
        let name = tidy(&link.file_stem()?.to_string_lossy());
        program.is_known().then_some(Pinned {
            name,
            program,
            link,
        })
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Pinned, Program, Window};
    use crate::window::Handle;

    pub fn open() -> Vec<Window> {
        Vec::new()
    }

    pub fn title(_: Handle) -> String {
        String::new()
    }

    pub fn is_minimised(_: Handle) -> bool {
        false
    }

    pub fn bring_to_front(_: Handle) -> bool {
        false
    }

    pub fn minimise(_: Handle) {}

    pub fn close(_: Handle) {}

    pub fn name_of(_: &Program) -> Option<String> {
        None
    }

    pub fn pinned_to_taskbar() -> Vec<Pinned> {
        Vec::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(id: &str, path: &str) -> Program {
        Program {
            id: (!id.is_empty()).then(|| id.to_owned()),
            path: path.to_owned(),
        }
    }

    #[test]
    fn programs_are_told_apart_by_id_and_then_by_file() {
        let chrome = r"C:\Program Files\Google\chrome.exe";
        let pin = program("Chrome", chrome);
        assert!(pin.is_same(&program("chrome", "")));
        assert!(pin.is_same(&program("", &chrome.to_uppercase())));
        assert!(!pin.is_same(&program("Chrome._crx_mail", chrome)));
        assert!(!program("", "").is_same(&program("", "")));
        assert!(!program("", r"C:\a\a.exe").is_same(&program("", r"C:\a\b.exe")));
    }

    #[test]
    fn a_program_that_updates_itself_stays_the_same() {
        let pin = program("com.squirrel.Chat", r"C:\Users\me\Chat\Update.exe");
        let window = program("", r"C:\Users\me\Chat\app-1.0.9\Chat.exe");
        let newer = program("", r"C:\Users\me\Chat\app-1.1.0\Chat.exe");
        assert!(pin.is_same(&window) && window.is_same(&newer));
        assert!(!pin.is_same(&program("", r"C:\Users\me\Other\app-1.0.9\Chat.exe")));
        assert_eq!(home(r"C:\app-store\a.exe"), r"c:\app-store\a.exe");
    }

    #[test]
    fn ids_of_notifications_find_their_program() {
        assert!(program("Chat", "").has_id("chat"));
        assert!(!program("", r"C:\chat.exe").has_id("chat"));
        assert!(explorer().has_id(EXPLORER_ID));
    }

    #[test]
    fn the_rules_of_the_taskbar() {
        let plain = Traits {
            is_visible: true,
            is_cloaked: false,
            has_owner: false,
            is_tool: false,
            is_app: false,
            is_part_of_windows: false,
            is_withdrawn: false,
        };
        assert!(belongs_on_taskbar(plain));
        let owned = Traits {
            has_owner: true,
            ..plain
        };
        let tool = Traits {
            is_tool: true,
            ..plain
        };
        for window in [owned, tool] {
            assert!(!belongs_on_taskbar(window));
            assert!(belongs_on_taskbar(Traits {
                is_app: true,
                ..window
            }));
        }
        for window in [
            Traits {
                is_visible: false,
                ..plain
            },
            Traits {
                is_cloaked: true,
                ..plain
            },
            Traits {
                is_part_of_windows: true,
                ..plain
            },
            Traits {
                is_withdrawn: true,
                ..plain
            },
        ] {
            let is_app = true;
            assert!(!belongs_on_taskbar(Traits { is_app, ..window }));
        }
    }

    #[test]
    fn a_missing_link_leaves_the_id_and_the_file() {
        let file = std::env::current_exe().unwrap();
        let program = program("Some.App", file.to_str().unwrap());
        let ways = ways_to_start(&program, Some(Path::new("/does/not/exist.lnk")));
        assert_eq!(
            ways,
            [
                Action::LaunchApp("Some.App".to_owned()),
                Action::Open(file.clone())
            ]
        );
        assert_eq!(ways_to_start(&program, Some(&file)).len(), 3);
        assert_eq!(ways_to_start(&self::program("", "notepad.exe"), None), []);
    }

    #[test]
    fn texts_of_other_programs_are_limited() {
        assert_eq!(tidy(" a\u{0}b\nc "), "abc");
        assert_eq!(tidy(&"x".repeat(9000)).len(), MOST_LETTERS);
    }

    #[cfg(windows)]
    #[test]
    fn names_come_from_the_file() {
        assert_eq!(name_of(&explorer()).as_deref(), Some("Windows Explorer"));
        assert_eq!(name_of(&program("", r"C:\does not exist.exe")), None);
    }
}
