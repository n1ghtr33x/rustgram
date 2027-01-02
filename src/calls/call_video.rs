//! The pictures of a video call: from the camera, the screen or a window to the
//! library, and from there to the program.

use crate::kit::lang::{say, t};
use crate::{calls::call_sound::Running, calls::computer_sound::Whose, media::record};
use anyhow::{Context as _, Result, ensure};
use gpui::RenderImage;
use image::{RgbImage, RgbaImage, imageops};
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, Write},
    sync::{
        Arc, Condvar, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::Sender;
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, POINT, RECT},
        Graphics::{Dwm::*, Gdi::*},
        Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
        UI::WindowsAndMessaging::*,
    },
    core::BOOL,
};

/// The longer and the shorter side at most
const CAMERA: (u32, u32) = (1280, 720);
const SCREEN: (u32, u32) = (1920, 1080);

/// Full brightness for each pixel, then two colours for each four: I420.
#[derive(Clone, Debug, PartialEq)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    /// Degrees clockwise until it is upright
    pub turn: u32,
    pub data: Vec<u8>,
}

fn length(width: u32, height: u32) -> usize {
    let (w, h) = (width as usize, height as usize);
    w * h + 2 * w.div_ceil(2) * h.div_ceil(2)
}

/// An even size that is not larger than `most` and has the same shape.
fn fit((width, height): (u32, u32), most: (u32, u32)) -> (u32, u32) {
    let (long, short) = (width.max(height).max(1) as f32, width.min(height).max(1) as f32);
    let scale = (most.0 as f32 / long).min(most.1 as f32 / short).min(1.);
    let even = |side: u32| ((side as f32 * scale / 2.).round() as u32 * 2).max(2);
    (even(width), even(height))
}

impl Picture {
    /// `pixel` gives red, green and blue. Both sides must be even.
    fn new(width: u32, height: u32, pixel: impl Fn(usize, usize) -> [i32; 3]) -> Self {
        let (w, h) = (width as usize, height as usize);
        let mut data = vec![0; length(width, height)];
        let (bright, colours) = data.split_at_mut(w * h);
        let (blue, red) = colours.split_at_mut(w / 2 * (h / 2));
        for y in (0..h).step_by(2) {
            for x in (0..w).step_by(2) {
                let mut sum = [0; 3];
                for (x, y) in [(x, y), (x + 1, y), (x, y + 1), (x + 1, y + 1)] {
                    let [r, g, b] = pixel(x, y);
                    bright[y * w + x] = (((66 * r + 129 * g + 25 * b + 128) >> 8) + 16) as u8;
                    sum = [sum[0] + r, sum[1] + g, sum[2] + b];
                }
                let [r, g, b] = sum;
                let at = y / 2 * (w / 2) + x / 2;
                blue[at] = (((-38 * r - 74 * g + 112 * b + 512) >> 10) + 128) as u8;
                red[at] = (((112 * r - 94 * g - 18 * b + 512) >> 10) + 128) as u8;
            }
        }
        Self { width, height, turn: 0, data }
    }

    fn from_rgb(image: &RgbImage) -> Self {
        let size = fit(image.dimensions(), CAMERA);
        let smaller = (size != image.dimensions()).then(|| imageops::thumbnail(image, size.0, size.1));
        let image = smaller.as_ref().unwrap_or(image);
        let (row, data) = (size.0 as usize * 3, image.as_raw());
        Self::new(size.0, size.1, |x, y| {
            let at = y * row + x * 3;
            [data[at] as i32, data[at + 1] as i32, data[at + 2] as i32]
        })
    }

    /// Every second point of it
    pub fn half(&self) -> Self {
        let (w, h) = (self.width as usize, self.height as usize);
        let (width, height) = (w / 2, h / 2);
        let (bright, colours) = self.data.split_at(w * h);
        let (blue, red) = colours.split_at(w.div_ceil(2) * h.div_ceil(2));
        let thin = |from: &[u8], row: usize, (width, height): (usize, usize)| -> Vec<u8> {
            (0..height).flat_map(|y| (0..width).map(move |x| from[(y * row + x) * 2])).collect()
        };
        // `y * row * 2` is the row before the next one.
        let rows = (width.div_ceil(2), height.div_ceil(2));
        let mut data = thin(bright, w, (width, height));
        data.extend(thin(blue, w.div_ceil(2), rows));
        data.extend(thin(red, w.div_ceil(2), rows));
        Self { width: width as u32, height: height as u32, turn: self.turn, data }
    }

