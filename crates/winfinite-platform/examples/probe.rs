//! Prints which window events arrive while something is dragged.

#[cfg(windows)]
fn main() {
    probe::run();
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
#[allow(unsafe_code)]
mod probe {
    use std::cell::Cell;
    use std::time::Instant;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
    use windows::Win32::UI::Input::KeyboardAndMouse::GetAsyncKeyState;
    use windows::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, FindWindowExW, GA_ROOT, GetAncestor, GetClassNameW, GetMessageW,
        GetWindowThreadProcessId, IsWindowVisible, MSG, SetTimer, WINEVENT_OUTOFCONTEXT, WM_TIMER,
    };
    use windows::core::w;

    thread_local! {
        static START: Instant = Instant::now();
        static LAST: Cell<(bool, usize, u32)> = const { Cell::new((false, 0, 0)) };
    }

    fn class(window: HWND) -> String {
        let mut class = [0; 256];
        // SAFETY: writable.
        let length = unsafe { GetClassNameW(window, &mut class) };
        String::from_utf16_lossy(&class[..length.max(0) as usize])
    }

    extern "system" fn seen(
        _: HWINEVENTHOOK,
        event: u32,
        window: HWND,
        object: i32,
        child: i32,
        thread: u32,
        time: u32,
    ) {
        let _ = time;
        // SAFETY: asks only.
        let root = unsafe { GetAncestor(window, GA_ROOT) };
        println!(
            "{} event {event:#x} {} in {} object {object} child {child} thread {thread}",
            START.with(|start| start.elapsed().as_millis()),
            class(window),
            class(root)
        );
    }

    pub fn run() {
        START.with(|_| ());
        // SAFETY: probe.
        unsafe {
            for (first, last) in [(8, 15), (0x8021, 0x8026)] {
                SetWinEventHook(first, last, None, Some(seen), 0, 0, WINEVENT_OUTOFCONTEXT);
            }
            SetTimer(None, 0, 30, None);
            println!("ready");
            let mut message = MSG::default();
            while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
                if message.message == WM_TIMER {
                    look();
                }
                DispatchMessageW(&raw const message);
            }
        }
    }

    fn look() {
        // SAFETY: asks only.
        unsafe {
            let is_down = GetAsyncKeyState(1) < 0;
            let mut after = None;
            let mut shown = 0;
            let mut owner = 0;
            let mut all = 0;
            while let Ok(window) = FindWindowExW(None, after, w!("SysDragImage"), None) {
                all += 1;
                if IsWindowVisible(window).as_bool() {
                    shown += 1;
                    GetWindowThreadProcessId(window, Some(&raw mut owner));
                }
                after = Some(window);
            }
            let now = (is_down, shown * 100 + all, owner);
            if LAST.replace(now) != now {
                println!(
                    "{} button {is_down} pictures {all} shown {shown} by {owner}",
                    START.with(|start| start.elapsed().as_millis()),
                );
            }
        }
    }
}
