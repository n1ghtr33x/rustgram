//! Where a proxy comes from besides the box: the settings of Windows, links in
//! the clipboard, and the next one of the list when one stops working.
//! boxes/connection_box.cpp, core/proxy_rotation_manager.cpp

use super::proxies::{Kind, made};
use crate::{
    kit::{
        boxes::Dialog,
        lang::{say, t},
        theme::c,
    },
    ui::Rustgram,
};
use futures::future::{join, select_ok};
use gpui::{Context, Div, div, prelude::*, px};
use std::{
    ffi::c_void,
    ptr::null_mut,
    sync::{
        atomic::{AtomicBool, AtomicU32, Ordering},
        mpsc,
    },
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{AddedProxies, Seconds},
    functions, types,
};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, ERROR_IO_PENDING, ERROR_SUCCESS, GlobalFree, HGLOBAL},
        Networking::WinHttp::*,
    },
    core::{HSTRING, PCWSTR, PWSTR, w},
};

/// kProxyRotationTimeouts and kDefaultProxyRotationTimeout
pub const WAITS: [u32; 5] = [5, 10, 15, 30, 60];
pub const WAIT: u32 = 10;
/// kProxyRotationMaxActiveChecks
const CHECKS: usize = 10;
/// How many links are taken out of the clipboard at once, and how long one may be
const LINKS: usize = 100;
const LINK: usize = 2048;

/// ExtractLinkCandidates: the words of a text that may be links to proxies.
/// What they really are TDLib tells.
pub fn candidates(text: &str) -> Vec<String> {
    let link = |word: &&str| {
        let start = word.split(['?', '&']).next().unwrap_or_default().to_lowercase();
        word.len() <= LINK && ["proxy", "socks"].iter().any(|name| start.ends_with(name)) && word.contains('?')
    };
    text.split_whitespace().filter(link).take(LINKS).map(str::to_string).collect()
}

/// What `ProxyServer` of Windows names: one address for everything, or one for
/// each protocol. As Qt does it, SOCKS goes first, and then what carries HTTPS.
fn named(servers: &str) -> Option<types::Proxy> {
    let of = |name: &str| {
        let mut parts = servers.split([';', ' ']).filter_map(|part| part.split_once('='));
        parts.find(|(key, _)| key.trim().eq_ignore_ascii_case(name)).map(|(_, value)| value)
    };
    let (kind, address) = match servers.contains('=') {
        true => of("socks").map(|at| (Kind::Socks, at)).or_else(|| Some((Kind::Http, of("https").or_else(|| of("http"))?)))?,
        false => (Kind::Http, servers.split([';', ' ']).find(|part| !part.is_empty())?),
    };
    let address = address.trim().rsplit("://").next()?.trim_end_matches('/');
    let (server, port) = address.rsplit_once(':')?;
    made(kind, server.trim_start_matches('[').trim_end_matches(']'), port, ("", ""), "").ok()
}

/// What Windows says about a proxy
#[derive(Debug, PartialEq)]
enum System {
    Off,
    On(types::Proxy),
    /// Windows was to look for a script in the network, nobody has answered, and
    /// nothing else is set. So it is at most homes, and in an office whose
    /// network is down.
    Missing,
    /// It could not be read or understood: then nothing may be changed, or
    /// the user would go straight to the net without knowing it.
    Unknown,
}

/// That the settings of Windows are not understood is said once, not with every break.
static SAID: AtomicBool = AtomicBool::new(false);

/// How many times Windows was asked. Only the last answer counts: an earlier
/// one may come later, from a network that is no more.
static TURN: AtomicU32 = AtomicU32::new(0);

/// The user has chosen it, and has not been told yet what came of it.
static CHOSEN: AtomicBool = AtomicBool::new(false);

/// As Windows does it: what it finds in the network goes first, then the setup
/// script, and then the address that is written down. `ask` has a script run,
/// that of the network without an address, and returns what it says, or
/// nothing if it has failed.
fn understood(detect: bool, script: &str, servers: &str, ask: impl Fn(Option<&str>) -> Option<System>) -> System {
    let found = detect.then(|| ask(None)).flatten();
    let found = found.or_else(|| (!script.is_empty()).then(|| ask(Some(script))).flatten());
    found.unwrap_or_else(|| match servers {
        // Nobody knows what it would have said: that is not the same as «none».
        "" if !script.is_empty() => System::Unknown,
        "" if detect => System::Missing,
        "" => System::Off,
        servers => named(servers).map_or(System::Unknown, System::On),
    })
}

