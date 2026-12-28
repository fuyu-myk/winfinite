//! Sound and pages from the internet on a real computer. The test machines have no speakers.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::io::ErrorKind;
use std::net::ToSocketAddrs;
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::thread::sleep;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::FILETIME;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use winfinite_platform::spectrum::Listener;
use winfinite_platform::volume::Volume;
use winfinite_platform::web;

const MOMENT: Duration = Duration::from_secs(5);

/// How long this program has kept a processor busy.
fn processor_time() -> Duration {
    let mut times = [FILETIME::default(); 4];
    let [created, ended, kernel, user] = &mut times;
    // SAFETY: the outputs are writable, and the handle of the own process is always valid.
    unsafe { GetProcessTimes(GetCurrentProcess(), created, ended, kernel, user) }.unwrap();
    let span = |time: &FILETIME| {
        let units = u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime);
        Duration::from_nanos(units * 100)
    };
    span(kernel) + span(user)
}

/// Waits until the thread has let go of its report, which is the last thing it does.
fn wait_for_end<T>(reports: &Receiver<T>) -> Duration {
    let started = Instant::now();
    while reports.recv_timeout(MOMENT).is_ok() {}
    started.elapsed()
}

#[test]
#[ignore = "needs a computer without speakers"]
fn without_speakers_there_is_no_volume() {
    let (sender, reports) = channel();
    let volume = Volume::start(move |level| sender.send(level).unwrap()).unwrap();
    assert_eq!(reports.recv_timeout(MOMENT), Ok(None));
    volume.set(0.5);
    volume.set(f32::NAN);
    volume.toggle_mute();
    let before = processor_time();
    sleep(MOMENT);
    let used = processor_time() - before;
    println!("volume: {used:?} of processor time in {MOMENT:?}");
    assert!(used < Duration::from_millis(50));
    // It still waits for speakers.
    assert_eq!(reports.try_recv(), Err(TryRecvError::Empty));
    drop(volume);
    let end = wait_for_end(&reports);
    println!("volume: ended after {end:?}");
    assert!(end < Duration::from_millis(500));
}

#[test]
#[ignore = "needs a computer without speakers"]
fn without_speakers_there_are_no_tones() {
    let (sender, reports) = channel();
    let listener = Listener::start(move |bands| sender.send(bands).unwrap()).unwrap();
    sleep(Duration::from_secs(1));
    let before = processor_time();
    sleep(MOMENT);
    let used = processor_time() - before;
    println!("spectrum: {used:?} of processor time in {MOMENT:?}");
    assert!(used < Duration::from_millis(50));
    assert_eq!(reports.try_recv(), Err(TryRecvError::Empty));
    drop(listener);
    let end = wait_for_end(&reports);
    println!("spectrum: ended after {end:?}");
    assert!(end < Duration::from_millis(500));
}

#[test]
#[ignore = "needs a computer without speakers"]
fn many_short_lives_leave_nothing_behind() {
    let started = Instant::now();
    for _ in 0..50 {
        drop(Volume::start(|_| ()).unwrap());
        drop(Listener::start(|_| ()).unwrap());
    }
    println!("100 short lives: {:?}", started.elapsed());
    assert!(started.elapsed() < MOMENT);
}

#[test]
#[ignore = "needs the internet"]
fn a_page_arrives() {
    let started = Instant::now();
    let page = web::get("api.github.com", "/zen").unwrap();
    println!("{} bytes in {:?}", page.len(), started.elapsed());
    assert!((1..1000).contains(&page.len()));
    assert!(String::from_utf8(page).is_ok());
}

#[test]
#[ignore = "needs the internet"]
fn missing_and_oversized_pages_are_errors() {
    let host = "raw.githubusercontent.com";
    let missing = web::get(host, "/rust-lang/rust/1.90.0/no-such-file");
    assert_eq!(missing.unwrap_err().kind(), ErrorKind::NotFound);
    // More than 10 MB of plain text, of which only the first megabyte is read.
    let started = Instant::now();
    let path =
        "/torvalds/linux/v6.1/drivers/gpu/drm/amd/include/asic_reg/nbio/nbio_7_2_0_sh_mask.h";
    let large = web::get(host, path);
    assert_eq!(large.unwrap_err().kind(), ErrorKind::FileTooLarge);
    println!("refused a large page after {:?}", started.elapsed());
}

#[test]
#[ignore = "needs the internet"]
fn other_answers_than_a_page_are_errors() {
    // Leads to another address.
    let moved = web::get("github.com", "/rust-lang/rust/raw/1.90.0/README.md");
    let moved = moved.unwrap_err();
    println!("moved: {moved}");
    assert_eq!(moved.to_string(), "status 302");
    for (host, path) in [("api.github.com", "zen"), ("api.github.com/zen", "/")] {
        let refused = web::get(host, path);
        assert_eq!(refused.unwrap_err().kind(), ErrorKind::InvalidInput);
    }
}

#[test]
#[ignore = "needs the internet"]
fn wrong_hosts_are_errors() {
    let started = Instant::now();
    let unknown = web::get("no-such-host.invalid", "/").unwrap_err();
    println!("unknown host: {unknown} after {:?}", started.elapsed());
    assert_eq!(unknown.kind(), ErrorKind::Other);
    // The certificate is for the name, not for the number.
    let mut addresses = ("github.com", 443).to_socket_addrs().unwrap();
    let address = addresses.find(|address| address.is_ipv4()).unwrap();
    let pretender = web::get(&address.ip().to_string(), "/").unwrap_err();
    println!("wrong certificate: {pretender}");
    assert!(pretender.to_string().contains("12175"), "{pretender}");
}
