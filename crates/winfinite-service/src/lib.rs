//! Keeps an index of every volume while people are searching, and exits when they stop.

mod answer;
mod board;
mod config;
mod log;
mod stop;
mod worker;

#[cfg(windows)]
mod windows;

pub use answer::answer;
pub use board::{Board, VolumeStatus};
pub use config::{CONFIG_FILE, ConfigError, LOG_FILE, ServiceConfig};
pub use log::Log;
pub use stop::Stop;
pub use worker::{Source, VolumeWorker};

#[cfg(windows)]
pub use windows::{run, setup};
