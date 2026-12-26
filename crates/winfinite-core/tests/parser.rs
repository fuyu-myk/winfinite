use jiff::Zoned;
use proptest::prelude::*;
use std::path::PathBuf;
use winfinite_core::query::{HintKind, MAX_NODES, MAX_QUERY_BYTES};
use winfinite_core::{Filter, FilterKey, Kind, KnownFolder, ParseContext, Parsed, Term, parse};

fn parsed(source: &str) -> Parsed {
    let now: Zoned = "2026-12-26T15:00:00+09:00[Asia/Tokyo]".parse().unwrap();
    let folders = |folder: KnownFolder| match folder {
        KnownFolder::Downloads => Some(PathBuf::from(r"C:\Users\me\Downloads")),
        _ => None,
    };
    parse(
        source,
        &ParseContext {
            now: &now,
            folders: &folders,
            fold_kana: false,
        },
    )
}

fn texts(source: &str) -> Vec<(String, bool, bool)> {
    parsed(source)
        .query
        .nodes
        .into_iter()
        .map(|node| match node.term {
            Term::Text { text, phrase } => (text, phrase, node.negated),
            Term::Filter(filter) => panic!("unexpected filter {filter:?}"),
        })
        .collect()
}

fn filter(source: &str) -> Filter {
    let mut parsed = parsed(source);
    assert_eq!(parsed.hints, [], "{source}");
    match parsed.query.nodes.remove(0).term {
        Term::Filter(filter) => filter,
        Term::Text { text, .. } => panic!("{source} parsed as text {text:?}"),
    }
}

fn hint(source: &str) -> HintKind {
    let parsed = parsed(source);
    assert!(parsed.query.filters().next().is_none(), "{source}");
    parsed.hints[0].kind.clone()
}

#[test]
fn plain_terms_and_phrases() {
    assert_eq!(
        texts(r#"annual "yearly report" -draft -"old copy""#),
        [
            ("annual".into(), false, false),
            ("yearly report".into(), true, false),
            ("draft".into(), false, true),
            ("old copy".into(), true, true),
        ]
    );
    assert_eq!(
        texts("foo-bar - --x"),
        [
            ("foo-bar".into(), false, false),
            ("-".into(), false, false),
            ("--x".into(), false, false),
        ]
    );
    assert_eq!(
        texts(r#""half typed"#),
        [("half typed".into(), true, false)]
    );
    assert_eq!(texts("note:this"), [("note:this".into(), false, false)]);
}

#[test]
fn list_filters() {
    assert_eq!(
        filter("ext:PDF,.docx"),
        Filter::Ext(vec!["pdf".into(), "docx".into()])
    );
    assert_eq!(filter("ext:pdf,"), Filter::Ext(vec!["pdf".into()]));
    assert_eq!(
        filter("Kind:image,Folder"),
        Filter::Kind(vec![Kind::Image, Kind::Folder])
    );
}

#[test]
fn folder_scopes() {
    let path = |source| match filter(source) {
        Filter::In(mut scopes) => scopes.remove(0),
        other => panic!("{other:?}"),
    };
    assert_eq!(path("in:downloads").path, r"C:\Users\me\Downloads");
    assert_eq!(path("in:downloads").alias, Some(KnownFolder::Downloads));
    assert_eq!(path(r#"in:"d:\Work Files\""#).path, r"D:\Work Files");
    assert_eq!(path("in:d:").path, r"D:\");
    assert_eq!(path(r"in:\\nas\share\docs").path, r"\\nas\share\docs");
    assert_eq!(hint("in:nowhere"), HintKind::UnknownFolder);
    assert_eq!(hint("in:music"), HintKind::UnknownFolder);
    assert_eq!(hint(r"in:C:\a\..\b"), HintKind::UnknownFolder);
}

#[test]
fn unfinished_filters_become_text_with_a_hint() {
    assert_eq!(hint("ext:"), HintKind::MissingValue(FilterKey::Ext));
    assert_eq!(hint("kind:imag"), HintKind::UnknownKind);
    assert_eq!(hint("size:>"), HintKind::BadSize);
    assert_eq!(hint("modified:las"), HintKind::BadDate);
    assert_eq!(hint(r#"in:"D:\Work"#), HintKind::UnclosedQuote);
}

#[test]
fn spans_cover_the_whole_token() {
    let source = r#"a -ext:tmp in:"D:\Work Files" b"#;
    let spans: Vec<_> = parsed(source)
        .query
        .nodes
        .iter()
        .map(|node| &source[node.span.clone()])
        .collect();
    assert_eq!(spans, ["a", "-ext:tmp", r#"in:"D:\Work Files""#, "b"]);
}

#[test]
fn long_input_is_capped() {
    let many = "a ".repeat(MAX_NODES + 5);
    let result = parsed(&many);
    assert_eq!(result.query.nodes.len(), MAX_NODES);
    assert_eq!(result.hints[0].kind, HintKind::TooLong);
    let long = "あ".repeat(MAX_QUERY_BYTES);
    assert_eq!(parsed(&long).hints[0].kind, HintKind::TooLong);
}

proptest! {
    #[test]
    fn parser_never_panics_and_spans_are_ordered(source in "\\PC{0,80}") {
        check(&source)?;
    }

    #[test]
    fn filter_like_input_never_panics(
        source in r#"(-?(ext|kind|in|size|modified):?["<>=.,\-0-9a-zA-Z:\\/ ]{0,14} ?){0,6}"#
    ) {
        check(&source)?;
    }
}

fn check(source: &str) -> Result<(), TestCaseError> {
    let parsed = parsed(source);
    let mut end = 0;
    for node in &parsed.query.nodes {
        prop_assert!(node.span.start >= end && node.span.start < node.span.end);
        prop_assert!(source.get(node.span.clone()).is_some());
        end = node.span.end;
    }
    prop_assert!(end <= source.len());
    prop_assert!(
        parsed
            .hints
            .iter()
            .all(|hint| source.get(hint.span.clone()).is_some())
    );
    Ok(())
}
