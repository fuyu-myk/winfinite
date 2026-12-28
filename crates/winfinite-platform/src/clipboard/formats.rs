//! How Windows lays out what is copied. All of it comes from other programs.
#![cfg_attr(not(windows), allow(dead_code))]

/// In bytes, and longer texts are left out.
pub const MAX_TEXT: usize = 1 << 20;
pub const MAX_FILES: usize = 1000;
pub const MAX_PNG: usize = 20 << 20;
pub const MAX_PIXELS: u64 = 40_000_000;
/// The longest path that Windows allows.
const MAX_PATH: usize = 32_767;

const LIST_HEADER: usize = 20;
const FILE_HEADER: usize = 14;
const PLAIN_HEADER: usize = 40;
const COLOUR_HEADER: usize = 124;
const BI_RGB: u32 = 0;
const BI_BITFIELDS: u32 = 3;
const BI_ALPHABITFIELDS: u32 = 6;
const SRGB: u32 = 0x7352_4742;
const FOR_PICTURES: u32 = 4;
/// Red, green, blue and alpha.
const MASKS: [u32; 4] = [0x00FF_0000, 0x0000_FF00, 0x0000_00FF, 0xFF00_0000];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Size {
    pub width: u32,
    pub height: u32,
}

impl Size {
    fn new(width: u32, height: u32) -> Option<Size> {
        let pixels = u64::from(width) * u64::from(height);
        (1..=MAX_PIXELS)
            .contains(&pixels)
            .then_some(Size { width, height })
    }
}

/// Whether a program asked to keep this out of any history. `may_include` is what it says about
/// that, if it says anything, and the inner value is missing if that can't be read.
pub fn is_private(has_mark: bool, may_include: Option<Option<u32>>) -> bool {
    has_mark || may_include.is_some_and(|value| value.unwrap_or(0) == 0)
}

/// Nothing if the text is too long.
pub fn text(bytes: &[u8]) -> Option<String> {
    let units = || units(bytes).take_while(|unit| *unit != 0);
    if units().take(MAX_TEXT + 1).count() > MAX_TEXT {
        return None;
    }
    let text: String = char::decode_utf16(units())
        .map(|letter| letter.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect();
    (text.len() <= MAX_TEXT).then_some(text)
}

pub fn from_text(text: &str) -> Vec<u8> {
    text.encode_utf16()
        .chain([0])
        .flat_map(u16::to_le_bytes)
        .collect()
}

/// The paths of a `DROPFILES` structure. Only very old programs write other letters than UTF-16.
pub fn files(bytes: &[u8]) -> Option<Vec<Vec<u16>>> {
    let start = number(bytes, 0)? as usize;
    let is_wide = number(bytes, 16)? != 0;
    if start < LIST_HEADER || !is_wide {
        return None;
    }
    let (letters, _) = bytes.get(start..)?.as_chunks::<2>();
    let mut files = Vec::new();
    let mut rest = letters;
    while let Some(end) = rest.iter().position(|unit| *unit == [0, 0]) {
        if end == 0 {
            break;
        }
        if files.len() == MAX_FILES || end > MAX_PATH {
            return None;
        }
        files.push(
            rest[..end]
                .iter()
                .copied()
                .map(u16::from_le_bytes)
                .collect(),
        );
        rest = &rest[end + 1..];
    }
    let has_end = rest.first().is_none_or(|unit| *unit == [0, 0]);
    (has_end && !files.is_empty()).then_some(files)
}

pub fn from_files(files: impl IntoIterator<Item = Vec<u16>>) -> Vec<u8> {
    let mut bytes = Vec::new();
    for value in [LIST_HEADER as u32, 0, 0, 0, 1] {
        bytes.extend(value.to_le_bytes());
    }
    for file in files {
        bytes.extend(file.into_iter().chain([0]).flat_map(u16::to_le_bytes));
    }
    bytes.extend([0, 0]);
    bytes
}

/// The part that belongs to a PNG picture, which can be followed by anything, and its size.
pub fn png(bytes: &[u8]) -> Option<(&[u8], Size)> {
    const SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    const AROUND: usize = 12;
    let big = |at: usize| {
        let bytes = bytes.get(at..at.checked_add(4)?)?;
        Some(u32::from_be_bytes(bytes.try_into().ok()?))
    };
    if !bytes.starts_with(SIGNATURE) || bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    let size = Size::new(big(16)?, big(20)?)?;
    let mut at = SIGNATURE.len();
    loop {
        let end = at.checked_add(AROUND)?.checked_add(big(at)? as usize)?;
        if end > MAX_PNG {
            return None;
        }
        let part = bytes.get(at..end)?;
        if part[4..8] == *b"IEND" {
            return Some((&bytes[..end], size));
        }
        at = end;
    }
}

/// Where everything is in a `CF_DIB` or `CF_DIBV5`.
struct Layout<'a> {
    size: Size,
    /// Negative if the highest row comes first.
    height: i32,
    bits: u32,
    masks: Option<[u32; 4]>,
    palette: &'a [u8],
    pixels: &'a [u8],
}

