//! What the pages of the open island show.

use super::clips::Clips;
use super::tile::Overview;
use super::tray::Tray;
use super::{Tab, tile::Tile};
use crate::item::Item;
use crate::reminders::Reminders;
use crate::reminders::calendar::Calendar;
use crate::reminders::when::{Draft, Problem, understand};
use jiff::civil::{Date, DateTime, Weekday};
use winfinite_platform::notifications::{Access, Notice};
use winfinite_platform::volume::Level;

pub struct Pages {
    pub tabs: Vec<Tab>,
    pub overview: Overview,
    pub is_arranging: bool,
    /// Programs that are opened often.
    pub apps: Vec<Item>,
    pub music: Player,
    pub reminders: Reminders,
    pub calendar: Calendar,
    pub start: Weekday,
    /// What is being typed for a new reminder.
    pub draft: String,
    /// Nothing while notifications are switched off.
    pub access: Option<Access>,
    pub notices: Vec<Notice>,
    pub clips: Clips,
    pub tray: Tray,
}

/// What is known about the music beside the track itself.
#[derive(Debug, Clone, Default)]
pub struct Player {
    pub level: Option<Level>,
    /// The line that is sung now, and the next one.
    pub lyrics: Option<[String; 2]>,
    /// The program that plays it.
    pub app: Option<Item>,
    /// The main colour of the cover.
    pub accent: Option<winfinite_theme::Color>,
}

impl Pages {
    pub fn new(today: Date, start: Weekday) -> Pages {
        Pages {
            tabs: Tab::ALL.to_vec(),
            overview: Overview::default(),
            is_arranging: false,
            apps: Vec::new(),
            music: Player::default(),
            reminders: Reminders::default(),
            calendar: Calendar::new(today),
            start,
            draft: String::new(),
            access: None,
            notices: Vec::new(),
            clips: Clips::default(),
            tray: Tray::default(),
        }
    }

    /// What the typed text means, once there is some.
    pub fn understood(&self, now: DateTime) -> Option<Result<Draft, Problem>> {
        let is_empty = self.draft.trim().is_empty();
        (!is_empty).then(|| {
            if self.reminders.is_full() {
                return Err(Problem::Full);
            }
            understand(&self.draft, now, self.calendar.chosen)
        })
    }

    /// Notifications of the same program together, starting with the newest.
    pub fn notices_by_app(&self) -> Vec<(&str, Vec<&Notice>)> {
        let mut groups: Vec<(&str, Vec<&Notice>)> = Vec::new();
        for notice in &self.notices {
            match groups.iter_mut().find(|(app, _)| *app == notice.app) {
                Some((_, notices)) => notices.push(notice),
                None => groups.push((&notice.app, vec![notice])),
            }
        }
        groups
    }

    pub fn rows(&self, has_battery: bool) -> Vec<Vec<Tile>> {
        self.overview.rows(|tile| match tile {
            Tile::Battery => has_battery,
            Tile::Apps => !self.apps.is_empty(),
            _ => tile.tab().is_none_or(|tab| self.tabs.contains(&tab)),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;
    use std::time::SystemTime;

    fn pages() -> Pages {
        Pages::new(date(2026, 12, 7), Weekday::Monday)
    }

    #[test]
    fn notifications_are_grouped_by_program() {
        let notice = |id, app: &str| Notice {
            id,
            app: app.to_owned(),
            app_id: String::new(),
            title: String::new(),
            text: String::new(),
            arrived: SystemTime::UNIX_EPOCH,
        };
        let mut pages = pages();
        pages.notices = vec![notice(4, "Mail"), notice(3, "Calendar"), notice(2, "Mail")];
        let groups = pages.notices_by_app();
        let ids = |index: usize| groups[index].1.iter().map(|notice| notice.id);
        assert_eq!((groups[0].0, groups[1].0), ("Mail", "Calendar"));
        assert!(ids(0).eq([4, 2]) && ids(1).eq([3]));
    }

    #[test]
    fn tiles_of_pages_that_are_off_are_left_out() {
        let mut pages = pages();
        let shown = |pages: &Pages| pages.rows(true).concat();
        assert!(shown(&pages).contains(&Tile::Music));
        assert!(!shown(&pages).contains(&Tile::Apps));
        pages.tabs.retain(|tab| *tab != Tab::Music);
        assert!(!shown(&pages).contains(&Tile::Music));
    }

    #[test]
    fn a_draft_is_only_judged_when_there_is_one() {
        let mut pages = pages();
        let now = date(2026, 12, 7).at(18, 0, 0, 0);
        assert_eq!(pages.understood(now), None);
        pages.draft = "tea 7pm".to_owned();
        assert!(matches!(pages.understood(now), Some(Ok(_))));
        pages.draft = "tea".to_owned();
        assert_eq!(pages.understood(now), Some(Err(Problem::NoTime)));
    }
}
