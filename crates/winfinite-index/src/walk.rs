//! Builds an index by listing folders. Used where no change journal is available.

use crate::index::{FileId, FileRecord, Index, IndexError, Metadata};
use rayon::prelude::*;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use winfinite_core::{CancelToken, wtf8};

const ROOT: FileId = FileId {
    record: 0,
    sequence: 1,
};

#[derive(Debug, thiserror::Error)]
pub enum WalkError {
    #[error("the folder can't be read")]
    Unreadable(#[source] std::io::Error),
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Index(#[from] IndexError),
}

struct Listed {
    name: Vec<u8>,
    is_dir: bool,
    metadata: Option<Metadata>,
    path: PathBuf,
}

/// Indexes everything below `root`. Links are recorded but not followed, and folders that can't be
/// read are skipped. `progress` receives the number of entries so far.
pub fn walk(
    root: &Path,
    cancel: &CancelToken,
    mut progress: impl FnMut(u64),
) -> Result<Index, WalkError> {
    fs::read_dir(root).map_err(WalkError::Unreadable)?;
    let mut index = Index::new(ROOT);
    let mut next_record = 1;
    let mut level = vec![(ROOT, root.to_path_buf())];
    while !level.is_empty() {
        let mut below = Vec::new();
        for batch in level.chunks(1024) {
            if cancel.is_cancelled() {
                return Err(WalkError::Cancelled);
            }
            let listings: Vec<Vec<Listed>> = batch.par_iter().map(|(_, path)| list(path)).collect();
            for ((parent, _), listing) in batch.iter().zip(listings) {
                for item in listing {
                    let id = FileId {
                        record: next_record,
                        sequence: 1,
                    };
                    next_record += 1;
                    index.upsert(&FileRecord {
                        id,
                        parent: *parent,
                        name: item.name,
                        is_dir: item.is_dir,
                        metadata: item.metadata,
                    })?;
                    if item.is_dir {
                        below.push((id, item.path));
                    }
                }
            }
            progress(index.len() as u64);
        }
        level = below;
    }
    index.shrink_to_fit();
    Ok(index)
}

fn list(folder: &Path) -> Vec<Listed> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            Some(Listed {
                name: wtf8::from_path(Path::new(&entry.file_name())),
                is_dir: kind.is_dir(),
                metadata: entry.metadata().ok().map(|m| convert(&m)),
                path: entry.path(),
            })
        })
        .collect()
}

fn convert(metadata: &fs::Metadata) -> Metadata {
    let modified = metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_secs());
    Metadata {
        size: if metadata.is_dir() { 0 } else { metadata.len() },
        modified: u32::try_from(modified).unwrap_or(u32::MAX),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lists_nested_folders_and_does_not_follow_links() {
        let root = tempfile::tempdir().unwrap();
        fs::create_dir_all(root.path().join("a/b")).unwrap();
        fs::write(root.path().join("a/b/file.txt"), b"hello").unwrap();
        #[cfg(unix)]
        std::os::unix::fs::symlink(root.path().join("a"), root.path().join("link")).unwrap();
        let index = walk(root.path(), &CancelToken::new(), |_| {}).unwrap();
        let mut paths: Vec<_> = index
            .paths(b'/')
            .map(|path| String::from_utf8(path).unwrap())
            .collect();
        paths.sort();
        paths.retain(|path| path != "link");
        assert_eq!(paths, ["a", "a/b", "a/b/file.txt"]);
        let file = index.file_records().find(|file| !file.is_dir).unwrap();
        assert!(file.metadata.is_some());
    }

    #[test]
    fn missing_folders_and_cancellation_are_errors() {
        let root = tempfile::tempdir().unwrap();
        let missing = walk(&root.path().join("none"), &CancelToken::new(), |_| {});
        assert!(matches!(missing, Err(WalkError::Unreadable(_))));
        let cancel = CancelToken::new();
        cancel.cancel();
        assert!(matches!(
            walk(root.path(), &cancel, |_| {}),
            Err(WalkError::Cancelled)
        ));
    }
}
