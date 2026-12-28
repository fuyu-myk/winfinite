use crate::clipboard::{Entry, History, Kind};
use iced::widget::image::Handle;
use jiff::Timestamp;
use std::collections::HashMap;
use winfinite_platform::clipboard::Copied;

/// More are only found by searching.
const SHOWN: usize = 60;

/// What the clipboard page shows of the history.
#[derive(Debug, Default)]
pub struct Clips {
    history: History,
    kind: Option<Kind>,
    search: String,
    /// Kept, because finding them means looking at every text.
    shown: Vec<u64>,
    previews: HashMap<u64, Handle>,
    /// Whether anything is remembered at all.
    pub is_on: bool,
    pub is_paused: bool,
}

impl Clips {
    pub fn history(&self) -> &History {
        &self.history
    }

    pub fn set_history(&mut self, history: History) {
        self.history = history;
        self.refresh();
    }

    pub fn kind(&self) -> Option<Kind> {
        self.kind
    }

    pub fn search(&self) -> &str {
        &self.search
    }

    pub fn shown(&self) -> impl Iterator<Item = &Entry> {
        self.shown.iter().filter_map(|id| self.history.get(*id))
    }

    pub fn preview(&self, id: u64) -> Option<&Handle> {
        self.previews.get(&id)
    }

    pub fn choose(&mut self, kind: Option<Kind>) {
        self.kind = kind;
        self.refresh();
    }

    pub fn look_for(&mut self, search: String) {
        self.search = search;
        self.refresh();
    }

    pub fn add(&mut self, content: Copied, now: Timestamp) {
        self.history.add(content, now);
        self.refresh();
    }

    /// Returns whether there was room for another pin.
    pub fn toggle_pin(&mut self, id: u64) -> bool {
        self.history.toggle_pin(id)
    }

    pub fn remove(&mut self, id: u64) {
        self.history.remove(id);
        self.refresh();
    }

    /// Keeps what is pinned.
    pub fn clear(&mut self) {
        self.history.clear();
        self.refresh();
    }

    fn refresh(&mut self) {
        let found = self.history.filter(self.kind, &self.search);
        self.shown = found.take(SHOWN).map(|entry| entry.id).collect();
        let mut known = std::mem::take(&mut self.previews);
        for id in &self.shown {
            let Some(Copied::Picture(picture)) = self.history.get(*id).map(|entry| &entry.content)
            else {
                continue;
            };
            let preview = &picture.preview;
            let new = || Handle::from_rgba(preview.width, preview.height, preview.pixels.clone());
            let handle = known.remove(id).unwrap_or_else(new);
            self.previews.insert(*id, handle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winfinite_platform::clipboard::CopiedPicture;
    use winfinite_platform::icons::Icon;

    fn text(content: &str) -> Copied {
        Copied::Text(content.to_owned())
    }

    fn texts(clips: &Clips) -> Vec<&str> {
        let text = |entry: &Entry| match &entry.content {
            Copied::Text(text) => text.as_str(),
            _ => "",
        };
        // The lifetimes of the closure are those of the entries.
        clips.shown().map(|entry| text(entry)).collect()
    }

    #[test]
    fn the_choice_stays_while_more_is_copied() {
        let mut clips = Clips::default();
        let now = Timestamp::UNIX_EPOCH;
        for content in ["milk", "https://example.com/milk", "bread"] {
            clips.add(text(content), now);
        }
        clips.look_for("MILK".to_owned());
        assert_eq!(clips.shown().count(), 2);
        clips.choose(Some(Kind::Text));
        assert_eq!(clips.shown().count(), 1);
        clips.add(text("more milk"), now);
        clips.add(text("tea"), now);
        assert_eq!(clips.shown().count(), 2);
        clips.look_for(String::new());
        clips.choose(None);
        assert_eq!(clips.shown().count(), 5);
        let pinned = clips.shown().last().map(|entry| entry.id).unwrap();
        assert!(clips.toggle_pin(pinned));
        clips.clear();
        assert_eq!(clips.shown().count(), 1);
        clips.remove(pinned);
        assert!(clips.history().is_empty());
    }

    #[test]
    fn pictures_keep_their_handle_and_lose_it_with_the_entry() {
        let mut clips = Clips::default();
        let picture = CopiedPicture {
            png: Vec::new().into(),
            width: 1,
            height: 1,
            preview: Icon {
                width: 1,
                height: 1,
                pixels: vec![255; 4],
            },
        };
        clips.add(Copied::Picture(picture), Timestamp::UNIX_EPOCH);
        let id = clips.shown().next().unwrap().id;
        let handle = clips.preview(id).cloned();
        assert!(handle.is_some());
        clips.add(text("milk"), Timestamp::UNIX_EPOCH);
        assert_eq!(clips.preview(id).cloned(), handle);
        clips.remove(id);
        assert_eq!(clips.preview(id), None);
    }

    #[test]
    fn only_so_many_are_drawn() {
        let mut clips = Clips::default();
        for number in 0..SHOWN + 20 {
            clips.add(text(&format!("note {number}")), Timestamp::UNIX_EPOCH);
        }
        assert_eq!(clips.shown().count(), SHOWN);
        clips.look_for("note 3".to_owned());
        assert!(clips.shown().count() > 10);
        assert_eq!(texts(&clips).last(), Some(&"note 3"));
    }
}
