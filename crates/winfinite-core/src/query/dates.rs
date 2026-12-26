use super::{HintKind, TimeRange};
use jiff::civil::Date;
use jiff::{ToSpan, Zoned};

/// `week`, `month` and `year` cover the last 7, 30 and 365 days, including today.
pub(super) fn parse_modified(value: &str, now: &Zoned) -> Result<TimeRange, HintKind> {
    let today = now.date();
    let days_back = |days: i64| {
        today
            .checked_sub(days.days())
            .map_err(|_| HintKind::BadDate)
    };
    let (first, last) = match value.to_ascii_lowercase().as_str() {
        "today" => (today, today),
        "yesterday" => (days_back(1)?, days_back(1)?),
        "week" => (days_back(6)?, today),
        "month" => (days_back(29)?, today),
        "year" => (days_back(364)?, today),
        other => match other.split_once("..") {
            Some((from, to)) => (date(from)?, date(to)?),
            None => (date(other)?, date(other)?),
        },
    };
    if first > last {
        return Err(HintKind::ReversedRange);
    }
    let start_of = |date: Date| {
        date.to_zoned(now.time_zone().clone())
            .map(|zoned| zoned.timestamp().as_second())
            .map_err(|_| HintKind::BadDate)
    };
    Ok(TimeRange {
        start: start_of(first)?,
        end: start_of(last.tomorrow().map_err(|_| HintKind::BadDate)?)?,
    })
}

fn date(text: &str) -> Result<Date, HintKind> {
    let well_formed = text.len() == 10
        && text.bytes().enumerate().all(|(i, b)| match i {
            4 | 7 => b == b'-',
            _ => b.is_ascii_digit(),
        });
    if !well_formed {
        return Err(HintKind::BadDate);
    }
    text.parse().map_err(|_| HintKind::BadDate)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range(value: &str) -> Result<(i64, i64), HintKind> {
        let now: Zoned = "2026-12-26T15:00:00+09:00[Asia/Tokyo]".parse().unwrap();
        parse_modified(value, &now).map(|r| (r.start, r.end))
    }

    fn at(text: &str) -> i64 {
        text.parse::<jiff::Timestamp>().unwrap().as_second()
    }

    #[test]
    fn relative_dates_use_local_days() {
        let end = at("2026-12-27T00:00:00+09:00");
        assert_eq!(range("today"), Ok((at("2026-12-26T00:00:00+09:00"), end)));
        assert_eq!(range("Week"), Ok((at("2026-12-20T00:00:00+09:00"), end)));
        assert_eq!(
            range("yesterday"),
            Ok((
                at("2026-12-25T00:00:00+09:00"),
                at("2026-12-26T00:00:00+09:00")
            ))
        );
    }

    #[test]
    fn explicit_ranges_include_the_last_day() {
        assert_eq!(
            range("2026-12-01..2026-12-25"),
            Ok((
                at("2026-12-01T00:00:00+09:00"),
                at("2026-12-26T00:00:00+09:00")
            ))
        );
    }

    #[test]
    fn rejects_bad_dates() {
        for text in [
            "",
            "wee",
            "2026-13-01",
            "2026-12",
            "2026-12-01..",
            "20261201",
        ] {
            assert_eq!(range(text), Err(HintKind::BadDate), "{text}");
        }
        assert_eq!(
            range("2026-12-25..2026-12-01"),
            Err(HintKind::ReversedRange)
        );
    }
}
