//! Where a proxy comes from besides the box: the settings of Windows, links in
//! the clipboard, and the next one of the list when one stops working.
//! boxes/connection_box.cpp, core/proxy_rotation_manager.cpp

use super::proxies::{Kind, made};
use crate::{kit::lang::t, ui::Rustgram};
use futures::future::{join, select_ok};
use gpui::Context;
use std::time::{Duration, Instant};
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

/// The proxy that Windows has been told to use. The settings are only read.
/// ponytail: a setup script (PAC) is not run, only an address that is written
/// down counts; WinHttpGetProxyForUrl if somebody needs the script.
pub fn of_windows() -> Option<types::Proxy> {
    use windows::{
        Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegGetValueW},
        core::w,
    };
    let key = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Internet Settings");
    let (mut on, mut size) = (0u32, 4u32);
    let mut text = [0u16; 1024];
    let mut long = size_of_val(&text) as u32;
    // SAFETY: the sizes are those of the places that are written to.
    unsafe {
        let to = Some((&raw mut on).cast());
        RegGetValueW(HKEY_CURRENT_USER, key, w!("ProxyEnable"), RRF_RT_REG_DWORD, None, to, Some(&mut size)).ok().ok()?;
        let to = Some(text.as_mut_ptr().cast());
        RegGetValueW(HKEY_CURRENT_USER, key, w!("ProxyServer"), RRF_RT_REG_SZ, None, to, Some(&mut long)).ok().ok()?;
    }
    let text = String::from_utf16_lossy(&text[..(long as usize / 2).min(text.len())]);
    named(text.trim_end_matches('\0')).filter(|_| on != 0)
}

async fn list(client: i32) -> Option<Vec<types::AddedProxy>> {
    let AddedProxies::AddedProxies(found) = functions::get_proxies(client).await.ok()?;
    Some(found.proxies)
}

impl Rustgram {
    /// «Use system proxy settings»: the proxy of Windows is on, or none if
    /// Windows has none. Asked anew whenever the connection breaks.
    pub fn proxy_of_windows(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client().filter(|_| self.layout.proxy_system) else { return };
        cx.spawn(async move |this, cx| {
            let wanted = cx.background_executor().spawn(async { of_windows() }).await;
            let Some(list) = list(client).await else { return };
            let on = list.iter().find(|added| added.is_enabled);
            let done = match (wanted, on) {
                (Some(wanted), Some(on)) if on.proxy == wanted => return,
                (Some(wanted), _) => match list.iter().find(|added| added.proxy == wanted) {
                    Some(added) => functions::enable_proxy(added.id, client).await,
                    None => functions::add_proxy(wanted, true, client).await.map(drop),
                },
                (None, Some(_)) => functions::disable_proxy(client).await,
                (None, None) => return,
            };
            if let Err(error) = done {
                // Neither the address nor the key is said here.
                eprintln!("TDLib: the proxy of Windows, {}", error.code);
            }
            let _ = this.update(cx, |this, cx| this.load_proxies(cx));
        })
        .detach();
    }

    /// The connection has been lost at `since`. If the user wants that, the
    /// other proxies are checked meanwhile, and when the time is over the
    /// first one that has answered is turned on.
    pub fn proxy_broken(&mut self, since: Instant, cx: &mut Context<Self>) {
        self.proxy_of_windows(cx);
        let Some(client) = self.client().filter(|_| self.layout.proxy_switch) else { return };
        let still = move |this: &mut Self| {
            let lost = this.link.is_some_and(|(_, at)| at == since);
            let wait = this.layout.proxy_wait.unwrap_or(WAIT);
            (lost && this.layout.proxy_switch && !this.layout.proxy_system).then(|| Duration::from_secs(wait.into()))
        };
        cx.spawn(async move |this, cx| {
            while let Ok(Some(wait)) = this.update(cx, |this, _| still(this)) {
                let timer = cx.background_executor().timer(wait);
                let list = list(client).await.unwrap_or_default();
                // Without a proxy there is nothing to be switched.
                if !list.iter().any(|added| added.is_enabled) {
                    return;
                }
                let check = |added: types::AddedProxy| {
                    Box::pin(async move {
                        functions::ping_proxy(Some(added.proxy), client).await.map(|Seconds::Seconds(_)| added.id)
                    })
                };
                let checks: Vec<_> = others(list).into_iter().map(check).collect();
                if checks.is_empty() {
                    return;
                }
                let (found, _) = join(select_ok(checks), timer).await;
                if !this.update(cx, |this, _| still(this).is_some()).unwrap_or(false) {
                    return;
                }
                if let Ok((id, _)) = found {
                    let _ = functions::enable_proxy(id, client).await;
                    let _ = this.update(cx, |this, cx| {
                        this.notify_user(t("own_proxy_switched").into(), cx);
                        this.load_proxies(cx);
                    });
                }
            }
        })
        .detach();
    }
}

/// The proxies that may stand in for the one that is on: those that have
/// worked last go first.
fn others(mut list: Vec<types::AddedProxy>) -> Vec<types::AddedProxy> {
    list.retain(|added| !added.is_enabled);
    list.sort_by_key(|added| std::cmp::Reverse(added.last_used_date));
    list.truncate(CHECKS);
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
        let order = others(vec![added(1, 5, false), added(2, 9, true), added(3, 7, false), added(4, 0, false)]);
        assert_eq!(order.iter().map(|added| added.id).collect::<Vec<_>>(), [3, 1, 4]);
    }
}