fn layout(dib: &[u8]) -> Option<Layout<'_>> {
    let header = number(dib, 0)? as usize;
    let height = number(dib, 8)?.cast_signed();
    let width = i32::try_from(number(dib, 4)?).ok()?;
    let size = Size::new(width.cast_unsigned(), height.unsigned_abs())?;
    let bits = number(dib, 12)? >> 16;
    let masks = match (bits, number(dib, 16)?) {
        (1 | 4 | 8 | 16 | 24 | 32, BI_RGB) => 0,
        (16 | 32, BI_BITFIELDS) => 3,
        (16 | 32, BI_ALPHABITFIELDS) if header == PLAIN_HEADER => 4,
        _ => return None,
    };
    let (mut at, known_masks) = match header {
        PLAIN_HEADER => (header + masks * 4, masks),
        52 => (header, 3),
        56 | 108 | COLOUR_HEADER => (header, 4),
        _ => return None,
    };
    let colours = match (bits, number(dib, 32)? as usize) {
        (..=8, 0) => 1 << bits,
        (..=8, used) if used > 1 << bits => return None,
        (_, used) if used > 256 => return None,
        (_, used) => used,
    };
    let palette = dib.get(at..at + colours * 4)?;
    at += palette.len();
    let row = (u64::from(size.width) * u64::from(bits)).div_ceil(32) * 4;
    let length = usize::try_from(row * u64::from(size.height)).ok()?;
    // Windows and others repeat the masks after a header that already has them.
    let is_repeated = masks > 0
        && header > PLAIN_HEADER
        && dib.len() >= at + 12 + length
        && dib[at..at + 12] == dib[PLAIN_HEADER..PLAIN_HEADER + 12];
    if is_repeated {
        at += 12;
    }
    let mask = |index: usize| {
        let is_known = index < known_masks;
        let mask = number(dib, PLAIN_HEADER + index * 4);
        mask.filter(|_| is_known).unwrap_or(0)
    };
    Some(Layout {
        size,
        height,
        bits,
        masks: (masks > 0).then(|| [0, 1, 2, 3].map(mask)),
        palette: if bits <= 8 { palette } else { &[] },
        pixels: dib.get(at..at.checked_add(length)?)?,
    })
}

impl Layout<'_> {
    /// Many programs and Windows itself say that there is alpha and then leave it empty.
    fn has_alpha(&self) -> bool {
        let (pixels, _) = self.pixels.as_chunks::<4>();
        self.bits == 32 && self.masks == Some(MASKS) && pixels.iter().any(|pixel| pixel[3] != 0)
    }
}

