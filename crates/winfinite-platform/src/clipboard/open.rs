//! The clipboard while nobody else can change it.
#![allow(unsafe_code)]

use std::marker::PhantomData;
use std::thread;
use std::time::Duration;
use windows::Win32::Foundation::{GlobalFree, HANDLE, HGLOBAL, HWND};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardOwner,
    IsClipboardFormatAvailable, OpenClipboard, SetClipboardData,
};
use windows::Win32::System::Memory::{
    GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalSize, GlobalUnlock,
};
use windows::core::{Error, Result};

/// Other programs may use the clipboard in the same moment.
const WAITS_MS: [u64; 8] = [0, 5, 10, 20, 40, 80, 160, 320];

/// Nobody else can use the clipboard until this is dropped.
pub struct Open(PhantomData<*const ()>);

impl Open {
    /// Nothing if another program doesn't let go of it.
    pub fn new(window: HWND) -> Option<Open> {
        WAITS_MS.into_iter().find_map(|wait| {
            thread::sleep(Duration::from_millis(wait));
            // SAFETY: the window belongs to this thread. Closed again by `drop`.
            let is_open = unsafe { OpenClipboard(Some(window)) }.is_ok();
            is_open.then_some(Open(PhantomData))
        })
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

    /// Only for formats that are plain memory. Waits for programs that copy when they are asked.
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
