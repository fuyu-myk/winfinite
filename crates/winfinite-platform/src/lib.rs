//! Desktop integration. Everything here also works in a basic form on macOS, for development.

#[cfg(any(windows, test))]
mod appbar;
pub mod apps;
pub mod bar;
pub mod browsers;
pub mod clipboard;
pub mod clock;
pub mod desktop;
pub mod drag;
pub mod folders;
mod front;
pub mod guard;
pub mod hotkey;
pub mod icons;
pub mod keys;
pub mod media;
pub mod menu;
pub mod notifications;
#[cfg(any(windows, test))]
mod peek;
pub mod picture;
pub mod pinned;
pub mod power;
pub mod preferences;
pub mod programs;
mod screen;
pub mod seal;
pub mod shell;
pub mod spectrum;
pub mod startup;
pub mod taskbar;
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
