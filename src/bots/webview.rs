//! A web page inside of a window of the program, shown by the WebView2 that
//! Windows has. Only mini apps of bots and pages of payment providers are
//! shown this way, and all of them are strangers: a page gets nothing here but
//! a way to ask, and `webapp` decides about what it asks for.
//!
//! The page has a window of its own in the one that GPUI draws, see `panel`.
//! Nothing here may run while GPUI is busy, because Windows tells its window
//! at once what happens to the other one. So `open` belongs into a task, and
//! the rest only leaves jobs for the window of the page.

use crate::kit::lang::t;
use crate::app::hidden;
use anyhow::{Context as _, Result, ensure};
use futures::channel::{mpsc::UnboundedSender, oneshot};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::{Path, PathBuf},
    rc::Rc,
};
use webview2_com::{
    AddScriptToExecuteOnDocumentCreatedCompletedHandler, CapturePreviewCompletedHandler,
    CreateCoreWebView2ControllerCompletedHandler, CreateCoreWebView2EnvironmentCompletedHandler,
    DownloadStartingEventHandler, LaunchingExternalUriSchemeEventHandler,
    Microsoft::Web::WebView2::Win32::*,
    NavigationCompletedEventHandler, NavigationStartingEventHandler, NewWindowRequestedEventHandler,
    PermissionRequestedEventHandler, ProcessFailedEventHandler, WebMessageReceivedEventHandler,
    take_pwstr,
};
use windows::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        System::{
            Com::{ISequentialStream, IStream, STREAM_SEEK_SET},
            LibraryLoader::GetModuleHandleW,
        },
        UI::{
            Input::KeyboardAndMouse::{GetActiveWindow, SetFocus},
            Shell::SHCreateMemStream,
            WindowsAndMessaging::*,
        },
    },
    core::{BOOL, HSTRING, Interface, PCWSTR, PWSTR, w},
};

const CLASS: PCWSTR = w!("RustgramWeb");
/// Our own messages: there are jobs, and the window has to go.
const WORK: u32 = WM_APP + 1;
const LEAVE: u32 = WM_APP + 2;
/// A longer message of a page is dropped. What an app may keep on the device
/// has to fit in: 5 MB, and twice that when all of it is written as `\"`.
const LONGEST: usize = 12 << 20;
/// So many events may wait for the program. A page that sends more is not heard.
const WAITING: usize = 256;

/// The address of the made-up page
const MADE_UP: &str = "rustgram.example";

/// Gives the page the way to talk that it knows from Telegram Desktop.
const SCRIPT: &str = include_str!("webview.js");

/// What a page may want of the computer
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Permit {
    Camera,
    Microphone,
    Place,
}

#[derive(Debug)]
pub enum Event {
    /// The page has sent this through `TelegramWebviewProxy`.
    Message(String),
    /// The page wants to open an address elsewhere, and whether by a click.
    Link(String, bool),
    /// The user has pressed a key or the mouse in the page.
    Touched,
    /// The page is there.
    Loaded,
    /// The page wants this; the number is for the answer.
    Permit(Permit, u32),
    Main,
    Second,
    Back,
    /// An entry of the menu of the window
    Menu(super::panel::Entry),
    /// A button of the question over the page, or none of them, and its number
    Answer(u64, Option<usize>),
    /// The colours of the program are other ones.
    Theme,
    /// The user wants to close the window.
    Closed,
    Failed(String),
}

