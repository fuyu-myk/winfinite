#![allow(unsafe_code)]

use std::collections::HashMap;
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use windows::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows::Wdk::Storage::FileSystem::{
    FILE_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_BY_FILE_ID, FILE_OPEN_REPARSE_POINT, NtCreateFile,
};
use windows::Win32::Foundation::{HANDLE, OBJ_DONT_REPARSE, UNICODE_STRING};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAGS_AND_ATTRIBUTES, FILE_LIST_DIRECTORY,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GetVolumeInformationByHandleW,
};
use windows::Win32::System::IO::IO_STATUS_BLOCK;
use windows::core::PWSTR;
use winfinite_index::{FileId, FolderRef, Lookup, Visibility};
use winfinite_ipc::pipe::Pipe;

const REMEMBER_FOR: Duration = Duration::from_secs(20);
const MAX_REMEMBERED: usize = 8192;

#[derive(PartialEq, Eq, Hash)]
enum Folder {
    Id(String, FileId),
    Path(u64, PathBuf),
}

struct Verdict {
    allowed: bool,
    expires: Instant,
}

/// What one client has been found to be allowed to list.
#[derive(Default)]
pub struct Verdicts(HashMap<Folder, Verdict>);

/// Shows a client only what it could find by browsing from the drive's root. Lives for one search.
pub struct ClientView<'a> {
    client: &'a Pipe,
    verdicts: &'a mut Verdicts,
    roots: HashMap<String, Option<File>>,
}

impl<'a> ClientView<'a> {
    pub fn new(client: &'a Pipe, verdicts: &'a mut Verdicts) -> ClientView<'a> {
        ClientView {
            client,
            verdicts,
            roots: HashMap::new(),
        }
    }
}

impl Visibility for ClientView<'_> {
    fn may_list(&mut self, folder: &FolderRef<'_>) -> bool {
        let key = match folder.lookup {
            Lookup::Id => Folder::Id(folder.volume.to_owned(), folder.id),
            Lookup::Path { serial } => Folder::Path(serial, folder.path.to_owned()),
        };
        let now = Instant::now();
        let Verdicts(known) = &mut *self.verdicts;
        if let Some(verdict) = known.get(&key).filter(|verdict| verdict.expires > now) {
            return verdict.allowed;
        }
        let root = self
            .roots
            .entry(folder.volume.to_owned())
            .or_insert_with(|| open_root(folder.volume, folder.lookup).ok());
        let allowed = match (root, self.client.impersonate()) {
            (Some(root), Ok(_client)) => can_list(root, folder),
            _ => false,
        };
        if known.len() >= MAX_REMEMBERED {
            known.clear();
        }
        let expires = now + REMEMBER_FOR;
        known.insert(key, Verdict { allowed, expires });
        allowed
    }
}

/// Opens a drive as the service. The client could make its own drive letters lead elsewhere.
fn open_root(root: &str, lookup: Lookup) -> io::Result<File> {
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(root)?;
    if let Lookup::Path { serial } = lookup
        && serial_number(&file)? != serial
    {
        return Err(io::Error::other("another drive is plugged in"));
    }
    Ok(file)
}

fn serial_number(file: &File) -> io::Result<u64> {
    let mut serial = 0;
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: the handle is open and the output is writable.
    unsafe {
        GetVolumeInformationByHandleW(handle, None, Some(&raw mut serial), None, None, None)
    }?;
    Ok(u64::from(serial))
}

