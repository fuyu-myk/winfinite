//! Deterministic fake volumes for tests and benchmarks.

use crate::index::{FileId, FileRecord, Index, Metadata};

const WORDS: [&str; 48] = [
    "report",
    "annual",
    "budget",
    "invoice",
    "photo",
    "holiday",
    "draft",
    "final",
    "index",
    "main",
    "config",
    "settings",
    "readme",
    "notes",
    "meeting",
    "project",
    "source",
    "build",
    "cache",
    "data",
    "backup",
    "archive",
    "music",
    "track",
    "session",
    "render",
    "texture",
    "module",
    "package",
    "service",
    "client",
    "server",
    "update",
    "install",
    "driver",
    "system",
    "library",
    "window",
    "shell",
    "test",
    "資料",
    "写真",
    "メモ",
    "サクラ",
    "über",
    "café",
    "résumé",
    "Ａ４",
];

const EXTENSIONS: [&str; 24] = [
    "dll", "js", "png", "txt", "json", "exe", "xml", "html", "jpg", "pdf", "md", "ts", "rs", "h",
    "cpp", "py", "log", "mp3", "docx", "zip", "wav", "svg", "ini", "mui",
];

pub const ROOT: FileId = FileId {
    record: 5,
    sequence: 5,
};

pub struct Random(u64);

impl Random {
    pub fn new(seed: u64) -> Random {
        Random(seed)
    }

    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    pub fn below(&mut self, limit: usize) -> usize {
        (self.next_u64() % limit.max(1) as u64) as usize
    }

    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len())]
    }
}

/// Builds an index of `count` entries, about one in ten of them folders.
pub fn generate(count: usize, seed: u64) -> Index {
    let mut index = Index::new(ROOT);
    let result = records(count, seed).try_for_each(|record| index.upsert(&record));
    debug_assert_eq!(result, Ok(()));
    index.shrink_to_fit();
    index
}

pub fn records(count: usize, seed: u64) -> impl Iterator<Item = FileRecord> {
    let mut random = Random::new(seed);
    let mut folders = vec![ROOT];
    (0..count).map(move |i| {
        let id = FileId {
            record: i as u32 + 24,
            sequence: 1,
        };
        let is_dir = random.below(10) == 0;
        let recent = folders.len().saturating_sub(200);
        let parent = if random.below(4) == 0 {
            random.pick(&folders)
        } else {
            folders[recent + random.below(folders.len() - recent)]
        };
        if is_dir {
            folders.push(id);
        }
        FileRecord {
            id,
            parent,
            name: name(&mut random, is_dir).into_bytes(),
            is_dir,
            metadata: Some(Metadata {
                size: if is_dir { 0 } else { 1 << random.below(34) },
                modified: 1_600_000_000 + random.below(200_000_000) as u32,
            }),
        }
    })
}

fn name(random: &mut Random, is_dir: bool) -> String {
    let mut name = capitalized(random);
    for _ in 0..random.below(3) {
        name.push(random.pick(&['_', ' ', '-']));
        name.push_str(&capitalized(random));
    }
    if random.below(3) > 0 {
        name.push_str(&format!("-{:x}", random.next_u64() & 0xFFFFF));
    }
    if is_dir {
        return if random.below(50) == 0 {
            "node_modules".to_owned()
        } else {
            name
        };
    }
    format!("{name}.{}", random.pick(&EXTENSIONS))
}

fn capitalized(random: &mut Random) -> String {
    let word = random.pick(&WORDS);
    if random.below(2) == 0 {
        return word.to_owned();
    }
    let mut chars = word.chars();
    chars
        .next()
        .into_iter()
        .flat_map(char::to_uppercase)
        .chain(chars)
        .collect()
}