pub enum Page {
    Url(String),
    /// Made up for looking at the program without an account. It gets an
    /// address that no net knows: only a page with one may ask for the camera.
    Html(&'static str),
}

/// What the window of the page has to do, once GPUI is not busy.
pub enum Job {
    /// Where it is in the window around it, in pixels of the screen
    Place(RECT),
    Show(bool),
    /// The keys go to the page.
    Focus,
    Run(String),
    Reload,
    /// A PNG of what the page shows
    Picture(oneshot::Sender<Vec<u8>>),
    /// The answer to `Event::Permit`
    Permit(u32, bool),
    /// 0xRRGGBB behind the page
    Back(u32),
}

struct Inner {
    hwnd: HWND,
    parent: HWND,
    events: UnboundedSender<Event>,
    controller: RefCell<Option<ICoreWebView2Controller>>,
    jobs: RefCell<Vec<Job>>,
    /// What the page has asked for and gets no answer yet
    permits: RefCell<HashMap<u32, (ICoreWebView2PermissionRequestedEventArgs, ICoreWebView2Deferral)>>,
    permit: Cell<u32>,
    back: Cell<u32>,
    /// The script tells with this word that the user has touched the page,
    /// and the page does not know it.
    secret: String,
    /// The folder of the made-up page
    made_up: Option<PathBuf>,
    /// Whoever waits for the window to be gone
    _gone: oneshot::Sender<()>,
}

thread_local! {
    static OPEN: RefCell<HashMap<isize, Rc<Inner>>> = RefCell::default();
}

fn find(hwnd: HWND) -> Option<Rc<Inner>> {
    OPEN.with_borrow(|open| open.get(&(hwnd.0 as isize)).cloned())
}

/// Whether a page may be shown in the window.
pub fn is_safe(url: &str) -> bool {
    let start = |part: &str| url.get(..part.len()).is_some_and(|s| s.eq_ignore_ascii_case(part));
    start("https://") || url == "about:blank"
}

/// The script with the secret in it. Only our own script sees it: it stands
/// inside of a function that the page cannot get at.
fn script(secret: &str) -> String {
    SCRIPT.replace("%SECRET%", secret)
}

/// The window of a page. It goes when this is dropped.
pub struct WebPage(isize);

impl Drop for WebPage {
    fn drop(&mut self) {
        self.post(LEAVE);
    }
}

impl WebPage {
    /// `parent` is the window around it. The page stays out of sight until it
    /// is told to `Show`. The receiver ends when the window is gone.
    pub fn open(
        parent: isize,
        back: u32,
        page: Page,
        data: &Path,
        events: UnboundedSender<Event>,
    ) -> Result<(Self, oneshot::Receiver<()>)> {
        let made_up = match &page {
            Page::Url(url) => {
                ensure!(is_safe(url), "not a safe address");
                None
            }
            Page::Html(html) => {
                let folder = data.join("page");
                std::fs::create_dir_all(&folder)?;
                std::fs::write(folder.join("index.html"), html)?;
                Some(folder)
            }
        };
        let mut secret = [0; 24];
        getrandom::fill(&mut secret).map_err(|error| anyhow::anyhow!("no random numbers: {error}"))?;
        let secret = secret.iter().map(|byte| format!("{byte:02x}")).collect();
        let parent = HWND(parent as *mut _);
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
            let style = WS_CHILD | WS_CLIPCHILDREN | WS_CLIPSIBLINGS;
            // The window around it has no use for the news of this one.
            let extra = WS_EX_NOPARENTNOTIFY;
            CreateWindowExW(extra, CLASS, w!(""), style, 0, 0, 1, 1, Some(parent), None, Some(instance), None)?
        };
        let (gone, end) = oneshot::channel();
        let inner = Rc::new(Inner {
            hwnd,
            parent,
            events,
            controller: RefCell::default(),
            jobs: RefCell::default(),
            permits: RefCell::default(),
            permit: Cell::new(0),
            back: Cell::new(back),
            secret,
            made_up,
            _gone: gone,
        });
        OPEN.with_borrow_mut(|open| open.insert(hwnd.0 as isize, inner.clone()));
        let this = Self(hwnd.0 as isize);
        inner.start(page, data)?;
        Ok((this, end))
    }

