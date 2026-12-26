use super::FilterKey;
use std::fmt;
use std::ops::Range;

/// Explains why part of a query is being treated as plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Hint {
    pub span: Range<usize>,
    pub kind: HintKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum HintKind {
    MissingValue(FilterKey),
    UnclosedQuote,
    BadExtension,
    UnknownKind,
    UnknownFolder,
    BadSize,
    BadDate,
    ReversedRange,
    TooLong,
}

impl fmt::Display for HintKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            HintKind::MissingValue(FilterKey::Ext) => "Add an extension, such as ext:pdf",
            HintKind::MissingValue(FilterKey::Kind) => "Add a kind, such as kind:image",
            HintKind::MissingValue(FilterKey::In) => "Add a folder, such as in:downloads",
            HintKind::MissingValue(FilterKey::Size) => "Add a size, such as size:>100mb",
            HintKind::MissingValue(FilterKey::Modified) => "Add a date, such as modified:week",
            HintKind::UnclosedQuote => "Close the quote to finish this filter",
            HintKind::BadExtension => "Extensions can't contain spaces or path characters",
            HintKind::UnknownKind => {
                "Kinds: image, video, audio, document, code, archive, folder, app"
            }
            HintKind::UnknownFolder => {
                "Use home, desktop, documents, downloads, pictures, music, videos or a full path"
            }
            HintKind::BadSize => "Sizes look like >100mb, <=2gb or 10mb..1gb",
            HintKind::BadDate => {
                "Dates: today, yesterday, week, month, year, or 2026-12-01..2026-12-25"
            }
            HintKind::ReversedRange => "The range ends before it starts",
            HintKind::TooLong => "The rest of this search is too long and was ignored",
        })
    }
}
