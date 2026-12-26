use std::ops::Range;

/// Removes a node's span from the source and tidies the surrounding space.
pub fn remove_span(source: &str, span: &Range<usize>) -> String {
    let before = source.get(..span.start).unwrap_or(source).trim_end();
    let after = source.get(span.end..).unwrap_or_default().trim_start();
    match (before.is_empty(), after.is_empty()) {
        (true, _) => after.to_owned(),
        (false, true) => before.to_owned(),
        (false, false) => format!("{before} {after}"),
    }
}

/// Adds a token at the end, separated by one space.
pub fn append(source: &str, token: &str) -> String {
    let before = source.trim_end();
    if before.is_empty() {
        token.to_owned()
    } else {
        format!("{before} {token}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edits_keep_single_spaces() {
        assert_eq!(remove_span("a ext:pdf b", &(2..9)), "a b");
        assert_eq!(remove_span("ext:pdf b", &(0..7)), "b");
        assert_eq!(remove_span("a ext:pdf", &(2..9)), "a");
        assert_eq!(append("a  ", "kind:"), "a kind:");
        assert_eq!(append("", "kind:"), "kind:");
    }
}
