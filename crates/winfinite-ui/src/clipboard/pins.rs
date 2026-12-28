//! Keeps pinned entries in a file that only the same Windows account can read.

use super::history::{Entry, MOST_PINNED_BYTES, MOST_PINS};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};
use winfinite_core::wtf8;
use winfinite_platform::clipboard::{Copied, CopiedPicture};
use winfinite_platform::icons::Icon;
use winfinite_platform::seal::{seal, unseal, wipe};

const START: &[u8] = b"WinFinite pins 1\n";
/// Room for the pins and what is added to them when they are saved.
const LARGEST_FILE: u64 = MOST_PINNED_BYTES as u64 + (8 << 20);

#[derive(Serialize, Deserialize)]
struct Saved {
    /// Milliseconds since 1970.
    copied: i64,
    content: Content,
}

#[derive(Serialize, Deserialize)]
enum Content {
    Text(String),
    Picture {
        png: Vec<u8>,
        size: (u32, u32),
        preview: (u32, u32),
        pixels: Vec<u8>,
    },
    /// In WTF-8, because names of files can be anything.
    Files(Vec<Vec<u8>>),
}

/// A missing file counts as empty.
pub fn load(path: &Path) -> (Vec<(Copied, Timestamp)>, Option<String>) {
    match read(path) {
        Ok(pins) => (pins, None),
        Err(e) if e.kind() == io::ErrorKind::NotFound => (Vec::new(), None),
        Err(e) => {
            let aside = path.with_extension("damaged");
            let kept = match fs::rename(path, &aside) {
                Ok(()) => format!("It was kept as {}.", aside.display()),
                Err(e) => format!("It couldn't be set aside: {e}."),
            };
            let reason = format!("{} can't be read. {kept} {e}", path.display());
            (Vec::new(), Some(reason))
        }
    }
}

fn read(path: &Path) -> io::Result<Vec<(Copied, Timestamp)>> {
    if fs::metadata(path)?.len() > LARGEST_FILE {
        return Err(io::ErrorKind::FileTooLarge.into());
    }
    let file = fs::read(path)?;
    let sealed = file.strip_prefix(START).ok_or(io::ErrorKind::InvalidData)?;
    let mut plain = unseal(sealed)?;
    let pins = unpack(&plain);
    wipe(&mut plain);
    pins.ok_or_else(|| io::ErrorKind::InvalidData.into())
}

pub fn save<'a>(path: &Path, pins: impl Iterator<Item = &'a Entry>) -> io::Result<()> {
    let pins: Vec<Saved> = pins.map(to_saved).collect();
    if pins.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    let mut plain = pack(&pins)?;
    let sealed = seal(&plain);
    wipe(&mut plain);
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, [START, &sealed?].concat())?;
    fs::rename(temporary, path)
}

fn pack(pins: &[Saved]) -> io::Result<Vec<u8>> {
    postcard::to_stdvec(pins).map_err(io::Error::other)
}

fn unpack(plain: &[u8]) -> Option<Vec<(Copied, Timestamp)>> {
    let saved: Vec<Saved> = postcard::from_bytes(plain).ok()?;
    saved.into_iter().take(MOST_PINS).map(from_saved).collect()
}

fn to_saved(entry: &Entry) -> Saved {
    let content = match &entry.content {
        Copied::Text(text) => Content::Text(text.clone()),
        Copied::Picture(picture) => Content::Picture {
            png: picture.png.to_vec(),
            size: (picture.width, picture.height),
            preview: (picture.preview.width, picture.preview.height),
            pixels: picture.preview.pixels.clone(),
        },
        Copied::Files(files) => Content::Files(files.iter().map(|f| wtf8::from_path(f)).collect()),
    };
    Saved {
        copied: entry.copied.as_millisecond(),
        content,
    }
}

fn from_saved(saved: Saved) -> Option<(Copied, Timestamp)> {
    let content = match saved.content {
        Content::Text(text) => Copied::Text(text),
        Content::Picture {
            png,
            size: (width, height),
            preview: (preview_width, preview_height),
            pixels,
        } => {
            let expected = u64::from(preview_width) * u64::from(preview_height) * 4;
            if expected == 0 || pixels.len() as u64 != expected {
                return None;
            }
            Copied::Picture(CopiedPicture {
                png: png.into(),
                width,
                height,
                preview: Icon {
                    width: preview_width,
                    height: preview_height,
                    pixels,
                },
            })
        }
        Content::Files(files) => {
            let files: Result<Vec<PathBuf>, _> = files.iter().map(|f| wtf8::to_path(f)).collect();
            Copied::Files(files.ok()?)
        }
    };
    Some((content, Timestamp::from_millisecond(saved.copied).ok()?))
}

