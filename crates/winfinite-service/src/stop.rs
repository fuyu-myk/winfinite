use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;
use winfinite_core::CancelToken;

/// Asks every thread of the service to finish.
#[derive(Default)]
pub struct Stop {
    stopped: Mutex<bool>,
    changed: Condvar,
    cancel: CancelToken,
}

impl Stop {
    pub fn new() -> Stop {
        Stop::default()
    }

    pub fn set(&self) {
        self.cancel.cancel();
        *self.stopped.lock().unwrap_or_else(PoisonError::into_inner) = true;
        self.changed.notify_all();
    }

    pub fn is_set(&self) -> bool {
        self.cancel.is_cancelled()
    }

    /// Cancels long scans.
    pub fn token(&self) -> &CancelToken {
        &self.cancel
    }

    /// Sleeps. Returns early with `true` when asked to stop.
    pub fn wait(&self, timeout: Duration) -> bool {
        let stopped = self.stopped.lock().unwrap_or_else(PoisonError::into_inner);
        let (stopped, _) = self
            .changed
            .wait_timeout_while(stopped, timeout, |stopped| !*stopped)
            .unwrap_or_else(PoisonError::into_inner);
        *stopped
    }
}