/// Makes a bitmap file from a `CF_DIB` or `CF_DIBV5`. The header is written anew, because it can
/// name files to read and places outside of the data.
pub fn bitmap_file(dib: &[u8]) -> Option<(Vec<u8>, Size)> {
    let layout = layout(dib)?;
    let (width, height) = (layout.size.width, layout.height);
    let mut header = if layout.has_alpha() {
        colour_header(width, height)
    } else if let Some([red, green, blue, _]) = layout.masks {
        let mut header = plain_header(width, height, layout.bits, BI_BITFIELDS, 0);
        header.extend([red, green, blue].into_iter().flat_map(u32::to_le_bytes));
        header
    } else {
        let colours = layout.palette.len() as u32 / 4;
        plain_header(width, height, layout.bits, BI_RGB, colours)
    };
    header.extend(layout.palette);
    let start = FILE_HEADER + header.len();
    let total = start + layout.pixels.len();
    let mut file = Vec::with_capacity(total);
    file.extend(b"BM");
    for value in [u32::try_from(total).ok()?, 0, start as u32] {
        file.extend(value.to_le_bytes());
    }
    file.extend(header);
    file.extend(layout.pixels);
    Some((file, layout.size))
}

/// The start of a `CF_DIBV5` with four bytes for each pixel, from the lowest row to the highest.
pub fn picture_header(size: Size) -> Vec<u8> {
    colour_header(size.width, size.height.cast_signed())
}

fn plain_header(width: u32, height: i32, bits: u32, compression: u32, colours: u32) -> Vec<u8> {
    let values = [
        PLAIN_HEADER as u32,
        width,
        height.cast_unsigned(),
        1 | bits << 16,
        compression,
        0,
        0,
        0,
        colours,
        0,
    ];
    values.into_iter().flat_map(u32::to_le_bytes).collect()
}

fn colour_header(width: u32, height: i32) -> Vec<u8> {
    let mut header = plain_header(width, height, 32, BI_BITFIELDS, 0);
    header[..4].copy_from_slice(&(COLOUR_HEADER as u32).to_le_bytes());
    let mut add =
        |values: &[u32]| header.extend(values.iter().flat_map(|value| value.to_le_bytes()));
    add(&MASKS);
    add(&[SRGB]);
    // The end points and the gamma of other colour spaces.
    add(&[0; 12]);
    add(&[FOR_PICTURES, 0, 0, 0]);
    header
}

/// Bitmaps start with their lowest row.
pub fn turn_over(pixels: &mut [u8], row: usize) {
    let height = pixels.len() / row.max(1);
    let (upper, lower) = pixels.split_at_mut(height.div_ceil(2) * row);
    let lower = lower.chunks_exact_mut(row.max(1)).rev();
    for (above, below) in upper.chunks_exact_mut(row.max(1)).zip(lower) {
        above.swap_with_slice(below);
    }
}

pub fn number(bytes: &[u8], at: usize) -> Option<u32> {
    let bytes = bytes.get(at..at.checked_add(4)?)?;
    Some(u32::from_le_bytes(bytes.try_into().ok()?))
}

