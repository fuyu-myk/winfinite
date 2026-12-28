//! Dragging out of a window of this program.
#![allow(unsafe_code)]

use super::watch::CLASS_OF_DRAGS;
use super::{COPY, Effect, MOVE, Outcome};
use crate::com::ItemId;
use crate::front::class_of;
use crate::memory::Memory;
use crate::window::{Handle, hwnd};
use std::io;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, RecvTimeoutError, channel};
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{HWND, LPARAM, POINT, WPARAM};
use windows::Win32::Graphics::Gdi::ScreenToClient;
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{DROPEFFECT, OleInitialize, OleUninitialize, ReleaseStgMedium};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, SetCapture, VIRTUAL_KEY, VK_CONTROL, VK_ESCAPE, VK_LBUTTON, VK_RBUTTON,
    VK_SHIFT,
};
use windows::Win32::UI::Shell::{
    BHID_DataObject, CFSTR_LOGICALPERFORMEDDROPEFFECT, CFSTR_PERFORMEDDROPEFFECT,
    CFSTR_PREFERREDDROPEFFECT, SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GUITHREADINFO, GetCursorPos, GetGUIThreadInfo,
    GetSystemMetrics, GetWindowThreadProcessId, HWND_MESSAGE, PostMessageW, SM_SWAPBUTTON,
    SendMessageW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_KEYDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL,
    WindowFromPoint,
};
use windows::core::{PCWSTR, Result, w};

const PASS_ON_EVERY: Duration = Duration::from_millis(20);
const MK_SHIFT: usize = 0x4;
const MK_CONTROL: usize = 0x8;

/// Drags files out of a window with the mouse button that is down, and returns what the target did,
/// or nothing if there was none. That can take long, because Explorer copies and asks its questions
/// before it answers. So this needs a thread of its own and refuses to run on the window's. All
/// files have to exist.
pub fn drag_files(window: Handle, files: &[PathBuf], effect: Effect) -> io::Result<Option<Effect>> {
    if files.is_empty() || !is_button_down() {
        return Ok(None);
    }
    let window = hwnd(window);
    let _ole = Ole::start()?;
    let data = data_of(files)?;
    let allowed = match effect {
        Effect::Copy => COPY,
        Effect::Move => {
            // Otherwise Explorer copies to other drives.
            set_number(&data, CFSTR_PREFERREDDROPEFFECT, MOVE)?;
            COPY | MOVE
        }
    };
    let press = Press::take_from(window)?;
    let own = press.own;
    was_pressed(VK_ESCAPE);
    let answered = thread::scope(|scope| {
        let (_dragging, until) = channel();
        thread::Builder::new().spawn_scoped(scope, move || pass_on(own, &until))?;
        // SAFETY: OLE is ready on this thread.
        unsafe { SHDoDragDrop(None, &data, None, DROPEFFECT(allowed)) }.map_err(io::Error::from)
    });
    let is_at_home = is_mouse_at_home();
    drop(press);
    let outcome = Outcome {
        logical: number(&data, CFSTR_LOGICALPERFORMEDDROPEFFECT),
        performed: number(&data, CFSTR_PERFORMEDDROPEFFECT),
        answered: answered?.0,
        is_at_home,
        are_gone: !files.iter().any(|file| file.exists()),
    };
    Ok(outcome.effect())
}

/// Keeps OLE ready on this thread.
struct Ole(PhantomData<*const ()>);

impl Ole {
    fn start() -> Result<Ole> {
        // SAFETY: balanced by `OleUninitialize` on the same thread, because `Ole` can't be sent.
        unsafe { OleInitialize(None) }?;
        Ok(Ole(PhantomData))
    }
}

impl Drop for Ole {
    fn drop(&mut self) {
        // SAFETY: balances the successful call in `start`.
        unsafe { OleUninitialize() }
    }
}

/// The one that people use as the left one.
fn is_button_down() -> bool {
    // SAFETY: neither takes pointers.
    unsafe {
        let is_swapped = GetSystemMetrics(SM_SWAPBUTTON) != 0;
        let button = if is_swapped { VK_RBUTTON } else { VK_LBUTTON };
        GetAsyncKeyState(i32::from(button.0)) < 0
    }
}

