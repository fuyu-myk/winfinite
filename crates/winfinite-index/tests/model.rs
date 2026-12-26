use jiff::Zoned;
use proptest::prelude::*;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};
use winfinite_core::mock::MockBackend;
use winfinite_core::{
    CancelToken, KnownFolder, ParseContext, SearchBackend, SearchHit, SearchRequest,
    SearchResponse, Sort, parse,
};
use winfinite_index::synthetic::ROOT;
use winfinite_index::{Catalog, Change, FileId, FileRecord, Index, Metadata, Volume};

#[derive(Debug, Clone)]
enum Step {
    Create {
        parent: usize,
        name: usize,
        is_dir: bool,
    },
    Rename {
        target: usize,
        name: usize,
    },
    Move {
        target: usize,
        parent: usize,
    },
    Delete {
        target: usize,
    },
    Touch {
        target: usize,
        size: u32,
    },
    Compact,
}

fn step() -> impl Strategy<Value = Step> {
    let pick = any::<usize>;
    prop_oneof![
        5 => (pick(), pick(), any::<bool>())
            .prop_map(|(parent, name, is_dir)| Step::Create { parent, name, is_dir }),
        2 => (pick(), pick()).prop_map(|(target, name)| Step::Rename { target, name }),
        2 => (pick(), pick()).prop_map(|(target, parent)| Step::Move { target, parent }),
        2 => pick().prop_map(|target| Step::Delete { target }),
        1 => (pick(), any::<u32>()).prop_map(|(target, size)| Step::Touch { target, size }),
        1 => Just(Step::Compact),
    ]
}

const NAMES: [&str; 18] = [
    "report.pdf",
    "Report.PDF",
    "annual report",
    "report",
    "target",
    "node_modules",
    "Windows",
    "a",
    "ab.rs",
    "サクラ.txt",
    "ｻｸﾗ",
    "さくら.md",
    "x.tar.gz",
    ".gitignore",
    "installer.exe",
    "Annual Report 2026.docx",
    "reprt",
    "r e p o r t",
];

const QUERIES: [&str; 23] = [
    "report",
    "report annual",
    "\"annual report\"",
    "rep -annual",
    "a",
    "rprt",
    "サクラ",
    "さくら",
    "ext:pdf",
    "-ext:pdf",
    "kind:folder",
    "kind:document,folder rep",
    "in:V:\\report",
    "in:V:\\target\\report rep",
    "-in:V:\\target rep",
    "in:V:\\",
    "in:W:\\ a",
    "size:>1mb",
    "-size:>1mb report",
    "size:<1gb kind:document",
    "ext:gz",
    "kana さくら",
    "in:v:\\report in:V:\\report\\a",
];

#[derive(Debug, Clone)]
struct ModelFile {
    sequence: u16,
    parent: u32,
    name: String,
    is_dir: bool,
    metadata: Metadata,
}

#[derive(Default)]
struct Model {
    files: BTreeMap<u32, ModelFile>,
    sequences: BTreeMap<u32, u16>,
    clock: u32,
}

impl Model {
    fn pick(&self, choice: usize) -> Option<u32> {
        let count = self.files.len();
        (count > 0).then(|| *self.files.keys().nth(choice % count).unwrap())
    }

    fn pick_folder(&self, choice: usize) -> u32 {
        let folders: Vec<u32> = std::iter::once(ROOT.record)
            .chain(
                self.files
                    .iter()
                    .filter(|(_, f)| f.is_dir)
                    .map(|(&id, _)| id),
            )
            .collect();
        folders[choice % folders.len()]
    }

    fn id(&self, record: u32) -> FileId {
        match self.files.get(&record) {
            Some(file) => FileId {
                record,
                sequence: file.sequence,
            },
            None => ROOT,
        }
    }

    fn upsert(&self, record: u32, metadata: Option<Metadata>) -> Change {
        let file = &self.files[&record];
        Change::Upsert(FileRecord {
            id: self.id(record),
            parent: self.id(file.parent),
            name: file.name.clone().into_bytes(),
            is_dir: file.is_dir,
            metadata,
        })
    }

    fn is_below(&self, mut record: u32, ancestor: u32) -> bool {
        while record != ROOT.record {
            if record == ancestor {
                return true;
            }
            record = self.files[&record].parent;
        }
        false
    }

