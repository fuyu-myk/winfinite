//! Desktop integration. Everything here also works in a basic form on macOS, for development.

pub mod apps;
pub mod desktop;
pub mod folders;
mod front;
pub mod hotkey;
pub mod icons;
pub mod media;
pub mod picture;
pub mod pinned;
pub mod power;
pub mod preferences;
pub mod shell;
pub mod startup;
pub mod tweaks;
pub mod wallpaper;
pub mod window;

#[cfg(windows)]
mod com;
#[cfg(windows)]
mod hooks;
