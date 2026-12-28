#![allow(unsafe_code)]

use super::formats::{self, MAX_FILES, Size};
use super::open::{Open, Source, does_owner_answer, has, owner};
use super::{Copied, CopiedPicture, convert};
use crate::com::Com;
use crate::memory::Memory;
use std::cell::{Cell, OnceCell};
use std::ffi::{OsString, c_void};
use std::io;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender};
use std::thread;
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::{
    AddClipboardFormatListener, GetClipboardSequenceNumber, RegisterClipboardFormatW,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Ole::{
    CF_DIB, CF_DIBV5, CF_HDROP, CF_UNICODETEXT, CLIPBOARD_FORMAT, DROPEFFECT_COPY,
};
use windows::Win32::UI::Shell::CFSTR_PREFERREDDROPEFFECT;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, HWND_MESSAGE, KillTimer, MSG,
    PostMessageW, PostQuitMessage, RegisterClassW, SetTimer, WINDOW_EX_STYLE, WINDOW_STYLE, WM_APP,
    WM_CLIPBOARDUPDATE, WM_CLOSE, WM_DESTROY, WM_TIMER, WNDCLASSW,
};
use windows::core::{PCWSTR, Result, w};

const CLASS: PCWSTR = w!("WinFiniteClipboard");
const WM_PUT: u32 = WM_APP + 1;
const LOOK: usize = 1;
/// Programs often change the clipboard several times for one copy. This waits for the last one.
const LOOK_MS: u32 = 200;
/// Then a program that stays busy is given up. That takes about ten seconds.
const MOST_LOOKS: u32 = 40;

/// Follows the clipboard until it is dropped.
pub struct ClipboardWatch {
    window: isize,
    puts: Sender<Copied>,
    is_over: Arc<AtomicBool>,
}

impl ClipboardWatch {
    /// Doesn't report what was copied before the start, nor what `put` copies.
    pub fn start(report: impl Fn(Copied) + Send + 'static) -> io::Result<ClipboardWatch> {
        let (puts, received) = mpsc::channel();
        let (ready, started) = mpsc::sync_channel(1);
        let is_over = Arc::new(AtomicBool::new(false));
        let ended = Arc::clone(&is_over);
        let report = move |copied| {
            if !ended.load(Ordering::Relaxed) {
                report(copied);
            }
        };
        thread::Builder::new()
            .name("clipboard".to_owned())
            .spawn(move || run(Box::new(report), received, &ready))?;
        let window = started
            .recv()
            .map_err(|_| io::Error::other("the clipboard thread ended early"))??;
        Ok(ClipboardWatch {
            window,
            puts,
            is_over,
        })
    }

    pub fn put(&self, content: Copied) {
        if self.puts.send(content).is_ok() {
            self.post(WM_PUT);
        }
    }

    fn post(&self, message: u32) {
        let window = HWND(self.window as *mut c_void);
        // SAFETY: posting to a window that no longer exists only returns an error.
        unsafe { PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)) }.ok();
    }
}

impl Drop for ClipboardWatch {
    /// Doesn't wait for the thread, which may itself be waiting for another program.
    fn drop(&mut self) {
        self.is_over.store(true, Ordering::Relaxed);
        self.post(WM_CLOSE);
    }
}

fn run(report: Box<dyn Fn(Copied)>, puts: Receiver<Copied>, ready: &SyncSender<io::Result<isize>>) {
    let started = Com::start().and_then(|com| Ok((com, State::create(report, puts)?)));
    let (_com, window) = match started {
        Ok(started) => started,
        Err(e) => {
            // The caller only goes away together with the whole program.
            ready.send(Err(e.into())).ok();
            return;
        }
    };
    if ready.send(Ok(window.0 as isize)).is_err() {
        return;
    }
    let mut message = MSG::default();
    // SAFETY: `message` is writable, and every message is passed on unchanged.
    unsafe {
        while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
            DispatchMessageW(&raw const message);
        }
    }
}

thread_local! {
    static STATE: OnceCell<Rc<State>> = const { OnceCell::new() };
}

