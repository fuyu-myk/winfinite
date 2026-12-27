//! Theme files, and the rules that keep them readable. Independent of any UI toolkit.
#![forbid(unsafe_code)]

mod color;
mod library;
mod resolve;
mod theme;
mod wallpaper;

pub use color::Color;
pub use library::{Library, LibraryError, ThemeInfo};
pub use resolve::{Environment, HighContrast, Palette, Resolved, resolve};
pub use theme::{
    COLOR_SLOTS, ColorSlot, Colors, Layout, Motion, NUMBERS, Number, Shape, Surface, Text, Theme,
    ThemeError,
};
pub use wallpaper::accent_of;
