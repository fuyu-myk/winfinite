//! Lyrics from LRCLIB, a free collection on the internet: <https://lrclib.net/docs>.

use super::Lyrics;
use super::song::{Asked, key, without_remarks};
use serde::Deserialize;
use std::fmt::Write;
use std::time::Duration;

pub const HOST: &str = "lrclib.net";
/// The service refuses anything longer.
const LONGEST: Duration = Duration::from_secs(60 * 60);
/// Recordings of the same length have the same times.
const NEARLY: f64 = 3.0;

/// One song in an answer. Other programs add new parts any time, and all of them can be missing.
#[derive(Debug, Default, Deserialize)]
#[serde(rename_all = "camelCase", default)]
struct Record {
    track_name: Option<String>,
    duration: Option<f64>,
    instrumental: bool,
    synced_lyrics: Option<String>,
}

#[derive(Debug, PartialEq)]
pub enum Found {
    Lyrics(Lyrics),
    /// Nobody sings.
    Instrumental,
    Nothing,
}

/// Whether there is enough to ask for.
pub fn can_ask(asked: &Asked) -> bool {
    !asked.title.is_empty() && !asked.artist.is_empty() && asked.length <= LONGEST
}

/// Asks for exactly this recording.
pub fn exact_path(asked: &Asked) -> String {
    let mut path = path("/api/get", &asked.title, &asked.artist);
    if !asked.album.is_empty() {
        add(&mut path, "&album_name=", &asked.album);
    }
    if let Some(seconds) = seconds(asked) {
        add(&mut path, "&duration=", &seconds.round().to_string());
    }
    path
}

pub fn read_exact(page: &[u8], asked: &Asked) -> serde_json::Result<Found> {
    let record: Record = serde_json::from_slice(page)?;
    let is_other = distance(&record, asked).is_some_and(|distance| distance > NEARLY);
    Ok(if record.instrumental {
        Found::Instrumental
    } else if is_other {
        Found::Nothing
    } else {
        lyrics(&record).map_or(Found::Nothing, Found::Lyrics)
    })
}

/// Asks for all recordings of this song. Without a length, nobody could tell which is right.
pub fn similar_path(asked: &Asked) -> Option<String> {
    seconds(asked)?;
    let title = without_remarks(&asked.title);
    Some(path("/api/search", &title, &without_remarks(&asked.artist)))
}

/// Takes the recording with the most similar length.
pub fn read_similar(page: &[u8], asked: &Asked) -> serde_json::Result<Option<Lyrics>> {
    let records: Vec<Record> = serde_json::from_slice(page)?;
    let title = key(&asked.title);
    let mut near: Vec<(f64, &Record)> = records
        .iter()
        .filter(|record| record.track_name.as_deref().map(key).as_ref() == Some(&title))
        .filter_map(|record| Some((distance(record, asked)?, record)))
        .filter(|(distance, _)| *distance <= NEARLY)
        .collect();
    near.sort_by(|(one, _), (other, _)| one.total_cmp(other));
    Ok(near.iter().find_map(|(_, record)| lyrics(record)))
}

fn lyrics(record: &Record) -> Option<Lyrics> {
    Lyrics::parse(record.synced_lyrics.as_deref()?)
}

fn seconds(asked: &Asked) -> Option<f64> {
    let seconds = asked.length.as_secs_f64();
    (seconds >= 1.0).then_some(seconds)
}

/// How many seconds the lengths differ, if both are known.
fn distance(record: &Record, asked: &Asked) -> Option<f64> {
    Some((record.duration? - seconds(asked)?).abs())
}

fn path(start: &str, title: &str, artist: &str) -> String {
    let mut path = start.to_owned();
    add(&mut path, "?track_name=", title);
    add(&mut path, "&artist_name=", artist);
    path
}

