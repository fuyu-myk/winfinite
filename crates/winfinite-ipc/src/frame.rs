//! Messages are a little-endian `u32` length, a `u16` protocol version and a postcard body.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::{self, Read, Write};

pub const VERSION: u16 = 1;
pub const MAX_REQUEST_BYTES: usize = 64 * 1024;
pub const MAX_REPLY_BYTES: usize = 8 * 1024 * 1024;

const VERSION_BYTES: usize = size_of::<u16>();

#[derive(Debug, thiserror::Error)]
pub enum FrameError {
    #[error(transparent)]
    Io(#[from] io::Error),
    #[error("the connection was closed")]
    Closed,
    #[error("the message is too large")]
    TooLarge,
    #[error("the message is malformed")]
    Malformed,
    #[error("the other side speaks protocol version {0}")]
    WrongVersion(u16),
}

pub fn write<T: Serialize>(
    out: &mut impl Write,
    message: &T,
    max: usize,
) -> Result<(), FrameError> {
    let mut frame = vec![0; size_of::<u32>()];
    frame.extend(VERSION.to_le_bytes());
    let mut frame = postcard::to_extend(message, frame).map_err(|_| FrameError::Malformed)?;
    let len = frame.len() - size_of::<u32>();
    if len > max {
        return Err(FrameError::TooLarge);
    }
    frame[..size_of::<u32>()].copy_from_slice(&(len as u32).to_le_bytes());
    out.write_all(&frame)?;
    Ok(())
}

pub fn read<T: DeserializeOwned>(source: &mut impl Read, max: usize) -> Result<T, FrameError> {
    let mut len = [0; size_of::<u32>()];
    match source.read(&mut len)? {
        0 => return Err(FrameError::Closed),
        read => source.read_exact(&mut len[read..])?,
    }
    let len = u32::from_le_bytes(len) as usize;
    if len > max {
        return Err(FrameError::TooLarge);
    }
    if len < VERSION_BYTES {
        return Err(FrameError::Malformed);
    }
    let mut body = vec![0; len];
    source.read_exact(&mut body)?;
    decode(&body)
}

fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T, FrameError> {
    let (version, message) = body
        .split_first_chunk::<VERSION_BYTES>()
        .ok_or(FrameError::Malformed)?;
    let version = u16::from_le_bytes(*version);
    if version != VERSION {
        return Err(FrameError::WrongVersion(version));
    }
    match postcard::take_from_bytes(message) {
        Ok((message, [])) => Ok(message),
        _ => Err(FrameError::Malformed),
    }
}
