use crate::extensions::{Extensions, OTHER_EXTENSION};
use crate::index::{DELETED, FileId, Index, IndexError, MAX_RECORD};
use bytemuck::Pod;
use crc32fast::Hasher;
use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Write};
use std::path::Path;

const MAGIC: &[u8; 8] = b"WFINDEX\0";
const VERSION: u32 = 1;

#[cfg(target_endian = "big")]
compile_error!("snapshots are written in little-endian order");

/// Where to resume reading a volume's change journal.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct JournalPosition {
    pub volume_serial: u64,
    pub journal_id: u64,
    pub next_usn: i64,
}

/// An index together with the journal position it reflects.
#[derive(Debug, Clone, PartialEq)]
pub struct Snapshot {
    pub index: Index,
    pub position: JournalPosition,
    pub metadata_complete: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum SnapshotError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("not an index snapshot")]
    WrongFormat,
    #[error("snapshot version {0} is not supported")]
    WrongVersion(u32),
    #[error("the snapshot is damaged")]
    Damaged,
    #[error(transparent)]
    Index(#[from] IndexError),
}

impl Snapshot {
    /// Writes to a temporary file next to `path`, then renames it into place.
    pub fn save(
        index: &Index,
        position: JournalPosition,
        metadata_complete: bool,
        path: &Path,
    ) -> Result<(), SnapshotError> {
        let temporary = path.with_extension("tmp");
        let mut file = BufWriter::with_capacity(1 << 20, File::create(&temporary)?);
        write(index, position, metadata_complete, &mut file)?;
        let file = file.into_inner().map_err(io::IntoInnerError::into_error)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, path)?;
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Snapshot, SnapshotError> {
        let file = File::open(path)?;
        let len = file.metadata()?.len();
        Snapshot::read(BufReader::with_capacity(1 << 20, file), len)
    }

    /// Reads a snapshot of at most `len` bytes. Safe to call on untrusted data.
    pub fn read(source: impl Read, len: u64) -> Result<Snapshot, SnapshotError> {
        let mut reader = Reader {
            source,
            hasher: Hasher::new(),
            remaining: len,
        };
        let mut magic = [0; 8];
        reader.fill(&mut magic).map_err(as_wrong_format)?;
        if &magic != MAGIC {
            return Err(SnapshotError::WrongFormat);
        }
        let version = reader.value::<u32>()?;
        if version != VERSION {
            return Err(SnapshotError::WrongVersion(version));
        }
        let position = JournalPosition {
            volume_serial: reader.value()?,
            journal_id: reader.value()?,
            next_usn: reader.value()?,
        };
        let metadata_complete = reader.value::<u8>()? != 0;
        let mut index = Index::new(FileId {
            record: reader.value()?,
            sequence: reader.value()?,
        });
        index.names = reader.array()?;
        index.folded = reader.array()?;
        index.name_start = reader.array()?;
        index.folded_start = reader.array()?;
        index.record = reader.array()?;
        index.sequence = reader.array()?;
        index.parent = reader.array()?;
        index.parent_sequence = reader.array()?;
        index.flags = reader.array()?;
        index.ext = reader.array()?;
        index.size = reader.array()?;
        index.modified = reader.array()?;
        let count = reader.value::<u32>()?;
        let names = (0..count)
            .map(|_| reader.array::<u8>().map(Vec::into_boxed_slice))
            .collect::<Result<Vec<_>, _>>()?;
        index.extensions = Extensions::from_names(names).ok_or(SnapshotError::Damaged)?;
        let computed = reader.hasher.clone().finalize();
        if reader.value::<u32>()? != computed || !is_consistent(&index) {
            return Err(SnapshotError::Damaged);
        }
        index.deleted = index.flags.iter().filter(|&&f| f & DELETED != 0).count();
        index.rebuild_record_table()?;
        Ok(Snapshot {
            index,
            position,
            metadata_complete,
        })
    }
}

fn as_wrong_format(error: SnapshotError) -> SnapshotError {
    match error {
        SnapshotError::Damaged => SnapshotError::WrongFormat,
        other => other,
    }
}

fn write(
    index: &Index,
    position: JournalPosition,
    metadata_complete: bool,
    out: &mut impl Write,
) -> io::Result<()> {
    let mut writer = Writer {
        out,
        hasher: Hasher::new(),
    };
    writer.bytes(MAGIC)?;
    writer.value(VERSION)?;
    writer.value(position.volume_serial)?;
    writer.value(position.journal_id)?;
    writer.value(position.next_usn)?;
    writer.value(u8::from(metadata_complete))?;
    writer.value(index.root.record)?;
    writer.value(index.root.sequence)?;
    writer.array(&index.names)?;
    writer.array(&index.folded)?;
    writer.array(&index.name_start)?;
    writer.array(&index.folded_start)?;
    writer.array(&index.record)?;
    writer.array(&index.sequence)?;
    writer.array(&index.parent)?;
    writer.array(&index.parent_sequence)?;
    writer.array(&index.flags)?;
    writer.array(&index.ext)?;
    writer.array(&index.size)?;
    writer.array(&index.modified)?;
    writer.value(index.extensions.len() as u32)?;
    for name in index.extensions.iter() {
        writer.array(name)?;
    }
    let checksum = writer.hasher.clone().finalize();
    writer.value(checksum)
}

