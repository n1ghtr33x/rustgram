//! An ordinary Windows program: the icon near the clock, which stays when the
//! window is closed, the start together with Windows, and a single copy.

use crate::{app::accounts::Shell, app::hidden, ui::Rustgram};
use futures::{StreamExt, channel::mpsc};
use gpui::{AnyElement, Context, Window, prelude::*};
use std::{
    os::windows::ffi::OsStrExt,
    sync::{
        OnceLock,
        atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
    },
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM},
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{
                HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
                RegGetValueW, RegSetKeyValueW,
            },
            Threading::{CreateMutexW, WaitForSingleObject},
        },
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::{PCWSTR, w},
};

/// Given to the copy that Windows starts by itself
pub const BY_WINDOWS: &str = "--autostart";
/// Asks the running copy to finish.
pub const QUIT: &str = "--quit";

const CLASS: PCWSTR = w!("RustgramTray");
const NAME: PCWSTR = w!("Rustgram");
const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where the Task Manager notes what it has switched off
const APPROVED: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");

const TOUCHED: u32 = WM_APP + 1;
const OPEN: u32 = WM_APP + 2;
const FINISH: u32 = WM_APP + 3;
const REFRESH: u32 = WM_APP + 4;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Open,
    Quiet,
    Quit,
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// Whether there is an icon that can bring the window back
static ADDED: AtomicBool = AtomicBool::new(false);
static QUIET: AtomicBool = AtomicBool::new(false);
static UNREAD: AtomicU32 = AtomicU32::new(0);
static EVENTS: OnceLock<mpsc::UnboundedSender<Event>> = OnceLock::new();
static RESTARTED: AtomicU32 = AtomicU32::new(0);
/// The window was opened without showing it, and GPUI still has to place it.
static UNPLACED: AtomicBool = AtomicBool::new(false);

/// Whether another copy is running already. It gets `message` then.
fn pass(message: u32) -> bool {
    // SAFETY: the names are static; the mutex is kept until the process ends.
    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, w!("Local\\Rustgram")) else { return false };
        for _ in 0..100 {
            let got = WaitForSingleObject(mutex, 100);
            if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
                return false;
            }
            if let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), None, CLASS, None) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                if PostMessageW(Some(window), message, WPARAM(0), LPARAM(0)).is_ok() {
                    if message != FINISH {
                        return true;
                    }
                    let gone = WaitForSingleObject(mutex, 10_000);
                    return gone != WAIT_OBJECT_0 && gone != WAIT_ABANDONED;
                }
            }
        }
    }
    true
}

/// Shows the window of the copy that is already running, if there is one.
pub fn wake_other() -> bool {
    pass(OPEN)
}

/// Whether nothing is running any more.
pub fn finish_other() -> bool {
    !pass(FINISH)
}

fn tip(unread: u32) -> String {
    if unread == 0 { "Rustgram".into() } else { format!("Rustgram: непрочитанных {unread}") }
}

fn icon_data(window: HWND) -> NOTIFYICONDATAW {
    let unread = UNREAD.load(Ordering::Relaxed);
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TOUCHED,
        ..Default::default()
    };
    let text = tip(unread);
    for (to, from) in data.szTip.iter_mut().zip(text.encode_utf16().take(127)) {
        *to = from;
    }
    // Checks must not put anything on the screen.
    if hidden::on() {
        data.uFlags |= NIF_STATE;
        data.dwState = NIS_HIDDEN;
        data.dwStateMask = NIS_HIDDEN;
    }
    // SAFETY: both icons are inside the program, see build.rs.
    unsafe {
        let side = GetSystemMetrics(SM_CXSMICON);
        let id = PCWSTR(if unread > 0 { 2 } else { 1 } as _);
        if let Ok(module) = GetModuleHandleW(None)
            && let Ok(icon) = LoadImageW(Some(module.into()), id, IMAGE_ICON, side, side, LR_SHARED)
        {
            data.hIcon = HICON(icon.0);
        }
    }
    data
}

fn tell(event: Event) {
    if let Some(events) = EVENTS.get() {
        let _ = events.unbounded_send(event);
    }
}

