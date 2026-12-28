//! The speakers that Windows uses for music, and news when it changes to others.
#![allow(unsafe_code)]

use windows::Win32::Foundation::PROPERTYKEY;
use windows::Win32::Media::Audio::{
    DEVICE_STATE, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, eMultimedia, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, CoCreateInstance};
use windows::core::{Interface, PCWSTR, Result, implement};

/// Belongs to a thread that keeps COM ready for longer than this.
pub struct Speakers {
    devices: IMMDeviceEnumerator,
    watcher: IMMNotificationClient,
}

impl Speakers {
    /// `changed` runs on a thread of Windows and must not wait for anything.
    pub fn watch(changed: impl Fn() + Send + Sync + 'static) -> Result<Speakers> {
        // SAFETY: COM is ready on this thread.
        let devices: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }?;
        let watcher = IMMNotificationClient::from(Watcher(Box::new(changed)));
        // SAFETY: the watcher is removed again in `drop`.
        unsafe { devices.RegisterEndpointNotificationCallback(&watcher) }?;
        Ok(Speakers { devices, watcher })
    }

    /// One of the ways to use the speakers. Fails if there are none.
    pub fn open<T: Interface>(&self) -> Result<T> {
        // SAFETY: only asks for an interface, without further parameters.
        unsafe {
            self.devices
                .GetDefaultAudioEndpoint(eRender, eMultimedia)?
                .Activate(CLSCTX_ALL, None)
        }
    }
}

impl Drop for Speakers {
    fn drop(&mut self) {
        // SAFETY: registered in `watch`.
        unsafe {
            self.devices
                .UnregisterEndpointNotificationCallback(&self.watcher)
        }
        .ok();
    }
}

#[implement(IMMNotificationClient)]
struct Watcher(Box<dyn Fn() + Send + Sync>);

impl IMMNotificationClient_Impl for Watcher_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> Result<()> {
        Ok(())
    }

    fn OnDeviceAdded(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, _: &PCWSTR) -> Result<()> {
        Ok(())
    }

    fn OnDefaultDeviceChanged(&self, flow: EDataFlow, role: ERole, _: &PCWSTR) -> Result<()> {
        if flow == eRender && role == eMultimedia {
            (self.0)();
        }
        Ok(())
    }

    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> Result<()> {
        Ok(())
    }
}
