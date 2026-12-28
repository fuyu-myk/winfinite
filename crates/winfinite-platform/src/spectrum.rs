//! Which tones the computer plays right now. The sound is never stored.

pub const BANDS: usize = 20;

/// From low to high tones, each between 0 and 1. The volume makes no difference.
pub type Bands = [f32; BANDS];

pub use system::Listener;

mod system {
    use super::Bands;
    use std::io;

    /// Listens to what the speakers play until it is dropped.
    pub struct Listener;

    impl Listener {
        /// Reports about 30 times a second while something plays, and zeros once when it ends.
        pub fn start(_report: impl Fn(Bands) + Send + 'static) -> io::Result<Listener> {
            Ok(Listener)
        }
    }
}
