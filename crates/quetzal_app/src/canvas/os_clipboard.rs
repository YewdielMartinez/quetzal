//! What gpui does not read from the Windows clipboard: a list of copied files (it joins their
//! paths into one text) and a picture that is only a bitmap, as `Impr Pant` leaves it.

use std::io::Cursor;
use std::path::PathBuf;

use eco_canvas::{MAX_IMAGE_PIXELS, MAX_IMAGE_SIDE};
use image::{codecs::bmp::BmpDecoder, DynamicImage, ImageDecoder as _};

/// A bitmap of 50 million pixels of four bytes, and its header.
const MAX_BITMAP: usize = MAX_IMAGE_PIXELS as usize * 4 + 4096;

/// Where the pictures of the system's clipboard come from; the tests give their own.
#[derive(Debug, Clone, Copy)]
pub struct SystemClipboard {
    pub files: fn() -> Vec<PathBuf>,
    /// The bytes of a `CF_DIB`.
    pub bitmap: fn() -> Option<Vec<u8>>,
}

impl Default for SystemClipboard {
    #[cfg(not(test))]
    fn default() -> Self {
        Self {
            files: native::files,
            bitmap: native::bitmap,
        }
    }

    /// The tests never read the user's clipboard.
    #[cfg(test)]
    fn default() -> Self {
        Self {
            files: Vec::new,
            bitmap: || None,
        }
    }
}

/// A `CF_DIB` (a bitmap without its file header) as PNG. Slow for a large one.
pub fn bitmap_to_png(dib: &[u8]) -> Option<Vec<u8>> {
    if dib.len() > MAX_BITMAP {
        return None;
    }
    let decoder = BmpDecoder::new_without_file_header(Cursor::new(dib)).ok()?;
    let (w, h) = decoder.dimensions();
    let pixels = u64::from(w) * u64::from(h);
    if w > MAX_IMAGE_SIDE || h > MAX_IMAGE_SIDE || pixels > MAX_IMAGE_PIXELS {
        return None;
    }
    let image = DynamicImage::from_decoder(decoder).ok()?;
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, image::ImageFormat::Png).ok()?;
    Some(out.into_inner())
}

#[cfg(windows)]
#[cfg_attr(test, allow(dead_code))]
mod native {
    use std::ffi::OsString;
    use std::os::windows::ffi::OsStringExt as _;
    use std::path::PathBuf;

    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, IsClipboardFormatAvailable, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
    use windows_sys::Win32::System::Ole::{CF_DIB, CF_HDROP};
    use windows_sys::Win32::UI::Shell::{DragQueryFileW, HDROP};

    use super::MAX_BITMAP;

    const MAX_FILES: u32 = 1000;

    /// Runs `f` with the data of `format`, while the clipboard is open.
    fn with<T>(format: u16, f: impl FnOnce(*mut core::ffi::c_void) -> Option<T>) -> Option<T> {
        // SAFETY: no pointer is passed; the clipboard is closed again below.
        unsafe {
            if IsClipboardFormatAvailable(u32::from(format)) == 0
                || OpenClipboard(std::ptr::null_mut()) == 0
            {
                return None;
            }
        }
        // SAFETY: the clipboard is open; the handle stays valid until it is closed.
        let handle = unsafe { GetClipboardData(u32::from(format)) };
        let out = (!handle.is_null()).then(|| f(handle)).flatten();
        // SAFETY: opened above.
        unsafe { CloseClipboard() };
        out
    }

    pub fn files() -> Vec<PathBuf> {
        with(CF_HDROP, |handle| {
            let drop: HDROP = handle;
            // SAFETY: `drop` is the clipboard's `CF_HDROP`; with this index it answers the count.
            let count = unsafe { DragQueryFileW(drop, u32::MAX, std::ptr::null_mut(), 0) };
            let paths = (0..count.min(MAX_FILES)).filter_map(|i| {
                // SAFETY: without a buffer it answers the length of the name.
                let length = unsafe { DragQueryFileW(drop, i, std::ptr::null_mut(), 0) };
                let mut name = vec![0_u16; length as usize + 1];
                // SAFETY: `name` has room for the length given.
                let got = unsafe { DragQueryFileW(drop, i, name.as_mut_ptr(), name.len() as u32) };
                let name = name.get(..got as usize).filter(|n| !n.is_empty())?;
                Some(PathBuf::from(OsString::from_wide(name)))
            });
            Some(paths.collect())
        })
        .unwrap_or_default()
    }

    pub fn bitmap() -> Option<Vec<u8>> {
        with(CF_DIB, |handle| {
            // SAFETY: the clipboard's handle for `CF_DIB` is global memory.
            let size = unsafe { GlobalSize(handle) };
            if size == 0 || size > MAX_BITMAP {
                return None;
            }
            // SAFETY: as above; unlocked after the copy.
            let data = unsafe { GlobalLock(handle) };
            if data.is_null() {
                return None;
            }
            // SAFETY: `data` points at `size` bytes while locked.
            let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), size) }.to_vec();
            // SAFETY: locked above.
            unsafe { GlobalUnlock(handle) };
            Some(bytes)
        })
    }
}

#[cfg(not(windows))]
mod native {
    pub fn files() -> Vec<std::path::PathBuf> {
        Vec::new()
    }

    pub fn bitmap() -> Option<Vec<u8>> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bitmap_without_file_header_becomes_a_png() {
        let pixels = image::RgbImage::from_pixel(3, 2, image::Rgb([200, 100, 50]));
        let mut bmp = Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(pixels)
            .write_to(&mut bmp, image::ImageFormat::Bmp)
            .unwrap();
        // The file header is 14 bytes; the clipboard has none.
        let png = bitmap_to_png(&bmp.into_inner()[14..]).unwrap();
        let info = eco_canvas::image_info(&png).unwrap();
        assert_eq!((info.width, info.height), (3, 2));
        assert!(bitmap_to_png(b"no").is_none());
    }
}