fn menu(window: HWND) {
    // SAFETY: the menu lives until the end of the function.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        let quiet = if QUIET.load(Ordering::Relaxed) {
            w!("Включить уведомления")
        } else {
            w!("Отключить уведомления")
        };
        let _ = AppendMenuW(menu, MF_STRING, 1, w!("Открыть Rustgram"));
        let _ = AppendMenuW(menu, MF_STRING, 2, quiet);
        let _ = AppendMenuW(menu, MF_SEPARATOR, 0, None);
        let _ = AppendMenuW(menu, MF_STRING, 3, w!("Выйти"));
        let _ = SetMenuDefaultItem(menu, 1, 0);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Otherwise the menu stays after a click elsewhere.
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        match chosen.0 {
            1 => tell(Event::Open),
            2 => tell(Event::Quiet),
            3 => tell(Event::Quit),
            _ => {}
        }
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        TOUCHED => match l.0 as u32 & 0xFFFF {
            WM_LBUTTONUP => tell(Event::Open),
            WM_RBUTTONUP => menu(window),
            _ => {}
        },
        OPEN => tell(Event::Open),
        FINISH => tell(Event::Quit),
        // SAFETY: the data is complete.
        REFRESH => unsafe {
            let _ = Shell_NotifyIconW(NIM_MODIFY, &icon_data(window));
        },
        _ if message == RESTARTED.load(Ordering::Relaxed) => add(window),
        // SAFETY: the same arguments.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

fn add(window: HWND) {
    // SAFETY: the data is complete.
    let added = unsafe { Shell_NotifyIconW(NIM_ADD, &icon_data(window)) }.as_bool();
    ADDED.store(added, Ordering::Relaxed);
}

/// The icon has its own thread, because its menu waits for the user.
fn run() -> windows::core::Result<()> {
    // SAFETY: the class and both windows belong to this thread.
    unsafe {
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module.into(),
            lpszClassName: CLASS,
            ..Default::default()
        };
        RegisterClassW(&class);
        let create = |class, parent| {
            let (style, look) = (WINDOW_EX_STYLE(0), WS_POPUP);
            CreateWindowExW(style, class, NAME, look, 0, 0, 0, 0, parent, None, Some(module.into()), None)
        };
        // This one is found by the next copy, and never hears about the taskbar.
        create(CLASS, Some(HWND_MESSAGE))?;
        RESTARTED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        let window = create(CLASS, None)?;
        WINDOW.store(window.0 as isize, Ordering::Relaxed);
        add(window);
        let mut message = MSG::default();
        while GetMessageW(&mut message, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

/// Before the program ends, or the icon would stay until the mouse touches it.
pub fn remove() {
    let window = WINDOW.load(Ordering::Relaxed);
    if ADDED.swap(false, Ordering::Relaxed) {
        // SAFETY: only the window and the number are looked at.
        unsafe {
            let _ = Shell_NotifyIconW(NIM_DELETE, &icon_data(HWND(window as *mut _)));
        }
    }
}

/// The window has been opened without showing it.
pub fn started_hidden() {
    UNPLACED.store(true, Ordering::Relaxed);
}

pub fn is_visible(window: &Window) -> bool {
    // SAFETY: any handle will do.
    hidden::handle(window)
        .is_some_and(|handle| unsafe { IsWindowVisible(HWND(handle as *mut _)).as_bool() })
}

/// Brings the main window back from the tray and to the front.
pub fn show(window: &Window, cx: &gpui::App) {
    let Some(handle) = hidden::handle(window) else { return };
    let visible = is_visible(window);
    let unplaced = UNPLACED.swap(false, Ordering::Relaxed);
    if !hidden::on() && (visible || unplaced) {
        window.activate_window();
        return;
    }
    if !hidden::on() {
        window.activate_window();
    }
    // Windows answers at once, when GPUI must not be busy.
    cx.spawn(async move |_| {
        let how = if hidden::on() { SW_SHOWNA } else { SW_SHOW };
        // SAFETY: a window that is gone is an error, nothing more.
        unsafe {
            let _ = ShowWindow(HWND(handle as *mut _), how);
        }
    })
    .detach();
}

fn command() -> Option<String> {
    Some(format!("\"{}\" {BY_WINDOWS}", std::env::current_exe().ok()?.display()))
}

fn read(key: PCWSTR) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: the size is that of the buffer.
    let result = unsafe {
        let to = text.as_mut_ptr().cast();
        RegGetValueW(HKEY_CURRENT_USER, key, NAME, RRF_RT_REG_SZ, None, Some(to), Some(&mut size))
    };
    let length = text.iter().position(|c| *c == 0)?;
    (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..length]))
}

