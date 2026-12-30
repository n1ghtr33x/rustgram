//! A window with a web page in it, drawn by the WebView2 that Windows has.
//! Only mini apps of bots and pages of payment providers are shown this way.
//!
//! Nothing here may run while GPUI is busy, because Windows tells GPUI's window
//! at once that another one opens or closes. So `open` belongs into a task, and
//! the rest only posts messages to the window.

use crate::kit::lang::t;
use crate::app::hidden;
use anyhow::{Context as _, Result, ensure};
use futures::channel::mpsc::UnboundedSender;
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::Path,
    rc::Rc,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DownloadStartingEventHandler, Microsoft::Web::WebView2::Win32::*,
    NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, WebMessageReceivedEventHandler,
    take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{COLORREF, HWND, LPARAM, LRESULT, POINT, RECT, WPARAM},
        Graphics::{
            Dwm::{DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute},
            Gdi::*,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{HiDpi::GetDpiForWindow, WindowsAndMessaging::*},
    },
    core::{HSTRING, Interface, PCWSTR, PWSTR, w},
};

const CLASS: PCWSTR = w!("RustgramWeb");
const BUTTON: i32 = 48;
const BACK: i32 = 40;
/// Our own messages: laying out anew, running scripts, going away.
const LAY: u32 = WM_APP + 1;
const RUN: u32 = WM_APP + 2;
const LEAVE: u32 = WM_APP + 3;

/// Gives the page the way to talk that it knows from Telegram Desktop.
const SCRIPT: &str = include_str!("webview.js");

pub enum Event {
    /// The page has sent this through `TelegramWebviewProxy`.
    Message(String),
    /// The page wants to open an address elsewhere.
    Link(String),
    Main,
    Second,
    Back,
    /// The user wants to close the window.
    Closed,
    Failed(String),
}

pub enum Page {
    Url(String),
    /// Made up for looking at the program without an account
    Html(&'static str),
}

/// A button of the page that is drawn below it.
#[derive(Clone, Default)]
pub struct Strip {
    pub shown: bool,
    pub active: bool,
    pub text: String,
    /// 0xRRGGBB
    pub bg: u32,
    pub fg: u32,
}

struct Inner {
    hwnd: HWND,
    events: UnboundedSender<Event>,
    controller: RefCell<Option<ICoreWebView2Controller>>,
    scripts: RefCell<Vec<String>>,
    main: RefCell<Strip>,
    second: RefCell<Strip>,
    back: Cell<bool>,
    bg: u32,
    fg: u32,
    made_up: bool,
}

thread_local! {
    static OPEN: RefCell<HashMap<isize, Rc<Inner>>> = RefCell::default();
}

fn find(hwnd: HWND) -> Option<Rc<Inner>> {
    OPEN.with_borrow(|open| open.get(&(hwnd.0 as isize)).cloned())
}

fn colorref(rgb: u32) -> COLORREF {
    COLORREF((rgb & 0xFF) << 16 | rgb & 0xFF00 | rgb >> 16 & 0xFF)
}

/// Whether a page may be shown in the window.
fn is_safe(url: &str) -> bool {
    let start = |part: &str| url.get(..part.len()).is_some_and(|s| s.eq_ignore_ascii_case(part));
    start("https://") || url == "about:blank"
}

/// Closes the window when dropped.
pub struct WebWindow(isize);

impl Drop for WebWindow {
    fn drop(&mut self) {
        self.post(LEAVE);
    }
}

impl WebWindow {
    /// `near` is the window to appear over; `size` is without scaling.
    pub fn open(
        near: Option<isize>,
        title: &str,
        size: (i32, i32),
        (bg, fg): (u32, u32),
        page: Page,
        data: &Path,
        events: UnboundedSender<Event>,
    ) -> Result<Self> {
        let made_up = matches!(page, Page::Html(_));
        if let Page::Url(url) = &page {
            ensure!(is_safe(url), "not a safe address");
        }
        // SAFETY: plain window functions with valid arguments, on the main thread.
        let hwnd = unsafe {
            let instance = GetModuleHandleW(None)?.into();
            let class = WNDCLASSW {
                lpfnWndProc: Some(on_message),
                hInstance: instance,
                hCursor: LoadCursorW(None, IDC_ARROW)?,
                lpszClassName: CLASS,
                ..Default::default()
            };
            // Fails when it is there already.
            RegisterClassW(&class);
            let near = near.map(|near| HWND(near as *mut _));
            let mut over = RECT::default();
            if let Some(near) = near {
                GetWindowRect(near, &mut over)?;
            }
            let dpi = near.map_or(96, |near| GetDpiForWindow(near)).max(96) as i32;
            let (w, h) = (size.0 * dpi / 96, size.1 * dpi / 96);
            let (x, y, style) = if hidden::on() {
                (-30000, -30000, WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE)
            } else {
                let x = (over.left + over.right - w) / 2;
                ((x).max(over.left), (over.top + over.bottom - h).max(0) / 2, WS_EX_APPWINDOW)
            };
            let title = HSTRING::from(title);
            let style2 = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
            CreateWindowExW(style, CLASS, &title, style2, x, y, w, h, None, None, Some(instance), None)?
        };
        let inner = Rc::new(Inner {
            hwnd,
            events,
            controller: RefCell::default(),
            scripts: RefCell::default(),
            main: RefCell::default(),
            second: RefCell::default(),
            back: Cell::new(false),
            bg,
            fg,
            made_up,
        });
        OPEN.with_borrow_mut(|open| open.insert(hwnd.0 as isize, inner.clone()));
        let this = Self(hwnd.0 as isize);
        // SAFETY: as above.
        unsafe {
            let dark = 1i32;
            let caption = colorref(bg);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &dark as *const _ as _, 4);
            let _ = DwmSetWindowAttribute(hwnd, DWMWA_CAPTION_COLOR, &caption as *const _ as _, 4);
            let _ = ShowWindow(hwnd, if hidden::on() { SW_SHOWNOACTIVATE } else { SW_SHOW });
        }
        inner.start(page, data)?;
        Ok(this)
    }

