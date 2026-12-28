//! Test machines have no speakers, so these pretend to be some.

use super::*;
use std::collections::VecDeque;
use std::f32::consts::TAU;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::Win32::Foundation::{E_NOINTERFACE, HANDLE};
use windows::Win32::Media::Audio::{
    AUDCLNT_E_DEVICE_INVALIDATED, AUDCLNT_SHAREMODE, IAudioCaptureClient_Impl, IAudioClient_Impl,
    WAVEFORMATEXTENSIBLE_0,
};
use windows::Win32::System::Com::CoTaskMemAlloc;
use windows::core::{GUID, HRESULT, Interface, implement};

const RATE: u32 = 48_000;

#[derive(Default)]
struct State {
    /// Packets without samples are marked as silent. After the last one the speakers are gone.
    packets: Mutex<VecDeque<Option<Vec<f32>>>>,
    is_gone: AtomicBool,
    is_lent: AtomicBool,
    is_playing: AtomicBool,
}

#[implement(IAudioClient)]
struct Client {
    format: WAVEFORMATEXTENSIBLE,
    state: Arc<State>,
}

#[implement(IAudioCaptureClient)]
struct Capture(Arc<State>);

impl IAudioClient_Impl for Client_Impl {
    fn Initialize(
        &self,
        mode: AUDCLNT_SHAREMODE,
        flags: u32,
        _: i64,
        period: i64,
        format: *const WAVEFORMATEX,
        _: *const GUID,
    ) -> Result<()> {
        assert_eq!(mode, AUDCLNT_SHAREMODE_SHARED);
        assert_eq!((flags, period), (AUDCLNT_STREAMFLAGS_LOOPBACK, 0));
        assert!(!format.is_null());
        Ok(())
    }

    fn GetMixFormat(&self) -> Result<*mut WAVEFORMATEX> {
        // SAFETY: the memory is as large as the format, and the caller frees it.
        unsafe {
            let copy = CoTaskMemAlloc(size_of::<WAVEFORMATEXTENSIBLE>());
            copy.cast::<WAVEFORMATEXTENSIBLE>()
                .write_unaligned(self.format);
            Ok(copy.cast())
        }
    }

    fn GetService(&self, id: *const GUID, output: *mut *mut std::ffi::c_void) -> Result<()> {
        let capture = IAudioCaptureClient::from(Capture(Arc::clone(&self.state)));
        // SAFETY: the caller passes a valid name and a writable output.
        unsafe {
            if *id != IAudioCaptureClient::IID {
                return Err(E_NOINTERFACE.into());
            }
            *output = capture.into_raw();
        }
        Ok(())
    }

    fn Start(&self) -> Result<()> {
        self.state.is_playing.store(true, Ordering::Relaxed);
        Ok(())
    }

    fn Stop(&self) -> Result<()> {
        self.state.is_playing.store(false, Ordering::Relaxed);
        Ok(())
    }

    fn GetBufferSize(&self) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn GetStreamLatency(&self) -> Result<i64> {
        Err(E_NOTIMPL.into())
    }

    fn GetCurrentPadding(&self) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn IsFormatSupported(
        &self,
        _: AUDCLNT_SHAREMODE,
        _: *const WAVEFORMATEX,
        _: *mut *mut WAVEFORMATEX,
    ) -> HRESULT {
        E_NOTIMPL
    }

    fn GetDevicePeriod(&self, _: *mut i64, _: *mut i64) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Reset(&self) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetEventHandle(&self, _: HANDLE) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

impl IAudioCaptureClient_Impl for Capture_Impl {
    fn GetBuffer(
        &self,
        data: *mut *mut u8,
        frames: *mut u32,
        flags: *mut u32,
        _: *mut u64,
        _: *mut u64,
    ) -> Result<()> {
        assert!(!self.0.is_lent.swap(true, Ordering::Relaxed));
        let packets = self.0.packets.lock().unwrap();
        // SAFETY: the outputs are writable. The packet stays until it is given back.
        unsafe {
            match packets.front().unwrap() {
                Some(samples) => {
                    *data = samples.as_ptr().cast_mut().cast();
                    *frames = samples.len() as u32 / 2;
                }
                None => {
                    *data = std::ptr::null_mut();
                    *frames = RATE / 100;
                    *flags = AUDCLNT_BUFFERFLAGS_SILENT.0 as u32;
                }
            }
        }
        Ok(())
    }

