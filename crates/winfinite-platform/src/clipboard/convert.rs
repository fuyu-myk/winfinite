//! Turns copied pictures into the forms that are kept and handed out. COM has to be ready on the
//! thread for all of this.
#![allow(unsafe_code)]

use super::CopiedPicture;
use super::formats::{MAX_PIXELS, MAX_PNG, Size, picture_header, png, turn_over};
use crate::picture::{decoder, factory, scaled};
use windows::Win32::Graphics::Imaging::{
    GUID_ContainerFormatPng, GUID_WICPixelFormat24bppBGR, GUID_WICPixelFormat32bppBGRA,
    IWICBitmapSource, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapEncoderNoCache,
    WICBitmapPaletteTypeCustom,
};
use windows::Win32::System::Com::{IStream, STATFLAG_NONAME, STATSTG, STREAM_SEEK_SET};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{GUID, Interface, Result};

/// The longer side of the small picture for lists.
const PREVIEW_SIDE: u32 = 160;

/// Nothing if this isn't a picture that Windows can read.
pub fn from_png(bytes: Vec<u8>, size: Size) -> Option<CopiedPicture> {
    let factory = factory().ok()?;
    // SAFETY: `bytes` outlives the decoder.
    let decoder = unsafe { decoder(&factory, &bytes) }.ok()?;
    let preview = scaled(&factory, &decoder, PREVIEW_SIDE, MAX_PIXELS).ok()??;
    drop(decoder);
    Some(CopiedPicture {
        png: bytes.into(),
        width: size.width,
        height: size.height,
        preview,
    })
}

pub fn from_bitmap(file: &[u8]) -> Option<CopiedPicture> {
    let encoded = encode(file).ok()??;
    let (_, size) = png(&encoded)?;
    from_png(encoded, size)
}

/// Nothing if the PNG gets too large.
fn encode(file: &[u8]) -> Result<Option<Vec<u8>>> {
    let factory = factory()?;
    // SAFETY: `file` outlives everything that reads from it, and all outputs are writable.
    unsafe {
        let picture = decoder(&factory, file)?.GetFrame(0)?;
        let mut format = if picture.GetPixelFormat()? == GUID_WICPixelFormat32bppBGRA {
            GUID_WICPixelFormat32bppBGRA
        } else {
            GUID_WICPixelFormat24bppBGR
        };
        let source = converted(&factory, &picture.cast()?, &format)?;
        let (mut width, mut height) = (0, 0);
        source.GetSize(&raw mut width, &raw mut height)?;
        let Some(stream) = SHCreateMemStream(None) else {
            return Ok(None);
        };
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&raw mut frame, std::ptr::null_mut())?;
        let Some(frame) = frame else {
            return Ok(None);
        };
        frame.Initialize(None)?;
        frame.SetSize(width, height)?;
        frame.SetPixelFormat(&raw mut format)?;
        frame.WriteSource(&source, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        read(&stream)
    }
}

fn read(stream: &IStream) -> Result<Option<Vec<u8>>> {
    let mut about = STATSTG::default();
    // SAFETY: all outputs are writable, and `bytes` has room for `size` bytes.
    unsafe {
        stream.Stat(&raw mut about, STATFLAG_NONAME)?;
        let size = usize::try_from(about.cbSize).unwrap_or(usize::MAX);
        if size > MAX_PNG {
            return Ok(None);
        }
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; size];
        let mut count = 0;
        let output = bytes.as_mut_ptr().cast();
        stream
            .Read(output, size as u32, Some(&raw mut count))
            .ok()?;
        bytes.truncate(count as usize);
        Ok(Some(bytes))
    }
}

/// The same picture as a `CF_DIBV5`, for programs that don't know PNG.
pub fn to_dib(bytes: &[u8]) -> Option<Vec<u8>> {
    let (bytes, size) = png(bytes)?;
    let mut dib = picture_header(size);
    let start = dib.len();
    let row = size.width as usize * 4;
    dib.resize(start + row * size.height as usize, 0);
    copy_pixels(bytes, size, &mut dib[start..]).ok()?;
    turn_over(&mut dib[start..], row);
    Some(dib)
}

/// Four bytes for each pixel, from the highest row to the lowest.
fn copy_pixels(bytes: &[u8], size: Size, pixels: &mut [u8]) -> Result<()> {
    let factory = factory()?;
    // SAFETY: `bytes` outlives everything that reads from it. WIC knows the length of `pixels` and
    // refuses to write more.
    unsafe {
        let picture = decoder(&factory, bytes)?.GetFrame(0)?;
        let source = converted(&factory, &picture.cast()?, &GUID_WICPixelFormat32bppBGRA)?;
        source.CopyPixels(std::ptr::null(), size.width * 4, pixels)
    }
}

fn converted(
    factory: &IWICImagingFactory,
    picture: &IWICBitmapSource,
    format: &GUID,
) -> Result<IWICBitmapSource> {
    let (dither, palette) = (WICBitmapDitherTypeNone, WICBitmapPaletteTypeCustom);
    // SAFETY: `format` is one that WIC knows.
    unsafe {
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(picture, format, dither, None, 0.0, palette)?;
        converter.cast()
    }
}

#[cfg(test)]
mod tests {
    use super::super::formats::bitmap_file;
    use super::*;
    use crate::com::Com;

    const SIZE: Size = Size {
        width: 2,
        height: 2,
    };

    #[test]
    fn pictures_survive_every_conversion() {
        let _com = Com::start().unwrap();
        // The lowest row comes first: blue and green, then red and half transparent white.
        let pixels = [
            [255, 0, 0, 255],
            [0, 255, 0, 255],
            [0, 0, 255, 255],
            [255, 255, 255, 128],
        ];
        let dib = [picture_header(SIZE), pixels.concat()].concat();
        let (file, _) = bitmap_file(&dib).unwrap();
        let picture = from_bitmap(&file).unwrap();
        assert_eq!((picture.width, picture.height), (2, 2));
        let expected = [
            [255, 0, 0, 255],
            [255, 255, 255, 128],
            [0, 0, 255, 255],
            [0, 255, 0, 255],
        ];
        assert_eq!(picture.preview.pixels, expected.concat());
        assert_eq!(to_dib(&picture.png).unwrap(), dib);
        assert!(from_png(picture.png.to_vec(), SIZE).is_some());
    }

    #[test]
    fn damaged_pictures_are_refused() {
        let _com = Com::start().unwrap();
        assert_eq!(from_bitmap(b"BM nothing"), None);
        assert_eq!(from_png(b"\x89PNG\r\n\x1a\n".to_vec(), SIZE), None);
        assert_eq!(to_dib(b"no picture"), None);
    }
}
