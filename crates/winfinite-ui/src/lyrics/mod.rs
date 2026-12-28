//! Words that belong to a song, line by line.

mod finder;
mod folder;
mod online;
mod song;

pub use finder::{Finder, Sources};
pub use song::Asked;

use std::sync::Arc;
use std::time::Duration;

/// In bytes. Real files have a few thousand.
const LARGEST: usize = 256 << 10;
const MOST_LINES: usize = 2000;
const LONGEST_LINE: usize = 300;
/// In bytes, as in `<00:12.345>` with some room.
const LONGEST_TAG: usize = 16;
/// Longer than any song.
const MOST_MINUTES: u32 = 24 * 60;
const LONGEST_OFFSET: i64 = 60 * 60 * 1000;

/// Lines with their times, sorted by them. An empty line is a pause.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Lyrics(Arc<[(Duration, String)]>);

impl Lyrics {
    /// Reads the LRC format. Nothing if no line has both words and a time.
    pub fn parse(text: &str) -> Option<Lyrics> {
        if text.len() > LARGEST {
            return None;
        }
        let mut lines = Vec::new();
        let mut offset = 0;
        for line in text.trim_start_matches('\u{feff}').split(['\n', '\r']) {
            let (times, words) = times_of(line);
            if times.is_empty() {
                offset = offset_of(words).unwrap_or(offset);
                continue;
            }
            let words = clean(&without_word_times(words));
            let room = MOST_LINES - lines.len();
            lines.extend(
                times
                    .into_iter()
                    .take(room)
                    .map(|time| (time, words.clone())),
            );
        }
        if lines.iter().all(|(_, words)| words.is_empty()) {
            return None;
        }
        for (time, _) in &mut lines {
            *time = moved(*time, offset);
        }
        lines.sort_by_key(|(time, _)| *time);
        Some(Lyrics(lines.into()))
    }

    /// The line that is sung at this time. Nothing before the first one. Of several lines with
    /// the same time, such as a translation, it is the first.
    pub fn at(&self, position: Duration) -> Option<usize> {
        let sung = self.0.partition_point(|(time, _)| *time <= position);
        let (time, _) = self.0.get(sung.checked_sub(1)?)?;
        Some(self.0.partition_point(|(earlier, _)| earlier < time))
    }

    pub fn line(&self, index: usize) -> Option<&str> {
        self.0.get(index).map(|(_, words)| words.as_str())
    }

    /// When `at` gives another answer than at this position. Lines after the end never come.
    pub fn next_change(&self, position: Duration, end: Duration) -> Option<Duration> {
        let next = self.0.partition_point(|(time, _)| *time <= position);
        let time = self.0.get(next).map(|(time, _)| *time);
        time.filter(|time| *time <= end)
    }
}

/// The times at the start of a line, and what follows them.
fn times_of(line: &str) -> (Vec<Duration>, &str) {
    let mut times = Vec::new();
    let mut rest = line.trim_start();
    while let Some((time, after)) =
        enclosed(rest, '[', ']').and_then(|(inside, after)| Some((time_of(inside)?, after)))
    {
        times.push(time);
        rest = after.trim_start();
    }
    (times, rest)
}

/// What stands in brackets at the start of a text, and what follows them.
fn enclosed(text: &str, open: char, close: char) -> Option<(&str, &str)> {
    text.strip_prefix(open)?.split_once(close)
}

/// Reads `mm:ss`, `mm:ss.xx` and `mm:ss.xxx`. Some programs write a colon instead of the point.
fn time_of(text: &str) -> Option<Duration> {
    let (minutes, rest) = text.trim().split_once(':')?;
    let (seconds, part) = rest.split_once(['.', ':']).unwrap_or((rest, "0"));
    let minutes = number(minutes).filter(|minutes| *minutes <= MOST_MINUTES)?;
    let seconds = number(seconds).filter(|seconds| *seconds < 60)?;
    let digits = part.len() as u32;
    let part = number(part).filter(|_| digits <= 3)? * 10_u32.pow(3 - digits);
    Some(Duration::from_millis(
        u64::from(minutes) * 60_000 + u64::from(seconds) * 1000 + u64::from(part),
    ))
}

/// Unlike `parse`, this takes no signs.
fn number(text: &str) -> Option<u32> {
    let is_number = text.bytes().all(|letter| letter.is_ascii_digit());
    is_number.then(|| text.parse().ok())?
}