fn write(key: PCWSTR, value: &str) -> windows::core::Result<()> {
    let wide: Vec<u16> = std::ffi::OsStr::new(value).encode_wide().chain([0]).collect();
    let size = size_of_val(&wide[..]) as u32;
    // SAFETY: the size is that of the text with its zero.
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key, NAME, REG_SZ.0, Some(wide.as_ptr().cast()), size)
    }
    .ok()
}

/// Whether Windows starts this very program.
fn starts_with_windows() -> bool {
    let mut switched = [0u8; 12];
    let mut size = 12;
    // SAFETY: the size is that of the buffer.
    let found = unsafe {
        let to = switched.as_mut_ptr().cast();
        let key = HKEY_CURRENT_USER;
        RegGetValueW(key, APPROVED, NAME, RRF_RT_REG_BINARY, None, Some(to), Some(&mut size))
    };
    // An odd number means that the Task Manager has switched it off.
    let off = found == ERROR_SUCCESS && switched[0] % 2 == 1;
    !off && read(RUN).is_some() && read(RUN) == command()
}

fn start_with_windows(on: bool) -> windows::core::Result<()> {
    if on {
        write(RUN, &command().unwrap_or_default())?;
        // SAFETY: the names are static; there may be nothing to delete.
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, NAME) };
        return Ok(());
    }
    if read(RUN).is_none() {
        return Ok(());
    }
    // SAFETY: the names are static.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, NAME) }.ok()
}

/// Errors have no terminal to go to, so they are kept in a file.
#[cfg(not(debug_assertions))]
pub fn keep_errors() {
    use std::os::windows::io::IntoRawHandle;
    use windows::Win32::{Foundation::HANDLE, System::Console::{STD_ERROR_HANDLE, SetStdHandle}};
    if let Ok(file) = std::fs::File::create(crate::telegram::td::root().join("rustgram.log")) {
        // SAFETY: the file stays open until the end.
        unsafe {
            let _ = SetStdHandle(STD_ERROR_HANDLE, HANDLE(file.into_raw_handle()));
        }
    }
}