    /// Upright, in the order of colours that GPUI takes. The own picture is
    /// shown as in a mirror.
    pub fn bgra(&self, mirrored: bool) -> RgbaImage {
        let (w, h) = (self.width as usize, self.height as usize);
        let half = w.div_ceil(2);
        let (bright, colours) = self.data.split_at(w * h);
        let (blue, red) = colours.split_at(half * h.div_ceil(2));
        let mut out = vec![255; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let light = 298 * (bright[y * w + x] as i32 - 16) + 128;
                let at = y / 2 * half + x / 2;
                let (u, v) = (blue[at] as i32 - 128, red[at] as i32 - 128);
                let to = (y * w + if mirrored { w - 1 - x } else { x }) * 4;
                out[to] = ((light + 516 * u) >> 8).clamp(0, 255) as u8;
                out[to + 1] = ((light - 100 * u - 208 * v) >> 8).clamp(0, 255) as u8;
                out[to + 2] = ((light + 409 * v) >> 8).clamp(0, 255) as u8;
            }
        }
        let image = RgbaImage::from_raw(self.width, self.height, out).expect("four bytes for each");
        match self.turn {
            90 => imageops::rotate90(&image),
            180 => imageops::rotate180(&image),
            270 => imageops::rotate270(&image),
            _ => image,
        }
    }

    pub fn image(&self, mirrored: bool) -> Arc<RenderImage> {
        crate::media::motion::opaque_bgra(self.bgra(mirrored))
    }

    /// Four colours, a different one in each corner, and something that moves.
    pub fn sample((width, height): (u32, u32), step: usize) -> Self {
        Self::new(width, height, |x, y| {
            if (x + step * 8) % width as usize <= 8 {
                return [128; 3];
            }
            match (x < width as usize / 2, y < height as usize / 2) {
                (true, true) => [200, 30, 30],
                (false, true) => [30, 200, 30],
                (true, false) => [30, 30, 200],
                (false, false) => [220, 220, 220],
            }
        })
    }
}

// ---- Between the helper and the program ----

/// What the helper tells. A picture is a line about it and then its bytes.
pub enum Event {
    Message(Value),
    /// The name of its film: one of a group, or `OWN` or `THEIRS`
    Picture(String, Picture),
}

pub const OWN: &str = "own";
/// The only film of the other side
pub const THEIRS: &str = "";

pub fn read_event(input: &mut impl BufRead) -> Result<Option<Event>> {
    let mut line = String::new();
    if input.read_line(&mut line)? == 0 {
        return Ok(None);
    }
    let message: Value = serde_json::from_str(&line)?;
    let Some(about) = message.get("picture") else { return Ok(Some(Event::Message(message))) };
    let number = |name: &str| about[name].as_u64().unwrap_or(0) as u32;
    let (width, height) = (number("width"), number("height"));
    ensure!((1..=8192).contains(&width) && (1..=8192).contains(&height), "strange size");
    let mut data = vec![0; length(width, height)];
    input.read_exact(&mut data)?;
    let picture = Picture { width, height, turn: number("turn"), data };
    Ok(Some(Event::Picture(about["of"].as_str().unwrap_or(THEIRS).into(), picture)))
}

/// Only the newest pictures wait here; the pipe must never hold up the call.
#[derive(Default)]
pub struct Outlet {
    /// By the names of their films
    waiting: Mutex<HashMap<String, Picture>>,
    came: Condvar,
}

impl Outlet {
    pub fn start() -> Arc<Self> {
        let outlet = Arc::<Self>::default();
        let own = outlet.clone();
        thread::spawn(move || {
            loop {
                let mut waiting = own.waiting.lock().unwrap_or_else(PoisonError::into_inner);
                while waiting.is_empty() {
                    waiting = own.came.wait(waiting).unwrap_or_else(PoisonError::into_inner);
                }
                let ready = std::mem::take(&mut *waiting);
                drop(waiting);
                for (name, picture) in ready {
                    write(&mut std::io::stdout().lock(), &name, &picture);
                }
            }
        });
        outlet
    }

