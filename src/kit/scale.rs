//! How large everything is, whatever Windows says about the screen.
//!
//! GPUI has no number for this, but every window of it learns the scale of its
//! screen from the message WM_DPICHANGED. A scale of one's own is told to the
//! windows of the program in the same way, so that text and pictures are drawn
//! anew for it and stay sharp.

use crate::app::hidden;
use gpui::{AnyWindowHandle, App, AsyncApp, PlatformDisplay, Window};
use std::{
    rc::Rc,
    sync::atomic::{AtomicU32, Ordering},
};
use windows::Win32::{
    Foundation::{HWND, LPARAM, RECT, WPARAM},
    Graphics::Gdi::{GetMonitorInfoW, HMONITOR, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow},
    UI::{
        HiDpi::{GetDpiForMonitor, GetDpiForWindow, MDT_EFFECTIVE_DPI},
        WindowsAndMessaging::{
            GetClientRect, GetWindowRect, IsIconic, IsZoomed, SIZE_MAXIMIZED, SIZE_RESTORED, SendMessageW, WM_DPICHANGED,
            WM_SIZE,
        },
    },
};

/// Dots in an inch of a screen at 100 %
const USUAL: u32 = 96;
/// The percents that can be chosen, one in every `STEP` of them
pub const LEAST: u32 = 100;
pub const MOST: u32 = 300;
pub const STEP: u32 = 5;

/// The scale for all the windows of the program, or zero for that of Windows
static CHOSEN: AtomicU32 = AtomicU32::new(0);

/// Only what the slider can choose is taken: the settings may be edited by hand.
pub fn known(percent: u32) -> Option<u32> {
    ((LEAST..=MOST).contains(&percent) && percent.is_multiple_of(STEP)).then_some(percent)
}

/// Before the first window opens
pub fn start(percent: Option<u32>) {
    CHOSEN.store(percent.unwrap_or(0), Ordering::Relaxed);
}

/// The dots in an inch for a scale. Windows tells whole ones.
fn dots(percent: u32) -> u32 {
    (percent * USUAL + 50) / 100
}

fn chosen() -> Option<u32> {
    Some(CHOSEN.load(Ordering::Relaxed)).filter(|percent| *percent > 0).map(dots)
}

fn dots_of(hwnd: HWND) -> u32 {
    // SAFETY: a stale handle gives zero.
    chosen().unwrap_or_else(|| unsafe { GetDpiForWindow(hwnd) }.max(USUAL))
}

/// How many dots of the screen one of ours takes in a window
pub fn of(handle: isize) -> f32 {
    dots_of(HWND(handle as *mut _)) as f32 / USUAL as f32
}

/// How much larger things are than Windows would have them on a screen
pub fn against(display: &Rc<dyn PlatformDisplay>) -> f32 {
    let Some(chosen) = chosen() else { return 1. };
    let (mut across, mut down) = (0, 0);
    let monitor = HMONITOR(u64::from(display.id()) as _);
    // SAFETY: a stale handle is an error, and then the numbers stay zero.
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down) };
    chosen as f32 / across.max(USUAL) as f32
}

/// Is called when a window is drawn: a new one, or one that has come to
/// another screen, gets the scale that was chosen.
pub fn keep(window: &Window, cx: &mut App) {
    let Some(handle) = hidden::handle(window) else { return };
    if (of(handle) - window.scale_factor()).abs() > 0.001 {
        let window = window.window_handle();
        cx.spawn(async move |cx| tell(window, false, cx)).detach();
    }
}

/// Another scale for all the windows at once. They grow and shrink with it.
pub fn change(percent: Option<u32>, cx: &mut App) {
    cx.spawn(async move |cx| {
        start(percent);
        for window in cx.update(|cx| cx.windows()) {
            tell(window, true, cx);
        }
    })
    .detach();
}

/// GPUI must not be busy: it hears about the new scale at once.
fn tell(window: AnyWindowHandle, grow: bool, cx: &mut AsyncApp) {
    let now = window.update(cx, |_, window, _| (hidden::handle(window), window.scale_factor()));
    let Ok((Some(handle), was)) = now else { return };
    let hwnd = HWND(handle as *mut _);
    let dots = dots_of(hwnd);
    let by = of(handle) / was;
    if (by - 1.).abs() < 0.001 {
        return;
    }
    // SAFETY: the messages are handled before `SendMessageW` returns, so the
    // rectangle outlives it. Stale handles only make the calls fail.
    unsafe {
        let mut rect = RECT::default();
        // A minimized window has no size, and is told when it is drawn again.
        if IsIconic(hwnd).as_bool() || GetWindowRect(hwnd, &mut rect).is_err() {
            return;
        }
        if grow {
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let known = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool();
            // A hidden window must not come to a screen.
            rect = grown(rect, by, (known && !hidden::on()).then_some(info.rcWork));
        }
        let place = LPARAM(&raw const rect as isize);
        SendMessageW(hwnd, WM_DPICHANGED, Some(WPARAM((dots | dots << 16) as usize)), Some(place));
        // A window that keeps its size has another one in our dots, and
        // Windows says nothing of that.
        let mut inner = RECT::default();
        if GetClientRect(hwnd, &mut inner).is_ok() {
            let kind = if IsZoomed(hwnd).as_bool() { SIZE_MAXIMIZED } else { SIZE_RESTORED };
            let size = LPARAM((inner.right | inner.bottom << 16) as isize);
            SendMessageW(hwnd, WM_SIZE, Some(WPARAM(kind as usize)), Some(size));
        }
    }
}

/// A window grows around its middle, but not beyond the screen.
fn grown(rect: RECT, by: f32, screen: Option<RECT>) -> RECT {
    let side = |from: i32, to: i32, least: i32, most: i32| {
        let long = (((to - from) as f32 * by).round() as i32).min(most - least);
        let from = (from + (to - from - long) / 2).clamp(least, most - long);
        (from, from + long)
    };
    let screen = screen.unwrap_or(RECT { left: -100_000, top: -100_000, right: 100_000, bottom: 100_000 });
    let (left, right) = side(rect.left, rect.right, screen.left, screen.right);
    let (top, bottom) = side(rect.top, rect.bottom, screen.top, screen.bottom);
    RECT { left, top, right, bottom }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_chosen_is_taken() {
        assert_eq!([100, 125, 300].map(known), [Some(100), Some(125), Some(300)]);
        assert_eq!([0, 95, 101, 305, u32::MAX].map(known), [None; 5]);
        assert_eq!([100, 110, 125, 150, 300].map(dots), [96, 106, 120, 144, 288]);
    }

    #[test]
    fn a_window_stays_on_its_screen() {
        let rect = |[left, top, right, bottom]: [i32; 4]| RECT { left, top, right, bottom };
        let screen = Some(rect([0, 0, 1920, 1040]));
        assert_eq!(grown(rect([500, 200, 900, 400]), 2., screen), rect([300, 100, 1100, 500]));
        assert_eq!(grown(rect([1500, 600, 1900, 1000]), 1.5, screen), rect([1320, 440, 1920, 1040]));
        assert_eq!(grown(rect([100, 0, 1900, 1040]), 3., screen), rect([0, 0, 1920, 1040]));
        assert_eq!(grown(rect([-30000, -30000, -29000, -29000]), 1.5, None), rect([-30250, -30250, -28750, -28750]));
    }
}
