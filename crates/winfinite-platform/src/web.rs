//! Reads one page from the internet. Only for what the person switched on.

use std::time::Duration;

/// The other side asked not to be asked again for this long. Found inside of the error of `get`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("the server is busy")]
pub struct Busy(pub Duration);

/// Host names have at most 253 characters.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_host(host: &str) -> bool {
    let is_allowed = |letter: u8| letter.is_ascii_alphanumeric() || matches!(letter, b'.' | b'-');
    (1..=253).contains(&host.len()) && host.bytes().all(is_allowed)
}

/// Everything unusual has to be encoded with percent signs.
#[cfg_attr(not(windows), allow(dead_code))]
fn is_path(path: &str) -> bool {
    const LONGEST: usize = 8192;
    let is_allowed = |letter: u8| letter.is_ascii_graphic() && !matches!(letter, b'#' | b'\\');
    path.starts_with('/') && path.len() <= LONGEST && path.bytes().all(is_allowed)
}

/// Reads the number of seconds from the answer of a busy server.
#[cfg_attr(not(windows), allow(dead_code))]
fn busy(seconds: Option<u32>) -> Busy {
    const USUAL: u32 = 60;
    const LONGEST: u32 = 60 * 60;
    let seconds = seconds.unwrap_or(USUAL).clamp(1, LONGEST);
    Busy(Duration::from_secs(u64::from(seconds)))
}

pub use system::get;

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{busy, is_host, is_path};
    use std::ffi::c_void;
    use std::io;
    use std::time::{Duration, Instant};
    use windows::Win32::Networking::WinHttp::{
        ERROR_WINHTTP_TIMEOUT, INTERNET_DEFAULT_HTTPS_PORT, WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
        WINHTTP_DISABLE_AUTHENTICATION, WINHTTP_DISABLE_COOKIES, WINHTTP_DISABLE_REDIRECTS,
        WINHTTP_FLAG_ESCAPE_DISABLE, WINHTTP_FLAG_SECURE, WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2,
        WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3, WINHTTP_OPTION_DISABLE_FEATURE,
        WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, WINHTTP_OPTION_SECURE_PROTOCOLS,
        WINHTTP_QUERY_FLAG_NUMBER, WINHTTP_QUERY_RETRY_AFTER, WINHTTP_QUERY_STATUS_CODE,
        WinHttpCloseHandle, WinHttpConnect, WinHttpOpen, WinHttpOpenRequest,
        WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData, WinHttpReceiveResponse,
        WinHttpSendRequest, WinHttpSetOption, WinHttpSetTimeouts,
    };
    use windows::core::{Error, HSTRING, PCWSTR, w};

    const LARGEST: usize = 1 << 20;
    const PATIENCE_MILLIS: i32 = 5000;
    /// For everything together, so that nobody can send one byte every few seconds.
    const LONGEST: Duration = Duration::from_secs(15);

    /// `path` starts with a slash. Always encrypted, with limits on size and time. A page that
    /// doesn't exist is `NotFound`, and a server with too much to do is `Busy`.
    pub fn get(host: &str, path: &str) -> io::Result<Vec<u8>> {
        if !is_host(host) || !is_path(path) {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let started = Instant::now();
        let session = session()?;
        // SAFETY: the session is open and the name is null-terminated.
        let connection = Handle::new(unsafe {
            WinHttpConnect(
                session.0,
                &HSTRING::from(host),
                INTERNET_DEFAULT_HTTPS_PORT,
                0,
            )
        })?;
        let request = ask(&connection, path)?;
        match number(&request, WINHTTP_QUERY_STATUS_CODE) {
            Some(200) => read(&request, started),
            Some(404) => Err(io::ErrorKind::NotFound.into()),
            Some(429 | 503) => Err(io::Error::other(busy(number(
                &request,
                WINHTTP_QUERY_RETRY_AFTER,
            )))),
            Some(status) => Err(io::Error::other(format!("status {status}"))),
            None => Err(io::ErrorKind::InvalidData.into()),
        }
    }

    struct Handle(*mut c_void);

    impl Handle {
        fn new(handle: *mut c_void) -> io::Result<Handle> {
            if handle.is_null() {
                Err(failure(Error::from_thread()))
            } else {
                Ok(Handle(handle))
            }
        }

        fn set(&self, option: u32, value: u32) -> io::Result<()> {
            let value = value.to_ne_bytes();
            // SAFETY: the handle is open and these options take one number.
            unsafe { WinHttpSetOption(Some(self.0.cast_const()), option, Some(&value)) }
                .map_err(failure)
        }
    }

    impl Drop for Handle {
        fn drop(&mut self) {
            // SAFETY: opened by WinHTTP and closed once.
            unsafe { WinHttpCloseHandle(self.0) }.ok();
        }
    }

    /// Only a page that doesn't exist may look like `NotFound`.
    fn failure(error: Error) -> io::Error {
        let error = io::Error::from(error);
        match error.raw_os_error().map(i32::cast_unsigned) {
            Some(ERROR_WINHTTP_TIMEOUT) => io::ErrorKind::TimedOut.into(),
            _ => io::Error::other(error),
        }
    }

    /// Uses the proxy from the settings of Windows.
    fn session() -> io::Result<Handle> {
        // SAFETY: the texts are constants.
        let session = Handle::new(unsafe {
            WinHttpOpen(
                w!("WinFinite"),
                WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
                PCWSTR::null(),
                PCWSTR::null(),
                0,
            )
        })?;
        let protocols = WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_2 | WINHTTP_FLAG_SECURE_PROTOCOL_TLS1_3;
        session.set(WINHTTP_OPTION_SECURE_PROTOCOLS, protocols)?;
        let patience = PATIENCE_MILLIS.unsigned_abs();
        session.set(WINHTTP_OPTION_RECEIVE_RESPONSE_TIMEOUT, patience)?;
        // SAFETY: the session is open.
        unsafe {
            WinHttpSetTimeouts(
                session.0,
                PATIENCE_MILLIS,
                PATIENCE_MILLIS,
                PATIENCE_MILLIS,
                PATIENCE_MILLIS,
            )
        }
        .map_err(failure)?;
        Ok(session)
    }

    /// Returns the request when the head of the answer is there.
    fn ask(connection: &Handle, path: &str) -> io::Result<Handle> {
        // SAFETY: the connection is open and the texts are null-terminated.
        let request = Handle::new(unsafe {
            WinHttpOpenRequest(
                connection.0,
                w!("GET"),
                &HSTRING::from(path),
                PCWSTR::null(),
                PCWSTR::null(),
                std::ptr::null(),
                WINHTTP_FLAG_SECURE | WINHTTP_FLAG_ESCAPE_DISABLE,
            )
        })?;
        request.set(
            WINHTTP_OPTION_DISABLE_FEATURE,
            WINHTTP_DISABLE_COOKIES | WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION,
        )?;
        // SAFETY: the request is open and has no further headers and no contents.
        unsafe {
            WinHttpSendRequest(request.0, None, None, 0, 0, 0).map_err(failure)?;
            WinHttpReceiveResponse(request.0, std::ptr::null_mut()).map_err(failure)?;
        }
        Ok(request)
    }

    fn number(request: &Handle, header: u32) -> Option<u32> {
        let mut value = 0_u32;
        let mut size = size_of::<u32>() as u32;
        // SAFETY: the output is writable and `size` is its size.
        unsafe {
            WinHttpQueryHeaders(
                request.0,
                header | WINHTTP_QUERY_FLAG_NUMBER,
                PCWSTR::null(),
                Some((&raw mut value).cast()),
                &raw mut size,
                std::ptr::null_mut(),
            )
        }
        .ok()?;
        Some(value)
    }

    fn read(request: &Handle, started: Instant) -> io::Result<Vec<u8>> {
        let mut page = Vec::new();
        let mut part = vec![0_u8; 16 << 10];
        loop {
            if started.elapsed() > LONGEST {
                return Err(io::ErrorKind::TimedOut.into());
            }
            let (mut ready, mut count) = (0, 0);
            // SAFETY: the outputs are writable, and no more is read than the buffer can hold.
            // Asking for more than is ready would wait until all of it is there.
            unsafe {
                WinHttpQueryDataAvailable(request.0, &raw mut ready).map_err(failure)?;
                let size = ready.min(part.len() as u32);
                if size > 0 {
                    let buffer = part.as_mut_ptr().cast();
                    WinHttpReadData(request.0, buffer, size, &raw mut count).map_err(failure)?;
                }
            }
            let new = part.get(..count as usize).unwrap_or_default();
            if new.is_empty() {
                return Ok(page);
            } else if page.len() + new.len() > LARGEST {
                return Err(io::ErrorKind::FileTooLarge.into());
            }
            page.extend_from_slice(new);
        }
    }
}

