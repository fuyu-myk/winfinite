//! Understands texts such as "call mum tomorrow 6pm".

use jiff::ToSpan;
use jiff::civil::{Date, DateTime, Time, Weekday, time};

/// For days without a time.
const MORNING: Time = time(9, 0, 0, 0);
const LONGEST_TEXT: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draft {
    pub text: String,
    pub at: DateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum Problem {
    #[error("What should it remind you of?")]
    NoText,
    #[error("Add a time, such as 6pm")]
    NoTime,
    #[error("That is in the past")]
    Past,
    #[error("Too many reminders. Remove one first")]
    Full,
}

/// What a few words say about the time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Part {
    Day(Date),
    Tonight,
    /// So many days from now, at the present time unless there is another.
    Later(DateTime),
    Time(Time),
    /// A bare hour, such as in "at 6", can mean the morning or the evening.
    Hour(i8),
    Exactly(DateTime),
}

/// `chosen` is the day that is selected in the calendar.
pub fn understand(text: &str, now: DateTime, chosen: Date) -> Result<Draft, Problem> {
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut rest: Vec<&str> = Vec::new();
    let (mut day, mut clock) = (None, None);
    let mut index = 0;
    while index < words.len() {
        let Some((part, length)) = part_at(&words[index..], now) else {
            rest.push(words[index]);
            index += 1;
            continue;
        };
        let is_exact = matches!(clock, Some(Part::Exactly(_)));
        let place = match part {
            Part::Day(_) | Part::Tonight | Part::Later(_) => &mut day,
            Part::Time(_) | Part::Hour(_) | Part::Exactly(_) => &mut clock,
        };
        if is_exact || place.is_some() {
            rest.push(words[index]);
            index += 1;
            continue;
        }
        *place = Some(part);
        index += length;
    }
    let text: String = rest.join(" ").chars().take(LONGEST_TEXT).collect();
    let at = match (day, clock) {
        (_, Some(Part::Exactly(at))) | (Some(Part::Later(at)), None) => at,
        (Some(Part::Tonight), Some(clock)) => tonight(clock, now)?,
        (Some(Part::Tonight), None) => return Err(Problem::NoTime),
        (Some(Part::Later(at)), _) => combine(Some(at.date()), clock, now, chosen)?,
        (Some(Part::Day(date)), _) => combine(Some(date), clock, now, chosen)?,
        _ => combine(None, clock, now, chosen)?,
    };
    if text.is_empty() {
        return Err(Problem::NoText);
    }
    if at <= now {
        return Err(Problem::Past);
    }
    Ok(Draft { text, at })
}

fn combine(
    day: Option<Date>,
    clock: Option<Part>,
    now: DateTime,
    chosen: Date,
) -> Result<DateTime, Problem> {
    let is_open = day.is_none() && chosen <= now.date();
    let date = day.unwrap_or(chosen.max(now.date()));
    let at = match clock {
        Some(Part::Time(time)) => date.to_datetime(time),
        Some(Part::Hour(hour)) => hours_of(hour)
            .map(|time| date.to_datetime(time))
            .find(|at| *at > now && (is_open || at.hour() >= 7))
            .unwrap_or(date.at(hour, 0, 0, 0)),
        _ if date > now.date() => date.to_datetime(MORNING),
        _ if date < now.date() => return Err(Problem::Past),
        _ => return Err(Problem::NoTime),
    };
    if is_open && at <= now {
        return at.checked_add(1.day()).map_err(|_| Problem::Past);
    }
    Ok(at)
}

/// The night lasts until the early morning.
fn tonight(clock: Part, now: DateTime) -> Result<DateTime, Problem> {
    let time = match clock {
        Part::Hour(hour @ 5..12) => time(hour + 12, 0, 0, 0),
        Part::Hour(12) => Time::midnight(),
        Part::Hour(hour) => time(hour, 0, 0, 0),
        Part::Time(time) => time,
        _ => return Err(Problem::NoTime),
    };
    let is_next_day = time.hour() < 5 && now.hour() >= 5;
    let date = now.date().checked_add(i32::from(is_next_day).days());
    Ok(date.map_err(|_| Problem::Past)?.to_datetime(time))
}

