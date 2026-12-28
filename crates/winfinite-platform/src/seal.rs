//! Encrypts data so that only the same Windows account can read it.

pub use system::{seal, unseal};

mod system {
    use std::io;

    pub fn seal(_data: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn unseal(_data: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}