impl Shell {
    /// Puts the icon near the clock and listens to it.
    pub fn start_tray(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (sender, mut events) = mpsc::unbounded();
        if EVENTS.set(sender).is_err() {
            return;
        }
        std::thread::spawn(|| {
            if let Err(error) = run() {
                eprintln!("tray: {error}");
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = events.next().await {
                let done = this.update_in(cx, |this, window, cx| {
                    this.view().update(cx, |this, cx| match event {
                        Event::Open => show(window, cx),
                        Event::Quiet => this.toggle_notifications(cx),
                        Event::Quit => this.quit(window, cx),
                    })
                });
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
        // Nothing is drawn while the window is hidden, so this cannot be done there.
        cx.spawn(async move |this, cx| {
            loop {
                let count = this.update(cx, |this, cx| {
                    let unread = this.views().map(|view| view.read(cx).unread_chats()).sum();
                    (unread, this.view().read(cx).layout.quiet)
                });
                let Ok((unread, quiet)) = count else { break };
                QUIET.store(quiet, Ordering::Relaxed);
                let window = WINDOW.load(Ordering::Relaxed);
                if window != 0 && UNREAD.swap(unread, Ordering::Relaxed) != unread {
                    // SAFETY: the window lives as long as the program.
                    unsafe {
                        let window = Some(HWND(window as *mut _));
                        let _ = PostMessageW(window, REFRESH, WPARAM(0), LPARAM(0));
                    }
                }
                cx.background_executor().timer(Duration::from_secs(1)).await;
            }
        })
        .detach();
        cx.on_app_quit(|_, _| {
            remove();
            async {}
        })
        .detach();
    }

}

impl Rustgram {
    /// The number of what is unread, as the user wants it counted
    pub fn unread_chats(&self) -> u32 {
        let (muted, messages) = (self.layout.count_muted, self.layout.count_messages);
        let main = |chat: &&crate::telegram::model::Chat| chat.lists.contains_key(&crate::telegram::model::ALL);
        let chats = self.chats.iter().filter(main).filter(|chat| chat.is_unread() && (muted || !chat.muted));
        // A chat that was only marked as unread counts for one.
        chats.map(|chat| if messages { chat.unread.max(1) as u32 } else { 1 }).sum()
    }

    pub fn quit(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.note_window(window);
        self.layout.save();
        cx.quit();
    }

    /// The cross of the window: whether it may really be closed.
    pub fn on_cross(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.note_window(window);
        self.layout.save();
        if self.viewer.is_some() || self.story.is_some() {
            self.close_viewer(window, cx);
            self.close_story(window, cx);
            return false;
        }
        if self.layout.no_tray || !ADDED.load(Ordering::Relaxed) {
            return true;
        }
        if let Some(handle) = hidden::handle(window) {
            // GPUI must not be busy.
            cx.spawn(async move |_, _| {
                // SAFETY: a window that is gone is an error, nothing more.
                unsafe {
                    let _ = ShowWindow(HWND(handle as *mut _), SW_HIDE);
                }
            })
            .detach();
        }
        false
    }

    pub fn load_system(&mut self, cx: &mut Context<Self>) {
        if self.td.is_some() {
            self.change_settings(|settings| settings.autostart = starts_with_windows(), cx);
        }
    }

    fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        let Some(on) = self.settings.as_ref().map(|settings| !settings.autostart) else { return };
        // Made-up chats must not change Windows.
        if self.td.is_some()
            && let Err(error) = start_with_windows(on)
        {
            self.notify_user(format!("Не удалось изменить автозапуск: {}", error.message()), cx);
            return;
        }
        self.change_settings(|settings| settings.autostart = on, cx);
    }

    pub fn system_page(&self, autostart: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use crate::settings::window::{gap, head, note, toggle};
        let layout = &self.layout;
        let mut page = vec![
            head("Запуск").into_any_element(),
            toggle("autostart", "Запускать вместе с Windows", autostart)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_autostart(cx)))
                .into_any_element(),
        ];
        if autostart {
            let row = toggle("start-in-tray", "Запускать свёрнутым в трей", !layout.start_open);
            page.push(
                row.on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.start_open = !layout.start_open, cx)
                }))
                .into_any_element(),
            );
        }
        page.extend([
            gap().into_any_element(),
            head("Закрытие").into_any_element(),
            toggle("close-to-tray", "Сворачивать в трей при закрытии", !layout.no_tray)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_tray = !layout.no_tray, cx)
                }))
                .into_any_element(),
            note(
                "Свёрнутая программа остаётся возле часов и показывает уведомления. Чтобы выйти \
                 совсем, нажмите на её значок правой кнопкой и выберите «Выйти».",
            )
            .into_any_element(),
        ]);
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_keeps_a_command() {
        let key = w!(r"Software\Rustgram-test");
        let text = "\"F:\\Мои программы\\Rustgram.exe\" --autostart";
        write(key, text).unwrap();
        assert_eq!(read(key).as_deref(), Some(text));
        // SAFETY: the test has made this key itself.
        unsafe {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key, NAME).ok().unwrap();
            windows::Win32::System::Registry::RegDeleteKeyW(HKEY_CURRENT_USER, key).ok().unwrap();
        }
        assert_eq!(read(key), None);
    }

    #[test]
    fn the_command_has_quotes() {
        assert!(command().unwrap().starts_with('"'));
        assert!(command().unwrap().ends_with("\" --autostart"));
    }

    #[test]
    fn the_tip_counts_chats() {
        assert_eq!(tip(0), "Rustgram");
        assert!(tip(7).ends_with(" 7"));
        assert!(tip(u32::MAX).encode_utf16().count() < 128);
    }
}
