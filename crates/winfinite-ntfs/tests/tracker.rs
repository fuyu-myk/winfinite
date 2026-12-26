use std::cell::RefCell;
use std::collections::BTreeMap;
use winfinite_core::CancelToken;
use winfinite_index::{FileId, FileRecord, Index, JournalPosition};
use winfinite_ntfs::ROOT;
use winfinite_ntfs::changes::FileLookup;
use winfinite_ntfs::record::MftRecord;
use winfinite_ntfs::tracker::{Journal, NtfsVolume, Tracker, VolumeError};
use winfinite_ntfs::usn::{REASON_FILE_CREATE, REASON_FILE_DELETE, UsnRecord};

const JOURNAL_ID: u64 = 7;
const SERIAL: u64 = 99;
const BATCH: usize = 3;

#[derive(Default)]
struct Disk {
    first_usn: i64,
    journal: Vec<UsnRecord>,
    /// The number of latest changes that haven't reached the file table.
    unwritten: usize,
}

/// A volume whose journal position is simply the number of records written.
#[derive(Default)]
struct FakeVolume {
    disk: RefCell<Disk>,
    /// A file that appears while the file table is being read.
    during_scan: Option<&'static str>,
    without_journal: bool,
}

impl FakeVolume {
    fn event(&self, record: u32, name: &str, reason: u32) {
        let mut disk = self.disk.borrow_mut();
        let event = UsnRecord {
            id: FileId {
                record,
                sequence: 1,
            },
            parent: ROOT,
            usn: disk.journal.len() as i64,
            reason,
            is_dir: false,
            name: name.as_bytes().to_vec(),
        };
        disk.journal.push(event);
    }

    fn create(&self, record: u32, name: &str) {
        self.event(record, name, REASON_FILE_CREATE);
    }
}

impl FileLookup for &FakeVolume {
    fn look_up(&self, _: u32) -> Option<MftRecord> {
        None
    }
}

impl NtfsVolume for &FakeVolume {
    fn serial(&self) -> u64 {
        SERIAL
    }

    fn journal(&self) -> Result<Journal, VolumeError> {
        if self.without_journal {
            return Err(VolumeError::NoJournal);
        }
        let disk = self.disk.borrow();
        Ok(Journal {
            id: JOURNAL_ID,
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
        let files: BTreeMap<u32, UsnRecord> = {
            let disk = self.disk.borrow();
            let written = disk.journal.len() - disk.unwritten;
            let mut files = BTreeMap::new();
            for event in &disk.journal[..written] {
                files.insert(event.id.record, event.clone());
            }
            files.retain(|_, event| event.reason != REASON_FILE_DELETE);
            files
        };
        if let Some(name) = self.during_scan {
            self.create(500, name);
        }
        files
            .into_values()
            .map(UsnRecord::into_file_record)
            .try_for_each(visit)
    }

    fn read_journal(&self, id: u64, from: i64) -> Result<(i64, Vec<UsnRecord>), VolumeError> {
        let disk = self.disk.borrow();
        if id != JOURNAL_ID || from < disk.first_usn {
            return Err(VolumeError::JournalGap);
        }
        let batch: Vec<_> = disk
            .journal
            .iter()
            .skip(from as usize)
            .take(BATCH)
            .cloned()
            .collect();
        Ok((from + batch.len() as i64, batch))
    }
}

fn scan(volume: &FakeVolume) -> (Index, Tracker<&FakeVolume>) {
    Tracker::scan(volume, &CancelToken::new(), |_| {}).unwrap()
}

fn catch_up(index: &mut Index, tracker: &mut Tracker<&FakeVolume>) {
    while let Some(changes) = tracker.poll().unwrap() {
        changes
            .into_iter()
            .for_each(|change| index.apply(change).unwrap());
    }
}

fn names(index: &Index) -> Vec<String> {
    let mut names: Vec<String> = index
        .file_records()
        .map(|file| String::from_utf8(file.name).unwrap())
        .collect();
    names.sort();
    names
}

#[test]
fn files_created_during_the_scan_are_found_by_the_replay() {
    let volume = FakeVolume {
        during_scan: Some("late.txt"),
        ..FakeVolume::default()
    };
    volume.create(30, "early.txt");
    let (mut index, mut tracker) = scan(&volume);
    assert_eq!(names(&index), ["early.txt"]);
    catch_up(&mut index, &mut tracker);
    assert_eq!(names(&index), ["early.txt", "late.txt"]);
}

#[test]
fn changes_that_have_not_reached_the_file_table_are_found_by_the_replay() {
    let volume = FakeVolume::default();
    volume.create(30, "kept.txt");
    volume.create(31, "deleted.txt");
    volume.create(32, "new.txt");
    volume.event(31, "deleted.txt", REASON_FILE_DELETE);
    volume.disk.borrow_mut().unwritten = 2;
    let (mut index, mut tracker) = scan(&volume);
    assert_eq!(names(&index), ["deleted.txt", "kept.txt"]);
    catch_up(&mut index, &mut tracker);
    assert_eq!(names(&index), ["kept.txt", "new.txt"]);
}

#[test]
fn resuming_applies_changes_made_while_stopped() {
    let volume = FakeVolume::default();
    (0..5).for_each(|i| volume.create(30 + i, &format!("{i}.txt")));
    let (mut index, mut tracker) = scan(&volume);
    catch_up(&mut index, &mut tracker);
    let saved = tracker.position();
    volume.event(31, "1.txt", REASON_FILE_DELETE);
    (5..10).for_each(|i| volume.create(30 + i, &format!("{i}.txt")));

    let mut tracker = Tracker::resume(&volume, saved).unwrap();
    catch_up(&mut index, &mut tracker);
    let expected: Vec<String> = (0..10)
        .filter(|i| *i != 1)
        .map(|i| format!("{i}.txt"))
        .collect();
    assert_eq!(names(&index), expected);
    assert_eq!(tracker.position().next_usn, 11);
}

#[test]
fn snapshots_that_the_journal_no_longer_covers_are_refused() {
    let volume = FakeVolume::default();
    (0..5).for_each(|i| volume.create(30 + i, "x"));
    let (mut index, mut tracker) = scan(&volume);
    catch_up(&mut index, &mut tracker);
    let good = tracker.position();
    assert!(Tracker::resume(&volume, good).is_ok());
    let refused = |position| {
        matches!(
            Tracker::resume(&volume, position),
            Err(VolumeError::JournalGap)
        )
    };
    assert!(refused(JournalPosition {
        journal_id: 8,
        ..good
    }));
    assert!(refused(JournalPosition {
        volume_serial: 1,
        ..good
    }));
    assert!(refused(JournalPosition {
        next_usn: 6,
        ..good
    }));
    volume.disk.borrow_mut().first_usn = 6;
    assert!(refused(good));
}

#[test]
fn a_journal_that_overflows_while_running_is_reported() {
    let volume = FakeVolume::default();
    let (_, mut tracker) = scan(&volume);
    (0..5).for_each(|i| volume.create(30 + i, "x"));
    volume.disk.borrow_mut().first_usn = 3;
    assert!(matches!(tracker.poll(), Err(VolumeError::JournalGap)));
}

#[test]
fn a_missing_journal_is_reported_and_never_created() {
    let volume = FakeVolume {
        without_journal: true,
        ..FakeVolume::default()
    };
    let result = Tracker::scan(&volume, &CancelToken::new(), |_| {});
    assert!(matches!(result, Err(VolumeError::NoJournal)));
}
