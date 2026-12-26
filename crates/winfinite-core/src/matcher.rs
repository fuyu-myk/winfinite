use crate::fold::{fold, fold_into, fold_kana_into, has_kana};
use crate::query::{Filter, Query, Scope, Term};
use crate::rank::MatchClass;
use crate::{Kind, SearchHit, wtf8};
use memchr::memmem::Finder;
use std::path::Path;
use std::time::UNIX_EPOCH;

/// Matches the text terms of a query against names folded with [`crate::fold::fold_into`].
pub struct TextMatcher {
    required: Vec<Needle>,
    excluded: Vec<Needle>,
    whole: Option<Vec<u8>>,
    kana: bool,
}

struct Needle {
    finder: Finder<'static>,
    phrase: bool,
}

impl Needle {
    fn bytes(&self) -> &[u8] {
        self.finder.needle()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextMatch {
    pub class: MatchClass,
    pub needle_len: usize,
}

const MIN_FUZZY_CHARS: usize = 3;

impl TextMatcher {
    pub fn new(query: &Query) -> TextMatcher {
        let mut required = Vec::new();
        let mut excluded = Vec::new();
        for node in &query.nodes {
            let Term::Text { text, phrase } = &node.term else {
                continue;
            };
            let mut bytes = fold(text.as_bytes());
            if query.fold_kana {
                bytes = kana_folded(&bytes);
            }
            let needle = Needle {
                finder: Finder::new(&bytes).into_owned(),
                phrase: *phrase,
            };
            if node.negated {
                excluded.push(needle);
            } else {
                required.push(needle);
            }
        }
        let kana = query.fold_kana
            && required
                .iter()
                .chain(&excluded)
                .any(|needle| has_kana(needle.bytes()));
        let whole = (required.len() > 1).then(|| {
            required
                .iter()
                .map(Needle::bytes)
                .collect::<Vec<_>>()
                .join(&b' ')
        });
        TextMatcher {
            required,
            excluded,
            whole,
            kana,
        }
    }

    pub fn has_required(&self) -> bool {
        !self.required.is_empty()
    }

    /// True when names must also be kana folded, which rules out scanning the plain folded buffer.
    pub fn needs_kana(&self) -> bool {
        self.kana
    }

    /// The longest required needle, the best choice for a first pass over many names.
    pub fn anchor(&self) -> Option<&Finder<'static>> {
        self.required
            .iter()
            .max_by_key(|needle| needle.bytes().len())
            .map(|needle| &needle.finder)
    }

    /// `None` when a required term is missing or an excluded one is present.
    pub fn classify(&self, folded: &[u8], scratch: &mut Vec<u8>) -> Option<TextMatch> {
        let name = self.prepare(folded, scratch);
        if self.is_excluded(name) {
            return None;
        }
        let stem = stem_len(name);
        let mut class = MatchClass::Exact;
        let mut needle_len = self.required.len().saturating_sub(1);
        for needle in &self.required {
            class = class.min(classify_needle(name, stem, &needle.finder)?);
            needle_len += needle.bytes().len();
        }
        if let Some(whole) = &self.whole {
            class = class
                .min(MatchClass::WordStart)
                .max(whole_class(name, stem, whole));
        }
        Some(TextMatch { class, needle_len })
    }

    /// Looser subsequence match for when substring matches are scarce.
    pub fn classify_fuzzy(&self, folded: &[u8], scratch: &mut Vec<u8>) -> Option<TextMatch> {
        let name = self.prepare(folded, scratch);
        let possible = |needle: &Needle| is_subsequence(name, needle.bytes());
        if self.required.is_empty() || !self.required.iter().all(possible) || self.is_excluded(name)
        {
            return None;
        }
        let mut quality = u16::MAX;
        let mut needle_len = 0;
        for needle in &self.required {
            needle_len += needle.bytes().len();
            if needle.finder.find(name).is_some() {
                continue;
            }
            if needle.phrase {
                return None;
            }
            quality = quality.min(fuzzy_quality(name, needle.bytes())?);
        }
        (quality != u16::MAX).then_some(TextMatch {
            class: MatchClass::Fuzzy(quality),
            needle_len,
        })
    }

    fn prepare<'a>(&self, folded: &'a [u8], scratch: &'a mut Vec<u8>) -> &'a [u8] {
        if self.kana && !folded.is_ascii() {
            scratch.clear();
            fold_kana_into(folded, scratch);
            scratch
        } else {
            folded
        }
    }

    fn is_excluded(&self, name: &[u8]) -> bool {
        self.excluded
            .iter()
            .any(|needle| needle.finder.find(name).is_some())
    }
}

fn kana_folded(folded: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(folded.len());
    fold_kana_into(folded, &mut out);
    out
}

fn stem_len(name: &[u8]) -> usize {
    match memchr::memrchr(b'.', name) {
        Some(0) | None => name.len(),
        Some(dot) => dot,
    }
}

fn whole_class(name: &[u8], stem: usize, whole: &[u8]) -> MatchClass {
    if name == whole || &name[..stem] == whole {
        MatchClass::Exact
    } else if name.starts_with(whole) {
        MatchClass::Prefix
    } else {
        MatchClass::Fuzzy(0)
    }
}

fn classify_needle(name: &[u8], stem: usize, finder: &Finder<'_>) -> Option<MatchClass> {
    let needle = finder.needle();
    let first = finder.find(name)?;
    if first == 0 {
        let exact = needle.len() == name.len() || needle.len() == stem;
        return Some(if exact {
            MatchClass::Exact
        } else {
            MatchClass::Prefix
        });
    }
    let mut pos = first;
    loop {
        if is_boundary(name[pos - 1]) {
            return Some(MatchClass::WordStart);
        }
        match finder.find(&name[pos + 1..]) {
            Some(next) => pos += 1 + next,
            None => return Some(MatchClass::Substring),
        }
    }
}

fn is_boundary(previous: u8) -> bool {
    previous.is_ascii() && !previous.is_ascii_alphanumeric()
}

fn is_subsequence(name: &[u8], needle: &[u8]) -> bool {
    let mut wanted = needle.iter();
    let mut next = wanted.next();
    for byte in name {
        match next {
            Some(b) if b == byte => next = wanted.next(),
            Some(_) => {}
            None => return true,
        }
    }
    next.is_none()
}

/// Scores a subsequence match from 0 to 999, or rejects matches that are mostly scattered letters.
fn fuzzy_quality(name: &[u8], needle: &[u8]) -> Option<u16> {
    if name.is_ascii() && needle.is_ascii() {
        return subsequence(name, needle, |b| !b.is_ascii_alphanumeric());
    }
    let chars = |bytes: &[u8]| -> Option<Vec<char>> {
        std::str::from_utf8(bytes).ok().map(|s| s.chars().collect())
    };
    subsequence(&chars(name)?, &chars(needle)?, |c| !c.is_alphanumeric())
}

fn subsequence<T: Copy + PartialEq>(
    name: &[T],
    needle: &[T],
    separator: impl Fn(T) -> bool,
) -> Option<u16> {
    if needle.len() < MIN_FUZZY_CHARS || needle.len() > name.len() {
        return None;
    }
    let starts_word = |pos: usize| pos == 0 || separator(name[pos - 1]);
    let mut best = None;
    for start in (0..=name.len() - needle.len()).filter(|&p| name[p] == needle[0]) {
        if !starts_word(start) {
            continue;
        }
        let mut pos = start;
        let mut strong = 1;
        let mut complete = true;
        for &wanted in &needle[1..] {
            let next = pos + 1;
            if name.get(next) == Some(&wanted) {
                strong += 1;
                pos = next;
                continue;
            }
            let candidates = || (next..name.len()).filter(|&p| name[p] == wanted);
            match candidates().find(|&p| starts_word(p)) {
                Some(p) => {
                    strong += 1;
                    pos = p;
                }
                None => match candidates().next() {
                    Some(p) => pos = p,
                    None => {
                        complete = false;
                        break;
                    }
                },
            }
        }
        if !complete {
            continue;
        }
        let span = pos + 1 - start;
        let compact = span * 2 <= needle.len() * 4;
        if strong * 2 < needle.len() || (strong < needle.len() && !compact) {
            continue;
        }
        let quality = (700 * strong / needle.len() + 299 * needle.len() / span) as u16;
        best = best.max(Some(quality));
    }
    best
}

/// Matches the filters of a query against entries with a full path.
pub struct FilterMatcher<'a> {
    filters: Vec<(&'a Filter, bool, Vec<Vec<u8>>)>,
}

/// Facts about one entry. Unknown sizes and dates never satisfy a filter.
#[derive(Debug, Clone, Copy)]
pub struct Entry<'a> {
    /// Folded absolute path.
    pub path: &'a [u8],
    pub is_dir: bool,
    pub size: Option<u64>,
    /// Unix seconds.
    pub modified: Option<i64>,
}

