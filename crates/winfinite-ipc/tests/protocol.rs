use jiff::Zoned;
use proptest::prelude::*;
use std::path::PathBuf;
use std::time::{Duration, UNIX_EPOCH};
use winfinite_core::query::{Node, Term};
use winfinite_core::{
    BackendError, BackendStatus, KnownFolder, ParseContext, Query, SearchHit, SearchRequest,
    SearchResponse, Sort, parse,
};
use winfinite_ipc::frame::{self, FrameError, MAX_REPLY_BYTES, MAX_REQUEST_BYTES, VERSION};
use winfinite_ipc::protocol::{Failure, MAX_RESULTS, Reply, Request, check_search};

fn request(source: &str) -> SearchRequest {
    let context = ParseContext {
        now: &Zoned::now(),
        folders: &|_: KnownFolder| Some(PathBuf::from(r"C:\Users\me")),
        fold_kana: true,
    };
    SearchRequest {
        generation: 12,
        query: parse(source, &context).query,
        sort: Sort::Size,
        limit: 50,
    }
}

fn framed<T: serde::Serialize>(message: &T) -> Vec<u8> {
    let mut bytes = Vec::new();
    frame::write(&mut bytes, message, MAX_REPLY_BYTES).unwrap();
    bytes
}

fn read_request(bytes: &[u8]) -> Result<Request, FrameError> {
    frame::read(&mut &bytes[..], MAX_REQUEST_BYTES)
}

#[test]
fn requests_round_trip() {
    let search = request(r#"-a "b c" ext:pdf kind:image in:home size:>1mb modified:week"#);
    let sent = Request::search(&search);
    let received = read_request(&framed(&sent)).unwrap();
    assert_eq!(received, sent);
    let Request::Search {
        generation,
        query,
        sort,
        limit,
    } = received
    else {
        panic!("not a search");
    };
    assert_eq!(check_search(generation, query, sort, limit), Ok(search));
}

#[test]
fn replies_round_trip() {
    let response = SearchResponse {
        generation: 3,
        hits: vec![
            SearchHit {
                path: PathBuf::from(r"C:\桜\a.txt"),
                is_dir: false,
                size: Some(7),
                modified: Some(UNIX_EPOCH + Duration::from_secs(99)),
            },
            SearchHit {
                path: PathBuf::from(r"C:\dir"),
                is_dir: true,
                size: None,
                modified: None,
            },
        ],
        truncated: true,
    };
    let bytes = framed(&Reply::from(response.clone()));
    let reply: Reply = frame::read(&mut &bytes[..], MAX_REPLY_BYTES).unwrap();
    assert_eq!(reply.into_response(), Ok(response));
    let status = BackendStatus::Indexing { percent: Some(5) };
    assert_eq!(
        Reply::Failed(Failure::NotReady(status.clone())).into_response(),
        Err(BackendError::NotReady(status))
    );
}

#[test]
fn oversized_and_malformed_frames_are_rejected() {
    let good = framed(&Request::Status);
    assert!(matches!(read_request(&good), Ok(Request::Status)));
    assert!(matches!(read_request(&[]), Err(FrameError::Closed)));
    assert!(matches!(read_request(&good[..3]), Err(FrameError::Io(_))));
    assert!(matches!(
        read_request(&u32::MAX.to_le_bytes()),
        Err(FrameError::TooLarge)
    ));
    assert!(matches!(
        read_request(&[1, 0, 0, 0, 1]),
        Err(FrameError::Malformed)
    ));
    let mut trailing = good.clone();
    trailing[0] += 1;
    trailing.push(0);
    assert!(matches!(
        read_request(&trailing),
        Err(FrameError::Malformed)
    ));
    let mut newer = good.clone();
    newer[4..6].copy_from_slice(&(VERSION + 1).to_le_bytes());
    assert!(matches!(
        read_request(&newer),
        Err(FrameError::WrongVersion(v)) if v == VERSION + 1
    ));
    let long = Request::search(&SearchRequest {
        query: Query {
            nodes: vec![text_node(&"x".repeat(MAX_REQUEST_BYTES))],
            fold_kana: false,
        },
        ..request("")
    });
    assert!(matches!(
        frame::write(&mut Vec::new(), &long, MAX_REQUEST_BYTES),
        Err(FrameError::TooLarge)
    ));
}

fn text_node(text: &str) -> Node {
    Node {
        span: 0..0,
        negated: false,
        term: Term::Text {
            text: text.to_owned(),
            phrase: false,
        },
    }
}

#[test]
fn searches_past_the_limits_are_refused() {
    let check = |nodes, limit| {
        let query = Query {
            nodes,
            fold_kana: false,
        };
        check_search(1, query, Sort::Relevance, limit)
    };
    assert!(check(vec![text_node("ok")], 10).is_ok());
    assert_eq!(check(vec![text_node("")], 10), Err(Failure::BadRequest));
    assert_eq!(
        check(vec![text_node("a"); 65], 10),
        Err(Failure::BadRequest)
    );
    assert_eq!(
        check(vec![text_node(&"a".repeat(9000))], 10),
        Err(Failure::BadRequest)
    );
    assert_eq!(
        check(vec![], MAX_RESULTS as u32 + 1),
        Err(Failure::BadRequest)
    );
}

proptest! {
    #[test]
    fn arbitrary_bytes_never_panic(body in proptest::collection::vec(any::<u8>(), 0..400)) {
        let mut frame = ((body.len() + 2) as u32).to_le_bytes().to_vec();
        frame.extend(VERSION.to_le_bytes());
        frame.extend(&body);
        let _ = read_request(&frame);
        let _ = frame::read::<Reply>(&mut &frame[..], MAX_REPLY_BYTES);
        let _ = read_request(&body);
    }
}
