//! Named pipes with deadlines. Local clients only.
#![allow(unsafe_code)]

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::marker::PhantomData;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_PENDING, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED,
    ERROR_PIPE_NOT_CONNECTED, HANDLE, HLOCAL, LocalFree, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT,
    WIN32_ERROR,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, RevertToSelf, SECURITY_ATTRIBUTES, TOKEN_QUERY,
    TOKEN_USER, TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IMPERSONATION, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, ImpersonateNamedPipeClient,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentThread, OpenThreadToken, SetEvent, WaitForMultipleObjects,
};
use windows::core::{Error, HSTRING, PCWSTR, PWSTR};

/// Read, write and query, but not the right to create further instances of the pipe.
const CLIENT_ACCESS: u32 = 0x0012_019B;

/// Full control for the service, client access for people logged on at this computer, and nothing
/// for anyone coming from the network.
const ACCESS_LIST: &str = "D:P(D;;GA;;;NU)(A;;GA;;;SY)(A;;GA;;;OW)(A;;0x12019b;;;IU)";

const BUFFER_BYTES: u32 = 64 * 1024;
const RETRY: Duration = Duration::from_millis(10);

/// A signal that stops pending pipe operations.
pub struct Event(OwnedHandle);

impl Event {
    pub fn new() -> io::Result<Event> {
        // SAFETY: creates an unnamed manual-reset event with default security.
        let handle = unsafe { CreateEventW(None, true, false, PCWSTR::null()) }?;
        Ok(Event(owned(handle)))
    }

    pub fn set(&self) -> io::Result<()> {
        // SAFETY: the handle is an open event.
        Ok(unsafe { SetEvent(raw(&self.0)) }?)
    }

    /// Waits for the signal. Returns whether it was set.
    pub fn wait(&self, timeout: Duration) -> io::Result<bool> {
        Ok(wait(&[raw(&self.0)], Some(timeout))? == Some(0))
    }
}

/// One end of a connected pipe.
pub struct Pipe {
    handle: OwnedHandle,
    done: Event,
    stop: Option<Arc<Event>>,
    deadline: Option<Instant>,
}

impl Pipe {
    /// Applies to all following reads and writes together.
    pub fn set_timeout(&mut self, timeout: Duration) {
        self.deadline = Some(Instant::now() + timeout);
    }

    pub fn server_process_id(&self) -> io::Result<u32> {
        let mut id = 0;
        // SAFETY: the handle is an open pipe and `id` is writable.
        unsafe { GetNamedPipeServerProcessId(raw(&self.handle), &raw mut id) }?;
        Ok(id)
    }

