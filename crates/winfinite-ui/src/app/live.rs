//! What is going on, for the island and the widgets alike.

use super::{Mailbox, Message};
use crate::island::pacer::{Pace, Pacer};
use crate::island::{Front, Island, Shown};
use crate::look::Look;
use crate::reminders::Reminder;
use crate::view::panels::{Event, Facts, TimerEvent, cover_image};
use iced::widget::image;
use jiff::Zoned;
use std::time::{Duration, Instant};
use std::{io, thread};
use winfinite_platform::media::{Media, MediaCommand, Track, play_alarm};
use winfinite_platform::power::{self, Battery};
use winfinite_platform::spectrum::{Bands, Listener};
use winfinite_platform::wallpaper;
use winfinite_platform::window::{Handle, activate};
use winfinite_theme::accent_of;

const BEAT: Duration = Duration::from_millis(100);
/// Enough to find the main colour.
const WALLPAPER_SIDE: u32 = 96;
/// The bars start over after this long, because small steps get lost in large numbers.
const LAP: u128 = 3_600_000;

pub(super) struct Live {
    pub(super) rules: Island,
    pub(super) now: Instant,
    pub(super) time: Zoned,
    pub(super) battery: Option<Battery>,
    pub(super) seek: Option<u16>,
    /// The black look with the main colour of the wallpaper.
    pub(super) look: Look,
    /// What gets the keyboard back.
    pub(super) behind: Option<Handle>,
    pacer: Pacer,
    media: Media,
    cover: Option<image::Handle>,
    listener: Option<Listener>,
    pub(super) bands: Option<Bands>,
    mailbox: Mailbox,
    accent: Option<winfinite_theme::Color>,
    wallpaper: Reading,
    started: Instant,
}

/// Only one thread reads the wallpaper at a time.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Reading {
    Idle,
    Busy,
    /// It changed while it was read.
    Outdated,
}

impl Live {
    pub(super) fn start(look: &Look, mailbox: &Mailbox) -> io::Result<Live> {
        let pacer = Pacer::start({
            let mailbox = mailbox.clone();
            move || mailbox.send(Message::Paced)
        })?;
        let media = Media::start({
            let mailbox = mailbox.clone();
            move |track| mailbox.send(Message::Track(track))
        })?;
        let now = Instant::now();
        let mut live = Live {
            rules: Island::default(),
            now,
            time: Zoned::now(),
            battery: power::battery(),
            seek: None,
            look: look.on_island(None),
            behind: None,
            pacer,
            media,
            cover: None,
            listener: None,
            bands: None,
            mailbox: mailbox.clone(),
            accent: None,
            wallpaper: Reading::Idle,
            started: now,
        };
        live.read_wallpaper(mailbox);
        Ok(live)
    }

    pub(super) fn read_wallpaper(&mut self, mailbox: &Mailbox) {
        if self.wallpaper != Reading::Idle {
            self.wallpaper = Reading::Outdated;
            return;
        }
        let mailbox = mailbox.clone();
        let started = thread::Builder::new().spawn(move || {
            let picture = wallpaper::load(WALLPAPER_SIDE);
            let accent = picture.and_then(|picture| accent_of(&picture.pixels));
            mailbox.send(Message::Accent(accent));
        });
        if started.is_ok() {
            self.wallpaper = Reading::Busy;
        }
    }

    pub(super) fn set_accent(
        &mut self,
        accent: Option<winfinite_theme::Color>,
        look: &Look,
        mailbox: &Mailbox,
    ) {
        self.accent = accent;
        self.dress(look);
        if std::mem::replace(&mut self.wallpaper, Reading::Idle) == Reading::Outdated {
            self.read_wallpaper(mailbox);
        }
    }

    pub(super) fn dress(&mut self, look: &Look) {
        self.look = look.on_island(self.accent);
    }

    pub(super) fn is_animated(&self) -> bool {
        self.look.resolved.theme.motion.milliseconds > 0
    }

