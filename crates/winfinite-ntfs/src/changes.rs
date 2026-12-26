use crate::is_user_file;
use crate::record::MftRecord;
use crate::usn::{REASON_FILE_DELETE, REASON_HARD_LINK_CHANGE, REASON_RENAME_OLD_NAME, UsnRecord};
use std::collections::HashSet;
use winfinite_index::{Change, FileId};

/// Looks up the current state of one file.
pub trait FileLookup {
    fn look_up(&self, record: u32) -> Option<MftRecord>;
}

/// Turns journal records into index changes, in order.
///
/// Each file that still exists is looked up once per batch for its current size and date.
pub fn to_changes(
    records: impl IntoIterator<Item = UsnRecord>,
    files: &dyn FileLookup,
) -> Vec<Change> {
    let mut changes = Vec::new();
    let mut touched = Vec::new();
    for record in records {
        if !is_user_file(record.id, record.parent) || record.reason & REASON_RENAME_OLD_NAME != 0 {
            continue;
        }
        let id = record.id;
        if record.reason & REASON_FILE_DELETE != 0 {
            changes.push(Change::Remove(id));
            continue;
        }
        touched.push(id);
        // The record names the link that changed, which may be the one just removed.
        if record.reason & REASON_HARD_LINK_CHANGE == 0 {
            changes.push(Change::Upsert(record.into_file_record()));
        }
    }
    let mut seen = HashSet::new();
    for id in touched.into_iter().rev() {
        if seen.insert(id) {
            changes.extend(current_state(id, files));
        }
    }
    changes
}

fn current_state(id: FileId, files: &dyn FileLookup) -> Option<Change> {
    let found = files.look_up(id.record).filter(|found| found.id == id)?;
    match found.to_file_record() {
        Some(file) => Some(Change::Upsert(file)),
        None => found
            .metadata()
            .map(|metadata| Change::SetMetadata(id, metadata)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ROOT;
    use crate::record::Name;
    use crate::usn::REASON_FILE_CREATE;
    use std::cell::Cell;
    use std::collections::HashMap;
    use winfinite_index::{Index, Metadata};

    #[derive(Default)]
    struct Disk {
        files: HashMap<u32, MftRecord>,
        lookups: Cell<usize>,
    }

    impl FileLookup for Disk {
        fn look_up(&self, record: u32) -> Option<MftRecord> {
            self.lookups.set(self.lookups.get() + 1);
            self.files.get(&record).cloned()
        }
    }

    fn id(record: u32, sequence: u16) -> FileId {
        FileId { record, sequence }
    }

    fn on_disk(id: FileId, parent: FileId, name: &str, size: u64) -> MftRecord {
        MftRecord {
            id,
            base: None,
            is_dir: false,
            name: Some(Name {
                parent,
                text: name.as_bytes().to_vec(),
                is_dos: false,
            }),
            size: Some(size),
            modified: Some(1000),
            data_runs: None,
            attribute_list: None,
        }
    }

    fn event(id: FileId, parent: FileId, name: &str, reason: u32) -> UsnRecord {
        UsnRecord {
            id,
            parent,
            usn: 0,
            reason,
            is_dir: false,
            name: name.as_bytes().to_vec(),
        }
    }

    fn names(index: &Index) -> Vec<String> {
        let mut names: Vec<_> = index
            .paths(b'\\')
            .map(|path| String::from_utf8(path).unwrap())
            .collect();
        names.sort();
        names
    }

    #[test]
    fn create_rename_and_delete() {
        const RENAME_NEW_NAME: u32 = 0x2000;
        let mut disk = Disk::default();
        let (kept, gone) = (id(40, 1), id(41, 1));
        disk.files.insert(40, on_disk(kept, ROOT, "b.txt", 9));
        let events = [
            event(kept, ROOT, "a.txt", REASON_FILE_CREATE),
            event(gone, ROOT, "gone.txt", REASON_FILE_CREATE),
            event(kept, ROOT, "a.txt", REASON_RENAME_OLD_NAME),
            event(kept, ROOT, "b.txt", RENAME_NEW_NAME),
            event(gone, ROOT, "gone.txt", REASON_FILE_DELETE),
        ];
        let mut index = Index::new(ROOT);
        for change in to_changes(events, &disk) {
            index.apply(change).unwrap();
        }
        assert_eq!(names(&index), ["b.txt"]);
        assert_eq!(disk.lookups.get(), 2);
        let file = index.file_records().next().unwrap();
        assert_eq!(
            file.metadata,
            Some(Metadata {
                size: 9,
                modified: 1000
            })
        );
    }

    #[test]
    fn reused_records_are_not_mixed_up() {
        let mut disk = Disk::default();
        let (old, new) = (id(40, 1), id(40, 2));
        disk.files.insert(40, on_disk(new, ROOT, "new.txt", 5));
        let events = [
            event(old, ROOT, "old.txt", REASON_FILE_CREATE),
            event(old, ROOT, "old.txt", REASON_FILE_DELETE),
            event(new, ROOT, "new.txt", REASON_FILE_CREATE),
        ];
        let mut index = Index::new(ROOT);
        for change in to_changes(events, &disk) {
            index.apply(change).unwrap();
        }
        assert_eq!(names(&index), ["new.txt"]);
    }

    #[test]
    fn removing_a_hard_link_keeps_the_remaining_name() {
        let mut disk = Disk::default();
        let file = id(40, 1);
        disk.files.insert(40, on_disk(file, ROOT, "stays.txt", 5));
        let events = [event(file, ROOT, "removed.txt", REASON_HARD_LINK_CHANGE)];
        let mut index = Index::new(ROOT);
        for change in to_changes(events, &disk) {
            index.apply(change).unwrap();
        }
        assert_eq!(names(&index), ["stays.txt"]);
    }

    #[test]
    fn internal_files_are_skipped() {
        let events = [
            event(id(9, 9), ROOT, "$Secure", 0),
            event(id(50, 1), id(11, 11), "$UsnJrnl", 0),
        ];
        assert_eq!(to_changes(events, &Disk::default()), []);
    }
}
