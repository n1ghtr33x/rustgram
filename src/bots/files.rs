//! Files that a mini app offers. The user is asked about each of them and says
//! where it goes; nothing here opens a file. FileDownloads of
//! bot_attach_web_view.cpp.

use crate::{app::hidden, kit::lang::t, media::save, ui::Rustgram};
use anyhow::{Result, ensure};
use gpui::{Context, Window};
use std::{
    ffi::c_void,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU32, Ordering::Relaxed},
    },
    time::Duration,
};
use windows::{
    Win32::{
        Foundation::E_ABORT,
        System::Com::{
            BINDINFO, COINIT_APARTMENTTHREADED, CoInitializeEx,
            CoUninitialize, FORMATETC, IBinding, IBindStatusCallback, IBindStatusCallback_Impl, STGMEDIUM,
        },
    },
    core::{GUID, HRESULT, HSTRING, IUnknown, Interface, PCWSTR, Ref, implement},
};

/// The longest name that is kept
const LONG: usize = 120;
/// The largest file for a story, in bytes: 30 MB, as the Bot API has it
const STORY: u32 = 30 << 20;

/// How far a file is, seen from two threads
#[derive(Default)]
struct State {
    /// In parts of a hundred
    done: AtomicU32,
    stop: AtomicBool,
    /// More bytes than this are not taken, unless it is zero.
    most: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Stage {
    Loading(u32),
    Done,
    Failed,
}

/// A file that the user has let an app put on the disk
pub(super) struct Taken {
    pub bot: i64,
    pub name: String,
    url: String,
    path: PathBuf,
    state: Arc<State>,
    end: Option<bool>,
}

impl Drop for Taken {
    /// It goes with the account.
    fn drop(&mut self) {
        self.state.stop.store(true, Relaxed);
    }
}

impl Taken {
    pub fn stage(&self) -> Stage {
        match self.end {
            None => Stage::Loading(self.state.done.load(Relaxed)),
            Some(true) => Stage::Done,
            Some(false) => Stage::Failed,
        }
    }
}

/// The name of a file as a page gives it, made harmless: it names no folder,
/// hides no ending and is none of the names that mean something to Windows.
pub(super) fn clean(name: &str) -> String {
    let bad = |ch: char| {
        ch.is_control()
            || r#"<>:"/\|?*"#.contains(ch)
            // Those turn the text around: "gpj.exe" would look like "exe.jpg".
            || matches!(ch, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}' | '\u{61c}')
    };
    // The end stays when it is too long: it says what the file is.
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last.chars().map(|ch| if bad(ch) { '_' } else { ch }).collect();
    let count = name.chars().count();
    let name: String = name.chars().skip(count.saturating_sub(LONG)).collect();
    // Windows drops these at the end, and "a.exe ." is run like "a.exe".
    let name = name.trim().trim_end_matches(['.', ' ']).trim_start_matches([' ', '.']);
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_ascii_uppercase();
    let device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ((stem.starts_with("COM") || stem.starts_with("LPT")) && stem.chars().count() == 4);
    match name {
        "" => "file".into(),
        name if device => format!("_{name}"),
        name => name.into(),
    }
}

windows_core::link!("urlmon.dll" "system" fn URLDownloadToFileW(caller: *mut c_void, url: PCWSTR, file: PCWSTR, reserved: u32, watch: *mut c_void) -> HRESULT);

/// Looks at a download from the other side: counts it and may end it.
#[implement(IBindStatusCallback)]
struct Watch(Arc<State>);

impl IBindStatusCallback_Impl for Watch_Impl {
    fn OnStartBinding(&self, _: u32, _: Ref<IBinding>) -> windows::core::Result<()> {
        Ok(())
    }
    fn GetPriority(&self) -> windows::core::Result<i32> {
        Ok(0)
    }
    fn OnLowResource(&self, _: u32) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnProgress(&self, done: u32, all: u32, _: u32, _: &PCWSTR) -> windows::core::Result<()> {
        if all > 0 {
            self.0.done.store((u64::from(done) * 100 / u64::from(all)).min(100) as u32, Relaxed);
        }
        let much = self.0.most > 0 && done.max(all) > self.0.most;
        if much || self.0.stop.load(Relaxed) { Err(E_ABORT.into()) } else { Ok(()) }
    }
    fn OnStopBinding(&self, _: HRESULT, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn GetBindInfo(&self, flags: *mut u32, _: *mut BINDINFO) -> windows::core::Result<()> {
        // SAFETY: Windows gives a place for the flags, or none.
        if let Some(flags) = unsafe { flags.as_mut() } {
            // BINDF_GETNEWESTVERSION and BINDF_NOWRITECACHE: no copy of it
            // stays anywhere else.
            *flags |= 0x10 | 0x20;
        }
        Ok(())
    }
    fn OnDataAvailable(&self, _: u32, _: u32, _: *const FORMATETC, _: *const STGMEDIUM) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnObjectAvailable(&self, _: *const GUID, _: Ref<IUnknown>) -> windows::core::Result<()> {
        Ok(())
    }
}

/// Gets a file from the net. It has to run on a thread of its own.
fn fetch(url: &str, to: &Path, state: Arc<State>) -> Result<()> {
    ensure!(super::webview::is_safe(url), "not a safe address");
    // It is written beside its place, so that a half of it never looks whole.
    let mut part = to.as_os_str().to_os_string();
    part.push(".part");
    let part = PathBuf::from(part);
    let watch: IBindStatusCallback = Watch(state).into();
    // SAFETY: COM is started and ended on this thread, and what the function
    // gets lives longer than it runs.
    let done = unsafe {
        let started = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
        let (from, file) = (HSTRING::from(url), HSTRING::from(part.as_os_str()));
        let done = URLDownloadToFileW(std::ptr::null_mut(), PCWSTR(from.as_ptr()), PCWSTR(file.as_ptr()), 0, watch.as_raw());
        drop(watch);
        if started {
            CoUninitialize();
        }
        done.ok()
    };
    let done = done.map_err(anyhow::Error::from).and_then(|()| {
        mark(&part, url);
        Ok(std::fs::rename(&part, to)?)
    });
    if done.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    done
}

/// Windows warns before it runs what has come from the net, and this is how
/// it knows. The mark goes with the file when that is moved.
fn mark(path: &Path, url: &str) {
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    // An address ends at a line in this file.
    let url: String = url.chars().filter(|ch| !ch.is_control()).collect();
    let _ = std::fs::write(stream, format!("[ZoneTransfer]\r\nZoneId=3\r\nHostUrl={url}\r\n"));
}

impl Rustgram {
    /// The user has agreed to a file and says now where it goes.
    pub(super) fn take_app_file(&mut self, bot: i64, name: String, url: String, serial: u64, cx: &mut Context<Self>) {
        let status = move |this: &Self, status: &str| {
            let answer = serde_json::json!({ "status": status });
            this.answer_late(serial, "file_download_requested", answer)
        };
        if self.client_id().is_none() {
            let state = Arc::new(State::default());
            self.bots.files.push(Taken { bot, name, url, path: PathBuf::new(), state, end: Some(true) });
            status(self, "downloading");
            return self.app_menu(cx);
        }
        // Without a window of its own to choose in, it stays undone.
        if hidden::on() {
            return status(self, "cancelled");
        }
        let place = cx.prompt_for_new_path(&save::downloads().unwrap_or_default(), Some(&name));
        cx.spawn(async move |this, cx| {
            let path = place.await.ok().and_then(Result::ok).flatten();
            let _ = this.update(cx, |this, cx| match path {
                Some(path) => {
                    status(this, "downloading");
                    this.fetch_app_file(bot, name, url, path, cx);
                }
                None => status(this, "cancelled"),
            });
        })
        .detach();
    }

