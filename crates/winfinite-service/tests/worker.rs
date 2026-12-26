use std::collections::BTreeMap;
use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};
use winfinite_core::{
    BackendStatus, CancelToken, KnownFolder, ParseContext, SearchBackend, SearchRequest, Sort,
    parse,
};
use winfinite_index::walk::{ByPath, Folders, Listed};
use winfinite_index::{FileId, FileRecord, FolderRef, Lookup, Visibility};
use winfinite_ipc::protocol::{Failure, Reply, Request};
use winfinite_ntfs::ROOT;
use winfinite_ntfs::changes::FileLookup;
use winfinite_ntfs::record::MftRecord;
use winfinite_ntfs::tracker::{Journal, NtfsVolume, VolumeError};
use winfinite_ntfs::usn::{REASON_FILE_CREATE, UsnRecord};
use winfinite_service::{Board, Log, Source, Stop, VolumeWorker, answer};

#[derive(Default)]
struct Disk {
    journal_id: u64,
    first_usn: i64,
    journal: Vec<UsnRecord>,
    files: BTreeMap<u32, UsnRecord>,
    scans: u32,
    without_journal: bool,
    /// Can't be continued from, although it is within the journal.
    bad_usn: Option<i64>,
    broken: bool,
    /// Reading the journal or a folder waits while this is set.
    is_slow: bool,
    /// Somebody writes another file whenever the journal is read.
    is_restless: bool,
    /// Of the drive that is listed.
    serial: u32,
}

/// A volume whose journal position is the number of records written.
#[derive(Clone, Default)]
struct FakeVolume(Arc<Mutex<Disk>>);

