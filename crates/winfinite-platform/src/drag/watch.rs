//! Notices drags from the outside. Windows has no message for them, but it tells which window
//! takes the mouse for itself, and every drag has a window of the same kind that does.
#![allow(unsafe_code)]

use crate::front::{class_of, program_of};
use crate::hooks::Hooks;
use std::cell::{Cell, OnceCell};
use std::io;
use std::rc::Rc;
use std::sync::mpsc::{self, SyncSender};
use std::thread::{self, JoinHandle};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::UI::Accessibility::HWINEVENTHOOK;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, EVENT_SYSTEM_CAPTUREEND, EVENT_SYSTEM_CAPTURESTART, GetMessageW, MSG,
    PM_NOREMOVE, PeekMessageW, PostThreadMessageW, WM_QUIT,
};

/// Belongs to the program that the files come from.
pub(super) const CLASS_OF_DRAGS: &str = "CLIPBRDWNDCLASS";

/// Notices when files are dragged in Explorer or on the desktop.
pub struct DragWatch {
    id: u32,
    thread: Option<JoinHandle<()>>,
}

impl DragWatch {
    /// Reports `true` when a drag starts and `false` when it ends, wherever that is.
    pub fn start(report: impl Fn(bool) + Send + 'static) -> io::Result<DragWatch> {
        let (ready, started) = mpsc::sync_channel(1);
        let thread = thread::Builder::new()
            .name("drags".to_owned())
            .spawn(move || run(Box::new(report), &ready))?;
        let id = started
            .recv()
            .map_err(|_| io::Error::other("the thread for drags ended early"))?;
        Ok(DragWatch {
            id,
            thread: Some(thread),
        })
    }
}

impl Drop for DragWatch {
    fn drop(&mut self) {
        // SAFETY: carries no pointers. The thread has a queue since it told its number.
        unsafe { PostThreadMessageW(self.id, WM_QUIT, WPARAM(0), LPARAM(0)) }.ok();
        if let Some(thread) = self.thread.take() {
            // A panic there has nothing left to break.
            thread.join().ok();
        }
    }
}

thread_local! {
    static STATE: OnceCell<Rc<State>> = const { OnceCell::new() };
}

struct State {
    report: Box<dyn Fn(bool)>,
    /// The window of the drag that goes on.
    current: Cell<Option<HWND>>,
}

impl State {
    fn follow(&self, event: u32, window: HWND) {
        if event == EVENT_SYSTEM_CAPTURESTART {
            let is_drag = class_of(window) == CLASS_OF_DRAGS && is_explorer(window);
            // Any other window that has the mouse now means that the drag is over.
            self.change(is_drag.then_some(window));
        } else if self.current.get() == Some(window) {
            self.change(None);
        }
    }

    fn change(&self, drag: Option<HWND>) {
        if self.current.replace(drag).is_some() != drag.is_some() {
            (self.report)(drag.is_some());
        }
    }
}

fn is_explorer(window: HWND) -> bool {
    let program = program_of(window).unwrap_or_default();
    let name = program.rsplit('\\').next().unwrap_or_default();
    name.eq_ignore_ascii_case("explorer.exe")
}

fn run(report: Box<dyn Fn(bool)>, ready: &SyncSender<u32>) {
    let state = State {
        report,
        current: Cell::new(None),
    };
    STATE.with(|slot| slot.set(Rc::new(state))).ok();
    let hooks = Hooks::new(Some(on_event));
    hooks.set(EVENT_SYSTEM_CAPTURESTART, true);
    hooks.set(EVENT_SYSTEM_CAPTUREEND, true);
    let mut message = MSG::default();
    // SAFETY: `message` is writable, and every message is passed on unchanged.
    unsafe {
        // Makes the queue that others can post to. Whether there is anything in it doesn't matter.
        PeekMessageW(&raw mut message, None, 0, 0, PM_NOREMOVE)
            .ok()
            .ok();
        if ready.send(GetCurrentThreadId()).is_ok() {
            while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&raw const message);
            }
        }
    }
    hooks.clear();
}

extern "system" fn on_event(
    _: HWINEVENTHOOK,
    event: u32,
    window: HWND,
    _: i32,
    _: i32,
    _: u32,
    _: u32,
) {
    if let Some(state) = STATE.with(|state| state.get().cloned()) {
        state.follow(event, window);
    }
}