/// 6 is six in the morning or in the evening, 18 is only one of them.
fn hours_of(hour: i8) -> impl Iterator<Item = Time> {
    let evening = (1..12).contains(&hour).then(|| time(hour + 12, 0, 0, 0));
    [Some(time(hour, 0, 0, 0)), evening].into_iter().flatten()
}

/// Reads the time that these words start with, and tells how many of them belong to it.
fn part_at(words: &[&str], now: DateTime) -> Option<(Part, usize)> {
    let word = |index: usize| {
        let word = words.get(index).copied().unwrap_or_default();
        word.trim_matches([',', '.', '!', ';']).to_lowercase()
    };
    let (first, second, third) = (word(0), word(1), word(2));
    match first.as_str() {
        "in" => return after(&second, &third, now),
        "at" => {
            if let Some((part, length)) = clock(&second, &third) {
                return Some((part, length + 1));
            }
            let hour = second.parse().ok().filter(|hour| (0..24).contains(hour))?;
            return Some((Part::Hour(hour), 2));
        }
        "on" | "next" | "this" => {
            let (part, length) = day(&second, &third, now)?;
            return Some((part, length + 1));
        }
        _ => {}
    }
    clock(&first, &second).or_else(|| day(&first, &second, now))
}

fn after(amount: &str, unit: &str, now: DateTime) -> Option<(Part, usize)> {
    // "in 5min" is one word less than "in 5 min".
    let digits = amount.find(|letter: char| !letter.is_ascii_digit());
    let (amount, unit, length) = match digits {
        Some(0) if matches!(amount, "a" | "an") => ("1", unit, 3),
        Some(0) => return None,
        Some(end) => (&amount[..end], &amount[end..], 2),
        None => (amount, unit, 3),
    };
    let amount: i32 = amount.parse().ok().filter(|amount| *amount <= 10_000)?;
    let (span, is_exact) = match unit {
        "m" | "min" | "mins" | "minute" | "minutes" => (amount.minutes(), true),
        "h" | "hour" | "hours" => (amount.hours(), true),
        "d" | "day" | "days" => (amount.days(), false),
        "w" | "week" | "weeks" => (amount.weeks(), false),
        _ => return None,
    };
    let at = now.checked_add(span).ok()?;
    let part = if is_exact {
        Part::Exactly(at)
    } else {
        Part::Later(at)
    };
    Some((part, length))
}

fn clock(first: &str, second: &str) -> Option<(Part, usize)> {
    let named = match first {
        "noon" => Some(12),
        "midnight" => Some(0),
        _ => None,
    };
    if let Some(hour) = named {
        return Some((Part::Time(time(hour, 0, 0, 0)), 1));
    }
    let halves = ["am", "a.m", "pm", "p.m"];
    let ending = halves.iter().find(|half| first.ends_with(**half));
    let (digits, half, length) = match ending {
        Some(half) => (&first[..first.len() - half.len()], Some(*half), 1),
        None => match halves.iter().find(|half| second == **half) {
            Some(half) => (first, Some(*half), 2),
            None => (first, None, 1),
        },
    };
    let (hour, minute) = match digits.split_once(':') {
        Some((hour, minute)) if minute.len() == 2 => (hour, minute.parse().ok()?),
        Some(_) => return None,
        // A bare number is more likely an amount than a time.
        None => (half.map(|_| digits)?, 0),
    };
    let hour: i8 = hour.parse().ok()?;
    let hour = match half {
        Some(_) if !(1..=12).contains(&hour) => return None,
        Some(half) if half.starts_with('p') => hour % 12 + 12,
        Some(_) => hour % 12,
        None => hour,
    };
    let time = Time::new(hour, minute, 0, 0).ok()?;
    Some((Part::Time(time), length))
}

