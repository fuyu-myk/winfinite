//! What the island's pages need beside the music and the timer.

use super::live::Live;
use super::{Mailbox, Message};
use crate::clipboard::{History, Saver};
use crate::island::Tab;
use crate::island::pages::Pages;
use crate::item::Item;
use crate::lyrics::{Asked, Finder, Lyrics, Sources};
use crate::reminders::Reminder;
use crate::settings::Settings;
use crate::view::panels::cover_image;
use crate::{shelf, store};
use jiff::civil::{Date, Weekday};
use jiff::{Timestamp, Zoned};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::Instant;
use std::{io, thread};
use winfinite_core::usage::UsageHistory;
use winfinite_platform::apps::App as InstalledApp;
use winfinite_platform::browsers::is_browser;
use winfinite_platform::clipboard::{ClipboardWatch, Copied};
use winfinite_platform::drag::{DragWatch, Effect};
use winfinite_platform::icons::Icon;
use winfinite_platform::media::Track;
use winfinite_platform::notifications::{Access, Notice, Notifications};
use winfinite_platform::picture;
use winfinite_platform::volume::{Level, Volume};
use winfinite_theme::accent_of;

const FAVOURITES: usize = 4;
const REMINDERS: &str = "reminders.toml";
const OVERVIEW: &str = "island.toml";
const SHELF: &str = "shelf.toml";
const PINS: &str = "clipboard.pins";
/// In physical pixels.
const THUMBNAIL: u32 = 96;

/// What threads and Windows report.
#[derive(Debug, Clone)]
pub enum News {
    Level(Option<Level>),
    Notices(Access, Vec<Notice>),
    Copied(Copied),
    /// What was pinned earlier, and why something of it is missing.
    Pins(History, Option<String>),
    /// Pins couldn't be saved.
    Unsaved(String),
    /// Someone drags files in any program, or stopped.
    Dragging(bool),
    /// What happened to files that were dragged from the shelf.
    Dragged(Vec<PathBuf>, Option<Effect>),
    /// After all files that were dropped together.
    ShelfChanged,
    Looked(Vec<shelf::Item>),
    Thumbnail(PathBuf, Option<Icon>),
    /// After the last thumbnail.
    LookedAtAll,
    Lyrics(Asked, Option<Lyrics>),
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
    clipboard: Option<ClipboardWatch>,
    saver: Option<Saver>,
    drags: Option<DragWatch>,
    look: Look,
    has_news_about_shelf: bool,
    song: Song,
    /// The day of the last reminder that was due, until someone looks at it.
    pub(super) missed: Option<Date>,
    /// The pill has told that there are problems.
    pub(super) has_complained: bool,
}

/// The lyrics of what plays.
#[derive(Default)]
struct Song {
    finder: Option<Finder>,
    sources: Sources,
    asked: Option<Asked>,
    /// It may be a video, so only files are looked at.
    is_from_browser: bool,
    lyrics: Option<Lyrics>,
}