    fn ReleaseBuffer(&self, frames: u32) -> Result<()> {
        assert!(self.0.is_lent.swap(false, Ordering::Relaxed));
        let packet = self.0.packets.lock().unwrap().pop_front().unwrap();
        let length = packet.map_or(RATE / 100, |samples| samples.len() as u32 / 2);
        assert_eq!(frames, length);
        Ok(())
    }

    fn GetNextPacketSize(&self) -> Result<u32> {
        let packets = self.0.packets.lock().unwrap();
        if packets.is_empty() && self.0.is_gone.load(Ordering::Relaxed) {
            return Err(AUDCLNT_E_DEVICE_INVALIDATED.into());
        }
        Ok(packets.front().map_or(0, |_| RATE / 100))
    }
}

fn format(bits: u16, kind: GUID) -> WAVEFORMATEXTENSIBLE {
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: 2,
            nSamplesPerSec: RATE,
            nAvgBytesPerSec: RATE * 2 * u32::from(bits / 8),
            nBlockAlign: 2 * bits / 8,
            wBitsPerSample: bits,
            cbSize: 22,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: bits,
        },
        dwChannelMask: 3,
        SubFormat: kind,
    }
}

fn speakers(format: WAVEFORMATEXTENSIBLE) -> (IAudioClient, Arc<State>) {
    let state = Arc::new(State::default());
    let client = Client {
        format,
        state: Arc::clone(&state),
    };
    (client.into(), state)
}

/// 10 ms each, as Windows does it.
fn tone(pitch: f32, packets: usize) -> impl Iterator<Item = Option<Vec<f32>>> {
    (0..packets).map(move |packet| {
        let sample = |index: usize| {
            let time = (packet * 480 + index / 2) as f32 / RATE as f32;
            0.2 * (TAU * pitch * time).sin()
        };
        Some((0..960).map(sample).collect())
    })
}

#[test]
fn a_tone_from_the_speakers_becomes_bands() {
    let step = Duration::from_millis(100);
    let (client, state) = speakers(format(32, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT));
    let mut tap = Tap::open(client).unwrap();
    assert!(state.is_playing.load(Ordering::Relaxed));
    assert_eq!(tap.look(step).unwrap(), EMPTY);
    for _ in 0..5 {
        state.packets.lock().unwrap().extend(tone(1000.0, 10));
        tap.look(step).unwrap();
    }
    let bands = tap.look(Duration::from_millis(1)).unwrap();
    // 1000 Hz lies a bit above the middle of all bands.
    assert!(bands[10] > 0.9 && bands[3] < 0.1, "{bands:?}");
    state.packets.lock().unwrap().extend(vec![None; 100]);
    for _ in 0..20 {
        tap.look(step).unwrap();
    }
    assert_eq!(tap.look(step).unwrap(), EMPTY);
    assert!(state.packets.lock().unwrap().is_empty());
    state.is_gone.store(true, Ordering::Relaxed);
    assert!(tap.look(step).is_err());
    drop(tap);
    assert!(!state.is_playing.load(Ordering::Relaxed));
}

#[test]
fn unknown_formats_are_refused() {
    let whole_numbers = GUID::from_u128(0x0000_0001_0000_0010_8000_00aa_0038_9b71);
    let mut short = format(32, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT);
    short.Format.cbSize = 0;
    let mut silent = format(32, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT);
    silent.Format.nChannels = 0;
    for format in [
        format(16, whole_numbers),
        format(32, whole_numbers),
        format(64, KSDATAFORMAT_SUBTYPE_IEEE_FLOAT),
        short,
        silent,
    ] {
        let (client, state) = speakers(format);
        assert!(Tap::open(client).is_err());
        assert!(!state.is_playing.load(Ordering::Relaxed));
    }
}
