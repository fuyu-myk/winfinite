#![allow(unsafe_code)]

use std::io;
use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::PSECURITY_DESCRIPTOR;
use windows::core::HSTRING;

/// An owned access list and owner.
pub struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

// SAFETY: the descriptor is heap memory with one owner and no ties to the thread that made it.
unsafe impl Send for SecurityDescriptor {}

impl SecurityDescriptor {
    /// Parses the security descriptor definition language.
    pub fn parse(sddl: &str) -> io::Result<SecurityDescriptor> {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: the string is null-terminated and `descriptor` is writable.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                &HSTRING::from(sddl),
                SDDL_REVISION_1,
                &raw mut descriptor,
                None,
            )
        }?;
        Ok(SecurityDescriptor(descriptor))
    }

    /// Valid for as long as `self`.
    pub fn as_raw(&self) -> PSECURITY_DESCRIPTOR {
        self.0
    }
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the conversion function and freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}
