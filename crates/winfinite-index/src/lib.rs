#![forbid(unsafe_code)]

mod catalog;
mod extensions;
mod index;
mod memory;
mod results;
mod search;
mod snapshot;
pub mod synthetic;
mod top;
pub mod walk;

pub use catalog::{Catalog, FolderRef, Lookup, Visibility, Volume, VolumeState};
pub use index::{Change, FileId, FileRecord, Index, IndexError, Metadata};
pub use search::{SearchLimits, SearchPlan};
pub use snapshot::{JournalPosition, Snapshot, SnapshotError};
