//! Parser for one entry of the master file table.

use crate::bytes::{Bytes, utf16_to_wtf8};
use crate::file_id;
use winfinite_core::time::unix_from_filetime;
use winfinite_index::{FileId, FileRecord, Metadata};

const SECTOR: usize = 512;
const IN_USE: u16 = 1;
const IS_DIRECTORY: u16 = 2;
const MAX_ATTRIBUTES: usize = 1024;

const STANDARD_INFORMATION: u32 = 0x10;
const ATTRIBUTE_LIST: u32 = 0x20;
const FILE_NAME: u32 = 0x30;
const DATA: u32 = 0x80;
const END: u32 = 0xFFFF_FFFF;

const DOS_NAME: u8 = 2;

/// Facts from one file record. A file with many attributes spreads them over several records that
/// all point back to `base`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MftRecord {
    pub id: FileId,
    pub base: Option<FileId>,
    pub is_dir: bool,
    pub name: Option<Name>,
    pub size: Option<u64>,
    /// Unix seconds.
    pub modified: Option<i64>,
    pub(crate) data_runs: Option<Runs>,
    pub(crate) attribute_list: Option<AttributeList>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Name {
    pub parent: FileId,
    /// WTF-8.
    pub text: Vec<u8>,
}

/// Part of an attribute's location on disk, in clusters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Runs {
    pub first_cluster: u64,
    /// Volume cluster and length. A `None` cluster is a hole.
    pub extents: Vec<(Option<u64>, u64)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum AttributeList {
    Resident(Vec<u8>),
    OnDisk { runs: Runs, len: u64 },
}

impl MftRecord {
    pub fn metadata(&self) -> Option<Metadata> {
        Some(Metadata {
            size: if self.is_dir { 0 } else { self.size? },
            modified: clamp_time(self.modified?),
        })
    }

    /// `None` for extension records and records without a name.
    pub fn to_file_record(&self) -> Option<FileRecord> {
        let name = self.name.as_ref().filter(|_| self.base.is_none())?;
        Some(FileRecord {
            id: self.id,
            parent: name.parent,
            name: name.text.clone(),
            is_dir: self.is_dir,
            metadata: self.metadata(),
        })
    }
}

fn clamp_time(seconds: i64) -> u32 {
    seconds.clamp(0, i64::from(u32::MAX)) as u32
}

/// Parses a record as stored on disk, undoing the sector fixups in place.
///
/// `None` when the record is unused, damaged or not a file record.
pub fn parse_on_disk(number: u32, bytes: &mut [u8]) -> Option<MftRecord> {
    if bytes.get(..4)? != b"FILE" || bytes.u16_at(22)? & IN_USE == 0 {
        return None;
    }
    apply_fixups(bytes)?;
    parse(number, bytes)
}

fn apply_fixups(bytes: &mut [u8]) -> Option<()> {
    let table = usize::from(bytes.u16_at(4)?);
    let count = usize::from(bytes.u16_at(6)?);
    let stamp = bytes.u16_at(table)?;
    if count == 0 || (count - 1) * SECTOR > bytes.len() || table + count * 2 > SECTOR - 2 {
        return None;
    }
    for sector in 1..count {
        let tail = sector * SECTOR - 2;
        if bytes.u16_at(tail)? != stamp {
            return None;
        }
        let original = bytes.u16_at(table + sector * 2)?;
        bytes
            .get_mut(tail..tail + 2)?
            .copy_from_slice(&original.to_le_bytes());
    }
    Some(())
}

/// Parses a record whose fixups were already undone, as Windows returns it.
pub fn parse(number: u32, bytes: &[u8]) -> Option<MftRecord> {
    let flags = bytes.u16_at(22)?;
    if bytes.get(..4)? != b"FILE" || flags & IN_USE == 0 {
        return None;
    }
    let base = bytes.u64_at(32)?;
    let mut record = MftRecord {
        id: FileId {
            record: number,
            sequence: bytes.u16_at(16)?,
        },
        base: if base == 0 {
            None
        } else {
            Some(file_id(base)?)
        },
        is_dir: flags & IS_DIRECTORY != 0,
        name: None,
        size: None,
        modified: None,
        data_runs: None,
        attribute_list: None,
    };
    let used = (bytes.u32_at(24)? as usize).min(bytes.len());
    let mut offset = usize::from(bytes.u16_at(20)?);
    let mut name_is_dos = true;
    for _ in 0..MAX_ATTRIBUTES {
        let Some(kind) = bytes[..used].u32_at(offset).filter(|&kind| kind != END) else {
            break;
        };
        let len = bytes.u32_at(offset + 4)? as usize;
        if len < 16 {
            return None;
        }
        let attribute = bytes[..used].slice_at(offset, len)?;
        let unnamed = attribute.u8_at(9)? == 0;
        match kind {
            STANDARD_INFORMATION => {
                record.modified = resident(attribute)
                    .and_then(|value| value.u64_at(8))
                    .map(unix_from_filetime);
            }
            FILE_NAME if name_is_dos => {
                if let Some((name, is_dos)) = resident(attribute).and_then(parse_name)
                    && (record.name.is_none() || !is_dos)
                {
                    record.name = Some(name);
                    name_is_dos = is_dos;
                }
            }
            DATA if unnamed => {
                if let Some(value) = resident(attribute) {
                    record.size = Some(value.len() as u64);
                } else {
                    let runs = parse_runs(attribute)?;
                    if runs.first_cluster == 0 {
                        record.size = attribute.u64_at(48);
                    }
                    record.data_runs = Some(runs);
                }
            }
            ATTRIBUTE_LIST => {
                record.attribute_list = Some(match resident(attribute) {
                    Some(value) => AttributeList::Resident(value.to_vec()),
                    None => AttributeList::OnDisk {
                        runs: parse_runs(attribute)?,
                        len: attribute.u64_at(48)?,
                    },
                });
            }
            _ => {}
        }
        offset += len;
    }
    Some(record)
}

