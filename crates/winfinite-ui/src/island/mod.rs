//! The small black shape at the top of the desktop that opens into panels and the launcher.

pub mod motion;
pub mod pacer;
pub mod reveal;
mod state;
pub mod timer;

pub use state::{Activity, Face, Front, Island, Shown};
