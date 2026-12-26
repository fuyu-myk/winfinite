use crate::matcher::{Entry, FilterMatcher, TextMatcher, file_name, folded_path, unix_seconds};
use crate::rank::{FUZZY_BELOW, place_score, placement, score};
use crate::{Query, SearchHit, Sort, wtf8};
use std::cmp::Reverse;

/// Filters, ranks and sorts candidate hits. This is the reference for what a query means.
///
/// Returns at most `limit` hits and whether more matched.
pub fn refine(
    query: &Query,
    hits: impl IntoIterator<Item = SearchHit>,
    sort: Sort,
    limit: usize,
) -> (Vec<SearchHit>, bool) {
    let text = TextMatcher::new(query);
    let filters = FilterMatcher::new(query);
    let candidates: Vec<(SearchHit, Vec<u8>)> = hits
        .into_iter()
        .map(|hit| (folded_path(&hit.path), hit))
        .filter(|(path, hit)| {
            filters.matches(&Entry {
                path,
                is_dir: hit.is_dir,
                size: hit.size,
                modified: unix_seconds(hit),
            })
        })
        .map(|(path, hit)| (hit, path))
        .collect();
    let mut scratch = Vec::new();
    let mut found = Vec::new();
    let mut rest = Vec::new();
    for (hit, path) in candidates {
        let place = placement(&path);
        let name = file_name(&path);
        match text.classify(name, &mut scratch) {
            Some(matched) if text.has_required() => {
                found.push((score(matched, name.len(), place), hit));
            }
            Some(_) => found.push((place_score(place), hit)),
            None => rest.push((hit, path)),
        }
    }
    if found.len() < FUZZY_BELOW.min(limit) {
        for (hit, path) in rest {
            let name = file_name(&path);
            if let Some(matched) = text.classify_fuzzy(name, &mut scratch) {
                found.push((score(matched, name.len(), placement(&path)), hit));
            }
        }
    }
    sort_hits(&mut found, sort, text.has_required());
    let truncated = found.len() > limit;
    let hits = found.into_iter().take(limit).map(|(_, hit)| hit).collect();
    (hits, truncated)
}

/// Relevance breaks ties, and orders searches without text, by newest first.
fn sort_hits(found: &mut [(i32, SearchHit)], sort: Sort, has_text: bool) {
    let name = |hit: &SearchHit| {
        let path = folded_path(&hit.path);
        // Comparing `Path`s would go folder by folder, which depends on the system's separator.
        (file_name(&path).to_vec(), wtf8::from_path(&hit.path))
    };
    match sort {
        Sort::Relevance if has_text => {
            found.sort_by_cached_key(|(score, hit)| {
                (Reverse(*score), Reverse(hit.modified), name(hit))
            });
        }
        Sort::Relevance | Sort::Modified => {
            found.sort_by_cached_key(|(_, hit)| (Reverse(hit.modified), name(hit)));
        }
        Sort::Name => found.sort_by_cached_key(|(_, hit)| name(hit)),
        Sort::Size => found.sort_by_cached_key(|(_, hit)| (Reverse(hit.size), name(hit))),
    }
}
