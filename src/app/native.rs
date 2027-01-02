//! The messages of Windows to a window that GPUI has no use for, and the
//! frame that Windows draws itself when the user wants it.

use crate::{
    app::{hidden, lock, taskbar, tray},
    kit::theme,
};
use gpui::{App, Window};
use std::sync::{
    LazyLock,
    atomic::{AtomicBool, Ordering::Relaxed},
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::{
                ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITORINFO,
                MonitorFromRect, MonitorFromWindow,
            },
        },
        UI::{
            HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow},
            Input::KeyboardAndMouse::ReleaseCapture,
            Shell::{DefSubclassProc, GetWindowSubclass, RemoveWindowSubclass, SetWindowSubclass, THBN_CLICKED},
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, w},
};

/// The number of this listener among others of the same window
const OURS: usize = 1;

/// What the listener remembers of its window: whether Windows draws the frame,
/// and whether that one is dark
const FRAME: usize = 1;
const DARK: usize = 2;

static FRAMED: AtomicBool = AtomicBool::new(false);

/// nativeWindowFrame: whether Windows draws the frames of our windows
pub fn framed() -> bool {
    FRAMED.load(Relaxed)
}

pub fn set_framed(on: bool) {
    FRAMED.store(on, Relaxed);
}

fn told(window: HWND) -> Option<usize> {
    let mut data = 0;
    // SAFETY: a question about the listener of this very function; any window will do.
    unsafe { GetWindowSubclass(window, Some(on_message), OURS, Some(&mut data)) }.as_bool().then_some(data)
}

/// Gives a window the frame that is wanted now. It is asked with every picture.
pub fn keep_frame(window: &Window, cx: &App) {
    let Some(handle) = hidden::handle(window) else { return };
    let wanted = if !framed() { 0 } else if theme::c("windowBg").l < 0.5 { FRAME | DARK } else { FRAME };
    if told(HWND(handle as *mut _)).is_some_and(|told| told != wanted) {
        // Windows answers at once, when GPUI must not be busy.
        cx.spawn(async move |_| frame(HWND(handle as *mut _), wanted)).detach();
    }
}

/// Where a window has to be so that what is drawn in it stays where it is
fn around(client: RECT, style: u32, looks: u32, dpi: u32, framed: bool) -> RECT {
    let mut whole = client;
    // SAFETY: plain arithmetic of Windows.
    let _ = unsafe {
        AdjustWindowRectExForDpi(&mut whole, WINDOW_STYLE(style), false, WINDOW_EX_STYLE(looks), dpi)
    };
    if !framed {
        // GPUI draws up to the upper edge.
        whole.top = client.top;
    }
    whole
}

fn frame(window: HWND, wanted: usize) {
    let Some(old) = told(window).filter(|old| *old != wanted) else { return };
    // SAFETY: plain calls about a window of this thread, and one that is gone
    // is an error. All pointers are to values that live longer than the calls.
    unsafe {
        let _ = SetWindowSubclass(window, Some(on_message), OURS, wanted);
        if wanted & FRAME != 0 {
            let dark = BOOL::from(wanted & DARK != 0);
            let size = size_of::<BOOL>() as u32;
            let _ = DwmSetWindowAttribute(window, DWMWA_USE_IMMERSIVE_DARK_MODE, (&raw const dark).cast(), size);
        }
        if (old ^ wanted) & FRAME == 0 {
            // validateWindowTheme: the title is only painted anew with this.
            let active = usize::from(GetForegroundWindow() == window);
            SendMessageW(window, WM_NCACTIVATE, Some(WPARAM(1 - active)), Some(LPARAM(0)));
            SendMessageW(window, WM_NCACTIVATE, Some(WPARAM(active)), Some(LPARAM(0)));
            return;
        }
        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        let looks = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32;
        let (mut client, mut corner) = (RECT::default(), POINT::default());
        let _ = GetClientRect(window, &mut client);
        let _ = ClientToScreen(window, &mut corner);
        (client.left, client.top) = (corner.x, corner.y);
        (client.right, client.bottom) = (client.right + corner.x, client.bottom + corner.y);
        let mut whole = around(client, style, looks, GetDpiForWindow(window), wanted & FRAME != 0);
        // The title must not be above the screen, where no mouse reaches it.
        let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(MonitorFromRect(&whole, MONITOR_DEFAULTTONULL), &mut about).as_bool() {
            let down = (about.rcWork.top - whole.top).max(0);
            (whole.top, whole.bottom) = (whole.top + down, whole.bottom + down);
        }
        let mut flags = SWP_FRAMECHANGED | SWP_NOACTIVATE | SWP_NOZORDER;
        let usual = style & WS_THICKFRAME.0 != 0 && !IsZoomed(window).as_bool() && !IsIconic(window).as_bool();
        if !usual {
            flags |= SWP_NOMOVE | SWP_NOSIZE;
        }
        let size = (whole.right - whole.left, whole.bottom - whole.top);
        let _ = SetWindowPos(window, None, whole.left, whole.top, size.0, size.1, flags);
    }
}

