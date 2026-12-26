#![forbid(unsafe_code)]

pub mod backend;
pub mod fold;
pub mod folders;
pub mod kind;
pub mod matcher;
pub mod mock;
pub mod query;
pub mod rank;
mod refine;
pub mod time;
pub mod usage;
pub mod wtf8;

pub use backend::{
    BackendError, BackendStatus, CancelToken, Capabilities, SearchBackend, SearchHit,
    SearchRequest, SearchResponse, Sort,
};
pub use folders::{FolderResolver, KnownFolder};
pub use kind::Kind;
pub use query::{Filter, FilterKey, Hint, Node, ParseContext, Parsed, Query, Term, parse};
pub use refine::refine;

pub const DISPLAY_NAME: &str = "WinFinite";
