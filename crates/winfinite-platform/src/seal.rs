//! Encrypts data so that only the same Windows account can read it.

pub use system::{seal, unseal};

/// Overwrites data that shouldn't stay in memory.
pub fn wipe(data: &mut [u8]) {
    data.fill(0);
    // Otherwise the compiler may leave out a write that nobody reads.
    std::hint::black_box(data);
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::wipe;
    use std::io;
    use windows::Win32::Foundation::{HLOCAL, LocalFree};
    use windows::Win32::Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    };
    use windows::core::{PCWSTR, Result};

    pub fn seal(data: &[u8]) -> io::Result<Vec<u8>> {
        convert(data, |input, output| {
            // SAFETY: both point to valid blobs, and Windows only reads the input.
            unsafe {
                let name = PCWSTR::null();
                CryptProtectData(input, name, None, None, None, QUIET, output)
            }
        })
    }

    /// Fails for data that was changed or that belongs to another account.
    pub fn unseal(data: &[u8]) -> io::Result<Vec<u8>> {
        convert(data, |input, output| {
            // SAFETY: both point to valid blobs, and Windows only reads the input.
            unsafe { CryptUnprotectData(input, None, None, None, None, QUIET, output) }
        })
    }

    const QUIET: u32 = CRYPTPROTECT_UI_FORBIDDEN;

    fn convert(
        data: &[u8],
        act: impl FnOnce(*const CRYPT_INTEGER_BLOB, *mut CRYPT_INTEGER_BLOB) -> Result<()>,
    ) -> io::Result<Vec<u8>> {
        let input = CRYPT_INTEGER_BLOB {
            cbData: u32::try_from(data.len()).map_err(|_| io::ErrorKind::FileTooLarge)?,
            pbData: data.as_ptr().cast_mut(),
        };
        let mut output = Allocated(CRYPT_INTEGER_BLOB::default());
        act(&raw const input, &raw mut output.0)?;
        Ok(output.bytes().to_vec())
    }

    /// Memory that Windows allocated for a result.
    struct Allocated(CRYPT_INTEGER_BLOB);

    impl Allocated {
        fn bytes(&mut self) -> &mut [u8] {
            if self.0.pbData.is_null() {
                return &mut [];
            }
            // SAFETY: Windows allocated this many bytes, and nobody else knows about them.
            unsafe { std::slice::from_raw_parts_mut(self.0.pbData, self.0.cbData as usize) }
        }
    }

    impl Drop for Allocated {
        fn drop(&mut self) {
            wipe(self.bytes());
            // SAFETY: allocated by Windows and freed once. Null is allowed.
            unsafe { LocalFree(Some(HLOCAL(self.0.pbData.cast()))) };
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::io;

    pub fn seal(_: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    pub fn unseal(_: &[u8]) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wiped_data_is_gone() {
        let mut data = b"secret".to_vec();
        wipe(&mut data);
        assert_eq!(data, [0; 6]);
    }

    #[cfg(windows)]
    #[test]
    fn only_untouched_data_comes_back() {
        let data = b"a pinned text".repeat(100);
        let sealed = seal(&data).unwrap();
        assert!(!sealed.windows(8).any(|part| part == b"a pinned"));
        assert_eq!(unseal(&sealed).unwrap(), data);
        let middle = sealed.len() / 2;
        let changed = [&sealed[..middle], &[!sealed[middle]], &sealed[middle + 1..]].concat();
        for broken in [&changed[..], &sealed[..middle], b"foreign", b""] {
            assert!(unseal(broken).is_err());
        }
    }
}
