//! Search query language: `report ext:pdf in:downloads size:>10mb modified:week -draft`.

mod dates;
mod edit;
mod hint;
mod parser;
mod size;

use crate::{Kind, KnownFolder};
use serde::{Deserialize, Serialize};
use std::ops::Range;

pub use edit::{append, remove_span};
pub use hint::{Hint, HintKind};
pub use parser::{MAX_NODES, MAX_QUERY_BYTES, ParseContext, parse};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Parsed {
    pub query: Query,
    pub hints: Vec<Hint>,
}

/// Nodes combine with AND.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Query {
    pub nodes: Vec<Node>,
    pub fold_kana: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Node {
    /// Byte range in the source text, including any leading `-`.
    pub span: Range<usize>,
    pub negated: bool,
    pub term: Term,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Term {
    Text { text: String, phrase: bool },
    Filter(Filter),
}

/// Values inside one filter combine with OR.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Filter {
    /// Lowercase, without the leading dot.
    Ext(Vec<String>),
    Kind(Vec<Kind>),
    In(Vec<Scope>),
    Size(Vec<SizeRange>),
    Modified(Vec<TimeRange>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FilterKey {
    Ext,
    Kind,
    In,
    Size,
    Modified,
}

impl FilterKey {
    pub const ALL: [FilterKey; 5] = [
        FilterKey::Ext,
        FilterKey::Kind,
        FilterKey::In,
        FilterKey::Size,
        FilterKey::Modified,
    ];

    pub fn name(self) -> &'static str {
        match self {
            FilterKey::Ext => "ext",
            FilterKey::Kind => "kind",
            FilterKey::In => "in",
            FilterKey::Size => "size",
            FilterKey::Modified => "modified",
        }
    }

    pub fn from_name(name: &str) -> Option<FilterKey> {
        FilterKey::ALL
            .into_iter()
            .find(|key| key.name().eq_ignore_ascii_case(name))
    }
}

impl Filter {
    pub fn key(&self) -> FilterKey {
        match self {
            Filter::Ext(_) => FilterKey::Ext,
            Filter::Kind(_) => FilterKey::Kind,
            Filter::In(_) => FilterKey::In,
            Filter::Size(_) => FilterKey::Size,
            Filter::Modified(_) => FilterKey::Modified,
        }
    }
}

/// A folder and everything below it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Scope {
    pub alias: Option<KnownFolder>,
    /// Absolute path without a trailing separator, except for a root.
    pub path: String,
}

/// Inclusive byte range.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SizeRange {
    pub min: u64,
    pub max: u64,
}

impl SizeRange {
    pub fn contains(&self, size: u64) -> bool {
        (self.min..=self.max).contains(&size)
    }
}

/// Half-open range in Unix seconds.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct TimeRange {
    pub start: i64,
    pub end: i64,
}

impl TimeRange {
    pub fn contains(&self, time: i64) -> bool {
        (self.start..self.end).contains(&time)
    }
}

impl Query {
    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    pub fn texts(&self) -> impl Iterator<Item = (&str, bool)> {
        self.nodes.iter().filter_map(|node| match &node.term {
            Term::Text { text, .. } => Some((text.as_str(), node.negated)),
            Term::Filter(_) => None,
        })
    }

    pub fn filters(&self) -> impl Iterator<Item = (&Filter, bool)> {
        self.nodes.iter().filter_map(|node| match &node.term {
            Term::Filter(filter) => Some((filter, node.negated)),
            Term::Text { .. } => None,
        })
    }

    pub fn has_text(&self) -> bool {
        self.texts().any(|(_, negated)| !negated)
    }
}
