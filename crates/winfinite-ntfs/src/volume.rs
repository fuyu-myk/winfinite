#![allow(unsafe_code)]

use crate::bytes::Bytes;
use crate::changes::FileLookup;
use crate::is_user_file;
use crate::mft::{Mft, ReadAt};
use crate::record::{self, MftRecord};
use crate::tracker::{Journal, NtfsVolume, VolumeError};
use crate::usn::{UsnRecord, parse_buffer};
use std::ffi::c_void;
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::fs::{FileExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::sync::Arc;
use windows::Win32::Foundation::{
    ERROR_HANDLE_EOF, ERROR_INVALID_PARAMETER, ERROR_JOURNAL_DELETE_IN_PROGRESS,
    ERROR_JOURNAL_ENTRY_DELETED, ERROR_JOURNAL_NOT_ACTIVE, HANDLE, WIN32_ERROR,
};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, GetVolumeInformationW};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Ioctl::{
    FSCTL_ENUM_USN_DATA, FSCTL_GET_NTFS_FILE_RECORD, FSCTL_GET_NTFS_VOLUME_DATA,
    FSCTL_QUERY_USN_JOURNAL, FSCTL_READ_USN_JOURNAL,
};
use windows::Win32::System::WindowsProgramming::DRIVE_FIXED;
use windows::core::HSTRING;
use winfinite_core::CancelToken;
use winfinite_index::Change;

const GENERIC_READ: u32 = 0x8000_0000;
const SHARE_ALL: u32 = 0x7;
const BUFFER_BYTES: usize = 1024 * 1024;
const CHANGES_PER_BATCH: usize = 16 * 1024;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drive {
    /// For example `C:\`.
    pub root: String,
    pub is_fixed: bool,
    /// For example `NTFS`. `None` for a locked or empty drive.
    pub file_system: Option<String>,
}

pub fn drives() -> Vec<Drive> {
    // SAFETY: takes no arguments.
    let mask = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|bit| mask & (1 << bit) != 0)
        .map(|bit| {
            let root = format!("{}:\\", char::from(b'A' + bit));
            let path = HSTRING::from(&root);
            // SAFETY: `path` is a null-terminated string that outlives the call.
            let kind = unsafe { GetDriveTypeW(&path) };
            Drive {
                is_fixed: kind == DRIVE_FIXED,
                file_system: file_system(&path),
                root,
            }
        })
        .collect()
}

fn file_system(root: &HSTRING) -> Option<String> {
    let mut name = [0u16; 32];
    // SAFETY: `root` is null-terminated and the buffer length is passed with the slice.
    unsafe { GetVolumeInformationW(root, None, None, None, None, Some(&mut name)) }.ok()?;
    let len = name.iter().position(|&unit| unit == 0)?;
    Some(String::from_utf16_lossy(&name[..len]))
}

/// A volume opened for reading only.
struct Device(File);

impl Device {
    /// Sends a read-only control code. Returns the number of bytes written to `output`.
    fn control(&self, code: u32, input: &[u8], output: &mut [u8]) -> io::Result<usize> {
        let mut returned = 0u32;
        // SAFETY: both buffers are valid for the lengths given, the handle is open and
        // synchronous, and every code used here only reads from the volume.
        unsafe {
            DeviceIoControl(
                HANDLE(self.0.as_raw_handle()),
                code,
                Some(input.as_ptr().cast::<c_void>()),
                input.len() as u32,
                Some(output.as_mut_ptr().cast::<c_void>()),
                output.len() as u32,
                Some(&raw mut returned),
                None,
            )
        }
        .map_err(to_io_error)?;
        Ok(returned as usize)
    }
}

impl ReadAt for Device {
    fn read_exact_at(&self, buffer: &mut [u8], offset: u64) -> io::Result<()> {
        let mut done = 0;
        while done < buffer.len() {
            match self
                .0
                .seek_read(&mut buffer[done..], offset + done as u64)?
            {
                0 => return Err(io::ErrorKind::UnexpectedEof.into()),
                read => done += read,
            }
        }
        Ok(())
    }
}

/// An NTFS volume. Opening one needs administrator rights.
pub struct Volume {
    device: Arc<Device>,
    mft: Mft<Arc<Device>>,
    serial: u64,
    record_bytes: usize,
}

impl Volume {
    /// `root` is a drive root such as `C:\`.
    pub fn open(root: &str) -> Result<Volume, VolumeError> {
        let path = format!(r"\\.\{}", root.trim_end_matches('\\'));
        let file = OpenOptions::new()
            .access_mode(GENERIC_READ)
            .share_mode(SHARE_ALL)
            .open(path)?;
        let device = Arc::new(Device(file));
        let mut data = [0; 128];
        let len = device.control(FSCTL_GET_NTFS_VOLUME_DATA, &[], &mut data)?;
        let data = &data[..len];
        let (serial, record_bytes) = data
            .u64_at(0)
            .zip(data.u32_at(48))
            .ok_or_else(short_reply)?;
        Ok(Volume {
            mft: Mft::open(Arc::clone(&device))?,
            device,
            serial,
            record_bytes: record_bytes as usize,
        })
    }

    pub fn mft(&self) -> &Mft<impl ReadAt + use<>> {
        &self.mft
    }

