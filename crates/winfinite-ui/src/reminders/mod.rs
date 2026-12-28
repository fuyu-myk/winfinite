//! Things to be reminded of.

pub mod calendar;
pub mod when;

use self::when::Draft;
use jiff::civil::{Date, DateTime};
use jiff::{ToSpan, Zoned};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::time::Duration;

/// More than anyone needs, so that a damaged file can't slow the island down.
const MOST: usize = 500;
/// Old ones can be looked at for this many days.
const KEPT_DAYS: i32 = 7;
/// Nobody notices this delay, and it keeps the processor at rest whatever the clock does.
const SHORTEST: Duration = Duration::from_millis(50);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub text: String,
    /// On the clock of the place where the person is, so that it stays right on a journey.
    pub at: DateTime,
    /// The island has shown it.
    #[serde(default)]
    pub is_over: bool,
}

/// Sorted by time.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Reminders {
    #[serde(rename = "reminder")]
    items: Vec<Reminder>,
}

impl Reminders {
    pub fn is_full(&self) -> bool {
        self.items.len() >= MOST
    }

    /// Returns whether there was still room for it.
    pub fn add(&mut self, draft: Draft) -> bool {
        if self.is_full() {
            return false;
        }
        let index = self.items.partition_point(|item| item.at <= draft.at);
        let reminder = Reminder {
            text: draft.text,
            at: draft.at,
            is_over: false,
        };
        self.items.insert(index, reminder);
        true
    }

    pub fn remove(&mut self, reminder: &Reminder) {
        if let Some(index) = self.items.iter().position(|item| item == reminder) {
            self.items.remove(index);
        }
    }

    pub fn on(&self, day: Date) -> impl Iterator<Item = &Reminder> {
        self.items.iter().filter(move |item| item.at.date() == day)
    }

    /// Those that the island hasn't shown yet.
    pub fn waiting(&self) -> impl Iterator<Item = &Reminder> {
        self.items.iter().filter(|item| !item.is_over)
    }

    /// The days that have something to show.
    pub fn days(&self) -> BTreeSet<Date> {
        self.items.iter().map(|item| item.at.date()).collect()
    }

    /// When the island has to show one.
    pub fn next(&self) -> Option<DateTime> {
        self.waiting().map(|item| item.at).min()
    }

    /// How long until the next one is due.
    pub fn wait(&self, now: &Zoned) -> Option<Duration> {
        let next = self.next()?;
        // Summer time may start or end until then. In autumn an hour comes twice.
        let next = now.time_zone().to_ambiguous_zoned(next);
        let first = next.clone().earlier().ok()?;
        let next = if first > *now {
            first
        } else {
            next.later().ok()?
        };
        let left = now.duration_until(&next);
        Some(Duration::try_from(left).map_or(SHORTEST, |left| left.max(SHORTEST)))
    }

    /// Takes note of those whose time has come, and returns them.
    pub fn ring(&mut self, now: DateTime) -> Vec<Reminder> {
        let is_due = |item: &&mut Reminder| item.at <= now && !item.is_over;
        let due = self.items.iter_mut().filter(is_due);
        due.map(|item| {
            item.is_over = true;
            item.clone()
        })
        .collect()
    }

