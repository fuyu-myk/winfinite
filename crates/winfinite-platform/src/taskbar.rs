//! Hides Windows' taskbar and puts it back. How it was is kept in a file while it is hidden, and a
//! second process restores it if this one ends in any other way than planned.

use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{ChildStdin, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant, SystemTime};

const FILE: &str = "taskbar.toml";
const MOST_BYTES: u64 = 4096;
/// Starts the program as the second process, followed by the number of its owner.
pub const GUARD_FLAG: &str = "--guard-taskbar";
/// Tells that the process between the two has done its part.
const ALONE: &str = "alone";
const READY: u8 = b'r';
/// Explorer needs a while to start again after it was closed.
const PATIENCE: Duration = Duration::from_mins(2);

/// How the taskbar was before.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Before {
    hides_itself: bool,
    /// The window that reserved a part of the screen.
    bar: i64,
    /// Which run of the program hid the taskbar. Zero if nobody knows.
    owner: i64,
}

/// A number that no other run of the program has.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn new_owner() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(1, |time| i64::try_from(time.as_nanos()).unwrap_or(1))
}

/// Hides the taskbar after saving how it was. `bar` is the window that takes its place.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn take_over(folder: &Path, bar: isize, owner: i64) -> io::Result<()> {
    let _lock = system::Lock::take()?;
    let hides_itself = system::hides_itself()?;
    let before = Before {
        // After a crash the file knows better than Windows.
        hides_itself: read(folder)?.map_or(hides_itself, |saved| saved.hides_itself),
        bar: bar as i64,
        owner,
    };
    write(folder, before)?;
    system::hide()
}

#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn is_taken_over(folder: &Path) -> bool {
    path(folder).exists()
}

/// Puts the taskbar back to how it was, if it was hidden. The file stays if that fails.
pub fn restore(folder: &Path) -> io::Result<()> {
    restore_for(folder, None)
}

fn restore_for(folder: &Path, owner: Option<i64>) -> io::Result<()> {
    if !path(folder).try_exists()? {
        return Ok(());
    }
    let _lock = system::Lock::take()?;
    match read(folder)? {
        Some(before) if is_meant(before, owner) => {
            system::restore(before)?;
            fs::remove_file(path(folder))
        }
        _ => Ok(()),
    }
}

/// Whether the second process of this owner may restore it. Another run may have taken over.
fn is_meant(before: Before, owner: Option<i64>) -> bool {
    before.owner == 0 || owner.is_none_or(|owner| owner == before.owner)
}

fn path(folder: &Path) -> PathBuf {
    folder.join(FILE)
}

/// A damaged file still says that the taskbar is hidden.
fn read(folder: &Path) -> io::Result<Option<Before>> {
    let file = match File::open(path(folder)) {
        Ok(file) => file,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
    };
    let mut bytes = Vec::new();
    file.take(MOST_BYTES).read_to_end(&mut bytes)?;
    let before = str::from_utf8(&bytes)
        .ok()
        .and_then(|text| toml::from_str(text).ok());
    Ok(Some(before.unwrap_or_default()))
}

fn write(folder: &Path, before: Before) -> io::Result<()> {
    fs::create_dir_all(folder)?;
    let text = toml::to_string(&before).map_err(io::Error::other)?;
    let new = folder.join("taskbar.new");
    let mut file = File::create(&new)?;
    file.write_all(text.as_bytes())?;
    file.sync_all()?;
    drop(file);
    fs::rename(new, path(folder))
}

/// The second process. It restores the taskbar once this value is gone, whatever ended it.
pub(crate) struct Guard {
    _pipe: ChildStdin,
}