#[cfg(not(windows))]
mod system {
    use std::io;

    pub fn get(_: &str, _: &str) -> io::Result<Vec<u8>> {
        Err(io::ErrorKind::Unsupported.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_plain_addresses_are_asked() {
        assert!(is_host("example.com"));
        assert!(is_host("a-1.example.com"));
        let hosts = [
            "",
            "a b",
            "a\r\nb",
            "a/b",
            "a:80",
            "user@a",
            "\u{e4}.com",
            "a\0",
        ];
        for host in hosts {
            assert!(!is_host(host), "{host:?}");
        }
        assert!(!is_host(&"a".repeat(254)));
        assert!(is_path("/"));
        assert!(is_path("/api/get?track_name=A%20B&duration=12"));
        let paths = [
            "",
            "api",
            "/a b",
            "/a\r\nHost: b",
            "/\u{e4}",
            "/a#b",
            "/a\\b",
            "/a\0",
        ];
        for path in paths {
            assert!(!is_path(path), "{path:?}");
        }
        assert!(!is_path(&format!("/{}", "a".repeat(9000))));
    }

    #[test]
    fn a_busy_server_is_left_alone_for_a_sensible_time() {
        assert_eq!(busy(Some(7)), Busy(Duration::from_secs(7)));
        assert_eq!(busy(Some(0)), Busy(Duration::from_secs(1)));
        assert_eq!(busy(None), Busy(Duration::from_secs(60)));
        assert_eq!(busy(Some(u32::MAX)), Busy(Duration::from_secs(3600)));
    }
}
