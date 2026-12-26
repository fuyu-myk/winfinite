#![no_main]
use libfuzzer_sys::fuzz_target;
use winfinite_core::{CancelToken, SearchBackend};
use std::sync::{Arc, LazyLock};
use winfinite_index::{Catalog, Volume, synthetic};
use winfinite_ipc::frame::{MAX_REPLY_BYTES, MAX_REQUEST_BYTES, read};
use winfinite_ipc::protocol::{Reply, Request, check_search};

static CATALOG: LazyLock<Catalog> = LazyLock::new(|| {
    let catalog = Catalog::new();
    let index = synthetic::generate(500, 1);
    catalog.insert(Arc::new(Volume::new("C:\\", index)));
    catalog
});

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
            CATALOG.search(&request, &CancelToken::new()).ok();
        }
        if let Ok(reply) = read::<Reply>(&mut &*message, MAX_REPLY_BYTES) {
            reply.into_response().ok();
        }
    }
});