/// Where a window lies on its screen, and that screen; none if it is as large
/// as that. All of it is in pixels.
fn lies(window: HWND) -> Option<(RECT, RECT, RECT)> {
    let (mut whole, mut client, mut corner) = (RECT::default(), RECT::default(), POINT::default());
    let mut about = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: questions about a window; one that is gone is an error.
    unsafe {
        let style = GetWindowLongPtrW(window, GWL_STYLE) as u32;
        if style & WS_THICKFRAME.0 == 0 || IsZoomed(window).as_bool() || IsIconic(window).as_bool() {
            return None;
        }
        GetWindowRect(window, &mut whole).ok()?;
        GetClientRect(window, &mut client).ok()?;
        ClientToScreen(window, &mut corner).ok().ok()?;
        GetMonitorInfoW(MonitorFromWindow(window, MONITOR_DEFAULTTONEAREST), &mut about).ok().ok()?;
    }
    (client.left, client.right) = (corner.x, client.right + corner.x);
    Some((whole, client, about.rcWork))
}

/// By how much a window gets wider, and how far it goes to the left for that.
/// It rather stays where it is: canExtendNoMove, tryToExtendWidthBy.
fn growth([left, right]: [i32; 2], screen: [i32; 2], ways: [i32; 2]) -> Option<(i32, i32)> {
    if let Some(by) = ways.into_iter().find(|by| right + by <= screen[1]) {
        return Some((by, 0));
    }
    let by = ways[1].min((screen[1] - screen[0]) - (right - left));
    (by > 0).then_some((by, right + by - screen[1]))
}

fn put(window: HWND, [left, top, width, height]: [i32; 4], cx: &App) {
    let window = window.0 as isize;
    // Windows answers at once, when GPUI must not be busy.
    cx.spawn(async move |_| {
        let flags = SWP_NOACTIVATE | SWP_NOZORDER;
        // SAFETY: a window that is gone is an error, nothing more.
        let _ = unsafe { SetWindowPos(HWND(window as *mut _), None, left, top, width, height, flags) };
    })
    .detach();
}

/// Windows moves the window with the mouse, whose button is down, as if it
/// had been pressed on the title: startSystemMove.
pub fn drag(window: &Window, cx: &App) {
    let Some(window) = hidden::handle(window).filter(|_| !hidden::on()) else { return };
    // Windows answers at once, when GPUI must not be busy.
    cx.spawn(async move |_| {
        // SAFETY: the mouse is this thread's own, and a window that is gone is an error.
        unsafe {
            let _ = ReleaseCapture();
            let way = WPARAM(SC_MOVE as usize | HTCAPTION as usize);
            let _ = PostMessageW(Some(HWND(window as *mut _)), WM_SYSCOMMAND, way, LPARAM(0));
        }
    })
    .detach();
}

/// Makes a window wider in the best of two ways, and tells by how much.
pub fn widen(window: &Window, ways: [f32; 2], cx: &App) -> Option<f32> {
    let handle = HWND(hidden::handle(window)? as *mut _);
    let (whole, client, screen) = lies(handle)?;
    let scale = window.scale_factor();
    let ways = ways.map(|way| (way * scale).round() as i32);
    let (by, aside) = growth([client.left, client.right], [screen.left, screen.right], ways)?;
    let size = (whole.right - whole.left + by, whole.bottom - whole.top);
    put(handle, [whole.left - aside, whole.top, size.0, size.1], cx);
    Some(by as f32 / scale)
}

pub fn narrow(window: &Window, by: f32, cx: &App) {
    let Some(handle) = hidden::handle(window).map(|handle| HWND(handle as *mut _)) else { return };
    if let Some((whole, ..)) = lies(handle) {
        let width = whole.right - whole.left - (by * window.scale_factor()).round() as i32;
        put(handle, [whole.left, whole.top, width, whole.bottom - whole.top], cx);
    }
}

/// Hears the messages of a window before GPUI does, until the window is gone.
pub fn listen(window: &Window) {
    let Some(handle) = hidden::handle(window) else { return };
    // SAFETY: GPUI makes its windows on this thread, and the function is there
    // as long as the program. It takes itself away with the window.
    let _ = unsafe { SetWindowSubclass(HWND(handle as *mut _), Some(on_message), OURS, 0) };
}