    pub fn put(&self, name: &str, picture: Picture) {
        self.waiting.lock().unwrap_or_else(PoisonError::into_inner).insert(name.into(), picture);
        self.came.notify_one();
    }

    /// A film among others is only sent as large as it can be seen.
    pub fn put_frame(&self, name: &str, frame: &ntgcalls::Frame, among: usize) {
        let about = &frame.frame_data;
        let (width, height) = (about.width as u32, about.height as u32);
        if width == 0 || height == 0 || frame.data.len() != length(width, height) {
            return;
        }
        use ntgcalls::VideoRotation::*;
        let turn = match about.rotation {
            VideoRotation90 => 90,
            VideoRotation180 => 180,
            VideoRotation270 => 270,
            _ => 0,
        };
        // The more films there are, the less of each is seen.
        let most = match among {
            0 | 1 => u32::MAX,
            2..=4 => 640,
            _ => 320,
        };
        let mut picture = Picture { width, height, turn, data: frame.data.clone() };
        while picture.width.max(picture.height) > most {
            picture = picture.half();
        }
        self.put(name, picture);
    }
}

fn write(out: &mut impl Write, name: &str, picture: &Picture) {
    let Picture { width, height, turn, data } = picture;
    let about = json!({ "picture": { "of": name, "width": width, "height": height, "turn": turn } });
    let _ = writeln!(out, "{about}").and_then(|()| out.write_all(data)).and_then(|()| out.flush());
}

// ---- Where pictures come from ----

/// The start of the names of sources
const WINDOW: &str = "window:";
const SCREENS: &str = "screen:";
pub const CAMERAS: &str = "camera:";

/// Sends pictures until it is dropped. `trouble` is told once, when it cannot
/// go on.
pub fn show(source: &str, sender: Sender<Picture>, trouble: impl FnOnce() + Send + 'static) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let running = Running::new(stop.clone());
    let source = source.to_string();
    thread::spawn(move || {
        let done = if let Some(id) = source.strip_prefix(CAMERAS) {
            film(id, &sender, &stop)
        } else if let Some(size) = source.strip_prefix("test:") {
            pretend(size, &sender, &stop)
        } else {
            watch(&source, &sender, &stop)
        };
        if let Err(error) = done {
            eprintln!("call: picture: {error:#}");
        }
        if !stop.load(Ordering::Relaxed) {
            trouble();
        }
    });
    running
}

fn film(id: &str, sender: &Sender<Picture>, stop: &AtomicBool) -> Result<()> {
    let mut camera = record::open_camera(Some(id).filter(|id| !id.is_empty()))?;
    while !stop.load(Ordering::Relaxed) {
        let Some((_, picture)) = camera.next_frame()? else { break };
        // A picture that comes too early is left out.
        let _ = sender.try_send(Picture::from_rgb(&picture));
    }
    Ok(())
}

/// For checks: `test:640x360`
fn pretend(size: &str, sender: &Sender<Picture>, stop: &AtomicBool) -> Result<()> {
    let (width, height) = size.split_once('x').context("no size")?;
    let size = (width.parse()?, height.parse()?);
    for step in 0.. {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let _ = sender.try_send(Picture::sample(size, step));
        thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}

/// A picture in memory that Windows can draw on
struct Canvas {
    dc: HDC,
    bitmap: HBITMAP,
    old: HGDIOBJ,
    bits: *const u8,
    size: (u32, u32),
}

impl Canvas {
    fn new(size: (u32, u32)) -> Result<Self> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: size.0 as i32,
            // From the top
            biHeight: -(size.1 as i32),
            biPlanes: 1,
            biBitCount: 32,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        // SAFETY: plain GDI calls; everything is given back in `drop`.
        unsafe {
            let mut bits = std::ptr::null_mut();
            let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0)?;
            let dc = CreateCompatibleDC(None);
            let old = SelectObject(dc, bitmap.into());
            SetStretchBltMode(dc, HALFTONE);
            Ok(Self { dc, bitmap, old, bits: bits.cast(), size })
        }
    }

    fn picture(&self) -> Picture {
        let (w, h) = (self.size.0 as usize, self.size.1 as usize);
        // SAFETY: the bitmap has four bytes for each pixel and lives as long as
        // `self`; Windows has finished drawing after `GdiFlush`.
        let data = unsafe {
            let _ = GdiFlush();
            std::slice::from_raw_parts(self.bits, w * h * 4)
        };
        Picture::new(self.size.0, self.size.1, |x, y| {
            let at = (y * w + x) * 4;
            [data[at + 2] as i32, data[at + 1] as i32, data[at] as i32]
        })
    }
}

