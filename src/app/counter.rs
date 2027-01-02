//! The number of what is unread, drawn on the icon near the clock and over
//! the button of the taskbar. The thread of the icon has no GPUI, so Windows
//! writes the digits, and everything else are a few pixels.

use crate::{kit::icons::opacity, kit::theme::c};
use gpui::Rgba;
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, SIZE},
        Graphics::Gdi::*,
        System::{
            Com::{CLSCTX_INPROC_SERVER, CoCreateInstance},
            LibraryLoader::GetModuleHandleW,
            Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RegGetValueW},
        },
        UI::{
            Shell::{ITaskbarList3, TaskbarList},
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// How much is unread, and whether all of it is in chats without notifications
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Badge {
    pub count: u32,
    pub muted: bool,
}

/// Four bytes for a pixel: blue, green, red and how opaque it is
struct Picture {
    size: i32,
    pixels: Vec<u8>,
}

/// How a badge is measured for a square of some size
struct Shape {
    font: i32,
    /// Beside the digits
    delta: i32,
    radius: f32,
}

/// The words of Window::WithSmallCounter, or of FormatUnreadCounterShort
fn words(count: u32, small: bool) -> String {
    match count {
        0..100 => count.to_string(),
        _ if small => format!("..{}", count % 10),
        _ => "99+".into(),
    }
}

/// Window::WithSmallCounter for the icon near the clock, and otherwise
/// Window::GenerateCounterLayer for the taskbar
fn shape(size: i32, length: usize, small: bool) -> Shape {
    if small {
        let one = length < 2;
        let (delta, radius) = (size / if one { 8 } else { 16 }, size / if one { 4 } else { 5 });
        return Shape { font: size / 2, delta, radius: radius as f32 };
    }
    let known = match size {
        16 => [(11, 5, 8), (11, 2, 7), (8, 1, 3)],
        20 => [(14, 6, 10), (13, 2, 9), (10, 1, 5)],
        24 => [(17, 7, 12), (16, 3, 11), (12, 1, 6)],
        _ => [(22, 9, 16), (20, 4, 14), (16, 2, 8)],
    };
    let (font, delta, radius) = known[length.clamp(1, 3) - 1];
    // The sizes are for 32 at most, and a large screen may want more.
    let scale = |n: i32| if size > 32 { n * size / 32 } else { n };
    Shape { font: scale(font), delta: scale(delta), radius: scale(radius) as f32 }
}

/// How opaque each pixel of some digits is, with their width and height
fn digits(text: &str, font: i32) -> Option<(i32, i32, Vec<u8>)> {
    let wide: Vec<u16> = text.encode_utf16().collect();
    // SAFETY: everything that is made here is given back here, and the pixels
    // are read while their bitmap is alive and after GDI has written them.
    unsafe {
        let screen = CreateCompatibleDC(None);
        let family = w!("Segoe UI");
        let weight = FW_SEMIBOLD.0 as i32;
        let (precise, clip) = (OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS);
        let font = CreateFontW(-font, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET, precise, clip, ANTIALIASED_QUALITY, 0, family);
        let old_font = SelectObject(screen, font.into());
        let mut size = SIZE::default();
        let _ = GetTextExtentPoint32W(screen, &wide, &mut size);
        let info = header(size.cx, size.cy);
        let mut bits = std::ptr::null_mut();
        let made = CreateDIBSection(Some(screen), &info, DIB_RGB_COLORS, &mut bits, None, 0).ok();
        let covered = made.filter(|_| size.cx > 0 && size.cy > 0 && !bits.is_null()).map(|bitmap| {
            let old = SelectObject(screen, bitmap.into());
            SetBkMode(screen, TRANSPARENT);
            SetTextColor(screen, COLORREF(0xff_ffff));
            let _ = TextOutW(screen, 0, 0, &wide);
            let _ = GdiFlush();
            let all = std::slice::from_raw_parts(bits as *const u8, (size.cx * size.cy * 4) as usize);
            let covered = all.iter().skip(1).step_by(4).copied().collect();
            SelectObject(screen, old);
            covered
        });
        if let Some(bitmap) = made {
            let _ = DeleteObject(bitmap.into());
        }
        SelectObject(screen, old_font);
        let _ = DeleteObject(font.into());
        let _ = DeleteDC(screen);
        Some((size.cx, size.cy, covered?))
    }
}

/// A picture from the top down, four bytes for a pixel
pub(super) fn header(width: i32, height: i32) -> BITMAPINFO {
    BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: width,
            biHeight: -height,
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        },
        ..Default::default()
    }
}