struct Writer<'a, W> {
    out: &'a mut W,
    hasher: Hasher,
}

impl<W: Write> Writer<'_, W> {
    fn bytes(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.hasher.update(bytes);
        self.out.write_all(bytes)
    }

    fn value<T: Pod>(&mut self, value: T) -> io::Result<()> {
        self.bytes(bytemuck::bytes_of(&value))
    }

    fn array<T: Pod>(&mut self, values: &[T]) -> io::Result<()> {
        self.value(values.len() as u64)?;
        self.bytes(bytemuck::cast_slice(values))
    }
}

struct Reader<R> {
    source: R,
    hasher: Hasher,
    remaining: u64,
}

impl<R: Read> Reader<R> {
    fn fill(&mut self, buffer: &mut [u8]) -> Result<(), SnapshotError> {
        self.remaining = self
            .remaining
            .checked_sub(buffer.len() as u64)
            .ok_or(SnapshotError::Damaged)?;
        self.source.read_exact(buffer).map_err(|e| match e.kind() {
            io::ErrorKind::UnexpectedEof => SnapshotError::Damaged,
            _ => SnapshotError::Io(e),
        })?;
        self.hasher.update(buffer);
        Ok(())
    }

    fn value<T: Pod>(&mut self) -> Result<T, SnapshotError> {
        let mut value = T::zeroed();
        self.fill(bytemuck::bytes_of_mut(&mut value))?;
        Ok(value)
    }

    fn array<T: Pod>(&mut self) -> Result<Vec<T>, SnapshotError> {
        let count = self.value::<u64>()?;
        let bytes = count.checked_mul(size_of::<T>() as u64);
        if bytes.is_none_or(|bytes| bytes > self.remaining) {
            return Err(SnapshotError::Damaged);
        }
        let mut values = vec![T::zeroed(); count as usize];
        self.fill(bytemuck::cast_slice_mut(&mut values))?;
        Ok(values)
    }
}

fn is_consistent(index: &Index) -> bool {
    let slots = index.flags.len();
    let same_length = [
        index.record.len(),
        index.sequence.len(),
        index.parent.len(),
        index.parent_sequence.len(),
        index.ext.len(),
        index.size.len(),
        index.modified.len(),
    ]
    .iter()
    .all(|&len| len == slots);
    let covers = |starts: &[u32], bytes: &[u8]| {
        starts.len() == slots + 1
            && starts.first() == Some(&0)
            && starts
                .last()
                .is_some_and(|&end| end as usize == bytes.len())
            && starts.is_sorted()
    };
    same_length
        && covers(&index.name_start, &index.names)
        && covers(&index.folded_start, &index.folded)
        && index
            .folded_start
            .windows(2)
            .all(|pair| pair[0] < pair[1] && index.folded[pair[1] as usize - 1] == 0)
        && index.record.iter().all(|&record| record <= MAX_RECORD)
        && index
            .ext
            .iter()
            .all(|&id| id == OTHER_EXTENSION || usize::from(id) <= index.extensions.len())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::synthetic;

    const POSITION: JournalPosition = JournalPosition {
        volume_serial: 0xABCD,
        journal_id: 42,
        next_usn: 9000,
    };

    fn encoded(index: &Index) -> Vec<u8> {
        let mut bytes = Vec::new();
        write(index, POSITION, true, &mut bytes).unwrap();
        bytes
    }

    fn read(bytes: &[u8]) -> Result<Snapshot, SnapshotError> {
        Snapshot::read(bytes, bytes.len() as u64)
    }

    #[test]
    fn save_and_load_round_trip() {
        let index = synthetic::generate(5_000, 1);
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("c.wfindex");
        Snapshot::save(&index, POSITION, true, &path).unwrap();
        let loaded = Snapshot::load(&path).unwrap();
        assert_eq!(loaded.position, POSITION);
        assert!(loaded.metadata_complete);
        assert_eq!(loaded.index, index);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn any_flipped_byte_is_detected() {
        let bytes = encoded(&synthetic::generate(40, 1));
        for at in 0..bytes.len() {
            let mut damaged = bytes.clone();
            damaged[at] ^= 0x40;
            assert!(read(&damaged).is_err(), "byte {at}");
        }
    }

    #[test]
    fn truncated_files_are_rejected() {
        let bytes = encoded(&synthetic::generate(40, 1));
        for len in 0..bytes.len() {
            assert!(read(&bytes[..len]).is_err(), "length {len}");
        }
        assert!(matches!(read(b"hello"), Err(SnapshotError::WrongFormat)));
    }
}