/// Lets Windows decide by opening the folder as the user of this thread. Follows no links.
fn can_list(root: &File, folder: &FolderRef<'_>) -> bool {
    let (mut name, by_id) = match folder.lookup {
        Lookup::Id => (id_name(folder.id), FILE_OPEN_BY_FILE_ID),
        Lookup::Path { .. } => match path_name(folder.volume, folder.path) {
            Some(name) => (name, Default::default()),
            None => return false,
        },
    };
    let Ok(bytes) = u16::try_from(size_of_val(name.as_slice())) else {
        return false;
    };
    let name = UNICODE_STRING {
        Length: bytes,
        MaximumLength: bytes,
        Buffer: PWSTR(name.as_mut_ptr()),
    };
    let object = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: HANDLE(root.as_raw_handle()),
        ObjectName: &raw const name,
        Attributes: OBJ_DONT_REPARSE,
        ..Default::default()
    };
    let mut handle = HANDLE::default();
    let mut status = IO_STATUS_BLOCK::default();
    // SAFETY: `object` and what it points to live until the call returns.
    let opened = unsafe {
        NtCreateFile(
            &raw mut handle,
            FILE_LIST_DIRECTORY,
            &raw const object,
            &raw mut status,
            None,
            FILE_FLAGS_AND_ATTRIBUTES::default(),
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_OPEN,
            FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT | by_id,
            None::<*const c_void>,
            0,
        )
    };
    if opened.is_err() {
        return false;
    }
    // SAFETY: the call succeeded, so the handle is open and nobody else owns it.
    drop(unsafe { OwnedHandle::from_raw_handle(handle.0) });
    true
}

/// The eight bytes that NTFS uses to refer to a file.
fn id_name(id: FileId) -> Vec<u16> {
    let reference = u64::from(id.record) | u64::from(id.sequence) << 48;
    (0..4)
        .map(|part| (reference >> (16 * part)) as u16)
        .collect()
}

/// The path from the drive's root, which is empty for the root itself.
fn path_name(volume: &str, path: &Path) -> Option<Vec<u16>> {
    let below = path.strip_prefix(volume).ok()?;
    Some(below.as_os_str().encode_wide().collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::process::Command;
    use windows::Win32::Storage::FileSystem::{
        BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle,
    };

    const NO_ID: FileId = FileId {
        record: 0,
        sequence: 0,
    };

    fn id_of(folder: &Path) -> FileId {
        let file = OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES.0)
            .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
            .open(folder)
            .unwrap();
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: the handle is open and the output is writable.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &raw mut info) }.unwrap();
        FileId {
            record: info.nFileIndexLow,
            sequence: (info.nFileIndexHigh >> 16) as u16,
        }
    }

    fn may_list(volume: &str, lookup: Lookup, id: FileId, path: &Path) -> bool {
        let root = open_root(volume, lookup).unwrap();
        let folder = FolderRef {
            volume,
            lookup,
            id,
            path,
        };
        can_list(&root, &folder)
    }

    #[test]
    fn folders_are_found_by_id() {
        let folder = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(folder.path()).unwrap();
        let path = PathBuf::from(path.to_str().unwrap().trim_start_matches(r"\\?\"));
        let volume = &path.to_str().unwrap()[..3];
        let id = id_of(&path);
        let may_list = |id| may_list(volume, Lookup::Id, id, Path::new("ignored"));
        assert!(may_list(id));
        assert!(may_list(id_of(Path::new(volume))));
        let reused = FileId {
            sequence: id.sequence.wrapping_add(1),
            ..id
        };
        assert!(!may_list(reused));
        fs::write(path.join("file"), b"x").unwrap();
        assert!(!may_list(id_of(&path.join("file"))));
    }

    #[test]
    fn paths_are_followed_without_links() {
        let folder = tempfile::tempdir().unwrap();
        let path = fs::canonicalize(folder.path()).unwrap();
        let volume = path.to_str().unwrap().trim_start_matches(r"\\?\");
        let volume = &format!(r"{volume}\");
        fs::create_dir_all(path.join(r"real\below")).unwrap();
        let link = Command::new("cmd")
            .args(["/c", "mklink", "/J", "link", "real"])
            .current_dir(folder.path())
            .status()
            .unwrap();
        assert!(link.success());
        let serial = serial_number(&open_root(volume, Lookup::Id).unwrap()).unwrap();
        let lookup = Lookup::Path { serial };
        let may_list = |below: &str| {
            let path = PathBuf::from(format!("{volume}{below}"));
            may_list(volume, lookup, NO_ID, &path)
        };
        assert!(may_list(""));
        assert!(may_list("real"));
        assert!(may_list(r"real\below"));
        assert!(!may_list(r"link\below"));
        assert!(!may_list("missing"));
        let other = Lookup::Path { serial: serial + 1 };
        assert!(open_root(volume, other).is_err());
    }
}
