//! Clickable filters below the search field.

use winfinite_core::query::{HintKind, Parsed, append, remove_span};
use winfinite_core::{Filter, FilterKey, Kind, KnownFolder};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Chip {
    pub label: String,
    /// What the search field contains after a click.
    pub becomes: String,
    pub role: Role,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    /// Part of the search. A click removes it.
    Active,
    /// Can be added.
    Suggestion,
}

/// Offered in this order.
const SUGGESTED: [FilterKey; 4] = [
    FilterKey::Ext,
    FilterKey::Kind,
    FilterKey::In,
    FilterKey::Size,
];

/// Filters in use come first, then values for a filter without one, or else more filters.
pub fn chips(source: &str, parsed: &Parsed, supported: &[FilterKey]) -> Vec<Chip> {
    let mut chips: Vec<Chip> = parsed
        .query
        .nodes
        .iter()
        .filter(|node| matches!(node.term, winfinite_core::Term::Filter(_)))
        .map(|node| Chip {
            label: source.get(node.span.clone()).unwrap_or_default().to_owned(),
            becomes: remove_span(source, &node.span),
            role: Role::Active,
        })
        .collect();
    let suggestion = |label: String, becomes: String| Chip {
        label,
        becomes,
        role: Role::Suggestion,
    };
    let unfinished = parsed.hints.iter().find_map(|hint| match hint.kind {
        HintKind::MissingValue(key) => Some((key, hint.span.clone())),
        _ => None,
    });
    if let Some((key, span)) = unfinished {
        let prefix = source.get(span.clone()).unwrap_or_default();
        let rest = remove_span(source, &span);
        chips.extend(values(key).into_iter().map(|value| {
            let becomes = append(&rest, &format!("{prefix}{value}")) + " ";
            suggestion(value, becomes)
        }));
        return chips;
    }
    let is_used = |key| {
        let mut filters = parsed.query.filters();
        filters.any(|(filter, _): (&Filter, bool)| filter.key() == key)
    };
    chips.extend(
        SUGGESTED
            .into_iter()
            .filter(|key| supported.contains(key) && !is_used(*key))
            .map(|key| {
                let token = format!("{}:", key.name());
                suggestion(token.clone(), append(source, &token))
            }),
    );
    chips
}

fn values(key: FilterKey) -> Vec<String> {
    let fixed = |values: &[&str]| values.iter().map(|value| (*value).to_owned()).collect();
    match key {
        FilterKey::Ext => fixed(&["pdf", "docx", "xlsx", "txt", "jpg", "png", "zip"]),
        FilterKey::Kind => Kind::ALL
            .iter()
            .map(|kind| kind.name().to_owned())
            .collect(),
        FilterKey::In => KnownFolder::ALL
            .iter()
            .map(|folder| folder.alias().to_owned())
            .collect(),
        FilterKey::Size => fixed(&["<1mb", ">10mb", ">100mb", ">1gb"]),
        FilterKey::Modified => fixed(&["today", "yesterday", "week", "month", "year"]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use winfinite_core::{ParseContext, parse};

    fn chips_for(source: &str) -> Vec<Chip> {
        chips(source, &parsed(source), &FilterKey::ALL)
    }

    fn parsed(source: &str) -> Parsed {
        let context = ParseContext {
            now: &jiff::Zoned::now(),
            folders: &|_| Some(PathBuf::from(r"C:\Users\me")),
            fold_kana: false,
        };
        parse(source, &context)
    }

    fn labels(chips: &[Chip]) -> Vec<&str> {
        chips.iter().map(|chip| chip.label.as_str()).collect()
    }

    #[test]
    fn filters_can_be_added_and_removed() {
        let chips = chips_for("report ext:pdf");
        assert_eq!(labels(&chips), ["ext:pdf", "kind:", "in:", "size:"]);
        assert_eq!(chips[0].role, Role::Active);
        assert_eq!(chips[0].becomes, "report");
        assert_eq!(chips[1].becomes, "report ext:pdf kind:");
        let only_kind = super::chips("a", &parsed("a"), &[FilterKey::Kind]);
        assert_eq!(labels(&only_kind), ["kind:"]);
    }

    #[test]
    fn every_offered_value_is_understood() {
        for key in FilterKey::ALL {
            let source = format!("report {}:", key.name());
            let chips = chips_for(&source);
            assert!(chips.len() > 3, "{source}");
            for chip in chips {
                let result = parsed(&chip.becomes);
                assert!(result.hints.is_empty(), "{}", chip.becomes);
                assert_eq!(result.query.filters().count(), 1, "{}", chip.becomes);
            }
        }
    }
}
