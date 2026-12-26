//! Query and reply layouts from the Everything SDK's `Everything_IPC.h`.

use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};
use winfinite_core::time::unix_from_filetime;
use winfinite_core::{SearchHit, Sort, wtf8};

pub const COPYDATA_QUERY2W: usize = 18;

const MATCH_DIACRITICS: u32 = 0x10;
const REQUEST_FULL_PATH: u32 = 0x04;
const REQUEST_SIZE: u32 = 0x10;
const REQUEST_MODIFIED: u32 = 0x40;
const REQUEST: u32 = REQUEST_FULL_PATH | REQUEST_SIZE | REQUEST_MODIFIED;

const ITEM_IS_FOLDER: u32 = 0x01;
const HEADER_LEN: usize = 20;
const ITEM_LEN: usize = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("Everything sent a reply that can't be read")]
pub struct MalformedReply;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reply {
    pub total: u32,
    pub hits: Vec<SearchHit>,
}

/// Encodes a query whose reply goes to window `reply_to` tagged with `reply_id`.
pub fn encode_query(reply_to: u32, reply_id: u32, search: &str, sort: Sort, limit: u32) -> Vec<u8> {
    let sort = match sort {
        Sort::Name => 1,
        Sort::Size => 6,
        Sort::Relevance | Sort::Modified => 14,
    };
    let header = [
        reply_to,
        reply_id,
        MATCH_DIACRITICS,
        0,
        limit,
        REQUEST,
        sort,
    ];
    header
        .iter()
        .flat_map(|value: &u32| value.to_le_bytes())
        .chain(
            search
                .encode_utf16()
                .chain([0])
                .flat_map(|unit| unit.to_le_bytes()),
        )
        .collect()
}

pub fn decode_reply(bytes: &[u8]) -> Result<Reply, MalformedReply> {
    let total = u32_at(bytes, 0)?;
    let count = u32_at(bytes, 4)? as usize;
    let flags = u32_at(bytes, 12)?;
    if flags & !REQUEST != 0 || flags & REQUEST_FULL_PATH == 0 {
        return Err(MalformedReply);
    }
    let items = bytes
        .get(HEADER_LEN..)
        .and_then(|rest| rest.get(..count.checked_mul(ITEM_LEN)?))
        .ok_or(MalformedReply)?;
    let hits = items
        .as_chunks::<ITEM_LEN>()
        .0
        .iter()
        .map(|item| {
            let is_dir = u32_at(item, 0)? & ITEM_IS_FOLDER != 0;
            decode_item(bytes, u32_at(item, 4)? as usize, flags, is_dir)
        })
        .collect::<Result<_, _>>()?;
    Ok(Reply { total, hits })
}

fn decode_item(
    bytes: &[u8],
    offset: usize,
    flags: u32,
    is_dir: bool,
) -> Result<SearchHit, MalformedReply> {
    let len = u32_at(bytes, offset)? as usize;
    let start = offset + 4;
    let end = len
        .checked_mul(2)
        .and_then(|len| start.checked_add(len))
        .ok_or(MalformedReply)?;
    let units: Vec<u16> = bytes
        .get(start..end)
        .ok_or(MalformedReply)?
        .as_chunks::<2>()
        .0
        .iter()
        .map(|pair| u16::from_le_bytes(*pair))
        .collect();
    let mut next = end + 2;
    let mut field = |flag| {
        if flags & flag == 0 {
            return Ok(None);
        }
        let value = u64_at(bytes, next)?;
        next += 8;
        // Everything reports unknown values as all ones.
        Ok((value != u64::MAX).then_some(value))
    };
    let size = field(REQUEST_SIZE)?;
    let modified = field(REQUEST_MODIFIED)?;
    Ok(SearchHit {
        path: path_from_units(&units)?,
        is_dir,
        size: size.filter(|_| !is_dir),
        modified: modified
            .and_then(|ticks| u64::try_from(unix_from_filetime(ticks)).ok())
            .map(|seconds| UNIX_EPOCH + Duration::from_secs(seconds)),
    })
}

fn path_from_units(units: &[u16]) -> Result<PathBuf, MalformedReply> {
    let mut name = Vec::with_capacity(units.len());
    wtf8::encode_wide(units, &mut name);
    wtf8::to_path(&name).map_err(|_| MalformedReply)
}

fn u32_at(bytes: &[u8], offset: usize) -> Result<u32, MalformedReply> {
    bytes
        .get(offset..)
        .and_then(|rest| rest.first_chunk())
        .map(|chunk| u32::from_le_bytes(*chunk))
        .ok_or(MalformedReply)
}

fn u64_at(bytes: &[u8], offset: usize) -> Result<u64, MalformedReply> {
    bytes
        .get(offset..)
        .and_then(|rest| rest.first_chunk())
        .map(|chunk| u64::from_le_bytes(*chunk))
        .ok_or(MalformedReply)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use winfinite_core::time::filetime_from_unix;

    fn reply(items: &[(&str, bool, u64, u64)]) -> Vec<u8> {
        let mut bytes: Vec<u8> = [9, items.len() as u32, 0, REQUEST, 14]
            .iter()
            .flat_map(|value: &u32| value.to_le_bytes())
            .collect();
        let mut offset = HEADER_LEN + items.len() * ITEM_LEN;
        let mut data = Vec::new();
        for &(path, is_dir, size, modified) in items {
            bytes.extend(u32::from(is_dir).to_le_bytes());
            bytes.extend((offset as u32).to_le_bytes());
            let start = data.len();
            data.extend((path.encode_utf16().count() as u32).to_le_bytes());
            data.extend(path.encode_utf16().chain([0]).flat_map(u16::to_le_bytes));
            data.extend(size.to_le_bytes());
            data.extend(modified.to_le_bytes());
            offset += data.len() - start;
        }
        bytes.extend(data);
        bytes
    }

    #[test]
    fn encodes_the_documented_layout() {
        let bytes = encode_query(0x1234, 7, "ab", Sort::Name, 50);
        assert_eq!(bytes.len(), 28 + 6);
        assert_eq!(u32_at(&bytes, 0), Ok(0x1234));
        assert_eq!(u32_at(&bytes, 4), Ok(7));
        assert_eq!(u32_at(&bytes, 16), Ok(50));
        assert_eq!(u32_at(&bytes, 24), Ok(1));
        assert_eq!(&bytes[28..], b"a\0b\0\0\0");
    }

    #[test]
    fn decodes_items() {
        let time = filetime_from_unix(1_700_000_000);
        let decoded = decode_reply(&reply(&[
            (r"C:\桜.txt", false, 12, time),
            (r"C:\dir", true, 99, u64::MAX),
        ]))
        .unwrap();
        assert_eq!(decoded.total, 9);
        assert_eq!(
            decoded.hits,
            [
                SearchHit {
                    path: PathBuf::from(r"C:\桜.txt"),
                    is_dir: false,
                    size: Some(12),
                    modified: Some(UNIX_EPOCH + Duration::from_secs(1_700_000_000)),
                },
                SearchHit {
                    path: PathBuf::from(r"C:\dir"),
                    is_dir: true,
                    size: None,
                    modified: None,
                },
            ]
        );
    }

    #[test]
    fn truncated_replies_are_rejected() {
        let bytes = reply(&[("C:\\a", false, 1, 1)]);
        for len in 0..bytes.len() {
            assert_eq!(decode_reply(&bytes[..len]), Err(MalformedReply), "{len}");
        }
    }

    proptest! {
        #[test]
        fn arbitrary_replies_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..200)) {
            let _ = decode_reply(&bytes);
        }
    }
}
