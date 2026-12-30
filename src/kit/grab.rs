//! What a window shows at the moment, as a picture: Ui::GrabWidget.

use image::RgbaImage;
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GdiFlush, SelectObject,
    },
    Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
    UI::WindowsAndMessaging::GetClientRect,
};

/// The pixels of a window, by the handle from `hidden::handle`, without its
/// frame. The colours go blue, green, red, as GPUI takes them. There is no
/// picture of a window that Windows has nothing of yet: such one is all black.
pub fn grab(handle: isize) -> Option<RgbaImage> {
    let hwnd = HWND(handle as *mut _);
    let mut area = RECT::default();
    // SAFETY: plain calls for a handle, which may be of no window by now: they
    // only fail then. The bitmap has four bytes for each pixel, Windows is done
    // with it after `GdiFlush`, and it is read before it is given back.
    let pixels = unsafe {
        GetClientRect(hwnd, &mut area).ok()?;
        if area.right <= 0 || area.bottom <= 0 {
            return None;
        }
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: area.right,
            biHeight: -area.bottom, // from the top
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, bitmap.into());
        // PW_CLIENTONLY and PW_RENDERFULLCONTENT
        let done = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(3)).as_bool();
        let _ = GdiFlush();
        let count = area.right as usize * area.bottom as usize;
        let seen = std::slice::from_raw_parts_mut(bits.cast::<[u8; 4]>(), count);
        let pixels = (done && seen.iter().any(|[b, g, r, _]| b | g | r != 0)).then(|| {
            seen.iter_mut().for_each(|pixel| pixel[3] = 255);
            seen.as_flattened().to_vec()
        });
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        pixels?
    };
    RgbaImage::from_raw(area.right as u32, area.bottom as u32, pixels)
}