impl Drop for Canvas {
    fn drop(&mut self) {
        // SAFETY: made in `new` and used by nobody else.
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(self.bitmap.into());
            let _ = DeleteDC(self.dc);
        }
    }
}

fn sides(rect: &RECT) -> (u32, u32) {
    ((rect.right - rect.left).max(0) as u32, (rect.bottom - rect.top).max(0) as u32)
}

/// Keeps a canvas of the wanted size.
fn canvas(kept: &mut Option<Canvas>, size: (u32, u32)) -> Result<&Canvas> {
    if kept.as_ref().is_none_or(|canvas| canvas.size != size) {
        *kept = Some(Canvas::new(size)?);
    }
    kept.as_ref().context("no canvas")
}

fn handle(source: &str) -> Option<HWND> {
    let number: isize = source.strip_prefix(WINDOW)?.parse().ok()?;
    Some(HWND(number as *mut _))
}

fn watch(source: &str, sender: &Sender<Picture>, stop: &AtomicBool) -> Result<()> {
    let window = handle(source);
    let (mut whole, mut small) = (None, None);
    while !stop.load(Ordering::Relaxed) {
        let began = Instant::now();
        let picture = match window {
            Some(window) => {
                // SAFETY: Windows checks the handle.
                let (there, away) = unsafe { (IsWindow(Some(window)), IsIconic(window)) };
                ensure!(there.as_bool(), "the window was closed");
                // One that is put away has nothing to show; the last picture stays.
                if away.as_bool() { None } else { window_picture(window, &mut whole, &mut small)? }
            }
            None => {
                let name = source.strip_prefix(SCREENS).context("an unknown source")?;
                let area = screens().into_iter().find(|(own, _)| own == name);
                Some(screen_picture(&area.context("the screen has gone")?.1, &mut small)?)
            }
        };
        if let Some(picture) = picture {
            let _ = sender.try_send(picture);
        }
        thread::sleep(Duration::from_millis(66).saturating_sub(began.elapsed()));
    }
    Ok(())
}

fn window_picture(
    window: HWND,
    whole: &mut Option<Canvas>,
    small: &mut Option<Canvas>,
) -> Result<Option<Picture>> {
    let mut rect = RECT::default();
    // SAFETY: the rectangle is ours, and the canvases live long enough.
    unsafe {
        GetWindowRect(window, &mut rect)?;
        let size = sides(&rect);
        if size.0 < 2 || size.1 < 2 {
            return Ok(None);
        }
        let from = canvas(whole, size)?;
        // 2 is PW_RENDERFULLCONTENT: windows drawn by the video card too
        if !PrintWindow(window, from.dc, PRINT_WINDOW_FLAGS(2)).as_bool() {
            return Ok(None);
        }
        let (w, h) = fit(size, SCREEN);
        let to = canvas(small, (w, h))?;
        let (fw, fh) = (size.0 as i32, size.1 as i32);
        ensure!(
            StretchBlt(to.dc, 0, 0, w as i32, h as i32, Some(from.dc), 0, 0, fw, fh, SRCCOPY).as_bool(),
            "the window cannot be copied"
        );
        Ok(Some(to.picture()))
    }
}

fn screen_picture(area: &RECT, small: &mut Option<Canvas>) -> Result<Picture> {
    let size = sides(area);
    let (w, h) = fit(size, SCREEN);
    let to = canvas(small, (w, h))?;
    // SAFETY: the screen is given back, and the canvas lives long enough.
    unsafe {
        let screen = GetDC(None);
        let (fw, fh) = (size.0 as i32, size.1 as i32);
        let done = StretchBlt(
            to.dc, 0, 0, w as i32, h as i32, Some(screen), area.left, area.top, fw, fh, SRCCOPY,
        );
        ReleaseDC(None, screen);
        // For example while Windows asks for the password
        ensure!(done.as_bool(), "the screen cannot be copied");
        draw_cursor(to, area, w as f32 / size.0.max(1) as f32);
    }
    Ok(to.picture())
}

