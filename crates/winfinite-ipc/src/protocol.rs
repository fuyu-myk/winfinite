use serde::{Deserialize, Serialize};
use std::time::{Duration, UNIX_EPOCH};
use winfinite_core::query::{Filter, MAX_NODES, MAX_QUERY_BYTES, Term};
use winfinite_core::{
    BackendError, BackendStatus, Query, SearchHit, SearchRequest, SearchResponse, Sort, wtf8,
};

pub const MAX_RESULTS: usize = 1000;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Request {
    Status,
    Search {
        generation: u64,
        query: Query,
        sort: Sort,
        limit: u32,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Reply {
    Status(BackendStatus),
    Found {
        generation: u64,
        hits: Vec<Hit>,
        truncated: bool,
    },
    Failed(Failure),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hit {
    /// WTF-8.
    path: Vec<u8>,
    is_dir: bool,
    size: Option<u64>,
    /// Unix seconds.
    modified: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Failure {
    NotReady(BackendStatus),
    TimedOut,
    Busy,
    BadRequest,
    Internal,
}

impl Request {
    pub fn search(request: &SearchRequest) -> Request {
        Request::Search {
            generation: request.generation,
            query: request.query.clone(),
            sort: request.sort,
            limit: request.limit.min(MAX_RESULTS) as u32,
        }
    }
}

/// Checks a query from an untrusted client against the limits that the parser would apply.
pub fn check_search(
    generation: u64,
    query: Query,
    sort: Sort,
    limit: u32,
) -> Result<SearchRequest, Failure> {
    let bytes: usize = query.nodes.iter().map(|node| term_bytes(&node.term)).sum();
    let is_empty = |term: &Term| matches!(term, Term::Text { text, .. } if text.is_empty());
    let limit = limit as usize;
    if query.nodes.iter().any(|node| is_empty(&node.term)) {
        return Err(Failure::BadRequest);
    }
    if query.nodes.len() > MAX_NODES || bytes > 8 * MAX_QUERY_BYTES || limit > MAX_RESULTS {
        return Err(Failure::BadRequest);
    }
    Ok(SearchRequest {
        generation,
        query,
        sort,
        limit,
    })
}

fn term_bytes(term: &Term) -> usize {
    const VALUE: usize = 16;
    match term {
        Term::Text { text, .. } => text.len(),
        Term::Filter(Filter::Ext(exts)) => exts.iter().map(|ext| ext.len() + VALUE).sum(),
        Term::Filter(Filter::In(scopes)) => scopes.iter().map(|s| s.path.len() + VALUE).sum(),
        Term::Filter(Filter::Kind(kinds)) => kinds.len() * VALUE,
        Term::Filter(Filter::Size(ranges)) => ranges.len() * VALUE,
        Term::Filter(Filter::Modified(ranges)) => ranges.len() * VALUE,
    }
}

impl From<SearchResponse> for Reply {
    fn from(response: SearchResponse) -> Reply {
        let hits = response
            .hits
            .into_iter()
            .map(|hit| Hit {
                path: wtf8::from_path(&hit.path),
                is_dir: hit.is_dir,
                size: hit.size,
                modified: hit
                    .modified
                    .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
                    .map(|since| since.as_secs()),
            })
            .collect();
        Reply::Found {
            generation: response.generation,
            hits,
            truncated: response.truncated,
        }
    }
}

impl From<BackendError> for Failure {
    fn from(error: BackendError) -> Failure {
        match error {
            BackendError::NotReady(status) => Failure::NotReady(status),
            BackendError::TimedOut | BackendError::Cancelled => Failure::TimedOut,
            BackendError::Failed(_) => Failure::Internal,
        }
    }
}

impl From<Failure> for BackendError {
    fn from(failure: Failure) -> BackendError {
        match failure {
            Failure::NotReady(status) => BackendError::NotReady(status),
            Failure::TimedOut => BackendError::TimedOut,
            Failure::Busy => BackendError::Failed("The index service is busy. Try again.".into()),
            Failure::BadRequest => {
                BackendError::Failed("The index service didn't accept this search.".into())
            }
            Failure::Internal => BackendError::Failed("The index service had an error.".into()),
        }
    }
}

impl Reply {
    pub fn into_response(self) -> Result<SearchResponse, BackendError> {
        match self {
            Reply::Found {
                generation,
                hits,
                truncated,
            } => Ok(SearchResponse {
                generation,
                hits: hits.into_iter().filter_map(Hit::into_search_hit).collect(),
                truncated,
            }),
            Reply::Failed(failure) => Err(failure.into()),
            Reply::Status(_) => Err(Failure::Internal.into()),
        }
    }
}

impl Hit {
    fn into_search_hit(self) -> Option<SearchHit> {
        Some(SearchHit {
            path: wtf8::to_path(&self.path).ok()?,
            is_dir: self.is_dir,
            size: self.size,
            modified: self
                .modified
                .and_then(|seconds| UNIX_EPOCH.checked_add(Duration::from_secs(seconds))),
        })
    }
}
