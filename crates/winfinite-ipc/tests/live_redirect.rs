//! Tries to see private names by pointing `C:` somewhere else, which every user may do for their
//! own session. Run it as an ordinary user against the installed service.
#![cfg(windows)]
#![allow(unsafe_code)]

use std::fs;
use std::time::{Duration, Instant};
use windows::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows::Win32::Foundation::{
    CloseHandle, HANDLE, NTSTATUS, OBJ_CASE_INSENSITIVE, UNICODE_STRING,
};
use windows::core::PWSTR;
use winfinite_core::{
    CancelToken, KnownFolder, ParseContext, SearchBackend, SearchRequest, Sort, parse,
};
use winfinite_ipc::ServiceBackend;

#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtCreateSymbolicLinkObject(
        handle: *mut HANDLE,
        access: u32,
        object: *const OBJECT_ATTRIBUTES,
        target: *const UNICODE_STRING,
    ) -> NTSTATUS;
}

fn unicode(text: &mut Vec<u16>) -> UNICODE_STRING {
    let bytes = (text.len() * 2) as u16;
    UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: PWSTR(text.as_mut_ptr()),
    }
}

/// Lasts until the handle is closed, and only for the logon session of this process.
fn redirect(drive: &str, target: &str) -> HANDLE {
    const ALL_ACCESS: u32 = 0x000F_0001;
    let mut link: Vec<u16> = format!(r"\??\{drive}").encode_utf16().collect();
    let mut target: Vec<u16> = target.encode_utf16().collect();
    let link = unicode(&mut link);
    let object = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        ObjectName: &raw const link,
        Attributes: OBJ_CASE_INSENSITIVE,
        ..Default::default()
    };
    let mut handle = HANDLE::default();
    let target = unicode(&mut target);
    // SAFETY: all arguments live until the call returns.
    unsafe {
        NtCreateSymbolicLinkObject(
            &raw mut handle,
            ALL_ACCESS,
            &raw const object,
            &raw const target,
        )
    }
    .ok()
    .unwrap();
    handle
}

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
    // Permissions that were checked a moment ago are remembered for up to 20 seconds.
    std::thread::sleep(Duration::from_secs(21));
    let link = redirect("C:", r"\GLOBAL??\C:\wf-shared\fake");
    let is_redirected = fs::exists(r"C:\wf-private\open to all").unwrap();
    let seen = names(&backend, "wfsecret");
    // SAFETY: opened above and closed once.
    unsafe { CloseHandle(link) }.unwrap();
    assert!(is_redirected, "the attack wasn't set up");
    assert_eq!(seen, [""; 0]);
    println!("nothing was revealed");
}