/// How many milliseconds earlier the lines appear than their times say.
fn offset_of(line: &str) -> Option<i64> {
    let (name, value) = enclosed(line, '[', ']')?.0.split_once(':')?;
    let value = value.trim().parse().ok()?;
    let is_offset = name.trim().eq_ignore_ascii_case("offset")
        && (-LONGEST_OFFSET..=LONGEST_OFFSET).contains(&value);
    is_offset.then_some(value)
}

fn moved(time: Duration, offset: i64) -> Duration {
    let by = Duration::from_millis(offset.unsigned_abs());
    if offset > 0 {
        time.saturating_sub(by)
    } else {
        time.saturating_add(by)
    }
}

/// Some files say when each word is sung, as in `<00:12.34>`.
fn without_word_times(line: &str) -> String {
    let mut words = String::with_capacity(line.len());
    let mut rest = line;
    while let Some(start) = rest.find('<') {
        let (before, tag) = rest.split_at(start);
        words.push_str(before);
        // Looking further would take ages in a file full of these signs.
        let end = tag
            .bytes()
            .take(LONGEST_TAG)
            .position(|letter| letter == b'>');
        let time = end.filter(|end| time_of(&tag[1..*end]).is_some());
        rest = if let Some(end) = time {
            &tag[end + 1..]
        } else {
            words.push('<');
            &tag[1..]
        };
    }
    words.push_str(rest);
    words
}

