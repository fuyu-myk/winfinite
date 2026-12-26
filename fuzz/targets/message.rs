#![no_main]
use libfuzzer_sys::fuzz_target;
use winfinite_core::{CancelToken, SearchBackend};
use winfinite_index::Catalog;
use winfinite_ipc::frame::{MAX_REPLY_BYTES, MAX_REQUEST_BYTES, read};
use winfinite_ipc::protocol::{Reply, Request, check_search};

fuzz_target!(|bytes: &[u8]| {
    let mut framed = (bytes.len() as u32).to_le_bytes().to_vec();
    framed.extend_from_slice(bytes);
    for message in [bytes, &framed] {
        if let Ok(Request::Search {
            generation,
            query,
            sort,
            limit,
        }) = read(&mut &*message, MAX_REQUEST_BYTES)
            && let Ok(request) = check_search(generation, query, sort, limit)
        {
            Catalog::new().search(&request, &CancelToken::new()).ok();
        }
        if let Ok(reply) = read::<Reply>(&mut &*message, MAX_REPLY_BYTES) {
            reply.into_response().ok();
        }
    }
});
