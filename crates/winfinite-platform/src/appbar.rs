//! Keeps other windows away from an edge of the screen, as Windows' taskbar does.

use crate::bar::Edge;
use crate::pinned::Frame;

/// The strip at an edge of the screen.
pub fn strip(screen: Frame, edge: Edge, thickness: i32) -> Frame {
    match edge {
        Edge::Bottom => Frame {
            y: screen.bottom() - thickness,
            height: thickness,
            ..screen
        },
        Edge::Left => Frame {
            width: thickness,
            ..screen
        },
        Edge::Right => Frame {
            x: screen.right() - thickness,
            width: thickness,
            ..screen
        },
    }
}

#[cfg(windows)]
pub use system::AppBar;

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::strip;
    use crate::bar::Edge;
    use crate::pinned::{Frame, to_frame};
    use std::cell::Cell;
    use windows::Win32::Foundation::{HWND, RECT};
    use windows::Win32::UI::Shell::{
        ABE_BOTTOM, ABE_LEFT, ABE_RIGHT, ABM_NEW, ABM_QUERYPOS, ABM_REMOVE, ABM_SETPOS, APPBARDATA,
        SHAppBarMessage,
    };

    /// The part of the screen that Explorer keeps free for a window.
    pub struct AppBar {
        window: HWND,
        /// What the window is sent when something changes.
        message: u32,
        granted: Cell<Option<Frame>>,
    }

    impl AppBar {
        pub fn new(window: HWND, message: u32) -> AppBar {
            AppBar {
                window,
                message,
                granted: Cell::default(),
            }
        }

        /// Explorer started again and knows nothing.
        pub fn forget(&self) {
            self.granted.set(None);
        }

        /// Asks for a strip at an edge, and returns the one that it got.
        pub fn ask_for(&self, wanted: Frame, edge: Edge) -> Frame {
            let mut data = self.data();
            if self.granted.get().is_none() {
                data.uCallbackMessage = self.message;
                tell(ABM_NEW, &mut data);
            }
            let (side, thickness) = match edge {
                Edge::Bottom => (ABE_BOTTOM, wanted.height),
                Edge::Left => (ABE_LEFT, wanted.width),
                Edge::Right => (ABE_RIGHT, wanted.width),
            };
            data.uEdge = side;
            data.rc = to_rect(wanted);
            // Other bars at the same edge move this one away from it.
            tell(ABM_QUERYPOS, &mut data);
            let mut granted = strip(to_frame(data.rc), edge, thickness);
            if self.granted.get() != Some(granted) {
                data.rc = to_rect(granted);
                tell(ABM_SETPOS, &mut data);
                granted = to_frame(data.rc);
                self.granted.set(Some(granted));
            }
            granted
        }

        pub fn free(&self) {
            if self.granted.take().is_some() {
                tell(ABM_REMOVE, &mut self.data());
            }
        }

        fn data(&self) -> APPBARDATA {
            APPBARDATA {
                cbSize: size_of::<APPBARDATA>() as u32,
                hWnd: self.window,
                ..Default::default()
            }
        }
    }

    fn to_rect(frame: Frame) -> RECT {
        RECT {
            left: frame.x,
            top: frame.y,
            right: frame.right(),
            bottom: frame.bottom(),
        }
    }

    fn tell(message: u32, data: &mut APPBARDATA) {
        // SAFETY: `data` is initialized and writable.
        unsafe { SHAppBarMessage(message, data) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCREEN: Frame = Frame {
        x: 0,
        y: 0,
        width: 1920,
        height: 1080,
    };

    #[test]
    fn strips_lie_at_their_edge() {
        let cases = [
            (Edge::Bottom, (0, 1000, 1920, 80)),
            (Edge::Left, (0, 0, 80, 1080)),
            (Edge::Right, (1840, 0, 80, 1080)),
        ];
        for (edge, (x, y, width, height)) in cases {
            let expected = Frame {
                x,
                y,
                width,
                height,
            };
            assert_eq!(strip(SCREEN, edge, 80), expected, "{edge:?}");
        }
    }
}
