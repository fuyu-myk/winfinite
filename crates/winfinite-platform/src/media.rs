//! What is playing on this computer, in any program that tells Windows about it.

use crate::icons::Icon;
use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Reports are never exact. Anything longer means that someone jumped.
#[cfg_attr(not(windows), allow(dead_code))]
const JUMP: Duration = Duration::from_millis(1500);
/// Programs often send many signals for one change.
#[cfg_attr(not(windows), allow(dead_code))]
const GATHER: Duration = Duration::from_millis(100);
/// Radio stations can claim to be endless.
#[cfg_attr(not(windows), allow(dead_code))]
const LONGEST: Duration = Duration::from_secs(100 * 60 * 60);
/// Programs choose these texts, and web pages can choose them too.
#[cfg_attr(not(windows), allow(dead_code))]
const LONGEST_TEXT: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub album: String,
    /// The program that plays it, as in `shell:AppsFolder\<app>`.
    pub app: Option<String>,
    pub is_playing: bool,
    pub length: Duration,
    /// Where it was when it was last reported.
    pub position: Duration,
    pub reported: Instant,
    pub cover: Option<Icon>,
}

impl Track {
    pub fn position(&self, now: Instant) -> Duration {
        let passed = if self.is_playing {
            now.saturating_duration_since(self.reported)
        } else {
            Duration::ZERO
        };
        (self.position + passed).min(self.length)
    }

