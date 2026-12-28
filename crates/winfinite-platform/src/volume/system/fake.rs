//! Test machines have no speakers, so these pretend to be some.

use super::*;
use std::sync::Mutex;
use windows::Win32::Foundation::E_NOTIMPL;
use windows::Win32::Media::Audio::Endpoints::IAudioEndpointVolume_Impl;
use windows::core::{BOOL, Ref};

const OTHER: GUID = GUID::from_u128(7);

struct State {
    level: Level,
    listener: Option<IAudioEndpointVolumeCallback>,
}

// SAFETY: these tests stay on one thread.
unsafe impl Send for State {}

#[implement(IAudioEndpointVolume)]
struct Fake(Mutex<State>);

impl Fake_Impl {
    fn change(&self, mark: *const GUID, change: impl FnOnce(&mut Level)) -> Result<()> {
        let mut state = self.0.lock().unwrap();
        change(&mut state.level);
        // SAFETY: the callers pass a valid mark.
        let mark = unsafe { *mark };
        let mut data = AUDIO_VOLUME_NOTIFICATION_DATA {
            guidEventContext: mark,
            ..Default::default()
        };
        match &state.listener {
            // SAFETY: the data lives until the call ends.
            Some(listener) => unsafe { listener.OnNotify(&raw mut data) },
            None => Ok(()),
        }
    }
}

impl IAudioEndpointVolume_Impl for Fake_Impl {
    fn RegisterControlChangeNotify(&self, new: Ref<IAudioEndpointVolumeCallback>) -> Result<()> {
        self.0.lock().unwrap().listener = Some(new.ok()?.clone());
        Ok(())
    }

    fn UnregisterControlChangeNotify(&self, old: Ref<IAudioEndpointVolumeCallback>) -> Result<()> {
        let listener = self.0.lock().unwrap().listener.take();
        assert_eq!(listener.as_ref(), Some(old.ok()?));
        Ok(())
    }

    fn SetMasterVolumeLevelScalar(&self, share: f32, mark: *const GUID) -> Result<()> {
        self.change(mark, |level| level.share = share)
    }

    fn GetMasterVolumeLevelScalar(&self) -> Result<f32> {
        Ok(self.0.lock().unwrap().level.share)
    }

    fn SetMute(&self, is_muted: BOOL, mark: *const GUID) -> Result<()> {
        self.change(mark, |level| level.is_muted = is_muted.as_bool())
    }

    fn GetMute(&self) -> Result<BOOL> {
        Ok(self.0.lock().unwrap().level.is_muted.into())
    }

    fn GetChannelCount(&self) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn SetMasterVolumeLevel(&self, _: f32, _: *const GUID) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetMasterVolumeLevel(&self) -> Result<f32> {
        Err(E_NOTIMPL.into())
    }

    fn SetChannelVolumeLevel(&self, _: u32, _: f32, _: *const GUID) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn SetChannelVolumeLevelScalar(&self, _: u32, _: f32, _: *const GUID) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn GetChannelVolumeLevel(&self, _: u32) -> Result<f32> {
        Err(E_NOTIMPL.into())
    }

    fn GetChannelVolumeLevelScalar(&self, _: u32) -> Result<f32> {
        Err(E_NOTIMPL.into())
    }

    fn GetVolumeStepInfo(&self, _: *mut u32, _: *mut u32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn VolumeStepUp(&self, _: *const GUID) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn VolumeStepDown(&self, _: *const GUID) -> Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn QueryHardwareSupport(&self) -> Result<u32> {
        Err(E_NOTIMPL.into())
    }

    fn GetVolumeRange(&self, _: *mut f32, _: *mut f32, _: *mut f32) -> Result<()> {
        Err(E_NOTIMPL.into())
    }
}

fn speakers(share: f32, is_muted: bool) -> IAudioEndpointVolume {
    let level = Level { share, is_muted };
    let state = State {
        level,
        listener: None,
    };
    Fake(Mutex::new(state)).into()
}

#[test]
fn commands_change_the_level() {
    let (events, _signals) = channel();
    let knob = Knob::new(speakers(0.3, true), &events).unwrap();
    let level = |share, is_muted| Level { share, is_muted };
    assert_eq!(knob.level().unwrap(), level(0.3, true));
    knob.run(Command::Set(0.0)).unwrap();
    assert_eq!(knob.level().unwrap(), level(0.0, true));
    knob.run(Command::Set(0.5)).unwrap();
    assert_eq!(knob.level().unwrap(), level(0.5, false));
    knob.run(Command::ToggleMute).unwrap();
    assert_eq!(knob.level().unwrap(), level(0.5, true));
    knob.run(Command::ToggleMute).unwrap();
    assert_eq!(knob.level().unwrap(), level(0.5, false));
}

#[test]
fn only_changes_from_elsewhere_are_signals() {
    let (events, signals) = channel();
    let volume = speakers(0.3, false);
    let knob = Knob::new(volume.clone(), &events).unwrap();
    knob.run(Command::Set(0.5)).unwrap();
    knob.run(Command::ToggleMute).unwrap();
    assert!(signals.try_recv().is_err());
    // SAFETY: the mark is a constant.
    unsafe { volume.SetMasterVolumeLevelScalar(0.7, &OTHER) }.unwrap();
    assert!(matches!(signals.try_recv(), Ok(Signal::Changed)));
    drop(knob);
    // SAFETY: as above.
    unsafe { volume.SetMasterVolumeLevelScalar(0.8, &OTHER) }.unwrap();
    assert!(signals.try_recv().is_err());
}

#[test]
fn nonsense_from_a_driver_is_not_passed_on() {
    let (events, _signals) = channel();
    for (share, expected) in [(f32::NAN, 0.0), (4.0, 1.0), (-1.0, 0.0)] {
        let knob = Knob::new(speakers(share, false), &events).unwrap();
        assert_eq!(knob.level().unwrap().share, expected);
    }
}
