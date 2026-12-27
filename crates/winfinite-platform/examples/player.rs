//! Pretends to play music, so that tests can see it on the island. It makes no sound, and prints
//! what it was asked to do.

#[cfg(windows)]
fn main() -> windows::core::Result<()> {
    player::run()
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
#[allow(unsafe_code)]
mod player {
    use std::time::Duration;
    use windows::Foundation::{TimeSpan, TypedEventHandler};
    use windows::Media::{
        MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
        SystemMediaTransportControlsButton as Button,
        SystemMediaTransportControlsTimelineProperties,
    };
    use windows::Storage::Streams::{
        DataWriter, InMemoryRandomAccessStream, RandomAccessStreamReference,
    };
    use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx};
    use windows::Win32::System::WinRT::ISystemMediaTransportControlsInterop;
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DispatchMessageW, GetMessageW, MSG, WS_POPUP,
    };
    use windows::core::{HSTRING, Result, factory, h, w};

    const SIDE: u32 = 64;

    pub fn run() -> Result<()> {
        // SAFETY: the class belongs to Windows and the window lives until the program ends.
        let controls: SystemMediaTransportControls = unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok()?;
            let class = w!("STATIC");
            let style = WS_POPUP;
            let window = CreateWindowExW(
                Default::default(),
                class,
                w!("Player"),
                style,
                0,
                0,
                0,
                0,
                None,
                None,
                None,
                None,
            )?;
            factory::<SystemMediaTransportControls, ISystemMediaTransportControlsInterop>()?
                .GetForWindow(window)?
        };
        controls.SetIsEnabled(true)?;
        controls.SetIsPlayEnabled(true)?;
        controls.SetIsPauseEnabled(true)?;
        controls.SetIsNextEnabled(true)?;
        controls.SetIsPreviousEnabled(true)?;
        show(&controls, h!("Slow Sunset over the Quiet Harbour"))?;
        report(&controls, true, Duration::from_secs(80))?;
        controls.ButtonPressed(&TypedEventHandler::new(
            move |controls: windows::core::Ref<SystemMediaTransportControls>,
                  pressed: windows::core::Ref<
                windows::Media::SystemMediaTransportControlsButtonPressedEventArgs,
            >| {
                let controls = controls.ok()?;
                match pressed.ok()?.Button()? {
                    Button::Pause => {
                        println!("pause");
                        report(controls, false, Duration::from_secs(90))
                    }
                    Button::Play => {
                        println!("play");
                        report(controls, true, Duration::from_secs(90))
                    }
                    Button::Next => {
                        println!("next");
                        show(controls, h!("Morning Rain"))?;
                        report(controls, true, Duration::ZERO)
                    }
                    other => {
                        println!("button {}", other.0);
                        Ok(())
                    }
                }
            },
        ))?;
        println!("ready");
        let mut message = MSG::default();
        // SAFETY: `message` is writable, and every message is passed on unchanged.
        unsafe {
            while GetMessageW(&raw mut message, None, 0, 0).0 > 0 {
                DispatchMessageW(&raw const message);
            }
        }
        Ok(())
    }

    fn show(controls: &SystemMediaTransportControls, title: &HSTRING) -> Result<()> {
        let shown = controls.DisplayUpdater()?;
        shown.SetType(MediaPlaybackType::Music)?;
        shown.MusicProperties()?.SetTitle(title)?;
        shown.MusicProperties()?.SetArtist(h!("Evening Waves"))?;
        let stream = InMemoryRandomAccessStream::new()?;
        let writer = DataWriter::CreateDataWriter(&stream)?;
        writer.WriteBytes(&cover())?;
        writer.StoreAsync()?.join()?;
        writer.DetachStream()?;
        shown.SetThumbnail(&RandomAccessStreamReference::CreateFromStream(&stream)?)?;
        shown.Update()
    }

    fn report(
        controls: &SystemMediaTransportControls,
        is_playing: bool,
        position: Duration,
    ) -> Result<()> {
        let time = |time: Duration| TimeSpan {
            duration: time.as_nanos() as i64 / 100,
        };
        let timeline = SystemMediaTransportControlsTimelineProperties::new()?;
        timeline.SetEndTime(time(Duration::from_secs(214)))?;
        timeline.SetMaxSeekTime(time(Duration::from_secs(214)))?;
        timeline.SetPosition(time(position))?;
        controls.UpdateTimelineProperties(&timeline)?;
        controls.SetPlaybackStatus(if is_playing {
            MediaPlaybackStatus::Playing
        } else {
            MediaPlaybackStatus::Paused
        })
    }

    /// A bitmap file with a gradient.
    fn cover() -> Vec<u8> {
        let size = SIDE * SIDE * 4;
        let mut file = b"BM".to_vec();
        for value in [
            54 + size,
            0,
            54,
            40,
            SIDE,
            SIDE,
            1 | 32 << 16,
            0,
            size,
            0,
            0,
            0,
            0,
        ] {
            file.extend(value.to_le_bytes());
        }
        for at in 0..SIDE * SIDE {
            let (x, y) = (at % SIDE * 4, at / SIDE * 4);
            file.extend([200, x as u8, y as u8, 255]);
        }
        file
    }
}