    /// Acts as the connected client on this thread until the guard is dropped.
    pub fn impersonate(&self) -> io::Result<Impersonation<'_>> {
        // SAFETY: the handle is an open pipe. The guard reverts the thread.
        unsafe { ImpersonateNamedPipeClient(raw(&self.handle)) }?;
        Ok(Impersonation {
            pipe: PhantomData,
            not_send: PhantomData,
        })
    }

    /// The connected client's security identifier.
    pub fn client_user(&self) -> io::Result<String> {
        let _client = self.impersonate()?;
        let mut token = HANDLE::default();
        // SAFETY: the pseudo handle for the current thread is always valid. `token` is writable.
        unsafe { OpenThreadToken(GetCurrentThread(), TOKEN_QUERY, true, &raw mut token) }?;
        let token = owned(token);
        // Pointer-aligned storage for TOKEN_USER and the identifier that follows it.
        let mut buffer = [0usize; 32];
        let mut len = 0;
        // SAFETY: the buffer is writable for the length given.
        unsafe {
            GetTokenInformation(
                raw(&token),
                TokenUser,
                Some(buffer.as_mut_ptr().cast()),
                size_of_val(&buffer) as u32,
                &raw mut len,
            )
        }?;
        // SAFETY: on success the buffer starts with an initialized TOKEN_USER, and it is aligned.
        let user = unsafe { &*buffer.as_ptr().cast::<TOKEN_USER>() };
        let mut text = PWSTR::null();
        // SAFETY: the identifier points into `buffer`, which is still alive.
        unsafe { ConvertSidToStringSidW(user.User.Sid, &raw mut text) }?;
        // SAFETY: on success `text` is a null-terminated string owned by the caller.
        let sid = unsafe { text.to_string() };
        // SAFETY: the string was allocated by ConvertSidToStringSidW and isn't used again.
        unsafe { LocalFree(Some(HLOCAL(text.0.cast()))) };
        sid.map_err(io::Error::other)
    }

    /// Runs one overlapped operation to completion, cancellation or timeout.
    fn run(
        &self,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> io::Result<usize> {
        let handle = raw(&self.handle);
        let mut overlapped = OVERLAPPED {
            hEvent: raw(&self.done.0),
            ..Default::default()
        };
        let state = &raw mut overlapped;
        match start(handle, state) {
            Ok(()) => {}
            Err(e) if is(&e, ERROR_IO_PENDING) => {
                let mut handles = vec![raw(&self.done.0)];
                handles.extend(self.stop.as_ref().map(|stop| raw(&stop.0)));
                let left = self
                    .deadline
                    .map(|deadline| deadline.saturating_duration_since(Instant::now()));
                let finished = wait(&handles, left);
                if !matches!(finished, Ok(Some(0))) {
                    // SAFETY: cancels only the operation started above.
                    unsafe { CancelIoEx(handle, Some(state)) }.ok();
                    let mut ignored = 0;
                    // SAFETY: waits until the kernel no longer uses `overlapped` or the buffer.
                    unsafe { GetOverlappedResult(handle, state, &raw mut ignored, true) }.ok();
                    return Err(match finished? {
                        None => io::ErrorKind::TimedOut.into(),
                        Some(_) => io::ErrorKind::Interrupted.into(),
                    });
                }
            }
            Err(e) => return Err(e.into()),
        }
        let mut transferred = 0;
        // SAFETY: the operation has finished and `overlapped` is still valid.
        unsafe { GetOverlappedResult(handle, state, &raw mut transferred, true) }?;
        Ok(transferred as usize)
    }
}

impl Read for Pipe {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let result = self.run(|handle, overlapped| {
            // SAFETY: `run` keeps `overlapped` alive until the operation ends, and `buffer`
            // outlives this call.
            unsafe { ReadFile(handle, Some(buffer), None, Some(overlapped)) }
        });
        match result {
            Err(e) if closed(&e) => Ok(0),
            // `read_exact` would retry an interrupted read.
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                Err(io::ErrorKind::ConnectionAborted.into())
            }
            other => other,
        }
    }
}

impl Write for Pipe {
    fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
        let result = self.run(|handle, overlapped| {
            // SAFETY: as for reads.
            unsafe { WriteFile(handle, Some(buffer), None, Some(overlapped)) }
        });
        match result {
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {
                Err(io::ErrorKind::ConnectionAborted.into())
            }
            other => other,
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Reverts to the service's own identity when dropped.
pub struct Impersonation<'a> {
    pipe: PhantomData<&'a Pipe>,
    not_send: PhantomData<*const ()>,
}

impl Drop for Impersonation<'_> {
    fn drop(&mut self) {
        // SAFETY: ends the impersonation started on this thread.
        if unsafe { RevertToSelf() }.is_err() {
            // Continuing under the wrong identity would be unsafe.
            std::process::abort();
        }
    }
}

/// Accepts connections on a pipe name that this process claimed first.
pub struct PipeListener {
    name: HSTRING,
    security: SecurityDescriptor,
    stop: Arc<Event>,
    next: Pipe,
}

impl PipeListener {
    /// Fails when another process already owns the name.
    pub fn bind(name: &str, stop: Arc<Event>) -> io::Result<PipeListener> {
        let name = HSTRING::from(name);
        let security = SecurityDescriptor::parse(ACCESS_LIST)?;
        let next = create_instance(&name, &security, &stop, FILE_FLAG_FIRST_PIPE_INSTANCE)?;
        Ok(PipeListener {
            name,
            security,
            stop,
            next,
        })
    }

