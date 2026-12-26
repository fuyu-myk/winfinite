#![no_main]
use jiff::{Timestamp, tz::TimeZone};
use libfuzzer_sys::fuzz_target;
use winfinite_core::{KnownFolder, ParseContext, parse};

fuzz_target!(|text: &str| {
    let now = Timestamp::UNIX_EPOCH.to_zoned(TimeZone::UTC);
    for fold_kana in [false, true] {
        let context = ParseContext {
            now: &now,
            folders: &|_: KnownFolder| Some(r"C:\Users\me".into()),
            fold_kana,
        };
        let parsed = parse(text, &context);
        for hint in &parsed.hints {
            assert!(text.get(hint.span.clone()).is_some());
        }
    }
});