    /// The page has a picture or a film for a story. The user sees it in the
    /// box of a new story and publishes it from there, or does not.
    pub(super) fn app_story(
        &mut self,
        url: String,
        said: String,
        serial: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let failed = |this: &mut Self, cx: &mut Context<Self>| {
            this.notify_user(t("lng_bot_share_story_failed").into(), cx);
        };
        let Some(web) = self.web_app.as_mut().filter(|web| !web.busy) else { return };
        if self.td.is_none() || !super::webview::is_safe(&url) {
            return failed(self, cx);
        }
        web.busy = true;
        // What it is shows only its ending, and any other one is a picture.
        let path = url.split(['?', '#']).next().unwrap_or_default();
        let film = crate::media::video::is_video(Path::new(path));
        let name = format!("app-story-{serial}.{}", if film { "mp4" } else { "jpg" });
        let to = crate::media::attach::outgoing().join(name);
        let (sender, end) = futures::channel::oneshot::channel();
        let into = to.clone();
        std::thread::spawn(move || {
            let _ = std::fs::create_dir_all(crate::media::attach::outgoing());
            let done = fetch(&url, &into, Arc::new(State { most: STORY, ..State::default() }));
            let _ = sender.send(done.is_ok());
        });
        cx.spawn_in(window, async move |this, cx| {
            let done = end.await.unwrap_or(false);
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(web) = this.web_app.as_mut().filter(|web| web.serial == serial) {
                    web.busy = false;
                }
                if !this.app_is(serial) {
                    return;
                }
                if !done {
                    return failed(this, cx);
                }
                this.come_forward(window, cx);
                this.prepare_story(to, said, window, cx);
            });
        })
        .detach();
    }

