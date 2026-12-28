//! Files that are dragged from one program to another.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Copy,
    Move,
}

pub use system::{DragWatch, drag_files};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::Effect;
    use crate::com::ItemId;
    use crate::window::{Handle, hwnd};
    use std::io;
    use std::path::PathBuf;
    use windows::Win32::Foundation::{LPARAM, WPARAM};
    use windows::Win32::System::Com::{DVASPECT_CONTENT, FORMATETC, IDataObject, TYMED_HGLOBAL};
    use windows::Win32::System::DataExchange::RegisterClipboardFormatW;
    use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows::Win32::System::Ole::{
        DROPEFFECT, DROPEFFECT_COPY, DROPEFFECT_MOVE, OleInitialize, OleUninitialize,
        ReleaseStgMedium,
    };
    use windows::Win32::UI::Shell::{
        BHID_DataObject, CFSTR_LOGICALPERFORMEDDROPEFFECT, CFSTR_PERFORMEDDROPEFFECT,
        IDataObjectAsyncCapability, SHCreateShellItemArrayFromIDLists, SHDoDragDrop,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        PostMessageW, SendMessageW, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL,
    };
    use windows::core::{Interface, PCWSTR, Result};

    /// Starts a drag with the mouse button that is down, and returns when it is let go. Returns
    /// what the target did, or nothing if there was none.
    pub fn drag_files(
        window: Handle,
        files: &[PathBuf],
        effect: Effect,
    ) -> io::Result<Option<Effect>> {
        let started = std::time::Instant::now();
        let window = hwnd(window);
        // SAFETY: probe.
        unsafe {
            println!("probe ole {:?}", OleInitialize(None));
            let data = data_of(files)?;
            let asks = data.cast::<IDataObjectAsyncCapability>();
            println!(
                "probe async mode {:?}",
                asks.as_ref().map(|asks| asks.GetAsyncMode())
            );
            if std::env::var_os("PROBE_ASYNC").is_some()
                && let Ok(asks) = &asks
            {
                println!("probe set async {:?}", asks.SetAsyncMode(true));
            }
            let allowed = match effect {
                Effect::Copy => DROPEFFECT_COPY,
                Effect::Move => DROPEFFECT(DROPEFFECT_COPY.0 | DROPEFFECT_MOVE.0),
            };
            println!("probe start {}", started.elapsed().as_millis());
            let done = SHDoDragDrop(Some(window), &data, None, allowed);
            println!("probe done {done:?} {}", started.elapsed().as_millis());
            for round in 0..3 {
                println!(
                    "probe round {round} performed {:?} logical {:?} busy {:?} exists {:?}",
                    number(&data, CFSTR_PERFORMEDDROPEFFECT),
                    number(&data, CFSTR_LOGICALPERFORMEDDROPEFFECT),
                    asks.as_ref().ok().map(|asks| asks.InOperation()),
                    files.iter().map(|file| file.exists()).collect::<Vec<_>>()
                );
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
            if std::env::var_os("PROBE_KEEP").is_none() {
                let outside = LPARAM(0xFFFF_FFFF);
                SendMessageW(window, WM_MOUSEMOVE, Some(WPARAM(0)), Some(outside));
                SendMessageW(window, WM_LBUTTONUP, Some(WPARAM(0)), Some(outside));
                PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0))?;
            }
            drop((data, asks));
            OleUninitialize();
        }
        Ok(None)
    }

    fn data_of(files: &[PathBuf]) -> Result<IDataObject> {
        let items = files
            .iter()
            .map(|file| ItemId::of_path(file))
            .collect::<Result<Vec<_>>>()?;
        let items: Vec<_> = items.iter().collect();
        let pointers: Vec<_> = items
            .iter()
            .map(|item| item.as_ptr().cast_const())
            .collect();
        // SAFETY: the items live until the shell has copied them.
        unsafe {
            SHCreateShellItemArrayFromIDLists(&pointers)?.BindToHandler(None, &BHID_DataObject)
        }
    }

    fn number(data: &IDataObject, name: PCWSTR) -> Option<u32> {
        // SAFETY: probe.
        unsafe {
            let format = FORMATETC {
                cfFormat: RegisterClipboardFormatW(name) as u16,
                ptd: std::ptr::null_mut(),
                dwAspect: DVASPECT_CONTENT.0,
                lindex: -1,
                tymed: TYMED_HGLOBAL.0 as u32,
            };
            let mut medium = data.GetData(&raw const format).ok()?;
            let memory = medium.u.hGlobal;
            let size = GlobalSize(memory);
            let at = GlobalLock(memory).cast::<u32>();
            let value = (size >= 4 && !at.is_null()).then(|| at.read_unaligned());
            GlobalUnlock(memory).ok();
            ReleaseStgMedium(&raw mut medium);
            value
        }
    }

    /// Notices when any program starts to drag files.
    pub struct DragWatch;

    impl DragWatch {
        /// Reports the start and the end of each drag.
        pub fn start(_report: impl Fn(bool) + Send + 'static) -> io::Result<DragWatch> {
            Ok(DragWatch)
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::Effect;
    use crate::window::Handle;
    use std::io;
    use std::path::PathBuf;

    pub fn drag_files(_: Handle, _: &[PathBuf], _: Effect) -> io::Result<Option<Effect>> {
        Ok(None)
    }

    pub struct DragWatch;

    impl DragWatch {
        pub fn start(_: impl Fn(bool) + Send + 'static) -> io::Result<DragWatch> {
            Ok(DragWatch)
        }
    }
}