/// The kind of a proxy, its address and its port
type Way = (WINHTTP_INTERNET_SCHEME, String, u16);

/// What a script says: proxies and straight ways to the net, in the order in
/// which they are to be tried. The first one counts that TDLib can go by, and
/// it cannot speak to a proxy over TLS.
fn listed(ways: impl IntoIterator<Item = Option<Way>>) -> System {
    let known = |way: Option<Way>| {
        let Some((scheme, server, port)) = way else { return Some(System::Off) };
        let kind = match scheme {
            WINHTTP_INTERNET_SCHEME_SOCKS => Kind::Socks,
            WINHTTP_INTERNET_SCHEME_HTTP => Kind::Http,
            _ => return None,
        };
        let server = server.trim().trim_start_matches('[').trim_end_matches(']');
        made(kind, server, &port.to_string(), ("", ""), "").ok().map(System::On)
    };
    ways.into_iter().find_map(known).unwrap_or(System::Unknown)
}

/// A line that WinHTTP has made, which has to be given back to Windows
struct Line(PWSTR);

impl Line {
    fn text(&self) -> String {
        if self.0.is_null() {
            return String::new();
        }
        // SAFETY: WinHTTP ends its lines with a zero, and this one is freed only in `drop`.
        unsafe { String::from_utf16_lossy(self.0.as_wide()).trim().to_string() }
    }
}

impl Drop for Line {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: WinHTTP wants its lines freed in this way, and nobody else has this one.
            let _ = unsafe { GlobalFree(Some(HGLOBAL(self.0.0.cast()))) };
        }
    }
}

/// How long a script may think, and the network may be searched for one
const SCRIPT: Duration = Duration::from_secs(20);

/// Has Windows run a setup script (PAC), its own way and not in this process.
/// Without an address it looks for one in the network. Nothing means that it
/// has failed or has taken longer than `limit`.
fn by_script(script: Option<&str>, limit: Duration) -> Option<System> {
    // The same address as in queries of the program itself
    let site = w!("https://telegram.org/");
    let address = script.map(HSTRING::from);
    // A server that asks who the user is gets no answer: fAutoLogonIfChallenged stays off.
    let asked = match &address {
        Some(address) => WINHTTP_AUTOPROXY_OPTIONS {
            dwFlags: WINHTTP_AUTOPROXY_CONFIG_URL,
            lpszAutoConfigUrl: PCWSTR(address.as_ptr()),
            ..Default::default()
        },
        None => WINHTTP_AUTOPROXY_OPTIONS {
            dwFlags: WINHTTP_AUTOPROXY_AUTO_DETECT,
            dwAutoDetectFlags: WINHTTP_AUTO_DETECT_TYPE_DHCP | WINHTTP_AUTO_DETECT_TYPE_DNS_A,
            ..Default::default()
        },
    };
    let (sender, heard) = mpsc::channel();
    // SAFETY: plain arguments, and the session is closed below.
    let session = unsafe { WinHttpOpen(w!("Rustgram"), WINHTTP_ACCESS_TYPE_NO_PROXY, PCWSTR::null(), PCWSTR::null(), WINHTTP_FLAG_ASYNC) };
    if session.is_null() {
        return None;
    }
    let mut resolver = null_mut();
    let mut found = None;
    // SAFETY: the session is open, and the resolver is ours.
    if unsafe { WinHttpCreateProxyResolver(session, &mut resolver) } == ERROR_SUCCESS.0 {
        let sender = Box::into_raw(Box::new(sender));
        let wanted = WINHTTP_CALLBACK_FLAG_GETPROXYFORURL_COMPLETE | WINHTTP_CALLBACK_FLAG_REQUEST_ERROR | WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING;
        // SAFETY: the function is there as long as the program. The context is
        // the sender, which belongs to Windows once it has been told of both:
        // the last call of the function, the one about the end of the resolver,
        // frees it. The addresses stay until the end of this function.
        let begun = unsafe {
            let set = WinHttpSetOption(Some(resolver), WINHTTP_OPTION_CONTEXT_VALUE, Some(&(sender as usize).to_ne_bytes()));
            let told = set.is_ok() && !WinHttpSetStatusCallback(resolver, Some(on_script), wanted, 0).is_some_and(is_invalid);
            if !told {
                // Nobody would call, so nobody else has it.
                drop(Box::from_raw(sender));
            }
            told && WinHttpGetProxyForUrlEx(resolver, site, &asked, Some(sender as usize)) == ERROR_IO_PENDING.0
        };
        if begun && heard.recv_timeout(limit) == Ok(WINHTTP_CALLBACK_STATUS_GETPROXYFORURL_COMPLETE) {
            found = answer(resolver);
        }
        // SAFETY: both are closed once. Windows still uses the context until it
        // has said that the resolver is no more, so that is waited for. Should
        // it never say so, the sender stays there for good, as nobody knows
        // whether it is still needed.
        unsafe {
            let _ = WinHttpCloseHandle(resolver);
            while heard.recv_timeout(SCRIPT).is_ok_and(|status| status != WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING) {}
        }
    }
    // SAFETY: as above.
    let _ = unsafe { WinHttpCloseHandle(session) };
    found
}

