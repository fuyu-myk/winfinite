use jiff::civil::{Date, Weekday};

pub type Week = [Option<i8>; 7];

/// The days of the weeks in this month, with gaps before the first and after the last.
pub fn weeks(date: Date, start: Weekday) -> Vec<Week> {
    let before = usize::from(date.first_of_month().weekday().since(start).unsigned_abs());
    let days: Vec<Option<i8>> = std::iter::repeat_n(None, before)
        .chain((1..=date.days_in_month()).map(Some))
        .collect();
    days.chunks(7)
        .map(|days| std::array::from_fn(|index| days.get(index).copied().flatten()))
        .collect()
}

/// One letter for each day of the week.
pub fn letters(start: Weekday) -> [char; 7] {
    const LETTERS: [char; 7] = ['M', 'T', 'W', 'T', 'F', 'S', 'S'];
    let first = usize::from(start.to_monday_zero_offset().unsigned_abs());
    std::array::from_fn(|index| LETTERS[(first + index) % 7])
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::civil::date;

    #[test]
    fn months_start_on_the_right_day() {
        let december = date(2026, 12, 26);
        let weeks_of = |start| weeks(december, start);
        let from_monday = weeks_of(Weekday::Monday);
        assert_eq!(from_monday[0][..3], [None, Some(1), Some(2)]);
        assert_eq!(from_monday.len(), 5);
        assert_eq!(
            from_monday[4][..5],
            [Some(28), Some(29), Some(30), Some(31), None]
        );
        let from_sunday = weeks_of(Weekday::Sunday);
        assert_eq!(from_sunday[0][..4], [None, None, Some(1), Some(2)]);
        assert_eq!(
            letters(Weekday::Sunday),
            ['S', 'M', 'T', 'W', 'T', 'F', 'S']
        );
        assert_eq!(letters(Weekday::Monday)[0], 'M');
    }

    #[test]
    fn months_have_four_to_six_weeks() {
        assert_eq!(weeks(date(2027, 2, 1), Weekday::Monday).len(), 4);
        assert_eq!(weeks(date(2026, 8, 1), Weekday::Monday).len(), 6);
        let leap = weeks(date(2028, 2, 10), Weekday::Monday);
        assert_eq!(leap.iter().flatten().flatten().max(), Some(&29));
    }
}