fn units(bytes: &[u8]) -> impl Iterator<Item = u16> {
    let (units, _) = bytes.as_chunks::<2>();
    units.iter().copied().map(u16::from_le_bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().collect()
    }

    #[test]
    fn private_copies_are_told_apart() {
        assert!(!is_private(false, None));
        assert!(is_private(true, None));
        assert!(is_private(true, Some(Some(1))));
        assert!(!is_private(false, Some(Some(1))));
        assert!(is_private(false, Some(Some(0))));
        assert!(is_private(false, Some(None)));
    }

    #[test]
    fn texts_end_where_they_should() {
        assert_eq!(text(&from_text("Grüße 🎉")).unwrap(), "Grüße 🎉");
        assert_eq!(text(&[b'a', 0, 0, 0, b'b', 0]).unwrap(), "a");
        assert_eq!(text(&[b'a', 0, b'b', 0, b'c']).unwrap(), "ab");
        assert_eq!(text(&[]).unwrap(), "");
        assert_eq!(text(&[0, 0xD8, b'a', 0]).unwrap(), "\u{FFFD}a");
        assert!(text(&from_text(&"a".repeat(MAX_TEXT))).is_some());
        assert_eq!(text(&from_text(&"a".repeat(MAX_TEXT + 1))), None);
        assert_eq!(text(&from_text(&"ä".repeat(MAX_TEXT / 2 + 1))), None);
    }

    #[test]
    fn lists_of_files_are_read_back() {
        let paths = [wide(r"C:\a.txt"), wide("D:\\ü\\🎉"), vec![0x5C, 0xD800]];
        let bytes = from_files(paths.clone());
        assert_eq!(files(&bytes).unwrap(), paths);
        let without_end = &bytes[..bytes.len() - 2];
        assert_eq!(files(without_end).unwrap(), paths);
        assert_eq!(files(&bytes[..bytes.len() - 4]), None);
        for length in 0..LIST_HEADER + 2 {
            assert_eq!(files(&bytes[..length]), None);
        }
        assert_eq!(files(&from_files([])), None);
    }

    #[test]
    fn broken_lists_of_files_are_refused() {
        let mut bytes = from_files([wide("a")]);
        for start in [0_u32, 19, 1000, u32::MAX] {
            bytes[..4].copy_from_slice(&start.to_le_bytes());
            assert_eq!(files(&bytes), None);
        }
        let names = |count| from_files((0..count).map(|_| wide("a")));
        assert_eq!(files(&names(MAX_FILES)).unwrap().len(), MAX_FILES);
        assert_eq!(files(&names(MAX_FILES + 1)), None);
        assert_eq!(files(&from_files([vec![1; MAX_PATH + 1]])), None);
    }

    fn picture(width: u32, height: u32, content: &[u8]) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n".to_vec();
        let start = [width.to_be_bytes(), height.to_be_bytes(), [8, 6, 0, 0]].concat();
        for (name, data) in [(b"IHDR", &start[..]), (b"IDAT", content), (b"IEND", &[])] {
            bytes.extend((data.len() as u32).to_be_bytes());
            bytes.extend(name);
            bytes.extend(data);
            bytes.extend([0; 4]);
        }
        bytes
    }

    #[test]
    fn a_png_ends_at_its_last_part() {
        let bytes = picture(3, 2, b"pixels");
        let size = Size {
            width: 3,
            height: 2,
        };
        assert_eq!(png(&bytes), Some((&bytes[..], size)));
        let longer = [&bytes[..], &[0; 9]].concat();
        assert_eq!(png(&longer), Some((&bytes[..], size)));
        for length in 0..bytes.len() {
            assert_eq!(png(&bytes[..length]), None);
        }
        assert_eq!(png(&picture(0, 2, b"")), None);
        assert_eq!(png(&picture(40_001, 1000, b"")), None);
        assert!(png(&picture(40_000, 1000, b"")).is_some());
        assert_eq!(png(&picture(1, 1, &vec![0; MAX_PNG])), None);
    }

    /// Two pixels next to each other.
    fn dib(header: usize, bits: u32, compression: u32, rest: &[u8]) -> Vec<u8> {
        let mut bytes = plain_header(2, 1, bits, compression, 0);
        bytes[..4].copy_from_slice(&(header as u32).to_le_bytes());
        bytes.extend(rest);
        bytes
    }

    fn masks() -> Vec<u8> {
        MASKS.into_iter().flat_map(u32::to_le_bytes).collect()
    }

    #[test]
    fn bitmaps_become_files() {
        let pixels = [1, 2, 3, 255, 4, 5, 6, 128];
        let (file, size) = bitmap_file(&dib(40, 32, BI_RGB, &pixels)).unwrap();
        assert_eq!((size.width, size.height), (2, 1));
        assert_eq!(file.len(), 14 + 40 + 8);
        assert_eq!(number(&file, 2), Some(62));
        assert_eq!(number(&file, 10), Some(54));
        assert_eq!(file[54..], pixels);

        let with_masks = [&masks()[..12], &pixels].concat();
        let (file, _) = bitmap_file(&dib(40, 32, BI_BITFIELDS, &with_masks)).unwrap();
        assert_eq!(number(&file, 10), Some(66));
        assert_eq!(file[66..], pixels);

        let palette: Vec<u8> = (0..8).collect();
        let two_colours = [&palette[..], &[0b0100_0000, 0, 0, 0]].concat();
        let (file, _) = bitmap_file(&dib(40, 1, BI_RGB, &two_colours)).unwrap();
        assert_eq!(file[54..], two_colours);
        assert_eq!(number(&file, 14 + 32), Some(2));
    }

    #[test]
    fn only_filled_alpha_counts() {
        let with_alpha = |pixels: &[u8]| [&masks()[..], &[7; 68], pixels].concat();
        let start = |bytes: &[u8]| {
            let (file, _) = bitmap_file(bytes).unwrap();
            let at = number(&file, 10).unwrap() as usize;
            (number(&file, 14).unwrap() as usize, file[at..].to_vec())
        };
        let half = [1, 2, 3, 0, 4, 5, 6, 128];
        let bytes = dib(124, 32, BI_BITFIELDS, &with_alpha(&half));
        assert_eq!(start(&bytes), (COLOUR_HEADER, half.to_vec()));
        let empty = [1, 2, 3, 0, 4, 5, 6, 0];
        let bytes = dib(124, 32, BI_BITFIELDS, &with_alpha(&empty));
        assert_eq!(start(&bytes), (PLAIN_HEADER, empty.to_vec()));
        let repeated = [&masks()[..12], &half].concat();
        let bytes = dib(124, 32, BI_BITFIELDS, &with_alpha(&repeated));
        assert_eq!(start(&bytes), (COLOUR_HEADER, half.to_vec()));
        // The rest of the old header, such as the name of a colour profile, is left behind.
        let (file, _) = bitmap_file(&bytes).unwrap();
        assert!(!file.windows(4).any(|part| part == [7; 4]));
    }

    #[test]
    fn broken_bitmaps_are_refused() {
        let good = dib(40, 32, BI_RGB, &[0; 8]);
        assert!(bitmap_file(&good).is_some());
        for length in 0..good.len() {
            assert!(bitmap_file(&good[..length]).is_none());
        }
        let changed = |at: usize, value: u32| {
            let mut bytes = good.clone();
            bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
            bitmap_file(&bytes)
        };
        for header in [0, 12, 41, 52, 124, u32::MAX] {
            assert!(changed(0, header).is_none(), "{header}");
        }
        for length in [0, 3, 0x7FFF_FFFF, 0x8000_0000, u32::MAX - 2] {
            assert!(changed(4, length).is_none(), "{length}");
            assert!(changed(8, length).is_none(), "{length}");
        }
        assert!(changed(8, u32::MAX).is_some());
        for compression in [1, 2, 4, 5, 6, 99] {
            assert!(changed(16, compression).is_none(), "{compression}");
        }
        for colours in [257, u32::MAX] {
            assert!(changed(32, colours).is_none(), "{colours}");
        }
    }

    #[test]
    fn rows_are_turned_over() {
        for (rows, expected) in [
            (&b"aabbcc"[..], &b"ccbbaa"[..]),
            (b"aabb", b"bbaa"),
            (b"aa", b"aa"),
            (b"", b""),
        ] {
            let mut pixels = rows.to_vec();
            turn_over(&mut pixels, 2);
            assert_eq!(pixels, expected);
        }
    }

    #[test]
    fn a_picture_for_others_can_be_read_back() {
        let size = Size {
            width: 2,
            height: 1,
        };
        let pixels = [1, 2, 3, 255, 4, 5, 6, 128];
        let bytes = [&picture_header(size)[..], &pixels].concat();
        assert_eq!(bytes.len(), COLOUR_HEADER + 8);
        let (file, found) = bitmap_file(&bytes).unwrap();
        assert_eq!(found, size);
        assert_eq!(file[14..], bytes);
    }
}