/// How much of a pixel a rectangle with round corners covers
pub(super) fn inside(x: f32, y: f32, [left, top, right, bottom]: [f32; 4], radius: f32) -> f32 {
    let away = |at: f32, from: f32, to: f32| ((at - (from + to) / 2.).abs() - (to - from) / 2. + radius).max(0.);
    let (dx, dy) = (away(x, left, right), away(y, top, bottom));
    (0.5 + radius - dx.hypot(dy)).clamp(0., 1.)
}

/// A colour of the theme in the order of the pixels
fn blue_first(name: &str) -> [f32; 3] {
    let Rgba { r, g, b, .. } = c(name).into();
    [b, g, r]
}

impl Picture {
    fn empty(size: i32) -> Self {
        Self { size, pixels: vec![0; (size * size * 4) as usize] }
    }

    /// The icon of the program without a number
    fn logo(size: i32) -> Option<Self> {
        // SAFETY: the icon is inside the program, see build.rs. It is shared,
        // but the two bitmaps are copies that belong to this function.
        unsafe {
            let module = GetModuleHandleW(None).ok()?;
            let icon = LoadImageW(Some(module.into()), PCWSTR(1 as _), IMAGE_ICON, size, size, LR_SHARED).ok()?;
            let mut parts = ICONINFO::default();
            GetIconInfo(HICON(icon.0), &mut parts).ok()?;
            let mut picture = Self::empty(size);
            let screen = CreateCompatibleDC(None);
            let (to, mut info) = (picture.pixels.as_mut_ptr().cast(), header(size, size));
            let lines = GetDIBits(screen, parts.hbmColor, 0, size as u32, Some(to), &mut info, DIB_RGB_COLORS);
            let _ = DeleteDC(screen);
            let _ = DeleteObject(parts.hbmColor.into());
            let _ = DeleteObject(parts.hbmMask.into());
            (lines == size).then_some(picture)
        }
    }

    /// MonochromeIconFor and MonochromeWithDot: only the plane, as light as the
    /// words of the taskbar, and a dot when something is unread
    fn plain(size: i32, dark: bool, badge: Badge) -> Option<Self> {
        let mut picture = Self::empty(size);
        let (color, most) = if dark { ([1.; 3], 255.) } else { ([0.; 3], 285.) };
        for (at, share) in opacity("tray_monochrome@3x", size as u32)?.into_iter().enumerate() {
            picture.blend(at as i32 % size, at as i32 / size, color, share as f32 / most);
        }
        if badge.count > 0 {
            let ground = blue_first(if badge.muted { "trayCounterBgMute" } else { "trayCounterBg" });
            // cx=3.9, cy=12.7, r=2.2 of 16
            let place = [1.7, 10.5, 6.1, 14.9].map(|edge| edge * size as f32 / 16.);
            for (x, y) in (0..size * size).map(|at| (at % size, at / size)) {
                let share = inside(x as f32 + 0.5, y as f32 + 0.5, place, 2.2 * size as f32 / 16.);
                picture.blend(x, y, ground, share);
            }
        }
        Some(picture)
    }

    /// Puts a colour over a pixel, which is `share` opaque there.
    fn blend(&mut self, x: i32, y: i32, color: [f32; 3], share: f32) {
        if x < 0 || y < 0 || x >= self.size || y >= self.size || share <= 0. {
            return;
        }
        let at = ((y * self.size + x) * 4) as usize;
        let pixel = &mut self.pixels[at..at + 4];
        let under = pixel[3] as f32 / 255. * (1. - share);
        let whole = share + under;
        for (place, own) in pixel.iter_mut().zip(color) {
            *place = ((own * 255. * share + *place as f32 * under) / whole).round() as u8;
        }
        pixel[3] = (whole * 255.).round() as u8;
    }

