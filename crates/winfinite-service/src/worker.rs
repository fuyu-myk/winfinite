use crate::board::{Board, VolumeStatus};
use crate::log::Log;
use crate::stop::Stop;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};
use winfinite_index::walk::{WalkError, walk};
use winfinite_index::{JournalPosition, Snapshot, SnapshotError, Volume};
use winfinite_ntfs::tracker::{NtfsVolume, Tracker, VolumeError};

const RETRY_AFTER: Duration = Duration::from_secs(30);
const RESCAN_AFTER: Duration = Duration::from_secs(1);
const WALK_AGAIN_AFTER: Duration = Duration::from_secs(600);
const SAVE_AFTER: Duration = Duration::from_secs(600);

/// How a volume's files are found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Source {
    /// The NTFS file table and change journal.
    Journal,
    /// Listing every folder now and then.
    Walk,
}

/// Keeps one volume searchable until told to stop.
pub struct VolumeWorker<O> {
    pub root: String,
    pub source: Source,
    pub snapshot: PathBuf,
    /// Opens the volume for reading.
    pub open: O,
    pub poll_every: Duration,
    pub board: Arc<Board>,
    pub log: Arc<Log>,
}

struct Session<V> {
    volume: Arc<Volume>,
    tracker: Tracker<V>,
    metadata_complete: bool,
}

impl<V: NtfsVolume, O: Fn() -> Result<V, VolumeError>> VolumeWorker<O> {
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
        self.catch_up(&mut session, stop)?;
        self.set(VolumeStatus::Ready);
        if !session.metadata_complete {
            match self.read_metadata(&mut session, stop) {
                Err(VolumeError::Cancelled) => {}
                other => other?,
            }
        }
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
        let metadata_complete = snapshot.metadata_complete;
        let volume = Arc::new(Volume::new(&self.root, snapshot.index, metadata_complete));
        self.board
            .publish(Arc::clone(&volume), VolumeStatus::CatchingUp);
        Ok(Some(Session {
            volume,
            tracker,
            metadata_complete,
        }))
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
        self.set(VolumeStatus::Scanning { files_seen: 0 });
        let (index, tracker) = Tracker::scan((self.open)()?, stop.token(), |files_seen| {
            self.set(VolumeStatus::Scanning { files_seen });
        })?;
        self.note(format_args!(
            "scanned {} files in {} ms",
            index.len(),
            started.elapsed().as_millis()
        ));
        let volume = Arc::new(Volume::new(&self.root, index, false));
        self.board
            .publish(Arc::clone(&volume), VolumeStatus::CatchingUp);
        Ok(Session {
            volume,
            tracker,
            metadata_complete: false,
        })
    }

    fn catch_up(&self, session: &mut Session<V>, stop: &Stop) -> Result<bool, VolumeError> {
        let mut changed = false;
        while !stop.is_set()
            && let Some(changes) = session.tracker.poll()?
        {
            session.volume.apply(changes)?;
            changed = true;
        }
        Ok(changed)
    }

    fn read_metadata(&self, session: &mut Session<V>, stop: &Stop) -> Result<(), VolumeError> {
        let started = Instant::now();
        let before = session.tracker.position();
        session
            .tracker
            .read_metadata(stop.token(), |changes| Ok(session.volume.apply(changes)?))?;
        // The file table on disk can be older than changes that were already applied.
        session.tracker.replay_from(before);
        self.catch_up(session, stop)?;
        if stop.is_set() {
            return Ok(());
        }
        session.volume.set_metadata_complete(true);
        session.metadata_complete = true;
        self.note(format_args!(
            "read sizes and dates in {} ms",
            started.elapsed().as_millis()
        ));
        Ok(())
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

    fn walk_repeatedly(&self, stop: &Stop) -> Result<(), VolumeError> {
        let position = JournalPosition::default();
        let saved = self.load().filter(|saved| saved.position == position);
        let known = saved.is_some();
        if let Some(saved) = saved {
            let volume = Arc::new(Volume::new(&self.root, saved.index, true));
            self.board.publish(volume, VolumeStatus::CatchingUp);
        }
        loop {
            let started = Instant::now();
            let index = walk(Path::new(&self.root), stop.token(), |files_seen| {
                if !known {
                    self.set(VolumeStatus::Scanning { files_seen });
                }
            })
            .map_err(walk_error)?;
            self.note(format_args!(
                "listed {} files in {} ms",
                index.len(),
                started.elapsed().as_millis()
            ));
            let volume = Arc::new(Volume::new(&self.root, index, true));
            self.board.publish(Arc::clone(&volume), VolumeStatus::Ready);
            self.save_at(&volume, position);
            if stop.wait(WALK_AGAIN_AFTER) {
                return Ok(());
            }
        }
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