/// SAFETY: Windows calls it with a window of ours on the thread of that
/// window, and only as `listen` has asked for. GPUI may be in the middle of
/// something, so nothing here looks at its state.
unsafe extern "system" fn on_message(
    window: HWND,
    message: u32,
    w: WPARAM,
    l: LPARAM,
    id: usize,
    told: usize,
) -> LRESULT {
    static MADE: LazyLock<u32> =
        // SAFETY: the name is static.
        LazyLock::new(|| unsafe { RegisterWindowMessageW(w!("TaskbarButtonCreated")) });
    let (low, high) = ((w.0 & 0xFFFF) as u16, (w.0 >> 16 & 0xFFFF) as u32);
    match message {
        WM_COMMAND if high == THBN_CLICKED => {
            tray::press(low);
            return LRESULT(0);
        }
        // GPUI takes the whole window for itself, and Windows its frame.
        // SAFETY: the same arguments.
        WM_NCCALCSIZE if told & FRAME != 0 => return unsafe { DefWindowProcW(window, message, w, l) },
        WM_NCHITTEST if told & FRAME != 0 => {
            // SAFETY: as above.
            let there = unsafe { DefWindowProcW(window, message, w, l) };
            if there.0 != HTCLIENT as isize {
                return there;
            }
            // SAFETY: as above.
            let ours = unsafe { DefSubclassProc(window, message, w, l) };
            // For GPUI the upper edge of the window begins under the title.
            return if [HTTOP, HTTOPLEFT, HTTOPRIGHT].contains(&(ours.0 as u32)) { there } else { ours };
        }
        WM_DWMSENDICONICTHUMBNAIL if lock::on() => {
            let size = ((l.0 >> 16 & 0xFFFF) as u32, (l.0 & 0xFFFF) as u32);
            if taskbar::give_cover(window, Some(size)) {
                return LRESULT(0);
            }
        }
        WM_DWMSENDICONICLIVEPREVIEWBITMAP if lock::on() && taskbar::give_cover(window, None) => return LRESULT(0),
        // SAFETY: this listener, which is not needed any more.
        WM_NCDESTROY => _ = unsafe { RemoveWindowSubclass(window, Some(on_message), id) },
        // The other windows have buttons too, and nothing is put on those.
        _ if message != 0 && message == *MADE && tray::is_main(window) => taskbar::button_made(),
        _ => {}
    }
    // SAFETY: the same arguments.
    unsafe { DefSubclassProc(window, message, w, l) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;

    /// A window like those of GPUI, which is never shown: nothing but Windows
    /// draws it, and it takes the title for itself when it is not listened to.
    unsafe extern "system" fn bare(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        match message {
            WM_NCCALCSIZE => LRESULT(0),
            WM_NCHITTEST => LRESULT(HTTOP as isize),
            // SAFETY: the same arguments.
            _ => unsafe { DefWindowProcW(window, message, w, l) },
        }
    }

    #[test]
    fn a_window_grows_where_it_is_if_it_can() {
        let screen = [0, 1920];
        assert_eq!(growth([100, 900], screen, [392, 292]), Some((392, 0)));
        assert_eq!(growth([700, 1600], screen, [392, 292]), Some((292, 0)));
        // It has to go to the left.
        assert_eq!(growth([1000, 1900], screen, [392, 292]), Some((292, 272)));
        // There is hardly any room, or none.
        assert_eq!(growth([0, 1900], screen, [392, 292]), Some((20, 0)));
        assert_eq!(growth([0, 1920], screen, [392, 292]), None);
    }

    #[test]
    fn windows_draws_the_frame_when_it_is_told_to() {
        // SAFETY: the window belongs to the thread of the test.
        unsafe {
            let module = GetModuleHandleW(None).unwrap();
            let name = w!("RustgramFrameTest");
            let class = WNDCLASSW {
                lpfnWndProc: Some(bare),
                hInstance: module.into(),
                lpszClassName: name,
                ..Default::default()
            };
            RegisterClassW(&class);
            let (style, here) = (WS_OVERLAPPEDWINDOW, Some(module.into()));
            let window =
                CreateWindowExW(WINDOW_EX_STYLE(0), name, name, style, 300, 300, 600, 500, None, None, here, None).unwrap();
            let client = || {
                let (mut client, mut at) = (RECT::default(), POINT::default());
                GetClientRect(window, &mut client).unwrap();
                let _ = ClientToScreen(window, &mut at);
                (at.x, at.y, client.right, client.bottom)
            };
            let hit = |x: i32, y: i32| {
                let at = LPARAM(((y << 16) | (x & 0xFFFF)) as isize);
                SendMessageW(window, WM_NCHITTEST, None, Some(at)).0 as u32
            };
            // Nobody listens to this one.
            frame(window, FRAME);
            assert_eq!((told(window), client()), (None, (300, 300, 600, 500)));
            assert!(SetWindowSubclass(window, Some(on_message), OURS, 0).as_bool());
            frame(window, FRAME | DARK);
            // What is drawn in it stays where it was, and the title is above it.
            assert_eq!((told(window), client()), (Some(FRAME | DARK), (300, 300, 600, 500)));
            assert_eq!((hit(500, 285), hit(500, 302), hit(500, 500)), (HTCAPTION, HTCLIENT, HTCLIENT));
            frame(window, 0);
            assert_eq!((told(window), hit(500, 302)), (Some(0), HTTOP));
            DestroyWindow(window).unwrap();
        }
    }
}
