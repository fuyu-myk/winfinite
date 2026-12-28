//! How loud the computer is.

use std::sync::mpsc::{Receiver, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Windows often sends several signals for one change.
#[cfg_attr(not(windows), allow(dead_code))]
const GATHER: Duration = Duration::from_millis(30);
/// A slider that is dragged knows its own place. It only needs to hear where it ended.
#[cfg_attr(not(windows), allow(dead_code))]
const SETTLE: Duration = Duration::from_millis(150);
#[cfg_attr(not(windows), allow(dead_code))]
const TRY_AGAIN: Duration = Duration::from_secs(2);
/// So that a flood of commands can't keep the thread from carrying them out.
#[cfg_attr(not(windows), allow(dead_code))]
const MOST_AT_ONCE: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    /// Between 0 and 1.
    pub share: f32,
    pub is_muted: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Command {
    Set(f32),
    ToggleMute,
}

#[cfg_attr(not(windows), allow(dead_code))]
enum Signal {
    /// Another program or a key changed the volume.
    Changed,
    /// Windows uses other speakers now.
    Device,
    Do(Command),
    End,
}

#[derive(Debug, Default, PartialEq)]
#[cfg_attr(not(windows), allow(dead_code))]
struct News {
    is_changed: bool,
    is_other_device: bool,
    commands: Vec<Command>,
    is_over: bool,
}

#[cfg_attr(not(windows), allow(dead_code))]
impl News {
    /// Only the last of several places of a slider counts.
    fn add(&mut self, command: Command) {
        if let (Some(Command::Set(share)), Command::Set(newer)) =
            (self.commands.last_mut(), command)
        {
            *share = newer;
        } else {
            self.commands.push(command);
        }
    }

    /// When to report next.
    fn due(&self, before: Option<Instant>, now: Instant) -> Option<Instant> {
        if let Some(Command::Set(_)) = self.commands.last() {
            Some(now + SETTLE)
        } else if *self == News::default() {
            before
        } else {
            let soon = now + GATHER;
            Some(before.map_or(soon, |before| before.min(soon)))
        }
    }
}

/// Waits until something arrives or until the given time.
#[cfg_attr(not(windows), allow(dead_code))]
fn gather(signals: &Receiver<Signal>, until: Option<Instant>) -> News {
    let first = match until.map(|until| until.saturating_duration_since(Instant::now())) {
        None => signals.recv().unwrap_or(Signal::End),
        Some(left) => match signals.recv_timeout(left) {
            Ok(signal) => signal,
            Err(RecvTimeoutError::Timeout) => return News::default(),
            Err(RecvTimeoutError::Disconnected) => Signal::End,
        },
    };
    let mut news = News::default();
    for signal in std::iter::once(first).chain(signals.try_iter().take(MOST_AT_ONCE)) {
        match signal {
            Signal::Changed => news.is_changed = true,
            Signal::Device => news.is_other_device = true,
            Signal::Do(command) => news.add(command),
            Signal::End => news.is_over = true,
        }
    }
    news
}

#[cfg_attr(not(windows), allow(dead_code))]
fn valid_share(share: f32) -> Option<f32> {
    (!share.is_nan()).then(|| share.clamp(0.0, 1.0))
}

pub use system::Volume;

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    #[cfg(test)]
    mod fake;

    use super::{Command, Level, Signal, TRY_AGAIN, gather, valid_share};
    use crate::com::Com;
    use crate::speakers::Speakers;
    use std::io;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread;
    use std::time::Instant;
    use windows::Win32::Media::Audio::AUDIO_VOLUME_NOTIFICATION_DATA;
    use windows::Win32::Media::Audio::Endpoints::{
        IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
    };
    use windows::core::{GUID, Result, implement};

    /// Marks our own changes, which nobody needs to tell us about.
    const OWN: GUID = GUID::from_u128(0x8f0c_2a5e_41b7_4d0e_9c63_d2b1_7e5a_90f4);

    /// Follows the volume of the speakers in use until it is dropped.
    pub struct Volume(Sender<Signal>);

    impl Volume {
        /// Reports the level now and after each change, or nothing without speakers. While `set`
        /// is called again and again, it reports only once at the end.
        pub fn start(report: impl Fn(Option<Level>) + Send + 'static) -> io::Result<Volume> {
            let (sender, signals) = channel();
            let events = sender.clone();
            thread::Builder::new()
                .name("volume".to_owned())
                .spawn(move || {
                    if follow(&signals, &events, &report).is_err() {
                        // Without this part of Windows there are no speakers either.
                        report(None);
                    }
                })?;
            Ok(Volume(sender))
        }

        /// Between 0 and 1. Anything above 0 also ends the silence of a muted computer.
        pub fn set(&self, share: f32) {
            if let Some(share) = valid_share(share) {
                self.0.send(Signal::Do(Command::Set(share))).ok();
            }
        }

        pub fn toggle_mute(&self) {
            self.0.send(Signal::Do(Command::ToggleMute)).ok();
        }
    }

    impl Drop for Volume {
        fn drop(&mut self) {
            self.0.send(Signal::End).ok();
        }
    }

    /// Fails only before the first report.
    fn follow(
        signals: &Receiver<Signal>,
        events: &Sender<Signal>,
        report: &dyn Fn(Option<Level>),
    ) -> Result<()> {
        let _com = Com::start_for_events()?;
        let changed = events.clone();
        let speakers = Speakers::watch(move || {
            changed.send(Signal::Device).ok();
        })?;
        let open = || Knob::new(speakers.open().ok()?, events).ok();
        let mut knob = open();
        let level = |knob: &Option<Knob>| knob.as_ref().and_then(|knob| knob.level().ok());
        let mut known = level(&knob);
        report(known);
        let mut due = None;
        loop {
            // New speakers may need a moment, and Windows doesn't say when they are ready.
            let again = knob.is_none().then(|| Instant::now() + TRY_AGAIN);
            let news = gather(signals, due.or(again));
            if news.is_other_device || knob.is_none() {
                knob = open();
                due = due.or_else(|| knob.is_some().then(Instant::now));
            }
            for command in &news.commands {
                if knob
                    .as_ref()
                    .is_some_and(|knob| knob.run(*command).is_err())
                {
                    // The speakers may have been set up anew.
                    knob = open();
                    knob.as_ref().and_then(|knob| knob.run(*command).ok());
                }
            }
            if news.is_over {
                return Ok(());
            }
            let now = Instant::now();
            due = news.due(due, now);
            if due.is_some_and(|due| due <= now) {
                due = None;
                let level = level(&knob);
                if level.is_none() {
                    knob = None;
                }
                if level != known {
                    known = level;
                    report(known);
                }
            }
        }
    }

    /// The volume of one pair of speakers.
    struct Knob {
        volume: IAudioEndpointVolume,
        listener: IAudioEndpointVolumeCallback,
    }

    impl Knob {
        fn new(volume: IAudioEndpointVolume, events: &Sender<Signal>) -> Result<Knob> {
            let listener = IAudioEndpointVolumeCallback::from(Listener(events.clone()));
            // SAFETY: the listener is removed again in `drop`.
            unsafe { volume.RegisterControlChangeNotify(&listener) }?;
            Ok(Knob { volume, listener })
        }

        fn level(&self) -> Result<Level> {
            // SAFETY: only asks for values.
            let (share, is_muted) = unsafe {
                (
                    self.volume.GetMasterVolumeLevelScalar()?,
                    self.volume.GetMute()?.as_bool(),
                )
            };
            Ok(Level {
                share: valid_share(share).unwrap_or(0.0),
                is_muted,
            })
        }

        fn run(&self, command: Command) -> Result<()> {
            // SAFETY: the mark for our own changes is a constant.
            unsafe {
                let is_muted = self.volume.GetMute()?.as_bool();
                match command {
                    Command::Set(share) => {
                        self.volume.SetMasterVolumeLevelScalar(share, &OWN)?;
                        if share > 0.0 && is_muted {
                            self.volume.SetMute(false, &OWN)?;
                        }
                    }
                    Command::ToggleMute => self.volume.SetMute(!is_muted, &OWN)?,
                }
            }
            Ok(())
        }
    }

    impl Drop for Knob {
        fn drop(&mut self) {
            // SAFETY: registered in `new`. Speakers that are gone may refuse.
            unsafe { self.volume.UnregisterControlChangeNotify(&self.listener) }.ok();
        }
    }

    #[implement(IAudioEndpointVolumeCallback)]
    struct Listener(Sender<Signal>);

    impl IAudioEndpointVolumeCallback_Impl for Listener_Impl {
        fn OnNotify(&self, data: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> Result<()> {
            // SAFETY: Windows passes a valid pointer for the time of this call, or none.
            let mark = unsafe { data.as_ref() }.map(|data| data.guidEventContext);
            if mark != Some(OWN) {
                self.0.send(Signal::Changed).ok();
            }
            Ok(())
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::Level;
    use std::io;

    pub struct Volume;

    impl Volume {
        pub fn start(report: impl Fn(Option<Level>) + Send + 'static) -> io::Result<Volume> {
            report(None);
            Ok(Volume)
        }

        pub fn set(&self, _: f32) {}

        pub fn toggle_mute(&self) {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    #[test]
    fn only_shares_between_0_and_1_are_used() {
        assert_eq!(valid_share(0.4), Some(0.4));
        assert_eq!(valid_share(-3.0), Some(0.0));
        assert_eq!(valid_share(f32::INFINITY), Some(1.0));
        assert_eq!(valid_share(f32::NAN), None);
    }

    #[test]
    fn only_the_last_place_of_a_slider_is_set() {
        let (sender, signals) = channel();
        let commands = [
            Command::Set(0.1),
            Command::Set(0.2),
            Command::ToggleMute,
            Command::Set(0.3),
            Command::Set(0.4),
        ];
        for command in commands {
            sender.send(Signal::Do(command)).unwrap();
        }
        let news = gather(&signals, None);
        let expected = [Command::Set(0.2), Command::ToggleMute, Command::Set(0.4)];
        assert_eq!(news.commands, expected);
    }

    #[test]
    fn the_last_commands_still_count_at_the_end() {
        let (sender, signals) = channel();
        sender.send(Signal::Do(Command::Set(0.5))).unwrap();
        sender.send(Signal::End).unwrap();
        let expected = News {
            commands: vec![Command::Set(0.5)],
            is_over: true,
            ..News::default()
        };
        assert_eq!(gather(&signals, None), expected);
        drop(sender);
        assert!(gather(&signals, None).is_over);
        assert!(gather(&signals, Some(Instant::now())).is_over);
    }

    #[test]
    fn a_flood_of_commands_still_gets_an_answer() {
        let (sender, signals) = channel();
        let flood =
            std::thread::spawn(
                move || {
                    while sender.send(Signal::Do(Command::ToggleMute)).is_ok() {}
                },
            );
        assert!(gather(&signals, None).commands.len() <= MOST_AT_ONCE + 1);
        drop(signals);
        flood.join().unwrap();
    }

    #[test]
    fn a_dragged_slider_hears_only_where_it_ended() {
        let now = Instant::now();
        let later = |millis| now + Duration::from_millis(millis);
        let set = News {
            commands: vec![Command::Set(0.5)],
            ..News::default()
        };
        let due = set.due(None, now);
        assert_eq!(due, Some(now + SETTLE));
        assert_eq!(set.due(due, later(100)), Some(later(100) + SETTLE));
        // Nothing new just means that the time came.
        assert_eq!(News::default().due(due, later(150)), due);
    }

    #[test]
    fn changes_from_elsewhere_are_reported_soon_and_together() {
        let now = Instant::now();
        let changed = News {
            is_changed: true,
            ..News::default()
        };
        let due = changed.due(None, now);
        assert_eq!(due, Some(now + GATHER));
        assert_eq!(changed.due(due, now + GATHER / 2), due);
        let mute = News {
            commands: vec![Command::ToggleMute],
            ..News::default()
        };
        assert_eq!(mute.due(Some(now + SETTLE), now), Some(now + GATHER));
    }

    #[test]
    fn waiting_ends_when_it_is_time_to_report() {
        let (_sender, signals) = channel();
        let due = Instant::now() + Duration::from_millis(5);
        assert_eq!(gather(&signals, Some(due)), News::default());
        assert!(Instant::now() >= due);
    }
}
