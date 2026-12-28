//! What the island's pages need beside the music and the timer.

use super::live::Live;
use super::{Mailbox, Message};
use crate::island::Tab;
use crate::island::pages::Pages;
use crate::item::Item;
use crate::reminders::Reminder;
use crate::settings::Settings;
use crate::store;
use jiff::civil::Weekday;
use jiff::{Unit, Zoned};
use std::collections::BTreeSet;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use winfinite_core::usage::UsageHistory;
use winfinite_platform::apps::App as InstalledApp;
use winfinite_platform::media::Track;
use winfinite_platform::notifications::{Access, Notice, Notifications};
use winfinite_platform::volume::{Level, Volume};
use winfinite_theme::accent_of;

const FAVOURITES: usize = 4;
const REMINDERS: &str = "reminders.toml";
const OVERVIEW: &str = "island.toml";

/// What threads and Windows report.
#[derive(Debug, Clone)]
pub enum News {
    Level(Option<Level>),
    Notices(Access, Vec<Notice>),
}

pub(super) struct Board {
    pub(super) pages: Pages,
    pub(super) problems: Vec<String>,
    folder: PathBuf,
    mailbox: Mailbox,
    volume: Option<Volume>,
    notifications: Option<Notifications>,
    /// The notifications that were there before.
    seen: Option<BTreeSet<u32>>,
}

impl Board {
    /// Whatever can't be started is missing on its page, and the rest still works.
    pub(super) fn start(
        folder: &Path,
        settings: &Settings,
        start: Weekday,
        mailbox: &Mailbox,
    ) -> Board {
        let now = Zoned::now();
        let mut pages = Pages::new(now.date(), start);
        let (overview, overview_error) = store::load(&folder.join(OVERVIEW));
        let (reminders, reminders_error) =
            store::load::<crate::reminders::Reminders>(&folder.join(REMINDERS));
        pages.overview = overview;
        pages.reminders = reminders.tidy(now.datetime());
        let mut board = Board {
            pages,
            problems: [overview_error, reminders_error]
                .into_iter()
                .flatten()
                .collect(),
            folder: folder.to_owned(),
            mailbox: mailbox.clone(),
            volume: None,
            notifications: None,
            seen: None,
        };
        board.follow(settings);
        board
    }

    /// Starts what the shown pages need, and ends the rest.
    pub(super) fn follow(&mut self, settings: &Settings) {
        self.pages.tabs = settings.pages.shown();
        let has = |tab| self.pages.tabs.contains(&tab);
        if has(Tab::Music) != self.volume.is_some() {
            let mailbox = self.mailbox.clone();
            let report = move |level| mailbox.send(Message::News(News::Level(level)));
            let start = || Volume::start(report).ok();
            self.volume = has(Tab::Music).then(start).flatten();
        }
        if has(Tab::Notifications) != self.notifications.is_some() {
            let mailbox = self.mailbox.clone();
            let report =
                move |access, notices| mailbox.send(Message::News(News::Notices(access, notices)));
            let start = || Notifications::start(report).ok();
            self.notifications = has(Tab::Notifications).then(start).flatten();
            self.pages.notices = Vec::new();
            self.seen = None;
        }
    }

    pub(super) fn on_news(&mut self, news: News, live: &mut Live) {
        match news {
            News::Level(level) => self.pages.music.level = level,
            News::Notices(access, notices) => self.receive(access, notices, live),
        }
    }

    fn receive(&mut self, access: Access, notices: Vec<Notice>, live: &mut Live) {
        let ids = notices.iter().map(|notice| notice.id).collect();
        let seen = self.seen.replace(ids);
        // The first list only says what was missed before.
        let new = seen.and_then(|seen| notices.iter().find(|notice| !seen.contains(&notice.id)));
        if let Some(notice) = new {
            live.rules
                .tell(format!("{}: {}", notice.app, notice.title), Instant::now());
        }
        self.pages.access = access;
        self.pages.notices = notices;
    }

    pub(super) fn notifications(&self) -> Option<&Notifications> {
        self.notifications.as_ref()
    }

    pub(super) fn set_volume(&mut self, share: f32) {
        if let Some((volume, level)) = self.volume.as_ref().zip(self.pages.music.level.as_mut()) {
            // Windows only answers after a moment, and the slider shouldn't jump until then.
            *level = Level {
                share,
                is_muted: false,
            };
            volume.set(share);
        }
    }

    pub(super) fn toggle_mute(&self) {
        if let Some(volume) = &self.volume {
            volume.toggle_mute();
        }
    }

    /// Call this whenever another piece of music plays.
    pub(super) fn set_track(&mut self, track: Option<&Track>) {
        let music = &mut self.pages.music;
        let app = track.and_then(|track| track.app.as_ref());
        music.app = app.map(|id| {
            Item::App(InstalledApp {
                name: String::new(),
                id: id.clone(),
            })
        });
        let cover = track.and_then(|track| track.cover.as_ref());
        music.accent = cover.and_then(|cover| accent_of(&cover.pixels));
    }

    pub(super) fn set_apps(&mut self, apps: &[InstalledApp], usage: &UsageHistory, now: i64) {
        let known = |key: &&str| {
            apps.iter()
                .map(|app| Item::App(app.clone()))
                .find(|app| app.key() == **key)
        };
        let ranked = usage.ranked(now);
        self.pages.apps = ranked.iter().filter_map(known).take(FAVOURITES).collect();
    }

    /// Everything that has an icon on a page.
    pub(super) fn with_icons(&self) -> impl Iterator<Item = &Item> {
        self.pages.apps.iter().chain(&self.pages.music.app)
    }

    /// The reminder whose time has come, if there is one.
    pub(super) fn ring(&mut self, now: &Zoned) -> Option<Reminder> {
        let now = now.datetime();
        if self.pages.reminders.next().is_none_or(|next| next > now) {
            return None;
        }
        let due = self.pages.reminders.ring(now);
        self.save_reminders();
        due
    }

    /// When something has to happen, whatever is shown.
    pub(super) fn next_change(&self, now: &Zoned, instant: Instant) -> Option<Instant> {
        let next = self.pages.reminders.next()?;
        // Summer time may start or end until then.
        let next = next.to_zoned(now.time_zone().clone()).ok()?;
        let left = now.until((Unit::Millisecond, &next)).ok()?;
        let left = left.total(Unit::Millisecond).unwrap_or(0.0).max(1.0);
        instant.checked_add(Duration::from_millis(left.ceil() as u64))
    }

    pub(super) fn save_reminders(&mut self) {
        let result = store::save(&self.folder.join(REMINDERS), &self.pages.reminders);
        self.note(result);
    }

    pub(super) fn save_overview(&mut self) {
        let result = store::save(&self.folder.join(OVERVIEW), &self.pages.overview);
        self.note(result);
    }

    fn note(&mut self, result: io::Result<()>) {
        if let Err(e) = result {
            self.problems
                .push(format!("What the island shows can't be saved: {e}"));
        }
    }
}