impl FakeVolume {
    fn disk(&self) -> MutexGuard<'_, Disk> {
        self.0.lock().unwrap()
    }

    fn wait(&self) {
        while self.disk().is_slow {
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn create(&self, record: u32, name: &str) {
        let mut disk = self.disk();
        let event = UsnRecord {
            id: FileId {
                record,
                sequence: 1,
            },
            parent: ROOT,
            usn: disk.journal.len() as i64,
            reason: REASON_FILE_CREATE,
            is_dir: false,
            name: name.as_bytes().to_vec(),
        };
        disk.files.insert(record, event.clone());
        disk.journal.push(event);
    }
}

impl FileLookup for FakeVolume {
    fn look_up(&self, record: u32) -> Option<MftRecord> {
        let mut found = MftRecord::default();
        found.id = self.disk().files.get(&record)?.id;
        found.size = Some(5);
        found.modified = Some(5);
        Some(found)
    }
}

impl NtfsVolume for FakeVolume {
    fn serial(&self) -> u64 {
        99
    }

    fn journal(&self) -> Result<Journal, VolumeError> {
        let disk = self.disk();
        if disk.without_journal {
            return Err(VolumeError::NoJournal);
        }
        Ok(Journal {
            id: disk.journal_id,
            first_usn: disk.first_usn,
            next_usn: disk.journal.len() as i64,
        })
    }

    fn read_files(
        &self,
        _: &CancelToken,
        visit: &mut dyn FnMut(FileRecord) -> Result<(), VolumeError>,
        _: &mut dyn FnMut(u8),
    ) -> Result<(), VolumeError> {
        let files: Vec<UsnRecord> = {
            let mut disk = self.disk();
            disk.scans += 1;
            disk.files.values().cloned().collect()
        };
        files
            .into_iter()
            .map(UsnRecord::into_file_record)
            .try_for_each(visit)
    }

    fn read_journal(&self, id: u64, from: i64) -> Result<(i64, Vec<UsnRecord>), VolumeError> {
        self.wait();
        let mut disk = self.disk();
        if id != disk.journal_id || from < disk.first_usn || disk.bad_usn == Some(from) {
            return Err(VolumeError::JournalGap);
        }
        let batch: Vec<_> = disk.journal.iter().skip(from as usize).cloned().collect();
        if disk.is_restless {
            let next = disk.journal[0].clone();
            disk.journal.push(next);
        }
        Ok((from + batch.len() as i64, batch))
    }
}

/// Lists real folders as slowly as the volume.
struct SlowFolders(FakeVolume, ByPath);

impl Folders for SlowFolders {
    fn root(&self) -> FileId {
        self.1.root()
    }

    fn list(&self, folder: FileId, path: &Path) -> std::io::Result<Vec<Listed>> {
        self.0.wait();
        self.1.list(folder, path)
    }
}

struct Running {
    board: Arc<Board>,
    stop: Arc<Stop>,
    thread: thread::JoinHandle<()>,
}

impl Running {
    fn start(volume: &FakeVolume, root: &str, folder: &Path) -> Running {
        let board = Arc::new(Board::new());
        let stop = Arc::new(Stop::new());
        let [volume, listed] = [volume.clone(), volume.clone()];
        let worker = VolumeWorker {
            root: root.to_owned(),
            source: Source::Journal,
            snapshot: folder.join("C.index"),
            open: move || {
                if volume.disk().broken {
                    return Err(std::io::Error::from_raw_os_error(5).into());
                }
                Ok(volume.clone())
            },
            list: move || {
                let lookup = Lookup::Path {
                    serial: listed.disk().serial,
                    has_ids: false,
                };
                Ok((lookup, SlowFolders(listed.clone(), ByPath::default())))
            },
            poll_every: Duration::from_millis(1),
            board: Arc::clone(&board),
            log: Arc::new(Log::none()),
        };
        let thread = {
            let stop = Arc::clone(&stop);
            thread::spawn(move || worker.run(&stop))
        };
        Running {
            board,
            stop,
            thread,
        }
    }

    fn found(&self, text: &str) -> Vec<String> {
        let response = self
            .board
            .catalog()
            .search(&request(text), &CancelToken::new());
        response.map_or_else(
            |_| Vec::new(),
            |response| {
                let path = |hit: &winfinite_core::SearchHit| hit.path.display().to_string();
                response.hits.iter().map(path).collect()
            },
        )
    }

    fn finish(self) {
        self.stop.set();
        self.thread.join().unwrap();
    }
}

fn request(text: &str) -> SearchRequest {
    let context = ParseContext {
        now: &jiff::Zoned::now(),
        folders: &|_: KnownFolder| None,
        fold_kana: false,
    };
    SearchRequest {
        generation: 1,
        query: parse(text, &context).query,
        sort: Sort::Relevance,
        limit: 20,
    }
}

fn eventually(what: &str, check: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !check() {
        assert!(Instant::now() < deadline, "never happened: {what}");
        thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn follows_changes_and_resumes_without_scanning_again() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.create(120, "first.txt");
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("scan finishes", || {
        running.board.catalog().status() == BackendStatus::Ready
    });
    assert_eq!(running.found("first"), [r"C:\first.txt"]);
    volume.create(121, "second.txt");
    eventually("live change", || !running.found("second").is_empty());
    eventually("sizes are read", || !running.found("size:<1kb").is_empty());
    running.finish();

    volume.create(122, "while stopped.txt");
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("missed change", || !running.found("while").is_empty());
    assert_eq!(running.found("txt").len(), 3);
    running.finish();
    assert_eq!(volume.disk().scans, 1);
}

#[test]
fn a_saved_index_is_not_searched_before_it_caught_up() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.create(120, "moved since.txt");
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("scan finishes", || !running.found("moved").is_empty());
    running.finish();

    volume.disk().is_slow = true;
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("index is loaded", || {
        running.board.catalog().status() == BackendStatus::CatchingUp
    });
    assert_eq!(running.found("moved"), [""; 0]);
    volume.disk().is_slow = false;
    eventually("caught up", || !running.found("moved").is_empty());
    running.finish();
}

#[test]
fn a_journal_that_never_rests_does_not_keep_files_from_being_found() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.create(120, "file.txt");
    volume.disk().is_restless = true;
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("files are found", || !running.found("file").is_empty());
    running.finish();
}

#[test]
fn a_reset_journal_or_damaged_snapshot_means_a_new_scan() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.create(120, "file.txt");
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("scan finishes", || !running.found("file").is_empty());
    volume.disk().journal_id = 1;
    eventually("rescan while running", || volume.disk().scans == 2);
    eventually("ready again", || {
        running.board.catalog().status() == BackendStatus::Ready
    });
    running.finish();

    std::fs::write(folder.path().join("C.index"), b"damaged").unwrap();
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("rescan after damage", || !running.found("file").is_empty());
    running.finish();
    assert_eq!(volume.disk().scans, 3);
}

