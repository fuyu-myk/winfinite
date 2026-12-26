use jiff::Zoned;
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};
use winfinite_core::query::{Filter, Term};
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
    catalog.insert(Arc::new(Volume::new("C:\\", index)));
    catalog
}

/// Lets a user list everything except the folders of others.
struct Only {
    user: &'static str,
    asked: Vec<PathBuf>,
}

impl Only {
    fn new(user: &'static str) -> Only {
        Only {
            user,
            asked: Vec::new(),
        }
    }
}

impl Visibility for Only {
    fn may_list(&mut self, folder: &FolderRef<'_>) -> bool {
        self.asked.push(folder.path.to_owned());
        let path = folder.path.to_str().unwrap();
        !["alice", "bob"].iter().any(|owner| path.ends_with(owner)) || path.ends_with(self.user)
    }
}

fn search_as(catalog: &Catalog, view: &mut Only, text: &str, limit: usize) -> (Vec<String>, bool) {
    let cancel = CancelToken::new();
    let limits = SearchLimits {
        cancel: &cancel,
        deadline: None,
    };
    let response = catalog
        .search_visible(&request(text, limit), limits, view)
        .unwrap();
    let paths = response
        .hits
        .iter()
        .map(|hit| hit.path.to_str().unwrap().to_owned())
        .collect();
    (paths, response.truncated)
}

/// Takes longer than the search may for everything but the first folder.
struct Slow {
    deadline: Instant,
    asked: usize,
}

impl Visibility for Slow {
    fn may_list(&mut self, _: &FolderRef<'_>) -> bool {
        self.asked += 1;
        if self.asked > 1 {
            thread::sleep(self.deadline.saturating_duration_since(Instant::now()));
        }
        true
    }
}

#[test]
fn running_out_of_time_keeps_what_was_found() {
    let mut index = Index::new(ROOT);
    let folder = file(30, ROOT, "folder", true);
    for item in [
        &folder,
        &file(31, ROOT, "note", false),
        &file(32, folder.id, "my other notebook", false),
        &file(33, folder.id, "my third notebook", false),
    ] {
        index.upsert(item).unwrap();
    }
    let catalog = Catalog::new();
    catalog.insert(Arc::new(Volume::new("C:\\", index)));
    let cancel = CancelToken::new();
    let search = |text: &str, wait: Duration| {
        let deadline = Instant::now() + wait;
        let limits = SearchLimits {
            cancel: &cancel,
            deadline: Some(deadline),
        };
        let mut view = Slow { deadline, asked: 0 };
        catalog.search_visible(&request(text, 10), limits, &mut view)
    };
    let response = search("note", Duration::from_secs(1)).unwrap();
    assert!(response.truncated);
    assert_eq!(response.hits[0].path, PathBuf::from("C:\\note"));
    assert!(response.hits.len() < 3);
    let nothing = search("note", Duration::ZERO);
    assert!(matches!(nothing, Err(BackendError::TimedOut)));
}

/// Adds a better match while the first page is checked.
struct Growing<'a>(&'a Volume, bool);

impl Visibility for Growing<'_> {
    fn may_list(&mut self, folder: &FolderRef<'_>) -> bool {
        let Growing(volume, has_grown) = self;
        if !std::mem::replace(has_grown, true) {
            let better = file(9000, ROOT, "secret", false);
            volume.apply(vec![Change::Upsert(better)]).unwrap();
        }
        !folder.path.to_str().unwrap().ends_with("alice")
    }
}

#[test]
fn files_that_appear_during_a_search_are_not_listed_twice() {
    let mut index = Index::new(ROOT);
    let alice = file(30, ROOT, "alice", true);
    index.upsert(&alice).unwrap();
    index.upsert(&file(31, ROOT, "secret a", false)).unwrap();
    for i in 0..600 {
        let name = format!("secret {i:03}");
        index
            .upsert(&file(100 + i, alice.id, &name, false))
            .unwrap();
    }
    index.upsert(&file(32, ROOT, "secret z", false)).unwrap();
    let volume = Arc::new(Volume::new("C:\\", index));
    let catalog = Catalog::new();
    catalog.insert(Arc::clone(&volume));
    let cancel = CancelToken::new();
    let limits = SearchLimits {
        cancel: &cancel,
        deadline: None,
    };
    let mut view = Growing(&volume, false);
    let found = catalog.search_visible(&request("secret", 10), limits, &mut view);
    let hits = found.unwrap().hits;
    let mut paths: Vec<_> = hits.iter().map(|hit| hit.path.to_str().unwrap()).collect();
    paths.sort_unstable();
    assert_eq!(paths, ["C:\\secret", "C:\\secret a", "C:\\secret z"]);
}

