//! Lyrics from files that somebody put into a folder.

use super::song::{Asked, key};
use super::{LARGEST, Lyrics};
use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

/// Folders inside of folders inside of the chosen one are the last that count.
const DEEPEST: usize = 2;
/// So that a whole drive can be chosen without harm.
const MOST_ENTRIES: usize = 20_000;

/// Looks for `Artist - Title.lrc`, or otherwise for `Title.lrc`.
pub fn find(folder: &Path, asked: &Asked) -> Option<Lyrics> {
    let (artist, title) = (key(&asked.artist), key(&asked.title));
    if title.is_empty() {
        return None;
    }
    let mut by_title = Vec::new();
    for path in files(folder) {
        let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
            continue;
        };
        let is_by_artist = name
            .match_indices(" - ")
            .any(|(at, dash)| key(&name[..at]) == artist && key(&name[at + dash.len()..]) == title);
        if is_by_artist && let Some(lyrics) = read(&path) {
            return Some(lyrics);
        }
        if key(name) == title {
            by_title.push(path);
        }
    }
    by_title.iter().find_map(|path| read(path))
}

/// The files with lyrics, those in the folder itself first.
fn files(folder: &Path) -> impl Iterator<Item = PathBuf> {
    let mut found = Vec::new();
    let mut level = vec![folder.to_owned()];
    let mut left = MOST_ENTRIES;
    for _ in 0..=DEEPEST {
        let mut deeper = Vec::new();
        for folder in &level {
            // Folders that can't be read are skipped.
            for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
                if left == 0 {
                    return found.into_iter();
                }
                left -= 1;
                // Links are neither, so nothing leads in circles or out of the folder.
                match entry.file_type() {
                    Ok(kind) if kind.is_dir() => deeper.push(entry.path()),
                    Ok(kind) if kind.is_file() && is_lyrics(&entry.path()) => {
                        found.push(entry.path());
                    }
                    _ => {}
                }
            }
        }
        level = deeper;
    }
    found.into_iter()
}

fn is_lyrics(path: &Path) -> bool {
    path.extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("lrc"))
}

fn read(path: &Path) -> Option<Lyrics> {
    let mut contents = Vec::new();
    let limit = LARGEST as u64 + 1;
    let read = File::open(path).and_then(|file| file.take(limit).read_to_end(&mut contents));
    read.ok()?;
    Lyrics::parse(&decode(&contents))
}

/// Some programs on Windows still write two bytes for each letter.
fn decode(contents: &[u8]) -> String {
    let wide = |letter: fn([u8; 2]) -> u16| {
        let pairs = contents[2..].chunks_exact(2);
        let letters: Vec<u16> = pairs.map(|pair| letter([pair[0], pair[1]])).collect();
        String::from_utf16_lossy(&letters)
    };
    match contents {
        [0xff, 0xfe, ..] => wide(u16::from_le_bytes),
        [0xfe, 0xff, ..] => wide(u16::from_be_bytes),
        _ => String::from_utf8_lossy(contents).into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn asked(artist: &str, title: &str) -> Asked {
        Asked {
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: String::new(),
            length: Duration::ZERO,
        }
    }

    /// Creates files that contain their own names.
    fn folder(names: &[&str]) -> tempfile::TempDir {
        let folder = tempfile::tempdir().unwrap();
        for name in names {
            let path = folder.path().join(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, format!("[00:01.00]{name}")).unwrap();
        }
        folder
    }

    fn found(folder: &tempfile::TempDir, asked: &Asked) -> Option<String> {
        let lyrics = find(folder.path(), asked)?;
        lyrics.line(0).map(str::to_owned)
    }

    #[test]
    fn files_are_found_by_artist_and_title() {
        let folder = folder(&[
            "Song.lrc",
            "other - song.lrc",
            "The Band feat. Someone - SONG (Remastered 2011).LRC",
            "A - B - Tune.lrc",
            "Band - Text.txt",
        ]);
        let found = |artist, title| found(&folder, &asked(artist, title));
        let expected = "The Band feat. Someone - SONG (Remastered 2011).LRC";
        assert_eq!(found("The Band", "Song").as_deref(), Some(expected));
        let expected = Some("other - song.lrc");
        assert_eq!(found("Other", "Song - 2020 Remaster").as_deref(), expected);
        assert_eq!(found("Nobody", "Song").as_deref(), Some("Song.lrc"));
        assert_eq!(found("A - B", "Tune").as_deref(), Some("A - B - Tune.lrc"));
        assert_eq!(found("Nobody", "Tune"), None);
        assert_eq!(found("Band", "Text"), None);
        assert_eq!(found("Band", ""), None);
        assert_eq!(found("", "Song").as_deref(), Some("Song.lrc"));
    }

    #[test]
    fn only_two_folders_deep_is_searched() {
        let folder = folder(&[
            "a/b/Near.lrc",
            "a/b/c/Far.lrc",
            "a/Song.lrc",
            "x/y/A - Song.lrc",
        ]);
        let found = |title| found(&folder, &asked("A", title));
        assert_eq!(found("Near").as_deref(), Some("a/b/Near.lrc"));
        assert_eq!(found("Far"), None);
        assert_eq!(found("Song").as_deref(), Some("x/y/A - Song.lrc"));
    }

    #[test]
    fn useless_files_are_passed_over() {
        let folder = folder(&["sub/A - Song.lrc"]);
        fs::write(folder.path().join("A - Song.lrc"), "no times").unwrap();
        fs::write(
            folder.path().join("A - Long.lrc"),
            "[00:01.00]a\n".repeat(50_000),
        )
        .unwrap();
        let found = |title| found(&folder, &asked("A", title));
        assert_eq!(found("Song").as_deref(), Some("sub/A - Song.lrc"));
        assert_eq!(found("Long"), None);
        assert_eq!(find(&folder.path().join("gone"), &asked("A", "Song")), None);
    }

    #[test]
    fn all_common_encodings_are_read() {
        let text = "\u{feff}[00:01.00]\u{fc}ber";
        let little: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let big: Vec<u8> = text.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for contents in [text.as_bytes(), &little, &big] {
            let lyrics = Lyrics::parse(&decode(contents)).unwrap();
            assert_eq!(lyrics.line(0), Some("\u{fc}ber"));
        }
        assert_eq!(decode(&[0xff, 0xfe, 0x41]), "");
        assert_eq!(decode(&[0x41, 0xff]), "A\u{fffd}");
    }
}
