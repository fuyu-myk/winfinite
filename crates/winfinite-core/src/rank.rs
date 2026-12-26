use crate::matcher::{TextMatch, TextMatcher, file_name, folded_path};
use std::path::Path;

/// Match quality, worst first. `Fuzzy` carries a quality from 0 to 999.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchClass {
    Fuzzy(u16),
    Substring,
    WordStart,
    Prefix,
    Exact,
}

pub const APP_BONUS: i32 = 450;
pub const MAX_USAGE_BOOST: i32 = 1500;
/// Fuzzy matching runs only when a search finds fewer results than this.
pub const FUZZY_BELOW: usize = 10;

const CLASS_STEP: i32 = 1000;
const COVERAGE_WEIGHT: usize = 200;
const DEPTH_WEIGHT: i32 = 12;
const MAX_DEPTH: i32 = 16;
const NOISY_PENALTY: i32 = 1500;

const NOISY_FOLDERS: [&[u8]; 4] = [b"node_modules", b"target", b".git", b"$recycle.bin"];
const NOISY_ROOT_FOLDERS: [&[u8]; 1] = [b"windows"];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Placement {
    /// Number of folders above the entry, not counting the drive.
    pub depth: u8,
    /// True when an ancestor is a noisy folder.
    pub noisy: bool,
}

pub fn score(found: TextMatch, name_len: usize, place: Placement) -> i32 {
    let class = match found.class {
        MatchClass::Fuzzy(quality) => i32::from(quality.min(999)) - CLASS_STEP,
        MatchClass::Substring => 0,
        MatchClass::WordStart => CLASS_STEP,
        MatchClass::Prefix => 2 * CLASS_STEP,
        MatchClass::Exact => 3 * CLASS_STEP,
    };
    let coverage = COVERAGE_WEIGHT * found.needle_len.min(name_len) / name_len.max(1);
    class + coverage as i32 + place_score(place)
}

pub fn place_score(place: Placement) -> i32 {
    let depth = i32::from(place.depth).min(MAX_DEPTH) * DEPTH_WEIGHT;
    let noisy = if place.noisy { NOISY_PENALTY } else { 0 };
    -(depth + noisy)
}

/// Whether entries below this folder rank lower. Takes a folded name.
pub fn is_noisy_folder(name: &[u8], at_root: bool) -> bool {
    NOISY_FOLDERS.contains(&name) || (at_root && NOISY_ROOT_FOLDERS.contains(&name))
}

pub fn placement(folded_path: &[u8]) -> Placement {
    let mut parts = folded_path
        .split(|&b| b == b'\\' || b == b'/')
        .filter(|part| !part.is_empty() && !part.ends_with(b":"))
        .peekable();
    let mut depth = 0u8;
    let mut noisy = false;
    while let Some(part) = parts.next() {
        if parts.peek().is_none() {
            break;
        }
        noisy |= is_noisy_folder(part, depth == 0);
        depth = depth.saturating_add(1);
    }
    Placement { depth, noisy }
}

/// Scores a full path, or `None` when its name doesn't match at all.
pub fn score_path(matcher: &TextMatcher, path: &Path) -> Option<i32> {
    let folded = folded_path(path);
    let name = file_name(&folded);
    let place = placement(&folded);
    if !matcher.has_required() {
        return matcher
            .classify(name, &mut Vec::new())
            .map(|_| place_score(place));
    }
    score_name(matcher, name).map(|base| base + place_score(place))
}

/// Scores a folded name on its own, falling back to a fuzzy match.
pub fn score_name(matcher: &TextMatcher, name: &[u8]) -> Option<i32> {
    let mut scratch = Vec::new();
    let found = match matcher.classify(name, &mut scratch) {
        Some(found) => found,
        None => matcher.classify_fuzzy(name, &mut scratch)?,
    };
    let nowhere = Placement {
        depth: 0,
        noisy: false,
    };
    Some(score(found, name.len(), nowhere))
}
