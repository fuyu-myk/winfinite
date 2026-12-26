//! Reads NTFS volumes without writing to them.
//!
//! Hard links are indexed under one name only.

mod bytes;
pub mod changes;
pub mod listing;
pub mod mft;
pub mod record;
pub mod tracker;
pub mod usn;

#[cfg(windows)]
pub mod volume;

use winfinite_index::FileId;

/// The volume's top folder is always file record 5.
pub const ROOT: FileId = FileId {
    record: 5,
    sequence: 5,
};

const FIRST_USER_RECORD: u32 = 24;

/// False for the root and for files that belong to NTFS itself, such as `$MFT` and `$Extend\\$Quota`.
pub fn is_user_file(id: FileId, parent: FileId) -> bool {
    id.record >= FIRST_USER_RECORD
        && (parent.record >= FIRST_USER_RECORD || parent.record == ROOT.record)
}

/// Splits a 64-bit file reference. `None` for record numbers past 32 bits, which NTFS never uses.
pub fn file_id(reference: u64) -> Option<FileId> {
    Some(FileId {
        record: u32::try_from(reference & 0xFFFF_FFFF_FFFF).ok()?,
        sequence: (reference >> 48) as u16,
    })
}
