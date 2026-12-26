#![allow(unsafe_code)]

use std::cell::RefCell;
use std::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, FindWindowW, HWND_MESSAGE,
    MSG, MsgWaitForMultipleObjects, PM_REMOVE, PeekMessageW, QS_ALLINPUT, RegisterClassW,
    SMTO_ABORTIFHUNG, SendMessageTimeoutW, WINDOW_EX_STYLE, WINDOW_STYLE, WM_COPYDATA, WM_USER,
    WNDCLASSW,
};
use windows::core::{PCWSTR, w};
use winfinite_core::{BackendError, CancelToken, Sort};

use crate::protocol::{COPYDATA_QUERY2W, encode_query};

const REPLY_CLASS: PCWSTR = w!("WinFiniteEverythingReply");
const EVERYTHING_CLASSES: [PCWSTR; 2] = [
    w!("EVERYTHING_TASKBAR_NOTIFICATION"),
    w!("EVERYTHING_TASKBAR_NOTIFICATION_(1.5a)"),
];
const ASK_TIMEOUT_MS: u32 = 500;
const POLL_MS: u32 = 10;
const MAX_REPLY_BYTES: u32 = 64 * 1024 * 1024;

thread_local! {
    static PENDING: RefCell<Option<Pending>> = const { RefCell::new(None) };
}

struct Pending {
    id: usize,
    reply: Option<Vec<u8>>,
}

/// The window through which a running copy of Everything takes requests.
#[derive(Clone, Copy)]
pub(crate) struct Everything(HWND);

impl Everything {
    pub fn find() -> Option<Everything> {
        EVERYTHING_CLASSES
            .iter()
            // SAFETY: the class name is a static null-terminated string.
            .find_map(|class| unsafe { FindWindowW(*class, PCWSTR::null()) }.ok())
            .map(Everything)
    }

    /// Sends a simple status request. `None` when Everything doesn't answer.
    pub fn ask(self, command: usize, argument: isize) -> Option<usize> {
        self.send(WM_USER, WPARAM(command), LPARAM(argument))
    }

    pub fn query(
        self,
        search: &str,
        sort: Sort,
        limit: u32,
        timeout: Duration,
        cancel: &CancelToken,
    ) -> Result<Vec<u8>, BackendError> {
        static NEXT_ID: AtomicU32 = AtomicU32::new(1);
        let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
        let window = ReplyWindow::open(id)?;
        // The SDK documents window handles as fitting in 32 bits.
        let mut message = encode_query(window.0.0 as usize as u32, id, search, sort, limit);
        let data = COPYDATASTRUCT {
            dwData: COPYDATA_QUERY2W,
            cbData: message.len() as u32,
            lpData: message.as_mut_ptr().cast::<c_void>(),
        };
        let accepted = self.send(
            WM_COPYDATA,
            WPARAM(window.0.0 as usize),
            LPARAM(&raw const data as isize),
        );
        match accepted {
            Some(0) => Err(BackendError::Failed(
                "This version of Everything is too old. Install 1.4.1 or later.".into(),
            )),
            Some(_) => wait_for_reply(timeout, cancel),
            None => Err(BackendError::TimedOut),
        }
    }

    fn send(self, message: u32, wparam: WPARAM, lparam: LPARAM) -> Option<usize> {
        let mut result = 0usize;
        // SAFETY: `lparam` is an integer or points to a COPYDATASTRUCT that outlives this
        // synchronous call.
        let sent = unsafe {
            SendMessageTimeoutW(
                self.0,
                message,
                wparam,
                lparam,
                SMTO_ABORTIFHUNG,
                ASK_TIMEOUT_MS,
                Some(&raw mut result),
            )
        };
        (sent.0 != 0).then_some(result)
    }
}

/// A message-only window that receives one reply on the current thread.
struct ReplyWindow(HWND);

impl ReplyWindow {
    fn open(id: u32) -> Result<ReplyWindow, BackendError> {
        static REGISTERED: OnceLock<bool> = OnceLock::new();
        let registered = *REGISTERED.get_or_init(|| {
            let class = WNDCLASSW {
                lpfnWndProc: Some(receive),
                // SAFETY: a null name returns the handle of this executable.
                hInstance: unsafe { GetModuleHandleW(None) }
                    .map(Into::into)
                    .unwrap_or_default(),
                lpszClassName: REPLY_CLASS,
                ..Default::default()
            };
            // SAFETY: the class structure and its strings are valid for the call.
            unsafe { RegisterClassW(&raw const class) != 0 }
        });
        if !registered {
            return Err(BackendError::Failed(
                "couldn't register a window for Everything".into(),
            ));
        }
        PENDING.set(Some(Pending {
            id: id as usize,
            reply: None,
        }));
        // SAFETY: the class was registered above and all handles are valid or null.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE(0),
                REPLY_CLASS,
                PCWSTR::null(),
                WINDOW_STYLE(0),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )
        };
        window
            .map(ReplyWindow)
            .map_err(|e| BackendError::Failed(e.message()))
    }
}

impl Drop for ReplyWindow {
    fn drop(&mut self) {
        PENDING.set(None);
        // SAFETY: the window was created on this thread and is destroyed once. A failure would
        // only leak an empty message-only window.
        unsafe { DestroyWindow(self.0) }.ok();
    }
}

fn wait_for_reply(timeout: Duration, cancel: &CancelToken) -> Result<Vec<u8>, BackendError> {
    let deadline = Instant::now() + timeout;
    loop {
        let mut message = MSG::default();
        // SAFETY: `message` is a valid MSG for each call. PeekMessageW also delivers messages sent
        // from other threads, which is how the reply arrives.
        while unsafe { PeekMessageW(&raw mut message, None, 0, 0, PM_REMOVE) }.as_bool() {
            // SAFETY: `message` was filled in by PeekMessageW.
            unsafe { DispatchMessageW(&raw const message) };
        }
        let reply = PENDING.with_borrow_mut(|pending| pending.as_mut()?.reply.take());
        if let Some(reply) = reply {
            return Ok(reply);
        }
        cancel.check()?;
        if Instant::now() >= deadline {
            return Err(BackendError::TimedOut);
        }
        // SAFETY: waits on this thread's message queue only.
        unsafe { MsgWaitForMultipleObjects(None, false, POLL_MS, QS_ALLINPUT) };
    }
}

extern "system" fn receive(window: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if message != WM_COPYDATA || lparam.0 == 0 {
        // SAFETY: forwards the arguments that Windows passed in.
        return unsafe { DefWindowProcW(window, message, wparam, lparam) };
    }
    // SAFETY: for WM_COPYDATA, Windows guarantees that `lparam` points to a COPYDATASTRUCT that is
    // valid until this function returns.
    let data = unsafe { &*(lparam.0 as *const COPYDATASTRUCT) };
    let accepted = PENDING.with_borrow_mut(|pending| match pending {
        Some(pending)
            if pending.id == data.dwData
                && !data.lpData.is_null()
                && data.cbData <= MAX_REPLY_BYTES =>
        {
            // SAFETY: Windows copied `cbData` bytes to `lpData` for the duration of this message.
            let bytes = unsafe {
                std::slice::from_raw_parts(data.lpData.cast::<u8>(), data.cbData as usize)
            };
            pending.reply = Some(bytes.to_vec());
            true
        }
        _ => false,
    });
    LRESULT(accepted.into())
}
