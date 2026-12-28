//! The month beside the reminders, and the way to other months and years.

use jiff::ToSpan;
use jiff::civil::{Date, Weekday};

/// Years that are shown at once.
const YEARS: i16 = 12;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Zoom {
    #[default]
    Days,
    Months,
    Years,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Calendar {
    pub chosen: Date,
    pub zoom: Zoom,
    /// The first day of the month that is shown.
    first: Date,
}

impl Calendar {
    pub fn new(today: Date) -> Calendar {
        Calendar {
            chosen: today,
            zoom: Zoom::Days,
            first: today.first_of_month(),
        }
    }

    pub fn shown(&self) -> Date {
        self.first
    }

    #[must_use]
    pub fn choose(self, day: Date) -> Calendar {
        Calendar {
            chosen: day,
            zoom: Zoom::Days,
            first: day.first_of_month(),
        }
    }

    /// One step with the arrows: a month, a year or a page of years.
    #[must_use]
    pub fn turn(self, is_forward: bool) -> Calendar {
        let span = match self.zoom {
            Zoom::Days => 1.month(),
            Zoom::Months => 1.year(),
            Zoom::Years => i32::from(YEARS).years(),
        };
        let first = if is_forward {
            self.first.checked_add(span)
        } else {
            self.first.checked_sub(span)
        };
        Calendar {
            first: first.unwrap_or(self.first),
            ..self
        }
    }

    /// From the days to the months to the years, and back to the days.
    #[must_use]
    pub fn zoom_out(self) -> Calendar {
        Calendar {
            zoom: match self.zoom {
                Zoom::Days => Zoom::Months,
                Zoom::Months => Zoom::Years,
                Zoom::Years => Zoom::Days,
            },
            ..self
        }
    }

    #[must_use]
    pub fn open_month(self, month: i8) -> Calendar {
        Calendar {
            first: Date::new(self.first.year(), month, 1).unwrap_or(self.first),
            zoom: Zoom::Days,
            ..self
        }
    }

    #[must_use]
    pub fn open_year(self, year: i16) -> Calendar {
        Calendar {
            first: Date::new(year, self.first.month(), 1).unwrap_or(self.first),
            zoom: Zoom::Months,
            ..self
        }
    }

    pub fn years(&self) -> impl Iterator<Item = i16> + use<> {
        let start = self.first.year().div_euclid(YEARS) * YEARS;
        start..start + YEARS
    }

    pub fn title(&self) -> String {
        match self.zoom {
            Zoom::Days => self.first.strftime("%B %Y").to_string(),
            Zoom::Months => self.first.year().to_string(),
            Zoom::Years => {
                let start = self.first.year().div_euclid(YEARS) * YEARS;
                format!("{start} to {}", start + YEARS - 1)
            }
        }
    }

    /// Six weeks, with the last days of the month before and the first ones of the next.
    pub fn days(&self, start: Weekday) -> impl Iterator<Item = Date> + use<> {
        let before = self.first.weekday().since(start).unsigned_abs();
        let first = self.first.checked_sub(i32::from(before).days());
        let first = first.unwrap_or(self.first);
        (0..42).filter_map(move |day: i32| first.checked_add(day.days()).ok())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn six_weeks_are_shown() {
        let calendar = Calendar::new(date(2026, 12, 7));
        let days: Vec<Date> = calendar.days(Weekday::Monday).collect();
        assert_eq!(days.len(), 42);
        assert_eq!(days[0], date(2026, 11, 30));
        assert_eq!(days[7], date(2026, 12, 7));
        assert_eq!(days[41], date(2027, 1, 10));
        let days: Vec<Date> = calendar.days(Weekday::Sunday).collect();
        assert_eq!(days[0], date(2026, 11, 29));
    }

    #[test]
    fn arrows_turn_what_is_shown() {
        let calendar = Calendar::new(date(2026, 12, 31));
        assert_eq!(calendar.turn(true).title(), "January 2027");
        assert_eq!(calendar.turn(false).title(), "November 2026");
        let months = calendar.zoom_out();
        assert_eq!(months.turn(false).title(), "2025");
        let years = months.zoom_out();
        assert_eq!(years.title(), "2016 to 2027");
        assert_eq!(years.turn(true).title(), "2028 to 2039");
        assert_eq!(years.zoom_out().zoom, Zoom::Days);
        assert_eq!(calendar.turn(true).chosen, date(2026, 12, 31));
    }

    #[test]
    fn a_year_leads_to_its_months_and_days() {
        let calendar = Calendar::new(date(2026, 12, 7)).zoom_out().zoom_out();
        assert!(calendar.years().any(|year| year == 2024));
        let calendar = calendar.open_year(2024);
        assert_eq!(
            (calendar.zoom, calendar.title()),
            (Zoom::Months, "2024".to_owned())
        );
        let calendar = calendar.open_month(2);
        assert_eq!(calendar.title(), "February 2024");
        let calendar = calendar.choose(date(2024, 3, 1));
        assert_eq!(calendar.title(), "March 2024");
    }

    #[test]
    fn the_ends_of_time_are_survived() {
        for day in [Date::MIN, Date::MAX] {
            let mut calendar = Calendar::new(day).zoom_out().zoom_out();
            for is_forward in [true, true, false, false, false] {
                calendar = calendar.turn(is_forward);
                assert!(calendar.days(Weekday::Monday).count() > 0);
                calendar.years().for_each(|year| {
                    calendar.open_year(year).title();
                });
            }
        }
    }
}
