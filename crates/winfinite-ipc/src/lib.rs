//! Search and status only. The protocol can't open files, run commands or accept paths to read.

pub mod frame;
pub mod protocol;

#[cfg(windows)]
mod backend;
#[cfg(windows)]
pub mod pipe;

#[cfg(windows)]
pub use backend::ServiceBackend;

pub const PIPE_NAME: &str = r"\\.\pipe\WinFiniteSearch";
pub const SERVICE_NAME: &str = "WinFiniteIndex";
