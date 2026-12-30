//! How large everything is, whatever Windows says about the screen.
//!
//! GPUI has no number for this, but every window of it learns the scale of its
//! screen from the message WM_DPICHANGED. A scale of one's own is told to the
//! windows of the program in the same way, so that text and pictures are drawn
//! anew for it and stay sharp.

use crate::app::{hidden, layout::SMALLEST, outside};
use gpui::{AnyWindowHandle, App, AsyncApp, PlatformDisplay, Window};
use std::{
    cell::RefCell,
    collections::HashMap,
    rc::Rc,
    sync::{
        Once,
        atomic::{AtomicU32, Ordering},
    },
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
/// kScaleMin and kScaleMax of style_core_scale.h, and the step of the slider
pub const LEAST: u32 = 50;
const MOST: u32 = 300;
pub const STEP: u32 = 5;

/// cConfigScale: percents for all the windows, or zero for those of Windows
static CHOSEN: AtomicU32 = AtomicU32::new(0);

/// How large a window is that the screen has cut off, and how large it would be in our dots
type Cut = ([i32; 2], [f32; 2]);

thread_local! {
    /// Such windows by their handles
    static CUT: RefCell<HashMap<isize, Cut>> = RefCell::default();
}

/// What makes no sense is the scale of Windows: the settings may be edited by hand.
pub fn known(percent: u32) -> Option<u32> {
    (LEAST..=MOST).contains(&percent).then_some(percent)
}

/// Before the first window opens. What the command line says goes before the
/// settings and is not written there.
pub fn start(percent: Option<u32>) {
    static BEGUN: Once = Once::new();
    BEGUN.call_once(|| choose(told(outside::words()).map_or(percent, known)));
}

/// Launcher::processArguments: `-scale 125`
pub const SCALE: &str = "-scale";
pub fn told(words: impl Iterator<Item = String>) -> Option<u32> {
    words.skip_while(|word| word != SCALE).nth(1).map(|percent| percent.parse().unwrap_or(0))
}

fn choose(percent: Option<u32>) {
    CHOSEN.store(percent.unwrap_or(0), Ordering::Relaxed);
}

/// What was chosen, if anything was
pub fn percent() -> Option<u32> {
    Some(CHOSEN.load(Ordering::Relaxed)).filter(|percent| *percent > 0)
}

/// devicePixelRatio: a hundred percents are two or three dots for one on a
/// screen of so many dots in an inch. RoundPreferFloor of Launcher::initHighDpi
fn ratio_of(dots: u32) -> u32 {
    ((dots + 24) / USUAL).clamp(1, 3)
}

pub fn ratio(window: &Window) -> u32 {
    // SAFETY: a stale handle gives zero.
    hidden::handle(window).map_or(1, |handle| ratio_of(unsafe { GetDpiForWindow(HWND(handle as *mut _)) }))
}

/// style::MaxScaleForRatio
pub fn most(ratio: u32) -> u32 {
    (MOST / ratio.max(1)).max(200)
}

/// The dots in an inch for a scale on a screen that has `screen` of them.
/// Windows tells whole ones.
fn dots(percent: u32, screen: u32) -> u32 {
    let ratio = ratio_of(screen);
    (percent.min(most(ratio)) * ratio * USUAL + 50) / 100
}

fn dots_of(hwnd: HWND) -> u32 {
    // SAFETY: a stale handle gives zero.
    let screen = unsafe { GetDpiForWindow(hwnd) }.max(USUAL);
    percent().map_or(screen, |percent| dots(percent, screen))
}

/// How many dots of the screen one of ours takes in a window
pub fn of(handle: isize) -> f32 {
    dots_of(HWND(handle as *mut _)) as f32 / USUAL as f32
}

/// How much larger things are than Windows would have them on a screen
pub fn against(display: &Rc<dyn PlatformDisplay>) -> f32 {
    let Some(chosen) = percent() else { return 1. };
    let (mut across, mut down) = (0, 0);
    let monitor = HMONITOR(u64::from(display.id()) as _);
    // SAFETY: a stale handle is an error, and then the numbers stay zero.
    let _ = unsafe { GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut across, &mut down) };
    let across = across.max(USUAL);
    dots(chosen, across) as f32 / across as f32
}