    /// Many programs report the position all the time, although nobody jumped.
    #[cfg_attr(not(windows), allow(dead_code))]
    fn is_expected(&self, before: &Track) -> bool {
        let as_before = Track {
            position: before.position,
            reported: before.reported,
            ..self.clone()
        };
        let expected = before.position(self.reported);
        as_before == *before && self.position.abs_diff(expected) < JUMP
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaCommand {
    Toggle,
    Next,
    Previous,
    /// Goes to this share of the length, in thousandths.
    Seek(u16),
}

#[cfg_attr(not(windows), allow(dead_code))]
enum Signal {
    /// Another program plays now.
    Session,
    /// Another piece, or its cover arrived.
    Piece,
    /// It was paused, went on or jumped.
    Progress,
    Do(MediaCommand),
    End,
}

#[derive(Debug, Default, PartialEq, Eq)]
#[cfg_attr(not(windows), allow(dead_code))]
struct News {
    session: bool,
    piece: bool,
}

/// Waits for something new and for what follows shortly after. Commands run at once. Returns
/// nothing at the end.
#[cfg_attr(not(windows), allow(dead_code))]
fn gather(signals: &Receiver<Signal>, run: impl Fn(MediaCommand)) -> Option<News> {
    let mut news = News::default();
    let mut until: Option<Instant> = None;
    loop {
        let signal = match until.map(|until| until.saturating_duration_since(Instant::now())) {
            None => signals.recv().ok()?,
            Some(Duration::ZERO) => return Some(news),
            Some(left) => match signals.recv_timeout(left) {
                Ok(signal) => signal,
                Err(RecvTimeoutError::Timeout) => return Some(news),
                Err(RecvTimeoutError::Disconnected) => return None,
            },
        };
        match signal {
            Signal::End => return None,
            Signal::Do(command) => {
                run(command);
                continue;
            }
            Signal::Session => news.session = true,
            Signal::Piece => news.piece = true,
            Signal::Progress => {}
        }
        until = until.or_else(|| Some(Instant::now() + GATHER));
    }
}

/// Windows counts time in units of 100 ns.
#[cfg_attr(not(windows), allow(dead_code))]
fn span(units: i64) -> Duration {
    Duration::from_nanos(u64::try_from(units).unwrap_or(0).saturating_mul(100))
}

/// Zero means unknown.
#[cfg_attr(not(windows), allow(dead_code))]
fn known_length(length: Duration) -> Duration {
    if length > LONGEST {
        Duration::ZERO
    } else {
        length
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
fn clean(text: &str) -> String {
    clean_to(text, LONGEST_TEXT)
}

/// Keeps a text on one line and in its own order.
#[cfg_attr(not(windows), allow(dead_code))]
pub(crate) fn clean_to(text: &str, longest: usize) -> String {
    let turns = |letter: char| matches!(letter, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
    text.trim()
        .chars()
        .map(|letter| if letter.is_whitespace() { ' ' } else { letter })
        .filter(|letter| !letter.is_control() && !turns(*letter))
        .take(longest)
        .collect()
}

#[cfg(windows)]
pub(crate) use system::wait;
pub use system::{Media, play_alarm};

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{MediaCommand, Signal, Track, clean, gather, known_length, span};
    use crate::com::Com;
    use crate::icons::Icon;
    use crate::picture;
    use std::io;
    use std::sync::mpsc::{Receiver, Sender, channel, sync_channel};
    use std::thread;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
    use windows::Foundation::{AsyncOperationCompletedHandler, IAsyncOperation, TypedEventHandler};
    use windows::Media::Control::{
        GlobalSystemMediaTransportControlsSession as Session,
        GlobalSystemMediaTransportControlsSessionManager as Manager,
        GlobalSystemMediaTransportControlsSessionMediaProperties as Properties,
        GlobalSystemMediaTransportControlsSessionPlaybackStatus as Status,
    };
    use windows::Storage::Streams::DataReader;
    use windows::Win32::Foundation::ERROR_TIMEOUT;
    use windows::Win32::Media::Audio::{PlaySoundW, SND_ALIAS, SND_ASYNC};
    use windows::core::{Error, HSTRING, Interface, Result, RuntimeType, w};

    const COVER_SIDE: u32 = 192;
    const LARGEST_COVER: u64 = 8 << 20;
    /// A program that hangs can't answer, and others should still be followed.
    const PATIENCE: Duration = Duration::from_secs(3);
    /// Windows counts from the year 1601.
    const UNITS_PER_SECOND: u64 = 10_000_000;
    const SECONDS_TO_1970: u64 = 11_644_473_600;

    /// Follows what is playing until it is dropped.
    pub struct Media(Sender<Signal>);

    impl Media {
        pub fn start(report: impl Fn(Option<Track>) + Send + 'static) -> io::Result<Media> {
            let (sender, signals) = channel();
            let events = sender.clone();
            thread::Builder::new()
                .name("media".to_owned())
                .spawn(move || {
                    // Without this part of Windows, nothing ever plays.
                    follow(&signals, &events, &report).ok();
                })?;
            Ok(Media(sender))
        }

        pub fn send(&self, command: MediaCommand) {
            self.0.send(Signal::Do(command)).ok();
        }
    }

    impl Drop for Media {
        fn drop(&mut self) {
            self.0.send(Signal::End).ok();
        }
    }

    /// One session with its event handlers, which are removed again at the end.
    struct Watched {
        session: Session,
        piece: i64,
        playback: i64,
        timeline: i64,
    }

    impl Watched {
        fn new(session: Session, events: &Sender<Signal>) -> Result<Watched> {
            let (piece, playback, timeline) = (events.clone(), events.clone(), events.clone());
            Ok(Watched {
                piece: session.MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    piece.send(Signal::Piece).ok();
                    Ok(())
                }))?,
                playback: session.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    playback.send(Signal::Progress).ok();
                    Ok(())
                }))?,
                timeline: session.TimelinePropertiesChanged(&TypedEventHandler::new(
                    move |_, _| {
                        timeline.send(Signal::Progress).ok();
                        Ok(())
                    },
                ))?,
                session,
            })
        }
    }

    impl Drop for Watched {
        fn drop(&mut self) {
            self.session.RemoveMediaPropertiesChanged(self.piece).ok();
            self.session.RemovePlaybackInfoChanged(self.playback).ok();
            self.session
                .RemoveTimelinePropertiesChanged(self.timeline)
                .ok();
        }
    }

    fn follow(
        signals: &Receiver<Signal>,
        events: &Sender<Signal>,
        report: &dyn Fn(Option<Track>),
    ) -> Result<()> {
        let _com = Com::start_for_events()?;
        let manager = wait(Manager::RequestAsync())?;
        let changed = events.clone();
        let token = manager.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            changed.send(Signal::Session).ok();
            Ok(())
        }))?;
        let current = || {
            let session = manager.GetCurrentSession().ok()?;
            Watched::new(session, events).ok()
        };
        let mut watched = current();
        let mut track = watched.as_ref().and_then(|watched| read(watched, None));
        report(track.clone());
        while let Some(news) = gather(signals, |command| {
            if let Some(watched) = &watched {
                // Programs may refuse, and then nothing changes.
                run(&watched.session, command, track.as_ref()).ok();
            }
        }) {
            if news.session {
                watched = current();
            }
            let known = track.as_ref().filter(|_| !news.session && !news.piece);
            let next = watched.as_ref().and_then(|watched| read(watched, known));
            let is_expected = match (&next, &track) {
                (Some(next), Some(track)) => next.is_expected(track),
                (next, track) => next.is_none() && track.is_none(),
            };
            if !is_expected {
                track = next;
                report(track.clone());
            }
        }
        manager.RemoveCurrentSessionChanged(token)
    }

    /// The texts and the cover are taken from `known` if only the progress changed.
    fn read(watched: &Watched, known: Option<&Track>) -> Option<Track> {
        let session = &watched.session;
        let status = session.GetPlaybackInfo().ok()?.PlaybackStatus().ok()?;
        if matches!(status, Status::Closed | Status::Stopped) {
            return None;
        }
        let (title, artist, album, cover) = if let Some(known) = known {
            (
                known.title.clone(),
                known.artist.clone(),
                known.album.clone(),
                known.cover.clone(),
            )
        } else {
            let piece = wait(session.TryGetMediaPropertiesAsync()).ok()?;
            let text = |text: Result<HSTRING>| clean(&text.unwrap_or_default().to_string_lossy());
            (
                text(piece.Title()),
                text(piece.Artist()),
                text(piece.AlbumTitle()),
                cover(&piece),
            )
        };
        if title.is_empty() {
            return None;
        }
        let timeline = session.GetTimelineProperties().ok()?;
        let start = span(timeline.StartTime().ok()?.duration);
        let is_playing = status == Status::Playing;
        // The position is only right at the time it was reported.
        let age = age(timeline.LastUpdatedTime().ok()?.universal_time).filter(|_| is_playing);
        let length = span(timeline.EndTime().ok()?.duration).saturating_sub(start);
        let length = known_length(length);
        let position = span(timeline.Position().ok()?.duration).saturating_sub(start);
        Some(Track {
            title,
            artist,
            album,
            app: app_of(session),
            is_playing,
            length,
            position: position.saturating_add(age.unwrap_or_default()).min(length),
            reported: Instant::now(),
            cover,
        })
    }

    /// Programs without an entry in the start menu give their file name.
    fn app_of(session: &Session) -> Option<String> {
        let app = clean(&session.SourceAppUserModelId().ok()?.to_string_lossy());
        (!app.is_empty()).then_some(app)
    }

    fn age(units: i64) -> Option<Duration> {
        let units = u64::try_from(units).ok()?;
        let seconds = (units / UNITS_PER_SECOND).checked_sub(SECONDS_TO_1970)?;
        let part = Duration::from_nanos(units % UNITS_PER_SECOND * 100);
        let reported = UNIX_EPOCH + Duration::from_secs(seconds) + part;
        SystemTime::now().duration_since(reported).ok()
    }

    /// Gives up after a while.
    pub fn wait<T: RuntimeType + 'static>(operation: Result<IAsyncOperation<T>>) -> Result<T> {
        let operation = operation?;
        let (sender, done) = sync_channel(1);
        operation.SetCompleted(&AsyncOperationCompletedHandler::new(move |_, _| {
            sender.try_send(()).ok();
            Ok(())
        }))?;
        if done.recv_timeout(PATIENCE).is_err() {
            operation.Cancel().ok();
            return Err(Error::from_hresult(ERROR_TIMEOUT.to_hresult()));
        }
        operation.GetResults()
    }

    fn cover(piece: &Properties) -> Option<Icon> {
        let stream = wait(piece.Thumbnail().ok()?.OpenReadAsync()).ok()?;
        let size = stream.Size().ok().filter(|size| *size <= LARGEST_COVER)?;
        let size = u32::try_from(size).ok()?;
        let reader = DataReader::CreateDataReader(&stream).ok()?;
        let load = reader.LoadAsync(size).ok()?.cast::<IAsyncOperation<u32>>();
        let loaded = wait(load).ok()?;
        let mut bytes = vec![0; loaded as usize];
        reader.ReadBytes(&mut bytes).ok()?;
        picture::from_bytes(&bytes, COVER_SIDE)
    }

    fn run(session: &Session, command: MediaCommand, track: Option<&Track>) -> Result<bool> {
        wait(match command {
            MediaCommand::Toggle => session.TryTogglePlayPauseAsync(),
            MediaCommand::Next => session.TrySkipNextAsync(),
            MediaCommand::Previous => session.TrySkipPreviousAsync(),
            MediaCommand::Seek(share) => {
                let length = track.map_or(Duration::ZERO, |track| track.length);
                let position = length * u32::from(share.min(1000)) / 1000;
                let start = session.GetTimelineProperties()?.StartTime()?.duration;
                let units = i64::try_from(position.as_nanos() / 100).unwrap_or(0);
                session.TryChangePlaybackPositionAsync(start.saturating_add(units))
            }
        })
    }

    /// Plays the alarm chosen in the sound settings of Windows.
    pub fn play_alarm() {
        // SAFETY: the name is a constant. Without a sound device nothing is played.
        unsafe {
            PlaySoundW(
                w!("Notification.Looping.Alarm"),
                None,
                SND_ALIAS | SND_ASYNC,
            )
        }
        .ok()
        .ok();
    }
}

