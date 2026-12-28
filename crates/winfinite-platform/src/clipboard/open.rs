//! The clipboard while nobody else can change it.
#![allow(unsafe_code)]

use std::marker::PhantomData;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND, LPARAM, WPARAM};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::Win32::UI::WindowsAndMessaging::{
    SMTO_ABORTIFHUNG, SMTO_BLOCK, SendMessageTimeoutW, WM_NULL,
};
use windows::core::{Error, Result};

/// Other programs may use the clipboard in the same moment.
const WAITS_MS: [u64; 8] = [0, 5, 10, 20, 40, 80, 160, 320];
/// As long as a program gets to show that it isn't busy.
const ANSWER_MS: u32 = 50;

/// Nobody else can use the clipboard until this is dropped.
pub struct Open(PhantomData<*const ()>);

impl Open {
    /// Nothing if another program doesn't let go of it.
    pub fn new(window: HWND) -> Option<Open> {
        WAITS_MS.into_iter().find_map(|wait| {
            thread::sleep(Duration::from_millis(wait));
            Open::at_once(window)
        })
    }

    /// Nothing if another program uses it in this moment.
    pub fn at_once(window: HWND) -> Option<Open> {
        // SAFETY: the window belongs to this thread. Closed again by `drop`.
        let is_open = unsafe { OpenClipboard(Some(window)) }.is_ok();
        is_open.then_some(Open(PhantomData))
    }

    pub fn is_owned_by(&self, window: HWND) -> bool {
        // SAFETY: takes no arguments.
        unsafe { GetClipboardOwner() }.is_ok_and(|owner| owner == window)
    }

    pub fn has(&self, format: u32) -> bool {
        // SAFETY: takes no pointers.
        unsafe { IsClipboardFormatAvailable(format) }.is_ok()
    }

    /// The one that comes first. Windows adds others to those that the program copied.
    pub fn first_of(&self, wanted: [u32; 2]) -> Option<u32> {
        // SAFETY: the clipboard is open.
        let next = |format: u32| match unsafe { EnumClipboardFormats(format) } {
            0 => None,
            format => Some(format),
        };
        std::iter::successors(next(0), |format| next(*format))
            .find(|format| wanted.contains(format))
    }

    /// Only for formats that are plain memory. Programs may hand out their data only now, and
    /// until they did, nobody else can use the clipboard. See [`does_owner_answer`].
    pub fn read<T>(&self, format: u32, look: impl FnOnce(&[u8]) -> Option<T>) -> Option<T> {
        // SAFETY: the clipboard is open, and Windows keeps this memory as it is until it is closed,
        // which can't happen while `self` is borrowed.
        unsafe {
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let size = GlobalSize(memory);
            let start = GlobalLock(memory).cast::<u8>();
            if start.is_null() {
                return None;
            }
            let result = look(std::slice::from_raw_parts(start, size));
            // Reports an error when nothing is locked any more, which is the point.
            GlobalUnlock(memory).ok();
            result
        }
    }

    /// Replaces everything.
    pub fn write(self, contents: Vec<(u32, Memory)>) -> Result<()> {
        // SAFETY: the clipboard is open.
        unsafe { EmptyClipboard() }?;
        for (format, memory) in contents {
            // SAFETY: Windows owns the memory once it accepted it, and it is freed here otherwise.
            unsafe { SetClipboardData(format, Some(HANDLE(memory.0.0))) }?;
            std::mem::forget(memory);
        }
        Ok(())
    }
}

/// Many programs only promise their data at first, and hand it out when somebody asks. While one of
/// them is busy, asking would block the clipboard, and with it the program itself if it waits for
/// just that. .NET does so between the two steps in which it copies.
pub fn does_owner_answer() -> bool {
    // SAFETY: takes no arguments.
    let Ok(owner) = (unsafe { GetClipboardOwner() }) else {
        // Nobody is left who could be asked.
        return true;
    };
    let flags = SMTO_ABORTIFHUNG | SMTO_BLOCK;
    // SAFETY: this message does nothing and carries no pointers.
    let answer = unsafe {
        SendMessageTimeoutW(owner, WM_NULL, WPARAM(0), LPARAM(0), flags, ANSWER_MS, None)
    };
    answer.0 != 0
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: opened by this thread and closed once.
        unsafe { CloseClipboard() }.ok();
    }
}

/// Memory in the form that the clipboard takes.
pub struct Memory(HGLOBAL);

impl Memory {
    pub fn holding(bytes: &[u8]) -> Result<Memory> {
        // SAFETY: the memory has room for all bytes, and nobody else knows about it.
        unsafe {
            let memory = Memory(GlobalAlloc(GMEM_MOVEABLE, bytes.len())?);
            let start = GlobalLock(memory.0).cast::<u8>();
            if start.is_null() {
                return Err(Error::from_thread());
            }
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len());
            // Reports an error when nothing is locked any more, which is the point.
            GlobalUnlock(memory.0).ok();
            Ok(memory)
        }
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: allocated by `holding`, and still owned by this value.
        unsafe { GlobalFree(Some(self.0)) }.ok();
    }
}
