use crate::backend::{
    BackendError, BackendStatus, CancelToken, Capabilities, SearchBackend, SearchHit,
    SearchRequest, SearchResponse,
};
use crate::refine::refine;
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
        let (hits, truncated) = refine(
            &request.query,
            self.files.iter().cloned(),
            request.sort,
            request.limit,
        );
        Ok(SearchResponse {
            generation: request.generation,
            hits,
            partial_metadata: false,
            truncated,
        })
    }
}
