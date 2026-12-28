//! What the user chose for the dock.

use super::programs::Pin;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Deserializer, Serialize};
use std::ops::RangeInclusive;
use toml::Value;
use winfinite_platform::bar;
use winfinite_theme::Color;

const MOST_PINS: usize = 100;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Edge {
    #[default]
    Bottom,
    Left,
    Right,
}

impl From<Edge> for bar::Edge {
    fn from(edge: Edge) -> Self {
        match edge {
            Edge::Bottom => bar::Edge::Bottom,
            Edge::Left => bar::Edge::Left,
            Edge::Right => bar::Edge::Right,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Align {
    #[default]
    Centre,
    Start,
}

/// What marks a program that is running.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Mark {
    #[default]
    Dot,
    Line,
    None,
}

/// How much icons grow under the mouse.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Growth {
    #[default]
    Off,
    Little,
    Lot,
}

impl Growth {
    /// The size of the icon right under the mouse, as a share of its own.
    pub fn factor(self) -> f32 {
        match self {
            Growth::Off => 1.0,
            Growth::Little => 1.35,
            Growth::Lot => 1.8,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Part {
    Start,
    Search,
    Programs,
    Arrow,
    Battery,
    Clock,
}

impl Part {
    pub const ALL: [Part; 6] = [
        Part::Start,
        Part::Search,
        Part::Programs,
        Part::Arrow,
        Part::Battery,
        Part::Clock,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Part::Start => "Start",
            Part::Search => "Search",
            Part::Programs => "Programs",
            Part::Arrow => "Arrow",
            Part::Battery => "Battery",
            Part::Clock => "Time and date",
        }
    }
}

macro_rules! names {
    ($($kind:ident { $($variant:ident: $name:literal),+ })+) => {$(
        impl $kind {
            pub const CHOICES: &[$kind] = &[$($kind::$variant),+];
        }

        impl std::fmt::Display for $kind {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(match self {
                    $($kind::$variant => $name),+
                })
            }
        }
    )+};
}

names! {
    Edge { Bottom: "Bottom", Left: "Left", Right: "Right" }
    Align { Centre: "In the middle", Start: "At the start" }
    Mark { Dot: "Dot", Line: "Line", None: "Nothing" }
    Growth { Off: "Not at all", Little: "A little", Lot: "A lot" }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[expect(clippy::struct_excessive_bools, reason = "each one is a switch")]
pub struct Options {
    pub is_on: bool,
    /// The side of an icon in logical pixels.
    pub icon: u16,
    pub spacing: u16,
    pub edge: Edge,
    /// Leaves a gap to the edge of the screen.
    pub is_floating: bool,
    pub align: Align,
    pub radius: u16,
    /// In percent.
    pub opacity: u16,
    /// Replaces the background of the theme.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<Color>,
    pub has_border: bool,
    pub mark: Mark,
    pub growth: Growth,
    pub has_labels: bool,
    /// Stays away until the mouse touches the edge.
    pub hides_itself: bool,
    /// All parts in their order.
    pub parts: Vec<Part>,
    pub hidden: Vec<Part>,
    /// Whether the program started with Windows before the dock needed it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub started_before: Option<bool>,
    /// Nothing until they were taken over from the taskbar.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pins: Option<Vec<Pin>>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            is_on: false,
            icon: 30,
            spacing: 12,
            edge: Edge::default(),
            is_floating: true,
            align: Align::default(),
            radius: 16,
            opacity: 90,
            color: None,
            has_border: true,
            mark: Mark::default(),
            growth: Growth::default(),
            has_labels: true,
            hides_itself: false,
            parts: Part::ALL.to_vec(),
            hidden: Vec::new(),
            started_before: None,
            pins: None,
        }
    }
}

impl Options {
    pub const ICON: RangeInclusive<u16> = 24..=72;
    pub const SPACING: RangeInclusive<u16> = 0..=32;
    pub const RADIUS: RangeInclusive<u16> = 0..=36;
    pub const OPACITY: RangeInclusive<u16> = 20..=100;

    pub fn is_shown(&self, part: Part) -> bool {
        !self.hidden.contains(&part)
    }

    pub fn show(&mut self, part: Part, is_shown: bool) {
        self.hidden.retain(|hidden| *hidden != part);
        // Nobody could start anything without them.
        if !is_shown && part != Part::Programs {
            self.hidden.push(part);
        }
    }

    /// Moves a part one place towards the start or the end.
    pub fn shift(&mut self, part: Part, is_later: bool) {
        let Some(from) = self.parts.iter().position(|other| *other == part) else {
            return;
        };
        let to = if is_later {
            from + 1
        } else {
            from.wrapping_sub(1)
        };
        if to < self.parts.len() {
            self.parts.swap(from, to);
        }
    }

