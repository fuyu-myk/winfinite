//! The notifications in Windows' own notification centre.

use std::time::SystemTime;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub id: u32,
    pub app: String,
    /// Opens the program, as in `shell:AppsFolder\<app_id>`.
    pub app_id: String,
    pub title: String,
    pub text: String,
    pub arrived: SystemTime,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Access {
    /// The installer didn't set it up.
    #[default]
    Missing,
    /// Windows hasn't asked the person yet.
    Unasked,
    Denied,
    Allowed,
}

pub use system::Notifications;

mod system {
    use super::{Access, Notice};
    use std::io;

    /// Follows the notifications until it is dropped.
    pub struct Notifications;

    impl Notifications {
        /// Reports the newest first, now and after each change.
        pub fn start(
            report: impl Fn(Access, Vec<Notice>) + Send + 'static,
        ) -> io::Result<Notifications> {
            report(Access::Missing, Vec::new());
            Ok(Notifications)
        }

        /// Lets Windows ask the person for access.
        pub fn ask(&self) {}

        pub fn remove(&self, _id: u32) {}

        pub fn clear(&self) {}
    }
}