/// WINHTTP_INVALID_STATUS_CALLBACK, which is no function at all
fn is_invalid(callback: unsafe extern "system" fn(*mut c_void, usize, u32, *mut c_void, u32)) -> bool {
    callback as usize == usize::MAX
}

/// WinHTTP tells how far it is, in a thread of its own or in the one that
/// closes the resolver.
unsafe extern "system" fn on_script(_: *mut c_void, context: usize, status: u32, _: *mut c_void, _: u32) {
    let sender = context as *mut mpsc::Sender<u32>;
    if sender.is_null() {
        return;
    }
    // SAFETY: the context is the sender of `by_script`. Nothing comes after the
    // word that the handle is closing, so that one takes the sender back and
    // frees it, and all the others only look at it.
    let _ = unsafe {
        match status {
            WINHTTP_CALLBACK_STATUS_HANDLE_CLOSING => Box::from_raw(sender).send(status),
            _ => (*sender).send(status),
        }
    };
}

/// The answer that a resolver has ready
fn answer(resolver: *mut c_void) -> Option<System> {
    let mut result = WINHTTP_PROXY_RESULT::default();
    // SAFETY: the resolver is open, and the structure is ours.
    if unsafe { WinHttpGetProxyResult(resolver, &mut result) } != ERROR_SUCCESS.0 {
        return None;
    }
    let entries = match result.pEntries.is_null() {
        true => &[][..],
        // SAFETY: Windows has put that many entries there, and they stay until they are freed.
        false => unsafe { std::slice::from_raw_parts(result.pEntries, result.cEntries as usize) },
    };
    let said = listed(entries.iter().map(|entry| {
        // SAFETY: the name ends with a zero, if there is one.
        let name = || if entry.pwszProxy.is_null() { String::new() } else { unsafe { String::from_utf16_lossy(entry.pwszProxy.as_wide()) } };
        entry.fProxy.as_bool().then(|| (entry.ProxyScheme, name(), entry.ProxyPort))
    }));
    // SAFETY: the result has come from Windows, is freed only here, and nothing looks at it any more.
    unsafe { WinHttpFreeProxyResult(&mut result) };
    Some(said)
}

/// The proxy that Windows has been told to use. The settings are only read.
/// It may take some seconds, and so it is never asked in the thread of the windows.
fn of_windows() -> System {
    let mut set = WINHTTP_CURRENT_USER_IE_PROXY_CONFIG::default();
    // SAFETY: the structure is ours, and its lines are given to `Line` at once.
    let read = unsafe { WinHttpGetIEProxyConfigForCurrentUser(&mut set) };
    let (script, servers, _past) = (Line(set.lpszAutoConfigUrl), Line(set.lpszProxy), Line(set.lpszProxyBypass));
    match read {
        Ok(()) => understood(set.fAutoDetect.as_bool(), &script.text(), &servers.text(), |script| by_script(script, SCRIPT)),
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => System::Off,
        Err(_) => System::Unknown,
    }
}