    fn post(&self, message: u32) {
        // SAFETY: a message for a window; one that is gone is an error without harm.
        let _ = unsafe { PostMessageW(Some(HWND(self.0 as *mut _)), message, WPARAM(0), LPARAM(0)) };
    }

    pub fn tell(&self, job: Job) {
        if let Some(inner) = find(HWND(self.0 as *mut _)) {
            inner.jobs.borrow_mut().push(job);
            self.post(WORK);
        }
    }
}

impl Inner {
    /// Tells the program. A page cannot fill the memory with its messages.
    fn tell(&self, event: Event) {
        let waits = self.events.len();
        if waits < WAITING || matches!(event, Event::Failed(_)) {
            let _ = self.events.unbounded_send(event);
        }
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
            settings.SetAreDefaultContextMenusEnabled(false)?;
            settings.SetIsStatusBarEnabled(false)?;
            settings.SetAreHostObjectsAllowed(false)?;
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings3>() {
                // Printing, saving the page and looking into it
                settings.SetAreBrowserAcceleratorKeysEnabled(false)?;
            }
            if let Ok(settings) = settings.cast::<ICoreWebView2Settings4>() {
                settings.SetIsPasswordAutosaveEnabled(false)?;
                settings.SetIsGeneralAutofillEnabled(false)?;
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
                        // What is no text is not from our script.
                        if args.TryGetWebMessageAsString(&mut text).is_ok() {
                            let text = take_pwstr(text);
                            if let Some(inner) = find(hwnd) {
                                inner.hear(text);
                            }
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            view.add_NewWindowRequested(
                &NewWindowRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        args.SetHandled(true)?;
                        let (mut url, mut clicked) = (PWSTR::null(), BOOL::default());
                        args.Uri(&mut url)?;
                        args.IsUserInitiated(&mut clicked)?;
                        tell(Event::Link(take_pwstr(url), clicked.as_bool()));
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            view.add_NavigationStarting(
                &NavigationStartingEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        let (mut url, mut clicked) = (PWSTR::null(), BOOL::default());
                        args.Uri(&mut url)?;
                        args.IsUserInitiated(&mut clicked)?;
                        let url = take_pwstr(url);
                        if !is_safe(&url) || crate::messages::interact::is_telegram(&url) {
                            args.SetCancel(true)?;
                            tell(Event::Link(url, clicked.as_bool()));
                        }
                    }
                    Ok(())
                })),
                &mut token,
            )?;
            view.add_NavigationCompleted(
                &NavigationCompletedEventHandler::create(Box::new(move |_, _| {
                    tell(Event::Loaded);
                    Ok(())
                })),
                &mut token,
            )?;
            // The camera, the microphone and the place are asked about, and
            // everything else stays closed.
            view.add_PermissionRequested(
                &PermissionRequestedEventHandler::create(Box::new(move |_, args| {
                    if let Some(args) = args {
                        // Neither a yes nor a no is kept for the next time:
                        // another bot may have its page at the same address.
                        if let Ok(args) = args.cast::<ICoreWebView2PermissionRequestedEventArgs3>() {
                            args.SetSavesInProfile(false)?;
                        }
                        args.SetState(COREWEBVIEW2_PERMISSION_STATE_DENY)?;
                        let mut kind = COREWEBVIEW2_PERMISSION_KIND::default();
                        args.PermissionKind(&mut kind)?;
                        let permit = match kind {
                            COREWEBVIEW2_PERMISSION_KIND_CAMERA => Permit::Camera,
                            COREWEBVIEW2_PERMISSION_KIND_MICROPHONE => Permit::Microphone,
                            COREWEBVIEW2_PERMISSION_KIND_GEOLOCATION => Permit::Place,
                            _ => return Ok(()),
                        };
                        if let Some(inner) = find(hwnd).filter(|inner| inner.permits.borrow().len() < 4) {
                            let number = inner.permit.get() + 1;
                            inner.permit.set(number);
                            let wait = args.GetDeferral()?;
                            inner.permits.borrow_mut().insert(number, (args, wait));
                            // Not through `tell`: one that is lost would wait for ever.
                            let _ = inner.events.unbounded_send(Event::Permit(permit, number));
                        }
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
            // A page inside of the page cannot start other programs either.
            if let Ok(view) = view.cast::<ICoreWebView2_18>() {
                view.add_LaunchingExternalUriScheme(
                    &LaunchingExternalUriSchemeEventHandler::create(Box::new(move |_, args| {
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
            self.color(self.back.get());
            self.lay();
            controller.SetIsVisible(true)?;
            if let Some(folder) = &self.made_up {
                let (host, folder) = (HSTRING::from(MADE_UP), HSTRING::from(folder.as_os_str()));
                let view = view.cast::<ICoreWebView2_3>()?;
                view.SetVirtualHostNameToFolderMapping(&host, &folder, COREWEBVIEW2_HOST_RESOURCE_ACCESS_KIND_DENY)?;
            }
            let start = match page {
                Page::Url(url) => url,
                Page::Html(_) => format!("https://{MADE_UP}/index.html"),
            };
            let ready = view.clone();
            view.AddScriptToExecuteOnDocumentCreated(
                &HSTRING::from(script(&self.secret)),
                &AddScriptToExecuteOnDocumentCreatedCompletedHandler::create(Box::new(
                    move |_, _| ready.Navigate(&HSTRING::from(&start)),
                )),
            )
        }
    }

    /// A text from the page: our script tells of a touch, or it is a message.
    fn hear(&self, text: String) {
        if text == self.secret {
            self.tell(Event::Touched);
        } else if text.len() <= LONGEST {
            self.tell(Event::Message(text));
        }
    }

    /// The page fills its window.
    fn lay(&self) {
        let controller = self.controller.borrow().clone();
        let mut all = RECT::default();
        // SAFETY: plain calls.
        unsafe {
            if let (Some(controller), Ok(())) = (controller, GetClientRect(self.hwnd, &mut all)) {
                let _ = controller.SetBounds(all);
            }
        }
    }

    fn color(&self, back: u32) {
        self.back.set(back);
        let controller = self.controller.borrow().clone();
        let [_, r, g, b] = back.to_be_bytes();
        if let Some(controller) = controller.and_then(|c| c.cast::<ICoreWebView2Controller2>().ok()) {
            let color = COREWEBVIEW2_COLOR { A: 255, R: r, G: g, B: b };
            // SAFETY: a COM call with valid arguments.
            let _ = unsafe { controller.SetDefaultBackgroundColor(color) };
        }
    }

    fn work(&self) {
        let controller = self.controller.borrow().clone();
        // SAFETY: plain calls and COM calls with valid arguments.
        unsafe {
            let view = controller.and_then(|controller| controller.CoreWebView2().ok());
            for job in self.jobs.take() {
                match job {
                    Job::Place(to) => {
                        let (w, h) = ((to.right - to.left).max(1), (to.bottom - to.top).max(1));
                        let flags = SWP_NOZORDER | SWP_NOACTIVATE;
                        let _ = SetWindowPos(self.hwnd, None, to.left, to.top, w, h, flags);
                    }
                    Job::Show(shown) => {
                        let _ = ShowWindow(self.hwnd, if shown { SW_SHOWNA } else { SW_HIDE });
                        // The keys are for what stands in place of the page.
                        if !shown && GetActiveWindow() == self.parent {
                            let _ = SetFocus(Some(self.parent));
                        }
                    }
                    // Only in the window in front: the focus would bring it there.
                    Job::Focus if GetActiveWindow() == self.parent => {
                        let _ = SetFocus(Some(self.hwnd));
                    }
                    Job::Focus => {}
                    Job::Run(script) => {
                        if let Some(view) = &view {
                            let _ = view.ExecuteScript(&HSTRING::from(script), None);
                        }
                    }
                    Job::Reload => {
                        if let Some(view) = &view {
                            let _ = view.Reload();
                        }
                    }
                    Job::Picture(sender) => {
                        if let Some(view) = &view {
                            let _ = picture(view, sender);
                        }
                    }
                    Job::Permit(number, yes) => {
                        if let Some(asked) = self.permits.borrow_mut().remove(&number) {
                            let _ = decide(asked, yes);
                        }
                    }
                    Job::Back(back) => self.color(back),
                }
            }
        }
    }
}

/// Answers a page that wants the camera or the like.
fn decide(
    (args, wait): (ICoreWebView2PermissionRequestedEventArgs, ICoreWebView2Deferral),
    yes: bool,
) -> windows::core::Result<()> {
    let state = if yes { COREWEBVIEW2_PERMISSION_STATE_ALLOW } else { COREWEBVIEW2_PERMISSION_STATE_DENY };
    // SAFETY: COM calls with valid arguments.
    unsafe {
        args.SetState(state)?;
        wait.Complete()
    }
}

/// Makes a PNG of the page and gives it to whoever waits for it.
fn picture(view: &ICoreWebView2, sender: oneshot::Sender<Vec<u8>>) -> windows::core::Result<()> {
    // SAFETY: COM calls with valid arguments; a stream in memory.
    unsafe {
        let stream = SHCreateMemStream(None).ok_or_else(windows::core::Error::empty)?;
        let filled = stream.clone();
        let done = CapturePreviewCompletedHandler::create(Box::new(move |result| {
            result?;
            let _ = sender.send(read(&filled)?);
            Ok(())
        }));
        view.CapturePreview(COREWEBVIEW2_CAPTURE_PREVIEW_IMAGE_FORMAT_PNG, &stream, &done)
    }
}

fn read(stream: &IStream) -> windows::core::Result<Vec<u8>> {
    let (mut all, mut part) = (Vec::new(), vec![0u8; 1 << 16]);
    // SAFETY: the buffer is as large as it is said to be.
    unsafe {
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let stream: ISequentialStream = stream.cast()?;
        loop {
            let mut got = 0;
            stream.Read(part.as_mut_ptr().cast(), part.len() as u32, Some(&mut got)).ok()?;
            if got == 0 {
                return Ok(all);
            }
            all.extend_from_slice(&part[..got as usize]);
        }
    }
}

extern "system" fn on_message(hwnd: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    // SAFETY: the usual handling of messages.
    unsafe {
        let Some(inner) = find(hwnd) else { return DefWindowProcW(hwnd, message, w, l) };
        match message {
            WM_SIZE => inner.lay(),
            WORK => inner.work(),
            WM_ERASEBKGND => return LRESULT(1),
            WM_SETFOCUS => {
                if let Some(controller) = inner.controller.borrow().clone() {
                    let _ = controller.MoveFocus(COREWEBVIEW2_MOVE_FOCUS_REASON_PROGRAMMATIC);
                }
            }
            // The window around it may be destroyed first.
            LEAVE | WM_DESTROY => {
                let (controller, permits) = (inner.controller.take(), inner.permits.take());
                OPEN.with_borrow_mut(|open| open.remove(&(hwnd.0 as isize)));
                for asked in permits.into_values() {
                    let _ = decide(asked, false);
                }
                if let Some(controller) = controller {
                    let _ = controller.Close();
                }
                if message == LEAVE {
                    let _ = DestroyWindow(hwnd);
                }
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
    }

    #[test]
    fn the_script_has_the_secret_once_and_never_in_a_function_that_the_page_can_read() {
        let script = script("abc123");
        assert_eq!(script.matches("abc123").count(), 1);
        // Function.toString shows `postEvent` to the page, and what is in it.
        let given = script.split("postEvent(").nth(1).unwrap();
        assert!(!given.contains("abc123") && !given.contains("secret"));
    }
}
