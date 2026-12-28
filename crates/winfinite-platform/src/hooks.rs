//! Notifications about the windows of other programs. Nothing is loaded into those for it.
#![allow(unsafe_code)]

use std::cell::RefCell;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Accessibility::{
    HWINEVENTHOOK, SetWinEventHook, UnhookWinEvent, WINEVENTPROC,
};
use windows::Win32::UI::WindowsAndMessaging::{
    EVENT_OBJECT_REORDER, EVENT_OBJECT_SHOW, FindWindowW, GetDesktopWindow,
    GetWindowThreadProcessId, WINEVENT_OUTOFCONTEXT, WINEVENT_SKIPOWNPROCESS,
};
use windows::core::w;

/// Belongs to the thread that made it, which has to run a message loop.
pub struct Hooks {
    callback: WINEVENTPROC,
    active: RefCell<Vec<(u32, HWINEVENTHOOK)>>,
}

impl Hooks {
    pub fn new(callback: WINEVENTPROC) -> Hooks {
        Hooks {
            callback,
            active: RefCell::default(),
        }
    }

    pub fn set(&self, event: u32, is_wanted: bool) {
        let mut active = self.active.borrow_mut();
        let known = active.iter().position(|(known, _)| *known == event);
        match known {
            None if is_wanted => {
                let Some(process) = sender_of(event) else {
                    return;
                };
                let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
                // SAFETY: the callback is a function, so it lives as long as the program. It runs
                // on this thread.
                let hook = unsafe {
                    SetWinEventHook(event, event, None, self.callback, process, 0, flags)
                };
                if !hook.is_invalid() {
                    active.push((event, hook));
                }
            }
            Some(index) if !is_wanted => remove(active.swap_remove(index).1),
            _ => {}
        }
    }

    pub fn clear(&self) {
        self.active
            .take()
            .into_iter()
            .for_each(|(_, hook)| remove(hook));
    }
}

/// Whether the order of the windows on the screen changed, not the order inside of one.
pub fn is_on_screen(window: HWND) -> bool {
    // SAFETY: takes no arguments.
    window == unsafe { GetDesktopWindow() }
}

fn remove(hook: HWINEVENTHOOK) {
    // SAFETY: installed by this thread and removed once.
    unsafe { UnhookWinEvent(hook) }.ok().ok();
}

/// The process to listen to, or zero for all. Programs reorder and show their windows all the time,
/// and only Explorer is of interest there.
fn sender_of(event: u32) -> Option<u32> {
    if !matches!(event, EVENT_OBJECT_REORDER | EVENT_OBJECT_SHOW) {
        return Some(0);
    }
    let mut process = 0;
    // SAFETY: the output is writable.
    unsafe {
        let taskbar = FindWindowW(w!("Shell_TrayWnd"), None).ok()?;
        GetWindowThreadProcessId(taskbar, Some(&raw mut process));
    }
    Some(process).filter(|process| *process != 0)
}