/// Whether not even the smallest window has room on its screen:
/// MainMenu::initResetScaleButton
pub fn too_large(window: &Window, cx: &App) -> bool {
    window.display(cx).is_some_and(|display| {
        let (room, by) = (display.visible_bounds().size, against(&display));
        room.width.as_f32() / by < SMALLEST.0 || room.height.as_f32() / by < SMALLEST.1
    })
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
        choose(percent);
        for window in cx.update(|cx| cx.windows()) {
            tell(window, true, cx);
        }
        // Where nothing has grown the settings still say what is chosen.
        cx.update(|cx| cx.refresh_windows());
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
        let (mut rect, mut wanted) = (RECT::default(), None);
        // A minimized window has no size, and is told when it is drawn again.
        if IsIconic(hwnd).as_bool() || GetWindowRect(hwnd, &mut rect).is_err() {
            return;
        }
        if grow {
            let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let known = GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut info).as_bool();
            // A smaller scale gives back what the screen had cut off, unless
            // the window has got another size since then.
            let long = long(&rect);
            let whole = CUT.with_borrow_mut(|cut| cut.remove(&handle)).filter(|(left, _)| *left == long);
            let points = whole.map_or(long.map(|n| n as f32 / was), |(_, points)| points);
            wanted = Some(points);
            let long = points.map(|n| (n * of(handle)).round() as i32);
            // A hidden window must not come to a screen.
            rect = grown(rect, long, (known && !hidden::on()).then_some(info.rcWork));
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
        // Windows itself lets no window be larger than all the screens.
        if let Some(points) = wanted
            && GetWindowRect(hwnd, &mut rect).is_ok()
            && long(&rect) != points.map(|n| (n * of(handle)).round() as i32)
        {
            CUT.with_borrow_mut(|cut| cut.insert(handle, (long(&rect), points)));
        }
    }
}

fn long(rect: &RECT) -> [i32; 2] {
    [rect.right - rect.left, rect.bottom - rect.top]
}

/// A window grows around its middle, but not beyond the screen.
fn grown(rect: RECT, [wide, high]: [i32; 2], screen: Option<RECT>) -> RECT {
    let side = |from: i32, to: i32, long: i32, least: i32, most: i32| {
        let long = long.min(most - least);
        let from = (from + (to - from - long) / 2).clamp(least, most - long);
        (from, from + long)
    };
    let screen = screen.unwrap_or(RECT { left: -100_000, top: -100_000, right: 100_000, bottom: 100_000 });
    let (left, right) = side(rect.left, rect.right, wide, screen.left, screen.right);
    let (top, bottom) = side(rect.top, rect.bottom, high, screen.top, screen.bottom);
    RECT { left, top, right, bottom }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_can_be_chosen_is_taken() {
        assert_eq!([50, 107, 300].map(known), [Some(50), Some(107), Some(300)]);
        assert_eq!([0, 45, 305, u32::MAX].map(known), [None; 4]);
        assert_eq!([50, 100, 110, 125, 300].map(|n| dots(n, 96)), [48, 96, 106, 120, 288]);
    }

    #[test]
    fn a_dense_screen_counts_from_two_dots() {
        // 175 % is two dots for one, 150 % is still one.
        for (screen, ratio, most) in [(96, 1, 300), (144, 1, 300), (168, 2, 200), (192, 2, 200), (288, 3, 200)] {
            assert_eq!((ratio_of(screen), super::most(ratio_of(screen))), (ratio, most), "{screen}");
        }
        assert_eq!([50, 100, 200, 300].map(|n| dots(n, 192)), [96, 192, 384, 384]);
    }

    #[test]
    fn the_command_line_goes_first() {
        let of = |line: &str| told(line.split(' ').map(String::from));
        assert_eq!(of("rustgram.exe -scale 150 --demo"), Some(150));
        assert_eq!(of("rustgram.exe --demo -scale much").map(known), Some(None));
        assert_eq!([of("rustgram.exe"), of("rustgram.exe -scale")], [None; 2]);
    }

    #[test]
    fn a_window_stays_on_its_screen() {
        let rect = |[left, top, right, bottom]: [i32; 4]| RECT { left, top, right, bottom };
        let screen = Some(rect([0, 0, 1920, 1040]));
        assert_eq!(grown(rect([500, 200, 900, 400]), [800, 400], screen), rect([300, 100, 1100, 500]));
        assert_eq!(grown(rect([1500, 600, 1900, 1000]), [600, 600], screen), rect([1320, 440, 1920, 1040]));
        assert_eq!(grown(rect([100, 0, 1900, 1040]), [5400, 3120], screen), rect([0, 0, 1920, 1040]));
        assert_eq!(grown(rect([-30000, -30000, -29000, -29000]), [1500, 1500], None), rect([-30250, -30250, -28750, -28750]));
    }
}
