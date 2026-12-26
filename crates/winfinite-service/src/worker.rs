use crate::board::{Board, VolumeStatus};
use crate::log::Log;
use crate::stop::Stop;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winfinite_index::walk::{Folders, WalkError, walk_folders};
use winfinite_index::{FileId, Index, JournalPosition, Lookup, Snapshot, SnapshotError, Volume};
use winfinite_ntfs::tracker::{NtfsVolume, Tracker, VolumeError};

const RETRY_AFTER: Duration = Duration::from_secs(30);
const RESCAN_AFTER: Duration = Duration::from_secs(1);
const WALK_AGAIN_AFTER: Duration = Duration::from_secs(600);
const SAVE_AFTER: Duration = Duration::from_secs(600);

/// How a volume's files are found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The NTFS file table and change journal. Lists folders if there is no journal.
    Journal,
    /// Listing every folder now and then, on drives without lasting file ids.
    Walk,
}

/// Keeps one volume searchable until told to stop.
pub struct VolumeWorker<O, L> {
    pub root: String,
    pub source: Source,
    pub snapshot: PathBuf,
    /// Opens the volume for reading.
    pub open: O,
    /// Opens the drive for listing its folders, and tells how to find them again later.
    pub list: L,
    pub poll_every: Duration,
    pub board: Arc<Board>,
    pub log: Arc<Log>,
}

struct Session<V> {
    volume: Arc<Volume>,
    tracker: Tracker<V>,
}

