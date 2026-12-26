//! Opens and lists folders in ways that nobody can redirect.
#![allow(unsafe_code)]

use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::ffi::OsStrExt;
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use windows::Wdk::Foundation::OBJECT_ATTRIBUTES;
use windows::Wdk::Storage::FileSystem::{
    FILE_DIRECTORY_FILE, FILE_OPEN, FILE_OPEN_BY_FILE_ID, FILE_OPEN_REPARSE_POINT,
    FILE_SYNCHRONOUS_IO_NONALERT, NTCREATEFILE_CREATE_OPTIONS, NtCreateFile,
};
use windows::Win32::Foundation::{
    ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, HANDLE, OBJ_DONT_REPARSE, UNICODE_STRING,
    WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_LIST_DIRECTORY, FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ,
    FILE_SHARE_WRITE, FileFullDirectoryInfo, FileIdBothDirectoryInfo, GetFileInformationByHandle,
    GetFileInformationByHandleEx, GetVolumeInformationByHandleW, SYNCHRONIZE,
};
use windows::Win32::System::IO::IO_STATUS_BLOCK;
use windows::core::PWSTR;
use winfinite_index::walk::{Folders, Listed, MadeUpIds};
use winfinite_index::{FileId, Lookup};
use winfinite_ntfs::listing::{Layout, entries};
use winfinite_ntfs::tracker::VolumeError;
use winfinite_ntfs::{ROOT, file_id};

const BUFFER: usize = 64 * 1024;

/// Opens a drive as the service. Other users could make their own drive letters lead elsewhere.
pub fn open_root(root: &str) -> io::Result<File> {
    OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(root)
}

pub fn serial_number(file: &File) -> io::Result<u32> {
    let mut serial = 0;
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: the handle is open and the output is writable.
    unsafe {
        GetVolumeInformationByHandleW(handle, None, Some(&raw mut serial), None, None, None)
    }?;
    Ok(serial)
}

/// For example `NTFS`.
fn file_system(file: &File) -> io::Result<String> {
    let mut name = [0; 32];
    let handle = HANDLE(file.as_raw_handle());
    // SAFETY: the handle is open and the output is writable.
    unsafe { GetVolumeInformationByHandleW(handle, None, None, None, None, Some(&mut name)) }?;
    let len = name.iter().position(|&unit| unit == 0);
    Ok(String::from_utf16_lossy(&name[..len.unwrap_or(name.len())]))
}

/// Opens a folder by id, wherever it is now.
pub fn open_by_id(root: &File, id: FileId) -> io::Result<OwnedHandle> {
    let reference = u64::from(id.record) | u64::from(id.sequence) << 48;
    let mut name: Vec<u16> = (0..4)
        .map(|part| (reference >> (16 * part)) as u16)
        .collect();
    open(root, &mut name, FILE_OPEN_BY_FILE_ID)
}

/// Opens a folder by its path from the root, which is empty for the root itself. Fails if there is
/// a link on the way.
pub fn open_by_path(root: &File, below: &Path) -> io::Result<OwnedHandle> {
    let mut name: Vec<u16> = below.as_os_str().encode_wide().collect();
    open(root, &mut name, NTCREATEFILE_CREATE_OPTIONS::default())
}

/// Opens as whoever this thread acts for, with the rights that listing needs. A link is opened
/// itself and not what it leads to.
fn open(
    root: &File,
    name: &mut [u16],
    how: NTCREATEFILE_CREATE_OPTIONS,
) -> io::Result<OwnedHandle> {
    let bytes = u16::try_from(size_of_val(name)).map_err(|_| io::ErrorKind::InvalidFilename)?;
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
    unsafe {
        NtCreateFile(
            &raw mut handle,
            FILE_LIST_DIRECTORY | FILE_READ_ATTRIBUTES | SYNCHRONIZE,
            &raw const object,
            &raw mut status,
            None,
            FILE_FLAGS_AND_ATTRIBUTES::default(),
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            FILE_OPEN,
            FILE_DIRECTORY_FILE | FILE_OPEN_REPARSE_POINT | FILE_SYNCHRONOUS_IO_NONALERT | how,
            None::<*const c_void>,
            0,
        )
    }
    .ok()?;
    // SAFETY: the call succeeded, so the handle is open and nobody else owns it.
    Ok(unsafe { OwnedHandle::from_raw_handle(handle.0) })
}