#[test]
fn paths_that_no_system_could_open_are_left_out() {
    let mut index = Index::new(ROOT);
    let name = "x".repeat(255);
    let mut parent = ROOT;
    for record in 30..200 {
        let folder = file(record, parent, &name, true);
        index.upsert(&folder).unwrap();
        parent = folder.id;
    }
    let longest = index.paths(b'\\').map(|path| path.len()).max();
    assert_eq!(longest, Some(128 * 256 - 1));
}

#[test]
fn files_too_deep_to_open_do_not_hold_up_a_search() {
    for (folders, name) in [(140, "x".repeat(255)), (1500, "x".to_owned())] {
        let mut index = Index::new(ROOT);
        index.upsert(&file(20, ROOT, "note", false)).unwrap();
        let mut parent = ROOT;
        for record in 30..30 + folders {
            let folder = file(record, parent, &name, true);
            index.upsert(&folder).unwrap();
            parent = folder.id;
        }
        for record in 0..5000 {
            let hidden = file(2000 + record, parent, "note", false);
            index.upsert(&hidden).unwrap();
        }
        let catalog = Catalog::new();
        catalog.insert(Arc::new(Volume::new("C:\\", index)));
        let cancel = CancelToken::new();
        let limits = SearchLimits {
            cancel: &cancel,
            deadline: Some(Instant::now() + Duration::from_secs(1)),
        };
        let mut view = Only::new("nobody");
        let found = catalog.search_visible(&request("note", 10), limits, &mut view);
        let found = found.unwrap();
        assert_eq!((found.hits.len(), found.truncated), (1, false));
    }
}

#[test]
fn folders_inside_each_other_are_left_out() {
    let mut index = Index::new(ROOT);
    let id = |record| FileId {
        record,
        sequence: 1,
    };
    for record in 30..40 {
        let parent = id(if record == 30 { 39 } else { record - 1 });
        index.upsert(&file(record, parent, "note", true)).unwrap();
    }
    assert_eq!(index.paths(b'\\').count(), 0);
    let catalog = Catalog::new();
    catalog.insert(Arc::new(Volume::new("C:\\", index)));
    let mut view = Only::new("nobody");
    assert_eq!(search_as(&catalog, &mut view, "note", 10).0, [""; 0]);
}

#[test]
fn hidden_results_leave_no_trace() {
    let catalog = two_users();
    let search = |user, limit| search_as(&catalog, &mut Only::new(user), "secret", limit);
    let (paths, truncated) = search("bob", 50);
    assert_eq!(paths.len(), 10);
    assert!(paths.iter().all(|path| path.starts_with("C:\\bob\\")));
    assert!(!truncated);
    assert!(search("bob", 5).1);
    assert_eq!(search("nobody", 50), (Vec::new(), false));
}

#[test]
fn likely_private_folders_are_checked_before_searching() {
    let mut index = Index::new(ROOT);
    let users = file(30, ROOT, "Users", true);
    let alice = file(31, users.id, "alice", true);
    let work = file(32, ROOT, "work", true);
    let bob = file(33, work.id, "bob", true);
    for folder in [&users, &alice, &work, &bob] {
        index.upsert(folder).unwrap();
    }
    index
        .upsert(&file(40, bob.id, "secret.txt", false))
        .unwrap();
    let volume = Arc::new(Volume::new("C:\\", index));
    let catalog = Catalog::new();
    catalog.insert(Arc::clone(&volume));
    let asked = |text: &str| {
        let mut view = Only::new("nobody");
        assert_eq!(search_as(&catalog, &mut view, text, 10).0, [""; 0]);
        let paths = view.asked.iter().map(|path| path.to_str().unwrap());
        paths.map(str::to_owned).collect::<Vec<_>>()
    };
    let always = ["C:\\", "C:\\Users", "C:\\Users\\alice"];
    assert_eq!(asked("matches nothing"), always);
    let named = [&always[..], &["C:\\work", "C:\\work\\bob"]].concat();
    assert_eq!(asked(r"in:C:\work\bob nothing"), named);
    assert_eq!(asked(r"in:C:\work\bob secret"), named);

    let carol = file(34, users.id, "carol", true);
    volume.apply(vec![Change::Upsert(carol)]).unwrap();
    assert!(asked("matches nothing").contains(&"C:\\Users\\carol".to_owned()));
}

