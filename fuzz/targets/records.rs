#![no_main]
use libfuzzer_sys::fuzz_target;
use winfinite_ntfs::listing::{self, Layout};
use winfinite_ntfs::{record, usn};

const RECORD: usize = 1024;

fuzz_target!(|bytes: &[u8]| {
    if let Some((_, records)) = usn::parse_buffer(bytes) {
        for record in records {
            record.into_file_record();
        }
    }
    listing::entries(bytes, Layout::WithIds).for_each(drop);
    listing::entries(bytes, Layout::WithoutIds).for_each(drop);
    if let Some(parsed) = record::parse(7, bytes) {
        parsed.metadata();
        parsed.to_file_record();
    }
    // A signature and valid fixups let the rest of the record through.
    let mut stored = [0; RECORD];
    let len = bytes.len().min(RECORD);
    stored[..len].copy_from_slice(&bytes[..len]);
    stored[..8].copy_from_slice(b"FILE\x30\0\x03\0");
    stored[22] |= 1;
    let stamp = [stored[48], stored[49]];
    stored[510..512].copy_from_slice(&stamp);
    stored[1022..].copy_from_slice(&stamp);
    if let Some(parsed) = record::parse_on_disk(7, &mut stored) {
        parsed.metadata();
        parsed.to_file_record();
    }
});
