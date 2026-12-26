//! File names are stored as WTF-8 so that unpaired UTF-16 surrogates survive a round trip.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[error("invalid WTF-8 at byte {0}")]
pub struct Wtf8Error(pub usize);

pub fn encode_wide(units: &[u16], out: &mut Vec<u8>) {
    let mut buf = [0u8; 4];
    for decoded in char::decode_utf16(units.iter().copied()) {
        match decoded {
            Ok(c) => out.extend_from_slice(c.encode_utf8(&mut buf).as_bytes()),
            Err(e) => {
                let unit = e.unpaired_surrogate();
                out.extend_from_slice(&[
                    0xE0 | (unit >> 12) as u8,
                    0x80 | ((unit >> 6) & 0x3F) as u8,
                    0x80 | (unit & 0x3F) as u8,
                ]);
            }
        }
    }
}

pub fn decode_wide(bytes: &[u8]) -> Result<Vec<u16>, Wtf8Error> {
    let mut out = Vec::with_capacity(bytes.len());
    let mut pos = 0;
    while pos < bytes.len() {
        let rest = &bytes[pos..];
        let valid = match std::str::from_utf8(rest) {
            Ok(s) => s,
            Err(e) => std::str::from_utf8(&rest[..e.valid_up_to()]).unwrap_or_default(),
        };
        out.extend(valid.encode_utf16());
        pos += valid.len();
        if pos < bytes.len() {
            out.push(surrogate_at(&bytes[pos..]).ok_or(Wtf8Error(pos))?);
            pos += 3;
        }
    }
    Ok(out)
}

pub fn is_valid(bytes: &[u8]) -> bool {
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(_) => return true,
            Err(e) => {
                rest = &rest[e.valid_up_to()..];
                if surrogate_at(rest).is_none() {
                    return false;
                }
                rest = &rest[3..];
            }
        }
    }
}

fn surrogate_at(bytes: &[u8]) -> Option<u16> {
    match bytes {
        [0xED, b @ 0xA0..=0xBF, c @ 0x80..=0xBF, ..] => {
            Some(0xD000 | (u16::from(b & 0x3F) << 6) | u16::from(c & 0x3F))
        }
        _ => None,
    }
}

#[cfg(windows)]
pub fn to_os_string(bytes: &[u8]) -> Result<OsString, Wtf8Error> {
    use std::os::windows::ffi::OsStringExt;
    decode_wide(bytes).map(|units| OsString::from_wide(&units))
}

#[cfg(unix)]
pub fn to_os_string(bytes: &[u8]) -> Result<OsString, Wtf8Error> {
    use std::os::unix::ffi::OsStringExt;
    Ok(OsString::from_vec(bytes.to_vec()))
}

pub fn to_path(bytes: &[u8]) -> Result<PathBuf, Wtf8Error> {
    to_os_string(bytes).map(PathBuf::from)
}

#[cfg(windows)]
pub fn from_path(path: &Path) -> Vec<u8> {
    use std::os::windows::ffi::OsStrExt;
    let units: Vec<u16> = path.as_os_str().encode_wide().collect();
    let mut out = Vec::with_capacity(units.len());
    encode_wide(&units, &mut out);
    out
}

#[cfg(unix)]
pub fn from_path(path: &Path) -> Vec<u8> {
    use std::os::unix::ffi::OsStrExt;
    path.as_os_str().as_bytes().to_vec()
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn unpaired_surrogates_survive() {
        let units = [0x0041, 0xD800, 0x0042, 0xDFFF];
        let mut bytes = Vec::new();
        encode_wide(&units, &mut bytes);
        assert!(std::str::from_utf8(&bytes).is_err());
        assert!(is_valid(&bytes));
        assert_eq!(decode_wide(&bytes), Ok(units.to_vec()));
    }

    #[test]
    fn rejects_other_invalid_bytes() {
        assert_eq!(decode_wide(b"ab\xFF"), Err(Wtf8Error(2)));
        assert_eq!(decode_wide(b"\xED\xA0"), Err(Wtf8Error(0)));
        assert!(!is_valid(b"ab\xFF"));
    }

    proptest! {
        #[test]
        fn any_utf16_round_trips(units in proptest::collection::vec(any::<u16>(), 0..64)) {
            let mut bytes = Vec::new();
            encode_wide(&units, &mut bytes);
            prop_assert!(is_valid(&bytes));
            prop_assert_eq!(decode_wide(&bytes).unwrap(), units);
        }

        #[test]
        fn arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..64)) {
            prop_assert_eq!(is_valid(&bytes), decode_wide(&bytes).is_ok());
        }
    }
}
