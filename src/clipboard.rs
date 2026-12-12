use std::mem::size_of;
use std::ptr::{copy_nonoverlapping, null_mut};

use image::RgbaImage;
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE};
use windows_sys::Win32::System::Ole::CF_DIB;

/// Copies an `RgbaImage` into the Windows clipboard as a `CF_DIB` bitmap.
pub fn copy_image_to_clipboard(img: &RgbaImage) -> Result<(), String> {
    let (w, h) = img.dimensions();
    if w == 0 || h == 0 {
        return Err("빈 이미지는 클립보드에 복사할 수 없습니다.".to_string());
    }

    let header_size = size_of::<BITMAPINFOHEADER>();
    let pixel_bytes = (w as usize) * (h as usize) * 4;
    let total_size = header_size + pixel_bytes;

    let mut header: BITMAPINFOHEADER = unsafe { std::mem::zeroed() };
    header.biSize = header_size as u32;
    header.biWidth = w as i32;
    header.biHeight = h as i32; // Positive = bottom-up DIB, widely compatible with Windows apps
    header.biPlanes = 1;
    header.biBitCount = 32;
    header.biCompression = BI_RGB;
    header.biSizeImage = pixel_bytes as u32;

    unsafe {
        let hmem = GlobalAlloc(GMEM_MOVEABLE, total_size);
        if hmem.is_null() {
            return Err("클립보드 메모리 할당에 실패했습니다.".to_string());
        }

        let ptr = GlobalLock(hmem) as *mut u8;
        if ptr.is_null() {
            GlobalFree(hmem);
            return Err("클립보드 메모리 잠금에 실패했습니다.".to_string());
        }

        copy_nonoverlapping(&header as *const BITMAPINFOHEADER as *const u8, ptr, header_size);

        let dst_pixels = ptr.add(header_size);
        let src = img.as_raw();
        let row_bytes = (w as usize) * 4;

        // Convert top-down RGBA to bottom-up BGRA for standard CF_DIB compatibility.
        for y in 0..(h as usize) {
            let src_row = src.as_ptr().add((h as usize - 1 - y) * row_bytes);
            let dst_row = dst_pixels.add(y * row_bytes);
            for x in 0..(w as usize) {
                let s = src_row.add(x * 4);
                let d = dst_row.add(x * 4);
                *d = *s.add(2);
                *d.add(1) = *s.add(1);
                *d.add(2) = *s;
                *d.add(3) = *s.add(3);
            }
        }

        GlobalUnlock(hmem);

        if OpenClipboard(null_mut()) == 0 {
            GlobalFree(hmem);
            return Err("클립보드를 열 수 없습니다.".to_string());
        }

        EmptyClipboard();
        let set_res = SetClipboardData(CF_DIB as u32, hmem);
        CloseClipboard();

        if set_res.is_null() {
            GlobalFree(hmem);
            return Err("클립보드에 이미지를 기록하지 못했습니다.".to_string());
        }
    }

    Ok(())
}
