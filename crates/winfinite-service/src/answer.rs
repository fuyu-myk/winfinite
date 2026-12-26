use std::time::{Duration, Instant};
use winfinite_core::{CancelToken, SearchBackend};
use winfinite_index::{Catalog, SearchLimits, Visibility};
use winfinite_ipc::protocol::{Reply, Request, check_search};

const SEARCH_TIMEOUT: Duration = Duration::from_secs(2);

/// Answers one request from an untrusted client.
pub fn answer(
    request: Request,
    catalog: &Catalog,
    cancel: &CancelToken,
    visibility: &mut dyn Visibility,
) -> Reply {
    match request {
        Request::Status => Reply::Status(catalog.status()),
        Request::Search {
            generation,
            query,
            sort,
            limit,
        } => {
            let request = match check_search(generation, query, sort, limit) {
                Ok(request) => request,
                Err(failure) => return Reply::Failed(failure),
            };
            let limits = SearchLimits {
                cancel,
                deadline: Some(Instant::now() + SEARCH_TIMEOUT),
            };
            match catalog.search_visible(&request, limits, visibility) {
                Ok(response) => response.into(),
                Err(error) => Reply::Failed(error.into()),
            }
        }
    }
}
