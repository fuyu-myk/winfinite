//! What is copied in any program. Whatever a program marks as private is left out.

use crate::icons::Icon;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Copied {
    Text(String),
    Picture(CopiedPicture),
    Files(Vec<PathBuf>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CopiedPicture {
    pub png: Arc<[u8]>,
    pub width: u32,
    pub height: u32,
    /// Small enough to be shown in a list.
    pub preview: Icon,
}

pub use system::ClipboardWatch;

mod system {
    use super::Copied;
    use std::io;

    /// Follows the clipboard until it is dropped.
    pub struct ClipboardWatch;

    impl ClipboardWatch {
        /// Doesn't report what was copied before the start, nor what `put` copies.
        pub fn start(_report: impl Fn(Copied) + Send + 'static) -> io::Result<ClipboardWatch> {
            Ok(ClipboardWatch)
        }

        pub fn put(&self, _content: Copied) {}
    }
}
