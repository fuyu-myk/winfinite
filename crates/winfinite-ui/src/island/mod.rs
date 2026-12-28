//! The small black shape at the top of the desktop that opens into panels and the launcher.

pub mod clips;
pub mod hover;
pub mod motion;
pub mod pacer;
pub mod pages;
pub mod reveal;
mod state;
mod tab;
pub mod tile;
pub mod timer;
pub mod tray;

pub use state::{Activity, Face, Front, Island, Shown};
pub use tab::Tab;
