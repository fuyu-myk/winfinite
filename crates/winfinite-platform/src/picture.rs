//! Reads picture files with the codecs that come with Windows.

use crate::icons::Icon;
use std::path::Path;

/// Nothing larger is worth showing on the island.
#[cfg_attr(not(windows), allow(dead_code))]
const MAX_BYTES: usize = 16 << 20;

/// Scales the picture down so that it fits into a square with this side.
pub fn from_file(path: &Path, side: u32) -> Option<Icon> {
    system::from_file(path, side)
}

pub fn from_bytes(bytes: &[u8], side: u32) -> Option<Icon> {
    system::from_bytes(bytes, side)
}

/// The largest size with the same proportions that fits, never larger than the picture itself.
#[cfg_attr(not(windows), allow(dead_code))]
fn fit(width: u32, height: u32, side: u32) -> Option<(u32, u32)> {
    let longest = width.max(height);
    if width == 0 || height == 0 || side == 0 {
        return None;
    }
    if longest <= side {
        return Some((width, height));
    }
    let scaled = |length: u32| {
        let length = u64::from(length) * u64::from(side) / u64::from(longest);
        u32::try_from(length).unwrap_or(side).max(1)
    };
    Some((scaled(width), scaled(height)))
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Icon, MAX_BYTES, Path, fit};
    use crate::com::Com;
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppRGBA, IWICBitmapDecoder, IWICBitmapSource,
        IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::core::{HSTRING, Interface, Result};

    pub fn from_file(path: &Path, side: u32) -> Option<Icon> {
        let _com = Com::start().ok()?;
        let path = HSTRING::from(path);
        let factory = factory().ok()?;
        // SAFETY: the path is null-terminated.
        let decoder = unsafe {
            factory.CreateDecoderFromFilename(
                &path,
                None,
                GENERIC_READ,
                WICDecodeMetadataCacheOnDemand,
            )
        };
        scaled(&factory, &decoder.ok()?, side).ok().flatten()
    }

    /// COM has to be ready on this thread.
    pub fn from_bytes(bytes: &[u8], side: u32) -> Option<Icon> {
        if bytes.is_empty() || bytes.len() > MAX_BYTES {
            return None;
        }
        let factory = factory().ok()?;
        // SAFETY: `bytes` outlives the stream and the decoder, which are gone when this returns.
        let decoder = unsafe {
            let stream = factory.CreateStream().ok()?;
            stream.InitializeFromMemory(bytes).ok()?;
            factory.CreateDecoderFromStream(
                &stream,
                std::ptr::null(),
                WICDecodeMetadataCacheOnDemand,
            )
        };
        scaled(&factory, &decoder.ok()?, side).ok().flatten()
    }

    fn factory() -> Result<IWICImagingFactory> {
        // SAFETY: COM is ready on this thread.
        unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER) }
    }

    fn scaled(
        factory: &IWICImagingFactory,
        decoder: &IWICBitmapDecoder,
        side: u32,
    ) -> Result<Option<Icon>> {
        // SAFETY: all outputs are writable, and the buffer has room for every row.
        unsafe {
            let frame = decoder.GetFrame(0)?;
            let (mut width, mut height) = (0, 0);
            frame.GetSize(&raw mut width, &raw mut height)?;
            let Some((width, height)) = fit(width, height, side) else {
                return Ok(None);
            };
            let small = factory.CreateBitmapScaler()?;
            small.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)?;
            let converted = factory.CreateFormatConverter()?;
            converted.Initialize(
                &small.cast::<IWICBitmapSource>()?,
                &GUID_WICPixelFormat32bppRGBA,
                WICBitmapDitherTypeNone,
                None,
                0.0,
                WICBitmapPaletteTypeCustom,
            )?;
            let mut pixels = vec![0; width as usize * height as usize * 4];
            converted.CopyPixels(std::ptr::null(), width * 4, &mut pixels)?;
            Ok(Some(Icon {
                width,
                height,
                pixels,
            }))
        }
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Icon, Path};

    pub fn from_file(_: &Path, _: u32) -> Option<Icon> {
        None
    }

    pub fn from_bytes(_: &[u8], _: u32) -> Option<Icon> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pictures_keep_their_proportions() {
        assert_eq!(fit(4000, 2000, 100), Some((100, 50)));
        assert_eq!(fit(20, 10, 100), Some((20, 10)));
        assert_eq!(fit(100_000, 1, 100), Some((100, 1)));
        assert_eq!(fit(0, 10, 100), None);
        assert_eq!(fit(u32::MAX, u32::MAX, 64), Some((64, 64)));
    }

    #[cfg(windows)]
    #[test]
    fn a_picture_is_read_from_memory_and_from_a_file() {
        // A bitmap file with one row: a red and a blue pixel.
        let mut file =
            b"BM\x3e\0\0\0\0\0\0\0\x36\0\0\0\x28\0\0\0\x02\0\0\0\x01\0\0\0\x01\0\x18\0".to_vec();
        file.extend([0; 24]);
        file.extend([0, 0, 255, 255, 0, 0, 0, 0]);
        let expected = Some(Icon {
            width: 2,
            height: 1,
            pixels: vec![255, 0, 0, 255, 0, 0, 255, 255],
        });
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("two pixels.bmp");
        std::fs::write(&path, &file).unwrap();
        assert_eq!(from_file(&path, 8), expected);
        let _com = crate::com::Com::start().unwrap();
        assert_eq!(from_bytes(&file, 8), expected);
        assert_eq!(from_bytes(b"not a picture", 8), None);
        assert_eq!(from_bytes(&[], 8), None);
    }
}