impl<V, F, O, L> VolumeWorker<O, L>
where
    V: NtfsVolume,
    F: Folders,
    O: Fn() -> Result<V, VolumeError>,
    L: Fn() -> Result<(Lookup, F), VolumeError>,
{
    pub fn run(&self, stop: &Stop) {
        while !stop.is_set() {
            let result = match self.source {
                Source::Walk => self.walk_repeatedly(stop),
                Source::Journal => match self.follow(stop) {
                    Err(VolumeError::NoJournal) => {
                        self.note("no change journal, listing folders instead");
                        self.walk_repeatedly(stop)
                    }
                    other => other,
                },
            };
            match result {
                Ok(()) | Err(VolumeError::Cancelled) => {}
                Err(VolumeError::JournalGap) => {
                    self.note("the change journal moved on, scanning again");
                    self.set(VolumeStatus::Loading);
                    self.board.catalog().remove(&self.root);
                    self.forget_snapshot();
                    stop.wait(RESCAN_AFTER);
                }
                Err(error) => {
                    self.note(format_args!("failed: {}", with_code(&error)));
                    self.board.fail(&self.root, error.to_string());
                    stop.wait(RETRY_AFTER);
                }
            }
        }
    }

    fn note(&self, message: impl std::fmt::Display) {
        self.log.line(format_args!("{} {message}", self.root));
    }

    fn set(&self, status: VolumeStatus) {
        self.board.set(&self.root, status);
    }

    fn follow(&self, stop: &Stop) -> Result<(), VolumeError> {
        self.set(VolumeStatus::Loading);
        let mut session = match self.resume()? {
            Some(session) => session,
            None => self.scan(stop)?,
        };
        self.set(VolumeStatus::CatchingUp);
        self.catch_up(&mut session, stop)?;
        // Not earlier, because folders may have moved into private ones since.
        self.board
            .publish(Arc::clone(&session.volume), VolumeStatus::Ready);
        self.save(&session);
        self.stay_current(&mut session, stop)
    }

    /// Continues from the saved index. `None` when there is none that fits the volume.
    fn resume(&self) -> Result<Option<Session<V>>, VolumeError> {
        let started = Instant::now();
        let Some(snapshot) = self.load() else {
            return Ok(None);
        };
        let tracker = match Tracker::resume((self.open)()?, snapshot.position) {
            Ok(tracker) => tracker,
            Err(VolumeError::JournalGap) => {
                self.note("the saved index is too old, scanning again");
                return Ok(None);
            }
            Err(error) => return Err(error),
        };
        self.note(format_args!(
            "loaded {} files in {} ms",
            snapshot.index.len(),
            started.elapsed().as_millis()
        ));
        Ok(Some(self.session(snapshot.index, tracker)))
    }

    fn load(&self) -> Option<Snapshot> {
        match Snapshot::load(&self.snapshot) {
            Ok(snapshot) => Some(snapshot),
            Err(SnapshotError::Io(e)) if e.kind() == io::ErrorKind::NotFound => None,
            Err(error) => {
                self.note(format_args!("ignoring the saved index: {error}"));
                None
            }
        }
    }

    fn scan(&self, stop: &Stop) -> Result<Session<V>, VolumeError> {
        let started = Instant::now();
        let mut last = None;
        let (index, tracker) = Tracker::scan((self.open)()?, stop.token(), |percent| {
            let percent = Some(percent);
            if percent != last {
                self.set(VolumeStatus::Scanning { percent });
                last = percent;
            }
        })?;
        self.note(format_args!(
            "scanned {} files in {} ms",
            index.len(),
            started.elapsed().as_millis()
        ));
        Ok(self.session(index, tracker))
    }

    fn session(&self, index: Index, tracker: Tracker<V>) -> Session<V> {
        let lookup = Lookup::Id {
            // NTFS has longer serial numbers, and Windows shows this part.
            serial: tracker.position().volume_serial as u32,
        };
        Session {
            volume: Arc::new(Volume::on_drive(&self.root, index, lookup)),
            tracker,
        }
    }

    /// Applies what is in the journal by now. Files may be written faster than this reads, so
    /// newer changes wait for the next time.
    fn catch_up(&self, session: &mut Session<V>, stop: &Stop) -> Result<bool, VolumeError> {
        let end = session.tracker.volume().journal()?.next_usn;
        let mut changed = false;
        while !stop.is_set()
            && let Some(changes) = session.tracker.poll()?
        {
            session.volume.apply(changes)?;
            changed = true;
            if session.tracker.position().next_usn >= end {
                break;
            }
        }
        Ok(changed)
    }

    fn stay_current(&self, session: &mut Session<V>, stop: &Stop) -> Result<(), VolumeError> {
        let mut unsaved = false;
        let mut saved = Instant::now();
        while !stop.wait(self.poll_every) {
            unsaved |= self.catch_up(session, stop)?;
            if unsaved && saved.elapsed() >= SAVE_AFTER {
                self.save(session);
                unsaved = false;
                saved = Instant::now();
            }
        }
        if unsaved {
            self.save(session);
        }
        Ok(())
    }

    fn save(&self, session: &Session<V>) {
        self.save_at(&session.volume, session.tracker.position());
    }

    /// A failed save only costs a new scan later.
    fn save_at(&self, volume: &Volume, position: JournalPosition) {
        if let Err(error) = volume.save(position, &self.snapshot) {
            self.note(format_args!("can't save the index: {error}"));
        }
    }

    /// A position that can't be continued from would fail again after every restart.
    fn forget_snapshot(&self) {
        match std::fs::remove_file(&self.snapshot) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => {
                self.note(format_args!("can't delete the saved index: {e}"));
            }
            _ => {}
        }
    }

    fn walk_repeatedly(&self, stop: &Stop) -> Result<(), VolumeError> {
        let mut known = None;
        loop {
            let started = Instant::now();
            let (lookup, folders) = (self.list)()?;
            if known != Some(lookup) {
                self.show_saved_listing(lookup, folders.root());
            }
            let index = walk_folders(Path::new(&self.root), &folders, stop.token());
            let index = index.map_err(walk_error)?;
            self.note(format_args!(
                "listed {} files in {} ms",
                index.len(),
                started.elapsed().as_millis()
            ));
            let volume = Arc::new(Volume::on_drive(&self.root, index, lookup));
            self.board.publish(Arc::clone(&volume), VolumeStatus::Ready);
            self.save_at(&volume, walked_position(lookup));
            known = Some(lookup);
            drop(folders);
            if stop.wait(WALK_AGAIN_AFTER) {
                return Ok(());
            }
        }
    }

    /// Listing everything can take minutes, so an earlier listing of the same drive helps until
    /// then.
    fn show_saved_listing(&self, lookup: Lookup, root: FileId) {
        let saved = self.load().filter(|saved| {
            saved.position == walked_position(lookup) && saved.index.root() == root
        });
        if let Some(saved) = saved {
            let volume = Arc::new(Volume::on_drive(&self.root, saved.index, lookup));
            self.board.publish(volume, VolumeStatus::CatchingUp);
        } else {
            self.board.catalog().remove(&self.root);
            self.set(VolumeStatus::Scanning { percent: None });
        }
    }
}

/// A listing has no journal to continue from.
fn walked_position(lookup: Lookup) -> JournalPosition {
    JournalPosition {
        volume_serial: lookup.serial().into(),
        ..JournalPosition::default()
    }
}

fn walk_error(error: WalkError) -> VolumeError {
    match error {
        WalkError::Unreadable(e) => VolumeError::Io(e),
        WalkError::Cancelled => VolumeError::Cancelled,
        WalkError::Index(e) => VolumeError::Index(e),
    }
}

/// System error text can contain paths, so only its number is logged.
fn with_code(error: &VolumeError) -> String {
    match error {
        VolumeError::Io(e) => format!("{error} (code {})", e.raw_os_error().unwrap_or(0)),
        _ => error.to_string(),
    }
}