    fn fetch_app_file(&mut self, bot: i64, name: String, url: String, path: PathBuf, cx: &mut Context<Self>) {
        self.notify_user(t("lng_bot_download_starting").into(), cx);
        let state = Arc::new(State::default());
        let (from, to, seen) = (url.clone(), path.clone(), state.clone());
        self.bots.files.retain(|file| file.path != path);
        self.bots.files.push(Taken { bot, name, url, path, state: state.clone(), end: None });
        // A thread of its own: the function of Windows waits for the net.
        let (sender, end) = futures::channel::oneshot::channel();
        std::thread::spawn(move || {
            let done = fetch(&from, &to, seen);
            if let Err(error) = &done {
                eprintln!("web: file: {error:#}");
            }
            let _ = sender.send(done.is_ok());
        });
        cx.spawn(async move |this, cx| {
            let mut end = end;
            let done = loop {
                let wait = cx.background_executor().timer(Duration::from_millis(500));
                match futures::future::select(&mut end, wait).await {
                    futures::future::Either::Left((done, _)) => break done.unwrap_or(false),
                    // The menu shows how far it is.
                    _ => drop(this.update(cx, |this, cx| this.app_menu(cx))),
                }
            };
            let _ = this.update(cx, |this, cx| {
                let stopped = state.stop.load(Relaxed);
                this.bots.files.retain(|file| !(stopped && Arc::ptr_eq(&file.state, &state)));
                if let Some(file) = this.bots.files.iter_mut().find(|file| Arc::ptr_eq(&file.state, &state)) {
                    file.end = Some(done);
                    let words = if done { "own_file_saved" } else { "own_file_save_failed" };
                    this.notify_user(t(words).into(), cx);
                }
                this.app_menu(cx);
            });
        })
        .detach();
    }

    /// The entry of a file in the menu: stops it, shows it or tries again.
    pub(super) fn press_app_file(&mut self, bot: i64, at: usize, cx: &mut Context<Self>) {
        // The list may have changed since the menu was drawn.
        let Some(file) = self.bots.files.get(at).filter(|file| file.bot == bot) else { return };
        match file.stage() {
            Stage::Loading(_) => file.state.stop.store(true, Relaxed),
            Stage::Done if hidden::on() || self.client_id().is_none() => {}
            Stage::Done => cx.reveal_path(&file.path),
            Stage::Failed => {
                let (bot, name, url, path) = (file.bot, file.name.clone(), file.url.clone(), file.path.clone());
                self.fetch_app_file(bot, name, url, path, cx);
            }
        }
        self.app_menu(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_of_files_are_made_harmless() {
        assert_eq!(clean("report.pdf"), "report.pdf");
        assert_eq!(clean("..\\..\\Startup\\run.bat"), "run.bat");
        assert_eq!(clean("C:/Windows/a:b.txt"), "a_b.txt");
        assert_eq!(clean("photo\u{202e}gpj.exe"), "photo_gpj.exe");
        assert_eq!(clean("a.exe . ."), "a.exe");
        assert_eq!(clean("file.txt:hidden.exe"), "file.txt_hidden.exe");
        assert_eq!((clean("con.txt"), clean("COM1")), ("_con.txt".into(), "_COM1".into()));
        for empty in ["", "..", "/", " . ", "a/"] {
            assert_eq!(clean(empty), "file", "{empty:?}");
        }
        let long = format!("{}.exe", "a".repeat(5000));
        assert!(clean(&long).chars().count() <= LONG && clean(&long).ends_with(".exe"));
        assert_eq!(clean("a\r\nb"), "a__b");
    }

    #[test]
    fn a_file_comes_only_from_a_safe_address() {
        let to = std::env::temp_dir().join("rustgram-never-there");
        for url in ["http://example.com/a", "file:///C:/Windows/win.ini", "\\\\server\\share"] {
            assert!(fetch(url, &to, Arc::default()).is_err() && !to.exists(), "{url}");
        }
    }
}