    /// Waits for a client. `None` once the stop event is set.
    pub fn accept(&mut self) -> io::Result<Option<Pipe>> {
        let connected = self.next.run(|handle, overlapped| {
            // SAFETY: `run` keeps `overlapped` alive until the operation ends.
            match unsafe { ConnectNamedPipe(handle, Some(overlapped)) } {
                // The client was faster. No operation is pending, so nothing signals the event.
                Err(e) if is(&e, ERROR_PIPE_CONNECTED) => {
                    // SAFETY: `overlapped` is valid, and its event handle is open.
                    unsafe { SetEvent((*overlapped).hEvent) }
                }
                other => other,
            }
        });
        match connected {
            Ok(_) => {}
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return Ok(None),
            // The client connected and left again. Its instance reports that on first use.
            Err(e) if closed(&e) => {}
            Err(e) => return Err(e),
        }
        let fresh = create_instance(
            &self.name,
            &self.security,
            &self.stop,
            FILE_FLAGS_AND_ATTRIBUTES(0),
        )?;
        Ok(Some(std::mem::replace(&mut self.next, fresh)))
    }
}

/// Connects to a pipe, waiting up to `timeout` for a free instance.
pub fn connect(name: &str, timeout: Duration) -> io::Result<Pipe> {
    let deadline = Instant::now() + timeout;
    let file: File = loop {
        let result = OpenOptions::new()
            .access_mode(CLIENT_ACCESS)
            .share_mode(0)
            .custom_flags(FILE_FLAG_OVERLAPPED.0)
            .security_qos_flags(SECURITY_IMPERSONATION.0)
            .open(name);
        match result {
            Err(e) if code(&e) == Some(ERROR_PIPE_BUSY) && Instant::now() < deadline => {
                std::thread::sleep(RETRY);
            }
            other => break other?,
        }
    };
    let mut pipe = Pipe {
        handle: file.into(),
        done: Event::new()?,
        stop: None,
        deadline: None,
    };
    pipe.set_timeout(timeout);
    Ok(pipe)
}

fn create_instance(
    name: &HSTRING,
    security: &SecurityDescriptor,
    stop: &Arc<Event>,
    extra: FILE_FLAGS_AND_ATTRIBUTES,
) -> io::Result<Pipe> {
    let attributes = SECURITY_ATTRIBUTES {
        nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: security.0.0,
        bInheritHandle: false.into(),
    };
    // SAFETY: the name and the security descriptor are valid for the duration of the call.
    let handle = unsafe {
        CreateNamedPipeW(
            name,
            PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | extra,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            BUFFER_BYTES,
            BUFFER_BYTES,
            0,
            Some(&raw const attributes),
        )
    };
    if handle.is_invalid() {
        return Err(Error::from_thread().into());
    }
    Ok(Pipe {
        handle: owned(handle),
        done: Event::new()?,
        stop: Some(Arc::clone(stop)),
        deadline: None,
    })
}

struct SecurityDescriptor(PSECURITY_DESCRIPTOR);

// SAFETY: the descriptor is heap memory with one owner and no ties to the thread that made it.
unsafe impl Send for SecurityDescriptor {}

