//! Conversions between Windows FILETIME ticks and Unix seconds.

const TICKS_PER_SECOND: i64 = 10_000_000;
const SECONDS_1601_TO_1970: i64 = 11_644_473_600;

pub fn unix_from_filetime(ticks: u64) -> i64 {
    (ticks / TICKS_PER_SECOND as u64) as i64 - SECONDS_1601_TO_1970
}

/// Clamps to the range that FILETIME can hold.
pub fn filetime_from_unix(seconds: i64) -> u64 {
    let ticks = seconds
        .saturating_add(SECONDS_1601_TO_1970)
        .saturating_mul(TICKS_PER_SECOND);
    u64::try_from(ticks).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn converts_known_dates() {
        assert_eq!(unix_from_filetime(116_444_736_000_000_000), 0);
        assert_eq!(filetime_from_unix(0), 116_444_736_000_000_000);
        assert_eq!(
            unix_from_filetime(filetime_from_unix(1_766_707_200)),
            1_766_707_200
        );
        assert_eq!(unix_from_filetime(0), -SECONDS_1601_TO_1970);
        assert_eq!(filetime_from_unix(i64::MIN), 0);
    }
}
