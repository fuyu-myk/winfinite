use super::{Kind, pins};
use jiff::Timestamp;
use std::io;
use std::path::Path;
use winfinite_core::fold::fold;
use winfinite_platform::clipboard::Copied;

const MOST: usize = 200;
const MOST_BYTES: usize = 64 << 20;
pub(super) const MOST_PINS: usize = 50;
/// Leaves room for new things, however much is pinned.
pub(super) const MOST_PINNED_BYTES: usize = 32 << 20;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Stays the same until the program ends.
    pub id: u64,
    pub content: Copied,
    pub copied: Timestamp,
    pub is_pinned: bool,
}

impl Entry {
    pub fn kind(&self) -> Kind {
        Kind::of(&self.content)
    }

    fn bytes(&self) -> usize {
        match &self.content {
            Copied::Text(text) => text.len(),
            Copied::Picture(picture) => picture.png.len() + picture.preview.pixels.len(),
            Copied::Files(files) => files.iter().map(|file| file.as_os_str().len()).sum(),
        }
    }

    /// `folded` went through [`fold`] before.
    fn contains(&self, folded: &str) -> bool {
        let has = |text: &str| String::from_utf8_lossy(&fold(text.as_bytes())).contains(folded);
        match &self.content {
            Copied::Text(text) => has(text),
            Copied::Picture(_) => false,
            Copied::Files(files) => files
                .iter()
                .filter_map(|file| file.file_name())
                .any(|name| has(&name.to_string_lossy())),
        }
    }
}

/// Lives in memory. Only what is pinned is ever saved.
#[derive(Debug, Clone, Default)]
pub struct History {
    /// The newest comes first.
    entries: Vec<Entry>,
    last_id: u64,
    /// The file has pins that couldn't be read. They must not be overwritten.
    is_unread: bool,
}

