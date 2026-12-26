//! Talks to Everything through its `WM_COPYDATA` interface, so no SDK library is needed.
//!
//! Everything matches a superset of each query. [`winfinite_core::refine`] then applies the exact
//! rules and ranking.

pub mod protocol;
pub mod translate;

#[cfg(windows)]
mod backend;
#[cfg(windows)]
mod window;

#[cfg(windows)]
pub use backend::EverythingBackend;
