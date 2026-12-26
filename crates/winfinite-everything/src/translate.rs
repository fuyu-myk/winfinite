//! Turns a query into Everything's search syntax.

use std::ops::RangeInclusive;
use winfinite_core::fold::fold;
use winfinite_core::query::{Filter, Query, SizeRange, Term, TimeRange};
use winfinite_core::time::filetime_from_unix;

/// Characters that never occur in a Windows file name. Without them, quoted text has no special
/// meaning to Everything.
const NOT_IN_NAMES: [char; 9] = ['\\', '/', ':', '*', '?', '"', '<', '>', '|'];

/// `None` means that no file can match.
pub fn translate(query: &Query) -> Option<String> {
    let mut parts = Vec::new();
    for node in &query.nodes {
        let part = match &node.term {
            Term::Text { text, .. } if text.contains(NOT_IN_NAMES) => {
                if node.negated {
                    continue;
                }
                return None;
            }
            Term::Text { text, .. } => name_term(text, query.fold_kana),
            Term::Filter(filter) => translate_filter(filter)?,
        };
        parts.push(match (&node.term, node.negated) {
            (_, false) => part,
            // A negated size also matches folders, which have no size of their own.
            (Term::Filter(Filter::Size(_)), true) => format!("<folder:|!{part}>"),
            (_, true) => format!("!{part}"),
        });
    }
    Some(parts.join(" "))
}

/// A narrower search for names that start with the first word, so that the best matches are found
/// even when there are more results than Everything is asked for.
pub fn translate_prefix(query: &Query) -> Option<String> {
    let (first, _) = query.texts().find(|(_, negated)| !negated)?;
    let all = translate(query)?;
    Some(format!("startwith:{} {all}", quote(first)))
}

fn name_term(text: &str, fold_kana: bool) -> String {
    let mut forms = vec![text.to_owned()];
    if !text.is_ascii() {
        let folded = String::from_utf8(fold(text.as_bytes())).unwrap_or_default();
        if fold_kana {
            forms.push(shift_kana(&folded, 'ぁ'..='ゖ', 'ァ'));
            forms.push(shift_kana(&folded, 'ァ'..='ヶ', 'ぁ'));
        }
        forms.push(folded);
    }
    forms.sort();
    forms.dedup();
    any_of(forms.iter().map(|form| quote(form)))
}

fn shift_kana(text: &str, from: RangeInclusive<char>, to: char) -> String {
    let start = *from.start() as u32;
    text.chars()
        .map(|c| match from.contains(&c) {
            true => char::from_u32(c as u32 - start + to as u32).unwrap_or(c),
            false => c,
        })
        .collect()
}

fn translate_filter(filter: &Filter) -> Option<String> {
    Some(match filter {
        Filter::Ext(exts) => extensions(exts.iter().map(String::as_str))?,
        Filter::Kind(kinds) => {
            let folders = kinds
                .iter()
                .any(|kind| kind.extensions().is_empty())
                .then(|| "folder:".to_owned());
            let files = extensions(kinds.iter().flat_map(|kind| kind.extensions()).copied());
            any_of(files.into_iter().chain(folders))
        }
        Filter::In(scopes) => any_of(
            scopes
                .iter()
                .map(|scope| format!("path:{}", quote(scope.path.trim_end_matches('\\')))),
        ),
        Filter::Size(ranges) => any_of(ranges.iter().map(size)),
        Filter::Modified(ranges) => any_of(ranges.iter().map(modified)),
    })
}

fn extensions<'a>(exts: impl Iterator<Item = &'a str>) -> Option<String> {
    let plain = |ext: &str| {
        ext.chars()
            .all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '+'))
    };
    let (listed, quoted): (Vec<&str>, Vec<&str>) = exts.partition(|ext| plain(ext));
    let list = (!listed.is_empty()).then(|| format!("ext:{}", listed.join(";")));
    let endings = quoted.iter().map(|ext| quote(&format!(".{ext}")));
    let all: Vec<String> = list.into_iter().chain(endings).collect();
    (!all.is_empty()).then(|| any_of(all))
}

fn size(range: &SizeRange) -> String {
    match (range.min, range.max) {
        (min, u64::MAX) => format!("size:>={min}"),
        (0, max) => format!("size:<={max}"),
        (min, max) => format!("<size:>={min} size:<={max}>"),
    }
}

fn modified(range: &TimeRange) -> String {
    let start = filetime_from_unix(range.start);
    let end = filetime_from_unix(range.end);
    format!("<dm:>={start} dm:<{end}>")
}

fn any_of(parts: impl IntoIterator<Item = String>) -> String {
    let parts: Vec<String> = parts.into_iter().collect();
    match parts.as_slice() {
        [only] => only.clone(),
        _ => format!("<{}>", parts.join("|")),
    }
}

fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('"', ""))
}