/// The id that NTFS gave to an open file.
pub fn id_of(file: &impl AsRawHandle) -> io::Result<FileId> {
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open and the output is writable.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &raw mut info) }?;
    let reference = u64::from(info.nFileIndexHigh) << 32 | u64::from(info.nFileIndexLow);
    file_id(reference).ok_or_else(|| io::ErrorKind::InvalidData.into())
}

/// The folders of one drive, for the walk. Goes by id on NTFS, so that swapping a folder for a link
/// or for the folder of someone else changes nothing.
pub struct DriveFolders {
    root: File,
    path: PathBuf,
    made_up: Option<MadeUpIds>,
}

impl DriveFolders {
    /// Going by path is only safe on file systems without permissions, where nothing is private.
    /// Others, such as ReFS, need ids that don't fit here.
    pub fn open(path: &str) -> Result<(Lookup, DriveFolders), VolumeError> {
        let root = open_root(path)?;
        let has_ids = match file_system(&root)?.as_str() {
            "NTFS" => true,
            "FAT" | "FAT32" | "exFAT" => false,
            other => return Err(VolumeError::FileSystem(other.to_owned())),
        };
        Ok(DriveFolders::new(root, path, has_ids)?)
    }

    pub(super) fn new(root: File, path: &str, has_ids: bool) -> io::Result<(Lookup, DriveFolders)> {
        let lookup = Lookup::Path {
            serial: serial_number(&root)?,
            has_ids,
        };
        let folders = DriveFolders {
            root,
            path: PathBuf::from(path),
            made_up: (!has_ids).then(MadeUpIds::default),
        };
        Ok((lookup, folders))
    }
}

impl Folders for DriveFolders {
    fn root(&self) -> FileId {
        match self.made_up {
            Some(_) => MadeUpIds::ROOT,
            None => ROOT,
        }
    }

    fn list(&self, folder: FileId, path: &Path) -> io::Result<Vec<Listed>> {
        let (folder, layout) = match self.made_up {
            Some(_) => {
                let below = path.strip_prefix(&self.path).map_err(io::Error::other)?;
                (open_by_path(&self.root, below)?, Layout::WithoutIds)
            }
            None => (open_by_id(&self.root, folder)?, Layout::WithIds),
        };
        let mut buffer = vec![0u64; BUFFER / size_of::<u64>()];
        let mut listed = Vec::new();
        while read_entries(&folder, layout, &mut buffer)? {
            let bytes = bytemuck::cast_slice(&buffer);
            listed.extend(entries(bytes, layout).filter_map(|entry| {
                Some(Listed {
                    id: match &self.made_up {
                        Some(ids) => ids.next(),
                        None => entry.id?,
                    },
                    name: entry.name,
                    is_dir: entry.is_dir,
                    metadata: Some(entry.metadata),
                })
            }));
        }
        Ok(listed)
    }
}

/// False when there are no more.
fn read_entries(folder: &OwnedHandle, layout: Layout, buffer: &mut [u64]) -> io::Result<bool> {
    let class = match layout {
        Layout::WithIds => FileIdBothDirectoryInfo,
        Layout::WithoutIds => FileFullDirectoryInfo,
    };
    // SAFETY: the handle is open for listing, and the buffer is writable, aligned for both kinds of
    // entries and as long as stated.
    let result = unsafe {
        GetFileInformationByHandleEx(
            HANDLE(folder.as_raw_handle()),
            class,
            buffer.as_mut_ptr().cast(),
            size_of_val(buffer) as u32,
        )
    };
    match result {
        Ok(()) => Ok(true),
        // The second one is for a drive without any files.
        Err(e) => match WIN32_ERROR::from_error(&e) {
            Some(ERROR_NO_MORE_FILES | ERROR_FILE_NOT_FOUND) => Ok(false),
            _ => Err(e.into()),
        },
    }
}
