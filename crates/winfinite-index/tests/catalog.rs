use jiff::Zoned;
use std::sync::Arc;
use std::time::Instant;
use winfinite_core::{
    BackendError, BackendStatus, CancelToken, KnownFolder, ParseContext, SearchBackend,
    SearchRequest, Sort, parse,
};
use winfinite_index::synthetic::ROOT;
use winfinite_index::{
    Catalog, Change, FileId, FileRecord, FolderRef, Index, Metadata, SearchLimits, Visibility,
    Volume, synthetic,
};

fn request(source: &str, limit: usize) -> SearchRequest {
    let context = ParseContext {
        now: &Zoned::now(),
        folders: &|_: KnownFolder| None,
        fold_kana: false,
    };
    SearchRequest {
        generation: 3,
        query: parse(source, &context).query,
        sort: Sort::Relevance,
        limit,
    }
}

fn file(record: u32, parent: FileId, name: &str, is_dir: bool) -> FileRecord {
    FileRecord {
        id: FileId {
            record,
            sequence: 1,
        },
        parent,
        name: name.as_bytes().to_vec(),
        is_dir,
        metadata: None,
    }
}

fn two_users() -> Catalog {
    let mut index = Index::new(ROOT);
    let alice = file(30, ROOT, "alice", true);
    let bob = file(31, ROOT, "bob", true);
    index.upsert(&alice).unwrap();
    index.upsert(&bob).unwrap();
    for i in 0..3000 {
        let owner = if i < 2990 { alice.id } else { bob.id };
        index
            .upsert(&file(100 + i, owner, &format!("secret {i:04}.txt"), false))
            .unwrap();
    }
    let catalog = Catalog::new();
    catalog.insert(Arc::new(Volume::new("C:\\", index, false)));
    catalog
}

struct Only(&'static str);

impl Visibility for Only {
    fn is_visible(&mut self, folder: &FolderRef<'_>) -> bool {
        folder.path.to_str().unwrap().ends_with(self.0)
    }
}

fn search_as(catalog: &Catalog, user: &'static str, limit: usize) -> (Vec<String>, bool) {
    let cancel = CancelToken::new();
    let limits = SearchLimits {
        cancel: &cancel,
        deadline: None,
    };
    let response = catalog
        .search_visible(&request("secret", limit), limits, &mut Only(user))
        .unwrap();
    let paths = response
        .hits
        .iter()
        .map(|hit| hit.path.to_str().unwrap().to_owned())
        .collect();
    (paths, response.truncated)
}

#[test]
fn hidden_results_leave_no_trace() {
    let catalog = two_users();
    let (paths, truncated) = search_as(&catalog, "bob", 50);
    assert_eq!(paths.len(), 10);
    assert!(paths.iter().all(|path| path.starts_with("C:\\bob\\")));
    assert!(!truncated);
    assert!(search_as(&catalog, "bob", 5).1);
    assert_eq!(search_as(&catalog, "nobody", 50), (Vec::new(), false));
}

#[test]
fn empty_catalog_reports_its_status() {
    let catalog = Catalog::new();
    let search = || catalog.search(&request("a", 5), &CancelToken::new());
    assert_eq!(
        search(),
        Err(BackendError::NotReady(BackendStatus::Starting))
    );
    catalog.set_status(BackendStatus::CatchingUp);
    assert_eq!(
        search(),
        Err(BackendError::NotReady(BackendStatus::CatchingUp))
    );
}

#[test]
fn metadata_gaps_are_reported_only_when_they_matter() {
    let catalog = two_users();
    let partial = |source| {
        catalog
            .search(&request(source, 5), &CancelToken::new())
            .unwrap()
            .partial_metadata
    };
    assert!(!partial("secret"));
    assert!(partial("secret size:>1kb"));
    catalog.volumes()[0].set_metadata_complete(true);
    assert!(!partial("secret size:>1kb"));
}

#[test]
fn expired_deadline_and_cancellation_stop_a_search() {
    let catalog = Catalog::new();
    let index = synthetic::generate(50_000, 1);
    catalog.insert(Arc::new(Volume::new("C:\\", index, true)));
    let cancel = CancelToken::new();
    let limits = SearchLimits {
        cancel: &cancel,
        deadline: Some(Instant::now()),
    };
    let run = |limits| catalog.search_visible(&request("a", 5), limits, &mut Only(""));
    assert_eq!(run(limits), Err(BackendError::TimedOut));
    cancel.cancel();
    assert_eq!(run(limits), Err(BackendError::Cancelled));
}

#[test]
fn stale_ids_do_not_touch_a_reused_record() {
    let mut index = Index::new(ROOT);
    let old = file(50, ROOT, "old.txt", false);
    let new = FileRecord {
        id: FileId {
            record: 50,
            sequence: 2,
        },
        ..file(50, ROOT, "new.txt", false)
    };
    index.upsert(&old).unwrap();
    index.upsert(&new).unwrap();
    index.remove(old.id);
    index.set_metadata(
        old.id,
        Metadata {
            size: 9,
            modified: 9,
        },
    );
    assert_eq!(index.file_records().collect::<Vec<_>>(), [new]);
}

#[test]
fn children_indexed_before_their_parent_get_full_paths() {
    let mut index = Index::new(ROOT);
    let folder = file(60, ROOT, "folder", true);
    index.upsert(&file(61, folder.id, "child", false)).unwrap();
    assert_eq!(index.paths(b'/').count(), 0);
    index.upsert(&folder).unwrap();
    assert!(index.paths(b'/').any(|path| path == b"folder/child"));
}

#[test]
fn compaction_runs_when_enough_entries_were_deleted() {
    let volume = Volume::new("C:\\", synthetic::generate(60_000, 2), true);
    let files: Vec<FileRecord> = volume.read().index.file_records().collect();
    let doomed = files.iter().filter(|file| !file.is_dir).take(30_000);
    let before = volume.read().index.heap_bytes();
    volume
        .apply(doomed.map(|file| Change::Remove(file.id)).collect())
        .unwrap();
    let state = volume.read();
    assert_eq!(state.index.len(), 30_000);
    assert!(state.index.heap_bytes() < before * 3 / 4);
}