#[cfg(test)]
mod tests {
    use super::super::History;
    use super::super::history::tests::{at, files, picture, text};
    use super::*;

    fn some_pinned() -> History {
        let mut history = History::default();
        for (second, content) in [
            text("a pinned text"),
            text("a fleeting text"),
            files(&["/a/pinned file.txt"]),
            files(&["/a/fleeting file.txt"]),
            picture(100),
        ]
        .into_iter()
        .enumerate()
        {
            history.add(content, at(second as i64));
        }
        for search in ["a pinned text", "pinned file"] {
            let id = history.filter(None, search).next().unwrap().id;
            assert!(history.toggle_pin(id));
        }
        let id = history.filter(None, "").next().unwrap().id;
        assert!(history.toggle_pin(id));
        history
    }

    fn holds(bytes: &[u8], text: &str) -> bool {
        let wide: Vec<u8> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let has = |part: &[u8]| bytes.windows(part.len()).any(|other| other == part);
        has(text.as_bytes()) || has(&wide)
    }

    #[test]
    fn only_pinned_entries_are_packed() {
        let history = some_pinned();
        let saved: Vec<Saved> = history.pinned().map(to_saved).collect();
        let plain = pack(&saved).unwrap();
        assert!(holds(&plain, "a pinned text") && holds(&plain, "pinned file.txt"));
        assert!(!holds(&plain, "fleeting"));
        let expected: Vec<_> = history
            .pinned()
            .map(|entry| (entry.content.clone(), entry.copied))
            .collect();
        assert_eq!(expected.len(), 3);
        assert_eq!(unpack(&plain), Some(expected));
    }

    #[test]
    fn damaged_pins_never_come_back() {
        let history = some_pinned();
        let saved: Vec<Saved> = history.pinned().map(to_saved).collect();
        let plain = pack(&saved).unwrap();
        for length in 0..plain.len() {
            assert_eq!(unpack(&plain[..length]), None);
        }
        let wrong = Saved {
            copied: 0,
            content: Content::Picture {
                png: vec![1],
                size: (1, 1),
                preview: (2, 2),
                pixels: vec![0; 15],
            },
        };
        assert_eq!(unpack(&pack(&[wrong]).unwrap()), None);
    }

    #[test]
    fn foreign_files_are_set_aside() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("pins.sealed");
        let (history, error) = History::load(&path);
        assert!(history.is_empty() && error.is_none());
        for content in [&b"foreign"[..], b"", b"WinFinite pins 1\nnot sealed"] {
            fs::write(&path, content).unwrap();
            let (history, error) = History::load(&path);
            assert!(history.is_empty());
            assert!(error.unwrap().contains("damaged"));
            assert!(!path.exists());
            let aside = folder.path().join("pins.damaged");
            assert_eq!(fs::read(aside).unwrap(), content);
        }
    }

    #[test]
    fn without_pins_there_is_no_file() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("pins.sealed");
        fs::write(&path, "old pins").unwrap();
        let mut history = History::default();
        history.add(text("fleeting"), at(1));
        history.save(&path).unwrap();
        history.save(&path).unwrap();
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[cfg(not(windows))]
    #[test]
    fn nothing_is_saved_where_it_cannot_be_sealed() {
        let folder = tempfile::tempdir().unwrap();
        let error = some_pinned().save(&folder.path().join("pins.sealed"));
        assert_eq!(error.unwrap_err().kind(), io::ErrorKind::Unsupported);
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 0);
    }

    #[cfg(windows)]
    #[test]
    fn pins_survive_a_restart_and_nobody_else_can_read_them() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("new folder").join("pins.sealed");
        let history = some_pinned();
        history.save(&path).unwrap();
        let file = fs::read(&path).unwrap();
        for part in ["pinned", "fleeting", ".txt", "text"] {
            assert!(!holds(&file, part), "{part}");
        }
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        let (again, error) = History::load(&path);
        assert_eq!(error, None);
        let contents = |history: &History| {
            let pinned = history.pinned();
            pinned
                .map(|entry| (entry.content.clone(), entry.copied))
                .collect::<Vec<_>>()
        };
        assert_eq!(contents(&again), contents(&history));
        assert_eq!(again.filter(None, "").count(), 3);
        let middle = file.len() / 2;
        let changed = [&file[..middle], &[!file[middle]], &file[middle + 1..]].concat();
        fs::write(&path, changed).unwrap();
        let (none, error) = History::load(&path);
        assert!(none.is_empty() && error.is_some());
    }
}