/// The proxy of a link, and how it answers once the user has asked for that:
/// ProxyApplyBox
#[derive(Clone)]
pub struct Offer {
    pub proxy: types::Proxy,
    check: Check,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Check {
    Not,
    Runs,
    /// In seconds, or nothing if there is no answer
    Done(Option<f64>),
}

impl From<types::Proxy> for Offer {
    fn from(proxy: types::Proxy) -> Self {
        Self { proxy, check: Check::Not }
    }
}

impl Check {
    fn words(self) -> (String, &'static str) {
        match self {
            Self::Not => (t("lng_proxy_box_check_status").into(), "windowActiveTextFg"),
            Self::Runs => (t("lng_proxy_box_table_checking").into(), "windowSubTextFg"),
            Self::Done(None) => (t("lng_proxy_box_table_unavailable").into(), "boxTextFgError"),
            Self::Done(Some(time)) => {
                let ping = (time * 1000.).round();
                (say("lng_proxy_box_table_available", &[("ping", &ping)]), "boxTextFgGood")
            }
        }
    }
}

impl Rustgram {
    /// What the box of a link to a proxy says. That its owner sees the address
    /// of the user is said there before the check.
    pub fn offer_box(&self, offer: &Offer, cx: &mut Context<Self>) -> Div {
        let server = &offer.proxy;
        let note = say("own_connect_to_telegram_through", &[("server", &server.server), ("port", &server.port)]);
        let (words, color) = offer.check.words();
        let status = div().id("proxy-check").text_color(c(color)).child(words).when(offer.check != Check::Runs, |el| {
            let el = el.px(px(4.)).mx(px(-4.)).rounded(px(4.)).cursor_pointer();
            crate::ui::key_stop(el, "windowBgOver").on_click(cx.listener(|this, _, _, cx| this.check_offer(cx)))
        });
        let status = div().mt(px(12.)).flex().gap(px(8.)).child(format!("{}:", t("lng_proxy_box_status"))).child(status);
        div().child(note).child(status)
    }

    fn offer(&mut self) -> Option<&mut Offer> {
        self.open_box(|dialog| match dialog {
            Dialog::UseProxy(offer) => Some(offer),
            _ => None,
        })
    }