/// Everything that the shell knows about the files, so that all kinds of targets take them.
fn data_of(files: &[PathBuf]) -> Result<IDataObject> {
    let items = files
        .iter()
        .map(|file| ItemId::of_path(file))
        .collect::<Result<Vec<_>>>()?;
    let pointers: Vec<_> = items
        .iter()
        .map(|item| item.as_ptr().cast_const())
        .collect();
    // SAFETY: the shell copies the items, which live until the end of this function.
    unsafe { SHCreateShellItemArrayFromIDLists(&pointers)?.BindToHandler(None, &BHID_DataObject) }
}

fn format_of(name: PCWSTR) -> FORMATETC {
    FORMATETC {
        // SAFETY: only called with constants. Formats have 16 bits.
        cfFormat: unsafe { RegisterClipboardFormatW(name) } as u16,
        ptd: std::ptr::null_mut(),
        dwAspect: DVASPECT_CONTENT.0,
        lindex: -1,
        tymed: TYMED_HGLOBAL.0 as u32,
    }
}

fn number(data: &IDataObject, name: PCWSTR) -> Option<u32> {
    let format = format_of(name);
    // SAFETY: the format only allows memory, whose size is checked before it is read. It is
    // released once.
    unsafe {
        let mut medium = data.GetData(&raw const format).ok()?;
        let memory = medium.u.hGlobal;
        let has_number = GlobalSize(memory) >= size_of::<u32>();
        let start = GlobalLock(memory).cast::<u32>();
        let number = (has_number && !start.is_null()).then(|| start.read_unaligned());
        // Reports an error when nothing is locked any more, which is the point.
        GlobalUnlock(memory).ok();
        ReleaseStgMedium(&raw mut medium);
        number
    }
}

fn set_number(data: &IDataObject, name: PCWSTR, number: u32) -> Result<()> {
    let memory = Memory::holding(&number.to_le_bytes())?;
    let medium = STGMEDIUM {
        tymed: TYMED_HGLOBAL.0 as u32,
        u: STGMEDIUM_0 {
            hGlobal: memory.handle(),
        },
        pUnkForRelease: ManuallyDrop::new(None),
    };
    let format = format_of(name);
    // SAFETY: the format matches the medium. The object owns the memory once it accepted it.
    unsafe { data.SetData(&raw const format, &raw const medium, true) }?;
    std::mem::forget(memory);
    Ok(())
}

fn is_mouse_at_home() -> bool {
    let mut place = POINT::default();
    let mut process = 0;
    // SAFETY: the outputs are writable. Without a window the process stays 0.
    unsafe {
        GetCursorPos(&raw mut place).is_ok()
            && GetWindowThreadProcessId(WindowFromPoint(place), Some(&raw mut process)) != 0
            && process == GetCurrentProcessId()
    }
}

/// Windows only gives the mouse to the thread that got the press. While this lives, that is this
/// thread as well as the window's.
struct Press {
    own: u32,
    other: u32,
    /// Holds the mouse until the drag takes it.
    holder: HWND,
}

impl Press {
    fn take_from(window: HWND) -> Result<Press> {
        // SAFETY: neither takes pointers. A window that is gone has no thread, and then attaching
        // fails, as it does for a thread and itself.
        let (own, other) =
            unsafe { (GetCurrentThreadId(), GetWindowThreadProcessId(window, None)) };
        // SAFETY: undone by `drop`.
        unsafe { AttachThreadInput(own, other, true) }.ok()?;
        let mut press = Press {
            own,
            other,
            holder: HWND::default(),
        };
        press.holder = holder()?;
        press.end_for(window);
        Ok(press)
    }

