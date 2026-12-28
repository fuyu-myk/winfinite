use super::Tab;
use crate::store;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const COLUMNS: usize = 4;
pub const ROWS: usize = 2;

/// Something small on the overview.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tile {
    Clock,
    Day,
    Music,
    Reminders,
    Apps,
    Timer,
    Battery,
    Notifications,
    Clipboard,
    Shelf,
}

impl Tile {
    pub const ALL: [Tile; 10] = [
        Tile::Clock,
        Tile::Day,
        Tile::Music,
        Tile::Reminders,
        Tile::Apps,
        Tile::Timer,
        Tile::Battery,
        Tile::Notifications,
        Tile::Clipboard,
        Tile::Shelf,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tile::Clock => "Clock",
            Tile::Day => "Day",
            Tile::Music => "Music",
            Tile::Reminders => "Reminders",
            Tile::Apps => "Most used apps",
            Tile::Timer => "Timer",
            Tile::Battery => "Battery",
            Tile::Notifications => "Notifications",
            Tile::Clipboard => "Clipboard",
            Tile::Shelf => "File shelf",
        }
    }

    /// The page that shows more of it.
    pub fn tab(self) -> Option<Tab> {
        match self {
            Tile::Music => Some(Tab::Music),
            Tile::Day | Tile::Reminders => Some(Tab::Reminders),
            Tile::Timer => Some(Tab::Timer),
            Tile::Notifications => Some(Tab::Notifications),
            Tile::Clipboard => Some(Tab::Clipboard),
            Tile::Shelf => Some(Tab::Shelf),
            Tile::Clock | Tile::Apps | Tile::Battery => None,
        }
    }

    /// How many columns it takes.
    pub fn width(self) -> usize {
        match self {
            Tile::Clock | Tile::Day | Tile::Timer | Tile::Battery | Tile::Shelf => 1,
            Tile::Music | Tile::Reminders | Tile::Apps | Tile::Notifications | Tile::Clipboard => 2,
        }
    }
}

/// What the overview shows.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Overview {
    /// Chooses by how often each page is opened, instead of by `tiles`.
    pub is_most_used: bool,
    #[serde(deserialize_with = "store::read_known")]
    pub tiles: Vec<Tile>,
    pub opened: BTreeMap<Tab, u32>,
}

impl Default for Overview {
    fn default() -> Self {
        Overview {
            is_most_used: false,
            tiles: vec![
                Tile::Clock,
                Tile::Day,
                Tile::Music,
                Tile::Reminders,
                Tile::Apps,
            ],
            opened: BTreeMap::new(),
        }
    }
}

impl Overview {
    pub fn toggle(&mut self, tile: Tile) {
        if self.tiles.contains(&tile) {
            self.tiles.retain(|shown| *shown != tile);
        } else {
            self.tiles.push(tile);
        }
    }

    pub fn count(&mut self, tab: Tab) {
        let opened = self.opened.entry(tab).or_default();
        *opened = opened.saturating_add(1);
    }

    /// The tiles of each row. What doesn't fit is left out.
    pub fn rows(&self, is_available: impl Fn(Tile) -> bool) -> Vec<Vec<Tile>> {
        let mut rows: Vec<Vec<Tile>> = vec![Vec::new(); ROWS];
        let mut wanted = if self.is_most_used {
            self.by_use()
        } else {
            self.tiles.clone()
        };
        wanted.dedup();
        for tile in wanted.into_iter().filter(|tile| is_available(*tile)) {
            let used = |row: &Vec<Tile>| row.iter().map(|tile| tile.width()).sum::<usize>();
            let is_new = !rows.iter().flatten().any(|shown| *shown == tile);
            let free = rows
                .iter_mut()
                .find(|row| used(row) + tile.width() <= COLUMNS);
            if let Some(row) = free.filter(|_| is_new) {
                row.push(tile);
            }
        }
        rows.retain(|row| !row.is_empty());
        rows
    }

    /// Tiles without a page come after those whose page is opened often.
    fn by_use(&self) -> Vec<Tile> {
        let mut tiles = Tile::ALL.to_vec();
        tiles.sort_by_key(|tile| {
            let opened = tile.tab().and_then(|tab| self.opened.get(&tab));
            std::cmp::Reverse(opened.copied().unwrap_or(0))
        });
        tiles
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tiles_fill_the_rows_and_the_rest_is_left_out() {
        let overview = Overview::default();
        assert_eq!(
            overview.rows(|_| true),
            [
                vec![Tile::Clock, Tile::Day, Tile::Music],
                vec![Tile::Reminders, Tile::Apps]
            ]
        );
        assert_eq!(
            overview.rows(|tile| tile != Tile::Music),
            [
                vec![Tile::Clock, Tile::Day, Tile::Reminders],
                vec![Tile::Apps]
            ]
        );
        let all = Overview {
            tiles: Tile::ALL.repeat(2),
            ..Overview::default()
        };
        let rows = all.rows(|_| true);
        for row in &rows {
            assert_eq!(row.iter().map(|tile| tile.width()).sum::<usize>(), COLUMNS);
        }
        assert_eq!(rows.len(), ROWS);
        assert!(all.rows(|_| false).is_empty());
    }

    #[test]
    fn a_tile_can_be_chosen_and_taken_away() {
        let mut overview = Overview::default();
        overview.toggle(Tile::Battery);
        assert_eq!(overview.tiles.last(), Some(&Tile::Battery));
        overview.toggle(Tile::Clock);
        assert!(!overview.tiles.contains(&Tile::Clock));
    }

    #[test]
    fn pages_that_are_opened_often_come_first() {
        let mut overview = Overview {
            is_most_used: true,
            ..Overview::default()
        };
        for _ in 0..3 {
            overview.count(Tab::Clipboard);
        }
        overview.count(Tab::Timer);
        assert_eq!(
            overview.rows(|_| true)[0],
            [Tile::Clipboard, Tile::Timer, Tile::Clock]
        );
    }

    #[test]
    fn it_survives_being_saved() {
        let mut overview = Overview::default();
        overview.count(Tab::Music);
        let text = toml::to_string(&overview).unwrap();
        assert_eq!(toml::from_str::<Overview>(&text).unwrap(), overview);
        let newer = "tiles = [\"clock\", \"weather\"]";
        let read = toml::from_str::<Overview>(newer).unwrap();
        assert_eq!(read.tiles, [Tile::Clock]);
    }
}
