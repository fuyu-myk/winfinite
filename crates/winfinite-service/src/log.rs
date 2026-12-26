use jiff::Timestamp;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Write};
use std::path::Path;
use std::sync::{Mutex, PoisonError};

const MAX_BYTES: u64 = 1024 * 1024;

/// A small log file. Never pass file names or searches to it.
#[derive(Default)]
pub struct Log(Option<Mutex<File>>);

impl Log {
    /// Continues the file at `path`, or starts over when it has grown large.
    pub fn open(path: &Path) -> io::Result<Log> {
        let large = fs::metadata(path).is_ok_and(|file| file.len() > MAX_BYTES);
        let file = OpenOptions::new()
            .create(true)
            .write(true)
            .append(!large)
            .truncate(large)
            .open(path)?;
        Ok(Log(Some(Mutex::new(file))))
    }

    /// Discards everything.
    pub fn none() -> Log {
        Log::default()
    }

    pub fn line(&self, message: impl std::fmt::Display) {
        if let Some(file) = &self.0 {
            let now = Timestamp::now();
            let mut file = file.lock().unwrap_or_else(PoisonError::into_inner);
            // There is nowhere left to report a failing log.
            writeln!(file, "{now:.0} {message}").ok();
        }
    }
}
