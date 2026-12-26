//! Parser for change journal and enumeration buffers.

use crate::bytes::{Bytes, utf16_to_wtf8};
use crate::file_id;
use winfinite_index::{FileId, FileRecord};

pub const REASON_FILE_CREATE: u32 = 0x100;
pub const REASON_FILE_DELETE: u32 = 0x200;
pub const REASON_RENAME_OLD_NAME: u32 = 0x1000;
pub const REASON_HARD_LINK_CHANGE: u32 = 0x1_0000;

const ATTRIBUTE_DIRECTORY: u32 = 0x10;
const HEADER_LEN: usize = 60;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsnRecord {
    pub id: FileId,
    pub parent: FileId,
    pub usn: i64,
    pub reason: u32,
    pub is_dir: bool,
    /// WTF-8.
    pub name: Vec<u8>,
}

impl UsnRecord {
    pub fn into_file_record(self) -> FileRecord {
        FileRecord {
            id: self.id,
            parent: self.parent,
            name: self.name,
            is_dir: self.is_dir,
            metadata: None,
        }
    }
}

/// Splits a driver reply into the position to continue from and its records.
///
/// `None` when the buffer has no position. Damaged records end the iteration.
pub fn parse_buffer(bytes: &[u8]) -> Option<(u64, UsnRecords<'_>)> {
    Some((bytes.u64_at(0)?, UsnRecords(&bytes[8..])))
}

pub struct UsnRecords<'a>(&'a [u8]);

impl Iterator for UsnRecords<'_> {
    type Item = UsnRecord;

    fn next(&mut self) -> Option<UsnRecord> {
        loop {
            let len = self.0.u32_at(0)? as usize;
            let record = self.0.get(..len).filter(|_| len >= HEADER_LEN)?;
            self.0 = &self.0[len..];
            if let Some(parsed) = parse_record(record) {
                return Some(parsed);
            }
        }
    }
}

/// Version 2 records only. Version 3 carries 128-bit ids, which appear on ReFS.
fn parse_record(record: &[u8]) -> Option<UsnRecord> {
    if record.u16_at(4)? != 2 {
        return None;
    }
    let name_len = usize::from(record.u16_at(56)?);
    let name_offset = usize::from(record.u16_at(58)?);
    Some(UsnRecord {
        id: file_id(record.u64_at(8)?)?,
        parent: file_id(record.u64_at(16)?)?,
        usn: record.u64_at(24)? as i64,
        reason: record.u32_at(40)?,
        is_dir: record.u32_at(52)? & ATTRIBUTE_DIRECTORY != 0,
        name: utf16_to_wtf8(record.slice_at(name_offset, name_len)?),
    })
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use proptest::prelude::*;

    pub fn encode(record: &UsnRecord) -> Vec<u8> {
        let units = winfinite_core::wtf8::decode_wide(&record.name).unwrap();
        let name: Vec<u8> = units.iter().flat_map(|unit| unit.to_le_bytes()).collect();
        let len = (HEADER_LEN + name.len()).next_multiple_of(8);
        let reference = |id: FileId| u64::from(id.record) | u64::from(id.sequence) << 48;
        let mut bytes = vec![0; len];
        bytes[0..4].copy_from_slice(&(len as u32).to_le_bytes());
        bytes[4..6].copy_from_slice(&2u16.to_le_bytes());
        bytes[8..16].copy_from_slice(&reference(record.id).to_le_bytes());
        bytes[16..24].copy_from_slice(&reference(record.parent).to_le_bytes());
        bytes[24..32].copy_from_slice(&record.usn.to_le_bytes());
        bytes[40..44].copy_from_slice(&record.reason.to_le_bytes());
        bytes[52..56].copy_from_slice(&(if record.is_dir { 0x10u32 } else { 0x20 }).to_le_bytes());
        bytes[56..58].copy_from_slice(&(name.len() as u16).to_le_bytes());
        bytes[58..60].copy_from_slice(&(HEADER_LEN as u16).to_le_bytes());
        bytes[HEADER_LEN..HEADER_LEN + name.len()].copy_from_slice(&name);
        bytes
    }

    fn sample(record: u32, name: &[u8]) -> UsnRecord {
        UsnRecord {
            id: FileId {
                record,
                sequence: 3,
            },
            parent: crate::ROOT,
            usn: 77,
            reason: REASON_FILE_CREATE,
            is_dir: record.is_multiple_of(2),
            name: name.to_vec(),
        }
    }

    #[test]
    fn reads_consecutive_records() {
        let records = [
            sample(30, "桜.txt".as_bytes()),
            sample(31, b"odd \xED\xA0\x80"),
            sample(32, b""),
        ];
        let mut buffer = 99u64.to_le_bytes().to_vec();
        records.iter().for_each(|r| buffer.extend(encode(r)));
        let (next, parsed) = parse_buffer(&buffer).unwrap();
        assert_eq!(next, 99);
        assert_eq!(parsed.collect::<Vec<_>>(), records);
    }

    #[test]
    fn skips_other_versions_and_stops_at_damage() {
        let mut other = encode(&sample(30, b"v3"));
        other[4] = 3;
        let good = encode(&sample(31, b"v2"));
        let mut buffer = [&[0; 8], other.as_slice(), good.as_slice()].concat();
        buffer.extend([1, 0, 0, 0]);
        let names: Vec<_> = parse_buffer(&buffer).unwrap().1.map(|r| r.name).collect();
        assert_eq!(names, [b"v2"]);
        assert!(parse_buffer(&[0; 7]).is_none());
    }

    proptest! {
        #[test]
        fn arbitrary_buffers_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..300)) {
            if let Some((_, records)) = parse_buffer(&bytes) {
                records.for_each(drop);
            }
        }
    }
}