impl History {
    /// What is there already moves to the top.
    pub fn add(&mut self, content: Copied, now: Timestamp) {
        if matches!(&content, Copied::Text(text) if text.trim().is_empty()) {
            return;
        }
        let known = self.entries.iter().position(|old| old.content == content);
        let entry = match known.map(|index| self.entries.remove(index)) {
            Some(entry) => Entry {
                copied: now,
                ..entry
            },
            None => self.entry(content, now, false),
        };
        self.entries.insert(0, entry);
        self.trim();
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn get(&self, id: u64) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.id == id)
    }

    /// Those of one kind, or of all, that contain the search. The newest comes first. Looks at all
    /// the texts, so the result is worth keeping.
    pub fn filter(&self, kind: Option<Kind>, search: &str) -> impl Iterator<Item = &Entry> {
        let search = String::from_utf8_lossy(&fold(search.trim().as_bytes())).into_owned();
        self.entries.iter().filter(move |entry| {
            kind.is_none_or(|kind| entry.kind() == kind)
                && (search.is_empty() || entry.contains(&search))
        })
    }

    /// Returns false if there is no room for another pin, and then nothing changes.
    pub fn toggle_pin(&mut self, id: u64) -> bool {
        let pins = || self.entries.iter().filter(|entry| entry.is_pinned);
        let (count, bytes) = (pins().count(), pins().map(Entry::bytes).sum::<usize>());
        let Some(entry) = self.entries.iter_mut().find(|entry| entry.id == id) else {
            return true;
        };
        let has_room = count < MOST_PINS && bytes + entry.bytes() <= MOST_PINNED_BYTES;
        if !entry.is_pinned && !has_room {
            return false;
        }
        entry.is_pinned = !entry.is_pinned;
        true
    }

    pub fn remove(&mut self, id: u64) {
        self.entries.retain(|entry| entry.id != id);
    }

    /// Keeps what is pinned.
    pub fn clear(&mut self) {
        self.entries.retain(|entry| entry.is_pinned);
    }

    /// Reads what was pinned, or returns why that failed. A damaged file is set aside.
    pub fn load(path: &Path) -> (History, Option<String>) {
        let loaded = pins::load(path);
        let mut history = History {
            is_unread: loaded.is_unread,
            ..History::default()
        };
        history.entries = loaded
            .pins
            .into_iter()
            .map(|(content, copied)| history.entry(content, copied, true))
            .collect();
        (history, loaded.problem)
    }

    /// Only what is pinned, for saving it on another thread.
    pub fn pins(&self) -> History {
        History {
            entries: self.pinned().cloned().collect(),
            last_id: self.last_id,
            is_unread: self.is_unread,
        }
    }

    /// Saves what is pinned and nothing else, readable only for this Windows account. Takes seconds
    /// for many large pictures. Two at the same time would get in each other's way.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if self.is_unread {
            return Err(io::Error::other("the old pins couldn't be read"));
        }
        pins::save(path, self.pinned())
    }

    pub(super) fn pinned(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|entry| entry.is_pinned)
    }

    fn entry(&mut self, content: Copied, copied: Timestamp, is_pinned: bool) -> Entry {
        self.last_id += 1;
        Entry {
            id: self.last_id,
            content,
            copied,
            is_pinned,
        }
    }

    /// Drops the oldest until the rest fits.
    fn trim(&mut self) {
        let mut count = self.pinned().count();
        let mut bytes: usize = self.pinned().map(Entry::bytes).sum();
        self.entries.retain(|entry| {
            if entry.is_pinned {
                return true;
            }
            count += 1;
            bytes += entry.bytes();
            count <= MOST && bytes <= MOST_BYTES
        });
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use std::path::PathBuf;
    use winfinite_platform::clipboard::CopiedPicture;
    use winfinite_platform::icons::Icon;

    pub fn text(text: &str) -> Copied {
        Copied::Text(text.to_owned())
    }

    pub fn picture(bytes: usize) -> Copied {
        Copied::Picture(CopiedPicture {
            png: vec![7; bytes].into(),
            width: 4000,
            height: 3000,
            preview: Icon {
                width: 2,
                height: 1,
                pixels: vec![9; 8],
            },
        })
    }

    pub fn files(names: &[&str]) -> Copied {
        Copied::Files(names.iter().map(PathBuf::from).collect())
    }

    pub fn at(second: i64) -> Timestamp {
        Timestamp::from_second(second).unwrap()
    }

    fn history(contents: impl IntoIterator<Item = Copied>) -> History {
        let mut history = History::default();
        for (second, content) in contents.into_iter().enumerate() {
            history.add(content, at(second as i64));
        }
        history
    }

    fn texts(history: &History, kind: Option<Kind>, search: &str) -> Vec<String> {
        let name = |entry: &Entry| match &entry.content {
            Copied::Text(text) => text.clone(),
            Copied::Picture(_) => "picture".to_owned(),
            Copied::Files(files) => format!("{} files", files.len()),
        };
        history.filter(kind, search).map(name).collect()
    }

    #[test]
    fn the_newest_comes_first_and_nothing_twice() {
        let mut history = history([text("a"), picture(3), files(&["x", "y"]), text("b")]);
        assert_eq!(texts(&history, None, ""), ["b", "2 files", "picture", "a"]);
        let id = history.filter(None, "a").next().unwrap().id;
        assert!(history.toggle_pin(id));
        history.add(text("a"), at(90));
        assert_eq!(texts(&history, None, ""), ["a", "b", "2 files", "picture"]);
        let first = history.get(id).unwrap();
        assert_eq!((first.copied, first.is_pinned), (at(90), true));
        history.add(picture(3), at(91));
        history.add(text(" \r\n\t"), at(92));
        assert_eq!(texts(&history, None, ""), ["picture", "a", "b", "2 files"]);
    }

    #[test]
    fn it_can_be_searched() {
        let history = history([
            text("Straße nach MÜNCHEN"),
            text("https://GitHub.com/Muenchen"),
            picture(1),
            files(&["/secret folder/Report.PDF", "/b/notes.txt"]),
        ]);
        let search = |text: &str| texts(&history, None, text).len();
        assert_eq!(search("münchen"), 1);
        assert_eq!(search(" github "), 1);
        assert_eq!(search("report.pdf"), 1);
        assert_eq!(search("secret"), 0);
        assert_eq!(search("e"), 3);
        assert_eq!(search("  "), 4);
        assert_eq!(texts(&history, Some(Kind::Text), "m").len(), 1);
        assert_eq!(texts(&history, Some(Kind::Link), "m").len(), 1);
        assert_eq!(texts(&history, Some(Kind::Picture), ""), ["picture"]);
        assert_eq!(texts(&history, Some(Kind::Files), ""), ["2 files"]);
    }

    #[test]
    fn old_entries_make_room_but_pinned_ones_stay() {
        let mut history = history((0..MOST).map(|number| text(&number.to_string())));
        let oldest = history.filter(None, "").last().unwrap().id;
        assert!(history.toggle_pin(oldest));
        for number in MOST..MOST + 10 {
            history.add(text(&number.to_string()), at(999));
        }
        let left = texts(&history, None, "");
        assert_eq!((left.len(), left[MOST - 1].as_str()), (MOST, "0"));
        assert_eq!(left[MOST - 2], "11");
    }

    #[test]
    fn large_things_make_others_leave() {
        let mut history = history([text("a"), picture(20 << 20), picture(19 << 20)]);
        history.add(text("b"), at(9));
        history.add(picture(18 << 20), at(10));
        assert_eq!(history.filter(None, "").count(), 5);
        history.add(picture(17 << 20), at(11));
        let sizes: Vec<usize> = history.filter(None, "").map(Entry::bytes).collect();
        let picture = |megabytes: usize| (megabytes << 20) + 8;
        assert_eq!(sizes, [picture(17), picture(18), 1, picture(19)]);
    }

    #[test]
    fn pins_are_limited_so_that_new_things_always_fit() {
        let mut many = history((0..=MOST_PINS).map(|number| text(&number.to_string())));
        let ids: Vec<u64> = many.filter(None, "").map(|entry| entry.id).collect();
        for id in &ids[1..] {
            assert!(many.toggle_pin(*id));
        }
        assert!(!many.toggle_pin(ids[0]));
        assert!(!many.get(ids[0]).unwrap().is_pinned);
        assert!(many.toggle_pin(ids[1]) && many.toggle_pin(ids[0]));

        let mut large = history([picture(20 << 20), picture(13 << 20), picture(20 << 20 | 1)]);
        let ids: Vec<u64> = large.filter(None, "").map(|entry| entry.id).collect();
        assert!(large.toggle_pin(ids[2]));
        assert!(!large.toggle_pin(ids[1]));
        large.add(picture(20 << 20 | 2), at(9));
        assert_eq!(
            large.filter(None, "").next().unwrap().bytes(),
            (20 << 20 | 2) + 8
        );
        assert!(large.get(ids[2]).is_some());
    }

    #[test]
    fn clearing_keeps_pins() {
        let mut history = history([text("a"), text("b"), text("c")]);
        let ids: Vec<u64> = history.filter(None, "").map(|entry| entry.id).collect();
        assert!(history.toggle_pin(ids[1]));
        history.remove(ids[0]);
        assert_eq!(texts(&history, None, ""), ["b", "a"]);
        assert_eq!(texts(&history.pins(), None, ""), ["b"]);
        history.clear();
        assert_eq!(texts(&history, None, ""), ["b"]);
        history.remove(ids[1]);
        assert!(history.is_empty());
        assert!(history.toggle_pin(ids[1]));
    }
}
