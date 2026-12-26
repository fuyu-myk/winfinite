#![allow(unsafe_code)]

use super::folders::DriveFolders;
use super::server::Server;
use super::setup::{SetupError, check_folder, data_folder};
use crate::worker::{Source, VolumeWorker};
use crate::{Board, CONFIG_FILE, LOG_FILE, Log, ServiceConfig, Stop};
use std::ffi::OsString;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{
    self, ServiceControlHandlerResult, ServiceStatusHandle,
};
use windows_service::{define_windows_service, service_dispatcher};
use winfinite_ipc::pipe::{Event, PipeListener};
use winfinite_ipc::{PIPE_NAME, SERVICE_NAME};
use winfinite_ntfs::volume::{Drive, Volume, drives};

const POLL_JOURNAL: Duration = Duration::from_millis(1000);
const CHECK_IDLE: Duration = Duration::from_secs(1);
const LOOK_FOR_DRIVES: Duration = Duration::from_secs(60);
const STOP_WITHIN: Duration = Duration::from_secs(20);

const EXIT_OK: ServiceExitCode = ServiceExitCode::Win32(0);
const EXIT_FAILED: ServiceExitCode = ServiceExitCode::ServiceSpecific(1);

define_windows_service!(service_entry, service_main);

/// Hands this process to the service control manager. Returns once the service has stopped.
pub fn run() -> windows_service::Result<()> {
    service_dispatcher::start(SERVICE_NAME, service_entry)
}

fn service_main(_: Vec<OsString>) {
    let (requests, stop_requested) = mpsc::channel();
    let Ok(status) = register(requests) else {
        // Windows reports a service that never answers. There is no other channel yet.
        return;
    };
    let result = host(&status, &stop_requested);
    let exit = if result.is_ok() { EXIT_OK } else { EXIT_FAILED };
    report(&status, ServiceState::Stopped, exit).ok();
}

fn register(requests: Sender<()>) -> windows_service::Result<ServiceStatusHandle> {
    service_control_handler::register(SERVICE_NAME, move |control| match control {
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        ServiceControl::Stop | ServiceControl::Shutdown => {
            // The receiver only goes away once the service is stopping.
            requests.send(()).ok();
            ServiceControlHandlerResult::NoError
        }
        _ => ServiceControlHandlerResult::NotImplemented,
    })
}

fn report(
    handle: &ServiceStatusHandle,
    state: ServiceState,
    exit_code: ServiceExitCode,
) -> windows_service::Result<()> {
    let running = state == ServiceState::Running;
    let settled = running || state == ServiceState::Stopped;
    handle.set_service_status(ServiceStatus {
        service_type: ServiceType::OWN_PROCESS,
        current_state: state,
        controls_accepted: if running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        },
        exit_code,
        checkpoint: 0,
        wait_hint: if settled { Duration::ZERO } else { STOP_WITHIN },
        process_id: None,
    })
}