/// Encodes everything that could mean something else in an address.
fn add(path: &mut String, name: &str, value: &str) {
    path.push_str(name);
    for byte in value.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            path.push(char::from(byte));
        } else {
            // Writing to a string can't fail.
            write!(path, "%{byte:02X}").ok();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(length: u64) -> Asked {
        Asked {
            title: "A & B (Remastered 2011)".to_owned(),
            artist: "J\u{fc}/#?".to_owned(),
            album: "Best\r\nof 100%".to_owned(),
            length: Duration::from_millis(length),
        }
    }

    fn found(words: &str) -> Lyrics {
        Lyrics::parse(&format!("[00:01.00]{words}")).unwrap()
    }

    #[test]
    fn everything_in_an_address_is_encoded() {
        let expected = "/api/get?track_name=A%20%26%20B%20%28Remastered%202011%29\
                        &artist_name=J%C3%BC%2F%23%3F&album_name=Best%0D%0Aof%20100%25&duration=101";
        assert_eq!(exact_path(&asked(100_600)), expected);
        let expected = "/api/search?track_name=A%20%26%20B&artist_name=J%C3%BC%2F%23%3F";
        assert_eq!(similar_path(&asked(100_600)).as_deref(), Some(expected));
        let unknown = Asked {
            album: String::new(),
            ..asked(0)
        };
        let expected = "/api/get?track_name=A%20%26%20B%20%28Remastered%202011%29\
                        &artist_name=J%C3%BC%2F%23%3F";
        assert_eq!(exact_path(&unknown), expected);
        assert_eq!(similar_path(&unknown), None);
    }

    #[test]
    fn only_songs_with_names_and_a_possible_length_are_asked_for() {
        assert!(can_ask(&asked(0)));
        assert!(!can_ask(&asked(3_601_000)));
        let nameless = Asked {
            artist: String::new(),
            ..asked(1000)
        };
        assert!(!can_ask(&nameless));
    }

    #[test]
    fn one_song_is_read() {
        let read = |page: &str| read_exact(page.as_bytes(), &asked(100_000));
        let page = r#"{"id": 1, "trackName": "A & B", "duration": 101.0, "instrumental": false,
            "plainLyrics": "la", "syncedLyrics": "[00:01.00]la", "new": [{}]}"#;
        assert_eq!(read(page).unwrap(), Found::Lyrics(found("la")));
        let page = r#"{"duration": 100, "instrumental": true, "syncedLyrics": null}"#;
        assert_eq!(read(page).unwrap(), Found::Instrumental);
        let page = r#"{"duration": 100, "plainLyrics": "la", "syncedLyrics": null}"#;
        assert_eq!(read(page).unwrap(), Found::Nothing);
        let page = r#"{"duration": 200, "syncedLyrics": "[00:01.00]la"}"#;
        assert_eq!(read(page).unwrap(), Found::Nothing);
        for broken in [
            "",
            "7",
            "<html>",
            r#"{"duration": "x"}"#,
            &"[".repeat(100_000),
        ] {
            assert!(read(broken).is_err());
        }
    }

    #[test]
    fn the_most_similar_recording_is_taken() {
        let read = |page: &str| read_similar(page.as_bytes(), &asked(100_000)).unwrap();
        let page = r#"[
            {"trackName": "A & B", "duration": 104, "syncedLyrics": "[00:01.00]too long"},
            {"trackName": "A & B", "duration": 97.5, "syncedLyrics": "[00:01.00]near"},
            {"trackName": "a, b (feat. C)", "duration": 101, "syncedLyrics": "[00:01.00]nearest"},
            {"trackName": "A & B", "duration": 100, "syncedLyrics": null},
            {"trackName": "A & B", "syncedLyrics": "[00:01.00]unknown length"},
            {"trackName": "A & B and C", "duration": 100, "syncedLyrics": "[00:01.00]other"},
            {"duration": 100, "syncedLyrics": "[00:01.00]nameless"}
        ]"#;
        assert_eq!(read(page), Some(found("nearest")));
        assert_eq!(read("[]"), None);
        assert!(read_similar(b"{}", &asked(100_000)).is_err());
    }
}
