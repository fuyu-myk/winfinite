//! Files that are dragged from one program to another.

#[cfg(windows)]
mod carry;
#[cfg(windows)]
mod watch;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    Copy,
    Move,
}

#[cfg(windows)]
pub use carry::drag_files;
#[cfg(not(windows))]
pub use other::{DragWatch, drag_files};
#[cfg(windows)]
pub use watch::DragWatch;

/// The numbers that Windows has for effects.
#[cfg_attr(not(windows), allow(dead_code))]
const COPY: u32 = 1;
#[cfg_attr(not(windows), allow(dead_code))]
const MOVE: u32 = 2;

/// What came of a drag.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Debug, Clone, Copy, Default)]
struct Outcome {
    /// What Explorer says that it did.
    logical: Option<u32>,
    /// What is left for the source to know. After a move it doesn't always say so.
    performed: Option<u32>,
    /// What every target answers. Explorer answers with nothing when it moved the files itself.
    answered: u32,
    /// Whether the files were let go above a window of this program.
    is_at_home: bool,
    are_gone: bool,
}

impl Outcome {
    /// Some targets leave it to the source to delete what they moved. This one never does, so
    /// only files that are gone were moved.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn effect(self) -> Option<Effect> {
        let answered = if self.is_at_home { 0 } else { self.answered };
        let done = self.logical.or(self.performed).unwrap_or(answered);
        if done & MOVE != 0 && self.are_gone {
            Some(Effect::Move)
        } else {
            (done & (COPY | MOVE) != 0).then_some(Effect::Copy)
        }
    }
}

#[cfg(not(windows))]
mod other {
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

#[cfg(test)]
mod tests {
    use super::*;

    fn told(logical: u32, answered: u32) -> Outcome {
        Outcome {
            logical: Some(logical),
            performed: Some(logical),
            answered,
            ..Outcome::default()
        }
    }

    #[test]
    fn a_copy_leaves_the_files() {
        assert_eq!(told(COPY, COPY).effect(), Some(Effect::Copy));
        let other_program = Outcome {
            answered: COPY,
            ..Outcome::default()
        };
        assert_eq!(other_program.effect(), Some(Effect::Copy));
    }

    #[test]
    fn only_files_that_are_gone_were_moved() {
        let moved = Outcome {
            are_gone: true,
            ..told(MOVE, 0)
        };
        assert_eq!(moved.effect(), Some(Effect::Move));
        let some_skipped = told(MOVE, 0);
        assert_eq!(some_skipped.effect(), Some(Effect::Copy));
        let left_to_us = told(MOVE, MOVE);
        assert_eq!(left_to_us.effect(), Some(Effect::Copy));
    }

    #[test]
    fn nothing_happened() {
        assert_eq!(Outcome::default().effect(), None);
        let deleted_meanwhile = Outcome {
            are_gone: true,
            ..Outcome::default()
        };
        assert_eq!(deleted_meanwhile.effect(), None);
        let dropped_at_home = Outcome {
            answered: COPY | MOVE,
            is_at_home: true,
            ..Outcome::default()
        };
        assert_eq!(dropped_at_home.effect(), None);
        // The mouse can be back before Explorer is done.
        let back_early = Outcome {
            is_at_home: true,
            ..told(COPY, COPY)
        };
        assert_eq!(back_early.effect(), Some(Effect::Copy));
    }
}
