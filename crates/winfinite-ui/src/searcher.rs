use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;
use winfinite_core::{
    BackendError, BackendStatus, CancelToken, Capabilities, SearchBackend, SearchRequest,
    SearchResponse,
};

/// How long to wait before asking a backend that isn't ready again.
const RETRY: Duration = Duration::from_millis(80);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    Files(SearchResponse),
    Failed {
        generation: u64,
        message: String,
    },
    /// What the backend can do may depend on whether it runs.
    Status(BackendStatus, Capabilities),
}

type SharedBackend = Arc<dyn SearchBackend>;

/// Runs searches on a thread of its own. Only the latest one matters.
pub struct Searcher {
    shared: Arc<Shared>,
}

struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

struct State {
    backend: SharedBackend,
    request: Option<SearchRequest>,
    /// Someone is about to search, so the backend should get ready.
    is_awake: bool,
    /// Cancelled whenever this state changes.
    current: CancelToken,
    is_closing: bool,
}

impl Searcher {
    pub fn start(backend: SharedBackend, found: impl Fn(Found) + Send + 'static) -> Searcher {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                backend,
                request: None,
                is_awake: false,
                current: CancelToken::new(),
                is_closing: false,
            }),
            changed: Condvar::new(),
        });
        let worker = Arc::clone(&shared);
        thread::spawn(move || worker.run(&found));
        Searcher { shared }
    }

    pub fn search(&self, request: SearchRequest) {
        self.shared.change(|state| state.request = Some(request));
    }

    /// Gets the backend ready before the first letter is typed.
    pub fn wake(&self) {
        self.shared.change(|state| state.is_awake = true);
    }

    pub fn rest(&self) {
        self.shared.change(|state| {
            state.request = None;
            state.is_awake = false;
        });
    }

    pub fn set_backend(&self, backend: SharedBackend) {
        self.shared.change(|state| state.backend = backend);
    }
}

impl Drop for Searcher {
    fn drop(&mut self) {
        self.shared.change(|state| state.is_closing = true);
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn change(&self, change: impl FnOnce(&mut State)) {
        let mut state = self.lock();
        state.current.cancel();
        state.current = CancelToken::new();
        change(&mut state);
        self.changed.notify_all();
    }

    fn run(&self, found: &impl Fn(Found)) {
        let mut reported: Option<(SharedBackend, BackendStatus)> = None;
        loop {
            let (backend, request, cancel) = {
                let idle = |state: &mut State| {
                    !state.is_closing && !state.is_awake && state.request.is_none()
                };
                let state = self
                    .changed
                    .wait_while(self.lock(), idle)
                    .unwrap_or_else(PoisonError::into_inner);
                if state.is_closing {
                    return;
                }
                (
                    Arc::clone(&state.backend),
                    state.request.clone(),
                    state.current.clone(),
                )
            };
            let status = backend.status();
            if cancel.is_cancelled() {
                continue;
            }
            let is_known = reported
                .as_ref()
                .is_some_and(|(of, known)| Arc::ptr_eq(of, &backend) && *known == status);
            if !is_known {
                found(Found::Status(status.clone(), backend.capabilities()));
                reported = Some((Arc::clone(&backend), status.clone()));
            }
            let answered = match request {
                Some(request) => answer(&*backend, &request, &cancel, found),
                None => true,
            };
            self.finish(&cancel, answered && status == BackendStatus::Ready);
        }
    }

    /// Forgets the request once it is done, or waits a moment before trying it again.
    fn finish(&self, cancel: &CancelToken, is_done: bool) {
        let mut state = self.lock();
        if cancel.is_cancelled() {
            return;
        }
        if is_done {
            state.request = None;
            state.is_awake = false;
            return;
        }
        let unchanged = |_: &mut State| !cancel.is_cancelled();
        drop(
            self.changed
                .wait_timeout_while(state, RETRY, unchanged)
                .unwrap_or_else(PoisonError::into_inner),
        );
    }
}

/// Returns whether the backend had an answer, good or bad.
fn answer(
    backend: &dyn SearchBackend,
    request: &SearchRequest,
    cancel: &CancelToken,
    found: &impl Fn(Found),
) -> bool {
    let message = match backend.search(request, cancel) {
        Ok(response) => {
            found(Found::Files(response));
            return true;
        }
        Err(BackendError::NotReady(_) | BackendError::Cancelled) => return false,
        Err(BackendError::TimedOut) => "This search took too long. Try a longer word.".to_owned(),
        Err(BackendError::Failed(message)) => message,
    };
    found(Found::Failed {
        generation: request.generation,
        message,
    });
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::SystemTime;
    use winfinite_core::mock::MockBackend;
    use winfinite_core::{ParseContext, Sort, parse};

    fn request(generation: u64, text: &str) -> SearchRequest {
        let context = ParseContext {
            now: &jiff::Zoned::now(),
            folders: &|_| None,
            fold_kana: false,
        };
        SearchRequest {
            generation,
            query: parse(text, &context).query,
            sort: Sort::Relevance,
            limit: 10,
        }
    }

    fn start(backend: MockBackend) -> (Searcher, Arc<MockBackend>, Receiver<Found>) {
        let backend = Arc::new(backend);
        let (sender, found) = channel();
        let searcher = Searcher::start(backend.clone(), move |message| {
            sender.send(message).ok();
        });
        (searcher, backend, found)
    }

    fn next_files(found: &Receiver<Found>) -> SearchResponse {
        loop {
            match found.recv_timeout(Duration::from_secs(5)).unwrap() {
                Found::Files(response) => return response,
                Found::Status(..) => {}
                Found::Failed { message, .. } => panic!("{message}"),
            }
        }
    }

    #[test]
    fn only_the_latest_search_is_answered() {
        let slow = MockBackend::sample(SystemTime::now()).with_delay(Duration::from_millis(30));
        let (searcher, _, found) = start(slow);
        for generation in 1..=20 {
            searcher.search(request(generation, "report"));
        }
        assert_eq!(next_files(&found).generation, 20);
        assert!(found.recv_timeout(Duration::from_millis(100)).is_err());
    }

    #[test]
    fn a_search_waits_for_the_backend() {
        let (searcher, backend, found) = start(MockBackend::sample(SystemTime::now()));
        backend.set_status(BackendStatus::Starting);
        searcher.wake();
        let first = found.recv_timeout(Duration::from_secs(5)).unwrap();
        let status = |status| Found::Status(status, Capabilities::ALL);
        assert_eq!(first, status(BackendStatus::Starting));
        searcher.search(request(1, "budget"));
        assert!(found.recv_timeout(Duration::from_millis(100)).is_err());
        backend.set_status(BackendStatus::Ready);
        let ready = found.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(ready, status(BackendStatus::Ready));
        assert_eq!(next_files(&found).hits.len(), 1);

        searcher.set_backend(Arc::new(MockBackend::sample(SystemTime::now())));
        searcher.wake();
        let other = found.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(other, status(BackendStatus::Ready));
    }
}