fn day(first: &str, second: &str, now: DateTime) -> Option<(Part, usize)> {
    let today = now.date();
    let later = |days: i32| today.checked_add(days.days()).ok();
    let date = match first {
        "today" => Some(today),
        "tonight" => return Some((Part::Tonight, 1)),
        "tomorrow" | "tmr" | "tmrw" => later(1),
        _ => weekday(first).and_then(|weekday| today.nth_weekday(1, weekday).ok()),
    };
    if let Some(date) = date {
        return Some((Part::Day(date), 1));
    }
    if let Ok(date) = first.parse::<Date>() {
        return Some((Part::Day(date), 1));
    }
    // "24 dec" or "dec 24"
    let (number, month) = match (month(second), month(first)) {
        (Some(month), _) => (first, month),
        (None, Some(month)) => (second, month),
        (None, None) => return None,
    };
    let number = number.trim_end_matches(|letter: char| letter.is_ascii_alphabetic());
    let number: i8 = number.parse().ok()?;
    let date = Date::new(today.year(), month, number).ok()?;
    let date = if date < today {
        date.checked_add(1.year()).ok()?
    } else {
        date
    };
    Some((Part::Day(date), 2))
}

fn weekday(word: &str) -> Option<Weekday> {
    let names = [
        ("monday", Weekday::Monday),
        ("tuesday", Weekday::Tuesday),
        ("wednesday", Weekday::Wednesday),
        ("thursday", Weekday::Thursday),
        ("friday", Weekday::Friday),
        ("saturday", Weekday::Saturday),
        ("sunday", Weekday::Sunday),
    ];
    let short = ["mon", "tue", "wed", "thu", "fri", "sat", "sun"];
    let position = names.iter().position(|(name, _)| *name == word);
    let position = position.or_else(|| short.iter().position(|name| *name == word))?;
    Some(names[position].1)
}

