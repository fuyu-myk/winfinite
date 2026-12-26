//! Tries to see private names by pointing `C:` somewhere else, which every user may do for their
//! own session. Run it as an ordinary user against the installed service.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::fs;
use std::time::{Duration, Instant};
use windows::Win32::Storage::FileSystem::{
    DDD_EXACT_MATCH_ON_REMOVE, DDD_NO_BROADCAST_SYSTEM, DDD_RAW_TARGET_PATH, DDD_REMOVE_DEFINITION,
    DefineDosDeviceW,
};
use windows::core::w;
use winfinite_core::{
    CancelToken, KnownFolder, ParseContext, SearchBackend, SearchRequest, Sort, parse,
};
use winfinite_ipc::ServiceBackend;

fn names(backend: &ServiceBackend, text: &str) -> Vec<String> {
    let context = ParseContext {
        now: &jiff::Zoned::now(),
        folders: &|_: KnownFolder| None,
        fold_kana: false,
    };
    let request = SearchRequest {
        generation: 1,
        query: parse(text, &context).query,
        sort: Sort::default(),
        limit: 50,
    };
    let give_up = Instant::now() + Duration::from_secs(60);
    loop {
        match backend.search(&request, &CancelToken::new()) {
            Ok(response) => {
                let paths = response.hits.iter().map(|hit| hit.path.display());
                return paths.map(|path| path.to_string()).collect();
            }
            Err(e) if Instant::now() > give_up => panic!("{e}"),
            Err(_) => std::thread::sleep(Duration::from_millis(200)),
        }
    }
}

#[test]
#[ignore = "needs the installed service and files made by service.ps1"]
fn a_private_drive_letter_reveals_nothing() {
    let backend = ServiceBackend::new();
    assert_ne!(names(&backend, "wfpublic"), [""; 0]);
    assert_eq!(names(&backend, "wfsecret"), [""; 0]);

    let fake = r"C:\wf-shared\fake";
    fs::create_dir_all(format!(r"{fake}\wf-private\open to all")).unwrap();
    let target = w!(r"\GLOBAL??\C:\wf-shared\fake");
    let flags = DDD_RAW_TARGET_PATH | DDD_NO_BROADCAST_SYSTEM;
    // Permissions that were checked a moment ago are remembered for up to 20 seconds.
    std::thread::sleep(Duration::from_secs(21));
    // SAFETY: both strings are constants.
    unsafe { DefineDosDeviceW(flags, w!("C:"), target) }.unwrap();
    let is_redirected = fs::exists(r"C:\wf-private\open to all").unwrap();
    let seen = names(&backend, "wfsecret");
    let flags = flags | DDD_REMOVE_DEFINITION | DDD_EXACT_MATCH_ON_REMOVE;
    // SAFETY: as above.
    unsafe { DefineDosDeviceW(flags, w!("C:"), target) }.unwrap();
    assert!(is_redirected, "the attack wasn't set up");
    assert_eq!(seen, [""; 0]);
    println!("nothing was revealed");
}
