//! Temporary: what each part of a look costs.

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
#[allow(unsafe_code, clippy::undocumented_unsafe_blocks)]
fn main() {
    use std::time::Instant;
    use windows::UI::Notifications::Management::UserNotificationListener as Listener;
    use windows::UI::Notifications::NotificationKinds;
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    fn work() -> f64 {
        let mut times = [FILETIME::default(); 4];
        let [a, b, kernel, user] = &mut times;
        unsafe { GetProcessTimes(GetCurrentProcess(), a, b, kernel, user) }.unwrap();
        f64::from(times[2].dwLowDateTime + times[3].dwLowDateTime) / 10_000.0
    }
    unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.unwrap();
    let what = std::env::args().nth(1).unwrap();
    let listener = Listener::Current().unwrap();
    let before = work();
    let start = Instant::now();
    for _ in 0..20 {
        listener.GetAccessStatus().unwrap();
        if what == "access" {
            continue;
        }
        let list = listener
            .GetNotificationsAsync(NotificationKinds::Toast)
            .unwrap();
        for held in list.join().unwrap() {
            if what == "ids" || what == "texts" {
                held.Id().unwrap();
                held.CreationTime().unwrap();
            }
            if what == "texts" {
                held.Notification().unwrap().Visual().unwrap();
            }
        }
    }
    let wall = start.elapsed().as_secs_f64() * 50.0;
    println!(
        "{what}: {:.1} ms of work and {wall:.1} ms for each",
        (work() - before) / 20.0
    );
}
