//! Checks without anything on the screen. With `RUSTGRAM_HIDDEN=1` the window is
//! drawn as usual, but far away from all monitors, without the focus and
//! without a button on the taskbar.

use gpui::{App, ClipboardItem, Window};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use std::sync::LazyLock;
use windows::{
    Win32::{
        Foundation::{GlobalFree, HANDLE, HWND},
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardSequenceNumber, OpenClipboard, RegisterClipboardFormatW,
                SetClipboardData,
            },
            Memory::{GMEM_MOVEABLE, GMEM_ZEROINIT, GlobalAlloc, GlobalLock, GlobalUnlock},
        },
        UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, SWP_NOACTIVATE, SWP_NOZORDER, SWP_SHOWWINDOW,
            SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        },
    },
    core::PCWSTR,
};

pub fn on() -> bool {
    static ON: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("RUSTGRAM_HIDDEN").is_some_and(|value| value == "1"));
    *ON
}

/// Everything is copied through here, so that hidden checks leave the clipboard alone.
pub fn copy(cx: &App, item: ClipboardItem) {
    if !on() {
        cx.write_to_clipboard(item);
    }
}

/// A number that grows with everything that is put into the clipboard. What
/// was asked to be copied a while ago must not replace what was copied since.
pub fn clipboard_number() -> u32 {
    // SAFETY: a plain call that only reads a counter.
    unsafe { GetClipboardSequenceNumber() }
}

/// Copies an item and, beside it, what other programs read in formats of
/// their own, by the names of those formats.
pub fn copy_with(cx: &App, item: ClipboardItem, beside: Vec<(PCWSTR, Vec<u8>)>) {
    let before = unsafe { GetClipboardSequenceNumber() };
    copy(cx, item);
    if on() || beside.is_empty() {
        return;
    }
    unsafe {
        // GPUI has emptied the clipboard and closed it: this adds to it.
        // What it could not write must not get the formats of another text.
        if GetClipboardSequenceNumber() == before || OpenClipboard(None).is_err() {
            return;
        }
        for (name, bytes) in beside {
            let format = RegisterClipboardFormatW(name);
            // Windows may give more memory than was asked for, and whoever reads
            // the format gets all of it: what is not written is zero.
            let Ok(memory) = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, bytes.len()) else { continue };
            let start = GlobalLock(memory) as *mut u8;
            let mut put = false;
            if format != 0 && !start.is_null() {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), start, bytes.len());
                let _ = GlobalUnlock(memory);
                put = SetClipboardData(format, Some(HANDLE(memory.0))).is_ok();
            }
            // What the clipboard has taken is its own from then on.
            if !put {
                let _ = GlobalFree(Some(memory));
            }
        }
        let _ = CloseClipboard();
    }
}

pub fn handle(window: &Window) -> Option<isize> {
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
        _ => None,
    }
}

/// Shows a window that was created hidden where nobody can see it. GPUI must
/// not be busy, because it hears about the new place at once.
pub fn place(handle: isize, width: i32, height: i32) {
    let hwnd = HWND(handle as *mut _);
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) & !(WS_EX_APPWINDOW.0 as isize);
        let style = style | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize;
        SetWindowLongPtrW(hwnd, GWL_EXSTYLE, style);
        let flags = SWP_NOACTIVATE | SWP_NOZORDER | SWP_SHOWWINDOW;
        let _ = SetWindowPos(hwnd, None, -30000, -30000, width, height, flags);
    }
}

/// The full screen would bring a hidden window back to a monitor.
pub fn toggle_fullscreen(window: &Window) {
    if !on() {
        window.toggle_fullscreen();
    }
}

/// The names and texts of all sources, for the tests that look through them
#[cfg(test)]
pub fn sources() -> Vec<(String, String)> {
    let mut folders = vec![std::path::PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/src"))];
    let mut found = Vec::new();
    while let Some(folder) = folders.pop() {
        for path in std::fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().path()) {
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|kind| kind == "rs") {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                found.push((name, std::fs::read_to_string(path).unwrap()));
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    #[test]
    fn only_this_file_writes_to_the_clipboard() {
        let sources = super::sources();
        assert!(sources.len() > 100);
        for (name, text) in sources {
            let writes = text.contains(".write_to_clipboard(") || text.contains("SetClipboardData");
            assert!(name == "hidden.rs" || !writes, "{name}");
        }
    }
}