fn month(word: &str) -> Option<i8> {
    const NAMES: [&str; 12] = [
        "january",
        "february",
        "march",
        "april",
        "may",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
    ];
    let position = NAMES
        .iter()
        .position(|name| *name == word || word.len() == 3 && name.starts_with(word))?;
    i8::try_from(position + 1).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    /// A Monday.
    const TODAY: Date = date(2026, 12, 7);

    fn read(text: &str) -> Result<(String, String), Problem> {
        read_on(text, TODAY)
    }

    fn read_on(text: &str, chosen: Date) -> Result<(String, String), Problem> {
        let now = TODAY.at(18, 44, 0, 0);
        let draft = understand(text, now, chosen)?;
        Ok((draft.text, draft.at.strftime("%m-%d %H:%M").to_string()))
    }

    fn is(text: &str, what: &str, at: &str) {
        assert_eq!(read(text), Ok((what.to_owned(), at.to_owned())), "{text}");
    }

    #[test]
    fn times_mean_today_or_tomorrow() {
        is("call mum 7pm", "call mum", "12-07 19:00");
        is("call mum 6pm", "call mum", "12-08 18:00");
        is("Water the plants 21:30", "Water the plants", "12-07 21:30");
        is("7:15 PM pick up Tom", "pick up Tom", "12-07 19:15");
        is("lunch at noon", "lunch", "12-08 12:00");
        is("lunch 12pm", "lunch", "12-08 12:00");
        is("sleep 12am", "sleep", "12-08 00:00");
        is("call at 9", "call", "12-07 21:00");
        is("call at 8, please", "call please", "12-07 20:00");
    }

    #[test]
    fn days_can_be_named() {
        is("dentist tomorrow 9:30", "dentist", "12-08 09:30");
        is("report friday 10am", "report", "12-11 10:00");
        is("report on Friday", "report", "12-11 09:00");
        is("gym next mon at 7", "gym", "12-14 07:00");
        is("party 24 dec 8pm", "party", "12-24 20:00");
        is("party Dec 24th", "party", "12-24 09:00");
        is("tax 2027-01-31", "tax", "01-31 09:00");
        is("cake 3 march 15:00", "cake", "03-03 15:00");
    }

    #[test]
    fn spans_count_from_now() {
        is("tea in 5 min", "tea", "12-07 18:49");
        is("tea in 5min", "tea", "12-07 18:49");
        is("in 2 hours check the oven", "check the oven", "12-07 20:44");
        is("stretch in an hour", "stretch", "12-07 19:44");
        is("bins in 3 days", "bins", "12-10 18:44");
        is("dentist in 3 days at 9am", "dentist", "12-10 09:00");
        is("dentist at 9:15 in 2 weeks", "dentist", "12-21 09:15");
        is("call in 2 hours at 9pm", "call at 9pm", "12-07 20:44");
    }

    #[test]
    fn tonight_is_the_evening() {
        let at = |text, hour| {
            let now = TODAY.at(hour, 30, 0, 0);
            let draft = understand(text, now, TODAY).unwrap();
            draft.at.strftime("%m-%d %H:%M").to_string()
        };
        assert_eq!(at("call mum tonight at 8", 7), "12-07 20:00");
        assert_eq!(at("call mum tonight 8pm", 7), "12-07 20:00");
        assert_eq!(at("film tonight at 22", 7), "12-07 22:00");
        assert_eq!(at("moon tonight at 2", 7), "12-08 02:00");
        assert_eq!(at("moon tonight at midnight", 7), "12-08 00:00");
        assert_eq!(at("moon tonight at 3", 1), "12-07 03:00");
        assert_eq!(read("call mum tonight"), Err(Problem::NoTime));
    }

    #[test]
    fn the_chosen_day_counts_without_another() {
        let on = |text, day| read_on(text, date(2026, 12, day)).map(|(_, at)| at);
        assert_eq!(on("call mum 6pm", 10).as_deref(), Ok("12-10 18:00"));
        assert_eq!(on("call mum", 10).as_deref(), Ok("12-10 09:00"));
        assert_eq!(
            on("call mum tomorrow 6pm", 10).as_deref(),
            Ok("12-08 18:00")
        );
        // Days that are over can be looked at, but nothing can be added there.
        assert_eq!(on("call mum 8pm", 2).as_deref(), Ok("12-07 20:00"));
    }

    #[test]
    fn numbers_and_names_in_the_text_stay() {
        is("buy 6 eggs 7pm", "buy 6 eggs", "12-07 19:00");
        is("read chapter 10 at 20:00", "read chapter 10", "12-07 20:00");
        is("may the 4th 8pm", "may the 4th", "12-07 20:00");
        is("come in 8pm", "come in", "12-07 20:00");
        is("1:1 with Ann 7pm", "1:1 with Ann", "12-07 19:00");
    }

    #[test]
    fn problems_are_told() {
        assert_eq!(read("call mum"), Err(Problem::NoTime));
        assert_eq!(read("6pm"), Err(Problem::NoText));
        assert_eq!(read(""), Err(Problem::NoTime));
        assert_eq!(read("tea today 5pm"), Err(Problem::Past));
        assert_eq!(read("tea 2020-01-01"), Err(Problem::Past));
        assert_eq!(read("tea 25:00"), Err(Problem::NoTime));
        assert_eq!(read("tea in 99999999999 min"), Err(Problem::NoTime));
    }

    #[test]
    fn any_text_is_survived() {
        for text in [
            "é:é", "at", "in", "in a", "on", ":", "pm", "0pm 13pm", "24 24",
        ] {
            read(text).ok();
        }
        let long = read(&format!("{} 7pm", "ü ".repeat(4000))).unwrap();
        assert_eq!(long.0.chars().count(), LONGEST_TEXT);
    }
}