fn resident(attribute: &[u8]) -> Option<&[u8]> {
    if attribute.u8_at(8)? != 0 {
        return None;
    }
    let len = attribute.u32_at(16)? as usize;
    attribute.slice_at(usize::from(attribute.u16_at(20)?), len)
}

fn parse_name(value: &[u8]) -> Option<(Name, bool)> {
    let units = usize::from(value.u8_at(64)?);
    let name = Name {
        parent: file_id(value.u64_at(0)?)?,
        text: utf16_to_wtf8(value.slice_at(66, units * 2)?),
    };
    Some((name, value.u8_at(65)? == DOS_NAME))
}

/// Decodes the mapping pairs of a non-resident attribute.
fn parse_runs(attribute: &[u8]) -> Option<Runs> {
    let first_cluster = attribute.u64_at(16)?;
    let mut offset = usize::from(attribute.u16_at(32)?);
    let mut extents = Vec::new();
    let mut cluster = 0i64;
    loop {
        let header = attribute.u8_at(offset)?;
        if header == 0 {
            return Some(Runs {
                first_cluster,
                extents,
            });
        }
        let len_bytes = usize::from(header & 0x0F);
        let offset_bytes = usize::from(header >> 4);
        let len = signed(attribute.slice_at(offset + 1, len_bytes)?)?;
        let delta = signed(attribute.slice_at(offset + 1 + len_bytes, offset_bytes)?)?;
        cluster = cluster.checked_add(delta)?;
        let start = match offset_bytes {
            0 => None,
            _ => Some(u64::try_from(cluster).ok()?),
        };
        extents.push((start, u64::try_from(len).ok().filter(|&len| len > 0)?));
        offset += 1 + len_bytes + offset_bytes;
    }
}

fn signed(bytes: &[u8]) -> Option<i64> {
    if bytes.len() > 8 {
        return None;
    }
    let negative = bytes.last().is_some_and(|&b| b & 0x80 != 0);
    let mut wide = [if negative { 0xFF } else { 0 }; 8];
    wide[..bytes.len()].copy_from_slice(bytes);
    Some(i64::from_le_bytes(wide))
}

/// Records that hold further `$DATA` runs, from an attribute list.
pub(crate) fn data_records(list: &[u8]) -> Vec<u32> {
    listed_records(list, |kind, unnamed| kind == DATA && unnamed)
}

/// All records named by an attribute list. The file's own record may be among them.
pub(crate) fn extension_records(list: &[u8]) -> Vec<u32> {
    listed_records(list, |_, _| true)
}

fn listed_records(list: &[u8], wanted: impl Fn(u32, bool) -> bool) -> Vec<u32> {
    let mut records = Vec::new();
    let mut rest = list;
    while let (Some(kind), Some(len)) = (rest.u32_at(0), rest.u16_at(4)) {
        if wanted(kind, rest.u8_at(6) == Some(0))
            && let Some(id) = rest.u64_at(16).and_then(file_id)
            && !records.contains(&id.record)
        {
            records.push(id.record);
        }
        match rest.get(usize::from(len)..) {
            Some(next) if len >= 26 => rest = next,
            _ => break,
        }
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mapping_pairs_decode_signed_offsets_and_holes() {
        let mut attribute = vec![0; 64];
        attribute[32] = 64;
        attribute.extend([0x21, 0x10, 0x00, 0x01]);
        attribute.extend([0x11, 0x05, 0xF0]);
        attribute.extend([0x01, 0x03]);
        attribute.push(0);
        let runs = parse_runs(&attribute).unwrap();
        assert_eq!(
            runs.extents,
            [(Some(0x100), 0x10), (Some(0xF0), 5), (None, 3)]
        );
        attribute.pop();
        assert_eq!(parse_runs(&attribute), None);
    }

    #[test]
    fn negative_clusters_are_rejected() {
        let mut attribute = vec![0; 64];
        attribute[32] = 64;
        attribute.extend([0x11, 0x05, 0xF0, 0]);
        assert_eq!(parse_runs(&attribute), None);
    }
}
