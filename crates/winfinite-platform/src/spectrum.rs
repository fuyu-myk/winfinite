//! Which tones the computer plays right now. The sound is never stored.

#[cfg_attr(not(windows), allow(dead_code))]
mod analysis;

use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::Duration;

pub const BANDS: usize = 20;

/// From low to high tones, each between 0 and 1. The volume makes no difference.
pub type Bands = [f32; BANDS];

pub use system::Listener;

#[cfg_attr(not(windows), allow(dead_code))]
enum Signal {
    /// Windows uses other speakers now.
    Device,
    End,
}

/// What to wait for before the next look.
#[derive(Debug, Clone, Copy)]
#[cfg_attr(not(windows), allow(dead_code))]
enum Pace {
    /// Until the next picture is due.
    Playing(Duration),
    /// Until something could play again.
    Silent,
    /// Until there could be speakers again.
    NoSpeakers,
}

/// Returns whether there are other speakers, or nothing at the end.
#[cfg_attr(not(windows), allow(dead_code))]
fn wait(signals: &Receiver<Signal>, pace: Pace) -> Option<bool> {
    const SILENT: Duration = Duration::from_millis(100);
    const NO_SPEAKERS: Duration = Duration::from_secs(2);
    let mut is_other_device = false;
    let time = match pace {
        Pace::Playing(time) => {
            // Waiting for a signal is only exact to about 16 ms on Windows.
            std::thread::sleep(time);
            Duration::ZERO
        }
        Pace::Silent => SILENT,
        Pace::NoSpeakers => NO_SPEAKERS,
    };
    if !time.is_zero() {
        match signals.recv_timeout(time) {
            Ok(Signal::Device) => is_other_device = true,
            Ok(Signal::End) | Err(RecvTimeoutError::Disconnected) => return None,
            Err(RecvTimeoutError::Timeout) => {}
        }
    }
    loop {
        match signals.try_recv() {
            Ok(Signal::Device) => is_other_device = true,
            Ok(Signal::End) | Err(TryRecvError::Disconnected) => return None,
            Err(TryRecvError::Empty) => return Some(is_other_device),
        }
    }
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    #[cfg(test)]
    mod fake;

    use super::analysis::{Analyzer, EMPTY};
    use super::{Bands, Pace, Signal, wait};
    use crate::com::Com;
    use crate::speakers::Speakers;
    use std::io;
    use std::sync::mpsc::{Receiver, Sender, channel};
    use std::thread;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::E_NOTIMPL;
    use windows::Win32::Media::Audio::{
        AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK,
        IAudioCaptureClient, IAudioClient, WAVEFORMATEX, WAVEFORMATEXTENSIBLE,
    };
    use windows::Win32::Media::KernelStreaming::WAVE_FORMAT_EXTENSIBLE;
    use windows::Win32::Media::Multimedia::{
        KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT,
    };
    use windows::Win32::System::Com::CoTaskMemFree;
    use windows::core::{Error, Result};

    const REPORT_EVERY: Duration = Duration::from_nanos(1_000_000_000 / 30);
    /// Longer than any pause between two looks, in units of 100 ns.
    const BUFFER: i64 = 5_000_000;
    /// A buffer of this length has far fewer.
    const MOST_PACKETS: usize = 1000;

    /// Listens to what the speakers play until it is dropped.
    pub struct Listener(Sender<Signal>);

    impl Listener {
        /// Reports about 30 times a second while something plays, and zeros once when it ends.
        pub fn start(report: impl Fn(Bands) + Send + 'static) -> io::Result<Listener> {
            let (sender, signals) = channel();
            let events = sender.clone();
            thread::Builder::new()
                .name("spectrum".to_owned())
                .spawn(move || {
                    // Without this part of Windows, there is never any sound.
                    listen(&signals, events, &report).ok();
                })?;
            Ok(Listener(sender))
        }
    }

    impl Drop for Listener {
        fn drop(&mut self) {
            self.0.send(Signal::End).ok();
        }
    }

    fn listen(
        signals: &Receiver<Signal>,
        events: Sender<Signal>,
        report: &dyn Fn(Bands),
    ) -> Result<()> {
        let _com = Com::start_for_events()?;
        let speakers = Speakers::watch(move || {
            events.send(Signal::Device).ok();
        })?;
        let open = || Tap::open(speakers.open().ok()?).ok();
        let mut tap = open();
        let mut shown = EMPTY;
        let mut looked = Instant::now();
        loop {
            let pace = match &tap {
                None => Pace::NoSpeakers,
                Some(tap) if tap.analyzer.is_resting() => Pace::Silent,
                Some(_) => Pace::Playing(REPORT_EVERY.saturating_sub(looked.elapsed())),
            };
            let Some(is_other_device) = wait(signals, pace) else {
                return Ok(());
            };
            if is_other_device || tap.is_none() {
                tap = open();
            }
            let passed = looked.elapsed();
            looked = Instant::now();
            let bands = tap.as_mut().map_or(Ok(EMPTY), |tap| tap.look(passed));
            if bands.is_err() {
                // The speakers are gone or were set up anew.
                tap = open();
            }
            let bands = bands.unwrap_or(EMPTY);
            if bands != EMPTY || shown != EMPTY {
                report(bands);
            }
            shown = bands;
        }
    }

    /// Gets a copy of what one pair of speakers plays. Windows takes it before the volume and
    /// the mute switch, unless asked otherwise.
    struct Tap {
        client: IAudioClient,
        capture: IAudioCaptureClient,
        channels: usize,
        analyzer: Analyzer,
    }

    impl Tap {
        fn open(client: IAudioClient) -> Result<Tap> {
            // SAFETY: the format is freed after its last use. The other parameters are constants.
            unsafe {
                let format = client.GetMixFormat()?;
                let shape = shape_of(format);
                let mode = AUDCLNT_SHAREMODE_SHARED;
                let flags = AUDCLNT_STREAMFLAGS_LOOPBACK;
                let ready = client.Initialize(mode, flags, BUFFER, 0, format, None);
                CoTaskMemFree(Some(format.cast()));
                ready?;
                let (rate, channels) = shape.ok_or(Error::from_hresult(E_NOTIMPL))?;
                let capture = client.GetService()?;
                client.Start()?;
                Ok(Tap {
                    client,
                    capture,
                    channels,
                    analyzer: Analyzer::new(rate, channels),
                })
            }
        }

        fn look(&mut self, passed: Duration) -> Result<Bands> {
            Ok(if self.read()? {
                self.analyzer.look(passed)
            } else {
                self.analyzer.rest(passed)
            })
        }

        /// Returns whether anything arrived. Nothing does while no program plays.
        fn read(&mut self) -> Result<bool> {
            let mut has_arrived = false;
            for _ in 0..MOST_PACKETS {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                // SAFETY: the outputs are writable.
                unsafe {
                    if self.capture.GetNextPacketSize()? == 0 {
                        break;
                    }
                    self.capture.GetBuffer(
                        &raw mut data,
                        &raw mut frames,
                        &raw mut flags,
                        None,
                        None,
                    )?;
                }
                let samples = data.cast::<f32>().cast_const();
                let is_silent = flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0;
                if frames == 0 {
                    break;
                } else if is_silent || samples.is_null() || !samples.is_aligned() {
                    self.analyzer.hear_silence(frames as usize);
                } else {
                    // SAFETY: Windows lends this many frames until `ReleaseBuffer`, in the format
                    // that was checked in `open`.
                    let samples = unsafe {
                        std::slice::from_raw_parts(samples, frames as usize * self.channels)
                    };
                    self.analyzer.hear(samples);
                }
                // SAFETY: gives back exactly what `GetBuffer` lent.
                unsafe { self.capture.ReleaseBuffer(frames) }?;
                has_arrived = true;
            }
            Ok(has_arrived)
        }
    }

    impl Drop for Tap {
        fn drop(&mut self) {
            // SAFETY: takes no parameters. Speakers that are gone may refuse.
            unsafe { self.client.Stop() }.ok();
        }
    }

    /// The samples per second and the channels, if the samples are numbers of the type `f32`.
    /// Windows always mixes in these.
    ///
    /// # Safety
    /// `format` has to come from `GetMixFormat`, or be null.
    unsafe fn shape_of(format: *const WAVEFORMATEX) -> Option<(u32, usize)> {
        const RATES: std::ops::RangeInclusive<u32> = 8_000..=768_000;
        const MOST_CHANNELS: u16 = 32;
        // SAFETY: valid according to the caller. The structure may not be aligned.
        let basic = unsafe { (!format.is_null()).then(|| format.read_unaligned()) }?;
        let extra = size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>();
        let is_float = if u32::from(basic.wFormatTag) == WAVE_FORMAT_EXTENSIBLE {
            usize::from(basic.cbSize) >= extra && {
                // SAFETY: the tag and the size say that the longer structure is there.
                let full = unsafe { format.cast::<WAVEFORMATEXTENSIBLE>().read_unaligned() };
                let kind = full.SubFormat;
                kind == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT
            }
        } else {
            u32::from(basic.wFormatTag) == WAVE_FORMAT_IEEE_FLOAT
        };
        let channels = basic.nChannels;
        let is_expected = is_float
            && basic.wBitsPerSample == 32
            && (1..=MOST_CHANNELS).contains(&channels)
            && basic.nBlockAlign == channels * 4
            && RATES.contains(&{ basic.nSamplesPerSec });
        is_expected.then_some((basic.nSamplesPerSec, usize::from(channels)))
    }
}