impl Guard {
    /// Returns once the second process is ready.
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn start(owner: i64) -> io::Result<Guard> {
        let missing = || io::Error::other("the second process has no pipes");
        // Task Manager can end a process with everything that it started. So another one in
        // between starts the second process, and ends.
        let mut between = Command::new(std::env::current_exe()?)
            .args([GUARD_FLAG, &owner.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let pipe = between.stdin.take().ok_or_else(missing)?;
        let mut answer = [0];
        between
            .stdout
            .take()
            .ok_or_else(missing)?
            .read_exact(&mut answer)?;
        between.wait()?;
        Ok(Guard { _pipe: pipe })
    }
}

/// Runs as the second process, or as the one in between. `arguments` are those of the program.
pub fn guard(folder: &Path, arguments: &[String]) -> io::Result<()> {
    let owner = arguments
        .iter()
        .skip_while(|argument| *argument != GUARD_FLAG)
        .nth(1)
        .and_then(|owner| owner.parse().ok())
        .ok_or(io::ErrorKind::InvalidInput)?;
    if !arguments.iter().any(|argument| argument == ALONE) {
        return Command::new(std::env::current_exe()?)
            .args([GUARD_FLAG, &i64::to_string(&owner), ALONE])
            .stderr(Stdio::null())
            .spawn()
            .map(drop);
    }
    system::be_found()?;
    let mut answer = io::stdout();
    answer.write_all(&[READY])?;
    answer.flush()?;
    // Nothing is ever sent. The end comes when the first process has closed its side, and an
    // error means the same.
    io::copy(&mut io::stdin(), &mut io::sink()).ok();
    restore_patiently(folder, owner)
}

fn restore_patiently(folder: &Path, owner: i64) -> io::Result<()> {
    const PAUSE: Duration = Duration::from_millis(500);
    // The taskbar would show for a moment at the next start otherwise.
    while system::is_shutting_down() {
        thread::sleep(PAUSE);
    }
    let end = Instant::now() + PATIENCE;
    loop {
        match restore_for(folder, Some(owner)) {
            Err(_) if Instant::now() < end => thread::sleep(PAUSE),
            result => return result,
        }
    }
}

pub use system::wait_for_guard;
#[cfg(windows)]
pub(crate) use system::{hide_windows, is_shutting_down, is_taskbar, main_taskbar};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::Before;
    use crate::front::class_of;
    use std::io;
    use std::thread;
    use std::time::Duration;
    use windows::Win32::Foundation::{
        CloseHandle, HANDLE, HWND, LPARAM, LRESULT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{
        CreateMutexW, OpenProcess, PROCESS_SYNCHRONIZE, ReleaseMutex, WaitForSingleObject,
    };
    use windows::Win32::UI::Shell::{
        ABM_GETSTATE, ABM_REMOVE, ABM_SETSTATE, ABS_ALWAYSONTOP, ABS_AUTOHIDE, APPBARDATA,
        SHAppBarMessage,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, FindWindowExW, FindWindowW, GetSystemMetrics,
        GetWindowThreadProcessId, HWND_MESSAGE, IsWindowVisible, RegisterClassW, SM_SHUTTINGDOWN,
        SW_HIDE, SW_SHOWNA, ShowWindow, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
    };
    use windows::core::{PCWSTR, w};

    const MAIN: PCWSTR = w!("Shell_TrayWnd");
    const SECONDARY: PCWSTR = w!("Shell_SecondaryTrayWnd");
    const GUARD: PCWSTR = w!("WinFiniteTaskbarGuard");
    const MUTEX: PCWSTR = w!(r"Local\WinFiniteTaskbar");
    const LOCK_TIMEOUT_MS: u32 = 10_000;
    const GUARD_TIMEOUT_MS: u32 = 15_000;
    /// Windows never has more screens than this.
    const MOST_TASKBARS: usize = 64;
    const TRIES: u32 = 30;
    const PAUSE: Duration = Duration::from_millis(100);

    /// Only one process at a time changes the taskbar and its file.
    pub struct Lock(HANDLE);

    impl Lock {
        pub fn take() -> io::Result<Lock> {
            // SAFETY: the name is a constant, and `Lock` closes the handle once.
            unsafe {
                let lock = Lock(CreateMutexW(None, false, MUTEX)?);
                match WaitForSingleObject(lock.0, LOCK_TIMEOUT_MS) {
                    WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(lock),
                    _ => Err(io::ErrorKind::TimedOut.into()),
                }
            }
        }
    }

    impl Drop for Lock {
        fn drop(&mut self) {
            // SAFETY: the handle belongs to this value. After a timeout there is nothing to
            // release, and that only returns an error.
            unsafe {
                ReleaseMutex(self.0).ok();
                CloseHandle(self.0).ok();
            }
        }
    }

    pub fn main_taskbar() -> Option<HWND> {
        // SAFETY: the name is a constant.
        unsafe { FindWindowW(MAIN, None) }.ok()
    }

    pub fn is_taskbar(window: HWND) -> bool {
        matches!(
            class_of(window).as_str(),
            "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        )
    }

    /// The taskbars of all screens. None while Explorer isn't running.
    fn taskbars() -> Vec<HWND> {
        // SAFETY: the name is a constant. A window that is gone ends the walk.
        let next =
            |after: Option<HWND>| unsafe { FindWindowExW(None, after, SECONDARY, None) }.ok();
        let others = std::iter::successors(next(None), |window| next(Some(*window)));
        main_taskbar()
            .into_iter()
            .chain(others.take(MOST_TASKBARS))
            .collect()
    }

    fn ask(message: u32, window: HWND, value: u32) -> usize {
        let mut data = APPBARDATA {
            cbSize: size_of::<APPBARDATA>() as u32,
            hWnd: window,
            lParam: LPARAM(value as isize),
            ..Default::default()
        };
        // SAFETY: `data` is initialized and writable.
        unsafe { SHAppBarMessage(message, &raw mut data) }
    }

    /// Fails while there is no taskbar.
    pub fn hides_itself() -> io::Result<bool> {
        main_taskbar().ok_or(io::ErrorKind::NotFound)?;
        Ok(ask(ABM_GETSTATE, HWND::default(), 0) & ABS_AUTOHIDE as usize != 0)
    }

    fn set_hides_itself(hides_itself: bool) {
        let state = if hides_itself {
            ABS_AUTOHIDE
        } else {
            ABS_ALWAYSONTOP
        };
        ask(ABM_SETSTATE, main_taskbar().unwrap_or_default(), state);
    }

    /// Hidden windows alone would keep their part of the screen, and show again at the next start.
    pub fn hide() -> io::Result<()> {
        set_hides_itself(true);
        hide_windows();
        if hides_itself()? {
            Ok(())
        } else {
            Err(io::Error::other("Windows keeps its taskbar"))
        }
    }

    pub fn hide_windows() {
        for window in taskbars() {
            show(window, false);
        }
    }

    fn is_visible(window: HWND) -> bool {
        // SAFETY: a window that is gone isn't visible.
        unsafe { IsWindowVisible(window) }.as_bool()
    }

    fn show(window: HWND, is_shown: bool) {
        if is_visible(window) != is_shown {
            let command = if is_shown { SW_SHOWNA } else { SW_HIDE };
            // SAFETY: asks Explorer to show or hide its window. This returns how it was.
            unsafe { ShowWindow(window, command) }.ok().ok();
        }
    }

    pub fn restore(before: Before) -> io::Result<()> {
        if before.bar != 0 {
            ask(ABM_REMOVE, HWND(before.bar as isize as *mut _), 0);
        }
        for _ in 0..TRIES {
            let taskbars = taskbars();
            taskbars.iter().for_each(|window| show(*window, true));
            if hides_itself()? != before.hides_itself {
                set_hides_itself(before.hides_itself);
            } else if taskbars.iter().all(|window| is_visible(*window)) {
                return Ok(());
            }
            thread::sleep(PAUSE);
        }
        Err(io::Error::other("Windows doesn't show its taskbar"))
    }

    pub fn is_shutting_down() -> bool {
        // SAFETY: takes no pointers.
        unsafe { GetSystemMetrics(SM_SHUTTINGDOWN) != 0 }
    }

    /// Makes a window that marks this process as the second one. It is never shown and gets no
    /// messages.
    pub fn be_found() -> io::Result<()> {
        // SAFETY: the class lives as long as the program, and Windows removes the window with it.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: GetModuleHandleW(None)?.into(),
                lpszClassName: GUARD,
                ..Default::default()
            };
            RegisterClassW(&raw const class);
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                GUARD,
                PCWSTR::null(),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(class.hInstance),
                None,
            )?;
        }
        Ok(())
    }