    fn check_offer(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(offer) = self.offer() else { return };
        cx.notify();
        let Some(client) = client else {
            offer.check = Check::Done(Some(0.084));
            return;
        };
        offer.check = Check::Runs;
        let proxy = offer.proxy.clone();
        cx.spawn(async move |this, cx| {
            let found = functions::ping_proxy(Some(proxy.clone()), client).await;
            let time = found.ok().map(|Seconds::Seconds(time)| time.seconds);
            let _ = this.update(cx, |this, cx| {
                // Another link may have come meanwhile.
                if let Some(offer) = this.offer().filter(|offer| offer.proxy == proxy) {
                    offer.check = Check::Done(time);
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

async fn list(client: i32) -> Option<Vec<types::AddedProxy>> {
    let AddedProxies::AddedProxies(found) = functions::get_proxies(client).await.ok()?;
    Some(found.proxies)
}

impl Rustgram {
    /// «Use system proxy settings»: the proxy of Windows is on in every
    /// account, or none if Windows has none. Asked anew whenever the connection
    /// breaks. `chosen` is right after the choice, and then the user is told
    /// what came of it.
    pub fn proxy_of_windows(&mut self, chosen: bool, cx: &mut Context<Self>) {
        if !self.layout.proxy_system {
            return;
        }
        CHOSEN.fetch_or(chosen, Ordering::Relaxed);
        let turn = TURN.fetch_add(1, Ordering::Relaxed) + 1;
        let is_last = move || TURN.load(Ordering::Relaxed) == turn;
        cx.spawn(async move |this, cx| {
            let found = cx.background_executor().spawn(async { of_windows() }).await;
            if !is_last() {
                return;
            }
            let chosen = CHOSEN.swap(false, Ordering::Relaxed);
            let wanted = match found {
                // Right after the choice it is what it is for every other program.
                // Later it may be a break, and a proxy that was found stays.
                System::Missing if chosen => System::Off,
                wanted => wanted,
            };
            let clients = this.update(cx, |this, cx| {
                // The user may have chosen something else meanwhile, here and below.
                if !this.layout.proxy_system {
                    return Vec::new();
                }
                match wanted {
                    System::Unknown if chosen || (this.shown && !SAID.load(Ordering::Relaxed)) => {
                        SAID.store(true, Ordering::Relaxed);
                        this.notify_user(t("own_proxy_system_unknown").into(), cx);
                    }
                    System::Off if chosen => this.notify_user(t("own_proxy_no_system").into(), cx),
                    _ => {}
                }
                if matches!(wanted, System::Unknown | System::Missing) {
                    return Vec::new();
                }
                SAID.store(false, Ordering::Relaxed);
                let others = this.room_others(cx);
                let mut clients: Vec<i32> = others.iter().filter_map(|view| view.read(cx).client()).chain(this.client()).collect();
                clients.sort_unstable();
                clients.dedup();
                clients
            });
            for client in clients.unwrap_or_default() {
                let Some(list) = list(client).await else { continue };
                if !is_last() || !this.update(cx, |this, _| this.layout.proxy_system).unwrap_or(false) {
                    return;
                }
                let on = list.iter().find(|added| added.is_enabled);
                let done = match (&wanted, on) {
                    (System::On(wanted), Some(on)) if on.proxy == *wanted => continue,
                    (System::On(wanted), _) => match list.iter().find(|added| added.proxy == *wanted) {
                        Some(added) => functions::enable_proxy(added.id, client).await,
                        None => functions::add_proxy(wanted.clone(), true, client).await.map(drop),
                    },
                    (System::Off, Some(_)) => functions::disable_proxy(client).await,
                    _ => continue,
                };
                if let Err(error) = done {
                    // Neither the address nor the key is said here.
                    eprintln!("TDLib: the proxy of Windows, {}", error.code);
                }
            }
            let _ = this.update(cx, |this, cx| this.load_proxies(cx));
        })
        .detach();
    }

    /// The connection has been lost at `since`. If the user wants that, the
    /// other proxies are checked meanwhile, and when the time is over the
    /// first one that has answered is turned on.
    pub fn proxy_broken(&mut self, since: Instant, cx: &mut Context<Self>) {
        // The main window of the account hears the same.
        if self.windows.kind.is_some() {
            return;
        }
        self.proxy_of_windows(false, cx);
        let Some(client) = self.client().filter(|_| self.layout.proxy_switch) else { return };
        let still = move |this: &mut Self| {
            let lost = this.link.is_some_and(|(_, at)| at == since);
            let wait = this.layout.proxy_wait.unwrap_or(WAIT);
            (lost && this.layout.proxy_switch && !this.layout.proxy_system).then(|| Duration::from_secs(wait.into()))
        };
        cx.spawn(async move |this, cx| {
            let on = |list: &[types::AddedProxy]| {
                list.iter().find(|added| added.is_enabled).map(|added| (added.id, added.proxy.clone()))
            };
            let mut from = 0;
            while let Ok(Some(wait)) = this.update(cx, |this, _| still(this)) {
                let timer = cx.background_executor().timer(wait);
                let asked = list(client).await.unwrap_or_default();
                // Without a proxy there is nothing to be switched.
                let Some(broken) = on(&asked) else { return };
                let check = |added: types::AddedProxy| {
                    Box::pin(async move {
                        functions::ping_proxy(Some(added.proxy), client).await.map(|Seconds::Seconds(_)| added.id)
                    })
                };
                let checks: Vec<_> = others(asked, from).into_iter().map(check).collect();
                from += CHECKS;
                if checks.is_empty() {
                    return;
                }
                let (found, _) = join(select_ok(checks), timer).await;
                let Ok((id, _)) = found else { continue };
                // What the user has chosen meanwhile stays, and gets the whole
                // time for itself: ProxyRotationManager::settingsChanged.
                let now = list(client).await.unwrap_or_default();
                if on(&now) != Some(broken) || !now.iter().any(|added| added.id == id) {
                    continue;
                }
                if !this.update(cx, |this, _| still(this).is_some()).unwrap_or(false) {
                    return;
                }
                let done = functions::enable_proxy(id, client).await;
                let _ = this.update(cx, |this, cx| {
                    match done {
                        Ok(_) => this.notify_user(t("own_proxy_switched").into(), cx),
                        Err(error) => eprintln!("TDLib: another proxy, {}", error.code),
                    }
                    this.load_proxies(cx);
                });
            }
        })
        .detach();
    }
}

/// The proxies that may stand in for the one that is on: those that have
/// worked last go first. Of a long list each round takes the next ones, and
/// after the last the first again: ProxyRotationManager::startNextCheck.
fn others(mut list: Vec<types::AddedProxy>, from: usize) -> Vec<types::AddedProxy> {
    list.retain(|added| !added.is_enabled);
    list.sort_by_key(|added| std::cmp::Reverse(added.last_used_date));
    if list.len() > CHECKS {
        let from = from % list.len();
        list.rotate_left(from);
        list.truncate(CHECKS);
    }
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_names_its_proxy_in_many_ways() {
        let read = |text| named(text).map(|proxy| (Kind::of(&proxy.r#type), proxy.server, proxy.port));
        let is = |kind, server: &str, port| Some((kind, server.to_string(), port));
        assert_eq!(read("10.0.0.1:8080"), is(Kind::Http, "10.0.0.1", 8080));
        assert_eq!(read("http://a.b:3128/"), is(Kind::Http, "a.b", 3128));
        assert_eq!(read("http=a:1;https=b:2;ftp=c:3"), is(Kind::Http, "b", 2));
        assert_eq!(read("http=a:1;socks=s:1080"), is(Kind::Socks, "s", 1080));
        assert_eq!(read("[::1]:9"), is(Kind::Http, "::1", 9));
        for nothing in ["", "a.b", "ftp=c:3", "a:0", "a:99999", ":80", "=", "http=;https="] {
            assert_eq!(read(nothing), None, "{nothing}");
        }
    }

    /// Only a plain «no» of Windows turns a proxy off.
    #[test]
    fn what_is_not_understood_is_not_taken_for_off() {
        // The network says `net`, and the script `pac`: servers, or an empty
        // line for a straight way. Nothing is a failure.
        let of = |detect, script, servers, net: Option<&str>, pac: Option<&str>| {
            let said = |words: &str| match words {
                "" => System::Off,
                words => named(words).map_or(System::Unknown, System::On),
            };
            match understood(detect, script, servers, |script| script.map_or(net, |_| pac).map(said)) {
                System::On(proxy) => proxy.server,
                other => format!("{other:?}"),
            }
        };
        let pac = "http://a/proxy.pac";
        // Nothing is set, or the network says that there is none.
        assert_eq!(of(false, "", "", Some("n:1"), Some("p:1")), "Off");
        assert_eq!(of(true, "", "", Some(""), None), "Off");
        // Windows was to look for something, and it has not worked.
        assert_eq!(of(true, "", "", None, None), "Missing");
        assert_eq!(of(true, pac, "", None, None), "Unknown");
        // The network, then the script, then the address
        assert_eq!(of(true, pac, "s:1", Some("n:1"), Some("p:1")), "n");
        assert_eq!(of(true, pac, "s:1", None, Some("p:1")), "p");
        assert_eq!(of(true, pac, "s:1", None, None), "s");
        assert_eq!(of(false, "", "s:1", Some("n:1"), None), "s");
        // The script says that there is none.
        assert_eq!(of(false, pac, "s:1", None, Some("")), "Off");
        // It has failed, or nobody understands it.
        assert_eq!(of(false, pac, "", None, None), "Unknown");
        assert_eq!(of(false, pac, "s:1", None, Some("a b c")), "Unknown");
        assert_eq!(of(false, "", "a b c", None, None), "Unknown");
    }

    #[test]
    fn the_first_way_that_can_be_gone_counts() {
        use windows::Win32::Networking::WinHttp::{WINHTTP_INTERNET_SCHEME_HTTP as HTTP, WINHTTP_INTERNET_SCHEME_HTTPS as TLS, WINHTTP_INTERNET_SCHEME_SOCKS as SOCKS};
        let way = |scheme, server: &str, port| Some((scheme, server.to_string(), port));
        let is = |kind, server, port: i32| System::On(made(kind, server, &port.to_string(), ("", ""), "").unwrap());
        assert_eq!(listed([way(HTTP, "a.b", 80), way(SOCKS, "s.t", 1080)]), is(Kind::Http, "a.b", 80));
        // SOCKS is a proxy of its own kind, and never «none» or one for HTTP.
        assert_eq!(listed([way(SOCKS, "s.t", 1080)]), is(Kind::Socks, "s.t", 1080));
        assert_eq!(listed([way(SOCKS, "[::1]", 1080), None]), is(Kind::Socks, "::1", 1080));
        assert_eq!(listed([None]), System::Off);
        assert_eq!(listed([None, way(HTTP, "a.b", 80)]), System::Off);
        // What TDLib cannot use is passed by.
        assert_eq!(listed([way(TLS, "a.b", 443), way(HTTP, "", 80), way(HTTP, "a b", 80), way(HTTP, "c", 0), way(HTTP, "d", 9)]), is(Kind::Http, "d", 9));
        assert_eq!(listed([way(TLS, "a.b", 443), None]), System::Off);
        assert_eq!(listed([way(TLS, "a.b", 443)]), System::Unknown);
        assert_eq!(listed([]), System::Unknown);
    }

    /// Windows runs scripts that this test itself gives out. The settings of
    /// the computer are neither asked nor changed.
    #[test]
    fn windows_runs_a_script_and_tells_all_of_it() {
        use std::io::{Read, Write};
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let address = server.local_addr().unwrap();
        std::thread::spawn(move || {
            let mut kept = Vec::new();
            for mut asks in server.incoming().flatten() {
                let mut head = [0; 2048];
                let len = asks.read(&mut head).unwrap_or(0);
                let head = String::from_utf8_lossy(&head[..len]).into_owned();
                let says = match head.split(['/', '.']).nth(1) {
                    Some("socks") => "return 'SOCKS s.t:1080'",
                    Some("both") => "return 'PROXY a.b:80; DIRECT'",
                    Some("direct") => "return 'DIRECT'",
                    Some("broken") => "return nobody(1)",
                    // This one never gets an answer.
                    _ => {
                        kept.push(asks);
                        continue;
                    }
                };
                let script = format!("function FindProxyForURL(url, host) {{ {says}; }}");
                let kind = "Content-Type: application/x-ns-proxy-autoconfig\r\nConnection: close";
                let _ = write!(asks, "HTTP/1.1 200 OK\r\n{kind}\r\nContent-Length: {}\r\n\r\n{script}", script.len());
            }
        });
        let of = |name: &str, limit| by_script(Some(&format!("http://{address}/{name}.pac")), limit);
        let on = |kind, server, port| Some(System::On(made(kind, server, port, ("", ""), "").unwrap()));
        assert_eq!(of("socks", SCRIPT), on(Kind::Socks, "s.t", "1080"));
        assert_eq!(of("both", SCRIPT), on(Kind::Http, "a.b", "80"));
        assert_eq!(of("direct", SCRIPT), Some(System::Off));
        // It has failed, has not come in time, or is not there at all.
        assert_eq!(of("broken", SCRIPT), None);
        assert_eq!(of("silent", Duration::from_millis(300)), None);
        assert_eq!(by_script(Some("nonsense"), SCRIPT), None);
    }

    #[test]
    fn only_links_to_proxies_are_taken_from_a_text() {
        let text = "Мои: https://t.me/proxy?server=a&port=1&secret=ee\n\ntg://socks?server=b&port=2 https://t.me/durov \
            t.me/PROXY?server=c proxy https://evil.example/?x=proxy";
        assert_eq!(candidates(text).len(), 3);
        assert!(candidates(&format!("tg://proxy?server={}", "a".repeat(LINK))).is_empty());
        assert_eq!(candidates(&"tg://proxy?a=b ".repeat(LINKS + 5)).len(), LINKS);
    }

    #[test]
    fn the_one_that_worked_last_is_tried_first() {
        let proxy = made(Kind::Http, "a", "1", ("", ""), "").unwrap();
        let added = |id, last_used_date, is_enabled| types::AddedProxy { id, last_used_date, is_enabled, proxy: proxy.clone() };
        let ids = |list: Vec<types::AddedProxy>| list.iter().map(|added| added.id).collect::<Vec<_>>();
        let few = || vec![added(1, 5, false), added(2, 9, true), added(3, 7, false), added(4, 0, false)];
        assert_eq!((ids(others(few(), 0)), ids(others(few(), CHECKS))), (vec![3, 1, 4], vec![3, 1, 4]));
        // Every one of a long list has its turn.
        let many = || (1..=23).map(|id| added(id, 0, false)).collect::<Vec<_>>();
        assert_eq!(ids(others(many(), 0)), (1..=10).collect::<Vec<_>>());
        assert_eq!(ids(others(many(), CHECKS)), (11..=20).collect::<Vec<_>>());
        assert_eq!(ids(others(many(), 2 * CHECKS)), [21, 22, 23, 1, 2, 3, 4, 5, 6, 7]);
    }
}