    /// The number in the lower right corner
    fn stamp(&mut self, badge: Badge, small: bool) -> Option<()> {
        let text = words(badge.count, small);
        let Shape { mut font, delta, radius } = shape(self.size, text.chars().count(), small);
        let (mut width, mut height, mut covered) = digits(&text, font)?;
        let first = height as f32;
        while !small && font > 1 && width + delta + (delta - 1).max(1) > self.size {
            font -= 1;
            (width, height, covered) = digits(&text, font)?;
        }
        let radius = if small { radius } else { radius * height as f32 / first };
        let radius = radius.min(height as f32 / 2.);
        let (left, top) = ((self.size - width - delta * 2).max(0), self.size - height);
        // Tray::CounterLayerArgs
        let ground = blue_first(if badge.muted { "trayCounterBgMute" } else { "trayCounterBg" });
        let place = [left as f32, top as f32, self.size as f32, self.size as f32];
        for y in top.max(0)..self.size {
            for x in left..self.size {
                self.blend(x, y, ground, inside(x as f32 + 0.5, y as f32 + 0.5, place, radius));
            }
        }
        let ink = blue_first("trayCounterFg");
        for (at, share) in covered.iter().enumerate() {
            let (x, y) = (at as i32 % width, at as i32 / width);
            self.blend(self.size - width - delta + x, top + y, ink, *share as f32 / 255.);
        }
        Some(())
    }

    fn icon(&self) -> Option<HICON> {
        // SAFETY: Windows copies the pixels and both bitmaps.
        unsafe {
            let color = CreateBitmap(self.size, self.size, 1, 32, Some(self.pixels.as_ptr().cast()));
            // Everything is told by how opaque the pixels are; a line has whole words.
            let nothing = vec![0u8; ((self.size + 15) / 16 * 2 * self.size) as usize];
            let mask = CreateBitmap(self.size, self.size, 1, 1, Some(nothing.as_ptr().cast()));
            let parts = ICONINFO { fIcon: true.into(), hbmMask: mask, hbmColor: color, ..Default::default() };
            let icon = CreateIconIndirect(&parts).ok();
            let _ = DeleteObject(color.into());
            let _ = DeleteObject(mask.into());
            icon
        }
    }
}

/// The side of a small icon on this screen
fn side() -> i32 {
    // SAFETY: a plain question.
    unsafe { GetSystemMetrics(SM_CXSMICON) }
}