    fn post(&self, message: u32) {
        // SAFETY: a message for a window; one that is gone is an error without harm.
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), message, WPARAM(0), LPARAM(0)) };
    }

    fn inner(&self) -> Option<Rc<Inner>> {
        find(HWND(self.0 as *mut _))
    }

    pub fn run(&self, script: String) {
        if let Some(inner) = self.inner() {
            inner.scripts.borrow_mut().push(script);
            self.post(RUN);
        }
    }

    pub fn set_strip(&self, second: bool, change: impl FnOnce(&mut Strip)) {
        if let Some(inner) = self.inner() {
            change(&mut if second { &inner.second } else { &inner.main }.borrow_mut());
            self.post(LAY);
        }
    }

    pub fn set_back(&self, shown: bool) {
        if let Some(inner) = self.inner() {
            inner.back.set(shown);
            self.post(LAY);
        }
    }
}

impl Inner {
    fn tell(&self, event: Event) {
        let _ = self.events.unbounded_send(event);
    }

    fn start(self: &Rc<Self>, page: Page, data: &Path) -> Result<()> {
        let hwnd = self.hwnd;
        let failed = |hwnd, error: windows::core::Error| {
            if let Some(inner) = find(hwnd) {
                inner.tell(Event::Failed(error.message()));
            }
        };
        let made = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
            move |result, environment| {
                let start = || {
                    result?;
                    let environment = environment.ok_or_else(windows::core::Error::empty)?;
                    let ready = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
                        move |result, controller| {
                            let show = || {
                                result?;
                                let controller =
                                    controller.ok_or_else(windows::core::Error::empty)?;
                                match find(hwnd) {
                                    Some(inner) => inner.set_up(controller, page),
                                    // The window has been closed meanwhile.
                                    None => unsafe { controller.Close() },
                                }
                            };
                            if let Err(error) = show() {
                                failed(hwnd, error);
                            }
                            Ok(())
                        },
                    ));
                    // SAFETY: a COM call with valid arguments.
                    if find(hwnd).is_some() {
                        unsafe { environment.CreateCoreWebView2Controller(hwnd, &ready)? };
                    }
                    Ok(())
                };
                if let Err(error) = start() {
                    failed(hwnd, error);
                }
                Ok(())
            },
        ));
        // SAFETY: a call with valid arguments.
        unsafe {
            CreateCoreWebView2EnvironmentWithOptions(
                PCWSTR::null(),
                &HSTRING::from(data.as_os_str()),
                None,
                &made,
            )
        }
        .context("WebView2 is missing")
    }

    fn set_up(
        self: &Rc<Self>,
        controller: ICoreWebView2Controller,
        page: Page,
    ) -> windows::core::Result<()> {
        // The handlers find the window by its handle, so that it can go away.
        let hwnd = self.hwnd;
        let made_up = self.made_up;
        let tell = move |event| {
            if let Some(inner) = find(hwnd) {
                inner.tell(event);
            }
        };
        let mut token = 0;
        // SAFETY: COM calls with valid arguments.
        unsafe {
            let view = controller.CoreWebView2()?;
            let settings = view.Settings()?;
            settings.SetAreDevToolsEnabled(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings4>() {
                settings.SetIsPasswordAutosaveEnabled(false)?;
                settings.SetIsGeneralAutofillEnabled(false)?;
            }
            if let Ok(controller) = controller.cast::<ICoreWebView2Controller2>() {
                let [_, r, g, b] = self.bg.to_be_bytes();
                controller.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR { A: 255, R: r, G: g, B: b })?;
            }
            if hidden::on()
                && let Ok(view) = view.cast::<ICoreWebView2_8>()
            {
                view.SetIsMuted(true)?;
            }
            view.add_WebMessageReceived(
                &WebMessageReceivedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut text = PWSTR::null();
                        args.TryGetWebMessageAsString(&mut text)?;
                        tell(Event::Message(take_pwstr(text)));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            view.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        args.SetHandled(true)?;
                        let mut url = PWSTR::null();
                        args.Uri(&mut url)?;
                        tell(Event::Link(take_pwstr(url)));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            view.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let mut url = PWSTR::null();
                        args.Uri(&mut url)?;
                        let url = take_pwstr(url);
                        let own = made_up && url.starts_with("data:");
                        if !own && (!is_safe(&url) || crate::messages::interact::is_telegram(&url)) {
                            args.SetCancel(true)?;
                            tell(Event::Link(url));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            // The camera, the microphone, the place and the like stay closed.
            view.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            if let Ok(view) = view.cast::<ICoreWebView2_4>() {
                view.add_DownloadStarting(
                    &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                        if let Some(args) = args {
                            args.SetCancel(true)?;
                        }
                        Ok(())
                    })),
                    &mut token,
                )?;
            }
            view.add_ProcessFailed(
                &ProcessFailedEventHandler::create(Box::new(move |_, _| {
                    tell(Event::Failed(t("own_the_page_has_stopped").into()));
                    Ok(())
                })),
                &mut token,
            )?;
            *self.controller.borrow_mut() = Some(controller.clone());
            self.lay();
            controller.SetIsVisible(true)?;
            let ready = view.clone();
            view.AddScriptToExecuteOnDocumentCreated(
                &HSTRING::from(SCRIPT),
                &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                    move |_, _| match &page {
                        Page::Url(url) => ready.Navigate(&HSTRING::from(url)),
                        Page::Html(html) => ready.NavigateToString(&HSTRING::from(*html)),
                    },
                )),
            )
        }
    }

    fn dpi(&self) -> i32 {
        // SAFETY: a plain call.
        unsafe { GetDpiForWindow(self.hwnd) }.max(96) as i32
    }

    /// The places of the way back, the page and the two buttons.
    fn places(&self) -> (RECT, RECT, RECT, RECT) {
        let mut all = RECT::default();
        // SAFETY: a plain call.
        let _ = unsafe { GetClientRect(self.hwnd, &mut all) };
        let scaled = |n: i32| n * self.dpi() / 96;
        let height = |strip: &RefCell<Strip>| if strip.borrow().shown { scaled(BUTTON) } else { 0 };
        let top = if self.back.get() { scaled(BACK) } else { 0 };
        let main = (all.bottom - height(&self.main)).max(0);
        let second = (main - height(&self.second)).max(0);
        (
            RECT { bottom: top, ..all },
            RECT { top, bottom: second.max(top), ..all },
            RECT { top: main, ..all },
            RECT { top: second, bottom: main, ..all },
        )
    }

    fn lay(&self) {
        let (_, page, _, _) = self.places();
        let controller = self.controller.borrow().clone();
        // SAFETY: plain calls.
        unsafe {
            if let Some(controller) = controller {
                let _ = controller.SetBounds(page);
            }
            let _ = InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn paint(&self) {
        let (back, page, main, second) = self.places();
        // SAFETY: what is made for drawing is given back below.
        unsafe {
            let mut state = PAINTSTRUCT::default();
            let dc = BeginPaint(self.hwnd, &mut state);
            let font = CreateFontW(
                -(15 * self.dpi() / 96),
                0,
                0,
                0,
                FW_SEMIBOLD.0 as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET,
                OUT_DEFAULT_PRECIS,
                CLIP_DEFAULT_PRECIS,
                CLEARTYPE_QUALITY,
                0,
                w!("Segoe UI"),
            );
            let old = SelectObject(dc, font.into());
            SetBkMode(dc, TRANSPARENT);
            let draw = |mut place: RECT, bg: u32, fg: u32, text: &str, flags| {
                let brush = CreateSolidBrush(colorref(bg));
                FillRect(dc, &place, brush);
                let _ = DeleteObject(brush.into());
                SetTextColor(dc, colorref(fg));
                place.left += 16 * self.dpi() / 96;
                place.right -= 16 * self.dpi() / 96;
                let mut text: Vec<u16> = text.encode_utf16().collect();
                if !text.is_empty() {
                    let flags = flags | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS;
                    DrawTextW(dc, &mut text, &mut place, flags);
                }
            };
            draw(back, self.bg, self.fg, t("own_back"), DT_LEFT);
            if self.controller.borrow().is_none() {
                draw(page, self.bg, self.fg, t("lng_community_chat_loading"), DT_CENTER);
            }
            for (strip, place) in [(&self.main, main), (&self.second, second)] {
                let strip = strip.borrow();
                if strip.shown {
                    let fg = if strip.active { strip.fg } else { mix(strip.fg, strip.bg) };
                    draw(place, strip.bg, fg, &strip.text, DT_CENTER);
                }
            }
            SelectObject(dc, old);
            let _ = DeleteObject(font.into());
            let _ = EndPaint(self.hwnd, &state);
        }
    }

    fn click(&self, x: i32, y: i32) {
        let (back, _, main, second) = self.places();
        // SAFETY: a plain call.
        let inside = |place: RECT| unsafe { PtInRect(&place, POINT { x, y }) }.as_bool();
        let ready = |strip: &RefCell<Strip>| strip.borrow().shown && strip.borrow().active;
        if inside(back) {
            self.tell(Event::Back);
        } else if inside(main) && ready(&self.main) {
            self.tell(Event::Main);
        } else if inside(second) && ready(&self.second) {
            self.tell(Event::Second);
        }
    }

    fn run_scripts(&self) {
        let controller = self.controller.borrow().clone();
        // SAFETY: COM calls with valid arguments.
        let Some(view) = controller.and_then(|c| unsafe { c.CoreWebView2() }.ok()) else { return };
        for script in self.scripts.take() {
            let _ = unsafe { view.ExecuteScript(&HSTRING::from(script), None) };
        }
    }
}

/// Halfway between two colours
fn mix(a: u32, b: u32) -> u32 {
    ((a & 0xFEFEFE) >> 1) + ((b & 0xFEFEFE) >> 1)
}

extern "system" fn on_message(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the usual handling of messages; the pointer comes from Windows.
    unsafe {
        let Some(inner) = find(hwnd) else { return DefWindowProcW(hwnd, message, w, l) };
        match message {
            WM_SIZE | LAY => inner.lay(),
            RUN => inner.run_scripts(),
            WM_PAINT => inner.paint(),
            WM_ERASEBKGND => return LRESULT(1),
            WM_LBUTTONUP => inner.click(l.0 as i16 as i32, (l.0 >> 16) as i16 as i32),
            WM_SETFOCUS => {
                if let Some(controller) = inner.controller.borrow().clone() {
                    let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            WM_MOVE => {
                if let Some(controller) = inner.controller.borrow().clone() {
                    let _ = controller.NotifyParentWindowPositionChanged();
                }
            }
            WM_DPICHANGED => {
                let to = &*(l.0 as *const RECT);
                let (w, h) = (to.right - to.left, to.bottom - to.top);
                let _ = SetWindowPos(hwnd, None, to.left, to.top, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            }
            WM_CLOSE => inner.tell(Event::Closed),
            LEAVE => {
                let controller = inner.controller.take();
                OPEN.with_borrow_mut(|open| open.remove(&(hwnd.0 as isize)));
                if let Some(controller) = controller {
                    let _ = controller.Close();
                }
                let _ = DestroyWindow(hwnd);
            }
            _ => return DefWindowProcW(hwnd, message, w, l),
        }
        LRESULT(0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_safe_pages_are_shown() {
        assert!(is_safe("https://example.com/app") && is_safe("HTTPS://example.com"));
        for url in ["http://example.com", "file:///C:/x", "javascript:1", "data:text/html,1", "tg://a", ""] {
            assert!(!is_safe(url), "{url}");
        }
        assert_eq!(colorref(0x112233).0, 0x332211);
    }
}
