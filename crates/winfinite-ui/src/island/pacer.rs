use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Instant;
use std::{io, thread};
use winfinite_platform::window::wait_for_screen;

/// When to ask for the next picture.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Pace {
    #[default]
    Never,
    /// Once, at this time.
    At(Instant),
    /// Each time the screen can show one.
    Screen,
}

/// Asks for new pictures. It sleeps while none is wanted.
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

#[derive(Default)]
struct Wanted {
    pace: Pace,
    is_over: bool,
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
                while let Some(pace) = shared.wait() {
                    if pace == Pace::Screen {
                        wait_for_screen();
                    }
                    if !shared.is_waiting.swap(true, Ordering::Relaxed) {
                        ask();
                    }
                }
            })?;
        Ok(pacer)
    }

    pub fn set(&self, pace: Pace) {
        self.shared.lock().pace = pace;
        self.shared.changed.notify_one();
    }

    /// Call this for every request.
    pub fn handled(&self) {
        self.shared.is_waiting.store(false, Ordering::Relaxed);
    }
}

impl Drop for Pacer {
    fn drop(&mut self) {
        self.shared.lock().is_over = true;
        self.shared.changed.notify_one();
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, Wanted> {
        self.wanted.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Returns when a picture is due, and nothing at the end.
    fn wait(&self) -> Option<Pace> {
        let mut wanted = self.lock();
        loop {
            if wanted.is_over {
                return None;
            }
            wanted = match wanted.pace {
                Pace::Screen => return Some(Pace::Screen),
                Pace::Never => self
                    .changed
                    .wait(wanted)
                    .unwrap_or_else(PoisonError::into_inner),
                Pace::At(time) => {
                    let left = time.saturating_duration_since(Instant::now());
                    if left.is_zero() {
                        wanted.pace = Pace::Never;
                        return Some(Pace::At(time));
                    }
                    let waited = self.changed.wait_timeout(wanted, left);
                    waited.unwrap_or_else(PoisonError::into_inner).0
                }
            };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::Duration;

    const QUIET: Duration = Duration::from_millis(100);
    const SOON: Duration = Duration::from_secs(5);

    fn pacer() -> (Pacer, Receiver<()>) {
        let (sender, requests) = channel();
        let pacer = Pacer::start(move || sender.send(()).unwrap_or_default()).unwrap();
        (pacer, requests)
    }

    #[test]
    fn it_only_asks_while_something_moves_and_waits_for_answers() {
        let (pacer, requests) = pacer();
        assert!(requests.recv_timeout(QUIET).is_err());
        pacer.set(Pace::Screen);
        requests.recv_timeout(SOON).unwrap();
        assert!(requests.recv_timeout(QUIET).is_err());
        pacer.handled();
        requests.recv_timeout(SOON).unwrap();
        pacer.set(Pace::Never);
        pacer.handled();
        // One more request can already be on its way.
        let late = (0..3).filter(|_| {
            let has_come = requests.recv_timeout(QUIET).is_ok();
            pacer.handled();
            has_come
        });
        assert!(late.count() <= 1);
    }

    #[test]
    fn it_asks_once_at_the_given_time() {
        let (pacer, requests) = pacer();
        pacer.set(Pace::At(Instant::now() + Duration::from_secs(3600)));
        assert!(requests.recv_timeout(QUIET).is_err());
        let time = Instant::now() + Duration::from_millis(50);
        pacer.set(Pace::At(time));
        requests.recv_timeout(SOON).unwrap();
        assert!(Instant::now() >= time);
        pacer.handled();
        assert!(requests.recv_timeout(QUIET).is_err());
    }
}
