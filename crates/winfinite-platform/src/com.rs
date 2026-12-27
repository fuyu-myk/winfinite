#![allow(unsafe_code)]

use std::marker::PhantomData;
use std::path::Path;
use windows::Win32::System::Com::{
    COINIT, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, COINIT_MULTITHREADED, CoInitializeEx,
    CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::SHParseDisplayName;
use windows::core::{HSTRING, PWSTR, Result};

/// Keeps COM ready on this thread.
pub struct Com(PhantomData<*const ()>);

impl Com {
    pub fn start() -> Result<Com> {
        Com::with(COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE)
    }

    /// For threads that wait for events without handling window messages.
    pub fn start_for_events() -> Result<Com> {
        Com::with(COINIT_MULTITHREADED)
    }

    fn with(model: COINIT) -> Result<Com> {
        // SAFETY: balanced by `CoUninitialize` on the same thread, because `Com` can't be sent.
        unsafe { CoInitializeEx(None, model) }.ok()?;
        Ok(Com(PhantomData))
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: balances the successful call in `start`.
        unsafe { CoUninitialize() }
    }
}

/// Identifies one item to the shell. Unlike text, it can't be misread as a command.
pub struct ItemId(*mut ITEMIDLIST);

impl ItemId {
    pub fn of_path(path: &Path) -> Result<ItemId> {
        ItemId::parse(&HSTRING::from(path))
    }

    pub fn parse(name: &HSTRING) -> Result<ItemId> {
        let mut item = std::ptr::null_mut();
        // SAFETY: the name is null-terminated and `item` is writable.
        unsafe { SHParseDisplayName(name, None, &raw mut item, 0, None) }?;
        Ok(ItemId(item))
    }

    pub fn as_ptr(&self) -> *mut ITEMIDLIST {
        self.0
    }
}

impl Drop for ItemId {
    fn drop(&mut self) {
        // SAFETY: allocated by the shell and freed once.
        unsafe { CoTaskMemFree(Some(self.0.cast())) }
    }
}

/// Copies and frees a string that Windows allocated.
pub fn take_string(text: PWSTR) -> String {
    // SAFETY: only called with null-terminated strings just returned by COM.
    let copy = unsafe { String::from_utf16_lossy(text.as_wide()) };
    // SAFETY: allocated by COM and freed once.
    unsafe { CoTaskMemFree(Some(text.0.cast())) };
    copy
}