    /// Values that can't be used are replaced one by one, so that the others stay.
    fn from_value(value: &Value) -> Options {
        let usual = Options::default();
        let size = |key, range: RangeInclusive<u16>, usual| {
            pick(value, key, i64::from(usual)).clamp((*range.start()).into(), (*range.end()).into())
                as u16
        };
        let mut options = Options {
            is_on: pick(value, "is_on", usual.is_on),
            icon: size("icon", Self::ICON, usual.icon),
            spacing: size("spacing", Self::SPACING, usual.spacing),
            edge: pick(value, "edge", usual.edge),
            is_floating: pick(value, "is_floating", usual.is_floating),
            align: pick(value, "align", usual.align),
            radius: size("radius", Self::RADIUS, usual.radius),
            opacity: size("opacity", Self::OPACITY, usual.opacity),
            color: find(value, "color"),
            has_border: pick(value, "has_border", usual.has_border),
            mark: pick(value, "mark", usual.mark),
            growth: pick(value, "growth", usual.growth),
            has_labels: pick(value, "has_labels", usual.has_labels),
            hides_itself: pick(value, "hides_itself", usual.hides_itself),
            parts: complete(list(value, "parts").unwrap_or_default()),
            hidden: Vec::new(),
            started_before: find(value, "started_before"),
            pins: list(value, "pins"),
        };
        for part in list(value, "hidden").unwrap_or_default() {
            options.show(part, false);
        }
        if let Some(pins) = &mut options.pins {
            pins.retain(|pin: &Pin| pin.is_usable());
            pins.truncate(MOST_PINS);
        }
        options
    }
}

/// Reads the options without ever failing.
pub fn read<'de, D: Deserializer<'de>>(source: D) -> Result<Options, D::Error> {
    Value::deserialize(source).map(|value| Options::from_value(&value))
}

fn find<T: DeserializeOwned>(value: &Value, key: &str) -> Option<T> {
    value.get(key)?.clone().try_into().ok()
}

fn pick<T: DeserializeOwned>(value: &Value, key: &str, usual: T) -> T {
    find(value, key).unwrap_or(usual)
}

/// Skips what this version doesn't know.
fn list<T: DeserializeOwned>(value: &Value, key: &str) -> Option<Vec<T>> {
    let entries = value.get(key)?.as_array()?.iter();
    Some(
        entries
            .filter_map(|entry| entry.clone().try_into().ok())
            .collect(),
    )
}

/// Every part once.
fn complete(parts: Vec<Part>) -> Vec<Part> {
    parts
        .into_iter()
        .chain(Part::ALL)
        .fold(Vec::new(), |mut all, part| {
            if !all.contains(&part) {
                all.push(part);
            }
            all
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read_text(text: &str) -> Options {
        Options::from_value(&toml::from_str(text).unwrap())
    }

    #[test]
    fn options_survive_a_restart() {
        let mut options = Options {
            is_on: true,
            icon: 48,
            edge: Edge::Left,
            color: Some(Color::gray(20)),
            growth: Growth::Lot,
            started_before: Some(false),
            pins: Some(vec![Pin {
                name: "Files".to_owned(),
                id: None,
                path: r"C:\Windows\explorer.exe".to_owned(),
                link: None,
            }]),
            ..Options::default()
        };
        options.show(Part::Battery, false);
        options.shift(Part::Clock, false);
        assert_eq!(read_text(&toml::to_string(&options).unwrap()), options);
        assert_eq!(read_text(""), Options::default());
    }

    #[test]
    fn damaged_values_are_replaced_one_by_one() {
        let options = read_text(
            "is_on = true\nicon = 9000\nspacing = -4\nopacity = 3\nradius = \"big\"\n\
             edge = \"top\"\ncolor = \"blue\"\nmark = \"line\"\n\
             parts = [\"clock\", \"weather\", \"clock\", 3]\nhidden = [\"programs\", \"arrow\"]\n\
             pins = [3, { name = \"x\", path = \"C:\\\\x.exe\" }, { name = \"nothing\" }]",
        );
        assert!(options.is_on);
        assert_eq!(
            (options.icon, options.spacing, options.opacity),
            (72, 0, 20)
        );
        assert_eq!((options.radius, options.edge), (16, Edge::Bottom));
        assert_eq!((options.color, options.mark), (None, Mark::Line));
        assert_eq!(options.parts[..2], [Part::Clock, Part::Start]);
        assert_eq!(options.parts.len(), Part::ALL.len());
        assert_eq!(options.hidden, [Part::Arrow]);
        assert_eq!(options.pins.unwrap().len(), 1);
        assert_eq!(Options::from_value(&Value::Integer(3)), Options::default());
    }

    #[test]
    fn parts_move_within_the_dock() {
        let mut options = Options::default();
        options.shift(Part::Start, false);
        options.shift(Part::Clock, true);
        assert_eq!(options.parts, Part::ALL);
        options.shift(Part::Search, false);
        assert_eq!(options.parts[..2], [Part::Search, Part::Start]);
        options.show(Part::Programs, false);
        assert!(options.is_shown(Part::Programs));
        options.show(Part::Clock, false);
        options.show(Part::Clock, false);
        assert_eq!(options.hidden, [Part::Clock]);
        options.show(Part::Clock, true);
        assert!(options.is_shown(Part::Clock));
    }
}
