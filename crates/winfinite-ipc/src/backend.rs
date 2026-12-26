use crate::frame::{self, FrameError, MAX_REPLY_BYTES, MAX_REQUEST_BYTES};
use crate::pipe::{self, Pipe};
use crate::protocol::{Reply, Request};
use crate::{PIPE_NAME, SERVICE_NAME};
use std::ffi::OsStr;
use std::io;
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use windows_service::Error as ServiceError;
use windows_service::service::{Service, ServiceAccess, ServiceState};
use windows_service::service_manager::{ServiceManager, ServiceManagerAccess};
use winfinite_core::{
    BackendError, BackendStatus, CancelToken, Capabilities, SearchBackend, SearchRequest,
    SearchResponse,
};

const REPLY_TIMEOUT: Duration = Duration::from_secs(3);
const START_TIMEOUT: Duration = Duration::from_millis(1500);
const CONNECT_ATTEMPTS: usize = 3;
const POLL: Duration = Duration::from_millis(15);

const ERROR_FILE_NOT_FOUND: i32 = 2;
const ERROR_SERVICE_ALREADY_RUNNING: i32 = 1056;
const ERROR_SERVICE_DISABLED: i32 = 1058;
const ERROR_SERVICE_DOES_NOT_EXIST: i32 = 1060;

/// Searches through the index service, starting it when it isn't running.
#[derive(Default)]
pub struct ServiceBackend {
    connection: Mutex<Option<Pipe>>,
}

impl ServiceBackend {
    pub fn new() -> ServiceBackend {
        ServiceBackend::default()
    }

    fn lock(&self) -> MutexGuard<'_, Option<Pipe>> {
        self.connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
    }

    /// Sends one request. An idle service may be about to exit or already gone, so broken
    /// connections are replaced.
    fn ask(&self, request: &Request) -> Result<Reply, BackendError> {
        let mut connection = self.lock();
        if let Some(mut pipe) = connection.take()
            && let Ok(reply) = exchange(&mut pipe, request)
        {
            *connection = Some(pipe);
            return Ok(reply);
        }
        let mut result = Err(BackendError::NotReady(BackendStatus::Starting));
        for _ in 0..CONNECT_ATTEMPTS {
            let mut pipe = connect()?;
            match exchange(&mut pipe, request) {
                Ok(reply) => {
                    *connection = Some(pipe);
                    return Ok(reply);
                }
                Err(FrameError::Io(e)) if e.kind() == io::ErrorKind::TimedOut => {
                    return Err(BackendError::TimedOut);
                }
                Err(FrameError::Io(_) | FrameError::Closed) => {}
                Err(other) => result = Err(BackendError::Failed(other.to_string())),
            }
        }
        result
    }
}

impl SearchBackend for ServiceBackend {
    fn capabilities(&self) -> Capabilities {
        Capabilities::ALL
    }

    fn status(&self) -> BackendStatus {
        match self.ask(&Request::Status) {
            Ok(Reply::Status(status)) => status,
            Err(BackendError::NotReady(status)) => status,
            Err(BackendError::TimedOut) => BackendStatus::Starting,
            Ok(_) | Err(_) => unavailable("The index service isn't responding correctly."),
        }
    }

    fn search(
        &self,
        request: &SearchRequest,
        cancel: &CancelToken,
    ) -> Result<SearchResponse, BackendError> {
        cancel.check()?;
        self.ask(&Request::search(request))?.into_response()
    }
}

fn exchange(pipe: &mut Pipe, request: &Request) -> Result<Reply, FrameError> {
    pipe.set_timeout(REPLY_TIMEOUT);
    frame::write(pipe, request, MAX_REQUEST_BYTES)?;
    frame::read(pipe, MAX_REPLY_BYTES)
}

fn connect() -> Result<Pipe, BackendError> {
    let service = open_service()?;
    let deadline = Instant::now() + START_TIMEOUT;
    while Instant::now() < deadline {
        let status = service.query_status().map_err(service_error)?;
        match status.current_state {
            ServiceState::Stopped => start(&service)?,
            ServiceState::Running => match pipe::connect(PIPE_NAME, REPLY_TIMEOUT) {
                // Another program could claim the pipe name while the service is stopped.
                Ok(pipe) if pipe.server_process_id().ok() == status.process_id => return Ok(pipe),
                Ok(_) => {
                    return Err(BackendError::NotReady(unavailable(
                        "Another program is using the index service's connection.",
                    )));
                }
                Err(e) if e.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => {}
                Err(e) => {
                    return Err(BackendError::Failed(format!(
                        "Can't connect to the index service: {e}"
                    )));
                }
            },
            _ => {}
        }
        std::thread::sleep(POLL);
    }
    Err(BackendError::NotReady(BackendStatus::Starting))
}

fn open_service() -> Result<Service, BackendError> {
    ServiceManager::local_computer(None::<&OsStr>, ServiceManagerAccess::CONNECT)
        .and_then(|manager| {
            manager.open_service(
                SERVICE_NAME,
                ServiceAccess::QUERY_STATUS | ServiceAccess::START,
            )
        })
        .map_err(service_error)
}

fn start(service: &Service) -> Result<(), BackendError> {
    match service.start::<&OsStr>(&[]) {
        Err(e) if os_code(&e) != Some(ERROR_SERVICE_ALREADY_RUNNING) => Err(service_error(e)),
        _ => Ok(()),
    }
}

fn service_error(error: ServiceError) -> BackendError {
    BackendError::NotReady(match os_code(&error) {
        Some(ERROR_SERVICE_DOES_NOT_EXIST) => unavailable("The index service isn't installed."),
        Some(ERROR_SERVICE_DISABLED) => unavailable("The index service is turned off."),
        _ => unavailable("The index service couldn't be started."),
    })
}

fn os_code(error: &ServiceError) -> Option<i32> {
    match error {
        ServiceError::Winapi(e) => e.raw_os_error(),
        _ => None,
    }
}

fn unavailable(reason: &str) -> BackendStatus {
    BackendStatus::Unavailable {
        reason: reason.to_owned(),
    }
}
