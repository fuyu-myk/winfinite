use crate::extensions::OTHER_EXTENSION;
use crate::index::{DIRECTORY, FileId, HAS_METADATA, Index, MAX_DEPTH, MAX_PATH, Parent};
use crate::top::Top;
use memchr::memmem::Finder;
use rayon::prelude::*;
use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::atomic::{self, AtomicU64};
use std::time::Instant;
use winfinite_core::matcher::{TextMatcher, extension};
use winfinite_core::query::{Filter, Query, Scope, SizeRange, TimeRange};
use winfinite_core::rank::{Placement, is_noisy_folder, place_score, score};
use winfinite_core::{BackendError, CancelToken, Kind, Sort, fold};

const CHUNK: usize = 32 * 1024;
const MAX_FOLDER_FILTERS: usize = 32;
const MAX_USER_FOLDERS: usize = 512;

/// A query prepared once and run against every volume.
pub struct SearchPlan<'a> {
    text: TextMatcher,
    query: &'a Query,
    sort: Sort,
}

#[derive(Clone, Copy)]
pub struct SearchLimits<'a> {
    pub cancel: &'a CancelToken,
    pub deadline: Option<Instant>,
}

impl SearchLimits<'_> {
    pub fn check(&self) -> Result<(), BackendError> {
        self.cancel.check()?;
        match self.deadline {
            Some(deadline) if Instant::now() >= deadline => Err(BackendError::TimedOut),
            _ => Ok(()),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Found {
    pub entry: u32,
    pub score: i32,
}

/// Fuzzy matches are only wanted when there are few exact ones.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Pass {
    Exact,
    Fuzzy,
}

#[derive(Default)]
pub(crate) struct FoundPage {
    pub items: Vec<Found>,
    /// How many entries matched, before the page limit.
    pub matched: usize,
}

impl<'a> SearchPlan<'a> {
    pub fn new(query: &'a Query, sort: Sort) -> Result<SearchPlan<'a>, BackendError> {
        let folders: usize = query
            .filters()
            .map(|(filter, _)| match filter {
                Filter::In(scopes) => scopes.len().max(1),
                _ => 0,
            })
            .sum();
        if folders > MAX_FOLDER_FILTERS {
            return Err(BackendError::Failed("too many folder filters".into()));
        }
        let text = TextMatcher::new(query);
        let sort = match sort {
            Sort::Relevance if !text.has_required() => Sort::Modified,
            sort => sort,
        };
        Ok(SearchPlan { text, query, sort })
    }

    pub(crate) fn sort(&self) -> Sort {
        self.sort
    }

    pub(crate) fn has_text(&self) -> bool {
        self.text.has_required()
    }

    /// The folders on this volume that `in:` filters name.
    pub(crate) fn scopes(
        &self,
        index: &Index,
        root: &str,
        limits: SearchLimits<'_>,
    ) -> Result<Vec<usize>, BackendError> {
        let mut found = Vec::new();
        for (filter, _) in self.query.filters() {
            if let Filter::In(scopes) = filter {
                found.extend(ResolvedScope::new(index, root, scopes, limits)?.entries);
            }
        }
        Ok(found)
    }

    /// The best `limit` matches of one volume that aren't below a hidden folder, best first.
    pub(crate) fn run(
        &self,
        index: &Index,
        root: &str,
        pass: Pass,
        limit: usize,
        hidden: &HashSet<FileId>,
        limits: SearchLimits<'_>,
    ) -> Result<FoundPage, BackendError> {
        if hidden.contains(&index.root()) {
            return Ok(FoundPage::default());
        }
        let volume = VolumeSearch {
            plan: self,
            index,
            filters: self.compile_filters(index, root, limits)?,
            folders: FolderCache::new(index.slots()),
            hidden,
            limits,
        };
        volume.scan(limit, |chunk, emit| match pass {
            Pass::Exact => volume.exact_chunk(chunk, emit),
            Pass::Fuzzy => volume.fuzzy_chunk(chunk, emit),
        })
    }

    fn compile_filters(
        &self,
        index: &Index,
        root: &str,
        limits: SearchLimits<'_>,
    ) -> Result<Vec<(CompiledFilter<'a>, bool)>, BackendError> {
        let mut folder_bit = 0;
        self.query
            .filters()
            .map(|(filter, negated)| {
                let compiled = match filter {
                    Filter::Ext(exts) => {
                        CompiledFilter::ext(index, exts.iter().map(String::as_str), false)
                    }
                    Filter::Kind(kinds) => CompiledFilter::ext(
                        index,
                        kinds.iter().flat_map(|kind| kind.extensions()).copied(),
                        kinds.contains(&Kind::Folder),
                    ),
                    Filter::Size(ranges) => CompiledFilter::Size(ranges),
                    Filter::Modified(ranges) => CompiledFilter::Modified(ranges),
                    Filter::In(scopes) => {
                        let bit = 1u32 << folder_bit;
                        folder_bit += 1;
                        CompiledFilter::Folder {
                            bit,
                            scope: ResolvedScope::new(index, root, scopes, limits)?,
                        }
                    }
                };
                Ok((compiled, negated))
            })
            .collect()
    }
}

enum CompiledFilter<'a> {
    Ext {
        ids: Vec<bool>,
        exts: Vec<&'a str>,
        folders: bool,
    },
    Size(&'a [SizeRange]),
    Modified(&'a [TimeRange]),
    Folder {
        bit: u32,
        scope: ResolvedScope,
    },
}

impl<'a> CompiledFilter<'a> {
    fn ext(index: &Index, exts: impl Iterator<Item = &'a str>, folders: bool) -> Self {
        let exts: Vec<&str> = exts.collect();
        let mut ids = vec![false; index.extensions.len() + 1];
        for ext in &exts {
            if let Some(id) = index.extensions.id(ext.as_bytes()) {
                ids[usize::from(id)] = true;
            }
        }
        CompiledFilter::Ext { ids, exts, folders }
    }

    fn matches(&self, index: &Index, entry: usize) -> bool {
        let flags = index.flags[entry];
        let is_dir = flags & DIRECTORY != 0;
        let known = flags & HAS_METADATA != 0;
        match self {
            CompiledFilter::Ext { folders, .. } if is_dir => *folders,
            CompiledFilter::Ext { ids, exts, .. } => match index.ext[entry] {
                OTHER_EXTENSION => extension(index.folded_name(entry))
                    .is_some_and(|ext| exts.iter().any(|e| e.as_bytes() == ext)),
                id => ids[usize::from(id)],
            },
            CompiledFilter::Size(ranges) => {
                known && !is_dir && ranges.iter().any(|r| r.contains(index.size[entry]))
            }
            CompiledFilter::Modified(ranges) => {
                let time = i64::from(index.modified[entry]);
                known && ranges.iter().any(|r| r.contains(time))
            }
            CompiledFilter::Folder { .. } => true,
        }
    }
}

/// The folders of one `in:` filter that exist on this volume.
struct ResolvedScope {
    everything: bool,
    entries: Vec<usize>,
}

impl ResolvedScope {
    fn new(
        index: &Index,
        root: &str,
        scopes: &[Scope],
        limits: SearchLimits<'_>,
    ) -> Result<ResolvedScope, BackendError> {
        let root = fold::fold(root.as_bytes());
        let root = trim_separator(&root);
        let mut resolved = ResolvedScope {
            everything: false,
            entries: Vec::new(),
        };
        for scope in scopes {
            limits.check()?;
            let path = fold::fold(scope.path.as_bytes());
            let path = trim_separator(&path);
            if starts_with_folder(root, path) {
                resolved.everything = true;
            } else if starts_with_folder(path, root) {
                let parts: Vec<&[u8]> = path[root.len()..]
                    .split(|&b| is_separator(b))
                    .filter(|part| !part.is_empty())
                    .collect();
                resolved.entries.extend(find_folders(index, &parts));
            }
        }
        Ok(resolved)
    }
}

fn is_separator(b: u8) -> bool {
    b == b'\\' || b == b'/'
}

fn trim_separator(path: &[u8]) -> &[u8] {
    match path {
        [rest @ .., last] if is_separator(*last) => rest,
        _ => path,
    }
}

/// Whether `folder` equals `path` or contains it.
fn starts_with_folder(path: &[u8], folder: &[u8]) -> bool {
    path.strip_prefix(folder)
        .is_some_and(|rest| rest.first().is_none_or(|&b| is_separator(b)))
}

fn find_folders(index: &Index, parts: &[&[u8]]) -> Vec<usize> {
    let Some((last, ancestors)) = parts.split_last() else {
        return Vec::new();
    };
    let needle = [last, &[0][..]].concat();
    let finder = Finder::new(&needle);
    let mut found = Vec::new();
    for at in finder.find_iter(&index.folded) {
        let Ok(entry) = index.folded_start.binary_search(&(at as u32)) else {
            continue;
        };
        if index.is_live(entry) && index.is_dir(entry) && has_ancestors(index, entry, ancestors) {
            found.push(entry);
        }
    }
    found
}

/// The folders below `Users`, which are private more often than any others.
pub(crate) fn user_folders(index: &Index) -> Vec<usize> {
    let folders_in = |parent: FileId| {
        (0..index.slots()).filter(move |&entry| {
            index.parent[entry] == parent.record && index.is_live(entry) && index.is_dir(entry)
        })
    };
    folders_in(index.root())
        .find(|&entry| index.folded_name(entry) == b"users")
        .map(|users| folders_in(index.id(users)).take(MAX_USER_FOLDERS).collect())
        .unwrap_or_default()
}

fn has_ancestors(index: &Index, entry: usize, ancestors: &[&[u8]]) -> bool {
    let mut current = entry;
    for name in ancestors.iter().rev() {
        match index.parent_entry(current) {
            Parent::Entry(parent) if index.folded_name(parent) == *name => current = parent,
            _ => return false,
        }
    }
    index.parent_entry(current) == Parent::Root
}

struct VolumeSearch<'a, 'q> {
    plan: &'a SearchPlan<'q>,
    index: &'a Index,
    filters: Vec<(CompiledFilter<'q>, bool)>,
    folders: FolderCache,
    hidden: &'a HashSet<FileId>,
    limits: SearchLimits<'a>,
}

impl VolumeSearch<'_, '_> {
    fn scan(
        &self,
        limit: usize,
        run: impl Fn(std::ops::Range<usize>, &mut dyn FnMut(Found)) + Sync,
    ) -> Result<FoundPage, BackendError> {
        let slots = self.index.slots();
        let start = || {
            let order = |a: &Found, b: &Found| compare(self.index, self.plan.sort, a, b);
            (Top::new(limit, order), 0)
        };
        let (best, matched) = (0..slots.div_ceil(CHUNK))
            .into_par_iter()
            .try_fold(start, |(mut top, mut matched), chunk| {
                self.limits.check()?;
                let first = chunk * CHUNK;
                run(first..(first + CHUNK).min(slots), &mut |found| {
                    matched += 1;
                    top.push(found);
                });
                Ok::<_, BackendError>((top, matched))
            })
            .try_reduce(start, |a, b| Ok((a.0.merge(b.0), a.1 + b.1)))?;
        Ok(FoundPage {
            items: best.into_sorted(),
            matched,
        })
    }

    fn exact_chunk(&self, chunk: std::ops::Range<usize>, emit: &mut dyn FnMut(Found)) {
        let mut scratch = Vec::new();
        let anchor = match self.plan.text.anchor() {
            Some(anchor) if !self.plan.text.needs_kana() => anchor,
            _ => {
                for entry in chunk {
                    self.exact_entry(entry, &mut scratch, emit);
                }
                return;
            }
        };
        let starts = &self.index.folded_start[chunk.start..=chunk.end];
        let end = starts[starts.len() - 1] as usize;
        let mut at = starts[0] as usize;
        let mut offset = 0;
        while let Some(hit) = anchor.find(&self.index.folded[at..end]) {
            let position = (at + hit) as u32;
            offset += gallop(&starts[offset..], position);
            self.exact_entry(chunk.start + offset, &mut scratch, emit);
            offset += 1;
            at = starts[offset] as usize;
        }
    }

    fn exact_entry(&self, entry: usize, scratch: &mut Vec<u8>, emit: &mut dyn FnMut(Found)) {
        if !self.passes_filters(entry) {
            return;
        }
        let name = self.index.folded_name(entry);
        let Some(text) = self.plan.text.classify(name, scratch) else {
            return;
        };
        let Some(place) = self.place(entry) else {
            return;
        };
        let score = if self.plan.text.has_required() {
            score(text, name.len(), place)
        } else {
            place_score(place)
        };
        emit(Found {
            entry: entry as u32,
            score,
        });
    }

    fn fuzzy_chunk(&self, chunk: std::ops::Range<usize>, emit: &mut dyn FnMut(Found)) {
        let mut scratch = Vec::new();
        for entry in chunk {
            if !self.passes_filters(entry) {
                continue;
            }
            let name = self.index.folded_name(entry);
            let Some(text) = self.plan.text.classify_fuzzy(name, &mut scratch) else {
                continue;
            };
            if let Some(place) = self.place(entry) {
                emit(Found {
                    entry: entry as u32,
                    score: score(text, name.len(), place),
                });
            }
        }
    }

    fn passes_filters(&self, entry: usize) -> bool {
        self.index.is_live(entry)
            && self.filters.iter().all(|(filter, negated)| {
                matches!(filter, CompiledFilter::Folder { .. })
                    || filter.matches(self.index, entry) != *negated
            })
    }

    /// Checks folder filters and that every ancestor exists and isn't hidden. Only accepts what
    /// [`Index::relative_path`] has a path for.
    fn place(&self, entry: usize) -> Option<Placement> {
        let above = self.above(entry)?;
        if usize::from(above.path) + self.index.name(entry).len() >= MAX_PATH {
            return None;
        }
        for (filter, negated) in &self.filters {
            if let CompiledFilter::Folder { bit, scope } = filter {
                let inside =
                    scope.everything || above.scopes & bit != 0 || scope.entries.contains(&entry);
                if inside == *negated {
                    return None;
                }
            }
        }
        Some(Placement {
            depth: above.depth,
            noisy: above.noisy,
        })
    }

    /// Facts inherited from the folders above an entry. `None` if one of them is
    /// missing, hidden or too deep.
    fn above(&self, entry: usize) -> Option<FolderFacts> {
        let mut pending = Vec::new();
        let mut current = entry;
        let mut passed = entry;
        let mut facts = loop {
            match self.index.parent_entry(current) {
                Parent::Root => break Some(FolderFacts::default()),
                Parent::Missing => break None,
                Parent::Entry(folder) => {
                    if let Some(cached) = self.folders.get(folder) {
                        break cached;
                    }
                    // Folders that seem to be inside each other never lead to the root.
                    if folder == passed {
                        break None;
                    }
                    if pending.len().is_power_of_two() {
                        passed = folder;
                    }
                    pending.push(folder);
                    current = folder;
                }
            }
        };
        for folder in pending.into_iter().rev() {
            facts = facts.and_then(|above| self.enter(above, folder));
            self.folders.set(folder, facts);
        }
        facts
    }

    fn enter(&self, above: FolderFacts, folder: usize) -> Option<FolderFacts> {
        if !self.hidden.is_empty() && self.hidden.contains(&self.index.id(folder)) {
            return None;
        }
        let scopes = self
            .filters
            .iter()
            .filter_map(|(filter, _)| match filter {
                CompiledFilter::Folder { bit, scope } if scope.entries.contains(&folder) => {
                    Some(*bit)
                }
                _ => None,
            })
            .fold(above.scopes, |all, bit| all | bit);
        let path = usize::from(above.path) + self.index.name(folder).len() + 1;
        let name = self.index.folded_name(folder);
        Some(FolderFacts {
            depth: above.depth.checked_add(1)?,
            path: u16::try_from(path).ok().filter(|_| path < MAX_PATH)?,
            noisy: above.noisy || is_noisy_folder(name, above.depth == 0),
            scopes,
        })
    }
}

/// How many leading starts are at or before `position`, minus one. Fast for nearby answers.
fn gallop(starts: &[u32], position: u32) -> usize {
    let mut step = 1;
    while step < starts.len() && starts[step] <= position {
        step *= 2;
    }
    let low = step / 2;
    let high = step.min(starts.len());
    low + starts[low..high].partition_point(|&start| start <= position) - 1
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
struct FolderFacts {
    /// Up to [`MAX_DEPTH`].
    depth: u8,
    /// Length of the path up to what is in the folder.
    path: u16,
    noisy: bool,
    scopes: u32,
}

/// Memoizes [`FolderFacts`] per folder for one search. Racing writers store equal values.
struct FolderCache(Vec<AtomicU64>);

const _: () = assert!(MAX_DEPTH == u8::MAX as usize && MAX_PATH <= u16::MAX as usize);

const KNOWN: u64 = 1;
const REACHABLE: u64 = 1 << 1;
const NOISY: u64 = 1 << 2;

impl FolderCache {
    fn new(slots: usize) -> FolderCache {
        FolderCache((0..slots).map(|_| AtomicU64::new(0)).collect())
    }

    fn get(&self, folder: usize) -> Option<Option<FolderFacts>> {
        let bits = self.0[folder].load(atomic::Ordering::Relaxed);
        (bits & KNOWN != 0).then(|| {
            (bits & REACHABLE != 0).then_some(FolderFacts {
                depth: (bits >> 8) as u8,
                path: (bits >> 16) as u16,
                noisy: bits & NOISY != 0,
                scopes: (bits >> 32) as u32,
            })
        })
    }

    fn set(&self, folder: usize, facts: Option<FolderFacts>) {
        let bits = facts.map_or(KNOWN, |facts| {
            KNOWN
                | REACHABLE
                | if facts.noisy { NOISY } else { 0 }
                | u64::from(facts.depth) << 8
                | u64::from(facts.path) << 16
                | u64::from(facts.scopes) << 32
        });
        self.0[folder].store(bits, atomic::Ordering::Relaxed);
    }
}

pub(crate) fn compare(index: &Index, sort: Sort, a: &Found, b: &Found) -> Ordering {
    let (left, right) = (a.entry as usize, b.entry as usize);
    let newest = || index.modified[right].cmp(&index.modified[left]);
    let name = || index.folded_name(left).cmp(index.folded_name(right));
    let primary = match sort {
        Sort::Relevance => b.score.cmp(&a.score).then_with(newest),
        Sort::Modified => newest(),
        Sort::Size => index.size[right].cmp(&index.size[left]),
        Sort::Name => Ordering::Equal,
    };
    primary.then_with(name).then_with(|| left.cmp(&right))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gallop_finds_the_containing_slot() {
        let starts: Vec<u32> = (0..100).map(|i| i * 10).collect();
        for position in 0..990 {
            assert_eq!(
                gallop(&starts, position),
                position as usize / 10,
                "{position}"
            );
        }
    }
}
