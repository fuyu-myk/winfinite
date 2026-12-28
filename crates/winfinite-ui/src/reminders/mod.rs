//! Things to be reminded of.

pub mod calendar;
pub mod when;

use self::when::Draft;
use jiff::ToSpan;
use jiff::civil::{Date, DateTime};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// More than anyone needs, so that a damaged file can't slow the island down.
const MOST: usize = 500;
/// Old ones can be looked at for this many days.
const KEPT_DAYS: i32 = 7;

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
    /// Returns whether there was still room for it.
    pub fn add(&mut self, draft: Draft) -> bool {
        if self.items.len() >= MOST {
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

    /// Takes note of those whose time has come, and returns the newest of them.
    pub fn ring(&mut self, now: DateTime) -> Option<Reminder> {
        let mut newest = None;
        for item in &mut self.items {
            if item.at <= now && !item.is_over {
                item.is_over = true;
                newest = Some(item.clone());
            }
        }
        newest
    }

    /// For a list that was just read. Drops what is long over.
    #[must_use]
    pub fn tidy(mut self, now: DateTime) -> Reminders {
        if let Ok(oldest) = now.checked_sub(KEPT_DAYS.days()) {
            self.items.retain(|item| !item.is_over || item.at >= oldest);
        }
        self.items.sort_by_key(|item| item.at);
        self.items.truncate(MOST);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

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
        assert_eq!(reminders.ring(at(7, 18)), None);
        assert_eq!(reminders.ring(at(7, 19)).unwrap().text, "A");
        assert_eq!(reminders.ring(at(7, 19)), None);
        // The computer was off in the meantime.
        assert_eq!(reminders.ring(at(12, 8)).unwrap().text, "C");
        assert_eq!(reminders.next(), None);
        assert_eq!(texts(&reminders, 7), "AB");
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
