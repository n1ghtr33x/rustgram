//! An ordinary Windows program: the icon near the clock, which stays when the
//! window is closed, the start together with Windows, and a single copy.

use crate::kit::lang::say;
use crate::{
    app::accounts::{Ask, Shell},
    app::counter::{self, Badge},
    app::{hidden, home, layout::Layout, lock, outside, system_notes, taskbar},
    kit::boxes::Dialog,
    media::system_media,
    kit::lang::{t, tn},
    telegram::model::{Message, Way},
    ui::Rustgram,
};
use futures::{StreamExt, channel::mpsc};
use gpui::{AnyElement, Context, EntityId, Window, prelude::*};
use std::{
    os::windows::ffi::OsStrExt,
    sync::{
        LazyLock, Mutex, OnceLock,
        atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering},
    },
    time::{Duration, Instant},
};
use windows::{
    Win32::{
        Foundation::{ERROR_SUCCESS, HWND, LPARAM, LRESULT, POINT, WAIT_ABANDONED, WAIT_OBJECT_0, WPARAM},
        System::{
            Com::{CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile},
            DataExchange::COPYDATASTRUCT,
            LibraryLoader::GetModuleHandleW,
            RemoteDesktop::{NOTIFY_FOR_THIS_SESSION, WTSRegisterSessionNotification},
            Registry::{
                HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_BINARY, RRF_RT_REG_SZ, RegDeleteKeyValueW,
                RegGetValueW, RegSetKeyValueW,
            },
            Threading::{CreateMutexW, WaitForSingleObject},
        },
        UI::{
            Input::KeyboardAndMouse::{GetAsyncKeyState, GetDoubleClickTime, VK_CONTROL},
            Shell::*,
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, Interface, PCWSTR, w},
};

/// Given to the copy that Windows starts by itself
pub const BY_WINDOWS: &str = "--autostart";
/// Asks the running copy to finish.
pub const QUIT: &str = "--quit";

const NAME: PCWSTR = w!("Rustgram");
const RUN: PCWSTR = w!(r"Software\Microsoft\Windows\CurrentVersion\Run");
/// Where the Task Manager notes what it has switched off
const APPROVED: PCWSTR =
    w!(r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run");

const TOUCHED: u32 = WM_APP + 1;
const OPEN: u32 = WM_APP + 2;
const FINISH: u32 = WM_APP + 3;
pub const REFRESH: u32 = WM_APP + 4;
const STILL_HERE: u32 = WM_APP + 5;
/// The timer after which the taskbar has its new colours
const LOOKS: usize = 2;
/// The timer after the computer has woken up. Windows tells of it twice when
/// it was the user who has done it: kPowerBroadcastDebounce
const WOKE: usize = 3;
/// `dwData` of a link that another copy hands over
const LINK: usize = 0x5247_4C31;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Event {
    Open,
    Hide,
    /// `outside` has a new link.
    Link,
    /// Another account in front
    Account(u32),
    /// A button over the picture of the window, by its number
    Player(u16),
    /// The computer has slept, and its connections are dead.
    Woke,
    /// The clock was set.
    Clock,
    Quiet,
    Quit,
}

/// What the thread of the icon knows about the program, which it cannot ask
#[derive(Clone, Debug, PartialEq)]
struct Known {
    badge: Badge,
    quiet: bool,
    /// The main window, and whether it has a button on the taskbar
    window: isize,
    visible: bool,
    /// WorkMode: whether there is an icon near the clock and a button on the
    /// taskbar, and whether the icon is a plain plane
    icon: bool,
    button: bool,
    plain: bool,
    /// The accounts to choose from, if there are several
    accounts: Vec<(u32, String)>,
}

impl Known {
    const NOTHING: Self = Self {
        badge: Badge { count: 0, muted: false },
        quiet: false,
        window: 0,
        visible: false,
        icon: false,
        button: true,
        plain: false,
        accounts: Vec::new(),
    };
}

static WINDOW: AtomicIsize = AtomicIsize::new(0);
static SCREEN_LOCKED: AtomicBool = AtomicBool::new(false);
/// Whether there is an icon that can bring the window back
static ADDED: AtomicBool = AtomicBool::new(false);
static KNOWN: Mutex<Known> = Mutex::new(Known::NOTHING);
/// Whether the user has the main window in front, and since when not
static FRONT: Mutex<(bool, Option<Instant>)> = Mutex::new((false, None));
static EVENTS: OnceLock<mpsc::UnboundedSender<Event>> = OnceLock::new();
static RESTARTED: AtomicU32 = AtomicU32::new(0);
/// The window was opened without showing it, and GPUI still has to place it.
static UNPLACED: AtomicBool = AtomicBool::new(false);

/// The mutex and the class of the window that copies find each other by. The
/// made-up chats have their own, so a check never speaks to the program of the user.
fn names() -> (PCWSTR, PCWSTR) {
    /// Those of a copy with a folder of its own
    static OWN: LazyLock<Option<[HSTRING; 2]>> = LazyLock::new(|| {
        let own = |name: &str| HSTRING::from(format!("{name}{}", home::mark()));
        home::told().map(|_| [own("Local\\Rustgram"), own("RustgramTray")])
    });
    if let Some([mutex, class]) = &*OWN {
        return (PCWSTR(mutex.as_ptr()), PCWSTR(class.as_ptr()));
    }
    match outside::is_demo() {
        true => (w!("Local\\Rustgram-demo"), w!("RustgramTray-demo")),
        false => (w!("Local\\Rustgram"), w!("RustgramTray")),
    }
}

/// The mutex of the folder with the accounts, which every copy has as long as it
/// runs. By the names above a copy does not find one of another kind: the usual
/// one of another build, if `told` has named its folder, or the other way round.
/// TDLib has to be alone there. Beside it the class of that copy's window.
fn folder_names(root: &std::path::Path, told: bool) -> [HSTRING; 2] {
    let mark = home::mark_of(root);
    let class = if told { "RustgramTray".into() } else { format!("RustgramTray{mark}") };
    [format!("Local\\Rustgram-data{mark}"), class].map(HSTRING::from)
}

/// Gives a link to the copy that runs already. Tells whether it was taken: an
/// older copy knows nothing about links.
fn give(window: HWND, link: &str) -> bool {
    let data = COPYDATASTRUCT { dwData: LINK, cbData: link.len() as u32, lpData: link.as_ptr() as *mut _ };
    let mut taken = 0;
    // SAFETY: Windows copies the link before the call returns.
    unsafe {
        let data = LPARAM(&data as *const _ as isize);
        SendMessageTimeoutW(window, WM_COPYDATA, WPARAM(0), data, SMTO_ABORTIFHUNG, 5000, Some(&mut taken));
    }
    taken == 1
}

/// The link in a WM_COPYDATA, or the files to send. Any program can send one,
/// so nothing else is taken from it.
fn given(data: &COPYDATASTRUCT) -> Option<String> {
    let size = data.cbData as usize;
    if data.dwData != LINK || size > outside::LONGEST_FILES || data.lpData.is_null() {
        return None;
    }
    // SAFETY: Windows has copied that many bytes here for the time of the message.
    let bytes = unsafe { std::slice::from_raw_parts(data.lpData as *const u8, size) };
    let text = std::str::from_utf8(bytes).ok()?;
    outside::checked(text).or_else(|| outside::files(text))
}

/// Whether another copy is running already, here or in the same folder. It gets
/// the link or `message` then.
fn pass(message: u32, link: Option<&str>) -> bool {
    let (mutex, class) = names();
    if hand_over(mutex, class, message, link) {
        return true;
    }
    // Made-up chats have no folder, and --quit is for the copy of this name alone.
    if message == FINISH || outside::is_demo() {
        return false;
    }
    let [mutex, class] = folder_names(&crate::telegram::td::root(), home::told().is_some());
    hand_over(PCWSTR(mutex.as_ptr()), PCWSTR(class.as_ptr()), message, link)
}

/// Takes the mutex, unless another copy has it: that one is told.
fn hand_over(mutex: PCWSTR, class: PCWSTR, message: u32, link: Option<&str>) -> bool {
    // SAFETY: the names live longer than the call; the mutex is kept until the process ends.
    unsafe {
        let Ok(mutex) = CreateMutexW(None, false, mutex) else { return false };
        for _ in 0..100 {
            let got = WaitForSingleObject(mutex, 100);
            if got == WAIT_OBJECT_0 || got == WAIT_ABANDONED {
                return false;
            }
            if let Ok(window) = FindWindowExW(Some(HWND_MESSAGE), None, class, None) {
                let _ = AllowSetForegroundWindow(ASFW_ANY);
                if link.is_some_and(|link| give(window, link)) {
                    return true;
                }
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

/// Shows the window of the copy that is already running, if there is one, and
/// what the link leads to.
pub fn wake_other(link: Option<&str>) -> bool {
    pass(OPEN, link)
}

/// Whether nothing is running any more.
pub fn finish_other() -> bool {
    !pass(FINISH, None)
}

/// Core::TrayIconToolTip
fn tip(unread: u32) -> String {
    if unread == 0 { "Rustgram".into() } else { format!("Rustgram ({unread})") }
}

fn icon_data(window: HWND, unread: u32, icon: Option<HICON>) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: TOUCHED,
        hIcon: icon.unwrap_or_default(),
        ..Default::default()
    };
    put(&mut data.szTip, &tip(unread));
    data
}

/// Writes as much of a text as there is room for, and a zero after it.
pub fn put<const N: usize>(to: &mut [u16; N], text: &str) {
    for (to, from) in to[..N - 1].iter_mut().zip(text.encode_utf16()) {
        *to = from;
    }
}

/// Tray::showTrayMessage: where the program has gone
fn still_here(window: HWND) -> NOTIFYICONDATAW {
    let mut data = NOTIFYICONDATAW {
        cbSize: size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: window,
        uID: 1,
        uFlags: NIF_INFO,
        dwInfoFlags: NIIF_INFO,
        ..Default::default()
    };
    put(&mut data.szInfoTitle, "Rustgram");
    put(&mut data.szInfo, &t("lng_tray_icon_text").replace("Telegram", "Rustgram"));
    data
}

/// Application::screenIsLocked
pub fn screen_is_locked() -> bool {
    SCREEN_LOCKED.load(Ordering::Relaxed)
}

/// Whether this is the window with the button that the icon near the clock looks after
pub fn is_main(window: HWND) -> bool {
    KNOWN.lock().unwrap().window == window.0 as isize
}

/// A button of the player over the picture of the window
pub fn press(button: u16) {
    tell(Event::Player(button));
}

fn tell(event: Event) {
    if let Some(events) = EVENTS.get() {
        let _ = events.unbounded_send(event);
    }
}

/// isActiveForTrayMenu: whether the window is in front, or was until the click
/// on the icon.
fn is_in_front() -> bool {
    let (now, until) = *FRONT.lock().unwrap();
    now || until.is_some_and(|until| until.elapsed() < Duration::from_millis(500))
}

/// Core::Tray::rebuildMenu and TrayAccountsMenu::Fill: what the rows of the
/// menu say and do. A line is between those that are apart.
fn rows(front: bool, locked: bool, known: &Known) -> Vec<Option<(Event, String)>> {
    let first = match front {
        true => (Event::Hide, t("lng_minimize_to_tray")),
        false => (Event::Open, t("own_tray_open")),
    };
    let mut rows = vec![Some((first.0, first.1.to_string()))];
    if !locked {
        let words = match known.quiet {
            true => "lng_enable_notifications_from_tray",
            false => "lng_disable_notifications_from_tray",
        };
        rows.push(Some((Event::Quiet, t(words).into())));
    }
    rows.push(Some((Event::Quit, t("own_tray_quit").into())));
    if !locked && known.accounts.len() > 1 {
        rows.push(None);
        rows.extend(known.accounts.iter().map(|(number, name)| {
            // kMaxLength; one `&` would only underline a letter.
            let short: String = name.chars().take(30).collect();
            let dots = if short.len() < name.len() { "..." } else { "" };
            Some((Event::Account(*number), format!("{}{dots}", short.trim_end()).replace('&', "&&")))
        }));
    }
    rows
}

fn menu(window: HWND) {
    let rows = rows(is_in_front(), lock::on(), &KNOWN.lock().unwrap());
    // SAFETY: the menu lives until the end of the function.
    unsafe {
        let Ok(menu) = CreatePopupMenu() else { return };
        for (at, row) in rows.iter().enumerate() {
            let _ = match row {
                Some((_, words)) => AppendMenuW(menu, MF_STRING, at + 1, &HSTRING::from(words)),
                None => AppendMenuW(menu, MF_SEPARATOR, 0, None),
            };
        }
        let _ = SetMenuDefaultItem(menu, 1, 0);
        let mut at = POINT::default();
        let _ = GetCursorPos(&mut at);
        // Otherwise the menu stays after a click elsewhere.
        let _ = SetForegroundWindow(window);
        let flags = TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON;
        let chosen = TrackPopupMenu(menu, flags, at.x, at.y, None, window, None);
        let _ = PostMessageW(Some(window), WM_NULL, WPARAM(0), LPARAM(0));
        let _ = DestroyMenu(menu);
        let chosen = (chosen.0 as usize).checked_sub(1).and_then(|at| rows.get(at)?.as_ref());
        if let Some((event, _)) = chosen {
            tell(*event);
        }
    }
}

/// A click on the icon shows the window, and the next one hides it. The second
/// half of a double click does nothing.
fn click() {
    static LAST: Mutex<Option<Instant>> = Mutex::new(None);
    // SAFETY: a plain question.
    let double = Duration::from_millis(unsafe { GetDoubleClickTime() }.into());
    let mut last = LAST.lock().unwrap();
    if last.is_none_or(|last| last.elapsed() >= double) {
        *last = Some(Instant::now());
        tell(if is_in_front() { Event::Hide } else { Event::Open });
    }
}

extern "system" fn on_message(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match message {
        TOUCHED => match l.0 as u32 & 0xFFFF {
            WM_LBUTTONUP => click(),
            WM_RBUTTONUP => menu(window),
            _ => {}
        },
        // SAFETY: the data is complete, and Windows copies it.
        STILL_HERE if !hidden::on() => _ = unsafe { Shell_NotifyIconW(NIM_MODIFY, &still_here(window)) },
        OPEN => tell(Event::Open),
        FINISH => tell(Event::Quit),
        WM_COPYDATA => {
            // SAFETY: Windows gives a structure that lives as long as the message.
            let link = unsafe { (l.0 as *const COPYDATASTRUCT).as_ref() }.and_then(given);
            let Some(link) = link else { return LRESULT(0) };
            outside::wait(link);
            tell(Event::Link);
            return LRESULT(1);
        }
        REFRESH => {
            let wanted = KNOWN.lock().unwrap().icon;
            match (wanted, ADDED.load(Ordering::Relaxed)) {
                (true, true) => _ = notify_icon(NIM_MODIFY, window),
                (true, false) => add(window),
                (false, _) => remove(),
            }
            count_on_button();
            show_on_button();
        }
        // The taskbar may have become light or dark.
        WM_SETTINGCHANGE => {
            if ADDED.load(Ordering::Relaxed) {
                notify_icon(NIM_MODIFY, window);
            }
            // kThemeApplyDelay: Explorer is busy with it itself until then.
            // SAFETY: the window belongs to this thread.
            unsafe { SetTimer(Some(window), LOOKS, 5000, None) };
        }
        _ if message == RESTARTED.load(Ordering::Relaxed) => {
            if KNOWN.lock().unwrap().icon {
                add(window);
            }
            // The new taskbar makes its buttons after this message.
            // SAFETY: the window belongs to this thread.
            unsafe { SetTimer(Some(window), 1, 3000, None) };
        }
        WM_POWERBROADCAST if [PBT_APMRESUMEAUTOMATIC, PBT_APMRESUMESUSPEND].contains(&(w.0 as u32)) => {
            // SAFETY: the window belongs to this thread. The same timer begins anew.
            unsafe { SetTimer(Some(window), WOKE, 1000, None) };
            return LRESULT(1);
        }
        WM_TIMECHANGE => tell(Event::Clock),
        WM_WTSSESSION_CHANGE => match w.0 as u32 {
            WTS_SESSION_LOCK => SCREEN_LOCKED.store(true, Ordering::Relaxed),
            WTS_SESSION_UNLOCK => SCREEN_LOCKED.store(false, Ordering::Relaxed),
            _ => {}
        },
        WM_TIMER => {
            // SAFETY: the same window.
            let _ = unsafe { KillTimer(Some(window), w.0) };
            if w.0 == WOKE {
                tell(Event::Woke);
                return LRESULT(0);
            }
            count_on_button();
            show_on_button();
        }
        // SAFETY: the same arguments.
        _ => return unsafe { DefWindowProcW(window, message, w, l) },
    }
    LRESULT(0)
}

/// Adds, changes or removes the icon. Checks put nothing near the clock, and
/// Windows would remember an icon even if it were a hidden one.
fn notify_icon(what: NOTIFY_ICON_MESSAGE, window: HWND) -> bool {
    if hidden::on() {
        return true;
    }
    let Known { badge, plain, .. } = *KNOWN.lock().unwrap();
    let icon = if what == NIM_DELETE { None } else { counter::small_icon(badge, plain) };
    // SAFETY: the data is complete, and Windows has its own copy of the icon.
    unsafe {
        let done = Shell_NotifyIconW(what, &icon_data(window, badge.count, icon)).as_bool();
        if let Some(icon) = icon {
            let _ = DestroyIcon(icon);
        }
        done
    }
}

/// The number over the button of the taskbar. A new button has none, so it is
/// told again when the window comes back.
fn count_on_button() {
    let Known { badge, window, visible, .. } = *KNOWN.lock().unwrap();
    if !visible || hidden::on() {
        return;
    }
    let about = if badge.count > 0 { tn("lng_unread_bar", badge.count.into(), &[]) } else { String::new() };
    if let Err(error) = counter::over_button(HWND(window as *mut _), badge, &about) {
        eprintln!("taskbar: {error}");
    }
}

/// The list of the right click on the button, once and after its colours have
/// changed, and the buttons of the player. Made-up chats leave the taskbar alone.
fn show_on_button() {
    static LISTED: Mutex<Option<Option<bool>>> = Mutex::new(None);
    let (main, looks) = (KNOWN.lock().unwrap().window, counter::dark_taskbar());
    if hidden::on() || outside::is_demo() || main == 0 {
        return;
    }
    if LISTED.lock().unwrap().replace(looks) != Some(looks)
        && let Err(error) = taskbar::show_list(looks)
    {
        eprintln!("taskbar: list: {error}");
    }
    if let Err(error) = taskbar::show_buttons(HWND(main as *mut _)) {
        eprintln!("taskbar: buttons: {error}");
    }
}

fn add(window: HWND) {
    ADDED.store(notify_icon(NIM_ADD, window), Ordering::Relaxed);
}

/// The icon has its own thread, because its menu waits for the user.
fn run() -> windows::core::Result<()> {
    let class_name = names().1;
    // SAFETY: the class and both windows belong to this thread.
    unsafe {
        // For the taskbar
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let module = GetModuleHandleW(None)?;
        let class = WNDCLASSW {
            lpfnWndProc: Some(on_message),
            hInstance: module.into(),
            lpszClassName: class_name,
            ..Default::default()
        };
        RegisterClassW(&class);
        let create = |class, parent| {
            let (style, look) = (WINDOW_EX_STYLE(0), WS_POPUP);
            CreateWindowExW(style, class, NAME, look, 0, 0, 0, 0, parent, None, Some(module.into()), None)
        };
        // This one is found by the next copy, and never hears about the taskbar.
        create(class_name, Some(HWND_MESSAGE))?;
        RESTARTED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        let window = create(class_name, None)?;
        // For WM_WTSSESSION_CHANGE; it ends with the window.
        if let Err(error) = WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION) {
            eprintln!("tray: session: {error}");
        }
        // The icon comes with the first REFRESH, when it is known whether there is one.
        WINDOW.store(window.0 as isize, Ordering::Relaxed);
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
        notify_icon(NIM_DELETE, HWND(window as *mut _));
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

/// MainWindow::workmodeUpdated: a window that has an owner gets no button on
/// the taskbar. Minimized it would be a stub above the taskbar then, so it goes
/// to the icon instead. GPUI must not be busy.
fn keep_button(window: isize, wanted: bool) {
    static OWNER: AtomicIsize = AtomicIsize::new(0);
    if window == 0 || hidden::on() {
        return;
    }
    let window = HWND(window as *mut _);
    // SAFETY: a window that is gone is an error, nothing more; the owner lives
    // as long as the program.
    unsafe {
        let there = GetWindowLongPtrW(window, GWLP_HWNDPARENT) == 0;
        if there == wanted {
            if !there && IsIconic(window).as_bool() && IsWindowVisible(window).as_bool() {
                let _ = ShowWindow(window, SW_HIDE);
            }
            return;
        }
        if OWNER.load(Ordering::Relaxed) == 0 {
            let made = CreateWindowExW(WINDOW_EX_STYLE(0), w!("STATIC"), NAME, WS_POPUP, 0, 0, 0, 0, None, None, None, None);
            let Ok(made) = made else { return };
            OWNER.store(made.0 as isize, Ordering::Relaxed);
        }
        // The taskbar looks at a window only when it comes.
        let seen = IsWindowVisible(window).as_bool();
        if seen {
            let _ = ShowWindow(window, SW_HIDE);
        }
        SetWindowLongPtrW(window, GWLP_HWNDPARENT, if wanted { 0 } else { OWNER.load(Ordering::Relaxed) });
        if seen {
            let _ = ShowWindow(window, SW_SHOW);
        }
    }
}

/// Says something to the thread of the icon, if there is one.
pub fn post(message: u32) {
    let window = WINDOW.load(Ordering::Relaxed);
    if window != 0 {
        // SAFETY: the window lives as long as the program.
        let _ = unsafe { PostMessageW(Some(HWND(window as *mut _)), message, WPARAM(0), LPARAM(0)) };
    }
}

/// Leaves only the icon near the clock.
fn hide(window: &Window, cx: &gpui::App) {
    let Some(handle) = hidden::handle(window) else { return };
    // GPUI must not be busy.
    cx.spawn(async move |_| {
        // SAFETY: a window that is gone is an error, nothing more.
        unsafe {
            let _ = ShowWindow(HWND(handle as *mut _), SW_HIDE);
        }
    })
    .detach();
}

/// MainWindow::updateTitle: the open chat with how much is unread there, whose
/// account it is if there are several, and how much is unread at all
fn title(chat: Option<(String, i32)>, user: &str, unread: u32) -> String {
    let all = if unread > 0 { format!(" ({unread})") } else { String::new() };
    let Some((name, own)) = chat else {
        return format!("{}{all}", if user.is_empty() { "Rustgram" } else { user });
    };
    let own = if own > 0 { format!("({own}) ") } else { String::new() };
    let middle = match (user, all.as_str()) {
        ("", "") => String::new(),
        ("", _) => " –".into(),
        (user, _) => format!(" @ {user}"),
    };
    format!("{own}{name}{middle}{all}")
}

/// What this copy is called among the programs that Windows starts, and in
/// «Send to». One with a folder of its own leaves the entries of the usual one alone.
fn entry(mark: &str) -> HSTRING {
    HSTRING::from(format!("Rustgram{mark}"))
}

fn command() -> Option<String> {
    Some(format!("\"{}\" {}{BY_WINDOWS}", std::env::current_exe().ok()?.display(), home::words()))
}

fn read(key: PCWSTR) -> Option<String> {
    let mut text = [0u16; 1024];
    let mut size = size_of_val(&text) as u32;
    // SAFETY: the size is that of the buffer.
    let result = unsafe {
        let to = text.as_mut_ptr().cast();
        RegGetValueW(HKEY_CURRENT_USER, key, &entry(&home::mark()), RRF_RT_REG_SZ, None, Some(to), Some(&mut size))
    };
    let length = text.iter().position(|c| *c == 0)?;
    (result == ERROR_SUCCESS).then(|| String::from_utf16_lossy(&text[..length]))
}

fn write(key: PCWSTR, value: &str) -> windows::core::Result<()> {
    let wide: Vec<u16> = std::ffi::OsStr::new(value).encode_wide().chain([0]).collect();
    let size = size_of_val(&wide[..]) as u32;
    // SAFETY: the size is that of the text with its zero.
    unsafe {
        RegSetKeyValueW(HKEY_CURRENT_USER, key, &entry(&home::mark()), REG_SZ.0, Some(wide.as_ptr().cast()), size)
    }
    .ok()
}

/// The entry of the program in «Send to» of Explorer
fn send_to_place() -> Option<std::path::PathBuf> {
    let own = std::env::var_os("APPDATA")?;
    let name = format!("{}.lnk", entry(&home::mark()));
    Some(std::path::Path::new(&own).join(r"Microsoft\Windows\SendTo").join(name))
}

/// psSendToMenu: makes that entry or takes it away.
fn keep_send_to(on: bool) -> windows::core::Result<()> {
    let Some(place) = send_to_place() else { return Ok(()) };
    if !on {
        return Ok(std::fs::remove_file(place)?);
    }
    let program = std::env::current_exe()?;
    // SAFETY: COM calls with valid arguments; GPUI has made COM ready in this thread.
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        link.SetPath(&HSTRING::from(program.as_os_str()))?;
        link.SetArguments(&HSTRING::from(home::words() + outside::SEND))?;
        link.cast::<IPersistFile>()?.Save(&HSTRING::from(place.as_os_str()), true)
    }
}

/// Whether Windows starts this very program.
fn starts_with_windows() -> bool {
    let mut switched = [0u8; 12];
    let mut size = 12;
    // SAFETY: the size is that of the buffer.
    let found = unsafe {
        let to = switched.as_mut_ptr().cast();
        let key = HKEY_CURRENT_USER;
        RegGetValueW(key, APPROVED, &entry(&home::mark()), RRF_RT_REG_BINARY, None, Some(to), Some(&mut size))
    };
    // An odd number means that the Task Manager has switched it off.
    let off = found == ERROR_SUCCESS && switched[0] % 2 == 1;
    !off && read(RUN).is_some() && read(RUN) == command()
}

fn start_with_windows(on: bool) -> windows::core::Result<()> {
    if on {
        write(RUN, &command().unwrap_or_default())?;
        // SAFETY: the names live longer than the call; there may be nothing to delete.
        let _ = unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, APPROVED, &entry(&home::mark())) };
        return Ok(());
    }
    if read(RUN).is_none() {
        return Ok(());
    }
    // SAFETY: as above.
    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, RUN, &entry(&home::mark())) }.ok()
}