/// Only one thread looks at the files on the shelf at a time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Look {
    Idle,
    Busy,
    /// The shelf changed in the meantime.
    Outdated,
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
        let (shelf, shelf_error) = store::load(&folder.join(SHELF));
        pages.tray.shelf = shelf;
        pages.overview = overview;
        pages.reminders = reminders.tidy(now.datetime());
        let mut board = Board {
            pages,
            problems: [overview_error, reminders_error, shelf_error]
                .into_iter()
                .flatten()
                .collect(),
            folder: folder.to_owned(),
            mailbox: mailbox.clone(),
            volume: None,
            notifications: None,
            seen: None,
            clipboard: None,
            saver: None,
            drags: None,
            look: Look::Idle,
            has_news_about_shelf: false,
            song: Song::default(),
            missed: None,
            has_complained: false,
        };
        board.follow(settings);
        board.look_at_shelf();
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
        let has_notifications = has(Tab::Notifications) && settings.pages.shows_notifications;
        if has_notifications != self.notifications.is_some() {
            let mailbox = self.mailbox.clone();
            let report =
                move |access, notices| mailbox.send(Message::News(News::Notices(access, notices)));
            let start = || Notifications::start(report).ok();
            self.notifications = has_notifications.then(start).flatten();
            self.pages.access = has_notifications.then(Access::default);
            self.pages.notices = Vec::new();
            self.seen = None;
        }
        if has(Tab::Shelf) != self.drags.is_some() {
            let mailbox = self.mailbox.clone();
            let report = move |is_on| mailbox.send(Message::News(News::Dragging(is_on)));
            let start = || DragWatch::start(report).ok();
            self.drags = has(Tab::Shelf).then(start).flatten();
        }
        let (has_music, has_clipboard) = (has(Tab::Music), has(Tab::Clipboard));
        self.follow_lyrics(settings, has_music);
        self.follow_clipboard(has_clipboard && settings.pages.keeps_clipboard);
    }

    fn follow_lyrics(&mut self, settings: &Settings, is_wanted: bool) {
        let folder = settings.pages.lyrics_folder.as_str();
        let sources = Sources {
            folder: (is_wanted && !folder.is_empty()).then(|| PathBuf::from(folder)),
            is_online: is_wanted && settings.pages.finds_lyrics,
        };
        if sources == self.song.sources {
            return;
        }
        let has_any = sources.is_online || sources.folder.is_some();
        self.song.sources = sources;
        self.song.lyrics = None;
        let mailbox = self.mailbox.clone();
        let report = move |asked, lyrics| mailbox.send(Message::News(News::Lyrics(asked, lyrics)));
        self.song.finder = has_any.then(|| Finder::start(report).ok()).flatten();
        self.ask_for_lyrics();
    }

    fn ask_for_lyrics(&self) {
        if let Some((finder, asked)) = self.song.finder.as_ref().zip(self.song.asked.as_ref()) {
            let mut sources = self.song.sources.clone();
            sources.is_online &= !self.song.is_from_browser;
            finder.find(asked.clone(), sources);
        }
    }

    /// Without the history, everything that isn't pinned is forgotten.
    fn follow_clipboard(&mut self, is_wanted: bool) {
        let clips = &mut self.pages.clips;
        if is_wanted == (clips.is_on || clips.is_starting) {
            return;
        }
        clips.is_on = false;
        clips.is_starting = false;
        clips.is_paused = false;
        clips.set_history(History::default());
        self.clipboard = None;
        self.finish_saving();
        if is_wanted {
            let (path, mailbox) = (self.folder.join(PINS), self.mailbox.clone());
            // Large pictures take seconds.
            let started = thread::Builder::new().spawn(move || {
                let (pins, problem) = History::load(&path);
                mailbox.send(Message::News(News::Pins(pins, problem)));
            });
            match started {
                Ok(_) => self.pages.clips.is_starting = true,
                Err(e) => self.cannot_follow(&e),
            }
        }
    }

    fn start_clipboard(&mut self, pins: History, problem: Option<String>) {
        // It may have been switched off in the meantime.
        if !std::mem::take(&mut self.pages.clips.is_starting) {
            return;
        }
        let mailbox = self.mailbox.clone();
        let report = move |copied| mailbox.send(Message::News(News::Copied(copied)));
        match ClipboardWatch::start(report) {
            Ok(watch) => self.clipboard = Some(watch),
            Err(e) => return self.cannot_follow(&e),
        }
        self.problems.extend(problem);
        self.pages.clips.is_on = true;
        self.pages.clips.set_history(pins);
    }

    fn cannot_follow(&mut self, error: &io::Error) {
        let problem = format!("WinFinite can't see what you copy: {error}");
        self.problems.push(problem);
    }

    pub(super) fn on_news(&mut self, news: News, live: &mut Live) {
        match news {
            News::Level(level) => self.pages.music.level = level,
            News::Notices(access, notices) => self.receive(access, notices, live),
            News::Copied(copied) => {
                // It may have been on its way when the history was switched off.
                if self.pages.clips.is_on && !self.pages.clips.is_paused {
                    self.pages.clips.add(copied, Timestamp::now());
                }
            }
            News::Pins(pins, problem) => self.start_clipboard(pins, problem),
            News::Unsaved(problem) => self.note(Err(io::Error::other(problem))),
            News::Dragging(is_dragged) => live.rules.drag(is_dragged, Instant::now()),
            News::Dragged(files, effect) => {
                self.pages.tray.shelf.after_drag(&files, effect);
                self.shelf_changed();
            }
            News::ShelfChanged => self.save_shelf(),
            News::Looked(items) => {
                self.pages.tray.shelf.update(items);
            }
            News::LookedAtAll => {
                if std::mem::replace(&mut self.look, Look::Idle) == Look::Outdated {
                    self.look_at_shelf();
                }
            }
            News::Lyrics(asked, lyrics) => {
                // Something else may play by now.
                if self.song.asked.as_ref() == Some(&asked) {
                    self.song.lyrics = lyrics;
                }
            }
            News::Thumbnail(path, picture) => {
                let picture = picture.as_ref().map(cover_image);
                self.pages.tray.set_thumbnail(path, picture);
            }
        }
    }

    /// Copies an entry of the history again.
    pub(super) fn use_clip(&mut self, id: u64) {
        let entry = self.pages.clips.history().get(id);
        let content = entry.map(|entry| entry.content.clone());
        if let Some((clipboard, content)) = self.clipboard.as_ref().zip(content) {
            clipboard.put(content.clone());
            self.pages.clips.add(content, Timestamp::now());
        }
    }

    pub(super) fn save_pins(&mut self) {
        if self.saver.is_none() {
            let mailbox = self.mailbox.clone();
            let complain =
                move |e: io::Error| mailbox.send(Message::News(News::Unsaved(e.to_string())));
            match Saver::start(self.folder.join(PINS), complain) {
                Ok(saver) => self.saver = Some(saver),
                Err(e) => return self.note(Err(e)),
            }
        }
        if let Some(saver) = &self.saver {
            saver.save(self.pages.clips.history());
        }
    }

    /// Waits until all pins are on the disk.
    pub(super) fn finish_saving(&mut self) {
        self.saver = None;
    }

    /// Call this after each change to the shelf. Many files can arrive one by one.
    pub(super) fn shelf_changed(&mut self) {
        if !std::mem::replace(&mut self.has_news_about_shelf, true) {
            self.mailbox.send(Message::News(News::ShelfChanged));
        }
    }

    fn save_shelf(&mut self) {
        self.has_news_about_shelf = false;
        let result = store::save(&self.folder.join(SHELF), &self.pages.tray.shelf);
        self.note(result);
        if self.look == Look::Idle {
            self.look_at_shelf();
        } else {
            self.look = Look::Outdated;
        }
    }

    /// Files can be on slow drives, so this happens elsewhere.
    pub(super) fn look_at_shelf(&mut self) {
        let paths = self.pages.tray.shelf.paths();
        if paths.is_empty() || self.look != Look::Idle {
            return;
        }
        let pictures = self.pages.tray.without_thumbnail();
        let mailbox = self.mailbox.clone();
        let started = thread::Builder::new().spawn(move || {
            mailbox.send(Message::News(News::Looked(shelf::look(paths))));
            for path in pictures {
                let picture = picture::from_file(&path, THUMBNAIL);
                mailbox.send(Message::News(News::Thumbnail(path, picture)));
            }
            mailbox.send(Message::News(News::LookedAtAll));
        });
        if started.is_ok() {
            self.look = Look::Busy;
        }
    }

    fn receive(&mut self, access: Access, notices: Vec<Notice>, live: &mut Live) {
        // They may have been on their way when notifications were switched off.
        if self.notifications.is_none() {
            return;
        }
        let ids = notices.iter().map(|notice| notice.id).collect();
        let seen = self.seen.replace(ids);
        // The first list only says what was missed before.
        let new = seen.and_then(|seen| notices.iter().find(|notice| !seen.contains(&notice.id)));
        if let Some(notice) = new {
            live.rules
                .tell(format!("{}: {}", notice.app, notice.title), Instant::now());
        }
        self.pages.access = Some(access);
        self.pages.notices = notices;
    }

    /// How many notifications each program has.
    pub(super) fn counts(&self) -> BTreeMap<String, u32> {
        let mut counts = BTreeMap::new();
        for notice in &self.pages.notices {
            if !notice.app_id.is_empty() {
                *counts.entry(notice.app_id.clone()).or_default() += 1;
            }
        }
        counts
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

    /// `has_new_cover` saves looking at the same picture again.
    pub(super) fn set_track(&mut self, track: Option<&Track>, has_new_cover: bool) {
        let asked = track.map(|track| Asked {
            title: track.title.clone(),
            artist: track.artist.clone(),
            album: track.album.clone(),
            length: track.length,
        });
        let app = track.and_then(|track| track.app.as_ref());
        let is_from_browser = app.is_none_or(|app| is_browser(app));
        if asked != self.song.asked || is_from_browser != self.song.is_from_browser {
            self.song.asked = asked;
            self.song.is_from_browser = is_from_browser;
            self.song.lyrics = None;
            self.ask_for_lyrics();
        }
        let music = &mut self.pages.music;
        music.app = app.map(|id| {
            Item::App(InstalledApp {
                name: String::new(),
                id: id.clone(),
            })
        });
        if has_new_cover {
            let cover = track.and_then(|track| track.cover.as_ref());
            music.accent = cover.and_then(|cover| accent_of(&cover.pixels));
        }
    }

    /// Chooses the lines that belong to this moment.
    pub(super) fn sing(&mut self, track: Option<&Track>, now: Instant) {
        let song = self.song.lyrics.as_ref().zip(track);
        self.pages.music.lyrics = song.map(|(lyrics, track)| {
            let line = lyrics.at(track.position(now));
            let next = line.map_or(0, |line| line + 1);
            [line, Some(next)].map(|line| {
                let line = line.and_then(|line| lyrics.line(line));
                line.unwrap_or_default().to_owned()
            })
        });
    }

    /// When the next line comes.
    pub(super) fn next_line(&self, track: Option<&Track>, now: Instant) -> Option<Instant> {
        let track = track.filter(|track| track.is_playing)?;
        let position = track.position(now);
        let next = self
            .song
            .lyrics
            .as_ref()?
            .next_change(position, track.length)?;
        now.checked_add(next.saturating_sub(position))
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

    /// The reminders whose time has come.
    pub(super) fn ring(&mut self, now: &Zoned) -> Vec<Reminder> {
        let due = self.pages.reminders.ring(now.datetime());
        if let Some(newest) = due.last() {
            self.missed = Some(newest.at.date());
            self.save_reminders();
        }
        due
    }

    /// When something has to happen, whatever is shown.
    pub(super) fn next_change(&self, now: &Zoned, instant: Instant) -> Option<Instant> {
        instant.checked_add(self.pages.reminders.wait(now)?)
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
            let problem = format!("What the island shows can't be saved: {e}");
            if !self.problems.contains(&problem) {
                self.problems.push(problem);
            }
        }
    }
}
