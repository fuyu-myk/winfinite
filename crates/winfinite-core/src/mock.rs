use crate::backend::{
    BackendError, BackendStatus, CancelToken, Capabilities, SearchBackend, SearchHit,
    SearchRequest, SearchResponse, Sort,
};
use crate::matcher::{
    Entry, FilterMatcher, TextMatcher, extension, file_name, folded_path, unix_seconds,
};
use crate::rank::{FUZZY_BELOW, place_score, placement, score};
use std::cmp::Reverse;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, SystemTime};

/// Searches a fixed list with the reference matcher. Used in tests and off Windows.
pub struct MockBackend {
    files: Vec<SearchHit>,
    status: Mutex<BackendStatus>,
    delay: Duration,
}

impl MockBackend {
    pub fn new(files: Vec<SearchHit>) -> MockBackend {
        MockBackend {
            files,
            status: Mutex::new(BackendStatus::Ready),
            delay: Duration::ZERO,
        }
    }

    pub fn with_delay(self, delay: Duration) -> MockBackend {
        MockBackend { delay, ..self }
    }

    pub fn set_status(&self, status: BackendStatus) {
        *self.lock() = status;
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BackendStatus> {
        self.status
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// A small set of files resembling a home folder.
    pub fn sample(now: SystemTime) -> MockBackend {
        const DAY: u64 = 86_400;
        const KB: u64 = 1024;
        let files = [
            (
                r"C:\Users\me\Documents\Annual Report 2026.pdf",
                2_400 * KB,
                0,
            ),
            (
                r"C:\Users\me\Documents\Annual Report 2025.pdf",
                2_100 * KB,
                360,
            ),
            (r"C:\Users\me\Documents\report draft.docx", 180 * KB, 1),
            (r"C:\Users\me\Documents\Budget.xlsx", 96 * KB, 5),
            (r"C:\Users\me\Documents\会議メモ.txt", 4 * KB, 2),
            (r"C:\Users\me\Downloads\installer.exe", 84_000 * KB, 9),
            (r"C:\Users\me\Downloads\photos.zip", 410_000 * KB, 20),
            (r"C:\Users\me\Pictures\サクラ.jpg", 5_200 * KB, 3),
            (r"C:\Users\me\Pictures\kyoto sunrise.png", 7_800 * KB, 40),
            (r"C:\Users\me\Music\field recording.flac", 61_000 * KB, 100),
            (r"C:\Users\me\Videos\holiday.mp4", 1_900_000 * KB, 200),
            (r"D:\Work\launcher\src\main.rs", 6 * KB, 0),
            (r"D:\Work\launcher\src\report.rs", 11 * KB, 0),
            (r"D:\Work\launcher\target\debug\report.d", KB, 0),
            (r"D:\Work\site\node_modules\report\index.js", 3 * KB, 15),
            (r"D:\Work\site\index.html", 9 * KB, 15),
        ];
        let folders = [
            r"C:\Users\me\Documents",
            r"C:\Users\me\Downloads",
            r"D:\Work",
            r"D:\Work\launcher",
        ];
        let hit = |path: &str, size: Option<u64>, days: u64| SearchHit {
            path: PathBuf::from(path),
            is_dir: size.is_none(),
            size,
            modified: now.checked_sub(Duration::from_secs(days * DAY)),
        };
        MockBackend::new(
            files
                .iter()
                .map(|&(path, size, days)| hit(path, Some(size), days))
                .chain(folders.iter().map(|path| hit(path, None, 0)))
                .collect(),
        )
    }
}

impl SearchBackend for MockBackend {
    fn capabilities(&self) -> Capabilities {
        Capabilities::ALL
    }

    fn status(&self) -> BackendStatus {
        self.lock().clone()
    }

    fn search(
        &self,
        request: &SearchRequest,
        cancel: &CancelToken,
    ) -> Result<SearchResponse, BackendError> {
        match self.status() {
            BackendStatus::Ready => {}
            status => return Err(BackendError::NotReady(status)),
        }
        std::thread::sleep(self.delay);
        cancel.check()?;
        if request.query.is_empty() {
            return Ok(SearchResponse {
                generation: request.generation,
                ..SearchResponse::default()
            });
        }
        let text = TextMatcher::new(&request.query);
        let filters = FilterMatcher::new(&request.query);
        let candidates: Vec<(&SearchHit, Vec<u8>)> = self
            .files
            .iter()
            .map(|hit| (hit, folded_path(&hit.path)))
            .filter(|(hit, path)| {
                filters.matches(&Entry {
                    path,
                    is_dir: hit.is_dir,
                    size: hit.size,
                    modified: unix_seconds(hit),
                })
            })
            .collect();
        let mut scratch = Vec::new();
        let mut found: Vec<(i32, &SearchHit)> = Vec::new();
        for (hit, path) in &candidates {
            if let Some(matched) = text.classify(file_name(path), &mut scratch) {
                let place = placement(path);
                let score = if text.has_required() {
                    score(matched, file_name(path).len(), place)
                } else {
                    place_score(place)
                };
                found.push((score, hit));
            }
        }
        if found.len() < FUZZY_BELOW.min(request.limit) {
            for (hit, path) in &candidates {
                if let Some(matched) = text.classify_fuzzy(file_name(path), &mut scratch) {
                    let score = score(matched, file_name(path).len(), placement(path));
                    found.push((score, hit));
                }
            }
        }
        sort_hits(&mut found, request.sort, text.has_required());
        Ok(SearchResponse {
            generation: request.generation,
            truncated: found.len() > request.limit,
            hits: found
                .into_iter()
                .take(request.limit)
                .map(|(_, hit)| hit.clone())
                .collect(),
            partial_metadata: false,
        })
    }
}

/// Orders scored hits. Relevance breaks ties, and orders searches without text, by newest first.
pub fn sort_hits(found: &mut [(i32, &SearchHit)], sort: Sort, has_text: bool) {
    let name = |hit: &SearchHit| {
        let path = folded_path(&hit.path);
        (file_name(&path).to_vec(), hit.path.clone())
    };
    match sort {
        Sort::Relevance if has_text => {
            found.sort_by_cached_key(|(score, hit)| {
                (Reverse(*score), Reverse(hit.modified), name(hit))
            });
        }
        Sort::Relevance | Sort::Modified => {
            found.sort_by_cached_key(|(_, hit)| (Reverse(hit.modified), name(hit)));
        }
        Sort::Name => found.sort_by_cached_key(|(_, hit)| name(hit)),
        Sort::Size => found.sort_by_cached_key(|(_, hit)| (Reverse(hit.size), name(hit))),
    }
}

/// The lowercase extension of a hit, if it is a file and has one.
pub fn hit_extension(hit: &SearchHit) -> Option<String> {
    let path = folded_path(&hit.path);
    let ext = extension(file_name(&path)).filter(|_| !hit.is_dir)?;
    std::str::from_utf8(ext).ok().map(str::to_owned)
}