#[test]
fn a_position_that_cannot_be_continued_leads_to_a_scan() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.create(120, "file.txt");
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("scan finishes", || !running.found("file").is_empty());
    running.finish();
    volume.disk().bad_usn = Some(1);
    volume.create(121, "later.txt");
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("rescan", || !running.found("later").is_empty());
    running.finish();
    assert_eq!(volume.disk().scans, 2);
}

#[test]
fn a_saved_listing_is_only_used_for_the_same_drive() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.disk().without_journal = true;
    let first = tempfile::tempdir().unwrap();
    std::fs::write(first.path().join("walked.txt"), b"x").unwrap();
    let root = first.path().to_str().unwrap().to_owned();
    let running = Running::start(&volume, &root, folder.path());
    eventually("walk finishes", || !running.found("walked").is_empty());
    running.finish();

    volume.disk().is_slow = true;
    for (serial, found) in [(0, 1), (8, 0)] {
        volume.disk().serial = serial;
        let running = Running::start(&volume, &root, folder.path());
        eventually("listing starts", || match found {
            0 => running.board.catalog().status() == BackendStatus::Indexing { percent: None },
            _ => running.board.catalog().status() == BackendStatus::CatchingUp,
        });
        assert_eq!(running.found("walked").len(), found);
        running.stop.set();
        volume.disk().is_slow = false;
        running.finish();
        volume.disk().is_slow = true;
    }
}

#[test]
fn a_drive_that_has_to_be_scanned_again_is_not_called_ready() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.create(120, "file.txt");
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("scan finishes", || !running.found("file").is_empty());
    volume.disk().journal_id = 1;
    eventually("the gap is noticed", || running.found("file").is_empty());
    assert_ne!(running.board.catalog().status(), BackendStatus::Ready);
    running.finish();
}

#[test]
fn a_volume_without_a_journal_is_walked() {
    let folder = tempfile::tempdir().unwrap();
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("walked.txt"), b"x").unwrap();
    let volume = FakeVolume::default();
    volume.disk().without_journal = true;
    for _ in 0..2 {
        let running = Running::start(&volume, root.path().to_str().unwrap(), folder.path());
        eventually("walk finishes", || {
            running.board.catalog().status() == BackendStatus::Ready
        });
        assert_eq!(running.found("walked").len(), 1);
        running.finish();
    }
    assert_eq!(volume.disk().scans, 0);
}

#[test]
fn an_unreadable_volume_is_reported_and_stops_promptly() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.disk().broken = true;
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("failure shows", || {
        matches!(
            running.board.catalog().status(),
            BackendStatus::Unavailable { .. }
        )
    });
    running.finish();
}

struct Hidden(&'static str);

impl Visibility for Hidden {
    fn may_list(&mut self, folder: &FolderRef<'_>) -> bool {
        folder.volume != self.0
    }
}

#[test]
fn answers_respect_limits_and_visibility() {
    let folder = tempfile::tempdir().unwrap();
    let volume = FakeVolume::default();
    volume.create(120, "private.txt");
    let running = Running::start(&volume, r"C:\", folder.path());
    eventually("scan finishes", || !running.found("private").is_empty());
    let ask = |request: Request, hidden| {
        let catalog = running.board.catalog();
        answer(request, catalog, &CancelToken::new(), &mut Hidden(hidden))
    };
    let search = Request::search(&request("private"));
    let hits = |reply: Reply| reply.into_response().unwrap();
    assert_eq!(hits(ask(search.clone(), "")).hits.len(), 1);
    let hidden = hits(ask(search, r"C:\"));
    assert!(hidden.hits.is_empty() && !hidden.truncated);
    let greedy = Request::Search {
        generation: 1,
        query: request("a").query,
        sort: Sort::Name,
        limit: u32::MAX,
    };
    assert_eq!(ask(greedy, ""), Reply::Failed(Failure::BadRequest));
    assert!(matches!(ask(Request::Status, ""), Reply::Status(_)));
    running.finish();
}