    /// Looks at the clock again.
    pub(super) fn advance(&mut self) {
        self.now = Instant::now();
        self.time = Zoned::now();
        if self.rules.advance(self.now) {
            sound();
        }
    }

    pub(super) fn remind(&mut self, due: Vec<Reminder>) {
        if due.is_empty() {
            return;
        }
        for reminder in due {
            self.rules.remind(reminder.text, self.now);
        }
        sound();
    }

    /// Returns whether it is another one.
    pub(super) fn set_cover(&mut self, track: Option<&Track>) -> bool {
        let cover = track.and_then(|track| track.cover.as_ref());
        let known = self.rules.track().and_then(|track| track.cover.as_ref());
        let is_other = cover != known;
        if is_other {
            self.cover = cover.map(cover_image);
        }
        is_other
    }

    pub(super) fn on_panel(&mut self, event: Event) {
        let now = Instant::now();
        match event {
            Event::Media(command) => self.media.send(command),
            Event::SeekTo(share) => self.seek = Some(share),
            Event::SeekDone => {
                if let Some(share) = self.seek.take() {
                    self.media.send(MediaCommand::Seek(share));
                }
            }
            Event::Timer(event) => {
                let timer = *self.rules.timer();
                self.rules.set_timer(match event {
                    TimerEvent::Minutes(minutes) => timer.set_minutes(minutes),
                    TimerEvent::Add(minutes) => timer.add_minutes(minutes, now),
                    TimerEvent::Toggle => timer.toggle(now),
                    TimerEvent::Cancel => timer.cancel(),
                });
            }
            // The island's own page takes care of these.
            Event::Volume(_) | Event::Mute => {}
        }
    }

    /// Listens to the music only while someone sees it.
    fn listen(&mut self, is_wanted: bool) {
        if is_wanted == self.listener.is_some() {
            return;
        }
        self.bands = None;
        let mailbox = self.mailbox.clone();
        let start = || Listener::start(move |bands| mailbox.send(Message::Bands(bands))).ok();
        self.listener = is_wanted.then(start).flatten();
    }

    pub(super) fn hear(&mut self, bands: Bands) {
        if self.listener.is_some() {
            self.bands = Some(bands);
            self.now = Instant::now();
        }
    }

    pub(super) fn is_on_desktop(&self) -> bool {
        self.rules.front() == Front::Desktop
    }

    /// Wakes the app up when something that is shown changes next, or at `also`.
    pub(super) fn sleep(&mut self, shown: Shown, is_moving: bool, also: Option<Instant>) {
        let is_playing = self.rules.track().is_some_and(|track| track.is_playing);
        let has_beat = shown.bars && is_playing && self.is_animated();
        self.listen(has_beat);
        self.pacer.set(if is_moving {
            Pace::Screen
        } else {
            let past = self.time.second() as u64 * 1000 + self.time.millisecond() as u64;
            let minute = self.now + Duration::from_millis(60_000_u64.saturating_sub(past).max(1));
            let next = self.rules.next_change(self.now, minute, shown);
            // What is heard already asks for new pictures.
            let beat = (has_beat && self.bands.is_none()).then(|| self.now + BEAT);
            next.into_iter()
                .chain(beat)
                .chain(also)
                .min()
                .map_or(Pace::Never, Pace::At)
        });
    }

    /// Call this for every time the app was woken up.
    pub(super) fn wake(&mut self) {
        self.pacer.handled();
        self.now = Instant::now();
    }

    pub(super) fn give_focus_back(&self) {
        if let Some(behind) = self.behind {
            activate(behind);
        }
    }

    pub(super) fn facts(&self) -> Facts<'_> {
        Facts {
            track: self.rules.track(),
            timer: self.rules.timer(),
            battery: self.battery,
            cover: self.cover.as_ref(),
            seek: self.seek,
            bands: self.bands,
            beat: (self.now.duration_since(self.started).as_millis() % LAP) as f32 / 1000.0,
            now: self.now,
            time: &self.time,
        }
    }
}

fn sound() {
    // Without another thread it stays silent, but it still shows.
    thread::Builder::new().spawn(play_alarm).ok();
}
