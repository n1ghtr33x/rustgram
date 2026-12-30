//! Where a proxy comes from besides the box: the settings of Windows, links in
//! the clipboard, and the next one of the list when one stops working.
//! boxes/connection_box.cpp, core/proxy_rotation_manager.cpp

use super::proxies::{Kind, made};
use crate::{kit::lang::t, ui::Rustgram};
use futures::future::{join, select_ok};
use gpui::Context;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{AddedProxies, Seconds},
    functions, types,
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
        false => (Kind::Http, servers),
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
    /// It could not be read or understood: then nothing may be changed, or
    /// the user would go straight to the net without knowing it.
    Unknown,
}

/// That the settings of Windows are not understood is said once, not with every break.
static SAID: AtomicBool = AtomicBool::new(false);

/// `ProxyEnable`, `ProxyServer` and `AutoConfigURL`. A value that is not there
/// is zero or empty, and nothing if it could not be read.
/// ponytail: a setup script (PAC) is not run, only an address that is written
/// down counts; WinHttpGetProxyForUrl if somebody needs the script.
fn understood(on: Option<u32>, servers: Option<&str>, script: Option<&str>) -> System {
    match (on, servers, script) {
        (Some(0), _, Some("")) => System::Off,
        (Some(on), Some(servers), _) if on != 0 => named(servers).map_or(System::Unknown, System::On),
        _ => System::Unknown,
    }
}

/// The proxy that Windows has been told to use. The settings are only read.
fn of_windows() -> System {
    use windows::{
        Win32::{
            Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
            System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW},
        },
        core::{PCWSTR, w},
    };
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let (mut on, mut size) = (0u32, 4u32);
    let to = Some((&raw mut on).cast());
    // SAFETY: the size is that of the place that is written to.
    let read = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, w!("ProxyEnable"), RRF_RT_REG_DWORD, None, to, Some(&mut size)) };
    let on = match read {
        ERROR_SUCCESS => Some(on),
        ERROR_FILE_NOT_FOUND => Some(0),
        _ => None,
    };
    let text = |name: PCWSTR| {
        let mut text = [0u16; 1024];
        let mut long = size_of_val(&text) as u32;
        let to = Some(text.as_mut_ptr().cast());
        // SAFETY: the same.
        match unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_SZ, None, to, Some(&mut long)) } {
            ERROR_SUCCESS => {
                let text = String::from_utf16_lossy(&text[..(long as usize / 2).min(text.len())]);
                Some(text.trim_end_matches('\0').trim().to_string())
            }
            ERROR_FILE_NOT_FOUND => Some(String::new()),
            _ => None,
        }
    };
    understood(on, text(w!("ProxyServer")).as_deref(), text(w!("AutoConfigURL")).as_deref())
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
        cx.spawn(async move |this, cx| {
            let wanted = cx.background_executor().spawn(async { of_windows() }).await;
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
                if wanted == System::Unknown {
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
                if !this.update(cx, |this, _| this.layout.proxy_system).unwrap_or(false) {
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
        let off = |on, servers, script| understood(on, servers, script) == System::Off;
        assert!(off(Some(0), Some(""), Some("")) && off(Some(0), Some("a:1"), Some("")) && off(Some(0), None, Some("")));
        assert!(matches!(understood(Some(1), Some("a:1"), Some("http://pac")), System::On(proxy) if proxy.server == "a"));
        for (on, servers, script) in [
            (None, Some(""), Some("")),
            (Some(0), Some(""), Some("http://a/proxy.pac")),
            (Some(0), Some(""), None),
            (Some(1), Some(""), Some("")),
            (Some(1), Some("a b c"), Some("")),
            (Some(1), None, Some("")),
        ] {
            assert_eq!(understood(on, servers, script), System::Unknown, "{on:?} {servers:?} {script:?}");
        }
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