struct State {
    window: HWND,
    report: Box<dyn Fn(Copied)>,
    puts: Receiver<Copied>,
    /// The number that Windows gave to the last content.
    seen: Cell<u32>,
    /// Nothing that this program copied is still to be reported.
    done: Cell<Option<Source>>,
    /// How often the current content couldn't be looked at.
    looks: Cell<u32>,
    names: Names,
}

/// The numbers of formats that only have a name.
struct Names {
    private: [u32; 2],
    may_include: u32,
    png: u32,
    effect: u32,
}

impl Names {
    fn register() -> Names {
        // SAFETY: only called with constants. Returns 0 if it fails, which no format has.
        let number = |name: PCWSTR| unsafe { RegisterClipboardFormatW(name) };
        Names {
            private: [
                number(w!("ExcludeClipboardContentFromMonitorProcessing")),
                number(w!("Clipboard Viewer Ignore")),
            ],
            may_include: number(w!("CanIncludeInClipboardHistory")),
            png: number(w!("PNG")),
            effect: number(CFSTR_PREFERREDDROPEFFECT),
        }
    }

    /// Without looking at what the marks say, which needs the clipboard.
    fn may_be_private(&self) -> bool {
        has(self.may_include) || self.private.into_iter().any(has)
    }
}

/// Taken from the clipboard, which others can use again before the rest is done.
enum Raw {
    Text(String),
    Files(Vec<PathBuf>),
    Png(Vec<u8>, Size),
    Bitmap(Vec<u8>),
}

impl Raw {
    fn convert(self) -> Option<Copied> {
        match self {
            Raw::Text(text) => Some(Copied::Text(text)),
            Raw::Files(files) => Some(Copied::Files(files)),
            Raw::Png(bytes, size) => convert::from_png(bytes, size).map(Copied::Picture),
            Raw::Bitmap(file) => convert::from_bitmap(&file).map(Copied::Picture),
        }
    }
}

