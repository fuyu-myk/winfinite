//! Desktop integration. Everything here also works in a basic form on macOS, for development.

pub mod apps;
pub mod desktop;
pub mod folders;
pub mod hotkey;
pub mod icons;
pub mod preferences;
pub mod shell;
pub mod startup;
pub mod tweaks;
pub mod window;

#[cfg(windows)]
mod com;