#[cfg(not(windows))]
mod system {
    use super::{MediaCommand, Track};
    use std::io;

    pub struct Media;

    impl Media {
        pub fn start(_: impl Fn(Option<Track>) + Send + 'static) -> io::Result<Media> {
            Ok(Media)
        }

        pub fn send(&self, _: MediaCommand) {}
    }

    pub fn play_alarm() {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;
    use std::sync::mpsc::channel;

    #[test]
    fn the_position_follows_the_time_while_it_plays() {
        let reported = Instant::now();
        let mut track = Track {
            title: "A".to_owned(),
            artist: "B".to_owned(),
            album: String::new(),
            app: None,
            is_playing: true,
            length: Duration::from_secs(100),
            position: Duration::from_secs(90),
            reported,
            cover: None,
        };
        let later = reported + Duration::from_secs(5);
        assert_eq!(track.position(later), Duration::from_secs(95));
        let end = reported + Duration::from_secs(50);
        assert_eq!(track.position(end), Duration::from_secs(100));
        track.is_playing = false;
        assert_eq!(track.position(later), Duration::from_secs(90));
    }

    #[test]
    fn many_signals_become_one_and_commands_run_at_once() {
        let (sender, signals) = channel();
        let commands = RefCell::new(Vec::new());
        let gather = || gather(&signals, |command| commands.borrow_mut().push(command));
        for _ in 0..50 {
            sender.send(Signal::Piece).unwrap();
            sender.send(Signal::Progress).unwrap();
        }
        sender.send(Signal::Do(MediaCommand::Next)).unwrap();
        let piece = News {
            session: false,
            piece: true,
        };
        assert_eq!(gather(), Some(piece));
        assert_eq!(*commands.borrow(), [MediaCommand::Next]);
        sender.send(Signal::Progress).unwrap();
        assert_eq!(gather(), Some(News::default()));
        sender.send(Signal::Session).unwrap();
        sender.send(Signal::End).unwrap();
        assert_eq!(gather(), None);
        drop(sender);
        assert_eq!(super::gather(&signals, |_| ()), None);
    }

    #[test]
    fn a_flood_of_signals_still_gets_an_answer() {
        let (sender, signals) = channel();
        let flood = std::thread::spawn(move || while sender.send(Signal::Piece).is_ok() {});
        let started = Instant::now();
        assert!(gather(&signals, |_| ()).is_some());
        assert!(started.elapsed() < 20 * GATHER);
        drop(signals);
        flood.join().unwrap();
    }

    #[test]
    fn times_and_texts_of_other_programs_are_limited() {
        assert_eq!(span(15_000_000), Duration::from_millis(1500));
        assert_eq!(span(-1), Duration::ZERO);
        assert_eq!(known_length(span(i64::MAX)), Duration::ZERO);
        assert_eq!(known_length(span(20_000_000)), Duration::from_secs(2));
        assert_eq!(clean("  A\u{202e}B\u{2028}C\nD\u{7}\u{2067}  "), "AB C D");
        assert_eq!(clean(&"é".repeat(500)).chars().count(), LONGEST_TEXT);
    }

    #[test]
    fn only_real_changes_are_news() {
        let reported = Instant::now();
        let before = Track {
            title: "A".to_owned(),
            artist: "B".to_owned(),
            album: String::new(),
            app: None,
            is_playing: true,
            length: Duration::from_secs(100),
            position: Duration::from_secs(10),
            reported,
            cover: None,
        };
        let later = |position: u64| Track {
            position: Duration::from_secs(position),
            reported: reported + Duration::from_secs(5),
            ..before.clone()
        };
        assert!(later(15).is_expected(&before));
        assert!(later(16).is_expected(&before));
        assert!(!later(40).is_expected(&before));
        assert!(!later(10).is_expected(&before));
        let paused = Track {
            is_playing: false,
            ..later(15)
        };
        assert!(!paused.is_expected(&before));
    }
}