    /// For a list that was just read. Drops what is long over.
    #[must_use]
    pub fn tidy(mut self, now: DateTime) -> Reminders {
        if let Ok(oldest) = now.checked_sub(KEPT_DAYS.days()) {
            self.items.retain(|item| !item.is_over || item.at >= oldest);
        }
        self.items.sort_by_key(|item| item.at);
        let extra = self.items.len().saturating_sub(MOST);
        self.items.drain(..extra);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::Timestamp;
    use jiff::civil::date;
    use jiff::tz::TimeZone;

    fn draft(text: &str, day: i8, hour: i8) -> Draft {
        Draft {
            text: text.to_owned(),
            at: date(2026, 12, day).at(hour, 0, 0, 0),
        }
    }

    fn reminders() -> Reminders {
        let mut reminders = Reminders::default();
        for (text, day, hour) in [("C", 10, 9), ("B", 7, 21), ("A", 7, 19)] {
            assert!(reminders.add(draft(text, day, hour)));
        }
        reminders
    }

    fn texts(reminders: &Reminders, day: i8) -> String {
        let items = reminders.on(date(2026, 12, day));
        items.map(|item| item.text.as_str()).collect()
    }

    #[test]
    fn a_day_lists_its_reminders_in_order() {
        let mut reminders = reminders();
        assert_eq!(texts(&reminders, 7), "AB");
        assert_eq!(texts(&reminders, 8), "");
        assert_eq!(reminders.days().len(), 2);
        let first = reminders.on(date(2026, 12, 7)).next().cloned().unwrap();
        reminders.remove(&first);
        assert_eq!(texts(&reminders, 7), "B");
    }

    #[test]
    fn each_one_rings_once() {
        let mut reminders = reminders();
        let at = |day, hour| date(2026, 12, day).at(hour, 0, 0, 0);
        assert_eq!(reminders.next(), Some(at(7, 19)));
        let mut ring = |now| -> String {
            let due = reminders.ring(now).into_iter();
            due.map(|item| item.text).collect()
        };
        assert_eq!(ring(at(7, 18)), "");
        assert_eq!(ring(at(7, 19)), "A");
        assert_eq!(ring(at(7, 19)), "");
        // The computer was off in the meantime.
        assert_eq!(ring(at(12, 8)), "BC");
        assert_eq!(reminders.next(), None);
        assert_eq!(texts(&reminders, 7), "AB");
    }

    #[test]
    fn waiting_follows_changes_of_the_clock() {
        let berlin = TimeZone::posix("CET-1CEST,M3.5.0,M10.5.0/3").unwrap();
        let wait = |now: &str, at: &str| {
            let mut reminders = Reminders::default();
            reminders.add(Draft {
                text: "A".to_owned(),
                at: at.parse().unwrap(),
            });
            let now: Timestamp = now.parse().unwrap();
            let wait = reminders.wait(&now.to_zoned(berlin.clone())).unwrap();
            wait.as_secs() / 60
        };
        assert_eq!(wait("2026-07-01T10:00Z", "2026-07-01T12:30"), 30);
        assert_eq!(wait("2026-07-01T10:00Z", "2026-07-01T11:00"), 0);
        // 2:45 comes at 0:45 and at 1:45 on this day.
        assert_eq!(wait("2026-10-25T00:10Z", "2026-10-25T02:45"), 35);
        assert_eq!(wait("2026-10-25T01:10Z", "2026-10-25T02:45"), 35);
        // 2:30 doesn't exist on this one.
        assert!(wait("2026-03-29T00:50Z", "2026-03-29T02:30") <= 40);
    }

    #[test]
    fn a_file_that_is_too_long_loses_the_oldest() {
        let items = (0..MOST + 3).map(|index| Reminder {
            text: index.to_string(),
            at: date(2026, 1, 1).at(0, 0, 0, 0) + (index as i64).hours(),
            is_over: false,
        });
        let reminders = Reminders {
            items: items.collect(),
        };
        let reminders = reminders.tidy(date(2026, 1, 1).at(0, 0, 0, 0));
        assert_eq!(reminders.items.len(), MOST);
        assert_eq!(reminders.items[0].text, "3");
        assert!(reminders.is_full());
    }

    #[test]
    fn old_ones_disappear_but_not_before_they_were_shown() {
        let mut reminders = reminders();
        reminders.ring(date(2026, 12, 7).at(20, 0, 0, 0));
        let reminders = reminders.tidy(date(2026, 12, 20).at(0, 0, 0, 0));
        assert_eq!(texts(&reminders, 7), "B");
        assert_eq!(texts(&reminders, 10), "C");
    }

    #[test]
    fn they_survive_being_saved() {
        let reminders = reminders();
        let text = toml::to_string(&reminders).unwrap();
        assert_eq!(toml::from_str::<Reminders>(&text).unwrap(), reminders);
        assert_eq!(
            toml::from_str::<Reminders>("").unwrap(),
            Reminders::default()
        );
    }
}
