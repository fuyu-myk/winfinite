use serde::{Deserialize, Serialize};

/// A page of the open island.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Tab {
    Overview,
    Music,
    Clipboard,
    Shelf,
    Notifications,
    Reminders,
    Timer,
}

impl Tab {
    pub const ALL: [Tab; 7] = [
        Tab::Overview,
        Tab::Music,
        Tab::Clipboard,
        Tab::Shelf,
        Tab::Notifications,
        Tab::Reminders,
        Tab::Timer,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Tab::Overview => "Overview",
            Tab::Music => "Music",
            Tab::Clipboard => "Clipboard",
            Tab::Shelf => "File shelf",
            Tab::Notifications => "Notifications",
            Tab::Reminders => "Reminders",
            Tab::Timer => "Timer",
        }
    }

    /// Whether something can be typed there.
    pub fn takes_text(self) -> bool {
        matches!(self, Tab::Clipboard | Tab::Reminders)
    }
}
