//! Reads the whole master file table in bulk from a volume or an image of one.

use crate::bytes::Bytes;
use crate::record::{
    AttributeList, MftRecord, Runs, data_records, extension_records, parse_on_disk,
};
use rayon::prelude::*;
use std::collections::HashMap;
use std::io;
use std::sync::Arc;
use winfinite_core::{BackendError, CancelToken};
use winfinite_index::{FileId, FileRecord};

const CHUNK_BYTES: usize = 4 * 1024 * 1024;
const MAX_LIST_BYTES: u64 = 16 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum MftError {
    #[error("the volume can't be read")]
    Io(#[from] io::Error),
    #[error("this is not an NTFS volume")]
    NotNtfs,
    #[error("the master file table is damaged")]
    Damaged,
    #[error("cancelled")]
    Cancelled,
}

impl From<BackendError> for MftError {
    fn from(_: BackendError) -> MftError {
        MftError::Cancelled
    }
}

/// Random access to the bytes of a volume. Offsets and lengths are multiples of the sector size.
pub trait ReadAt {
    fn read_exact_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<()>;
}

impl<R: ReadAt + ?Sized> ReadAt for &R {
    fn read_exact_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<()> {
        (**self).read_exact_at(buffer, offset)
    }
}

impl<R: ReadAt + ?Sized> ReadAt for Arc<R> {
    fn read_exact_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<()> {
        (**self).read_exact_at(buffer, offset)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Geometry {
    cluster: u64,
    record: usize,
    mft_start: u64,
}

pub struct Mft<R> {
    volume: R,
    geometry: Geometry,
    /// Byte ranges of the table on the volume, in order.
    extents: Vec<(u64, u64)>,
}

impl<R: ReadAt> Mft<R> {
    pub fn open(volume: R) -> Result<Mft<R>, MftError> {
        let mut boot = [0; 4096];
        volume.read_exact_at(&mut boot, 0)?;
        let geometry = parse_boot_sector(&boot).ok_or(MftError::NotNtfs)?;
        let mut mft = Mft {
            volume,
            geometry,
            extents: vec![(geometry.mft_start, geometry.record as u64)],
        };
        let first = mft.read_record(0)?.ok_or(MftError::Damaged)?;
        let mut runs: Vec<Runs> = first.data_runs.clone().into_iter().collect();
        mft.extents = mft.to_extents(&runs)?;
        if let Some(list) = &first.attribute_list {
            let list = mft.read_attribute_list(list)?;
            for number in data_records(&list) {
                if number != 0 {
                    let more = mft.read_record(number)?.ok_or(MftError::Damaged)?;
                    runs.extend(more.data_runs);
                    mft.extents = mft.to_extents(&runs)?;
                }
            }
        }
        Ok(mft)
    }

    /// Number of record slots, used or not.
    pub fn record_count(&self) -> u64 {
        let bytes: u64 = self.extents.iter().map(|&(_, len)| len).sum();
        bytes / self.geometry.record as u64
    }

    pub fn read_record(&self, number: u32) -> Result<Option<MftRecord>, MftError> {
        let mut bytes = vec![0; self.geometry.record];
        let mut position = u64::from(number) * self.geometry.record as u64;
        for &(start, len) in &self.extents {
            if position < len {
                self.volume.read_exact_at(&mut bytes, start + position)?;
                return Ok(parse_on_disk(number, &mut bytes));
            }
            position -= len;
        }
        Ok(None)
    }

    /// Visits every record in use, in batches. `seen` receives the number of slots read so far.
    pub fn for_each_batch(
        &self,
        cancel: &CancelToken,
        mut visit: impl FnMut(Vec<MftRecord>, u64),
    ) -> Result<(), MftError> {
        let size = self.geometry.record;
        let mut buffer = vec![0; CHUNK_BYTES / size * size];
        let mut number = 0u64;
        for &(start, len) in &self.extents {
            let mut done = 0;
            while done < len {
                cancel.check()?;
                let take = (len - done).min(buffer.len() as u64) as usize;
                let bytes = &mut buffer[..take];
                self.volume.read_exact_at(bytes, start + done)?;
                let records = bytes
                    .par_chunks_exact_mut(size)
                    .enumerate()
                    .filter_map(|(i, record)| {
                        parse_on_disk(u32::try_from(number + i as u64).ok()?, record)
                    })
                    .collect();
                number += (take / size) as u64;
                done += take as u64;
                visit(records, number);
            }
        }
        Ok(())
    }

    /// Visits every file once, joining attributes that spilled into extension records. `progress`
    /// receives the percentage of the table that has been read.
    pub fn for_each_file(
        &self,
        cancel: &CancelToken,
        mut visit: impl FnMut(MftRecord),
        mut progress: impl FnMut(u8),
    ) -> Result<(), MftError> {
        let total = self.record_count().max(1);
        let mut extensions: HashMap<FileId, Vec<MftRecord>> = HashMap::new();
        let mut waiting = Vec::new();
        self.for_each_batch(cancel, |records, read| {
            progress((read.min(total) * 100 / total) as u8);
            for record in records {
                match record.base {
                    Some(base) => extensions.entry(base).or_default().push(record),
                    None if record.attribute_list.is_some() => waiting.push(record),
                    None => visit(record),
                }
            }
        })?;
        for mut record in waiting {
            for part in extensions.remove(&record.id).into_iter().flatten() {
                record.absorb(part);
            }
            visit(record);
        }
        Ok(())
    }

    pub fn files(&self, cancel: &CancelToken) -> Result<Vec<FileRecord>, MftError> {
        let mut files = Vec::new();
        let visit = |record: MftRecord| files.extend(record.to_file_record());
        self.for_each_file(cancel, visit, |_| {})?;
        Ok(files)
    }

    /// Fetches the extension records of a file that was read on its own.
    pub fn complete(
        &self,
        mut record: MftRecord,
        mut read: impl FnMut(u32) -> Option<MftRecord>,
    ) -> Result<MftRecord, MftError> {
        if let Some(list) = &record.attribute_list {
            for number in extension_records(&self.read_attribute_list(list)?) {
                let part = read(number).filter(|part| part.base == Some(record.id));
                part.into_iter().for_each(|part| record.absorb(part));
            }
        }
        Ok(record)
    }

    fn read_attribute_list(&self, list: &AttributeList) -> Result<Vec<u8>, MftError> {
        match list {
            AttributeList::Resident(bytes) => Ok(bytes.clone()),
            AttributeList::OnDisk { len, .. } if *len > MAX_LIST_BYTES => Err(MftError::Damaged),
            AttributeList::OnDisk { runs, len } => {
                let mut bytes = Vec::new();
                for (start, extent) in self.to_extents(std::slice::from_ref(runs))? {
                    let at = bytes.len();
                    let end = at as u64 + extent;
                    if end > MAX_LIST_BYTES + self.geometry.cluster {
                        return Err(MftError::Damaged);
                    }
                    bytes.resize(end as usize, 0);
                    self.volume.read_exact_at(&mut bytes[at..], start)?;
                }
                bytes.truncate(*len as usize);
                Ok(bytes)
            }
        }
    }

    fn to_extents(&self, runs: &[Runs]) -> Result<Vec<(u64, u64)>, MftError> {
        let mut parts: Vec<&Runs> = runs.iter().collect();
        parts.sort_by_key(|part| part.first_cluster);
        parts
            .iter()
            .flat_map(|part| &part.extents)
            .map(|&(cluster, len)| {
                let start = cluster?.checked_mul(self.geometry.cluster)?;
                let len = len.checked_mul(self.geometry.cluster)?;
                start.checked_add(len)?;
                Some((start, len))
            })
            .collect::<Option<Vec<_>>>()
            .filter(|extents| {
                let whole = |&(_, len): &(u64, u64)| len % self.geometry.record as u64 == 0;
                !extents.is_empty() && extents.iter().all(whole)
            })
            .ok_or(MftError::Damaged)
    }
}

impl MftRecord {
    pub(crate) fn absorb(&mut self, part: MftRecord) {
        // The long name may be in another record than the short one.
        if self.name.as_ref().is_none_or(|name| name.is_dos) {
            self.name = part.name.or(self.name.take());
        }
        self.size = self.size.or(part.size);
        self.modified = self.modified.or(part.modified);
    }
}

fn parse_boot_sector(boot: &[u8]) -> Option<Geometry> {
    if boot.slice_at(3, 8)? != b"NTFS    " {
        return None;
    }
    let sector = u64::from(boot.u16_at(11)?);
    let per_cluster = match boot.u8_at(13)? {
        n @ 0..=0x80 => u64::from(n),
        n => 1u64.checked_shl(u32::from(n.wrapping_neg()))?,
    };
    let cluster = sector.checked_mul(per_cluster)?;
    let record = match boot.u8_at(64)? as i8 {
        n @ 1.. => cluster.checked_mul(n as u64)?,
        n => 1u64.checked_shl(u32::from(n.unsigned_abs()))?,
    };
    let valid = (512..=4096).contains(&sector)
        && sector.is_power_of_two()
        && cluster.is_power_of_two()
        && cluster <= 2 * 1024 * 1024
        && record.is_power_of_two()
        && (1024..=65536).contains(&record);
    valid.then_some(Geometry {
        cluster,
        record: record as usize,
        mft_start: boot.u64_at(48)?.checked_mul(cluster)?,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ROOT;
    use crate::record::Name;

    #[test]
    fn the_long_name_wins_in_whichever_record_it_is() {
        let record = |text: &str, is_dos| MftRecord {
            name: Some(Name {
                parent: ROOT,
                text: text.into(),
                is_dos,
            }),
            ..MftRecord::default()
        };
        let merged = |mut base: MftRecord, part| {
            base.absorb(part);
            base.name.map(|name| name.text)
        };
        let long = || record("long file name.txt", false);
        let short = || record("LONGFI~1.TXT", true);
        assert_eq!(merged(short(), long()), long().name.map(|n| n.text));
        assert_eq!(merged(long(), short()), long().name.map(|n| n.text));
        assert_eq!(
            merged(short(), MftRecord::default()),
            short().name.map(|n| n.text)
        );
        assert_eq!(
            merged(MftRecord::default(), short()),
            short().name.map(|n| n.text)
        );
    }
}
