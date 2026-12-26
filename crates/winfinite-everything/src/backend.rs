use crate::protocol::decode_reply;
use crate::translate::{translate, translate_prefix};
use crate::window::Everything;
use jiff::tz::TimeZone;
use std::path::Path;
use std::time::Duration;
use winfinite_core::{
    BackendError, BackendStatus, CancelToken, Capabilities, FilterKey, SearchBackend, SearchHit,
    SearchRequest, SearchResponse, Sort, refine,
};

const IS_DB_LOADED: usize = 401;
const IS_FAST_SORT: usize = 410;
const IS_FILE_INFO_INDEXED: usize = 411;
const FILE_INFO_SIZE: isize = 1;
const FILE_INFO_MODIFIED: isize = 4;
const SORT_MODIFIED_DESCENDING: isize = 14;

const CANDIDATES: u32 = 1000;
const TIMEOUT: Duration = Duration::from_secs(3);

const WITHOUT_METADATA: Capabilities = Capabilities {
    filters: &[FilterKey::Ext, FilterKey::Kind, FilterKey::In],
    sorts: &[Sort::Relevance, Sort::Name],
};
const WITHOUT_SIZE: Capabilities = Capabilities {
    filters: &[
        FilterKey::Ext,
        FilterKey::Kind,
        FilterKey::In,
        FilterKey::Modified,
    ],
    sorts: &[Sort::Relevance, Sort::Name, Sort::Modified],
};
const WITHOUT_MODIFIED: Capabilities = Capabilities {
    filters: &[
        FilterKey::Ext,
        FilterKey::Kind,
        FilterKey::In,
        FilterKey::Size,
    ],
    sorts: &[Sort::Relevance, Sort::Name, Sort::Size],
};

/// Searches through a copy of Everything that the user keeps running.
#[derive(Debug, Default, Clone, Copy)]
pub struct EverythingBackend;

impl EverythingBackend {
    pub fn new() -> EverythingBackend {
        EverythingBackend
    }

    fn connect(self) -> Result<Everything, BackendError> {
        match self.status() {
            BackendStatus::Ready => Everything::find().ok_or_else(not_running),
            status => Err(BackendError::NotReady(status)),
        }
    }
}

impl SearchBackend for EverythingBackend {
    fn capabilities(&self) -> Capabilities {
        let Some(everything) = Everything::find() else {
            return Capabilities::NONE;
        };
        let indexed = |info| everything.ask(IS_FILE_INFO_INDEXED, info) == Some(1);
        match (indexed(FILE_INFO_SIZE), indexed(FILE_INFO_MODIFIED)) {
            (true, true) => Capabilities::ALL,
            (true, false) => WITHOUT_MODIFIED,
            (false, true) => WITHOUT_SIZE,
            (false, false) => WITHOUT_METADATA,
        }
    }

    fn status(&self) -> BackendStatus {
        match Everything::find().map(|everything| everything.ask(IS_DB_LOADED, 0)) {
            None => BackendStatus::Unavailable {
                reason: missing_reason().into(),
            },
            Some(Some(0)) => BackendStatus::Indexing { percent: None },
            Some(Some(_)) => BackendStatus::Ready,
            Some(None) => BackendStatus::Unavailable {
                reason: "Everything isn't responding.".into(),
            },
        }
    }

    fn search(
        &self,
        request: &SearchRequest,
        cancel: &CancelToken,
    ) -> Result<SearchResponse, BackendError> {
        let empty = SearchResponse {
            generation: request.generation,
            ..SearchResponse::default()
        };
        if request.query.is_empty() {
            return Ok(empty);
        }
        let everything = self.connect()?;
        let zone = TimeZone::system();
        let Some(search) = translate(&request.query, &zone) else {
            return Ok(empty);
        };
        let sort = match request.sort {
            Sort::Relevance
                if everything.ask(IS_FAST_SORT, SORT_MODIFIED_DESCENDING) != Some(1) =>
            {
                Sort::Name
            }
            sort => sort,
        };
        let run = |search: &str| {
            let bytes = everything.query(search, sort, CANDIDATES, TIMEOUT, cancel)?;
            decode_reply(&bytes).map_err(|e| BackendError::Failed(e.to_string()))
        };
        let all = run(&search)?;
        let mut candidates = all.hits;
        let incomplete = all.total as usize > candidates.len();
        if incomplete
            && request.sort == Sort::Relevance
            && let Some(prefix) = translate_prefix(&request.query, &zone)
        {
            merge(&mut candidates, run(&prefix)?.hits);
        }
        let (hits, truncated) = refine(&request.query, candidates, request.sort, request.limit);
        Ok(SearchResponse {
            truncated: truncated || incomplete,
            hits,
            ..empty
        })
    }
}

fn merge(candidates: &mut Vec<SearchHit>, more: Vec<SearchHit>) {
    candidates.extend(more);
    candidates.sort_by(|a, b| a.path.cmp(&b.path));
    candidates.dedup_by(|a, b| a.path == b.path);
}

fn not_running() -> BackendError {
    BackendError::NotReady(BackendStatus::Unavailable {
        reason: missing_reason().into(),
    })
}

fn missing_reason() -> &'static str {
    let installed = ["ProgramFiles", "ProgramFiles(x86)"]
        .iter()
        .filter_map(std::env::var_os)
        .any(|folder| {
            Path::new(&folder)
                .join(r"Everything\Everything.exe")
                .exists()
        });
    if installed {
        "Everything is installed but not running. Start it to search files."
    } else {
        "Everything isn't running. Install and start it, or choose another search backend."
    }
}