    extern "system" fn on_message(
        window: HWND,
        message: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        // SAFETY: passes on exactly what Windows sent.
        unsafe { DefWindowProcW(window, message, wparam, lparam) }
    }

    /// Waits until the second process has done its work, so that its file is free.
    pub fn wait_for_guard() -> io::Result<()> {
        // SAFETY: the name is a constant, the output is writable, and the handle is closed once.
        unsafe {
            let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), None, GUARD, None) else {
                return Ok(());
            };
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&raw mut process));
            // It may have ended in the meantime.
            let Ok(handle) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) else {
                return Ok(());
            };
            let result = WaitForSingleObject(handle, GUARD_TIMEOUT_MS);
            CloseHandle(handle)?;
            match result {
                WAIT_OBJECT_0 => Ok(()),
                _ => Err(io::ErrorKind::TimedOut.into()),
            }
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::Before;
    use std::io;

    pub struct Lock;

    impl Lock {
        pub fn take() -> io::Result<Lock> {
            Ok(Lock)
        }
    }

    pub fn hides_itself() -> io::Result<bool> {
        Ok(false)
    }

    pub fn hide() -> io::Result<()> {
        Ok(())
    }

    pub fn restore(_: Before) -> io::Result<()> {
        Ok(())
    }

    pub fn is_shutting_down() -> bool {
        false
    }

    pub fn be_found() -> io::Result<()> {
        Ok(())
    }

    pub fn wait_for_guard() -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn saved(owner: i64) -> Before {
        Before {
            hides_itself: true,
            bar: 77,
            owner,
        }
    }

    #[test]
    fn how_the_taskbar_was_is_saved_and_read() {
        let folder = tempfile::tempdir().unwrap();
        assert_eq!(read(folder.path()).unwrap(), None);
        write(folder.path(), saved(5)).unwrap();
        assert_eq!(read(folder.path()).unwrap(), Some(saved(5)));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_damaged_file_means_a_visible_taskbar() {
        let folder = tempfile::tempdir().unwrap();
        for text in [&b"\xff\xfe"[..], b"", b"hides_itself = 3", b"[[["] {
            fs::write(path(folder.path()), text).unwrap();
            assert_eq!(read(folder.path()).unwrap(), Some(Before::default()));
        }
    }

    #[test]
    fn only_its_own_run_is_restored_by_the_second_process() {
        assert!(is_meant(saved(5), Some(5)));
        assert!(!is_meant(saved(5), Some(6)));
        assert!(is_meant(saved(5), None));
        // Nobody else would do it.
        assert!(is_meant(Before::default(), Some(6)));
    }

    #[cfg(not(windows))]
    #[test]
    fn the_file_goes_once_the_taskbar_is_back() {
        let folder = tempfile::tempdir().unwrap();
        restore(folder.path()).unwrap();
        take_over(folder.path(), 3, 5).unwrap();
        restore_for(folder.path(), Some(6)).unwrap();
        assert!(path(folder.path()).exists());
        // Another run keeps what the first one saved.
        write(folder.path(), saved(5)).unwrap();
        take_over(folder.path(), 4, 6).unwrap();
        let expected = Before { bar: 4, ..saved(6) };
        assert_eq!(read(folder.path()).unwrap(), Some(expected));
        restore(folder.path()).unwrap();
        assert!(!path(folder.path()).exists());
    }

    #[test]
    fn the_second_process_needs_to_know_its_owner() {
        let folder = tempfile::tempdir().unwrap();
        for arguments in [&[GUARD_FLAG][..], &[GUARD_FLAG, "x"], &["5"]] {
            let arguments: Vec<_> = arguments.iter().map(ToString::to_string).collect();
            let error = guard(folder.path(), &arguments).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }
}