    /// The UI toolkit never sees how the press ends, so it is told now. It judges by the last place
    /// it knows, and outside of the window no button takes this for a click.
    fn end_for(&self, window: HWND) {
        let outside = LPARAM(0xFFFF_FFFF);
        // SAFETY: the holder belongs to this thread, and these messages carry no pointers.
        unsafe {
            // The mouse can't return in between.
            SetCapture(self.holder);
            SendMessageW(window, WM_MOUSEMOVE, Some(WPARAM(0)), Some(outside));
            SendMessageW(window, WM_LBUTTONUP, Some(WPARAM(0)), Some(outside));
            // The toolkit let go of the mouse, whoever had it.
            SetCapture(self.holder);
            // It only looks at them after another message.
            PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0)).ok();
        }
    }
}

impl Drop for Press {
    fn drop(&mut self) {
        // SAFETY: the holder belongs to this thread, and the threads were attached by `take_from`.
        unsafe {
            if !self.holder.is_invalid() {
                DestroyWindow(self.holder).ok();
            }
            AttachThreadInput(self.own, self.other, false).ok().ok();
        }
    }
}

/// While threads share the mouse, the drag sometimes sleeps through the end of the press, and it
/// never hears of Escape, which goes to the window with the focus. So this tells it, until the drag
/// has let go of the mouse or `dragging` is dropped.
fn pass_on(thread: u32, dragging: &Receiver<()>) {
    let only_wake = std::env::var("PROBE_WAKE").is_ok();
    let mut ticks = 0;
    while dragging.recv_timeout(PASS_ON_EVERY) == Err(RecvTimeoutError::Timeout) {
        let mut state = GUITHREADINFO {
            cbSize: size_of::<GUITHREADINFO>() as u32,
            ..Default::default()
        };
        // SAFETY: the size is set, and the output is writable.
        let is_known = unsafe { GetGUIThreadInfo(thread, &raw mut state) }.is_ok();
        if !is_known || state.hwndCapture.is_invalid() {
            return;
        }
        if class_of(state.hwndCapture) != CLASS_OF_DRAGS {
            continue;
        }
        let (message, detail) = if was_pressed(VK_ESCAPE) {
            (WM_KEYDOWN, usize::from(VK_ESCAPE.0))
        } else if !is_button_down() {
            ticks += 1;
            println!(
                "probe woke {ticks} {only_wake} {:?}",
                place_in(state.hwndCapture)
            );
            if only_wake && ticks < 6 {
                (WM_NULL, 0)
            } else {
                (WM_LBUTTONUP, keys_held())
            }
        } else {
            continue;
        };
        // SAFETY: these messages carry no pointers. If the window is gone, so is the drag.
        unsafe {
            PostMessageW(
                Some(state.hwndCapture),
                message,
                WPARAM(detail),
                place_in(state.hwndCapture),
            )
        }
        .ok();
    }
}

/// Where the mouse is, as mouse messages have it.
fn place_in(window: HWND) -> LPARAM {
    let mut place = POINT::default();
    // SAFETY: the place is writable. If something fails, it stays as it is.
    unsafe {
        GetCursorPos(&raw mut place).ok();
        ScreenToClient(window, &raw mut place).ok().ok();
    }
    // Both have 16 bits, also on screens to the left of the first.
    LPARAM(((place.y as u16 as isize) << 16) | place.x as u16 as isize)
}

/// Also if the key is up again. Forgets it.
fn was_pressed(key: VIRTUAL_KEY) -> bool {
    // SAFETY: takes no pointers.
    unsafe { GetAsyncKeyState(i32::from(key.0)) != 0 }
}

/// The keys that choose between copying and moving, as mouse messages have them.
fn keys_held() -> usize {
    [(VK_SHIFT, MK_SHIFT), (VK_CONTROL, MK_CONTROL)]
        .into_iter()
        // SAFETY: takes no pointers.
        .filter(|(key, _)| unsafe { GetAsyncKeyState(i32::from(key.0)) } < 0)
        .map(|(_, flag)| flag)
        .sum()
}

/// A window that nobody sees.
fn holder() -> Result<HWND> {
    // SAFETY: only takes constants. The class is one that Windows has.
    unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE::default(),
            w!("STATIC"),
            PCWSTR::null(),
            WINDOW_STYLE::default(),
            0,
            0,
            0,
            0,
            Some(HWND_MESSAGE),
            None,
            None,
            None,
        )
    }
}
