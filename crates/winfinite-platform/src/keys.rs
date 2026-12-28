//! What Windows opens with its own keys.

pub use system::{open_notifications, open_start};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_KEYBOARD, KEYBD_EVENT_FLAGS, KEYBDINPUT, KEYEVENTF_KEYUP, SendInput,
        VIRTUAL_KEY, VK_LWIN, VK_N,
    };

    /// Opens the Start menu, or closes it.
    pub fn open_start() {
        press(&[VK_LWIN]);
    }

    /// Opens Windows' notifications with the calendar, or closes them.
    pub fn open_notifications() {
        press(&[VK_LWIN, VK_N]);
    }

    fn press(keys: &[VIRTUAL_KEY]) {
        let input = |key: VIRTUAL_KEY, flags: KEYBD_EVENT_FLAGS| INPUT {
            r#type: INPUT_KEYBOARD,
            Anonymous: INPUT_0 {
                ki: KEYBDINPUT {
                    wVk: key,
                    dwFlags: flags,
                    ..Default::default()
                },
            },
        };
        let down = keys.iter().map(|key| input(*key, KEYBD_EVENT_FLAGS(0)));
        let up = keys.iter().rev().map(|key| input(*key, KEYEVENTF_KEYUP));
        let inputs: Vec<INPUT> = down.chain(up).collect();
        // SAFETY: the inputs are initialized and tell their size. If Windows refuses them,
        // nothing happens.
        unsafe { SendInput(&inputs, size_of::<INPUT>() as i32) };
    }
}

/// Does nothing outside Windows.
#[cfg(not(windows))]
mod system {
    pub fn open_start() {}

    pub fn open_notifications() {}
}
