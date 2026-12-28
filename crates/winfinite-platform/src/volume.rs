//! How loud the computer is.

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    /// Between 0 and 1.
    pub share: f32,
    pub is_muted: bool,
}

pub use system::Volume;

mod system {
    use super::Level;
    use std::io;

    /// Follows the volume of the speakers in use until it is dropped.
    pub struct Volume;

    impl Volume {
        /// Reports the level now and after each change, or nothing without speakers.
        pub fn start(report: impl Fn(Option<Level>) + Send + 'static) -> io::Result<Volume> {
            report(None);
            Ok(Volume)
        }

        pub fn set(&self, _share: f32) {}

        pub fn toggle_mute(&self) {}
    }
}
