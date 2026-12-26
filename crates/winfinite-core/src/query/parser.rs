use super::dates::parse_modified;
use super::size::parse_size;
use super::{Filter, FilterKey, Hint, HintKind, Node, Parsed, Query, Scope, Term};
use crate::{FolderResolver, Kind, KnownFolder};
use jiff::Zoned;
use std::ops::Range;

pub const MAX_QUERY_BYTES: usize = 1024;
pub const MAX_NODES: usize = 64;

pub struct ParseContext<'a> {
    pub now: &'a Zoned,
    pub folders: &'a dyn FolderResolver,
    pub fold_kana: bool,
}

/// Never fails. Unfinished or invalid filters become plain text and produce a hint.
pub fn parse(source: &str, context: &ParseContext<'_>) -> Parsed {
    let (text, overflow) = truncate(source);
    let mut nodes = Vec::new();
    let mut hints = Vec::new();
    let mut pos = 0;
    while let Some(token) = next_token(text, pos) {
        pos = token.end;
        if nodes.len() == MAX_NODES {
            hints.push(Hint {
                span: token.start..source.len(),
                kind: HintKind::TooLong,
            });
            break;
        }
        let (node, hint) = parse_token(text, token.clone(), context);
        nodes.push(node);
        hints.extend(hint.map(|kind| Hint { span: token, kind }));
    }
    if let Some(span) = overflow {
        hints.push(Hint {
            span,
            kind: HintKind::TooLong,
        });
    }
    Parsed {
        query: Query {
            nodes,
            fold_kana: context.fold_kana,
        },
        hints,
    }
}

fn truncate(source: &str) -> (&str, Option<Range<usize>>) {
    if source.len() <= MAX_QUERY_BYTES {
        return (source, None);
    }
    let end = source.floor_char_boundary(MAX_QUERY_BYTES);
    (&source[..end], Some(end..source.len()))
}

fn next_token(text: &str, from: usize) -> Option<Range<usize>> {
    let start = from + text[from..].find(|c: char| !c.is_whitespace())?;
    let body = start + usize::from(is_negation(&text[start..]));
    let phrase = text[body..].starts_with('"');
    let mut in_quotes = false;
    for (offset, c) in text[body..].char_indices() {
        match c {
            '"' if phrase && in_quotes => return Some(start..body + offset + 1),
            '"' => in_quotes = !in_quotes,
            c if c.is_whitespace() && !in_quotes => return Some(start..body + offset),
            _ => {}
        }
    }
    Some(start..text.len())
}

fn is_negation(token: &str) -> bool {
    token
        .strip_prefix('-')
        .and_then(|rest| rest.chars().next())
        .is_some_and(|c| !c.is_whitespace() && c != '-')
}

fn parse_token(
    text: &str,
    span: Range<usize>,
    context: &ParseContext<'_>,
) -> (Node, Option<HintKind>) {
    let raw = &text[span.clone()];
    let negated = is_negation(raw);
    let body = if negated { &raw[1..] } else { raw };
    let node = |term| Node {
        span: span.clone(),
        negated,
        term,
    };
    if let Some(rest) = body.strip_prefix('"') {
        let inner = rest.strip_suffix('"').unwrap_or(rest);
        if !inner.trim().is_empty() {
            return (
                node(Term::Text {
                    text: inner.to_owned(),
                    phrase: true,
                }),
                None,
            );
        }
    }
    let plain = || Term::Text {
        text: body.to_owned(),
        phrase: false,
    };
    match body
        .split_once(':')
        .and_then(|(name, value)| Some((FilterKey::from_name(name)?, value)))
    {
        None => (node(plain()), None),
        Some((key, value)) => match parse_filter(key, value, context) {
            Ok(filter) => (node(Term::Filter(filter)), None),
            Err(hint) => (node(plain()), Some(hint)),
        },
    }
}