    fn apply(&mut self, step: &Step) -> Vec<Change> {
        self.clock += 1;
        match *step {
            Step::Create {
                parent,
                name,
                is_dir,
            } => {
                let parent = self.pick_folder(parent);
                let name = NAMES[name % NAMES.len()];
                if self.is_taken(parent, name) {
                    return Vec::new();
                }
                let record = (24..).find(|r| !self.files.contains_key(r)).unwrap();
                let sequence = self.sequences.entry(record).or_insert(0);
                *sequence += 1;
                let metadata = Metadata {
                    size: if is_dir {
                        0
                    } else {
                        u64::from(self.clock) * 100_000
                    },
                    modified: self.clock,
                };
                let file = ModelFile {
                    sequence: *sequence,
                    parent,
                    name: name.to_owned(),
                    is_dir,
                    metadata,
                };
                self.files.insert(record, file);
                vec![self.upsert(record, Some(metadata))]
            }
            Step::Rename { target, name } => {
                let name = NAMES[name % NAMES.len()];
                match self.pick(target) {
                    Some(record) if !self.is_taken(self.files[&record].parent, name) => {
                        self.change(record, |file| file.name = name.to_owned())
                    }
                    _ => Vec::new(),
                }
            }
            Step::Move { target, parent } => {
                let parent = self.pick_folder(parent);
                match self.pick(target) {
                    Some(record)
                        if !self.is_below(parent, record)
                            && !self.is_taken(parent, &self.files[&record].name) =>
                    {
                        self.change(record, |file| file.parent = parent)
                    }
                    _ => Vec::new(),
                }
            }
            Step::Delete { target } => {
                let Some(root) = self.pick(target) else {
                    return Vec::new();
                };
                let mut doomed: Vec<u32> = self
                    .files
                    .keys()
                    .copied()
                    .filter(|&record| self.is_below(record, root))
                    .collect();
                doomed.sort_by_key(|&record| std::cmp::Reverse(self.depth(record)));
                let changes = doomed.iter().map(|&r| Change::Remove(self.id(r))).collect();
                doomed.iter().for_each(|r| drop(self.files.remove(r)));
                changes
            }
            Step::Touch { target, size } => {
                let modified = self.clock;
                let Some(record) = self.pick(target).filter(|r| !self.files[r].is_dir) else {
                    return Vec::new();
                };
                let metadata = Metadata {
                    size: u64::from(size),
                    modified,
                };
                self.files.get_mut(&record).unwrap().metadata = metadata;
                vec![Change::SetMetadata(self.id(record), metadata)]
            }
            Step::Compact => Vec::new(),
        }
    }

    fn change(&mut self, record: u32, edit: impl FnOnce(&mut ModelFile)) -> Vec<Change> {
        edit(self.files.get_mut(&record).unwrap());
        vec![self.upsert(record, None)]
    }

    /// Windows folders can't hold two names that differ only in case.
    fn is_taken(&self, parent: u32, name: &str) -> bool {
        self.files
            .values()
            .any(|file| file.parent == parent && file.name.eq_ignore_ascii_case(name))
    }

    fn depth(&self, record: u32) -> usize {
        self.path(record).matches('\\').count()
    }

    fn path(&self, record: u32) -> String {
        let file = &self.files[&record];
        if file.parent == ROOT.record {
            format!("V:\\{}", file.name)
        } else {
            format!("{}\\{}", self.path(file.parent), file.name)
        }
    }

    fn hits(&self) -> Vec<SearchHit> {
        self.files
            .iter()
            .map(|(&record, file)| SearchHit {
                path: PathBuf::from(self.path(record)),
                is_dir: file.is_dir,
                size: (!file.is_dir).then_some(file.metadata.size),
                modified: Some(UNIX_EPOCH + Duration::from_secs(file.metadata.modified.into())),
            })
            .collect()
    }
}

fn search(backend: &dyn SearchBackend, source: &str, sort: Sort, limit: usize) -> SearchResponse {
    let (source, fold_kana) = match source.strip_prefix("kana ") {
        Some(rest) => (rest, true),
        None => (source, false),
    };
    let context = ParseContext {
        now: &Zoned::now(),
        folders: &|_: KnownFolder| None,
        fold_kana,
    };
    let request = SearchRequest {
        generation: 1,
        query: parse(source, &context).query,
        sort,
        limit,
    };
    backend.search(&request, &CancelToken::new()).unwrap()
}

/// Entries that tie on every sort key may be cut off in either order, so compare names only.
fn first_names(backend: &dyn SearchBackend, source: &str, sort: Sort) -> (Vec<String>, bool) {
    let response = search(backend, source, sort, 12);
    let name = |hit: &SearchHit| {
        let path = hit.path.to_str().unwrap().to_lowercase();
        path.rsplit('\\').next().unwrap().to_owned()
    };
    (response.hits.iter().map(name).collect(), response.truncated)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(400))]

    #[test]
    fn index_matches_the_reference_model(steps in proptest::collection::vec(step(), 1..120)) {
        let mut model = Model::default();
        let mut index = Index::new(ROOT);
        for step in &steps {
            for change in model.apply(step) {
                index.apply(change).unwrap();
            }
            if matches!(step, Step::Compact) {
                index = index.compacted().unwrap();
            }
        }
        let expected: BTreeSet<String> = model.files.keys().map(|&r| model.path(r)).collect();
        let actual: BTreeSet<String> = index
            .paths(b'\\')
            .map(|path| format!("V:\\{}", String::from_utf8(path).unwrap()))
            .collect();
        prop_assert_eq!(actual, expected);
        prop_assert_eq!(index.len(), model.files.len());

        let reference = MockBackend::new(model.hits());
        let catalog = Catalog::new();
        catalog.insert(Arc::new(Volume::new("V:\\", index, true)));
        for source in QUERIES {
            for sort in Sort::ALL {
                prop_assert_eq!(
                    search(&catalog, source, sort, 500),
                    search(&reference, source, sort, 500),
                    "{} by {:?}", source, sort
                );
                prop_assert_eq!(
                    first_names(&catalog, source, sort),
                    first_names(&reference, source, sort),
                    "first of {} by {:?}", source, sort
                );
            }
        }
    }
}
