use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, SystemTime};

const CHECK_EVERY: Duration = Duration::from_millis(500);

/// Reports when a file is saved. Costs nothing while no file is watched.
pub struct FileWatch {
    shared: Arc<(Mutex<Option<PathBuf>>, Condvar)>,
}

impl FileWatch {
    pub fn start(changed: impl Fn() + Send + 'static) -> FileWatch {
        let shared = Arc::new((Mutex::new(None), Condvar::new()));
        let watched = Arc::clone(&shared);
        thread::spawn(move || run(&watched, &changed));
        FileWatch { shared }
    }

    pub fn watch(&self, path: Option<PathBuf>) {
        let (watched, wake) = &*self.shared;
        *watched.lock().unwrap_or_else(PoisonError::into_inner) = path;
        wake.notify_all();
    }
}

fn run((watched, wake): &(Mutex<Option<PathBuf>>, Condvar), changed: &impl Fn()) {
    let mut known: Option<(PathBuf, Option<SystemTime>)> = None;
    loop {
        let path = {
            let guard = watched.lock().unwrap_or_else(PoisonError::into_inner);
            let guard = wake
                .wait_while(guard, |path| path.is_none())
                .unwrap_or_else(PoisonError::into_inner);
            guard.clone()
        };
        let Some(path) = path else { continue };
        let saved = saved_at(&path);
        let is_new = known
            .as_ref()
            .is_some_and(|(known, at)| *known == path && *at != saved);
        known = Some((path, saved));
        if is_new {
            changed();
        }
        thread::sleep(CHECK_EVERY);
    }
}

fn saved_at(path: &Path) -> Option<SystemTime> {
    path.metadata().and_then(|file| file.modified()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn saving_a_file_is_noticed() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("theme.toml");
        let (sender, changes) = channel();
        let watch = FileWatch::start(move || {
            sender.send(()).ok();
        });
        watch.watch(Some(path.clone()));
        assert!(changes.recv_timeout(CHECK_EVERY * 2).is_err());
        std::fs::write(&path, "x").unwrap();
        assert!(changes.recv_timeout(CHECK_EVERY * 10).is_ok());
    }
}