/// Errors have no terminal to go to, so they are kept in a file.
#[cfg(not(debug_assertions))]
pub fn keep_errors() {
    use std::os::windows::io::IntoRawHandle;
    use windows::Win32::{Foundation::HANDLE, System::Console::{STD_ERROR_HANDLE, SetStdHandle}};
    let log = crate::telegram::td::root().join("rustgram.log");
    crate::app::crash::remember(&log);
    if let Ok(file) = std::fs::File::create(log) {
        // SAFETY: the file stays open until the end.
        unsafe {
            let _ = SetStdHandle(STD_ERROR_HANDLE, HANDLE(file.into_raw_handle()));
        }
        crate::app::crash::listen();
    }
}

/// What the end of the program would break off: exportPreventsQuit,
/// uploadPreventsQuit with storyPostPreventsQuit, and downloadPreventsQuit
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Breaks {
    Export,
    Upload,
    Download,
}

impl Breaks {
    fn of([export, upload, download]: [bool; 3]) -> Option<Self> {
        let all = [(export, Self::Export), (upload, Self::Upload), (download, Self::Download)];
        all.into_iter().find(|(on, _)| *on).map(|(_, breaks)| breaks)
    }

    /// The question, and the button that leaves all the same
    pub fn words(self) -> (&'static str, &'static str) {
        match self {
            Self::Export => (t("lng_export_sure_stop"), t("lng_export_stop")),
            Self::Upload => (t("lng_upload_sure_stop"), t("lng_selected_upload_stop")),
            Self::Download => (t("lng_download_sure_stop"), t("lng_selected_upload_stop")),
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
                let done = this.update_in(cx, |shell, window, cx| match event {
                    Event::Open => show(window, cx),
                    Event::Hide => {
                        shell.view().update(cx, |this, cx| this.tray_tip(cx));
                        hide(window, cx)
                    }
                    // tray_accounts_menu.cpp: with Ctrl it opens in a window of its own.
                    // SAFETY: takes a number and gives one.
                    Event::Account(number) if unsafe { GetAsyncKeyState(VK_CONTROL.0 as i32) < 0 } => {
                        let kind = crate::app::rooms::Kind::Account;
                        shell.view().update(cx, |_, cx| cx.emit(Ask::Window(number, kind, 0)));
                    }
                    Event::Account(number) => {
                        show(window, cx);
                        shell.view().update(cx, |_, cx| cx.emit(Ask::Show(number)));
                    }
                    Event::Link => {
                        show(window, cx);
                        shell.follow_outside(window, cx);
                    }
                    Event::Player(button) => {
                        taskbar::command(button).into_iter().for_each(|command| system_media::press(command, cx))
                    }
                    Event::Woke => shell.views().for_each(|view| view.read(cx).reconnect(cx)),
                    // What is drawn says «today» and «5 minutes ago».
                    Event::Clock => cx.refresh_windows(),
                    Event::Quiet => shell.view().update(cx, |this, cx| this.toggle_notifications(cx)),
                    Event::Quit => shell.view().update(cx, |this, cx| {
                        // The question is asked where the user sees it.
                        if this.quit(window, cx) {
                            show(window, cx);
                        }
                    }),
                });
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
        cx.observe_window_activation(window, |_, window, _| {
            let mut front = FRONT.lock().unwrap();
            let active = window.is_window_active();
            // A window that is hidden is told about it too.
            *front = (active, if active { None } else { Some(Instant::now()) });
        })
        .detach();
        // Nothing is drawn while the window is hidden, so this cannot be done there.
        cx.spawn_in(window, async move |this, cx| {
            let mut titled = String::new();
            loop {
                let known = this.update_in(cx, |this, window, cx| {
                    // The user may have signed in or typed the passcode.
                    this.follow_outside(window, cx);
                    let known = this.tray_known(window, cx);
                    let title = this.tray_title(&known, cx);
                    if titled != title {
                        window.set_window_title(&title);
                        titled = title;
                    }
                    known
                });
                let Ok(known) = known else { break };
                keep_button(known.window, known.button);
                if WINDOW.load(Ordering::Relaxed) != 0 && *KNOWN.lock().unwrap() != known {
                    *KNOWN.lock().unwrap() = known;
                    post(REFRESH);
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

    fn tray_known(&self, window: &Window, cx: &gpui::App) -> Known {
        let views: Vec<&Rustgram> = self.views().map(|view| view.read(cx)).collect();
        let signed = views.iter().filter(|view| view.login.is_none() && view.me != 0);
        let count = views.iter().map(|view| view.unread_chats()).sum();
        Known {
            badge: Badge { count, muted: views.iter().all(|view| view.unread_counted(false) == 0) },
            quiet: self.view().read(cx).layout.quiet,
            window: hidden::handle(window).unwrap_or(0),
            visible: is_visible(window),
            icon: !self.view().read(cx).layout.no_tray_icon,
            button: !self.view().read(cx).layout.no_button,
            plain: self.view().read(cx).layout.plain_icon,
            accounts: signed.map(|view| (view.number, view.brief_name())).collect(),
        }
    }

    fn tray_title(&self, known: &Known, cx: &gpui::App) -> String {
        let view = self.view();
        let (this, layout) = (view.read(cx), &view.read(cx).layout);
        let open = !lock::on() && this.login.is_none();
        let chat = if open && !layout.no_title_chat { this.tray_chat() } else { None };
        let user = if open && !layout.no_title_account && known.accounts.len() > 1 { this.brief_name() } else { String::new() };
        title(chat, &user, if layout.no_title_count { 0 } else { known.badge.count })
    }
}

impl Rustgram {
    /// requestConnectionCheck: TDLib opens all connections anew when it is
    /// told of the network, be it the same one or not (api.tl, setNetworkType).
    pub fn reconnect(&self, cx: &gpui::App) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |_| {
            if let Err(error) = tdlib_rs::functions::set_network_type(None, client).await {
                eprintln!("setNetworkType: {} {}", error.code, error.message);
            }
        })
        .detach();
    }

    /// The open chat or topic for the title of the window
    fn tray_chat(&self) -> Option<(String, i32)> {
        let chat = self.chat(self.selected?)?;
        let topic = self.thread.as_ref().and_then(|thread| self.forums.topic(thread.chat, thread.topic?));
        Some(match topic {
            Some(topic) => (topic.name.clone(), 0),
            None if chat.id == self.me => (t("lng_saved_messages").into(), chat.unread),
            None => (chat.title.clone(), chat.unread),
        })
    }

    /// The number of what is unread, as the user wants it counted
    pub fn unread_chats(&self) -> u32 {
        self.unread_counted(self.layout.count_muted)
    }

    fn unread_counted(&self, muted: bool) -> u32 {
        let messages = self.layout.count_messages;
        let main = |chat: &&crate::telegram::model::Chat| chat.lists.contains_key(&crate::telegram::model::ALL);
        let chats = self.chats.iter().filter(main).filter(|chat| chat.is_unread() && (muted || !chat.muted));
        // A chat that was only marked as unread counts for one.
        chats.map(|chat| if messages { chat.unread.max(1) as u32 } else { 1 }).sum()
    }

    /// What of this account is on its way: the files that are sent, a story,
    /// the files that were asked for here and in mini apps, and the export of a chat
    fn breaks(&self, account: EntityId) -> [bool; 3] {
        let downloads = !crate::media::download_bar::waited(account).is_empty() || self.app_files_run() || crate::media::save::copies();
        let files = |message: &Message| message.way == Way::Sending && (message.media.is_some() || message.card.is_some());
        let uploads = self.chats.iter().any(|chat| chat.messages.iter().any(files) || self.tales.going(chat.id).is_some());
        let uploads = uploads || self.tales.going(self.me).is_some();
        [self.export.is_running(), uploads, downloads]
    }

    /// Application::preventsQuit: leaves, or asks when something would be
    /// broken off. Nothing is asked behind the passcode. Returns whether it asks.
    pub fn quit(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.quit_for(false, window, cx)
    }

    /// The same with `again` for a program that starts anew right after that:
    /// Core::Restart.
    pub fn quit_for(&mut self, again: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // Whoever presses Ctrl+Q over the question still gets the start that was asked for.
        let again = again || matches!(self.dialog, Some(Dialog::Quit(_, true)));
        let mut all = self.breaks(cx.entity_id());
        for view in self.room_others(cx) {
            let theirs = view.read(cx).breaks(view.entity_id());
            all = std::array::from_fn(|at| all[at] || theirs[at]);
        }
        match Breaks::of(all).filter(|_| !lock::on()) {
            Some(breaks) => {
                self.ask(Dialog::Quit(breaks, again), window, cx);
                true
            }
            None => {
                self.quit_now(again, window, cx);
                false
            }
        }
    }

    /// There is nothing to ask about any more.
    pub fn quit_now(&mut self, again: bool, window: &Window, cx: &mut Context<Self>) {
        if again && let Err(error) = crate::app::restart::start() {
            return self.notify_user(say("own_restart_failed", &[("error", &error)]), cx);
        }
        self.leave(window, cx);
    }

    pub fn leave(&mut self, window: &Window, cx: &mut Context<Self>) {
        self.note_window(window);
        self.layout.save();
        if self.layout.place.system {
            self.toaster.all.clear(cx);
            system_notes::finish();
        }
        cx.quit();
    }

    /// The cross of the window: whether it may really be closed.
    pub fn on_cross(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.note_window(window);
        self.layout.save();
        if self.viewer_covers() || self.story.is_some() {
            self.close_viewer(window, cx);
            self.close_story(window, cx);
            return false;
        }
        if self.layout.no_tray_icon && self.layout.to_taskbar {
            window.minimize_window();
            return false;
        }
        if self.layout.no_tray || !ADDED.load(Ordering::Relaxed) {
            // The accounts go with the window, and with them what they still
            // have to do at the end: on_app_quit asks only those that live.
            self.quit(window, cx);
            return false;
        }
        self.tray_tip(cx);
        hide(window, cx);
        false
    }

    /// Once and never again: seenTrayTooltip
    fn tray_tip(&mut self, cx: &mut Context<Self>) {
        if ADDED.load(Ordering::Relaxed) && !self.layout.tray_told {
            self.change_layout(|layout| layout.tray_told = true, cx);
            post(STILL_HERE);
        }
    }

    fn toggle_send_to(&mut self, cx: &mut Context<Self>) {
        let Some(on) = self.settings.as_ref().map(|settings| !settings.send_to) else { return };
        // Made-up chats must not change Windows.
        if self.td.is_some()
            && let Err(error) = keep_send_to(on)
        {
            self.notify_user(say("own_could_not_change_the", &[("message", &error.message())]), cx);
            return;
        }
        self.change_settings(|settings| settings.send_to = on, cx);
    }

    pub fn load_system(&mut self, cx: &mut Context<Self>) {
        self.links_look();
        if self.td.is_some() {
            let there = send_to_place().is_some_and(|place| place.exists());
            self.change_settings(
                |settings| (settings.autostart, settings.send_to) = (starts_with_windows(), there),
                cx,
            );
        }
    }

    fn toggle_autostart(&mut self, cx: &mut Context<Self>) {
        let Some(on) = self.settings.as_ref().map(|settings| !settings.autostart) else { return };
        // Made-up chats must not change Windows.
        if self.td.is_some()
            && let Err(error) = start_with_windows(on)
        {
            self.notify_user(say("own_could_not_change_the", &[("message", &error.message())]), cx);
            return;
        }
        self.change_settings(|settings| settings.autostart = on, cx);
    }

    pub fn system_page(&self, autostart: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        use crate::settings::window::{gap, head, note, toggle};
        let layout = &self.layout;
        let mut page = vec![
            head(t("own_start")).into_any_element(),
            toggle("autostart", t("own_launch_with_windows"), autostart)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_autostart(cx)))
                .into_any_element(),
        ];
        if autostart {
            let row = toggle("start-in-tray", t("own_launch_minimized_to_the"), !layout.start_open);
            page.push(
                row.on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.start_open = !layout.start_open, cx)
                }))
                .into_any_element(),
            );
        }
        page.push(
            toggle("restore-windows", t("lng_settings_restore_windows"), layout.rooms_come)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| (layout.rooms_come, layout.rooms_asked) = (!layout.rooms_come, true), cx)
                }))
                .into_any_element(),
        );
        page.extend([
            gap().into_any_element(),
            head(t("own_closing")).into_any_element(),
        ]);
        if layout.no_tray_icon {
            let row = toggle("close-to-taskbar", t("lng_settings_close_to_taskbar"), layout.to_taskbar);
            page.push(
                row.on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.to_taskbar = !layout.to_taskbar, cx)
                }))
                .into_any_element(),
            );
        } else {
            let row = toggle("close-to-tray", t("own_close_to_the_tray"), !layout.no_tray);
            page.push(
                row.on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_tray = !layout.no_tray, cx)
                }))
                .into_any_element(),
            );
            page.push(note(t("own_the_minimized_program_stays")).into_any_element());
        }
        // WorkMode: one of the two is always there.
        page.extend([
            gap().into_any_element(),
            head(t("lng_settings_system_integration")).into_any_element(),
            toggle("show-tray", t("lng_settings_workmode_tray"), !layout.no_tray_icon)
                .on_click(cx.listener(|this, _, _, cx| {
                    let flip = |layout: &mut Layout| {
                        (layout.no_tray_icon, layout.no_button) = (!layout.no_tray_icon, layout.no_tray_icon && layout.no_button)
                    };
                    this.change_layout(flip, cx)
                }))
                .into_any_element(),
            toggle("show-taskbar", t("lng_settings_workmode_window"), !layout.no_button)
                .on_click(cx.listener(|this, _, _, cx| {
                    let flip = |layout: &mut Layout| {
                        (layout.no_button, layout.no_tray_icon) = (!layout.no_button, layout.no_button && layout.no_tray_icon)
                    };
                    this.change_layout(flip, cx)
                }))
                .into_any_element(),
        ]);
        if !layout.no_tray_icon {
            let row = toggle("plain-icon", t("lng_settings_monochrome_icon"), layout.plain_icon);
            page.push(
                row.on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.plain_icon = !layout.plain_icon, cx)
                }))
                .into_any_element(),
            );
        }
        let send_to = self.settings.as_ref().is_some_and(|settings| settings.send_to);
        page.push(
            toggle("send-to", t("own_send_to_menu"), send_to)
                .on_click(cx.listener(|this, _, _, cx| this.toggle_send_to(cx)))
                .into_any_element(),
        );
        page.extend(self.system_notes_rows(cx));
        page.extend([
            gap().into_any_element(),
            head(t("lng_settings_window_system")).into_any_element(),
            toggle("native-frame", t("lng_settings_native_frame"), layout.native_frame)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.native_frame = !layout.native_frame, cx)
                }))
                .into_any_element(),
            toggle("title-chat", t("lng_settings_title_chat_name"), !layout.no_title_chat)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_title_chat = !layout.no_title_chat, cx)
                }))
                .into_any_element(),
        ]);
        if self.peers.borrow().len() > 1 {
            let row = toggle("title-account", t("lng_settings_title_account_name"), !layout.no_title_account);
            page.push(
                row.on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_title_account = !layout.no_title_account, cx)
                }))
                .into_any_element(),
            );
        }
        page.extend([
            toggle("title-unread", t("lng_settings_title_total_count"), !layout.no_title_count)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_title_count = !layout.no_title_count, cx)
                }))
                .into_any_element(),
            gap().into_any_element(),
        ]);
        page.extend(self.links_rows(cx));
        // BuildExportSection
        page.extend([
            gap().into_any_element(),
            crate::settings::window::row("export-data", t("lng_settings_export_data"), String::new())
                .on_click(cx.listener(|this, _, window, cx| this.export_ask(crate::export::What::Account, window, cx)))
                .into_any_element(),
        ]);
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn another_copy_can_give_only_a_link() {
        let made = |kind, text: &[u8]| {
            given(&COPYDATASTRUCT { dwData: kind, cbData: text.len() as u32, lpData: text.as_ptr() as *mut _ })
        };
        assert_eq!(made(LINK, b"tg://resolve?domain=durov").as_deref(), Some("tg://resolve?domain=durov"));
        assert_eq!(made(0, b"tg://resolve?domain=durov"), None);
        assert_eq!(made(LINK, b"--quit"), None);
        assert_eq!(made(LINK, b"tg://\xff\xfe"), None);
        assert_eq!(made(LINK, &[b"tg://".as_slice(), &[b'a'; outside::LONGEST]].concat()), None);
        assert_eq!(given(&COPYDATASTRUCT::default()), None);
    }

    /// The whole way of a link, to a window of this test
    #[test]
    fn a_link_crosses_to_the_other_window() {
        let class = w!("RustgramTray-test");
        // SAFETY: the class and the window belong to this thread.
        let window = unsafe {
            let module = GetModuleHandleW(None).unwrap().into();
            RegisterClassW(&WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: module,
                lpszClassName: class,
                ..Default::default()
            });
            let parent = Some(HWND_MESSAGE);
            CreateWindowExW(WINDOW_EX_STYLE(0), class, NAME, WS_POPUP, 0, 0, 0, 0, parent, None, Some(module), None)
        };
        let window = window.unwrap();
        assert!(give(window, "https://t.me/addtheme/night"));
        assert!(!give(window, "https://example.com"));
        // SAFETY: the test has made this window itself.
        unsafe { DestroyWindow(window) }.unwrap();
    }

    #[test]
    fn one_folder_is_opened_by_one_copy() {
        let root = std::path::Path::new(r"Q:\made up\build");
        let of = |root, told| folder_names(root, told).map(|name| name.to_string());
        let (usual, other) = (of(root, false), of(std::path::Path::new(r"q:\Made Up\BUILD\"), true));
        // Both take the same mutex, and each looks for the window of the other.
        assert_eq!(usual[0], other[0]);
        assert_eq!((&*other[1], &*usual[1]), ("RustgramTray", &*format!("RustgramTray{}", home::mark_of(root))));
        assert_ne!(usual[0], of(std::path::Path::new(r"Q:\made up\build 2"), false)[0]);
        // The usual copy is found by its old names.
        // SAFETY: both are static.
        assert_eq!(unsafe { (names().0.to_string().unwrap(), names().1.to_string().unwrap()) }, ("Local\\Rustgram".into(), "RustgramTray".into()));
        assert_eq!((entry("").to_string(), entry("-1a").to_string()), ("Rustgram".to_string(), "Rustgram-1a".to_string()));
    }

    /// A mutex and a window of this test, and the other copies are its threads.
    #[test]
    fn the_second_copy_wakes_the_first_one() {
        let class = w!("RustgramTray-test-2");
        let comes = |message| {
            // SAFETY: the names are static.
            let other = move || hand_over(w!("Local\\Rustgram-test-2"), w!("RustgramTray-test-2"), message, None);
            std::thread::spawn(other).join().unwrap()
        };
        // Its thread is over, and so is its right to the mutex.
        assert!(!comes(OPEN));
        assert!(!hand_over(w!("Local\\Rustgram-test-2"), class, OPEN, None));
        // SAFETY: the class and the window belong to this thread.
        let window = unsafe {
            let module = GetModuleHandleW(None).unwrap().into();
            RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(on_message), hInstance: module, lpszClassName: class, ..Default::default() });
            CreateWindowExW(WINDOW_EX_STYLE(0), class, NAME, WS_POPUP, 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(module), None)
        };
        assert!(comes(OPEN));
        // SAFETY: the test has made this window itself.
        unsafe { DestroyWindow(window.unwrap()) }.unwrap();
    }

    #[test]
    fn the_command_has_quotes() {
        assert!(command().unwrap().starts_with('"'));
        assert!(command().unwrap().ends_with("\" --autostart"));
    }

    #[test]
    fn the_menu_knows_what_is_there() {
        let name = "Анна & Борис, у которых очень длинное имя";
        let accounts = vec![(1, "Первый".to_string()), (4, name.to_string())];
        let known = Known { accounts, quiet: true, ..Known::NOTHING };
        let does = |front, locked, known: &Known| {
            rows(front, locked, known).into_iter().map(|row| row.map(|(event, _)| event)).collect::<Vec<_>>()
        };
        let (quiet, quit) = (Some(Event::Quiet), Some(Event::Quit));
        let accounts = [None, Some(Event::Account(1)), Some(Event::Account(4))];
        assert_eq!(does(false, false, &known), [&[Some(Event::Open), quiet, quit][..], &accounts].concat());
        assert_eq!(does(true, true, &known), [Some(Event::Hide), quit]);
        assert_eq!(does(false, false, &Known::NOTHING), [Some(Event::Open), quiet, quit]);
        let last = rows(false, false, &known).pop().unwrap().unwrap().1;
        assert_eq!(last, "Анна && Борис, у которых очень...");
    }

    #[test]
    fn the_title_names_the_chat() {
        let chat = |unread| Some(("Паша".to_string(), unread));
        assert_eq!(title(None, "", 0), "Rustgram");
        assert_eq!(title(None, "", 7), "Rustgram (7)");
        assert_eq!(title(None, "Анна", 7), "Анна (7)");
        assert_eq!(title(chat(0), "", 0), "Паша");
        assert_eq!(title(chat(2), "", 7), "(2) Паша – (7)");
        assert_eq!(title(chat(2), "Анна", 7), "(2) Паша @ Анна (7)");
    }

    #[test]
    fn where_the_program_has_gone_fits_the_balloon() {
        let data = still_here(HWND::default());
        let words = String::from_utf16_lossy(&data.szInfo);
        assert!(words.starts_with("Rustgram ") && !words.contains("Telegram"));
        // All of it is there, and a zero behind it.
        let whole: Vec<u16> = t("lng_tray_icon_text").encode_utf16().collect();
        assert_eq!(words.trim_end_matches('\0').encode_utf16().count(), whole.len());
        let mut short = [7u16; 4];
        put(&mut short, "abcdef");
        assert_eq!(short, [97, 98, 99, 7]);
    }

    #[test]
    fn what_would_be_broken_off_is_asked_about_in_order() {
        assert_eq!(Breaks::of([false; 3]), None);
        assert_eq!(Breaks::of([true; 3]), Some(Breaks::Export));
        assert_eq!(Breaks::of([false, true, true]), Some(Breaks::Upload));
        assert_eq!(Breaks::of([false, false, true]), Some(Breaks::Download));
    }

    #[test]
    fn the_tip_counts_chats() {
        assert_eq!(tip(0), "Rustgram");
        assert_eq!(tip(7), "Rustgram (7)");
        assert!(tip(u32::MAX).encode_utf16().count() < 128);
    }
}
