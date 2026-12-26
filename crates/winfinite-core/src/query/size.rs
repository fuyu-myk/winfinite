use super::{HintKind, SizeRange};

pub(super) fn parse_size(value: &str) -> Result<SizeRange, HintKind> {
    if let Some((from, to)) = value.split_once("..") {
        let min = if from.is_empty() { 0 } else { bytes(from)? };
        let max = if to.is_empty() { u64::MAX } else { bytes(to)? };
        return match (from.is_empty() && to.is_empty(), min > max) {
            (true, _) => Err(HintKind::BadSize),
            (_, true) => Err(HintKind::ReversedRange),
            _ => Ok(SizeRange { min, max }),
        };
    }
    let range = |min, max| Ok(SizeRange { min, max });
    if let Some(rest) = value.strip_prefix(">=") {
        range(bytes(rest)?, u64::MAX)
    } else if let Some(rest) = value.strip_prefix("<=") {
        range(0, bytes(rest)?)
    } else if let Some(rest) = value.strip_prefix('>') {
        range(bytes(rest)?.saturating_add(1), u64::MAX)
    } else if let Some(rest) = value.strip_prefix('<') {
        range(0, bytes(rest)?.checked_sub(1).ok_or(HintKind::BadSize)?)
    } else {
        Err(HintKind::BadSize)
    }
}

fn bytes(text: &str) -> Result<u64, HintKind> {
    let split = text
        .find(|c: char| !c.is_ascii_digit() && c != '.')
        .unwrap_or(text.len());
    let (number, unit) = text.split_at(split);
    let shift = match unit.to_ascii_lowercase().as_str() {
        "" | "b" => 0,
        "k" | "kb" => 10,
        "m" | "mb" => 20,
        "g" | "gb" => 30,
        "t" | "tb" => 40,
        _ => return Err(HintKind::BadSize),
    };
    let (whole, fraction) = number.split_once('.').unwrap_or((number, ""));
    if whole.is_empty() || fraction.contains('.') || (number.contains('.') && fraction.is_empty()) {
        return Err(HintKind::BadSize);
    }
    let whole: u64 = whole.parse().map_err(|_| HintKind::BadSize)?;
    let whole = whole.checked_mul(1 << shift).ok_or(HintKind::BadSize)?;
    let digits = &fraction[..fraction.len().min(6)];
    let part = match digits {
        "" => 0,
        _ => {
            let value: u64 = digits.parse().map_err(|_| HintKind::BadSize)?;
            (value << shift) / 10u64.pow(digits.len() as u32)
        }
    };
    whole.checked_add(part).ok_or(HintKind::BadSize)
}

#[cfg(test)]
mod tests {
    use super::*;

    const MB: u64 = 1024 * 1024;

    #[test]
    fn comparisons_and_ranges() {
        let parsed = |s| parse_size(s).map(|r| (r.min, r.max));
        assert_eq!(parsed(">100mb"), Ok((100 * MB + 1, u64::MAX)));
        assert_eq!(parsed(">=100MB"), Ok((100 * MB, u64::MAX)));
        assert_eq!(parsed("<1kb"), Ok((0, 1023)));
        assert_eq!(parsed("<=1k"), Ok((0, 1024)));
        assert_eq!(parsed("10mb..1gb"), Ok((10 * MB, 1024 * MB)));
        assert_eq!(parsed("10mb.."), Ok((10 * MB, u64::MAX)));
        assert_eq!(parsed(">1.5mb"), Ok((MB + MB / 2 + 1, u64::MAX)));
    }

    #[test]
    fn rejects_bad_sizes() {
        for text in [
            "",
            "10mb",
            ">",
            ">mb",
            ">10xb",
            "..",
            "<0",
            ">1..2.3",
            ">99999999999tb",
            ">1.",
        ] {
            assert!(parse_size(text).is_err(), "{text}");
        }
        assert_eq!(parse_size("1gb..1mb"), Err(HintKind::ReversedRange));
    }
}
