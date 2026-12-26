//! Builds an index by listing folders. Used where no change journal is available.

use crate::index::{FileId, FileRecord, Index, IndexError, Metadata};
use rayon::prelude::*;
use std::path::{MAIN_SEPARATOR, Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::UNIX_EPOCH;
use std::{fs, io};
use winfinite_core::{CancelToken, wtf8};

#[derive(Debug, thiserror::Error)]
pub enum WalkError {
    #[error("the folder can't be read")]
    Unreadable(#[source] std::io::Error),
    #[error("cancelled")]
    Cancelled,
    #[error(transparent)]
    Index(#[from] IndexError),
}

/// An item in a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: FileId,
    /// WTF-8.
    pub name: Vec<u8>,
    pub is_dir: bool,
    pub metadata: Option<Metadata>,
}

/// Lists the folders of one tree.
pub trait Folders: Sync {
    fn root(&self) -> FileId;
    /// Must not follow links, whatever has happened to the folder since it was found.
    fn list(&self, folder: FileId, path: &Path) -> io::Result<Vec<Listed>>;
}

/// Makes up ids for files that don't have any.
#[derive(Debug, Default)]
pub struct MadeUpIds(AtomicU32);

impl MadeUpIds {
    pub const ROOT: FileId = FileId {
        record: 0,
        sequence: 1,
    };

    pub fn next(&self) -> FileId {
        FileId {
            record: self.0.fetch_add(1, Ordering::Relaxed) + 1,
            sequence: 1,
        }
    }
}

/// Indexes everything below `root`, using [`ByPath`].
pub fn walk(root: &Path, cancel: &CancelToken) -> Result<Index, WalkError> {
    walk_folders(root, &ByPath::default(), cancel)
}

/// Indexes everything below `root`. Folders that can't be read are skipped.
pub fn walk_folders(
    root: &Path,
    folders: &impl Folders,
    cancel: &CancelToken,
) -> Result<Index, WalkError> {
    if cancel.is_cancelled() {
        return Err(WalkError::Cancelled);
    }
    let top = folders.list(folders.root(), root);
    let top = top.map_err(WalkError::Unreadable)?;
    let mut index = Index::new(folders.root());
    let mut level = Vec::new();
    add(&mut index, folders.root(), top, &mut level)?;
    while !level.is_empty() {
        let mut below = Vec::new();
        for batch in level.chunks(1024) {
            if cancel.is_cancelled() {
                return Err(WalkError::Cancelled);
            }
            let list = |&id: &FileId| {
                let path = root.join(path_below(&index, id)?);
                folders.list(id, &path).ok()
            };
            let listings: Vec<_> = batch.par_iter().map(list).collect();
            for (&id, items) in batch.iter().zip(listings) {
                add(&mut index, id, items.unwrap_or_default(), &mut below)?;
            }
        }
        level = below;
    }
    index.shrink_to_fit();
    Ok(index)
}

/// Only made for the folders being listed, because all of them could take a lot of memory.
fn path_below(index: &Index, folder: FileId) -> Option<PathBuf> {
    let separator = u8::try_from(MAIN_SEPARATOR).ok()?;
    let path = index.relative_path(index.find(folder)?, separator)?;
    wtf8::to_path(&path).ok()
}

fn add(
    index: &mut Index,
    parent: FileId,
    items: Vec<Listed>,
    below: &mut Vec<FileId>,
) -> Result<(), IndexError> {
    for item in items {
        // Someone who keeps moving a folder ahead of the walk can't keep it going for ever.
        if item.is_dir && !index.contains(item.id) {
            below.push(item.id);
        }
        index.upsert(&FileRecord {
            id: item.id,
            parent,
            name: item.name,
            is_dir: item.is_dir,
            metadata: item.metadata,
        })?;
    }
    Ok(())
}

/// Lists what the current user can see. Not for services, because a folder that somebody replaces
/// with a link in the meantime is followed.
#[derive(Debug, Default)]
pub struct ByPath(MadeUpIds);

impl Folders for ByPath {
    fn root(&self) -> FileId {
        MadeUpIds::ROOT
    }

    fn list(&self, _: FileId, path: &Path) -> io::Result<Vec<Listed>> {
        let ByPath(ids) = self;
        let entries = fs::read_dir(path)?.filter_map(Result::ok);
        let listed = entries.filter_map(|entry| {
            let kind = entry.file_type().ok()?;
            Some(Listed {
                id: ids.next(),
                name: wtf8::from_path(Path::new(&entry.file_name())),
                is_dir: kind.is_dir(),
                metadata: entry.metadata().ok().map(|m| convert(&m)),
            })
        });
        Ok(listed.collect())
    }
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
        let index = walk(root.path(), &CancelToken::new()).unwrap();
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

    /// A folder that somebody moves into itself again and again while it is listed.
    struct Restless;

    impl Folders for Restless {
        fn root(&self) -> FileId {
            MadeUpIds::ROOT
        }

        fn list(&self, folder: FileId, _: &Path) -> io::Result<Vec<Listed>> {
            let next = FileId {
                record: folder.record % 2 + 1,
                sequence: 1,
            };
            Ok(vec![Listed {
                id: next,
                name: b"again".to_vec(),
                is_dir: true,
                metadata: None,
            }])
        }
    }

    #[test]
    fn moving_folders_cannot_keep_the_walk_going() {
        let index = walk_folders(Path::new("/"), &Restless, &CancelToken::new()).unwrap();
        assert_eq!(index.len(), 2);
        assert!(index.paths(b'/').count() <= 2);
    }

    #[test]
    fn missing_folders_and_cancellation_are_errors() {
        let root = tempfile::tempdir().unwrap();
        let missing = walk(&root.path().join("none"), &CancelToken::new());
        assert!(matches!(missing, Err(WalkError::Unreadable(_))));
        let cancel = CancelToken::new();
        cancel.cancel();
        assert!(matches!(
            walk(root.path(), &cancel),
            Err(WalkError::Cancelled)
        ));
    }
}
