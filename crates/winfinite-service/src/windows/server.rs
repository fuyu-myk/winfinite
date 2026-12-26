use super::visibility::{ClientView, Verdicts};
use crate::{Board, Log, Stop, answer};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};
use winfinite_ipc::frame::{self, FrameError, MAX_REPLY_BYTES, MAX_REQUEST_BYTES};
use winfinite_ipc::pipe::{Pipe, PipeListener};
use winfinite_ipc::protocol::{Failure, Reply, Request};

const MAX_PER_SESSION: usize = 8;
const FIRST_REQUEST: Duration = Duration::from_secs(5);
const NEXT_REQUEST: Duration = Duration::from_secs(60);
const SEND_REPLY: Duration = Duration::from_secs(5);
const RETRY_ACCEPT: Duration = Duration::from_millis(100);

pub struct Server {
    pub board: Arc<Board>,
    pub stop: Arc<Stop>,
    pub log: Arc<Log>,
    last_request: Mutex<Instant>,
    /// By logon session, so that one person can't lock out or slow down another.
    sessions: Mutex<HashMap<u32, Session>>,
}

#[derive(Default)]
struct Session {
    connections: usize,
    /// Held by the connection that is searching.
    turn: Arc<Mutex<()>>,
}

/// Counts one connection for as long as it lives.
struct Seat {
    server: Arc<Server>,
    session: u32,
    turn: Arc<Mutex<()>>,
}

impl Server {
    pub fn new(board: Arc<Board>, stop: Arc<Stop>, log: Arc<Log>) -> Server {
        Server {
            board,
            stop,
            log,
            last_request: Mutex::new(Instant::now()),
            sessions: Mutex::default(),
        }
    }

    pub fn quiet_for(&self) -> Duration {
        self.last_request
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .elapsed()
    }

    pub fn serve(self: &Arc<Self>, mut listener: PipeListener) {
        loop {
            match listener.accept() {
                Ok(Some(pipe)) => self.welcome(pipe),
                Ok(None) => return,
                Err(e) => {
                    self.log.line(format_args!(
                        "can't accept a connection (code {})",
                        e.raw_os_error().unwrap_or(0)
                    ));
                    if self.stop.wait(RETRY_ACCEPT) {
                        return;
                    }
                }
            }
        }
    }

    fn welcome(self: &Arc<Self>, pipe: Pipe) {
        let Some(seat) = self.seat(&pipe) else {
            return;
        };
        let connection = thread::Builder::new().name("connection".to_owned());
        if let Err(e) = connection.spawn(move || seat.converse(pipe)) {
            self.log.line(format_args!("can't start a thread: {e}"));
        }
    }

    fn seat(self: &Arc<Self>, pipe: &Pipe) -> Option<Seat> {
        let session = pipe.client_session().ok()?;
        let mut sessions = self.sessions();
        let entry = sessions.entry(session).or_default();
        if entry.connections >= MAX_PER_SESSION {
            return None;
        }
        entry.connections += 1;
        Some(Seat {
            server: Arc::clone(self),
            session,
            turn: Arc::clone(&entry.turn),
        })
    }

    fn sessions(&self) -> MutexGuard<'_, HashMap<u32, Session>> {
        self.sessions.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn touch(&self) {
        *self
            .last_request
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Instant::now();
    }
}

impl Drop for Seat {
    fn drop(&mut self) {
        let mut sessions = self.server.sessions();
        if let Some(entry) = sessions.get_mut(&self.session) {
            entry.connections -= 1;
            if entry.connections == 0 {
                sessions.remove(&self.session);
            }
        }
    }
}

impl Seat {
    fn converse(&self, mut pipe: Pipe) {
        let mut verdicts = Verdicts::default();
        pipe.set_timeout(FIRST_REQUEST);
        loop {
            let (reply, more) = match frame::read::<Request>(&mut pipe, MAX_REQUEST_BYTES) {
                Ok(request) => (self.answer(request, &pipe, &mut verdicts), true),
                Err(FrameError::Io(_) | FrameError::Closed) => return,
                Err(_) => (Reply::Failed(Failure::BadRequest), false),
            };
            pipe.set_timeout(SEND_REPLY);
            let sent = match frame::write(&mut pipe, &reply, MAX_REPLY_BYTES) {
                Err(FrameError::TooLarge) => {
                    let failed = Reply::Failed(Failure::Internal);
                    frame::write(&mut pipe, &failed, MAX_REPLY_BYTES)
                }
                other => other,
            };
            if sent.is_err() || !more {
                return;
            }
            pipe.set_timeout(NEXT_REQUEST);
        }
    }

    fn answer(&self, request: Request, client: &Pipe, verdicts: &mut Verdicts) -> Reply {
        let server = &self.server;
        server.touch();
        let _turn = matches!(request, Request::Search { .. })
            .then(|| self.turn.lock().unwrap_or_else(PoisonError::into_inner));
        let mut view = ClientView::new(client, verdicts);
        let catalog = server.board.catalog();
        let reply = answer(request, catalog, server.stop.token(), &mut view);
        server.touch();
        reply
    }
}