/// Keeps a text on one line and in its own order.
fn clean(text: &str) -> String {
    let turns = |letter: char| matches!(letter, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.trim()
        .chars()
        .map(|letter| if letter.is_whitespace() { ' ' } else { letter })
        .filter(|letter| !letter.is_control() && !turns(*letter))
        .take(LONGEST_LINE)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn millis(millis: u64) -> Duration {
        Duration::from_millis(millis)
    }

    fn lines(text: &str) -> Vec<(u64, String)> {
        let lyrics = Lyrics::parse(text).unwrap();
        let lines = lyrics.0.iter();
        lines
            .map(|(time, words)| (time.as_millis() as u64, words.clone()))
            .collect()
    }

    fn line(time: u64, words: &str) -> (u64, String) {
        (time, words.to_owned())
    }

    #[test]
    fn all_ways_to_write_a_time_are_read() {
        let text = "[00:01]one\n[00:02.5]two\n[00:03.25]three\n[00:04.125]four\n[1:05:50]five\n\
                    [ 100:00.00 ] six";
        let expected = [
            line(1000, "one"),
            line(2500, "two"),
            line(3250, "three"),
            line(4125, "four"),
            line(65_500, "five"),
            line(6_000_000, "six"),
        ];
        assert_eq!(lines(text), expected);
        for wrong in [
            "00:60",
            "0:1.1234",
            "+1:00",
            "a:b",
            "1",
            "9999999999:00",
            "2000:00",
            ":",
            "",
        ] {
            assert_eq!(time_of(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn files_from_windows_and_other_tags_are_read() {
        let text = "\u{feff}[ar:Someone]\r\n[ti:Something]\r\n[length: 03:20]\r\n\r\n\
                    [00:02.00]later\r\n[00:01.00] first \r\nwithout a time\r\n[00:03.00]\r\n";
        let expected = [line(1000, "first"), line(2000, "later"), line(3000, "")];
        assert_eq!(lines(text), expected);
    }

    #[test]
    fn a_line_can_be_sung_several_times() {
        let text = "[00:05.00][00:01.00] [00:09.00]again\n[00:07.00][Everyone] other";
        let expected = [
            line(1000, "again"),
            line(5000, "again"),
            line(7000, "[Everyone] other"),
            line(9000, "again"),
        ];
        assert_eq!(lines(text), expected);
    }

    #[test]
    fn the_offset_moves_all_lines() {
        let text = "[00:01.00]one\n[offset:+500]\n[00:00.20]two";
        assert_eq!(lines(text), [line(0, "two"), line(500, "one")]);
        assert_eq!(lines("[Offset: -250]\n[00:01.00]one"), [line(1250, "one")]);
        for wrong in ["9223372036854775807", "-9223372036854775808", "x", ""] {
            let text = format!("[offset:{wrong}]\n[00:01.00]one");
            assert_eq!(lines(&text), [line(1000, "one")]);
        }
    }

    #[test]
    fn times_of_single_words_are_removed() {
        let text = "[00:01.00]<00:01.00>you <00:01.50>and <00:02.00>me <3 <b> <";
        assert_eq!(lines(text), [line(1000, "you and me <3 <b> <")]);
    }

    #[test]
    fn nothing_but_words_with_times_counts() {
        for text in [
            "",
            "just words",
            "[ar:Someone]",
            "[00:01.00]\n[00:02.00] \n",
        ] {
            assert_eq!(Lyrics::parse(text), None, "{text}");
        }
    }

    #[test]
    fn contents_are_limited_and_cleaned() {
        let text = format!("[00:01.00]a\u{202e}b\tc\u{7}{}", "d".repeat(1000));
        let words = lines(&text).remove(0).1;
        assert!(words.starts_with("ab cd"));
        assert_eq!(words.chars().count(), LONGEST_LINE);
        assert_eq!(lines(&"[00:01.00]a\n".repeat(5000)).len(), MOST_LINES);
        let many_times = format!("{}a", "[00:01.00]".repeat(5000));
        assert_eq!(lines(&many_times).len(), MOST_LINES);
        assert_eq!(Lyrics::parse(&"[00:01.00]a\n".repeat(50_000)), None);
    }

    #[test]
    fn hostile_files_take_no_time() {
        let started = std::time::Instant::now();
        for sign in ["<", "[", "<0:01", "[0:01]", ">", "[0:01"] {
            let text = format!("[00:01.00]{}>", sign.repeat(LARGEST / sign.len() - 20));
            assert!(text.len() < LARGEST);
            Lyrics::parse(&text);
        }
        assert!(started.elapsed() < millis(1000), "{:?}", started.elapsed());
    }

    #[test]
    fn the_right_line_is_found() {
        let text = "[00:01.00]one\n[00:02.00]two\n[00:02.00]zwei\n[00:03.00]three";
        let lyrics = Lyrics::parse(text).unwrap();
        let at = |time| {
            (
                lyrics.at(millis(time)),
                lyrics.next_change(millis(time), Duration::MAX),
            )
        };
        assert_eq!(at(0), (None, Some(millis(1000))));
        assert_eq!(at(1000), (Some(0), Some(millis(2000))));
        assert_eq!(at(1999), (Some(0), Some(millis(2000))));
        assert_eq!(at(2000), (Some(1), Some(millis(3000))));
        assert_eq!(at(3000), (Some(3), None));
        assert_eq!(at(u64::MAX), (Some(3), None));
        let until = |end| lyrics.next_change(millis(1000), millis(end));
        assert_eq!((until(1999), until(2000)), (None, Some(millis(2000))));
        assert_eq!(lyrics.line(2), Some("zwei"));
        assert_eq!(lyrics.line(4), None);
    }

    proptest! {
        #[test]
        fn any_text_is_survived(text in r"([\[<]?[0-9]{0,3}[:.]?[0-9]{0,3}[\]>]?\PC{0,3}[\r\n]?){0,40}") {
            check(&text)?;
        }

        #[test]
        fn anything_is_survived(text in any::<String>(), position in any::<u64>()) {
            check(&text)?;
            check(&format!("[00:01.00]{text}"))?;
            if let Some(lyrics) = Lyrics::parse(&format!("[offset:{position}][00:01.00]{text}")) {
                lyrics.at(millis(position));
            }
        }

        #[test]
        fn times_are_read_as_written(minutes in 0..1000_u32, seconds in 0..60_u32, part in 0..1000_u32) {
            let time = time_of(&format!("{minutes:02}:{seconds:02}.{part:03}"));
            let expected = u64::from((minutes * 60 + seconds) * 1000 + part);
            prop_assert_eq!(time, Some(millis(expected)));
        }
    }

    fn check(text: &str) -> Result<(), TestCaseError> {
        let Some(lyrics) = Lyrics::parse(text) else {
            return Ok(());
        };
        let mut position = Duration::ZERO;
        while let Some(next) = lyrics.next_change(position, Duration::MAX) {
            prop_assert!(next > position);
            let before = lyrics.at(position);
            position = next;
            let index = lyrics.at(position);
            prop_assert!(index > before);
            prop_assert!(lyrics.line(index.unwrap()).is_some());
        }
        Ok(())
    }
}
