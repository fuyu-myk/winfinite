use std::path::Path;

/// Pixels in RGBA order with straight alpha.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

/// Asks the shell for an item's icon. Can take a while, so call it on a background thread.
pub fn load(path: &Path, size: u32) -> Option<Icon> {
    system::load(path, size)
}

/// Whether every file of this type looks the same, so that one icon serves them all.
pub fn is_shared_by_type(extension: &str) -> bool {
    const OWN_ICON: [&str; 9] = [
        "exe",
        "lnk",
        "ico",
        "url",
        "msi",
        "cur",
        "ani",
        "appref-ms",
        "scr",
    ];
    !OWN_ICON
        .iter()
        .any(|own| own.eq_ignore_ascii_case(extension))
}

#[cfg(windows)]
#[allow(unsafe_code)]
mod system {
    use super::{Icon, Path};
    use crate::com::Com;
    use windows::Win32::Foundation::SIZE;
    use windows::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GetDIBits, HBITMAP,
    };
    use windows::Win32::UI::Shell::{
        IShellItemImageFactory, SHCreateItemFromParsingName, SIIGBF_BIGGERSIZEOK, SIIGBF_ICONONLY,
    };
    use windows::core::HSTRING;

    const MAX_SIDE: i32 = 512;

    struct Bitmap(HBITMAP);

    impl Drop for Bitmap {
        fn drop(&mut self) {
            // SAFETY: the bitmap belongs to this value and is deleted once. Failing leaks it.
            unsafe { DeleteObject(self.0.into()) }.ok().ok();
        }
    }

    pub fn load(path: &Path, size: u32) -> Option<Icon> {
        let _com = Com::start().ok()?;
        let side = i32::try_from(size).ok()?;
        // SAFETY: COM is ready on this thread, and the name is null-terminated.
        let bitmap = unsafe {
            let factory: IShellItemImageFactory =
                SHCreateItemFromParsingName(&HSTRING::from(path), None).ok()?;
            let size = SIZE { cx: side, cy: side };
            Bitmap(
                factory
                    .GetImage(size, SIIGBF_ICONONLY | SIIGBF_BIGGERSIZEOK)
                    .ok()?,
            )
        };
        read(&bitmap)
    }

    fn read(bitmap: &Bitmap) -> Option<Icon> {
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                ..Default::default()
            },
            ..Default::default()
        };
        // SAFETY: a memory context is created and deleted here. The first call only fills in the
        // header, and the second writes `height` rows of 4-byte pixels into a buffer of that size.
        unsafe {
            let context = CreateCompatibleDC(None);
            let header = &raw mut info;
            let found = GetDIBits(context, bitmap.0, 0, 0, None, header, DIB_RGB_COLORS) != 0;
            let (width, height) = (info.bmiHeader.biWidth, info.bmiHeader.biHeight.abs());
            let is_sane = (1..=MAX_SIDE).contains(&width) && (1..=MAX_SIDE).contains(&height);
            let mut pixels = vec![
                0u8;
                if found && is_sane {
                    width * height * 4
                } else {
                    0
                } as usize
            ];
            info.bmiHeader.biHeight = -height;
            info.bmiHeader.biBitCount = 32;
            info.bmiHeader.biCompression = BI_RGB.0;
            let rows = if pixels.is_empty() {
                0
            } else {
                GetDIBits(
                    context,
                    bitmap.0,
                    0,
                    height as u32,
                    Some(pixels.as_mut_ptr().cast()),
                    &raw mut info,
                    DIB_RGB_COLORS,
                )
            };
            DeleteDC(context).ok().ok()?;
            if rows != height {
                return None;
            }
            super::to_straight_rgba(&mut pixels);
            Some(Icon {
                width: width as u32,
                height: height as u32,
                pixels,
            })
        }
    }
}

/// Converts from BGRA with premultiplied alpha. Icons without any alpha are opaque.
#[cfg_attr(not(windows), allow(dead_code))]
fn to_straight_rgba(pixels: &mut [u8]) {
    let (pixels, _) = pixels.as_chunks_mut::<4>();
    let is_opaque = pixels.iter().all(|pixel| pixel[3] == 0);
    for pixel in pixels {
        let [blue, green, red, alpha] = *pixel;
        *pixel = match alpha {
            0 if is_opaque => [red, green, blue, 255],
            0 => [0; 4],
            _ => {
                let straight =
                    |channel: u8| (u16::from(channel) * 255 / u16::from(alpha)).min(255) as u8;
                [straight(red), straight(green), straight(blue), alpha]
            }
        };
    }
}

#[cfg(not(windows))]
mod system {
    use super::{Icon, Path};

    pub fn load(_: &Path, _: u32) -> Option<Icon> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_are_converted() {
        let mut half = vec![10, 20, 30, 128, 0, 0, 0, 0];
        to_straight_rgba(&mut half);
        assert_eq!(half, [59, 39, 19, 128, 0, 0, 0, 0]);
        let mut old = vec![1, 2, 3, 0];
        to_straight_rgba(&mut old);
        assert_eq!(old, [3, 2, 1, 255]);
    }

    #[test]
    fn programs_have_their_own_icons() {
        assert!(is_shared_by_type("txt") && !is_shared_by_type("EXE"));
    }

    #[cfg(windows)]
    #[test]
    fn loads_the_icon_of_a_program() {
        let icon = load(Path::new(r"C:\Windows\explorer.exe"), 32).unwrap();
        assert_eq!(icon.pixels.len() as u32, icon.width * icon.height * 4);
        assert!(icon.pixels.iter().any(|&byte| byte != 0));
        assert_eq!(load(Path::new(r"C:\does not exist"), 32), None);
    }
}
