use crate::changes::{FileLookup, to_changes};
use crate::is_user_file;
use crate::mft::MftError;
use crate::usn::UsnRecord;
use std::io;
use winfinite_core::CancelToken;
use winfinite_index::{Change, FileRecord, Index, IndexError, JournalPosition};

#[derive(Debug, thiserror::Error)]
pub enum VolumeError {
    #[error("the volume can't be read")]
    Io(#[from] io::Error),
    #[error("the file system {0} isn't supported")]
    FileSystem(String),
    #[error("the volume has no change journal")]
    NoJournal,
    #[error("the change journal no longer covers the needed period")]
    JournalGap,
    #[error(transparent)]
    Mft(#[from] MftError),
    #[error(transparent)]
    Index(#[from] IndexError),
    #[error("cancelled")]
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Journal {
    pub id: u64,
    pub first_usn: i64,
    pub next_usn: i64,
}

/// What the tracker needs from an NTFS volume.
pub trait NtfsVolume: FileLookup {
    fn serial(&self) -> u64;

    fn journal(&self) -> Result<Journal, VolumeError>;

    /// Lists every file as stored on disk, which can be slightly out of date. `progress` receives a
    /// percentage.
    fn read_files(
        &self,
        cancel: &CancelToken,
        visit: &mut dyn FnMut(FileRecord) -> Result<(), VolumeError>,
        progress: &mut dyn FnMut(u8),
    ) -> Result<(), VolumeError>;

    /// Reads one batch of changes. Returns the position to continue from, which stays the same
    /// when there is nothing new.
    fn read_journal(&self, id: u64, from: i64) -> Result<(i64, Vec<UsnRecord>), VolumeError>;
}

/// Keeps an index in step with a volume's change journal.
pub struct Tracker<V> {
    volume: V,
    position: JournalPosition,
}

/// Windows writes changes to the file table with a delay, so a scan repeats this much of the
/// journal.
const REPLAY_BYTES: i64 = 16 << 20;
/// A journal record always starts at a page boundary.
const JOURNAL_PAGE: i64 = 4096;

impl<V: NtfsVolume> Tracker<V> {
    /// Continues from a snapshot. Fails with [`VolumeError::JournalGap`] when the snapshot belongs
    /// to another volume or journal, or when the journal has dropped entries since then.
    pub fn resume(volume: V, position: JournalPosition) -> Result<Tracker<V>, VolumeError> {
        let journal = volume.journal()?;
        let covered = journal.first_usn..=journal.next_usn;
        if position.volume_serial != volume.serial()
            || position.journal_id != journal.id
            || !covered.contains(&position.next_usn)
        {
            return Err(VolumeError::JournalGap);
        }
        Ok(Tracker { volume, position })
    }

    /// Lists all files on the volume. Call [`Tracker::poll`] until it returns nothing to include
    /// changes made shortly before and during the scan.
    pub fn scan(
        volume: V,
        cancel: &CancelToken,
        mut progress: impl FnMut(u8),
    ) -> Result<(Index, Tracker<V>), VolumeError> {
        let journal = volume.journal()?;
        let position = JournalPosition {
            volume_serial: volume.serial(),
            journal_id: journal.id,
            next_usn: replay_start(journal),
        };
        let mut index = Index::new(crate::ROOT);
        let mut visit = |file: FileRecord| {
            if is_user_file(file.id, file.parent) {
                index.upsert(&file)?;
            }
            Ok(())
        };
        volume.read_files(cancel, &mut visit, &mut progress)?;
        index.shrink_to_fit();
        Ok((index, Tracker { volume, position }))
    }

    pub fn volume(&self) -> &V {
        &self.volume
    }

    pub fn position(&self) -> JournalPosition {
        self.position
    }

    /// The next batch of changes. `None` when caught up.
    pub fn poll(&mut self) -> Result<Option<Vec<Change>>, VolumeError> {
        let from = self.position.next_usn;
        let (next, records) = self.volume.read_journal(self.position.journal_id, from)?;
        if next == from {
            return Ok(None);
        }
        let changes = to_changes(records, &self.volume);
        self.position.next_usn = next;
        Ok(Some(changes))
    }
}

fn replay_start(journal: Journal) -> i64 {
    let start = journal.next_usn.saturating_sub(REPLAY_BYTES);
    (start - start.rem_euclid(JOURNAL_PAGE)).max(journal.first_usn)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_scan_repeats_recent_changes_from_a_page_boundary() {
        let start = |first_usn, next_usn| {
            replay_start(Journal {
                id: 1,
                first_usn,
                next_usn,
            })
        };
        assert_eq!(start(0, 500), 0);
        assert_eq!(start(0, REPLAY_BYTES + 5000), 4096);
        assert_eq!(start(8192, REPLAY_BYTES + 5000), 8192);
    }
}
