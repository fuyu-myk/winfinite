use crate::query::{FilterKey, Query};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

/// A source of file results. Calls block, so run them on a worker thread.
pub trait SearchBackend: Send + Sync {
    fn capabilities(&self) -> Capabilities;
    fn status(&self) -> BackendStatus;
    fn search(
        &self,
        request: &SearchRequest,
        cancel: &CancelToken,
    ) -> Result<SearchResponse, BackendError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchRequest {
    pub generation: u64,
    pub query: Query,
    pub sort: Sort,
    pub limit: usize,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sort {
    #[default]
    Relevance,
    Name,
    Size,
    Modified,
}

impl Sort {
    pub const ALL: [Sort; 4] = [Sort::Relevance, Sort::Name, Sort::Size, Sort::Modified];
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub path: PathBuf,
    pub is_dir: bool,
    pub size: Option<u64>,
    pub modified: Option<SystemTime>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SearchResponse {
    pub generation: u64,
    pub hits: Vec<SearchHit>,
    /// Some sizes and dates are still unknown, so results that depend on them may be incomplete.
    pub partial_metadata: bool,
    /// More results exist than were returned.
    pub truncated: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Capabilities {
    pub filters: &'static [FilterKey],
    pub sorts: &'static [Sort],
}

impl Capabilities {
    pub const ALL: Capabilities = Capabilities {
        filters: &FilterKey::ALL,
        sorts: &Sort::ALL,
    };
    pub const NONE: Capabilities = Capabilities {
        filters: &[],
        sorts: &[],
    };
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BackendStatus {
    Ready,
    Starting,
    CatchingUp,
    Indexing { files_seen: u64 },
    Unavailable { reason: String },
}

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum BackendError {
    #[error("search cancelled")]
    Cancelled,
    #[error("search took too long")]
    TimedOut,
    #[error("the search backend is not ready")]
    NotReady(BackendStatus),
    #[error("{0}")]
    Failed(String),
}

#[derive(Debug, Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> CancelToken {
        CancelToken::default()
    }

    pub fn cancel(&self) {
        self.0.store(true, Ordering::Relaxed);
    }

    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Relaxed)
    }

    pub fn check(&self) -> Result<(), BackendError> {
        if self.is_cancelled() {
            Err(BackendError::Cancelled)
        } else {
            Ok(())
        }
    }
}
