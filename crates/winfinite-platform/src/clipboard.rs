//! What is copied in any program. Whatever a program marks as private is left out.

#[cfg(windows)]
mod convert;
mod formats;
#[cfg(windows)]
mod open;
#[cfg(windows)]
mod watch;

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

#[cfg(not(windows))]
pub use other::ClipboardWatch;
#[cfg(windows)]
pub use watch::ClipboardWatch;

#[cfg(not(windows))]
mod other {
    use super::Copied;
    use std::io;

    pub struct ClipboardWatch;

    impl ClipboardWatch {
        pub fn start(_: impl Fn(Copied) + Send + 'static) -> io::Result<ClipboardWatch> {
            Ok(ClipboardWatch)
        }

        pub fn put(&self, _: Copied) {}
    }
}
