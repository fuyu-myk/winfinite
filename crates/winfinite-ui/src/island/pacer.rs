use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use winfinite_platform::window::wait_for_screen;

/// Asks for a new picture each time the screen can show one. It sleeps while nothing moves.
pub struct Pacer {
    shared: Arc<Shared>,
}

#[derive(Default)]
struct Shared {
    wanted: Mutex<Wanted>,
    changed: Condvar,
    /// Set until the last request was handled, so that a slow machine skips pictures instead of
    /// falling behind.
    is_waiting: AtomicBool,
}

#[derive(Default, Clone, Copy, PartialEq)]
enum Wanted {
    #[default]
    Nothing,
    Pictures,
    End,
}

impl Pacer {
    pub fn start(ask: impl Fn() + Send + 'static) -> io::Result<Pacer> {
        let shared = Arc::new(Shared::default());
        let pacer = Pacer {
            shared: Arc::clone(&shared),
        };
        thread::Builder::new()
            .name("pacer".to_owned())
            .spawn(move || {
                while shared.wait() {
                    wait_for_screen();
                    if !shared.is_waiting.swap(true, Ordering::Relaxed) {
                        ask();
                    }
                }
            })?;
        Ok(pacer)
    }

    pub fn run(&self, is_moving: bool) {
        self.shared.want(if is_moving {
            Wanted::Pictures
        } else {
            Wanted::Nothing
        });
    }

    /// Call this for every request.
    pub fn handled(&self) {
        self.shared.is_waiting.store(false, Ordering::Relaxed);
    }
}

impl Drop for Pacer {
    fn drop(&mut self) {
        self.shared.want(Wanted::End);
    }
}

impl Shared {
    fn want(&self, wanted: Wanted) {
        *self.wanted.lock().unwrap_or_else(PoisonError::into_inner) = wanted;
        self.changed.notify_one();
    }

    /// Returns whether to go on, once there is something to do.
    fn wait(&self) -> bool {
        let wanted = self.wanted.lock().unwrap_or_else(PoisonError::into_inner);
        let wanted = self
            .changed
            .wait_while(wanted, |wanted| *wanted == Wanted::Nothing)
            .unwrap_or_else(PoisonError::into_inner);
        *wanted == Wanted::Pictures
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Duration;

    #[test]
    fn it_only_asks_while_something_moves_and_waits_for_answers() {
        let (sender, requests) = channel();
        let pacer = Pacer::start(move || sender.send(()).unwrap_or_default()).unwrap();
        let quiet = Duration::from_millis(100);
        let soon = Duration::from_secs(5);
        assert!(requests.recv_timeout(quiet).is_err());
        pacer.run(true);
        requests.recv_timeout(soon).unwrap();
        assert!(requests.recv_timeout(quiet).is_err());
        pacer.handled();
        requests.recv_timeout(soon).unwrap();
        pacer.run(false);
        pacer.handled();
        // One more request can already be on its way.
        requests.recv_timeout(quiet).ok();
        pacer.handled();
        assert!(requests.recv_timeout(quiet).is_err());
    }
}