impl State {
    fn create(report: Box<dyn Fn(Copied)>, puts: Receiver<Copied>) -> Result<HWND> {
        // SAFETY: the class and its procedure live as long as the program. The window only
        // receives messages.
        let window = unsafe {
            let instance: HINSTANCE = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: instance,
                lpszClassName: CLASS,
                ..Default::default()
            };
            RegisterClassW(&raw const class);
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                CLASS,
                PCWSTR::null(),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                Some(instance),
                None,
            )?
        };
        let state = Rc::new(State {
            window,
            report,
            puts,
            seen: Cell::new(sequence_number()),
            done: Cell::new(Source::now()),
            looks: Cell::new(0),
            names: Names::register(),
        });
        STATE.with(|slot| slot.set(state)).ok();
        // SAFETY: the window belongs to this thread. It is forgotten when it is destroyed.
        unsafe { AddClipboardFormatListener(window) }?;
        Ok(window)
    }

    fn handle(&self, message: u32) -> bool {
        match message {
            WM_CLIPBOARDUPDATE => {
                // The mark can be gone in a moment.
                if let Some(source) = Source::now() {
                    self.done.set(self.names.may_be_private().then_some(source));
                }
                self.looks.set(0);
                self.look_later();
            }
            WM_TIMER => self.look(),
            WM_PUT => {
                // Only the last of several can stay on the clipboard.
                if let Some(content) = self.puts.try_iter().last() {
                    // Another program that doesn't let go of the clipboard keeps what it has.
                    self.put(content).ok();
                }
            }
            // SAFETY: ends the message loop of this thread.
            WM_DESTROY => unsafe { PostQuitMessage(0) },
            _ => return false,
        }
        true
    }

    /// Starts to wait again if it waits already.
    fn look_later(&self) {
        // SAFETY: the window belongs to this thread. The timer ends with it.
        unsafe { SetTimer(Some(self.window), LOOK, LOOK_MS, None) };
    }

    fn look(&self) {
        // SAFETY: the timer belongs to this window.
        unsafe { KillTimer(Some(self.window), LOOK) }.ok();
        let open = does_owner_answer().then(|| Open::at_once(self.window));
        let Some(open) = open.flatten() else {
            if self.looks.replace(self.looks.get() + 1) < MOST_LOOKS {
                self.look_later();
            }
            return;
        };
        let is_known = self.seen.get() == sequence_number();
        let is_own = owner() == Some(self.window);
        let is_left_over = self.done.get().is_some_and(Source::has_ended);
        let is_wanted = !is_known && !is_own && !is_left_over && !self.is_private(&open);
        let raw = is_wanted.then(|| self.read(&open)).flatten();
        // Data that was only promised counts as a change once it is there.
        self.seen.set(sequence_number());
        self.done.set(Source::now());
        drop(open);
        if let Some(copied) = raw.and_then(Raw::convert) {
            (self.report)(copied);
        }
    }

    fn is_private(&self, open: &Open) -> bool {
        let has_mark = self.names.private.into_iter().any(has);
        let name = self.names.may_include;
        let may_include = has(name).then(|| open.read(name, |bytes| formats::number(bytes, 0)));
        formats::is_private(has_mark, may_include)
    }

    fn read(&self, open: &Open) -> Option<Raw> {
        if has(id(CF_HDROP)) {
            let files = open.read(id(CF_HDROP), formats::files)?;
            let paths = files.iter().map(|file| OsString::from_wide(file).into());
            let paths: Vec<PathBuf> = paths.collect();
            let is_sound = paths.iter().all(|path| path.is_absolute());
            return is_sound.then_some(Raw::Files(paths));
        }
        // Spreadsheets add a picture of the cells to their text.
        if has(id(CF_UNICODETEXT)) {
            let text = open.read(id(CF_UNICODETEXT), formats::text)?;
            if !text.is_empty() {
                return Some(Raw::Text(text));
            }
        }
        let png = |bytes: &[u8]| {
            let (bytes, size) = formats::png(bytes)?;
            Some(Raw::Png(bytes.to_vec(), size))
        };
        let bitmap = |bytes: &[u8]| Some(Raw::Bitmap(formats::bitmap_file(bytes)?.0));
        open.read(self.names.png, png).or_else(|| {
            let format = open.first_of([id(CF_DIB), id(CF_DIBV5)])?;
            open.read(format, bitmap)
        })
    }

    fn put(&self, content: Copied) -> Result<()> {
        let contents = match content {
            Copied::Text(text) => vec![(id(CF_UNICODETEXT), formats::from_text(&text))],
            Copied::Files(files) => self.list(&files),
            Copied::Picture(picture) => self.picture(&picture),
        };
        let contents = contents
            .into_iter()
            .map(|(format, bytes)| Ok((format, Memory::holding(&bytes)?)))
            .collect::<Result<Vec<_>>>()?;
        match Open::new(self.window) {
            Some(open) if !contents.is_empty() => open.write(contents),
            _ => Ok(()),
        }
    }

    fn list(&self, files: &[PathBuf]) -> Vec<(u32, Vec<u8>)> {
        let names = files
            .iter()
            .map(|file| file.as_os_str().encode_wide().collect::<Vec<u16>>())
            .filter(|name| !name.is_empty() && !name.contains(&0))
            .take(MAX_FILES);
        let mut names = names.peekable();
        if names.peek().is_none() {
            return Vec::new();
        }
        // Otherwise some programs would move the files.
        let effect = DROPEFFECT_COPY.0.to_le_bytes().to_vec();
        vec![
            (id(CF_HDROP), formats::from_files(names)),
            (self.names.effect, effect),
        ]
    }

    fn picture(&self, picture: &CopiedPicture) -> Vec<(u32, Vec<u8>)> {
        let png = (self.names.png, picture.png.to_vec());
        let dib = convert::to_dib(&picture.png).map(|dib| (id(CF_DIBV5), dib));
        std::iter::once(png).chain(dib).collect()
    }
}

fn sequence_number() -> u32 {
    // SAFETY: takes no arguments.
    unsafe { GetClipboardSequenceNumber() }
}

fn id(format: CLIPBOARD_FORMAT) -> u32 {
    u32::from(format.0)
}

extern "system" fn on_message(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let state = STATE.with(|state| state.get().cloned());
    if state.is_some_and(|state| state.handle(message)) {
        return LRESULT(0);
    }
    // SAFETY: passes on what Windows sent.
    unsafe { DefWindowProcW(window, message, wparam, lparam) }
}
