//! Desktop integration. Everything here also works in a basic form on macOS, for development.

pub mod apps;
pub mod clipboard;
pub mod desktop;
pub mod drag;
pub mod folders;
mod front;
pub mod hotkey;
pub mod icons;
pub mod media;
pub mod notifications;
pub mod picture;
pub mod pinned;
pub mod power;
pub mod preferences;
pub mod seal;
pub mod shell;
pub mod spectrum;
pub mod startup;
pub mod tweaks;
pub mod volume;
pub mod wallpaper;
pub mod web;
pub mod window;

#[cfg(windows)]
mod com;
#[cfg(windows)]
mod hooks;
#[cfg(windows)]
mod memory;
#[cfg(windows)]
mod speakers;