/// One small picture of a screen or a window, for the list to choose from
pub fn still(source: &str) -> Option<Picture> {
    let (mut whole, mut small) = (None, None);
    let mut picture = match handle(source) {
        Some(window) => window_picture(window, &mut whole, &mut small).ok()??,
        None => {
            let name = source.strip_prefix(SCREENS)?;
            let (_, area) = screens().into_iter().find(|(own, _)| own == name)?;
            screen_picture(&area, &mut small).ok()?
        }
    };
    while picture.width.max(picture.height) > 640 {
        picture = picture.half();
    }
    Some(picture)
}

/// Windows leaves the cursor out of copies.
unsafe fn draw_cursor(to: &Canvas, area: &RECT, scale: f32) {
    let mut cursor = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    // SAFETY: the structures are ours, and the bitmaps of the icon are deleted.
    unsafe {
        if GetCursorInfo(&mut cursor).is_err() || cursor.flags != CURSOR_SHOWING {
            return;
        }
        let mut about = ICONINFO::default();
        let icon = HICON(cursor.hCursor.0);
        if GetIconInfo(icon, &mut about).is_err() {
            return;
        }
        let _ = DeleteObject(about.hbmMask.into());
        let _ = DeleteObject(about.hbmColor.into());
        let POINT { x, y } = cursor.ptScreenPos;
        let place = |at: i32, from: i32, spot: u32| ((at - from - spot as i32) as f32 * scale) as i32;
        let _ = DrawIconEx(
            to.dc,
            place(x, area.left, about.xHotspot),
            place(y, area.top, about.yHotspot),
            icon,
            0,
            0,
            0,
            None,
            DI_NORMAL,
        );
    }
}

/// The names of the screens for Windows and where they are
fn screens() -> Vec<(String, RECT)> {
    unsafe extern "system" fn add(monitor: HMONITOR, _: HDC, _: *mut RECT, list: LPARAM) -> BOOL {
        let mut about = MONITORINFOEXW::default();
        about.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `list` is the one below, which outlives the call.
        unsafe {
            if GetMonitorInfoW(monitor, (&raw mut about).cast()).as_bool() {
                let end = about.szDevice.iter().position(|c| *c == 0).unwrap_or(32);
                let name = String::from_utf16_lossy(&about.szDevice[..end]);
                (*(list.0 as *mut Vec<(String, RECT)>)).push((name, about.monitorInfo.rcMonitor));
            }
        }
        true.into()
    }
    let mut list = Vec::<(String, RECT)>::new();
    // SAFETY: the list outlives the call.
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(add), LPARAM(&raw mut list as isize));
    }
    list.sort_by_key(|(_, area)| (area.left, area.top));
    list
}

/// Windows as the taskbar would show them, without those of this program
fn windows() -> Vec<(String, String)> {
    unsafe extern "system" fn add(window: HWND, list: LPARAM) -> BOOL {
        // SAFETY: `list` is the one below; everything else is checked by Windows.
        unsafe {
            let mut process = 0;
            GetWindowThreadProcessId(window, Some(&mut process));
            let style = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
            let mut cloaked = 0u32;
            let _ = DwmGetWindowAttribute(window, DWMWA_CLOAKED, (&raw mut cloaked).cast(), 4);
            let shown = IsWindowVisible(window).as_bool()
                && !IsIconic(window).as_bool()
                && cloaked == 0
                && style & WS_EX_TOOLWINDOW.0 == 0
                && process != std::process::id();
            let mut title = [0; 200];
            let length = GetWindowTextW(window, &mut title) as usize;
            if shown && length > 0 {
                let title = String::from_utf16_lossy(&title[..length]);
                (*(list.0 as *mut Vec<(String, String)>))
                    .push((format!("{WINDOW}{}", window.0 as isize), title));
            }
        }
        true.into()
    }
    let mut list = Vec::<(String, String)>::new();
    // SAFETY: the list outlives the call.
    unsafe {
        let _ = EnumWindows(Some(add), LPARAM(&raw mut list as isize));
    }
    // The desktop itself is a window too.
    list.retain(|(_, title)| title != "Program Manager");
    list
}

