//! Dragging out of a window of this program.
#![allow(unsafe_code)]

use super::{COPY, Effect, MOVE, Outcome};
use crate::com::ItemId;
use crate::memory::Memory;
use crate::window::{Handle, hwnd};
use std::io;
use std::marker::PhantomData;
use std::mem::ManuallyDrop;
use std::path::PathBuf;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Com::{
    DVASPECT_CONTENT, FORMATETC, IDataObject, STGMEDIUM, STGMEDIUM_0, TYMED_HGLOBAL,
};
use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::Ole::{DROPEFFECT, OleInitialize, OleUninitialize, ReleaseStgMedium};
use windows::Win32::System::Threading::{
    AttachThreadInput, GetCurrentProcessId, GetCurrentThreadId,
};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
use windows::Win32::UI::Shell::{
    BHID_DataObject, CFSTR_LOGICALPERFORMEDDROPEFFECT, CFSTR_PERFORMEDDROPEFFECT,
    CFSTR_PREFERREDDROPEFFECT, DefSubclassProc, IDataObjectAsyncCapability, RemoveWindowSubclass,
    SHCreateShellItemArrayFromIDLists, SHDoDragDrop, SetWindowSubclass,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetSystemMetrics, GetWindowThreadProcessId, KillTimer, PostMessageW,
    SM_SWAPBUTTON, SendMessageW, SetTimer, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_TIMER,
    WindowFromPoint,
};
use windows::core::{Interface, PCWSTR, Result};

/// Identifies the helper of [`let_go`] and its timer.
const AWAY: usize = 2;
const AWAY_MS: u32 = 100;

/// Drags files with the mouse button that is down, and returns when it is let go. Returns what the
/// target did, or nothing if there was none. Call this on the window's own thread, which shows
/// nothing new until then. All files have to exist.
pub fn drag_files(window: Handle, files: &[PathBuf], effect: Effect) -> io::Result<Option<Effect>> {
    if files.is_empty() || !is_button_down() {
        return Ok(None);
    }
    let _ole = Ole::start()?;
    let window = hwnd(window);
    let data = data_of(files)?;
    let allowed = match effect {
        Effect::Copy => COPY,
        Effect::Move => {
            // Otherwise Explorer copies to other drives.
            set_number(&data, CFSTR_PREFERREDDROPEFFECT, MOVE)?;
            COPY | MOVE
        }
    };
    if std::env::var_os("PROBE_ASYNC").is_some() {
        // SAFETY: probe.
        unsafe {
            let asks = data.cast::<IDataObjectAsyncCapability>()?;
            asks.SetAsyncMode(true)?;
            println!("probe async is now {:?}", asks.GetAsyncMode());
        }
    }
    // SAFETY: probe.
    let (own, theirs) = unsafe { (GetCurrentThreadId(), GetWindowThreadProcessId(window, None)) };
    if own != theirs {
        // SAFETY: probe.
        println!("probe attach {:?}", unsafe {
            AttachThreadInput(own, theirs, true)
        });
    }
    let started = std::time::Instant::now();
    // SAFETY: the window belongs to this thread, where OLE is ready.
    let answered = unsafe { SHDoDragDrop(Some(window), &data, None, DROPEFFECT(allowed)) };
    println!("probe drag took {:?}", started.elapsed());
    let is_at_home = is_mouse_at_home();
    if own != theirs {
        // SAFETY: probe.
        println!("probe detach {:?}", unsafe {
            AttachThreadInput(own, theirs, false)
        });
    }
    let_go(window);
    let outcome = Outcome {
        logical: number(&data, CFSTR_LOGICALPERFORMEDDROPEFFECT),
        performed: number(&data, CFSTR_PERFORMEDDROPEFFECT),
        answered: answered?.0,
        is_at_home,
        are_gone: !files.iter().any(|file| file.exists()),
    };
    // SAFETY: probe.
    let busy = unsafe { data.cast::<IDataObjectAsyncCapability>()?.InOperation() };
    println!("probe outcome {outcome:?} busy {busy:?}");
    if std::env::var_os("PROBE_ASYNC").is_some() {
        std::mem::forget((data, _ole));
    }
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

/// The drag kept the end of the press for itself, so the UI toolkit still waits for it. It gets it
/// outside of the window, where no button takes it for a click. The toolkit judges by the last
/// place it knows, so the mouse has to stay away until that is handled.
fn let_go(window: HWND) {
    let outside = LPARAM(0xFFFF_FFFF);
    // SAFETY: the window belongs to this thread, `stay_away` keeps no data, and these messages
    // carry no pointers.
    unsafe {
        SendMessageW(window, WM_MOUSEMOVE, Some(WPARAM(0)), Some(outside));
        SendMessageW(window, WM_LBUTTONUP, Some(WPARAM(0)), Some(outside));
        if SetWindowSubclass(window, Some(stay_away), AWAY, 0).as_bool()
            && SetTimer(Some(window), AWAY, AWAY_MS, None) == 0
        {
            RemoveWindowSubclass(window, Some(stay_away), AWAY)
                .ok()
                .ok();
        }
        // The toolkit only looks at them after another message.
        PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0)).ok();
    }
}

unsafe extern "system" fn stay_away(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
    _: usize,
    _: usize,
) -> LRESULT {
    if message == WM_MOUSEMOVE {
        return LRESULT(0);
    }
    if message == WM_TIMER && wparam.0 == AWAY {
        // SAFETY: both belong to this window and were set by `let_go`.
        unsafe {
            KillTimer(Some(window), AWAY).ok();
            RemoveWindowSubclass(window, Some(stay_away), AWAY)
                .ok()
                .ok();
        }
        return LRESULT(0);
    }
    // SAFETY: passes on what Windows sent.
    unsafe { DefSubclassProc(window, message, wparam, lparam) }
}