#[derive(Debug, thiserror::Error)]
enum HostError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error(transparent)]
    Service(#[from] windows_service::Error),
    #[error(transparent)]
    Setup(#[from] SetupError),
}

fn host(
    status: &ServiceStatusHandle,
    stop_requested: &mpsc::Receiver<()>,
) -> Result<(), HostError> {
    let folder = data_folder()?;
    check_folder(&folder)?;
    let log = Arc::new(Log::open(&folder.join(LOG_FILE))?);
    log.line(format_args!(
        "started version {}",
        env!("CARGO_PKG_VERSION")
    ));
    let config = ServiceConfig::load(&folder.join(CONFIG_FILE)).unwrap_or_else(|e| {
        log.line(format_args!("using default settings: {e}"));
        ServiceConfig::default()
    });

    let stop = Arc::new(Stop::new());
    let stop_pipes = Arc::new(Event::new()?);
    let board = Arc::new(Board::new());
    let listener = PipeListener::bind(PIPE_NAME, Arc::clone(&stop_pipes)).inspect_err(|e| {
        log.line(format_args!("can't claim the pipe: {e}"));
    })?;
    let server = Arc::new(Server::new(
        Arc::clone(&board),
        Arc::clone(&stop),
        Arc::clone(&log),
    ));
    let accepting = {
        let server = Arc::clone(&server);
        thread::Builder::new()
            .name("accept".to_owned())
            .spawn(move || server.serve(listener))?
    };
    let mut volumes = Volumes {
        folder: &folder,
        config: &config,
        board: &board,
        stop: &stop,
        log: &log,
        workers: Vec::new(),
    };
    volumes.look()?;
    report(status, ServiceState::Running, EXIT_OK)?;
    wait_until_done(&config, &server, &mut volumes, stop_requested)?;

    report(status, ServiceState::StopPending, EXIT_OK)?;
    stop.set();
    stop_pipes.set()?;
    let workers = volumes.workers.into_iter().map(|(_, worker)| worker);
    for thread in workers.chain([accepting]) {
        if thread.join().is_err() {
            log.line("a thread ended with an error");
        }
    }
    log.line("stopped");
    Ok(())
}

/// Returns when Windows asks the service to stop or nobody has searched for a while.
fn wait_until_done(
    config: &ServiceConfig,
    server: &Server,
    volumes: &mut Volumes<'_>,
    stop_requested: &mpsc::Receiver<()>,
) -> io::Result<()> {
    let idle_timeout = config.idle_timeout();
    let mut since_look = Duration::ZERO;
    while stop_requested.recv_timeout(CHECK_IDLE).is_err() {
        let idle = idle_timeout.is_some_and(|timeout| server.quiet_for() >= timeout);
        if idle && !server.board.is_busy() {
            server.log.line("nobody is searching");
            return Ok(());
        }
        since_look += CHECK_IDLE;
        if since_look >= LOOK_FOR_DRIVES {
            volumes.look()?;
            since_look = Duration::ZERO;
        }
    }
    Ok(())
}

struct Volumes<'a> {
    folder: &'a Path,
    config: &'a ServiceConfig,
    board: &'a Arc<Board>,
    stop: &'a Arc<Stop>,
    log: &'a Arc<Log>,
    workers: Vec<(String, JoinHandle<()>)>,
}

impl Volumes<'_> {
    /// Starts a worker for each drive that doesn't have one yet.
    fn look(&mut self) -> io::Result<()> {
        for drive in drives() {
            let known = self.workers.iter().any(|(root, _)| *root == drive.root);
            if let Some(source) = self.source(&drive).filter(|_| !known) {
                let worker = self.start(&drive.root, source)?;
                self.workers.push((drive.root, worker));
            }
        }
        if self.workers.is_empty() {
            self.board
                .fail("This PC", "has no drives to search".to_owned());
        }
        Ok(())
    }

    fn source(&self, drive: &Drive) -> Option<Source> {
        let is_ntfs = drive.file_system.as_deref()? == "NTFS";
        let wanted = drive.is_fixed && is_ntfs || self.config.extra_drives.contains(&drive.root);
        wanted.then_some(if is_ntfs {
            Source::Journal
        } else {
            Source::Walk
        })
    }

    fn start(&self, root: &str, source: Source) -> io::Result<JoinHandle<()>> {
        let letter = root.trim_end_matches([':', '\\']);
        let [volume_root, listed_root] = [root, root].map(str::to_owned);
        let worker = VolumeWorker {
            root: root.to_owned(),
            source,
            snapshot: self.folder.join(format!("{letter}.index")),
            open: move || Volume::open(&volume_root),
            list: move |source| DriveFolders::open(&listed_root, source),
            poll_every: POLL_JOURNAL,
            board: Arc::clone(self.board),
            log: Arc::clone(self.log),
        };
        let stop = Arc::clone(self.stop);
        thread::Builder::new()
            .name(format!("volume {letter}"))
            .spawn(move || worker.run(&stop))
    }
}
