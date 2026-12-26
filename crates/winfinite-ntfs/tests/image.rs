//! Reads a real NTFS image. `small.tsv` is the listing from the system that wrote it.

use flate2::read::GzDecoder;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::io::{self, Read};
use winfinite_core::CancelToken;
use winfinite_index::{FileRecord, Index};
use winfinite_ntfs::mft::{Mft, MftError, ReadAt};
use winfinite_ntfs::{ROOT, is_user_file};

const LISTING: &str = include_str!("fixtures/small.tsv");

struct Image(Vec<u8>);

impl ReadAt for Image {
    fn read_exact_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<()> {
        let start = usize::try_from(offset).map_err(io::Error::other)?;
        let bytes = start
            .checked_add(buffer.len())
            .and_then(|end| self.0.get(start..end))
            .ok_or(io::ErrorKind::UnexpectedEof)?;
        buffer.copy_from_slice(bytes);
        Ok(())
    }
}

fn image() -> Image {
    let mut bytes = Vec::new();
    GzDecoder::new(&include_bytes!("fixtures/small.img.gz")[..])
        .read_to_end(&mut bytes)
        .unwrap();
    Image(bytes)
}

struct Listed {
    kind: String,
    size: u64,
    modified: u32,
}

fn listing() -> BTreeMap<String, Listed> {
    LISTING
        .lines()
        .map(|line| {
            let fields: Vec<&str> = line.split('\t').collect();
            let listed = Listed {
                kind: fields[0].to_owned(),
                size: fields[1].parse().unwrap(),
                modified: fields[2].split('.').next().unwrap().parse().unwrap(),
            };
            (fields[4].to_owned(), listed)
        })
        .collect()
}

fn user_files(image: &Image) -> Vec<FileRecord> {
    let mft = Mft::open(image).unwrap();
    let mut files = mft.files(&CancelToken::new()).unwrap();
    files.retain(|file| is_user_file(file.id, file.parent));
    files
}

#[test]
fn finds_every_file_with_its_size_and_date() {
    let mut index = Index::new(ROOT);
    for file in user_files(&image()) {
        index.upsert(&file).unwrap();
    }
    let found: BTreeSet<String> = index
        .paths(b'/')
        .map(|path| String::from_utf8(path).unwrap())
        .collect();
    let listing = listing();
    // Each group of hard links is indexed under one of its names.
    let groups = [
        |path: &str| path == "Documents/readme.txt" || path == "Documents/hardlink.txt",
        |path: &str| path.starts_with("Links/"),
    ];
    for in_group in groups {
        assert_eq!(found.iter().filter(|path| in_group(path)).count(), 1);
    }
    let single = |path: &&String| !groups.iter().any(|in_group| in_group(path));
    let expected: BTreeSet<&String> = listing.keys().filter(single).collect();
    assert_eq!(
        found.iter().filter(single).collect::<BTreeSet<_>>(),
        expected
    );

    let mut checked = 0;
    for (path, file) in index.paths(b'/').zip(index.file_records()) {
        let listed = &listing[std::str::from_utf8(&path).unwrap()];
        let metadata = file.metadata.unwrap();
        assert_eq!(file.is_dir, listed.kind == "d");
        assert_eq!(metadata.modified, listed.modified);
        if listed.kind == "f" {
            assert_eq!(metadata.size, listed.size);
            checked += 1;
        }
    }
    assert!(checked > 400);
}

#[test]
fn image_covers_fragmented_files_and_unused_records() {
    let image = image();
    let mft = Mft::open(&image).unwrap();
    let mut extensions = 0;
    let mut used = 0;
    mft.for_each_batch(&CancelToken::new(), |records, _| {
        used += records.len() as u64;
        extensions += records.iter().filter(|r| r.base.is_some()).count();
    })
    .unwrap();
    assert!(used < mft.record_count());
    assert!(extensions > 0);
}

#[test]
fn single_records_match_the_bulk_scan() {
    let image = image();
    let mft = Mft::open(&image).unwrap();
    for file in &user_files(&image) {
        let read = |number| mft.read_record(number).unwrap();
        let record = mft.complete(read(file.id.record).unwrap(), read).unwrap();
        assert_eq!(record.to_file_record().unwrap(), *file);
    }
    assert!(mft.read_record(u32::MAX).unwrap().is_none());
}

#[test]
fn rejects_other_volumes_and_cancels() {
    assert!(matches!(
        Mft::open(&Image(vec![0; 8192])),
        Err(MftError::NotNtfs)
    ));
    let image = image();
    let cancel = CancelToken::new();
    cancel.cancel();
    let result = Mft::open(&image).unwrap().files(&cancel);
    assert!(matches!(result, Err(MftError::Cancelled)));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(24))]

    #[test]
    fn damaged_images_never_panic(
        damage in proptest::collection::vec((any::<proptest::sample::Index>(), any::<u8>()), 1..200),
    ) {
        let mut image = image();
        let mft_start = 16 * 1024;
        let span = 600 * 1024;
        for (at, value) in damage {
            image.0[mft_start + at.index(span)] = value;
        }
        if let Ok(mft) = Mft::open(&image) {
            let _ = mft.files(&CancelToken::new());
        }
    }
}
