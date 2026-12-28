//! Tells whether two names mean the same song.

use std::time::Duration;

/// In bytes. Anything longer is no name.
const LONGEST_NAME: usize = 1000;

/// A song as the program that plays it describes it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// Zero if it isn't known.
    pub length: Duration,
}

/// A name without case, punctuation and remarks. The same for most ways to write one song.
pub fn key(name: &str) -> String {
    let letters = |name: &str| -> String {
        let letters = name.chars().filter(|letter| letter.is_alphanumeric());
        letters.flat_map(char::to_lowercase).collect()
    };
    let key = letters(&without_remarks(name));
    if key.is_empty() {
        // Some names are nothing but punctuation.
        name.split_whitespace().collect()
    } else {
        key
    }
}

/// A name without remarks such as "(Remastered 2011)" or "feat. Someone". They differ from
/// program to program, although the words and their times are the same.
pub fn without_remarks(name: &str) -> String {
    let name = &name[..name.floor_char_boundary(LONGEST_NAME)];
    let mut rest = name;
    let mut kept = String::with_capacity(name.len());
    while let Some(start) = rest.find(['(', '[']) {
        let (before, group) = rest.split_at(start);
        kept.push_str(before);
        let close = if group.starts_with('(') { ')' } else { ']' };
        let end = group.find(close).map(|end| end + 1);
        let (group, after) = group.split_at(end.unwrap_or(1));
        if end.is_none() || !is_remark(group) {
            kept.push_str(group);
        }
        rest = after;
    }
    kept.push_str(rest);
    let mut name = kept.as_str();
    while let Some((before, _)) = name.rsplit_once(" - ").filter(|(_, last)| is_remark(last)) {
        name = before;
    }
    let words = name.split_whitespace().enumerate();
    let words = words.take_while(|(index, word)| *index == 0 || !starts_guests(word));
    words.map(|(_, word)| word).collect::<Vec<_>>().join(" ")
}

fn starts_guests(word: &str) -> bool {
    ["feat.", "feat", "ft.", "ft", "featuring"]
        .iter()
        .any(|start| word.eq_ignore_ascii_case(start))
}

fn is_remark(text: &str) -> bool {
    const REMARKS: [&str; 10] = [
        "album version",
        "bonus track",
        "explicit",
        "lyric video",
        "lyrics",
        "official audio",
        "official lyric video",
        "official music video",
        "official video",
        "single version",
    ];
    let text = text.to_lowercase();
    let words: Vec<&str> = text
        .split(|letter: char| !letter.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .collect();
    let names_guests = |word: &&str| starts_guests(word) || *word == "with";
    words.first().is_some_and(names_guests)
        || words.iter().any(|word| word.starts_with("remaster"))
        || REMARKS.contains(&words.join(" ").as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remarks_make_no_difference() {
        for same in [
            "Some Song",
            "some  song!",
            "Some Song (Remastered 2011)",
            "Some Song - 2011 Remaster",
            "Some Song - Single Version - Remastered",
            "Some Song (feat. Someone) [Explicit]",
            "Some Song ft. Someone & Others",
            "Some Song (with Someone)",
            "Some Song (Official Video)",
        ] {
            assert_eq!(key(same), "somesong", "{same}");
        }
    }

    #[test]
    fn other_recordings_stay_different() {
        for other in [
            "Some Song (Live)",
            "Some Song - Acoustic",
            "Some Song (Part 2)",
            "Some Song (Someone Remix)",
        ] {
            assert_ne!(key(other), "somesong", "{other}");
        }
        assert_eq!(without_remarks("Some Song (Live)"), "Some Song (Live)");
    }

    #[test]
    fn unusual_names_keep_a_key() {
        assert_eq!(key("???"), "???");
        assert_eq!(key("(Remastered)"), "(Remastered)");
        assert_eq!(key("Ft."), "ft");
        assert_eq!(key("(half"), "half");
        assert_eq!(key("\u{6b4c}\u{66f2}"), "\u{6b4c}\u{66f2}");
        assert_eq!(key("\u{c9}T\u{c9}"), "\u{e9}t\u{e9}");
        assert_eq!(key(" "), "");
    }

    #[test]
    fn endless_names_are_cut() {
        let started = std::time::Instant::now();
        for sign in ["(", "()", "[(", " - ", "\u{e9}"] {
            assert!(without_remarks(&sign.repeat(1 << 20)).len() <= LONGEST_NAME);
        }
        assert!(started.elapsed() < Duration::from_secs(1));
    }
}
