use crate::changes::{FileLookup, to_changes};
use crate::is_user_file;
use crate::mft::MftError;
use crate::usn::UsnRecord;
use std::io;
use winfinite_core::CancelToken;
use winfinite_index::{Change, Index, IndexError, JournalPosition};

#[derive(Debug, thiserror::Error)]
pub enum VolumeError {
    #[error("the volume can't be read")]
    Io(#[from] io::Error),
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

    /// Lists every file whose last change is before `end_usn`.
    fn enumerate(
        &self,
        end_usn: i64,
        visit: &mut dyn FnMut(UsnRecord) -> Result<(), VolumeError>,
    ) -> Result<(), VolumeError>;

    /// Reads one batch of changes. Returns the position to continue from, which stays the same
    /// when there is nothing new.
    fn read_journal(&self, id: u64, from: i64) -> Result<(i64, Vec<UsnRecord>), VolumeError>;

    /// Reads sizes and dates of all files.
    fn read_metadata(
        &self,
        cancel: &CancelToken,
        visit: &mut dyn FnMut(Vec<Change>) -> Result<(), VolumeError>,
    ) -> Result<(), VolumeError>;
}

/// Keeps an index in step with a volume's change journal.
pub struct Tracker<V> {
    volume: V,
    position: JournalPosition,
}

const PROGRESS_STEP: u64 = 8192;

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

    /// Lists all names on the volume. Call [`Tracker::poll`] until it returns nothing to include
    /// changes made during the scan.
    pub fn scan(
        volume: V,
        cancel: &CancelToken,
        mut progress: impl FnMut(u64),
    ) -> Result<(Index, Tracker<V>), VolumeError> {
        let journal = volume.journal()?;
        let position = JournalPosition {
            volume_serial: volume.serial(),
            journal_id: journal.id,
            next_usn: journal.next_usn,
        };
        let mut index = Index::new(crate::ROOT);
        let mut seen = 0;
        volume.enumerate(journal.next_usn, &mut |record| {
            seen += 1;
            if seen % PROGRESS_STEP == 0 {
                cancel.check().map_err(|_| VolumeError::Cancelled)?;
                progress(seen);
            }
            if is_user_file(record.id, record.parent) {
                index.upsert(&record.into_file_record())?;
            }
            Ok(())
        })?;
        index.shrink_to_fit();
        Ok((index, Tracker { volume, position }))
    }

    pub fn volume(&self) -> &V {
        &self.volume
    }

    pub fn position(&self) -> JournalPosition {
        self.position
    }

    /// Reads the changes since an earlier position again.
    pub fn replay_from(&mut self, position: JournalPosition) {
        self.position = position;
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

    /// Reads sizes and dates for the whole volume.
    pub fn read_metadata(
        &self,
        cancel: &CancelToken,
        mut visit: impl FnMut(Vec<Change>) -> Result<(), VolumeError>,
    ) -> Result<(), VolumeError> {
        self.volume.read_metadata(cancel, &mut visit)
    }
}
