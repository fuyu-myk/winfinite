//! Decodes what Windows returns when it lists a folder.

use crate::bytes::{Bytes, utf16_to_wtf8};
use crate::file_id;
use crate::record::clamp_time;
use winfinite_core::time::unix_from_filetime;
use winfinite_index::{FileId, Metadata};

const IS_FOLDER: u32 = 0x10;

/// Which of the structures in `winbase.h` the entries have.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    /// `FILE_ID_BOTH_DIR_INFO`
    WithIds,
    /// `FILE_FULL_DIR_INFO`
    WithoutIds,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: Option<FileId>,
    /// WTF-8.
    pub name: Vec<u8>,
    pub is_dir: bool,
    pub metadata: Metadata,
}

/// The entries in one buffer without the folder itself and the one above. Stops at damage.
pub fn entries(buffer: &[u8], layout: Layout) -> impl Iterator<Item = Entry> {
    let mut rest = Some(buffer);
    std::iter::from_fn(move || {
        let current = rest?;
        rest = match current.u32_at(0)? as usize {
            0 => None,
            next => current.get(next..),
        };
        decode(current, layout).or_else(|| {
            rest = None;
            None
        })
    })
    .filter(|entry| entry.name != b"." && entry.name != b"..")
}

fn decode(bytes: &[u8], layout: Layout) -> Option<Entry> {
    let (id, name_at) = match layout {
        Layout::WithIds => (file_id(bytes.u64_at(96)?), 104),
        Layout::WithoutIds => (None, 68),
    };
    let is_dir = bytes.u32_at(56)? & IS_FOLDER != 0;
    let name_len = bytes.u32_at(60)? as usize;
    Some(Entry {
        id,
        name: utf16_to_wtf8(bytes.slice_at(name_at, name_len)?),
        is_dir,
        metadata: Metadata {
            size: if is_dir { 0 } else { bytes.u64_at(40)? },
            modified: clamp_time(unix_from_filetime(bytes.u64_at(24)?)),
        },
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use winfinite_core::time::filetime_from_unix;

    fn entry(layout: Layout, name: &str, is_dir: bool, reference: u64) -> Vec<u8> {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let name_at = if layout == Layout::WithIds { 104 } else { 68 };
        let mut bytes = vec![0; name_at];
        bytes[24..32].copy_from_slice(&filetime_from_unix(1_000).to_le_bytes());
        bytes[40..48].copy_from_slice(&77u64.to_le_bytes());
        bytes[56] = if is_dir { 0x10 } else { 0x20 };
        bytes[60..64].copy_from_slice(&(name.len() as u32).to_le_bytes());
        if layout == Layout::WithIds {
            bytes[96..104].copy_from_slice(&reference.to_le_bytes());
        }
        bytes.extend(name);
        bytes.resize(bytes.len().next_multiple_of(8), 0);
        bytes
    }

    fn joined(mut parts: Vec<Vec<u8>>) -> Vec<u8> {
        let last = parts.len() - 1;
        for part in &mut parts[..last] {
            let len = part.len() as u32;
            part[..4].copy_from_slice(&len.to_le_bytes());
        }
        parts.concat()
    }

    #[test]
    fn both_layouts_are_read() {
        for layout in [Layout::WithIds, Layout::WithoutIds] {
            let buffer = joined(vec![
                entry(layout, ".", true, 1),
                entry(layout, "..", true, 2),
                entry(layout, "サクラ", true, 3 << 48 | 40),
                entry(layout, "file.txt", false, 1 << 48 | 41),
            ]);
            let found: Vec<Entry> = entries(&buffer, layout).collect();
            let id = |record, sequence| {
                (layout == Layout::WithIds).then_some(FileId { record, sequence })
            };
            let expected = |id, name: &str, is_dir, size| Entry {
                id,
                name: name.into(),
                is_dir,
                metadata: Metadata {
                    size,
                    modified: 1_000,
                },
            };
            assert_eq!(
                found,
                [
                    expected(id(40, 3), "サクラ", true, 0),
                    expected(id(41, 1), "file.txt", false, 77),
                ]
            );
        }
    }

    #[test]
    fn damage_ends_the_list() {
        let layout = Layout::WithIds;
        let mut buffer = joined(vec![
            entry(layout, "good", false, 40),
            entry(layout, "bad", false, 41),
        ]);
        let second = buffer.len() / 2;
        buffer[second + 60..second + 64].fill(0xFF);
        assert_eq!(entries(&buffer, layout).count(), 1);
        buffer[..4].fill(0xFF);
        assert_eq!(entries(&buffer, layout).count(), 1);
        assert_eq!(entries(&[], layout).count(), 0);
    }
}
