//! Tries what Windows allows a program with the package (temporary).

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
#[allow(unsafe_code, clippy::undocumented_unsafe_blocks, clippy::zombie_processes)]
fn main() {
    use std::time::{Duration, Instant};
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::Management::UserNotificationListener as Listener;
    use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
    use windows::Win32::Foundation::HWND;
    use windows::Win32::Storage::Packaging::Appx::{
        GetCurrentApplicationUserModelId, GetCurrentPackageFullName,
    };
    use windows::Win32::System::Com::{
        COINIT_APARTMENTTHREADED, COINIT_MULTITHREADED, CoInitializeEx,
    };
    use windows::Win32::UI::Shell::IInitializeWithWindow;
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::{Interface, PWSTR, w};

    let what: Vec<String> = std::env::args().skip(1).collect();
    let has = |name: &str| what.iter().any(|arg| arg == name);
    let mut text = [0u16; 512];
    let mut size = 512;
    let code = unsafe { GetCurrentPackageFullName(&mut size, Some(PWSTR(text.as_mut_ptr()))) };
    println!(
        "package {code:?} {}",
        String::from_utf16_lossy(&text[..size.min(100) as usize])
    );
    let mut size = 512;
    let code =
        unsafe { GetCurrentApplicationUserModelId(&mut size, Some(PWSTR(text.as_mut_ptr()))) };
    println!(
        "app {code:?} {}",
        String::from_utf16_lossy(&text[..size.min(100) as usize])
    );
    {
        use windows::Win32::Foundation::HANDLE;
        use windows::Win32::Security::*;
        use windows::Win32::System::Threading::{GetCurrentProcess, OpenProcessToken};
        let mut token = HANDLE::default();
        let mut label = [0u32; 32];
        let mut length = 0;
        unsafe {
            OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).unwrap();
            GetTokenInformation(
                token,
                TokenIntegrityLevel,
                Some(label.as_mut_ptr().cast()),
                128,
                &mut length,
            )
            .unwrap();
            let sid = (*label.as_ptr().cast::<TOKEN_MANDATORY_LABEL>()).Label.Sid;
            println!("integrity {:#x}", *GetSidSubAuthority(sid, 0));
        }
    }
    if has("write") {
        let folder = winfinite_platform::folders::settings_folder().unwrap();
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("probe.txt"), "x").unwrap();
        println!("wrote to {}", folder.display());
        println!("startup {:?}", winfinite_platform::startup::set_enabled(true));
        println!(
            "only instance {}",
            winfinite_platform::desktop::is_only_instance()
        );
        let action = winfinite_platform::shell::Action::Open(r"C:\Windows\System32\charmap.exe".into());
        println!("open {:?}", winfinite_platform::shell::perform(&action));
        std::process::Command::new(r"C:\Windows\System32\cmd.exe")
            .args(["/k", "title child"])
            .spawn()
            .unwrap();
        std::thread::sleep(Duration::from_secs(8));
        return;
    }
    let events = |name: &str| match Listener::Current() {
        Ok(listener) => {
            println!("{name}: status {:?}", listener.GetAccessStatus());
            println!(
                "{name}: with a window {:?}",
                listener.cast::<IInitializeWithWindow>().map(drop)
            );
            let result = listener.NotificationChanged(&TypedEventHandler::new(|_, _| {
                println!("EVENT");
                Ok(())
            }));
            println!("{name}: events {result:?}");
        }
        Err(e) => println!("{name}: no listener {e:?}"),
    };
    let pump = |seconds: u64| {
        let end = Instant::now() + Duration::from_secs(seconds);
        let mut message = MSG::default();
        while Instant::now() < end {
            unsafe {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    if has("sta") || has("window") {
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.unwrap();
    } else {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
    }
    if has("window") {
        let window: HWND = unsafe {
            CreateWindowExW(
                Default::default(),
                w!("STATIC"),
                w!("Probe"),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100,
                100,
                500,
                300,
                None,
                None,
                None,
                None,
            )
        }
        .unwrap();
        println!("front {:?}", unsafe { SetForegroundWindow(window) });
        pump(1);
    }
    events("start");
    let listener = Listener::Current().unwrap();
    if has("ask") {
        let asked = Instant::now();
        match listener.RequestAccessAsync() {
            Err(e) => println!("ask failed at once: {e:?}"),
            Ok(operation) => {
                let end = Instant::now() + Duration::from_secs(15);
                while Instant::now() < end
                    && operation.Status().unwrap() == windows::Foundation::AsyncStatus::Started
                {
                    pump(1);
                }
                println!(
                    "ask: {:?} {:?} after {:?}",
                    operation.Status(),
                    operation.GetResults(),
                    asked.elapsed()
                );
            }
        }
        events("after asking");
    }
    if has("read") {
        for _ in 0..2 {
            let begun = Instant::now();
            match listener
                .GetNotificationsAsync(NotificationKinds::Toast)
                .and_then(|list| list.join())
            {
                Err(e) => println!("read failed: {e:?}"),
                Ok(list) => {
                    println!("{} in {:?}", list.Size().unwrap(), begun.elapsed());
                    for notice in &list {
                        let app = notice.AppInfo();
                        println!(
                            "id {:?} at {:?} app {:?} name {:?}",
                            notice.Id(),
                            notice.CreationTime().map(|time| time.universal_time),
                            app.as_ref().map(|app| app.AppUserModelId()),
                            app.as_ref()
                                .map(|app| app.DisplayInfo().and_then(|info| info.DisplayName())),
                        );
                        let texts = notice
                            .Notification()
                            .and_then(|notice| notice.Visual())
                            .and_then(|visual| {
                                visual.GetBinding(&KnownNotificationBindings::ToastGeneric()?)
                            })
                            .and_then(|binding| binding.GetTextElements());
                        match texts {
                            Ok(texts) => {
                                for text in &texts {
                                    println!("  text {:?}", text.Text());
                                }
                            }
                            Err(e) => println!("  no texts {e:?}"),
                        }
                    }
                }
            }
            pump(4);
        }
    }
}