impl<'a> FilterMatcher<'a> {
    pub fn new(query: &'a Query) -> FilterMatcher<'a> {
        let filters = query
            .filters()
            .map(|(filter, negated)| {
                let scopes = match filter {
                    Filter::In(scopes) => scopes.iter().map(fold_scope).collect(),
                    _ => Vec::new(),
                };
                (filter, negated, scopes)
            })
            .collect();
        FilterMatcher { filters }
    }

    pub fn matches(&self, entry: &Entry<'_>) -> bool {
        self.filters.iter().all(|(filter, negated, scopes)| {
            let hit = match filter {
                Filter::Ext(exts) => {
                    !entry.is_dir
                        && extension(file_name(entry.path))
                            .is_some_and(|ext| exts.iter().any(|e| e.as_bytes() == ext))
                }
                Filter::Kind(kinds) => kinds.iter().any(|&kind| entry_is_kind(entry, kind)),
                Filter::In(_) => scopes.iter().any(|scope| is_within(entry, scope)),
                Filter::Size(ranges) => entry
                    .size
                    .is_some_and(|size| !entry.is_dir && ranges.iter().any(|r| r.contains(size))),
                Filter::Modified(ranges) => entry
                    .modified
                    .is_some_and(|time| ranges.iter().any(|r| r.contains(time))),
            };
            hit != *negated
        })
    }
}

fn fold_scope(scope: &Scope) -> Vec<u8> {
    fold(scope.path.as_bytes())
}

fn entry_is_kind(entry: &Entry<'_>, kind: Kind) -> bool {
    if kind == Kind::Folder || entry.is_dir {
        return entry.is_dir && kind == Kind::Folder;
    }
    extension(file_name(entry.path))
        .is_some_and(|ext| kind.extensions().iter().any(|e| e.as_bytes() == ext))
}

fn is_separator(b: u8) -> bool {
    b == b'/' || b == b'\\'
}

fn is_within(entry: &Entry<'_>, scope: &[u8]) -> bool {
    match entry.path.strip_prefix(scope) {
        None => false,
        Some([]) => entry.is_dir,
        Some([first, ..]) => is_separator(*first) || scope.last().is_some_and(|&b| is_separator(b)),
    }
}

/// The part of a folded path after the last separator.
pub fn file_name(path: &[u8]) -> &[u8] {
    path.rsplit(|&b| is_separator(b)).next().unwrap_or(path)
}

/// The extension of a name, without the dot. Names like `.gitignore` have none.
pub fn extension(name: &[u8]) -> Option<&[u8]> {
    let dot = memchr::memrchr(b'.', name)?;
    (dot > 0 && dot + 1 < name.len()).then(|| &name[dot + 1..])
}

/// Unix seconds of a hit's modified time.
pub fn unix_seconds(hit: &SearchHit) -> Option<i64> {
    hit.modified
        .map(|time| match time.duration_since(UNIX_EPOCH) {
            Ok(after) => after.as_secs() as i64,
            Err(before) => -(before.duration().as_secs() as i64),
        })
}

pub fn folded_path(path: &Path) -> Vec<u8> {
    let bytes = wtf8::from_path(path);
    let mut out = Vec::with_capacity(bytes.len());
    fold_into(&bytes, &mut out);
    out
}
