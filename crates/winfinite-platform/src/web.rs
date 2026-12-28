//! Reads one page from the internet. Only for what the person switched on.

pub use system::get;

mod system {
    use std::io;

    /// `path` starts with a slash. Always encrypted, with limits on size and time.
    pub fn get(_host: &str, _path: &str) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