fn parse_filter(
    key: FilterKey,
    value: &str,
    context: &ParseContext<'_>,
) -> Result<Filter, HintKind> {
    let values = split_values(value)?;
    if values.is_empty() {
        return Err(HintKind::MissingValue(key));
    }
    fn all<T>(
        values: &[String],
        parse: impl Fn(&str) -> Result<T, HintKind>,
    ) -> Result<Vec<T>, HintKind> {
        values.iter().map(|value| parse(value)).collect()
    }
    Ok(match key {
        FilterKey::Ext => Filter::Ext(all(&values, parse_ext)?),
        FilterKey::Kind => Filter::Kind(all(&values, |v| {
            Kind::from_name(v).ok_or(HintKind::UnknownKind)
        })?),
        FilterKey::In => Filter::In(all(&values, |v| parse_scope(v, context.folders))?),
        FilterKey::Size => Filter::Size(all(&values, parse_size)?),
        FilterKey::Modified => Filter::Modified(all(&values, |v| parse_modified(v, context.now))?),
    })
}

/// Splits on commas outside quotes, drops the quotes and skips empty values.
fn split_values(value: &str) -> Result<Vec<String>, HintKind> {
    let mut values = vec![String::new()];
    let mut in_quotes = false;
    for c in value.chars() {
        match (c, values.last_mut()) {
            ('"', _) => in_quotes = !in_quotes,
            (',', _) if !in_quotes => values.push(String::new()),
            (c, Some(last)) => last.push(c),
            (_, None) => {}
        }
    }
    if in_quotes {
        return Err(HintKind::UnclosedQuote);
    }
    values.retain(|value| !value.trim().is_empty());
    Ok(values)
}

fn parse_ext(value: &str) -> Result<String, HintKind> {
    let ext = value.strip_prefix('.').unwrap_or(value);
    let bad = |c: char| c.is_whitespace() || r#"\/:*?"<>|"#.contains(c);
    if ext.is_empty() || ext.contains(bad) {
        return Err(HintKind::BadExtension);
    }
    let folded = crate::fold::fold(ext.as_bytes());
    String::from_utf8(folded).map_err(|_| HintKind::BadExtension)
}

fn parse_scope(value: &str, folders: &dyn FolderResolver) -> Result<Scope, HintKind> {
    if let Some(alias) = KnownFolder::from_alias(value) {
        let path = folders.resolve(alias).ok_or(HintKind::UnknownFolder)?;
        let path = path.to_str().ok_or(HintKind::UnknownFolder)?;
        return Ok(Scope {
            alias: Some(alias),
            path: normalize_path(path).ok_or(HintKind::UnknownFolder)?,
        });
    }
    Ok(Scope {
        alias: None,
        path: normalize_path(value).ok_or(HintKind::UnknownFolder)?,
    })
}

/// Accepts `C:\dir`, `C:`, `\\server\share` and, for development on other systems, `/dir`.
fn normalize_path(path: &str) -> Option<String> {
    if path
        .split(['\\', '/'])
        .any(|part| part == "." || part == "..")
    {
        return None;
    }
    let bytes = path.as_bytes();
    if let [drive, b':', rest @ ..] = bytes {
        if !drive.is_ascii_alphabetic() || !matches!(rest.first(), None | Some(b'\\' | b'/')) {
            return None;
        }
        let tail = path[2..].replace('/', "\\");
        let tail = tail.trim_matches('\\');
        return Some(format!("{}:\\{tail}", drive.to_ascii_uppercase() as char));
    }
    if let Some(rest) = path.strip_prefix(r"\\") {
        let tail = rest.replace('/', "\\");
        let tail = tail.trim_end_matches('\\');
        let named = tail.split('\\').filter(|part| !part.is_empty()).count() >= 2;
        return named.then(|| format!(r"\\{tail}"));
    }
    if path.starts_with('/') {
        return Some(format!("/{}", path.trim_matches('/')));
    }
    None
}