    /// Reads one record through the file system, which includes changes not yet on disk.
    fn current_record(&self, number: u32) -> Option<MftRecord> {
        const HEADER: usize = 12;
        let mut output = vec![0; HEADER + self.record_bytes];
        let input = u64::from(number).to_le_bytes();
        let len = self
            .device
            .control(FSCTL_GET_NTFS_FILE_RECORD, &input, &mut output)
            .ok()?;
        let output = &output[..len];
        // Windows answers with the closest lower record when the requested one is unused.
        if output.u64_at(0)? & 0xFFFF_FFFF_FFFF != u64::from(number) {
            return None;
        }
        let record_len = (output.u32_at(8)? as usize).min(output.len() - HEADER);
        record::parse(number, output.slice_at(HEADER, record_len)?)
    }
}

impl FileLookup for Volume {
    fn look_up(&self, number: u32) -> Option<MftRecord> {
        let record = self.current_record(number)?;
        self.mft
            .complete(record, |part| self.current_record(part))
            .ok()
    }
}

impl NtfsVolume for Volume {
    fn serial(&self) -> u64 {
        self.serial
    }

    fn journal(&self) -> Result<Journal, VolumeError> {
        let mut data = [0; 80];
        let len = self
            .device
            .control(FSCTL_QUERY_USN_JOURNAL, &[], &mut data)
            .map_err(journal_error)?;
        let data = &data[..len];
        let field = |offset| data.u64_at(offset).ok_or_else(short_reply);
        Ok(Journal {
            id: field(0)?,
            first_usn: field(8)? as i64,
            next_usn: field(16)? as i64,
        })
    }

    fn enumerate(
        &self,
        end_usn: i64,
        visit: &mut dyn FnMut(UsnRecord) -> Result<(), VolumeError>,
    ) -> Result<(), VolumeError> {
        let mut buffer = vec![0; BUFFER_BYTES];
        let mut next = 0u64;
        loop {
            let input = [next, 0, end_usn as u64];
            let len = match self
                .device
                .control(FSCTL_ENUM_USN_DATA, &to_bytes(&input), &mut buffer)
            {
                Ok(len) => len,
                Err(e) if is(&e, ERROR_HANDLE_EOF) => return Ok(()),
                Err(e) => return Err(journal_error(e)),
            };
            let (following, records) = parse_buffer(&buffer[..len]).ok_or_else(short_reply)?;
            if following <= next {
                return Ok(());
            }
            next = following;
            for record in records {
                visit(record)?;
            }
        }
    }

    fn read_journal(&self, id: u64, from: i64) -> Result<(i64, Vec<UsnRecord>), VolumeError> {
        let mut buffer = vec![0; BUFFER_BYTES];
        let all_reasons = u64::from(u32::MAX);
        let input = [from as u64, all_reasons, 0, 0, id];
        let len = self
            .device
            .control(FSCTL_READ_USN_JOURNAL, &to_bytes(&input), &mut buffer)
            .map_err(journal_error)?;
        let (next, records) = parse_buffer(&buffer[..len]).ok_or_else(short_reply)?;
        Ok((next as i64, records.collect()))
    }

    fn read_metadata(
        &self,
        cancel: &CancelToken,
        visit: &mut dyn FnMut(Vec<Change>) -> Result<(), VolumeError>,
    ) -> Result<(), VolumeError> {
        let mut batch = Vec::with_capacity(CHANGES_PER_BATCH);
        let mut result = Ok(());
        // Reopened because the table may have grown since the volume was opened.
        Mft::open(&*self.device)?.for_each_file(cancel, |record| {
            let parent = record.name.as_ref().map_or(record.id, |name| name.parent);
            if result.is_err() || !is_user_file(record.id, parent) {
                return;
            }
            if let Some(metadata) = record.metadata() {
                batch.push(Change::SetMetadata(record.id, metadata));
            }
            if batch.len() == CHANGES_PER_BATCH {
                result = visit(std::mem::take(&mut batch));
            }
        })?;
        result?;
        visit(batch)
    }
}

fn to_bytes(values: &[u64]) -> Vec<u8> {
    values
        .iter()
        .flat_map(|value| value.to_le_bytes())
        .collect()
}

/// Keeps the plain Win32 code, which `io::Error` would otherwise hold as an HRESULT.
fn to_io_error(error: windows::core::Error) -> io::Error {
    match WIN32_ERROR::from_error(&error) {
        Some(code) => io::Error::from_raw_os_error(code.0 as i32),
        None => error.into(),
    }
}

fn is(error: &io::Error, code: WIN32_ERROR) -> bool {
    error.raw_os_error() == Some(code.0 as i32)
}

fn journal_error(error: io::Error) -> VolumeError {
    let any = |codes: &[WIN32_ERROR]| codes.iter().any(|&code| is(&error, code));
    if any(&[ERROR_JOURNAL_NOT_ACTIVE, ERROR_JOURNAL_DELETE_IN_PROGRESS]) {
        VolumeError::NoJournal
    } else if any(&[ERROR_JOURNAL_ENTRY_DELETED, ERROR_INVALID_PARAMETER]) {
        VolumeError::JournalGap
    } else {
        VolumeError::Io(error)
    }
}

fn short_reply() -> VolumeError {
    VolumeError::Io(io::Error::new(
        io::ErrorKind::InvalidData,
        "the file system sent an incomplete reply",
    ))
}