/// Asks the helper to show something, and to pass on the sound that belongs to
/// it: of the program for a window, of all others for a screen.
pub fn show_message(source: &Option<String>, sound: bool) -> Value {
    let whose = source.as_deref().filter(|_| sound).and_then(|source| {
        let own = std::process::id();
        if source.starts_with(SCREENS) {
            return Some(Whose::AllBut(own));
        }
        let mut process = 0;
        // SAFETY: Windows checks the handle.
        unsafe { GetWindowThreadProcessId(handle(source)?, Some(&mut process)) };
        // The voices of the call come from here.
        (process != 0 && process != own).then_some(Whose::Only(process))
    });
    json!({ "show": source, "sound": whose.map(Whose::message) })
}

/// What can be shown: sources and their names, the screens first.
pub fn sources() -> [Vec<(String, String)>; 2] {
    let screens = screens();
    let alone = screens.len() == 1;
    let name = |(i, (name, area)): (usize, (String, RECT))| {
        let (w, h) = sides(&area);
        let title = if alone { t("own_entire_screen").into() } else { say("own_screen_2", &[("value", &(i + 1))]) };
        (format!("{SCREENS}{name}"), format!("{title}, {w}×{h}"))
    };
    [screens.into_iter().enumerate().map(name).collect(), windows()]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The colours in the middle of the four corners
    pub fn corners(image: &RgbaImage) -> [[u8; 3]; 4] {
        let (w, h) = image.dimensions();
        [(1, 1), (3, 1), (1, 3), (3, 3)].map(|(x, y)| {
            let [b, g, r, _] = image.get_pixel(w * x / 4, h * y / 4).0;
            [r, g, b]
        })
    }

    fn close(a: [[u8; 3]; 4], b: [[u8; 3]; 4]) -> bool {
        a.as_flattened().iter().zip(b.as_flattened()).all(|(a, b)| a.abs_diff(*b) < 6)
    }

    const RED: [u8; 3] = [200, 30, 30];
    const GREEN: [u8; 3] = [30, 200, 30];
    const BLUE: [u8; 3] = [30, 30, 200];
    const WHITE: [u8; 3] = [220; 3];

    #[test]
    fn colours_survive() {
        let mut picture = Picture::sample((64, 36), 1);
        assert!(close(corners(&picture.bgra(false)), [RED, GREEN, BLUE, WHITE]));
        assert!(close(corners(&picture.bgra(true)), [GREEN, RED, WHITE, BLUE]));
        let half = picture.half();
        assert_eq!((half.width, half.height, half.data.len()), (32, 18, length(32, 18)));
        assert!(close(corners(&half.bgra(false)), [RED, GREEN, BLUE, WHITE]));
        // A phone held upright
        picture.turn = 90;
        let turned = picture.bgra(false);
        assert_eq!(turned.dimensions(), (36, 64));
        assert!(close(corners(&turned), [BLUE, RED, WHITE, GREEN]));
        let rgb = RgbImage::from_pixel(3000, 1001, image::Rgb([200, 30, 30]));
        let small = Picture::from_rgb(&rgb);
        assert_eq!((small.width, small.height), (1280, 428));
        assert!(close(corners(&small.bgra(false)), [RED; 4]));
    }

    #[test]
    fn pictures_and_messages_share_a_pipe() {
        let picture = Picture::sample((48, 32), 0);
        let mut pipe = b"{\"state\":\"connected\"}\n".to_vec();
        write(&mut pipe, OWN, &picture);
        pipe.extend(b"{\"muted\":true}\n");
        let mut pipe = &pipe[..];
        let mut next = || read_event(&mut pipe).unwrap();
        assert!(matches!(next(), Some(Event::Message(m)) if m["state"] == "connected"));
        assert!(matches!(next(), Some(Event::Picture(name, got)) if name == OWN && got == picture));
        assert!(matches!(next(), Some(Event::Message(m)) if m["muted"] == true));
        assert!(next().is_none());
    }

    #[test]
    fn sizes_are_even_and_small_enough() {
        assert_eq!(fit((2560, 1440), SCREEN), (1920, 1080));
        assert_eq!(fit((1080, 2400), CAMERA), (576, 1280));
        assert_eq!(fit((641, 479), CAMERA).0 % 2, 0);
        assert_eq!(fit((1, 1), CAMERA), (2, 2));
        assert!(!screens().is_empty());
    }
}
