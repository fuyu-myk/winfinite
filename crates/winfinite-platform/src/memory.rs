#![allow(unsafe_code)]

use windows::Win32::Foundation::{GlobalFree, HGLOBAL};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::core::{Error, Result};

/// Memory in the form that the clipboard and drags take.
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

    pub fn handle(&self) -> HGLOBAL {
        self.0
    }
}

impl Drop for Memory {
    fn drop(&mut self) {
        // SAFETY: allocated by `holding`, and still owned by this value.
        unsafe { GlobalFree(Some(self.0)) }.ok();
    }
}
