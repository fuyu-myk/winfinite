use crate::extensions::Extensions;
use winfinite_core::fold::fold_into;
use winfinite_core::matcher::extension;

/// Identifies a file on one volume. `sequence` tells apart files that reused the same record.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct FileId {
    pub record: u32,
    pub sequence: u16,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Metadata {
    pub size: u64,
    /// Unix seconds, clamped to 1970 through 2106.
    pub modified: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    pub id: FileId,
    pub parent: FileId,
    /// WTF-8 name without any path.
    pub name: Vec<u8>,
    pub is_dir: bool,
    pub metadata: Option<Metadata>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Creates, renames or moves an entry. Known metadata is kept when `metadata` is `None`.
    Upsert(FileRecord),
    Remove(FileId),
    SetMetadata(FileId, Metadata),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum IndexError {
    #[error("the volume has more names than the index can hold")]
    Full,
    #[error("file record {0} is out of range")]
    RecordOutOfRange(u32),
}

pub(crate) const DIRECTORY: u8 = 1;
pub(crate) const DELETED: u8 = 1 << 1;
pub(crate) const HAS_METADATA: u8 = 1 << 2;

pub(crate) const NO_ENTRY: u32 = u32::MAX;
pub(crate) const MAX_RECORD: u32 = 1 << 28;
const MAX_DEPTH: usize = 1024;
const MIN_DELETED_TO_COMPACT: usize = 20_000;

/// Names and metadata of every entry on one volume.
///
/// Entries are append-only. Renames and deletes mark the old entry and leave it for
/// [`Index::compacted`].
#[derive(Debug, Clone, PartialEq)]
pub struct Index {
    pub(crate) root: FileId,
    pub(crate) names: Vec<u8>,
    /// Folded names, each followed by a zero byte.
    pub(crate) folded: Vec<u8>,
    /// Start offsets, with one extra entry marking the end.
    pub(crate) name_start: Vec<u32>,
    pub(crate) folded_start: Vec<u32>,
    pub(crate) record: Vec<u32>,
    pub(crate) sequence: Vec<u16>,
    pub(crate) parent: Vec<u32>,
    pub(crate) parent_sequence: Vec<u16>,
    pub(crate) flags: Vec<u8>,
    pub(crate) ext: Vec<u16>,
    pub(crate) size: Vec<u64>,
    pub(crate) modified: Vec<u32>,
    pub(crate) by_record: Vec<u32>,
    pub(crate) extensions: Extensions,
    pub(crate) deleted: usize,
}

impl Index {
    /// An empty index. `root` identifies the top folder, which gets no entry of its own.
    pub fn new(root: FileId) -> Index {
        Index {
            root,
            names: Vec::new(),
            folded: Vec::new(),
            name_start: vec![0],
            folded_start: vec![0],
            record: Vec::new(),
            sequence: Vec::new(),
            parent: Vec::new(),
            parent_sequence: Vec::new(),
            flags: Vec::new(),
            ext: Vec::new(),
            size: Vec::new(),
            modified: Vec::new(),
            by_record: Vec::new(),
            extensions: Extensions::default(),
            deleted: 0,
        }
    }

    pub fn root(&self) -> FileId {
        self.root
    }

    /// Number of live entries.
    pub fn len(&self) -> usize {
        self.flags.len() - self.deleted
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub(crate) fn slots(&self) -> usize {
        self.flags.len()
    }

    pub fn apply(&mut self, change: Change) -> Result<(), IndexError> {
        match change {
            Change::Upsert(record) => self.upsert(&record),
            Change::Remove(id) => {
                self.remove(id);
                Ok(())
            }
            Change::SetMetadata(id, metadata) => {
                self.set_metadata(id, metadata);
                Ok(())
            }
        }
    }

    pub fn upsert(&mut self, file: &FileRecord) -> Result<(), IndexError> {
        if file.id.record == self.root.record {
            return Ok(());
        }
        let mut metadata = file.metadata;
        if let Some(old) = self.entry_at(file.id.record) {
            if self.sequence[old] == file.id.sequence {
                metadata = metadata.or_else(|| self.metadata(old));
                if self.is_same_place(old, file) {
                    if let Some(metadata) = metadata {
                        self.write_metadata(old, metadata);
                    }
                    return Ok(());
                }
            }
            self.mark_deleted(old);
        }
        self.append(file, metadata)
    }

    pub fn remove(&mut self, id: FileId) {
        if let Some(entry) = self.find(id) {
            self.mark_deleted(entry);
        }
    }

    pub fn set_metadata(&mut self, id: FileId, metadata: Metadata) {
        if let Some(entry) = self.find(id) {
            self.write_metadata(entry, metadata);
        }
    }

    pub fn contains(&self, id: FileId) -> bool {
        self.find(id).is_some()
    }

    pub fn needs_compaction(&self) -> bool {
        self.deleted >= MIN_DELETED_TO_COMPACT && self.deleted * 4 >= self.slots()
    }

    /// A copy without deleted entries.
    pub fn compacted(&self) -> Result<Index, IndexError> {
        let mut next = Index::new(self.root);
        next.reserve(self.len(), self.names.len(), self.folded.len());
        for entry in self.live_entries() {
            next.append(&self.file_record(entry), self.metadata(entry))?;
        }
        next.shrink_to_fit();
        Ok(next)
    }

    pub fn reserve(&mut self, entries: usize, name_bytes: usize, folded_bytes: usize) {
        self.names.reserve(name_bytes);
        self.folded.reserve(folded_bytes);
        self.name_start.reserve(entries);
        self.folded_start.reserve(entries);
        self.record.reserve(entries);
        self.sequence.reserve(entries);
        self.parent.reserve(entries);
        self.parent_sequence.reserve(entries);
        self.flags.reserve(entries);
        self.ext.reserve(entries);
        self.size.reserve(entries);
        self.modified.reserve(entries);
    }

    pub fn shrink_to_fit(&mut self) {
        self.names.shrink_to_fit();
        self.folded.shrink_to_fit();
        self.name_start.shrink_to_fit();
        self.folded_start.shrink_to_fit();
        self.record.shrink_to_fit();
        self.sequence.shrink_to_fit();
        self.parent.shrink_to_fit();
        self.parent_sequence.shrink_to_fit();
        self.flags.shrink_to_fit();
        self.ext.shrink_to_fit();
        self.size.shrink_to_fit();
        self.modified.shrink_to_fit();
        self.by_record.shrink_to_fit();
    }

    pub fn heap_bytes(&self) -> usize {
        self.names.capacity()
            + self.folded.capacity()
            + 4 * (self.name_start.capacity()
                + self.folded_start.capacity()
                + self.record.capacity()
                + self.parent.capacity()
                + self.modified.capacity()
                + self.by_record.capacity())
            + 2 * (self.sequence.capacity() + self.parent_sequence.capacity() + self.ext.capacity())
            + self.flags.capacity()
            + 8 * self.size.capacity()
    }

    /// All reachable entries with their path relative to the root, as WTF-8 joined by `separator`.
    pub fn entries(&self, separator: u8) -> impl Iterator<Item = (Vec<u8>, FileRecord)> {
        self.live_entries()
            .filter_map(move |e| Some((self.relative_path(e, separator)?, self.file_record(e))))
    }

    pub fn paths(&self, separator: u8) -> impl Iterator<Item = Vec<u8>> {
        self.live_entries()
            .filter_map(move |entry| self.relative_path(entry, separator))
    }

    pub fn file_records(&self) -> impl Iterator<Item = FileRecord> {
        self.live_entries().map(|entry| self.file_record(entry))
    }

    pub(crate) fn live_entries(&self) -> impl Iterator<Item = usize> {
        (0..self.slots()).filter(|&entry| self.is_live(entry))
    }

    pub(crate) fn is_live(&self, entry: usize) -> bool {
        self.flags[entry] & DELETED == 0
    }

    pub(crate) fn is_dir(&self, entry: usize) -> bool {
        self.flags[entry] & DIRECTORY != 0
    }

    pub(crate) fn name(&self, entry: usize) -> &[u8] {
        &self.names[self.name_start[entry] as usize..self.name_start[entry + 1] as usize]
    }

    pub(crate) fn folded_name(&self, entry: usize) -> &[u8] {
        &self.folded[self.folded_start[entry] as usize..self.folded_start[entry + 1] as usize - 1]
    }

    pub(crate) fn metadata(&self, entry: usize) -> Option<Metadata> {
        (self.flags[entry] & HAS_METADATA != 0).then(|| Metadata {
            size: self.size[entry],
            modified: self.modified[entry],
        })
    }

    pub(crate) fn id(&self, entry: usize) -> FileId {
        FileId {
            record: self.record[entry],
            sequence: self.sequence[entry],
        }
    }

    pub(crate) fn parent_id(&self, entry: usize) -> FileId {
        FileId {
            record: self.parent[entry],
            sequence: self.parent_sequence[entry],
        }
    }

    pub(crate) fn find(&self, id: FileId) -> Option<usize> {
        self.entry_at(id.record)
            .filter(|&entry| self.sequence[entry] == id.sequence)
    }

    /// The live folder entry for a parent, unless the parent is the root.
    pub(crate) fn parent_entry(&self, entry: usize) -> Parent {
        if self.parent[entry] == self.root.record {
            return Parent::Root;
        }
        match self.find(self.parent_id(entry)) {
            Some(parent) if self.is_dir(parent) => Parent::Entry(parent),
            _ => Parent::Missing,
        }
    }

    /// `None` when an ancestor is missing.
    pub(crate) fn relative_path(&self, entry: usize, separator: u8) -> Option<Vec<u8>> {
        let mut chain = vec![entry];
        let mut current = entry;
        loop {
            match self.parent_entry(current) {
                Parent::Root => break,
                Parent::Entry(parent) if chain.len() < MAX_DEPTH => {
                    chain.push(parent);
                    current = parent;
                }
                Parent::Entry(_) | Parent::Missing => return None,
            }
        }
        let names: Vec<&[u8]> = chain.iter().rev().map(|&e| self.name(e)).collect();
        Some(names.join(&separator))
    }

    pub(crate) fn rebuild_record_table(&mut self) -> Result<(), IndexError> {
        self.by_record.clear();
        for entry in 0..self.slots() {
            if self.is_live(entry) {
                self.link_record(entry)?;
            }
        }
        Ok(())
    }

    fn file_record(&self, entry: usize) -> FileRecord {
        FileRecord {
            id: self.id(entry),
            parent: self.parent_id(entry),
            name: self.name(entry).to_vec(),
            is_dir: self.is_dir(entry),
            metadata: self.metadata(entry),
        }
    }

    fn entry_at(&self, record: u32) -> Option<usize> {
        self.by_record
            .get(record as usize)
            .filter(|&&entry| entry != NO_ENTRY)
            .map(|&entry| entry as usize)
    }

    fn is_same_place(&self, entry: usize, file: &FileRecord) -> bool {
        self.parent_id(entry) == file.parent
            && self.is_dir(entry) == file.is_dir
            && self.name(entry) == file.name
    }

    fn write_metadata(&mut self, entry: usize, metadata: Metadata) {
        self.size[entry] = metadata.size;
        self.modified[entry] = metadata.modified;
        self.flags[entry] |= HAS_METADATA;
    }

    fn mark_deleted(&mut self, entry: usize) {
        self.flags[entry] |= DELETED;
        self.by_record[self.record[entry] as usize] = NO_ENTRY;
        self.deleted += 1;
    }

    fn append(&mut self, file: &FileRecord, metadata: Option<Metadata>) -> Result<(), IndexError> {
        if file.id.record > MAX_RECORD {
            return Err(IndexError::RecordOutOfRange(file.id.record));
        }
        // Folding can at most triple a name.
        let longest = self.names.len().max(self.folded.len()) + file.name.len() * 3 + 1;
        if u32::try_from(longest).is_err() || self.slots() + 1 >= NO_ENTRY as usize {
            return Err(IndexError::Full);
        }
        let entry = self.slots();
        self.names.extend_from_slice(&file.name);
        self.name_start.push(self.names.len() as u32);
        let start = self.folded.len();
        fold_into(&file.name, &mut self.folded);
        let ext = (!file.is_dir)
            .then(|| extension(&self.folded[start..]))
            .flatten();
        self.ext.push(self.extensions.intern(ext));
        self.folded.push(0);
        self.folded_start.push(self.folded.len() as u32);
        self.record.push(file.id.record);
        self.sequence.push(file.id.sequence);
        self.parent.push(file.parent.record);
        self.parent_sequence.push(file.parent.sequence);
        self.flags.push(if file.is_dir { DIRECTORY } else { 0 });
        self.size.push(0);
        self.modified.push(0);
        if let Some(metadata) = metadata {
            self.write_metadata(entry, metadata);
        }
        self.link_record(entry)
    }

    fn link_record(&mut self, entry: usize) -> Result<(), IndexError> {
        let record = self.record[entry];
        if record > MAX_RECORD {
            return Err(IndexError::RecordOutOfRange(record));
        }
        let slot = record as usize;
        if slot >= self.by_record.len() {
            self.by_record.resize(slot + 1, NO_ENTRY);
        }
        self.by_record[slot] = entry as u32;
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Parent {
    Root,
    Entry(usize),
    Missing,
}