#[cfg(not(windows))]
mod system {
    use super::Bands;
    use std::io;

    pub struct Listener;

    impl Listener {
        pub fn start(_: impl Fn(Bands) + Send + 'static) -> io::Result<Listener> {
            Ok(Listener)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;
    use std::time::Instant;

    #[test]
    fn waiting_ends_at_once_when_it_is_over() {
        for pace in [
            Pace::Silent,
            Pace::NoSpeakers,
            Pace::Playing(Duration::ZERO),
        ] {
            let (sender, signals) = channel();
            sender.send(Signal::Device).unwrap();
            sender.send(Signal::End).unwrap();
            let started = Instant::now();
            assert_eq!(wait(&signals, pace), None);
            drop(sender);
            assert_eq!(wait(&signals, pace), None);
            assert!(started.elapsed() < Duration::from_millis(50));
        }
    }

    #[test]
    fn other_speakers_are_noticed() {
        let (sender, signals) = channel();
        assert_eq!(wait(&signals, Pace::Silent), Some(false));
        let soon = Pace::Playing(Duration::from_millis(1));
        assert_eq!(wait(&signals, soon), Some(false));
        sender.send(Signal::Device).unwrap();
        sender.send(Signal::Device).unwrap();
        assert_eq!(wait(&signals, soon), Some(true));
        assert_eq!(wait(&signals, soon), Some(false));
    }
}