impl SecurityDescriptor {
    fn parse(sddl: &str) -> io::Result<SecurityDescriptor> {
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
}

impl Drop for SecurityDescriptor {
    fn drop(&mut self) {
        // SAFETY: allocated by the conversion function and freed once.
        unsafe { LocalFree(Some(HLOCAL(self.0.0))) };
    }
}

/// Waits for any handle. Returns its position, or `None` after the timeout.
fn wait(handles: &[HANDLE], timeout: Option<Duration>) -> io::Result<Option<usize>> {
    const FOREVER: u32 = u32::MAX;
    let millis = timeout.map_or(FOREVER, |timeout| {
        u32::try_from(timeout.as_millis())
            .unwrap_or(FOREVER)
            .min(FOREVER - 1)
    });
    // SAFETY: all handles are open for the duration of the call.
    match unsafe { WaitForMultipleObjects(handles, false, millis) } {
        WAIT_TIMEOUT => Ok(None),
        WAIT_FAILED => Err(Error::from_thread().into()),
        signaled => Ok(Some((signaled.0 - WAIT_OBJECT_0.0) as usize)),
    }
}

fn owned(handle: HANDLE) -> OwnedHandle {
    // SAFETY: only called with handles that a Windows function just returned to this process.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

fn raw(handle: &OwnedHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

fn is(error: &Error, expected: WIN32_ERROR) -> bool {
    WIN32_ERROR::from_error(error) == Some(expected)
}

/// The Win32 code of an error from the standard library or from the `windows` crate.
fn code(error: &io::Error) -> Option<WIN32_ERROR> {
    const FACILITY_WIN32: u32 = 0x8007_0000;
    let raw = error.raw_os_error()? as u32;
    Some(WIN32_ERROR(if raw & 0xFFFF_0000 == FACILITY_WIN32 {
        raw & 0xFFFF
    } else {
        raw
    }))
}

fn closed(error: &io::Error) -> bool {
    matches!(
        code(error),
        Some(ERROR_BROKEN_PIPE | ERROR_NO_DATA | ERROR_PIPE_NOT_CONNECTED)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::thread;

    fn unique_name() -> String {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let number = NEXT.fetch_add(1, Ordering::Relaxed);
        format!(r"\\.\pipe\winfinite-test-{}-{number}", std::process::id())
    }

    fn listener(name: &str) -> (PipeListener, Arc<Event>) {
        let stop = Arc::new(Event::new().unwrap());
        (PipeListener::bind(name, Arc::clone(&stop)).unwrap(), stop)
    }

    #[test]
    fn messages_pass_both_ways() {
        let name = unique_name();
        let (mut listener, _stop) = listener(&name);
        let client = thread::spawn(move || {
            let mut pipe = connect(&name, Duration::from_secs(5)).unwrap();
            pipe.write_all(b"ping").unwrap();
            let mut reply = [0; 4];
            pipe.read_exact(&mut reply).unwrap();
            (reply, pipe.server_process_id().unwrap())
        });
        let mut server = listener.accept().unwrap().unwrap();
        let mut request = [0; 4];
        server.read_exact(&mut request).unwrap();
        assert_eq!(&request, b"ping");
        assert!(server.client_user().unwrap().starts_with("S-1-5-"));
        server.write_all(b"pong").unwrap();
        assert_eq!(client.join().unwrap(), (*b"pong", std::process::id()));
        assert_eq!(server.read(&mut request).unwrap(), 0);
    }

    #[test]
    fn serves_several_clients_one_after_another() {
        let name = unique_name();
        let (mut listener, _stop) = listener(&name);
        for _ in 0..3 {
            let client = connect(&name, Duration::from_secs(5)).unwrap();
            assert!(listener.accept().unwrap().is_some());
            drop(client);
        }
    }

    #[test]
    fn a_taken_name_is_refused() {
        let name = unique_name();
        let (_listener, stop) = listener(&name);
        assert!(PipeListener::bind(&name, stop).is_err());
    }

    #[test]
    fn silent_clients_time_out_and_stop_ends_waiting() {
        let name = unique_name();
        let (mut listener, stop) = listener(&name);
        let _client = connect(&name, Duration::from_secs(5)).unwrap();
        let mut server = listener.accept().unwrap().unwrap();
        server.set_timeout(Duration::from_millis(50));
        let error = server.read(&mut [0; 4]).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
        let waiting = thread::spawn(move || listener.accept().unwrap().is_none());
        stop.set().unwrap();
        assert!(waiting.join().unwrap());
    }
}