#[test]
fn hidden_matches_do_not_change_how_the_rest_is_searched() {
    let with_owner = |owner: &str| {
        let mut index = Index::new(ROOT);
        let folder = file(30, ROOT, owner, true);
        index.upsert(&folder).unwrap();
        for i in 0..20 {
            let name = format!("report {i}.txt");
            index
                .upsert(&file(100 + i, folder.id, &name, false))
                .unwrap();
        }
        index
            .upsert(&file(200, ROOT, "r-e-p-o-r-t.txt", false))
            .unwrap();
        let catalog = Catalog::new();
        catalog.insert(Arc::new(Volume::new("C:\\", index)));
        search_as(&catalog, &mut Only::new("bob"), "report", 10).0
    };
    assert_eq!(with_owner("alice"), ["C:\\r-e-p-o-r-t.txt"]);
    assert_eq!(with_owner("bob").len(), 10);
}

#[test]
fn a_readable_folder_inside_a_hidden_one_stays_hidden() {
    let mut index = Index::new(ROOT);
    let alice = file(30, ROOT, "alice", true);
    let open = file(31, alice.id, "open", true);
    index.upsert(&alice).unwrap();
    index.upsert(&open).unwrap();
    index.upsert(&file(32, open.id, "secret", false)).unwrap();
    let catalog = Catalog::new();
    catalog.insert(Arc::new(Volume::new("C:\\", index)));
    let mut view = Only::new("bob");
    assert_eq!(search_as(&catalog, &mut view, "secret", 5).0, [""; 0]);
    assert_eq!(
        view.asked,
        [PathBuf::from("C:\\"), PathBuf::from("C:\\alice")]
    );
}

#[test]
fn each_folder_is_asked_about_once() {
    let catalog = two_users();
    let mut view = Only::new("bob");
    search_as(&catalog, &mut view, "secret", 50);
    let asked = view.asked.len();
    view.asked.sort();
    view.asked.dedup();
    assert_eq!((asked, view.asked.len()), (3, 3));
}

#[test]
fn a_hidden_root_hides_the_drive() {
    struct Nothing;
    impl Visibility for Nothing {
        fn may_list(&mut self, _: &FolderRef<'_>) -> bool {
            false
        }
    }
    let cancel = CancelToken::new();
    let limits = SearchLimits {
        cancel: &cancel,
        deadline: None,
    };
    let response = two_users()
        .search_visible(&request("secret", 5), limits, &mut Nothing)
        .unwrap();
    assert!(response.hits.is_empty() && !response.truncated);
}

#[test]
fn too_many_folder_filters_are_refused() {
    let folders = |count| vec!["in:C:\\alice"; count].join(" ");
    let catalog = two_users();
    let search = |count| catalog.search(&request(&folders(count), 5), &CancelToken::new());
    assert!(search(3).is_ok());
    let mut greedy = request("in:C:\\alice", 5);
    for node in &mut greedy.query.nodes {
        if let Term::Filter(Filter::In(scopes)) = &mut node.term {
            *scopes = vec![scopes[0].clone(); 33];
        }
    }
    let refused = catalog.search(&greedy, &CancelToken::new());
    assert!(matches!(refused, Err(BackendError::Failed(_))));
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
fn expired_deadline_and_cancellation_stop_a_search() {
    let catalog = Catalog::new();
    let index = synthetic::generate(50_000, 1);
    catalog.insert(Arc::new(Volume::new("C:\\", index)));
    let cancel = CancelToken::new();
    let limits = SearchLimits {
        cancel: &cancel,
        deadline: Some(Instant::now()),
    };
    let run = |limits| catalog.search_visible(&request("a", 5), limits, &mut Only::new(""));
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
    let volume = Volume::new("C:\\", synthetic::generate(60_000, 2));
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