/// ReadDarkTaskbarValue; an older Windows has no such choice.
pub(super) fn dark_taskbar() -> Option<bool> {
    let key = w!(r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize");
    let (mut light, mut size) = (0u32, 4);
    // SAFETY: the size is that of the number.
    unsafe {
        let to = Some(&mut light as *mut u32 as *mut _);
        RegGetValueW(HKEY_CURRENT_USER, key, w!("SystemUsesLightTheme"), RRF_RT_REG_DWORD, None, to, Some(&mut size))
    }
    .ok()
    .ok()?;
    Some(light == 0)
}

/// CreateThumbIcon: one of our icons as white or as black as the words of the
/// taskbar. Whoever asks for it destroys it.
pub(super) fn mask_icon(name: &str, side: i32, dark: Option<bool>) -> Option<HICON> {
    let mut picture = Picture::empty(side);
    let ink = if dark == Some(false) { [0.; 3] } else { [1.; 3] };
    for (at, share) in opacity(name, side as u32)?.into_iter().enumerate() {
        picture.blend(at as i32 % side, at as i32 / side, ink, f32::from(share) / 255.);
    }
    picture.icon()
}

/// The icon near the clock. Whoever asks for it destroys it.
pub fn small_icon(badge: Badge, plain: bool) -> Option<HICON> {
    if let Some(dark) = dark_taskbar().filter(|_| plain) {
        return Picture::plain(side(), dark, badge)?.icon();
    }
    let mut picture = Picture::logo(side())?;
    if badge.count > 0 {
        picture.stamp(badge, true)?;
    }
    picture.icon()
}

/// MainWindow::updateTaskbarAndIconCounters: the number over the button of the
/// taskbar, or no number any more. COM has to be ready in this thread.
pub fn over_button(window: HWND, badge: Badge, about: &str) -> windows::core::Result<()> {
    // SAFETY: a plain question for the taskbar.
    let taskbar: ITaskbarList3 = unsafe { CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)? };
    let icon = (badge.count > 0).then(|| {
        let mut picture = Picture::empty(side());
        picture.stamp(badge, false)?;
        picture.icon()
    });
    // SAFETY: the taskbar has its own copy of the icon after the call.
    unsafe {
        let icon = icon.flatten();
        let done = taskbar.SetOverlayIcon(window, icon.unwrap_or_default(), &HSTRING::from(about));
        if let Some(icon) = icon {
            let _ = DestroyIcon(icon);
        }
        done
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_cut_to_what_fits() {
        assert_eq!([7, 99, 100, 1234].map(|count| words(count, true)), ["7", "99", "..0", "..4"]);
        assert_eq!([7, 99, 100, 1234].map(|count| words(count, false)), ["7", "99", "99+", "99+"]);
    }

    #[test]
    fn the_plain_icon_follows_the_taskbar() {
        let picture = |dark, count| Picture::plain(16, dark, Badge { count, muted: false }).unwrap().pixels;
        let at = |pixels: &[u8], x: usize, y: usize| pixels[(y * 16 + x) * 4..][..4].to_vec();
        let (dark, light) = (picture(true, 0), picture(false, 0));
        // The wing, and the corner without anything
        assert_eq!(at(&dark, 12, 4), [255; 4]);
        assert_eq!(at(&light, 12, 4)[..3], [0; 3]);
        assert_eq!((at(&dark, 0, 0)[3], at(&dark, 3, 12)[3]), (0, 0));
        // The dot lies beside the plane.
        let told = picture(true, 3);
        assert_eq!((at(&told, 3, 12)[3], at(&told, 12, 4)), (255, vec![255; 4]));
    }

    #[test]
    fn the_badge_is_in_the_corner_and_the_icon_stays() {
        for size in [16, 20, 24, 32, 40] {
            let logo = Picture::logo(size).unwrap();
            for count in [3, 42, 250] {
                let badge = Badge { count, muted: count == 42 };
                let ground = blue_first(if badge.muted { "trayCounterBgMute" } else { "trayCounterBg" });
                let mut picture = Picture::logo(size).unwrap();
                picture.stamp(badge, true).unwrap();
                let pixel = |picture: &Picture, x: i32, y: i32| {
                    let at = ((y * size + x) * 4) as usize;
                    <[u8; 4]>::try_from(&picture.pixels[at..at + 4]).unwrap()
                };
                // The first row is the icon alone, the badge has its colour and digits in it.
                assert!((0..size).all(|x| pixel(&picture, x, 0) == pixel(&logo, x, 0)));
                let near = |x, y, color: [f32; 3]| {
                    let [colors @ .., a] = pixel(&picture, x, y);
                    a > 250 && colors.iter().zip(color).all(|(is, meant)| (*is as f32 / 255. - meant).abs() < 0.2)
                };
                let spots = || (0..size).flat_map(|y| (0..size).map(move |x| (x, y)));
                assert!(spots().filter(|(x, y)| near(*x, *y, ground)).count() as i32 > size);
                assert!(spots().any(|(x, y)| x > size / 3 && y > size / 3 && near(x, y, [1.; 3])), "{size} {count}");
                let mut alone = Picture::empty(size);
                alone.stamp(badge, false).unwrap();
                assert!(alone.pixels.chunks(4).any(|pixel| pixel[3] > 250) && alone.pixels[3] == 0);
                for (name, picture) in [("small", &picture), ("over", &alone)] {
                    // For the eyes: the folder is named by whoever wants to look.
                    let Some(folder) = std::env::var_os("RUSTGRAM_TEST_BADGES") else { continue };
                    let pixels = picture.pixels.chunks(4).flat_map(|p| [p[2], p[1], p[0], p[3]]).collect();
                    let image = image::RgbaImage::from_raw(size as u32, size as u32, pixels).unwrap();
                    image.save(std::path::Path::new(&folder).join(format!("{name}-{size}-{count}.png"))).unwrap();
                }
            }
            let icon = logo.icon().unwrap();
            // SAFETY: the test has made this icon itself.
            unsafe { DestroyIcon(icon) }.unwrap();
        }
    }
}
