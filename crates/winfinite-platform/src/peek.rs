//! Shows Windows' own taskbar for a moment while a bar has its place.

use crate::pinned::Frame;

/// Decides when the taskbar goes away again after it was asked for.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Peek {
    quiet_looks: u32,
}

impl Peek {
    pub const LOOKS_PER_SECOND: u32 = 2;
    const SECONDS: u32 = 5;

    /// `None` once it is over.
    pub fn look(self, is_in_use: bool, has_mouse: bool) -> Option<Peek> {
        let quiet_looks = if has_mouse { 0 } else { self.quiet_looks + 1 };
        let is_over = !has_mouse && !is_in_use;
        (!is_over && quiet_looks < Self::LOOKS_PER_SECOND * Self::SECONDS)
            .then_some(Peek { quiet_looks })
    }
}

/// A taskbar that hides itself leaves a thin line on the screen.
fn is_more_than_a_line(taskbar: Frame, screen: Frame) -> bool {
    const LINE: i32 = 8;
    let width = taskbar.right().min(screen.right()) - taskbar.x.max(screen.x);
    let height = taskbar.bottom().min(screen.bottom()) - taskbar.y.max(screen.y);
    width > LINE && height > LINE
}

#[cfg(windows)]
pub use system::{MOST_TRIES, is_up, raise};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::is_more_than_a_line;
    use crate::keys::go_to_tray_icons;
    use crate::pinned::to_frame;
    use crate::screen::{main_screen, whole};
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::WindowsAndMessaging::{GetWindowRect, SetForegroundWindow};

    pub const MOST_TRIES: u32 = 4;

    pub fn is_up(taskbar: HWND) -> bool {
        let mut rect = RECT::default();
        // SAFETY: the output is writable. A window that is gone isn't up.
        let has_rect = unsafe { GetWindowRect(taskbar, &raw mut rect) }.is_ok();
        let screen = whole(main_screen());
        has_rect && screen.is_some_and(|screen| is_more_than_a_line(to_frame(rect), screen))
    }

    /// A taskbar that hides itself comes up when it gets the keyboard, but not every time.
    /// Windows' own keys for it also work then.
    pub fn raise(taskbar: HWND, tries: u32) {
        if tries == 0 {
            // SAFETY: only asks Windows, which may refuse it.
            unsafe { SetForegroundWindow(taskbar) }.ok().ok();
        } else {
            go_to_tray_icons();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_taskbar_goes_when_it_is_left_alone() {
        let start = Peek::default();
        assert_eq!(start.look(false, false), None);
        assert_eq!(start.look(false, true), Some(start));
        let mut peek = Some(start);
        let looks = std::iter::from_fn(|| {
            peek = peek?.look(true, false);
            peek
        });
        assert_eq!(looks.count(), 9);
        let used = Peek { quiet_looks: 9 }.look(true, true);
        assert_eq!(used, Some(start));
    }

    #[test]
    fn a_line_at_the_edge_is_not_the_taskbar() {
        let screen = Frame {
            x: 0,
            y: 0,
            width: 1024,
            height: 768,
        };
        let at = |x, y, width, height| {
            let taskbar = Frame {
                x,
                y,
                width,
                height,
            };
            is_more_than_a_line(taskbar, screen)
        };
        assert!(at(0, 720, 1024, 48));
        assert!(!at(0, 766, 1024, 48));
        assert!(!at(0, -46, 1024, 48));
        assert!(at(0, 0, 62, 768));
        assert!(!at(-60, 0, 62, 768));
        assert!(!at(1024, 720, 1024, 48));
    }
}
