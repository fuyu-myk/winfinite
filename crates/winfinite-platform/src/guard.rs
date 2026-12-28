//! The second process. It brings Windows' taskbar back if the first one ends in any other way than
//! planned.

use crate::taskbar::{Before, is_shutting_down, restore_for};
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::{ChildStdin, Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

/// Starts the program as the second process, followed by the number of its owner.
pub const GUARD_FLAG: &str = "--guard-taskbar";
/// Tells that the process between the two has done its part.
const ALONE: &str = "alone";
const READY: u8 = b'r';
/// Explorer needs a while to start again after it was closed.
const PATIENCE: Duration = Duration::from_mins(2);

/// How the taskbar was, as it goes to the second process.
type Message = [u8; 9];

fn to_message(before: Before) -> Message {
    let mut message = [u8::from(before.hides_itself); 9];
    message[1..].copy_from_slice(&before.bar.to_le_bytes());
    message
}

fn from_message(message: Message, owner: i64) -> Before {
    let [hides_itself, bar @ ..] = message;
    Before {
        hides_itself: hides_itself != 0,
        bar: i64::from_le_bytes(bar),
        owner,
    }
}

/// The last message counts. It returns when the other side is gone.
fn listen(mut input: impl Read, owner: i64) -> Option<Before> {
    let mut known = None;
    let mut message = Message::default();
    while input.read_exact(&mut message).is_ok() {
        known = Some(from_message(message, owner));
    }
    known
}

/// The second process as the first one sees it. It restores the taskbar once this value is gone,
/// whatever ended it.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) struct Guard {
    pipe: ChildStdin,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Guard {
    /// Returns once the second process is ready. `on_end` runs on another thread when it ended.
    pub fn start(owner: i64, on_end: impl FnOnce() + Send + 'static) -> io::Result<Guard> {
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
        let mut output = between.stdout.take().ok_or_else(missing)?;
        output.read_exact(&mut [0])?;
        between.wait()?;
        thread::Builder::new()
            .name("guard".to_owned())
            .spawn(move || {
                // Nothing else is ever sent, so this only returns at the end.
                io::copy(&mut output, &mut io::sink()).ok();
                on_end();
            })?;
        Ok(Guard { pipe })
    }

    /// With this it needs no file to restore the taskbar.
    pub fn tell(&mut self, before: Before) -> io::Result<()> {
        self.pipe.write_all(&to_message(before))
    }
}

/// Counts the second processes that ended although they were still needed.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct Losses {
    count: u32,
    last: Option<Instant>,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl Losses {
    const MOST: u32 = 3;
    const QUIET: Duration = Duration::from_mins(1);

    /// One more. `None` if they end so quickly that another one is no use.
    pub fn another(self, now: Instant) -> Option<Losses> {
        let is_quick = self.last.is_some_and(|last| now < last + Self::QUIET);
        let count = if is_quick { self.count + 1 } else { 1 };
        (count <= Self::MOST).then_some(Losses {
            count,
            last: Some(now),
        })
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
    let known = serve(io::stdin().lock(), io::stdout(), owner);
    restore_patiently(folder, owner, known)
}

/// Tells that it is ready, and returns what it was told once the other side is gone.
fn serve(input: impl Read, mut output: impl Write, owner: i64) -> Option<Before> {
    // If this fails, the other side ended meanwhile and left the taskbar hidden.
    output
        .write_all(&[READY])
        .and_then(|()| output.flush())
        .ok();
    listen(input, owner)
}

fn restore_patiently(folder: &Path, owner: i64, known: Option<Before>) -> io::Result<()> {
    const PAUSE: Duration = Duration::from_millis(500);
    // The taskbar would show for a moment at the next start otherwise.
    while is_shutting_down() {
        thread::sleep(PAUSE);
    }
    let end = Instant::now() + PATIENCE;
    loop {
        match restore_for(folder, Some(owner), known) {
            Err(_) if Instant::now() < end => thread::sleep(PAUSE),
            result => return result,
        }
    }
}

pub use system::wait_for_guard;

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use std::io;
    use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, WAIT_OBJECT_0, WPARAM};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Threading::{
        OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, FindWindowExW, GetWindowThreadProcessId, HWND_MESSAGE,
        RegisterClassW, WINDOW_EX_STYLE, WINDOW_STYLE, WNDCLASSW,
    };
    use windows::core::{PCWSTR, w};

    const GUARD: PCWSTR = w!("WinFiniteTaskbarGuard");
    const GUARD_TIMEOUT_MS: u32 = 15_000;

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
    use std::io;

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

    #[test]
    fn the_second_process_needs_to_know_its_owner() {
        let folder = tempfile::tempdir().unwrap();
        for arguments in [&[GUARD_FLAG][..], &[GUARD_FLAG, "x"], &["5"]] {
            let arguments: Vec<_> = arguments.iter().map(ToString::to_string).collect();
            let error = guard(folder.path(), &arguments).unwrap_err();
            assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
        }
    }

    #[test]
    fn it_remembers_the_last_that_it_was_told() {
        let before = |hides_itself, bar| Before {
            hides_itself,
            bar,
            owner: 5,
        };
        assert_eq!(listen(&[][..], 5), None);
        let (first, second) = (before(false, 1), before(true, -70_000));
        let mut sent = [to_message(first), to_message(second)].concat();
        assert_eq!(listen(&sent[..], 5), Some(second));
        // The first process can end in the middle of a message.
        sent.truncate(12);
        assert_eq!(listen(&sent[..], 5), Some(first));
    }

    #[test]
    fn it_does_its_work_even_if_nobody_hears_that_it_is_ready() {
        struct Gone;
        impl Write for Gone {
            fn write(&mut self, _: &[u8]) -> io::Result<usize> {
                Err(io::ErrorKind::BrokenPipe.into())
            }

            fn flush(&mut self) -> io::Result<()> {
                Err(io::ErrorKind::BrokenPipe.into())
            }
        }
        let before = Before {
            hides_itself: true,
            bar: 7,
            owner: 5,
        };
        let sent = to_message(before);
        assert_eq!(serve(&sent[..], Gone, 5), Some(before));
        let mut answer = Vec::new();
        assert_eq!(serve(&sent[..], &mut answer, 5), Some(before));
        assert_eq!(answer, [READY]);
    }

    #[test]
    fn there_is_no_other_one_after_a_few_quick_ends() {
        let start = Instant::now();
        let at = |seconds| start + Duration::from_secs(seconds);
        let mut losses = Losses::default();
        for second in 0..3 {
            losses = losses.another(at(second)).unwrap();
        }
        assert!(losses.another(at(3)).is_none());
        // Much later it starts to count again.
        let later = losses.another(at(100)).unwrap();
        assert!(later.another(at(101)).is_some());
    }
}
