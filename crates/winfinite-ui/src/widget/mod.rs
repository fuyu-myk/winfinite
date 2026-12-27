//! Small windows on the desktop. Drawing and Windows are left to others.

pub mod layout;
pub mod month;

use crate::island::Shown;
use serde::de::value::{Error, StringDeserializer};
use serde::{Deserialize, Deserializer, Serialize};
use std::collections::BTreeMap;
use winfinite_platform::pinned::Frame;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Clock,
    Calendar,
    Music,
    Timer,
    Battery,
}

impl Kind {
    pub const ALL: [Kind; 5] = [
        Kind::Clock,
        Kind::Calendar,
        Kind::Music,
        Kind::Timer,
        Kind::Battery,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Kind::Clock => "Clock",
            Kind::Calendar => "Calendar",
            Kind::Music => "Music",
            Kind::Timer => "Timer",
            Kind::Battery => "Battery",
        }
    }

    pub fn shown(self) -> Shown {
        let is_music = self == Kind::Music;
        Shown {
            clock: matches!(self, Kind::Clock | Kind::Calendar),
            timer: self == Kind::Timer,
            track: is_music,
            bars: is_music,
        }
    }
}

/// What the user chose for one widget.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Choice {
    pub is_on: bool,
    pub place: Option<Place>,
}

/// The top left corner in pixels, counted from the main screen.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Place {
    pub x: i32,
    pub y: i32,
    /// How much the widget was enlarged there, in percent.
    pub scale: u32,
    /// The free area of the screen it was on: left, top, width and height.
    pub screen: (i32, i32, i32, i32),
}

impl Place {
    pub fn new(widget: Frame, screen: Frame, scale: u32) -> Place {
        Place {
            x: widget.x,
            y: widget.y,
            scale,
            screen: (screen.x, screen.y, screen.width, screen.height),
        }
    }

    pub fn screen(self) -> Frame {
        let (x, y, width, height) = self.screen;
        Frame {
            x,
            y,
            width,
            height,
        }
    }

    /// How much larger everything is now.
    pub fn factor_to(self, scale: u32) -> f64 {
        f64::from(scale) / f64::from(self.scale.clamp(25, 2500))
    }
}

pub type Choices = BTreeMap<Kind, Choice>;

/// Skips widgets that this version doesn't know.
pub fn read_choices<'de, D: Deserializer<'de>>(source: D) -> Result<Choices, D::Error> {
    let known = |(name, choice)| {
        let kind = Kind::deserialize(StringDeserializer::<Error>::new(name)).ok()?;
        Some((kind, choice))
    };
    let named = BTreeMap::<String, Choice>::deserialize(source)?;
    Ok(named.into_iter().filter_map(known).collect())
}

pub fn is_on(choices: &Choices, kind: Kind) -> bool {
    choices.get(&kind).is_some_and(|choice| choice.is_on)
}
