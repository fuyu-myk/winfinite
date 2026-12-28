use super::History;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::thread::{self, JoinHandle};

/// Saves pins on a thread of its own, one after the other, because large pictures take seconds.
/// Waits for the last ones when it is dropped.
pub struct Saver {
    pins: Option<Sender<History>>,
    thread: Option<JoinHandle<()>>,
}

impl Saver {
    pub fn start(
        path: PathBuf,
        complain: impl Fn(io::Error) + Send + 'static,
    ) -> io::Result<Saver> {
        let (pins, received) = channel::<History>();
        let thread = thread::Builder::new()
            .name("pins".to_owned())
            .spawn(move || {
                while let Ok(next) = received.recv() {
                    let newest = received.try_iter().last().unwrap_or(next);
                    if let Err(e) = newest.save(&path) {
                        complain(e);
                    }
                }
            })?;
        Ok(Saver {
            pins: Some(pins),
            thread: Some(thread),
        })
    }

    pub fn save(&self, history: &History) {
        if let Some(pins) = &self.pins {
            // The thread only ends together with this.
            pins.send(history.pins()).ok();
        }
    }
}

impl Drop for Saver {
    fn drop(&mut self) {
        self.pins = None;
        if let Some(thread) = self.thread.take() {
            // A panic there has nothing left to break.
            thread.join().ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;
    use winfinite_platform::clipboard::Copied;

    #[test]
    fn the_last_pins_are_saved_before_it_ends() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("pins.sealed");
        let (sender, problems) = channel();
        let saver = Saver::start(path.clone(), move |e| sender.send(e.kind()).unwrap()).unwrap();
        let mut history = History::default();
        for number in 0..20 {
            history.add(Copied::Text(format!("text {number}")), Timestamp::now());
            let newest = history.filter(None, "").next().unwrap().id;
            history.toggle_pin(newest);
            saver.save(&history);
        }
        drop(saver);
        let problems: Vec<_> = problems.iter().collect();
        if cfg!(windows) {
            assert_eq!(problems, []);
            assert_eq!(History::load(&path).0.filter(None, "").count(), 20);
        } else {
            assert!(!problems.is_empty());
            assert!(problems.iter().all(|e| *e == io::ErrorKind::Unsupported));
        }
    }
}
