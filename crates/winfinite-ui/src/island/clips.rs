use crate::clipboard::{Entry, History, Kind};
use crate::view::panels::round_image;
use iced::widget::image::Handle;
use jiff::Timestamp;
use std::collections::HashMap;
use winfinite_platform::clipboard::Copied;
use winfinite_platform::icons::Icon;

/// More are only found by searching.
const SHOWN: usize = 60;
/// The width of the picture on a card for each unit of its height.
const CARD_RATIO: f32 = 0.87;
const ROUNDING: f32 = 0.07;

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
    /// The pins are being read. After that it is on.
    pub is_starting: bool,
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

    /// Returns whether it was pinned.
    pub fn remove(&mut self, id: u64) -> bool {
        let was_pinned = self.history.get(id).is_some_and(|entry| entry.is_pinned);
        self.history.remove(id);
        self.refresh();
        was_pinned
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
            let new = || round_image(&card_part(&picture.preview), ROUNDING);
            let handle = known.remove(id).unwrap_or_else(new);
            self.previews.insert(*id, handle);
        }
    }
}

/// The middle of a picture, in the shape of a card.
fn card_part(picture: &Icon) -> Icon {
    let (width, height) = (picture.width as usize, picture.height as usize);
    let new_width = width.min((height as f32 * CARD_RATIO) as usize).max(1);
    let new_height = height.min((width as f32 / CARD_RATIO) as usize).max(1);
    let (left, top) = ((width - new_width) / 2, (height - new_height) / 2);
    let rows = picture.pixels.chunks_exact(width * 4);
    let rows = rows.skip(top).take(new_height);
    Icon {
        width: new_width as u32,
        height: new_height as u32,
        pixels: rows
            .flat_map(|row| &row[left * 4..][..new_width * 4])
            .copied()
            .collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use winfinite_platform::clipboard::CopiedPicture;

    fn text(content: &str) -> Copied {
        Copied::Text(content.to_owned())
    }

    fn last_text(clips: &Clips) -> Option<&str> {
        match &clips.shown().last()?.content {
            Copied::Text(text) => Some(text),
            _ => None,
        }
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
    fn pictures_of_any_shape_become_cards() {
        for (width, height) in [(1, 1), (1, 90), (200, 1), (160, 90), (90, 160), (87, 100)] {
            let part = card_part(&Icon {
                width,
                height,
                pixels: vec![7; (width * height * 4) as usize],
            });
            assert_eq!(part.pixels.len(), (part.width * part.height * 4) as usize);
            assert!(part.width <= width && part.height <= height);
        }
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
        assert_eq!(last_text(&clips), Some("note 3"));
    }
}
