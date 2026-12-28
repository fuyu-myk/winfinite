//! Files that are dragged from one program to another.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Copy,
    Move,
}

pub use system::{DragWatch, drag_files};

mod system {
    use super::Effect;
    use crate::window::Handle;
    use std::io;
    use std::path::PathBuf;

    /// Starts a drag with the mouse button that is down, and returns when it is let go. Returns
    /// what the target did, or nothing if there was none.
    pub fn drag_files(
        _window: Handle,
        _files: &[PathBuf],
        _effect: Effect,
    ) -> io::Result<Option<Effect>> {
        Ok(None)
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
