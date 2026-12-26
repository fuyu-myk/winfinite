#![no_main]
use libfuzzer_sys::fuzz_target;
use std::sync::LazyLock;
use winfinite_core::{CancelToken, SearchBackend, SearchRequest, Sort};
use winfinite_index::synthetic;
use winfinite_index::{Catalog, JournalPosition, Snapshot, Volume};

const CHECKSUM: usize = 4;

static VALID: LazyLock<Vec<u8>> = LazyLock::new(|| {
    let path = std::env::temp_dir().join(format!("winfinite-fuzz-{}", std::process::id()));
    let position = JournalPosition {
        volume_serial: 1,
        journal_id: 2,
        next_usn: 3,
    };
    Snapshot::save(&synthetic::generate(20, 1), position, &path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    bytes
});

// Every four bytes of input replace two bytes of a valid snapshot. The checksum is made to match,
// so that only the other checks stand in the way.
fuzz_target!(|patches: &[u8]| {
    let mut bytes = VALID.clone();
    let body = bytes.len() - CHECKSUM;
    for patch in patches.chunks_exact(4) {
        let place = usize::from(u16::from_le_bytes([patch[0], patch[1]])) % (body - 1);
        bytes[place..place + 2].copy_from_slice(&patch[2..]);
    }
    let checksum = crc32fast::hash(&bytes[..body]);
    bytes[body..].copy_from_slice(&checksum.to_le_bytes());
    if let Ok(snapshot) = Snapshot::read(bytes.as_slice(), bytes.len() as u64) {
        let catalog = Catalog::new();
        catalog.insert(Volume::new(r"C:\", snapshot.index).into());
        let request = SearchRequest {
            generation: 1,
            query: Default::default(),
            sort: Sort::default(),
            limit: 50,
        };
        catalog.search(&request, &CancelToken::new()).unwrap();
    }
});
