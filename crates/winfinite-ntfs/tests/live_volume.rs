//! Needs administrator rights and a disposable NTFS volume named by `WINFINITE_TEST_VOLUME`, such
//! as `V:\`. Run with `cargo test -p winfinite-ntfs --test live_volume -- --ignored --nocapture`.
#![cfg(windows)]

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Instant;
use winfinite_core::CancelToken;
use winfinite_index::synthetic::Random;
use winfinite_index::{Index, Metadata, walk};
use winfinite_ntfs::tracker::Tracker;
use winfinite_ntfs::volume::Volume;

type Listing = BTreeMap<String, (bool, Option<Metadata>)>;

fn listing(index: &Index) -> Listing {
    index
        .entries(b'\\')
        .map(|(path, file)| {
            let path = String::from_utf8_lossy(&path).into_owned();
            (path, (file.is_dir, file.metadata.filter(|_| !file.is_dir)))
        })
        .filter(|(path, _)| !path.starts_with("System Volume Information"))
        .collect()
}

fn catch_up(index: &mut Index, tracker: &mut Tracker<Volume>) -> usize {
    let mut applied = 0;
    while let Some(changes) = tracker.poll().unwrap() {
        applied += changes.len();
        changes
            .into_iter()
            .for_each(|change| index.apply(change).unwrap());
    }
    applied
}

fn assert_matches_walk(index: &Index, root: &Path) {
    let walked = listing(&walk::walk(root, &CancelToken::new(), |_| {}).unwrap());
    let indexed = listing(index);
    let missing: Vec<_> = walked
        .keys()
        .filter(|p| !indexed.contains_key(*p))
        .collect();
    let extra: Vec<_> = indexed
        .keys()
        .filter(|p| !walked.contains_key(*p))
        .collect();
    let different: Vec<_> = walked
        .iter()
        .filter_map(|(path, facts)| Some((path, facts, indexed.get(path)?)))
        .filter(|(_, walked, indexed)| walked != indexed)
        .collect();
    println!(
        "walk {} entries, index {}, missing {}, extra {}, different {}",
        walked.len(),
        indexed.len(),
        missing.len(),
        extra.len(),
        different.len()
    );
    let sample = |list: &[&String]| {
        list.iter()
            .take(5)
            .map(|p| p.to_string())
            .collect::<Vec<_>>()
    };
    println!("missing {:?}\nextra {:?}", sample(&missing), sample(&extra));
    println!(
        "different {:?}",
        different.iter().take(5).collect::<Vec<_>>()
    );
    assert!(missing.is_empty() && extra.is_empty() && different.is_empty());
}

fn random_changes(folder: &Path, steps: usize, random: &mut Random) {
    let mut files: Vec<PathBuf> = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    for step in 0..steps {
        match random.below(10) {
            0..=3 => {
                let file = folders[random.below(folders.len())].join(format!("file {step}.txt"));
                fs::write(&file, vec![b'x'; random.below(9000)]).unwrap();
                files.push(file);
            }
            4 => {
                let made = folders[random.below(folders.len())].join(format!("フォルダ {step}"));
                fs::create_dir(&made).unwrap();
                folders.push(made);
            }
            5 | 6 if !files.is_empty() => {
                let at = random.below(files.len());
                let to = folders[random.below(folders.len())].join(format!("moved {step}.log"));
                fs::rename(&files[at], &to).unwrap();
                files[at] = to;
            }
            7 if !files.is_empty() => {
                let at = random.below(files.len());
                fs::write(&files[at], vec![b'y'; random.below(20_000)]).unwrap();
            }
            8 | 9 if !files.is_empty() => {
                fs::remove_file(files.swap_remove(random.below(files.len()))).unwrap();
            }
            _ => {}
        }
    }
    let renamed = folder.with_file_name(format!("renamed {}", random.next_u64()));
    fs::rename(folder, renamed).unwrap();
}

#[test]
#[ignore = "needs administrator rights and a disposable volume"]
fn index_matches_a_folder_walk_after_a_scan_and_random_changes() {
    let root = PathBuf::from(std::env::var("WINFINITE_TEST_VOLUME").expect("test volume"));
    let mut random = Random::new(11);
    let before = root.join("before scan");
    fs::create_dir_all(&before).unwrap();
    random_changes(&before, 2000, &mut random);

    let volume = Volume::open(root.to_str().unwrap()).unwrap();
    let cancel = CancelToken::new();
    let (mut index, mut tracker) = Tracker::scan(volume, &cancel, |_| {}).unwrap();
    catch_up(&mut index, &mut tracker);
    tracker
        .read_metadata(&cancel, |changes| {
            changes
                .into_iter()
                .for_each(|change| index.apply(change).unwrap());
            Ok(())
        })
        .unwrap();
    assert_matches_walk(&index, &root);

    let during = root.join("while running");
    fs::create_dir_all(&during).unwrap();
    for _ in 0..3 {
        random_changes(&during, 1500, &mut random);
        fs::create_dir_all(&during).unwrap();
        println!("applied {} changes", catch_up(&mut index, &mut tracker));
    }
    assert_matches_walk(&index, &root);

    let saved = tracker.position();
    drop(tracker);
    random_changes(&during, 1500, &mut random);
    let volume = Volume::open(root.to_str().unwrap()).unwrap();
    let mut tracker = Tracker::resume(volume, saved).unwrap();
    println!(
        "resumed with {} changes",
        catch_up(&mut index, &mut tracker)
    );
    assert_matches_walk(&index, &root);
}

/// Run each measurement on a fresh machine, because Windows caches the file table. Reads only.
#[test]
#[ignore = "needs administrator rights"]
fn measure_file_table() {
    let volume = Volume::open(r"C:\").unwrap();
    for state in ["cold", "warm"] {
        let start = Instant::now();
        let files = volume.mft().files(&CancelToken::new()).unwrap();
        let seconds = start.elapsed().as_secs_f64();
        println!(
            "{state} file table, names and metadata: {} files in {seconds:.1} s",
            files.len()
        );
    }
}

#[test]
#[ignore = "needs administrator rights"]
fn measure_enumeration() {
    let cancel = CancelToken::new();
    for state in ["cold", "warm"] {
        let volume = Volume::open(r"C:\").unwrap();
        let start = Instant::now();
        let (index, _) = Tracker::scan(volume, &cancel, |_| {}).unwrap();
        let seconds = start.elapsed().as_secs_f64();
        println!(
            "{state} journal enumeration, names only: {} files in {seconds:.1} s",
            index.len()
        );
        println!("index uses {:.1} MB", index.heap_bytes() as f64 / 1e6);
    }
}
