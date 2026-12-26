//! Search and status only. The protocol can't open files, run commands or accept paths to read.

pub mod frame;
pub mod protocol;

#[cfg(windows)]
mod backend;
#[cfg(windows)]
pub mod pipe;
#[cfg(windows)]
pub mod security;

#[cfg(windows)]
pub use backend::ServiceBackend;

pub const PIPE_NAME: &str = r"\\.\pipe\WinFiniteSearch";
pub const SERVICE_NAME: &str = "WinFiniteIndex";

/// The service's own identity, derived from its name.
pub const SERVICE_SID: &str = "S-1-5-80-1764875889-841879936-1061525693-2276871885-2274969780";
