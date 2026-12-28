//! The menus of the bar in place of Windows' taskbar.

/// A line of a menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Item {
    Choice { number: usize, label: String },
    Line,
}

/// An `&` would underline the next letter.
#[cfg_attr(not(windows), allow(dead_code))]
fn menu_label(label: &str) -> String {
    const MOST_LETTERS: usize = 60;
    let mut short: String = label.chars().take(MOST_LETTERS).collect();
    if short.len() < label.len() {
        short.push_str("...");
    }
    short.replace('&', "&&")
}

#[cfg(windows)]
pub(crate) use system::choose;

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Item, menu_label};
    use crate::bar::Edge;
    use crate::front::first_app;
    use crate::programs::is_own_without_buttons;
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, DestroyMenu, GetForegroundWindow, GetShellWindow,
        MF_SEPARATOR, MF_STRING, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_CENTERALIGN,
        TPM_LEFTALIGN, TPM_NONOTIFY, TPM_RETURNCMD, TPM_RIGHTALIGN, TPM_RIGHTBUTTON,
        TPM_VCENTERALIGN, TrackPopupMenu,
    };
    use windows::core::{HSTRING, PCWSTR};

    /// Shows a menu and waits for it. It takes the keyboard, and gives it back.
    pub fn choose(bar: HWND, items: &[Item], edge: Edge, (x, y): (i32, i32)) -> Option<usize> {
        let side = match edge {
            Edge::Bottom => TPM_CENTERALIGN | TPM_BOTTOMALIGN,
            Edge::Left => TPM_LEFTALIGN | TPM_VCENTERALIGN,
            Edge::Right => TPM_RIGHTALIGN | TPM_VCENTERALIGN,
        };
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | side;
        // SAFETY: the menu is created, shown and destroyed here. The window has to be in
        // front, or the menu wouldn't close when the user clicks elsewhere.
        unsafe {
            let before = GetForegroundWindow();
            let menu = CreatePopupMenu().ok()?;
            for item in items {
                match item {
                    Item::Line => AppendMenuW(menu, MF_SEPARATOR, 0, PCWSTR::null()),
                    Item::Choice { number, label } => {
                        let label = HSTRING::from(menu_label(label));
                        AppendMenuW(menu, MF_STRING, *number, &label)
                    }
                }
                .ok();
            }
            SetForegroundWindow(bar).ok().ok();
            let chosen = TrackPopupMenu(menu, flags, x, y, None, bar, None);
            DestroyMenu(menu).ok();
            if GetForegroundWindow() == bar {
                SetForegroundWindow(next(before)).ok().ok();
            }
            usize::try_from(chosen.0).ok().filter(|number| *number != 0)
        }
    }

    /// The search and the pages of the island close when a menu opens. The program below them gets
    /// the keyboard then, or the desktop.
    fn next(before: HWND) -> HWND {
        if !is_own_without_buttons(before) {
            return before;
        }
        // SAFETY: takes no arguments.
        first_app().unwrap_or_else(|| unsafe { GetShellWindow() })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_are_shown_as_they_are() {
        assert_eq!(menu_label("Q&A"), "Q&&A");
        assert_eq!(menu_label(&"ab".repeat(60)).len(), 63);
    }
}
