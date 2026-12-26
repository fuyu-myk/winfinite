use jiff::Zoned;
use std::path::PathBuf;
use std::time::SystemTime;
use winfinite_core::mock::MockBackend;
use winfinite_core::{
    BackendError, BackendStatus, CancelToken, KnownFolder, ParseContext, SearchBackend, SearchHit,
    SearchRequest, Sort, parse,
};

fn request(source: &str, sort: Sort, fold_kana: bool) -> SearchRequest {
    let folders = |folder: KnownFolder| {
        (folder == KnownFolder::Downloads).then(|| PathBuf::from(r"C:\Users\me\Downloads"))
    };
    let context = ParseContext {
        now: &Zoned::now(),
        folders: &folders,
        fold_kana,
    };
    SearchRequest {
        generation: 7,
        query: parse(source, &context).query,
        sort,
        limit: 50,
    }
}

fn names_with(source: &str, sort: Sort, fold_kana: bool) -> Vec<String> {
    let backend = MockBackend::sample(SystemTime::now());
    let response = backend
        .search(&request(source, sort, fold_kana), &CancelToken::new())
        .unwrap();
    assert_eq!(response.generation, 7);
    response
        .hits
        .iter()
        .map(|hit| {
            let path = hit.path.to_str().unwrap();
            path.rsplit('\\').next().unwrap().to_owned()
        })
        .collect()
}

fn names(source: &str) -> Vec<String> {
    names_with(source, Sort::Relevance, false)
}

#[test]
fn better_matches_rank_first_and_noisy_folders_last() {
    assert_eq!(
        names("report"),
        [
            "report.rs",
            "report draft.docx",
            "report.d",
            "Annual Report 2026.pdf",
            "Annual Report 2025.pdf",
        ]
    );
}

#[test]
fn terms_combine_in_any_order() {
    assert_eq!(names("report annual 2026"), ["Annual Report 2026.pdf"]);
    assert_eq!(names(r#""annual report" 2025"#), ["Annual Report 2025.pdf"]);
    assert!(names(r#""report annual""#).is_empty());
    assert_eq!(names("report -annual -draft ext:rs"), ["report.rs"]);
}

#[test]
fn filters_narrow_results() {
    assert_eq!(names("in:downloads kind:archive"), ["photos.zip"]);
    assert_eq!(names("size:>1gb"), ["holiday.mp4"]);
    assert_eq!(names("modified:yesterday"), ["report draft.docx"]);
    assert_eq!(names("kind:folder launcher"), ["launcher"]);
    assert_eq!(names(r"in:D:\Work\site ext:html"), ["index.html"]);
    assert_eq!(names("kind:image -ext:png"), ["サクラ.jpg"]);
}

#[test]
fn kana_folding_is_optional() {
    assert!(names("さくら").is_empty());
    assert_eq!(names_with("さくら", Sort::Relevance, true), ["サクラ.jpg"]);
    assert_eq!(names("ｻｸﾗ"), ["サクラ.jpg"]);
}

#[test]
fn fuzzy_matches_fill_in_when_letters_are_skipped() {
    assert_eq!(names("instllr"), ["installer.exe"]);
    assert_eq!(names("kysun"), ["kyoto sunrise.png"]);
    assert!(names("zqxj").is_empty());
}

#[test]
fn sorts() {
    let first = |sort| names_with("kind:document", sort, false).remove(0);
    assert_eq!(first(Sort::Size), "Annual Report 2026.pdf");
    assert_eq!(first(Sort::Name), "Annual Report 2025.pdf");
}

#[test]
fn files_that_tie_are_in_the_byte_order_of_their_paths() {
    let paths = ["/report.pdf/report", "/report/report"];
    let files = paths.map(|path| SearchHit {
        path: PathBuf::from(path),
        is_dir: false,
        size: None,
        modified: None,
    });
    let backend = MockBackend::new(files.into_iter().rev().collect());
    let request = request("report", Sort::Name, false);
    let response = backend.search(&request, &CancelToken::new()).unwrap();
    let found = response.hits.iter().map(|hit| hit.path.to_str().unwrap());
    assert!(found.eq(paths));
}

#[test]
fn cancelled_and_unready_searches_are_errors() {
    let backend = MockBackend::sample(SystemTime::now());
    let request = request("report", Sort::Relevance, false);
    let cancel = CancelToken::new();
    cancel.cancel();
    assert_eq!(
        backend.search(&request, &cancel),
        Err(BackendError::Cancelled)
    );
    backend.set_status(BackendStatus::CatchingUp);
    assert_eq!(
        backend.search(&request, &CancelToken::new()),
        Err(BackendError::NotReady(BackendStatus::CatchingUp))
    );
}
