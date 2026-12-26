use crate::color::Color;
use crate::library::builtin;
use serde::{Deserialize, Serialize};
use toml::{Table, Value};

const MAX_FILE_BYTES: usize = 64 * 1024;
const MAX_NAME_CHARS: usize = 60;

/// How the window blends with what is behind it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Surface {
    /// Blurred translucency.
    Acrylic,
    /// A subtle tint taken from the wallpaper.
    Mica,
    /// Plain opacity without blur.
    Transparent,
    /// A solid colour. The lightest option.
    Flat,
}

impl Surface {
    pub const ALL: [Surface; 4] = [
        Surface::Acrylic,
        Surface::Mica,
        Surface::Transparent,
        Surface::Flat,
    ];
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Theme {
    pub name: String,
    pub surface: Surface,
    /// How solid the background is, from 0 to 1. Raised where text would be hard to read.
    pub opacity: f32,
    pub colors: Colors,
    pub shape: Shape,
    pub text: Text,
    pub layout: Layout,
    pub motion: Motion,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Colors {
    pub background: Color,
    pub text: Color,
    pub muted: Color,
    pub accent: Color,
    pub selection: Color,
    pub border: Color,
    pub chip: Color,
    pub error: Color,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Shape {
    pub radius: f32,
    pub row_radius: f32,
    pub chip_radius: f32,
    pub border: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Text {
    /// An installed font. The system font is used when it is missing.
    pub font: String,
    pub query: f32,
    pub name: f32,
    pub detail: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    pub width: f32,
    pub row_height: f32,
    /// How many results fit without scrolling.
    pub rows: u16,
    pub padding: f32,
    pub gap: f32,
    pub icon: f32,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Motion {
    /// Zero turns animation off.
    pub milliseconds: u16,
}

#[derive(Debug, Clone, PartialEq, thiserror::Error)]
pub enum ThemeError {
    #[error("the theme file is too large")]
    TooLarge,
    #[error("{0}")]
    Syntax(String),
    #[error("there is no built-in theme called \"{0}\" to start from")]
    UnknownBase(String),
    #[error("{name} has to be between {min} and {max}")]
    OutOfRange {
        name: &'static str,
        min: f32,
        max: f32,
    },
    #[error("the theme's name has to be between 1 and {MAX_NAME_CHARS} characters long")]
    Name,
}

impl From<toml::de::Error> for ThemeError {
    fn from(error: toml::de::Error) -> Self {
        ThemeError::Syntax(error.to_string().trim_end().to_owned())
    }
}

impl Default for Theme {
    fn default() -> Theme {
        Theme {
            name: "Plain".to_owned(),
            surface: Surface::Flat,
            opacity: 1.0,
            colors: Colors {
                background: Color::gray(0x18),
                text: Color::gray(0xF4),
                muted: Color::gray(0xB0),
                accent: Color::gray(0xFF),
                selection: Color::WHITE.with_opacity(0.15),
                border: Color::WHITE.with_opacity(0.15),
                chip: Color::WHITE.with_opacity(0.1),
                error: Color::gray(0xFF),
            },
            shape: Shape {
                radius: 8.0,
                row_radius: 6.0,
                chip_radius: 6.0,
                border: 1.0,
            },
            text: Text {
                font: String::new(),
                query: 20.0,
                name: 14.0,
                detail: 12.0,
            },
            layout: Layout {
                width: 720.0,
                row_height: 48.0,
                rows: 8,
                padding: 12.0,
                gap: 8.0,
                icon: 28.0,
            },
            motion: Motion { milliseconds: 0 },
        }
    }
}

impl Theme {
    /// Reads a theme file. `base` names a built-in theme that supplies everything left out.
    pub fn parse(text: &str) -> Result<Theme, ThemeError> {
        if text.len() > MAX_FILE_BYTES {
            return Err(ThemeError::TooLarge);
        }
        // Reports the position of mistakes in the file, which the merged table no longer has.
        toml::from_str::<Partial>(text)?;
        let theme: Theme = with_base(text.parse()?)?.try_into()?;
        theme.checked()
    }

    pub fn to_toml(&self) -> Result<String, ThemeError> {
        toml::to_string(self).map_err(|e| ThemeError::Syntax(e.to_string()))
    }

    pub fn checked(self) -> Result<Theme, ThemeError> {
        let name_chars = self.name.trim().chars().count();
        if !(1..=MAX_NAME_CHARS).contains(&name_chars) {
            return Err(ThemeError::Name);
        }
        let Theme {
            shape,
            text,
            layout,
            ..
        } = &self;
        for (name, value, min, max) in [
            ("opacity", self.opacity, 0.0, 1.0),
            ("shape.radius", shape.radius, 0.0, 40.0),
            ("shape.row_radius", shape.row_radius, 0.0, 40.0),
            ("shape.chip_radius", shape.chip_radius, 0.0, 40.0),
            ("shape.border", shape.border, 0.0, 6.0),
            ("text.query", text.query, 10.0, 48.0),
            ("text.name", text.name, 9.0, 32.0),
            ("text.detail", text.detail, 8.0, 28.0),
            ("layout.width", layout.width, 360.0, 1600.0),
            ("layout.row_height", layout.row_height, 24.0, 120.0),
            ("layout.rows", f32::from(layout.rows), 3.0, 20.0),
            ("layout.padding", layout.padding, 0.0, 40.0),
            ("layout.gap", layout.gap, 0.0, 40.0),
            ("layout.icon", layout.icon, 0.0, 64.0),
            (
                "motion.milliseconds",
                f32::from(self.motion.milliseconds),
                0.0,
                1000.0,
            ),
        ] {
            if !(min..=max).contains(&value) {
                return Err(ThemeError::OutOfRange { name, min, max });
            }
        }
        Ok(self)
    }
}

/// The same file with everything optional.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[expect(dead_code, reason = "only checked, never read")]
struct Partial {
    base: Option<String>,
    name: Option<String>,
    surface: Option<Surface>,
    opacity: Option<f32>,
    colors: Option<PartialColors>,
    shape: Option<PartialShape>,
    text: Option<PartialText>,
    layout: Option<PartialLayout>,
    motion: Option<Motion>,
}

macro_rules! partial {
    ($name:ident { $($field:ident: $kind:ty),* $(,)? }) => {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        #[expect(dead_code, reason = "only checked, never read")]
        struct $name { $($field: Option<$kind>),* }
    };
}

partial!(PartialColors {
    background: Color,
    text: Color,
    muted: Color,
    accent: Color,
    selection: Color,
    border: Color,
    chip: Color,
    error: Color,
});
partial!(PartialShape {
    radius: f32,
    row_radius: f32,
    chip_radius: f32,
    border: f32,
});
partial!(PartialText {
    font: String,
    query: f32,
    name: f32,
    detail: f32,
});
partial!(PartialLayout {
    width: f32,
    row_height: f32,
    rows: u16,
    padding: f32,
    gap: f32,
    icon: f32,
});

fn with_base(mut table: Table) -> Result<Table, ThemeError> {
    let base = match table.remove("base") {
        Some(Value::String(base)) => base,
        _ => return Ok(table),
    };
    let source = builtin(&base).ok_or(ThemeError::UnknownBase(base))?;
    let mut merged = with_base(source.parse()?)?;
    merge(&mut merged, table);
    Ok(merged)
}

fn merge(below: &mut Table, above: Table) {
    for (key, value) in above {
        match (below.get_mut(&key), value) {
            (Some(Value::Table(below)), Value::Table(above)) => merge(below, above),
            (_, value) => {
                below.insert(key, value);
            }
        }
    }
}
