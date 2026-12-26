use jiff::Zoned;
use jiff::tz::{TimeZone, offset};
use std::path::PathBuf;
use winfinite_core::{KnownFolder, ParseContext, Query, parse};
use winfinite_everything::translate::{translate, translate_prefix};

fn query(source: &str) -> Query {
    let now: Zoned = "2026-12-26T15:00:00Z[UTC]".parse().unwrap();
    let context = ParseContext {
        now: &now,
        folders: &|_: KnownFolder| Some(PathBuf::from(r"C:\Users\me\Downloads")),
        fold_kana: false,
    };
    parse(source, &context).query
}

fn translated(source: &str) -> String {
    translate(&query(source), &TimeZone::UTC).unwrap()
}

#[test]
fn text_is_always_quoted() {
    assert_eq!(translated("annual report"), r#""annual" "report""#);
    assert_eq!(
        translated(r#""annual report" -draft"#),
        r#""annual report" !"draft""#
    );
    assert_eq!(
        translated("a&b !c (d) regex"),
        r#""a&b" "!c" "(d)" "regex""#
    );
    assert_eq!(translated("ｻｸﾗ"), r#"<"サクラ"|"ｻｸﾗ">"#);
    let kana = Query {
        fold_kana: true,
        ..query("さくら")
    };
    assert_eq!(
        translate(&kana, &TimeZone::UTC).as_deref(),
        Some(r#"<"さくら"|"サクラ">"#)
    );
}

#[test]
fn everything_syntax_in_user_text_is_never_passed_on() {
    for source in [
        "regex:.*",
        "a|b",
        "<x>",
        "*.exe",
        "content:secret",
        r"\windows",
        "a\"b",
    ] {
        assert_eq!(translate(&query(source), &TimeZone::UTC), None, "{source}");
    }
    assert_eq!(translated("report -a|b"), r#""report""#);
}

#[test]
fn filters() {
    assert_eq!(translated("ext:pdf,docx"), "ext:pdf;docx");
    assert_eq!(translated("ext:pdf,a;b"), r#"<ext:pdf|".a;b">"#);
    assert_eq!(translated("kind:folder"), "folder:");
    assert_eq!(
        translated("in:downloads"),
        r#"path:"C:\Users\me\Downloads""#
    );
    assert_eq!(translated(r"in:d:\"), r#"path:"D:""#);
    assert_eq!(translated("size:>=1kb"), "size:>=1024");
    assert_eq!(
        translated("size:1kb..2kb,<=1b"),
        "<<size:>=1024 size:<=2048>|size:<=1>"
    );
    assert_eq!(translated("-size:>=1kb"), "<folder:|!size:>=1024>");
    assert_eq!(
        translated("modified:1970-01-01"),
        "<dm:>=1970-01-01T00:00:00 dm:<1970-01-02T00:00:00>"
    );
    assert_eq!(
        translate(&query("modified:1970-01-01"), &offset(9).to_time_zone()).unwrap(),
        "<dm:>=1970-01-01T09:00:00 dm:<1970-01-02T09:00:00>"
    );
    assert!(translated("kind:archive,folder").ends_with("|folder:>"));
}

#[test]
fn prefix_search_uses_the_first_included_word() {
    assert_eq!(
        translate_prefix(&query("-draft report annual"), &TimeZone::UTC).as_deref(),
        Some(r#"startwith:"report" !"draft" "report" "annual""#)
    );
    assert_eq!(translate_prefix(&query("ext:pdf"), &TimeZone::UTC), None);
}
