//! Connecting through a proxy: SOCKS5, HTTP or Telegram's own MTProto.
//! TDLib keeps the list, for each account its own.

use super::proxy_ways::{self, WAIT, WAITS};
use crate::kit::lang::{say, t, tn};
use crate::{
    app::hidden,
    kit::boxes::{self, Dialog},
    kit::field::field,
    kit::icons::icon,
    kit::input::TextInput,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{ClipboardItem, Context, Div, Entity, FontWeight, Stateful, Window, div, prelude::*, px};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{AddedProxies, HttpUrl, InternalLinkType, OptionValue, ProxyType, Seconds},
    functions, types,
};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Socks,
    Http,
    Telegram,
}

impl Kind {
    const ALL: [Self; 3] = [Self::Socks, Self::Http, Self::Telegram];

    fn label(self) -> &'static str {
        match self {
            Self::Socks => "SOCKS5",
            Self::Http => "HTTP",
            Self::Telegram => "MTPROTO",
        }
    }

    pub fn of(kind: &ProxyType) -> Self {
        match kind {
            ProxyType::Socks5(_) => Self::Socks,
            ProxyType::Http(_) => Self::Http,
            ProxyType::Mtproto(_) => Self::Telegram,
        }
    }
}

/// A proxy that is being typed in: a new one, or one of the list with whether it is on
#[derive(Clone)]
struct Edit {
    of: Option<(i32, bool)>,
    kind: Kind,
    server: Entity<TextInput>,
    port: Entity<TextInput>,
    user: Entity<TextInput>,
    password: Entity<TextInput>,
    secret: Entity<TextInput>,
}

#[derive(Clone, Default)]
pub struct Proxies {
    /// Nothing until TDLib has answered
    list: Option<Vec<types::AddedProxy>>,
    /// How long an answer takes in seconds, or nothing if there is none
    pings: HashMap<i32, Option<f64>>,
    edit: Option<Edit>,
    /// Those deleted in this box, and where they stood: they can come back.
    dropped: Vec<(usize, types::AddedProxy)>,
    /// The one whose buttons are shown: Edit, Share, QR and Delete
    open: Option<i32>,
    /// All of them are deleted with one more click
    sure: bool,
    /// TDLib looks for servers with IPv6 addresses first
    ipv6: bool,
}

impl Proxies {
    /// Whether that number still stands for the same proxy. It may have been
    /// edited while the old one was asked.
    fn has(&self, asked: &types::AddedProxy) -> bool {
        self.list.iter().flatten().any(|added| added.id == asked.id && added.proxy == asked.proxy)
    }

    /// The list together with those just deleted, and whether each is there.
    fn shown(&self) -> Vec<(bool, &types::AddedProxy)> {
        let mut shown: Vec<_> = self.list.iter().flatten().map(|added| (true, added)).collect();
        for (at, gone) in &self.dropped {
            // It may have come back in another way.
            if !shown.iter().any(|(_, added)| added.proxy == gone.proxy) {
                shown.insert((*at).min(shown.len()), (false, gone));
            }
        }
        shown
    }

    fn remove(&mut self, id: i32) {
        let found = self.shown().iter().position(|(there, added)| *there && added.id == id);
        let Some((at, list)) = found.zip(self.list.as_mut()) else { return };
        let gone = list.extract_if(.., |added| added.id == id).next().expect("it has just been found");
        self.dropped.retain(|(_, old)| old.proxy != gone.proxy);
        self.dropped.push((at, gone));
        self.dropped.sort_by_key(|(at, _)| *at);
    }
}

/// supportsShare: Telegram has no links to HTTP proxies.
fn shares(proxy: &types::Proxy) -> bool {
    Kind::of(&proxy.r#type) != Kind::Http
}

/// ProxyDataToPublicLink. Without Telegram the made-up proxy has a link too.
async fn link_to(proxy: types::Proxy, client: Option<i32>) -> Option<String> {
    let Some(client) = client else { return Some(format!("https://t.me/proxy?server={}&port={}", proxy.server, proxy.port)) };
    let link = InternalLinkType::Proxy(types::InternalLinkTypeProxy { proxy: Some(proxy) });
    let HttpUrl::HttpUrl(link) = functions::get_internal_link(link, true, client).await.ok()?;
    Some(link.url)
}

/// Puts the fields together, or says what is wrong with them.
pub fn made(
    kind: Kind,
    server: &str,
    port: &str,
    (user, password): (&str, &str),
    secret: &str,
) -> Result<types::Proxy, &'static str> {
    let server = server.trim();
    if server.is_empty() || server.contains(char::is_whitespace) || server.contains('/') {
        return Err(t("own_enter_the_address_of"));
    }
    let port = port.trim().parse::<u16>().ok().filter(|port| *port > 0);
    let port = port.ok_or(t("own_the_port_is_a"))? as i32;
    let (username, password) = (user.trim().to_string(), password.to_string());
    let r#type = match kind {
        Kind::Socks => ProxyType::Socks5(types::ProxyTypeSocks5 { username, password }),
        Kind::Http => {
            ProxyType::Http(types::ProxyTypeHttp { username, password, http_only: false })
        }
        Kind::Telegram if secret.trim().is_empty() => return Err(t("own_enter_the_key_of")),
        Kind::Telegram => {
            ProxyType::Mtproto(types::ProxyTypeMtproto { secret: secret.trim().into() })
        }
    };
    Ok(types::Proxy { server: server.into(), port, r#type })
}

fn line(id: impl Into<gpui::ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(24.))
        .py(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(c("windowBgOver")))
}

impl Rustgram {
    /// The box may lie under that of a QR code.
    fn proxies(&mut self) -> Option<&mut Proxies> {
        self.open_box(|dialog| match dialog {
            Dialog::Proxies(proxies) => Some(proxies),
            _ => None,
        })
    }

    pub fn ask_proxies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut proxies = Proxies::default();
        if self.td.is_none() {
            let some = [
                (Kind::Telegram, "proxy.example.org", "443", Some(0.084)),
                (Kind::Socks, "10.0.0.7", "1080", Some(0.131)),
                (Kind::Http, "cache.example.org", "3128", None),
            ];
            let some = (1..).zip(some).map(|(id, (kind, server, port, ping))| {
                proxies.pings.insert(id, ping);
                let proxy = made(kind, server, port, ("", ""), "ee00").expect("a valid example");
                types::AddedProxy { id, last_used_date: 0, is_enabled: false, proxy }
            });
            proxies.list = Some(some.collect());
        }
        self.ask(Dialog::Proxies(proxies), window, cx);
        self.load_proxies(cx);
        self.proxy_of_windows(false, cx);
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_option("prefer_ipv6".into(), client).await;
            let on = matches!(found, Ok(OptionValue::Boolean(on)) if on.value);
            let _ = this.update(cx, |this, cx| {
                if let Some(proxies) = this.proxies() {
                    proxies.ipv6 = on;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn load_proxies(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let found = match functions::get_proxies(client).await {
                Ok(AddedProxies::AddedProxies(found)) => found.proxies,
                Err(error) => {
                    eprintln!("TDLib: no proxies, {}", error.code);
                    Vec::new()
                }
            };
            let shown = this.update(cx, |this, cx| {
                let open = this.proxies().map(|proxies| proxies.list = Some(found.clone()));
                cx.notify();
                open.is_some()
            });
            if !shown.unwrap_or(false) {
                return;
            }
            for added in found {
                let ping = functions::ping_proxy(Some(added.proxy.clone()), client).await;
                let time = ping.ok().map(|Seconds::Seconds(time)| time.seconds);
                let _ = this.update(cx, |this, cx| {
                    if let Some(proxies) = this.proxies().filter(|proxies| proxies.has(&added)) {
                        proxies.pings.insert(added.id, time);
                        cx.notify();
                    }
                });
            }
        })
        .detach();
    }

    /// Does something with the list and shows it anew.
    fn change_proxies<F, T>(&mut self, cx: &mut Context<Self>, request: F)
    where
        F: Future<Output = Result<T, types::Error>> + 'static,
        T: 'static,
    {
        cx.spawn(async move |this, cx| {
            let done = request.await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = done {
                    // Whatever the message says, no address and no key gets out with it.
                    eprintln!("TDLib: a proxy, {}", error.code);
                    this.notify_user(t("own_proxy_failed").into(), cx);
                }
                this.load_proxies(cx);
            });
        })
        .detach();
    }

    /// Without a number the proxies are turned off. Windows chooses none any more.
    fn choose_proxy(&mut self, id: Option<i32>, cx: &mut Context<Self>) {
        self.proxy_system(false, cx);
        let client = self.td.as_ref().map(|td| td.client);
        if let Some(list) = self.proxies().and_then(|proxies| proxies.list.as_mut()) {
            for added in list {
                added.is_enabled = Some(added.id) == id;
            }
        }
        match (client, id) {
            (Some(client), Some(id)) => {
                self.change_proxies(cx, functions::enable_proxy(id, client))
            }
            (Some(client), None) => self.change_proxies(cx, functions::disable_proxy(client)),
            _ => {}
        }
        cx.notify();
    }

    fn proxy_system(&mut self, on: bool, cx: &mut Context<Self>) {
        if self.layout.proxy_system != on {
            self.change_layout(|layout| layout.proxy_system = on, cx);
        }
    }

    /// Ctrl+C and Ctrl+V in the list: ProxiesBox::keyPressEvent. Returns
    /// whether the list is what the user sees.
    pub fn proxies_key(&mut self, paste: bool, cx: &mut Context<Self>) -> bool {
        let listed = matches!(&self.dialog, Some(Dialog::Proxies(proxies)) if proxies.edit.is_none());
        match paste {
            _ if !listed => {}
            true => self.proxy_from_clipboard(cx),
            false => self.proxy_share(None, cx),
        }
        listed
    }

    /// The links to one proxy, or to all that have links, one under another
    fn proxy_share(&mut self, only: Option<i32>, cx: &mut Context<Self>) {
        let client = self.client();
        let list = self.proxies().and_then(|proxies| proxies.list.clone()).unwrap_or_default();
        let list = list.into_iter().filter(move |added| only.is_none_or(|id| id == added.id) && shares(&added.proxy));
        let links = futures::future::join_all(list.map(|added| link_to(added.proxy, client)));
        cx.spawn(async move |this, cx| {
            let links: Vec<_> = links.await.into_iter().flatten().collect();
            let _ = this.update(cx, |this, cx| {
                if links.is_empty() {
                    return this.notify_user(t("own_proxy_failed").into(), cx);
                }
                hidden::copy(cx, ClipboardItem::new_string(links.join("\n")));
                let words = if only.is_some() { "lng_username_copied" } else { "lng_proxy_edit_share_list_toast" };
                this.notify_user(t(words).into(), cx);
            });
        })
        .detach();
    }

    fn proxy_qr(&mut self, proxy: types::Proxy, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client();
        cx.spawn_in(window, async move |this, cx| {
            let Some(link) = link_to(proxy, client).await else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                // The box may have been closed meanwhile.
                if this.proxies().is_some() {
                    this.ask(Dialog::Qr(link), window, cx);
                }
            });
        })
        .detach();
    }

    /// AddProxyFromClipboard: every link to a proxy that is in the clipboard
    /// gets into the list, and none is turned on.
    fn proxy_from_clipboard(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            // Made-up chats leave the clipboard alone.
            if let Some(proxies) = self.proxies() {
                let list = proxies.list.get_or_insert_default();
                let id = list.iter().map(|added| added.id).max().unwrap_or(0) + 1;
                let proxy = made(Kind::Telegram, "new.example.org", "443", ("", ""), "ee00").expect("a valid example");
                list.push(types::AddedProxy { id, last_used_date: 0, is_enabled: false, proxy });
            }
            return self.notify_user(t("lng_proxy_add_from_clipboard_good_toast").into(), cx);
        };
        let text = cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default();
        let known = self.proxies().and_then(|proxies| proxies.list.clone()).unwrap_or_default();
        cx.spawn(async move |this, cx| {
            let mut known: Vec<_> = known.into_iter().map(|added| added.proxy).collect();
            // The best of what has happened to the links
            let mut words = "lng_proxy_add_from_clipboard_failed_toast";
            for link in proxy_ways::candidates(&text) {
                let found = functions::get_internal_link_type(link, client).await;
                let Ok(InternalLinkType::Proxy(types::InternalLinkTypeProxy { proxy: Some(proxy) })) = found else { continue };
                if known.contains(&proxy) {
                    if words == "lng_proxy_add_from_clipboard_failed_toast" {
                        words = "lng_proxy_add_from_clipboard_existing_toast";
                    }
                } else if functions::add_proxy(proxy.clone(), false, client).await.is_ok() {
                    known.push(proxy);
                    words = "lng_proxy_add_from_clipboard_good_toast";
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.notify_user(t(words).into(), cx);
                this.load_proxies(cx);
            });
        })
        .detach();
    }

    /// «Delete All», once the user is sure
    fn proxy_drop_all(&mut self, cx: &mut Context<Self>) {
        let Some(proxies) = self.proxies() else { return };
        cx.notify();
        if !std::mem::replace(&mut proxies.sure, true) {
            return;
        }
        proxies.sure = false;
        let list: Vec<_> = proxies.list.iter().flatten().map(|added| added.id).collect();
        for id in &list {
            proxies.remove(*id);
        }
        self.proxy_system(false, cx);
        let Some(client) = self.client() else { return };
        self.change_proxies(cx, async move {
            for id in list {
                functions::remove_proxy(id, client).await?;
            }
            Ok(())
        });
    }

    fn proxy_ipv6(&mut self, cx: &mut Context<Self>) {
        let Some(proxies) = self.proxies() else { return };
        proxies.ipv6 = !proxies.ipv6;
        let value = OptionValue::Boolean(types::OptionValueBoolean { value: proxies.ipv6 });
        cx.notify();
        let Some(client) = self.client() else { return };
        self.change_proxies(cx, functions::set_option("prefer_ipv6".into(), Some(value), client));
    }

    fn drop_proxy(&mut self, id: i32, cx: &mut Context<Self>) {
        if let Some(proxies) = self.proxies() {
            proxies.remove(id);
        }
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            self.change_proxies(cx, functions::remove_proxy(id, client));
        }
        cx.notify();
    }

    /// Puts a proxy back that was deleted in this box: restoreItem. If it was
    /// on and nothing has taken its place, it is on again.
    fn restore_proxy(&mut self, id: i32, cx: &mut Context<Self>) {
        let (client, system) = (self.client(), self.layout.proxy_system);
        let Some(proxies) = self.proxies() else { return };
        let Some((at, mut gone)) = proxies.dropped.iter().find(|(_, gone)| gone.id == id).cloned() else { return };
        let list = proxies.list.get_or_insert_default();
        gone.is_enabled &= !system && !list.iter().any(|added| added.is_enabled);
        cx.notify();
        match client {
            // The box shows it as deleted until Telegram has it again.
            Some(client) => self.change_proxies(cx, functions::add_proxy(gone.proxy, gone.is_enabled, client)),
            None => list.insert(at.min(list.len()), gone),
        }
    }

    /// Saves a proxy and connects through it.
    pub fn use_proxy(&mut self, proxy: types::Proxy, cx: &mut Context<Self>) {
        self.proxy_system(false, cx);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(list) = self.proxies().and_then(|proxies| proxies.list.as_mut()) {
                let id = list.iter().map(|added| added.id).max().unwrap_or(0) + 1;
                for added in list.iter_mut() {
                    added.is_enabled = false;
                }
                list.push(types::AddedProxy { id, last_used_date: 0, is_enabled: true, proxy });
            }
            cx.notify();
            return;
        };
        self.change_proxies(cx, functions::add_proxy(proxy, true, client));
    }

    /// The fields for a new proxy, or for one of the list with what it has
    fn proxy_edit(&mut self, added: Option<types::AddedProxy>, window: &mut Window, cx: &mut Context<Self>) {
        let of = added.as_ref().map(|added| (added.id, added.is_enabled));
        let proxy = added.map(|added| added.proxy);
        let kind = proxy.as_ref().map_or(Kind::Socks, |proxy| Kind::of(&proxy.r#type));
        let (server, port) = proxy.as_ref().map_or_else(Default::default, |proxy| (proxy.server.clone(), proxy.port.to_string()));
        let (user, password, secret) = match proxy.map(|proxy| proxy.r#type) {
            Some(ProxyType::Socks5(socks)) => (socks.username, socks.password, String::new()),
            Some(ProxyType::Http(http)) => (http.username, http.password, String::new()),
            Some(ProxyType::Mtproto(own)) => (String::new(), String::new(), own.secret),
            None => Default::default(),
        };
        let edit = Edit {
            of,
            kind,
            server: self.box_field(t("lng_proxy_box_server"), &server, window, cx),
            port: self.box_field(t("lng_connection_port_ph"), &port, window, cx),
            user: self.box_field(t("own_name_if_needed"), &user, window, cx),
            password: self.box_secret(t("own_password_if_needed"), &password, window, cx),
            secret: self.box_field(t("lng_connection_proxy_secret_ph"), &secret, window, cx),
        };
        window.focus(&gpui::Focusable::focus_handle(&edit.server, cx), cx);
        if let Some(proxies) = self.proxies() {
            (proxies.edit, proxies.sure) = (Some(edit), false);
        }
        cx.notify();
    }

    fn proxy_edited(&mut self, id: i32, on: bool, proxy: types::Proxy, cx: &mut Context<Self>) {
        if let Some(proxies) = self.proxies() {
            proxies.pings.remove(&id);
            let list = proxies.list.iter_mut().flatten();
            for added in list.filter(|added| added.id == id) {
                added.proxy = proxy.clone();
            }
        }
        cx.notify();
        let Some(client) = self.client() else { return };
        self.change_proxies(cx, functions::edit_proxy(id, proxy, on, client));
    }

    /// The main button: from the list to the fields, and from there back.
    pub fn submit_proxy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.proxies().and_then(|proxies| proxies.edit.clone());
        let Some(edit) = edit else { return self.proxy_edit(None, window, cx) };
        let text = |field: &Entity<TextInput>| field.read(cx).text().to_string();
        let account = (text(&edit.user), text(&edit.password));
        let made = made(
            edit.kind,
            &text(&edit.server),
            &text(&edit.port),
            (&account.0, &account.1),
            &text(&edit.secret),
        );
        match made {
            Ok(proxy) => {
                if let Some(proxies) = self.proxies() {
                    proxies.edit = None;
                }
                window.focus(&self.dialog_focus, cx);
                match edit.of {
                    Some((id, on)) => self.proxy_edited(id, on, proxy, cx),
                    None => self.use_proxy(proxy, cx),
                }
            }
            Err(mistake) => self.notify_user(mistake.into(), cx),
        }
    }

    pub fn proxies_box(&self, proxies: &Proxies, scale: f32, cx: &mut Context<Self>) -> (Div, &'static str) {
        let dim = c("windowSubTextFg");
        if let Some(edit) = &proxies.edit {
            let kinds = Kind::ALL.map(|kind| {
                line(kind.label()).px(px(0.)).child(crate::kit::toggles::radio("radio", edit.kind == kind)).child(kind.label()).on_click(
                    cx.listener(move |this, _, _, cx| {
                        if let Some(edit) = this.proxies().and_then(|p| p.edit.as_mut()) {
                            edit.kind = kind;
                        }
                        cx.notify();
                    }),
                )
            });
            let mut fields = vec![&edit.server, &edit.port];
            match edit.kind {
                Kind::Telegram => fields.push(&edit.secret),
                _ => fields.extend([&edit.user, &edit.password]),
            }
            let body = div().child(div().flex().justify_between().children(kinds));
            return (body.children(fields.into_iter().map(field)), t("lng_ai_compose_tone_save"));
        }
        let Some(list) = &proxies.list else {
            return (div().text_color(dim).child(t("lng_community_chat_loading")), t("lng_proxy_add"));
        };
        let system = self.layout.proxy_system;
        let none = !system && !list.iter().any(|added| added.is_enabled);
        let link = |id: (&'static str, u64), words: &'static str, color: &str| {
            let link = div().id(id).px(px(4.)).rounded(px(4.)).cursor_pointer().text_color(c(color)).child(words);
            crate::ui::key_stop(link, "windowBgOver")
        };
        let rows = proxies.shown().into_iter().map(|(there, added)| {
            let id = added.id;
            // A proxy that is on tells how it goes, the others only whether they answer.
            let state = match proxies.pings.get(&id) {
                _ if added.is_enabled && self.link.is_some() => t("lng_proxy_connecting").to_string(),
                None if added.is_enabled => t("lng_proxy_online").into(),
                None => t("own_checking").into(),
                Some(None) => t("lng_proxy_unavailable").into(),
                Some(Some(time)) => say("own_answers_in_ms", &[("round", &(time * 1000.).round())]),
            };
            let about = format!("{}, {state}", Kind::of(&added.proxy.r#type).label());
            let server = format!("{}:{}", added.proxy.server, added.proxy.port);
            let open = proxies.open == Some(id);
            let key = id as u64;
            let (one, sent) = (added.clone(), added.proxy.clone());
            let shared = shares(&added.proxy).then(|| {
                [
                    link(("proxy-share", key), t("lng_proxy_edit_share"), "windowActiveTextFg")
                        .on_click(cx.listener(move |this, _, _, cx| this.proxy_share(Some(id), cx))),
                    link(("proxy-qr", key), t("own_qr_code"), "windowActiveTextFg")
                        .on_click(cx.listener(move |this, _, window, cx| this.proxy_qr(sent.clone(), window, cx))),
                ]
            });
            // What the menu of a row has in Telegram Desktop
            let more = open.then(|| {
                div()
                    .flex()
                    .flex_wrap()
                    .gap_x(px(10.))
                    .pl(px(52.))
                    .pb(px(8.))
                    .child(
                        link(("proxy-edit", key), t("lng_proxy_menu_edit"), "windowActiveTextFg")
                            .on_click(cx.listener(move |this, _, window, cx| this.proxy_edit(Some(one.clone()), window, cx))),
                    )
                    .children(shared.into_iter().flatten())
                    .child(
                        link(("proxy-drop", key), t("lng_proxy_menu_delete"), "attentionButtonFg")
                            .on_click(cx.listener(move |this, _, _, cx| this.drop_proxy(id, cx))),
                    )
            });
            let row = line(("proxy", key));
            if !there {
                let words = div().flex_1().min_w_0().opacity(0.4); // stickersRowDisabledOpacity
                let name = div().truncate().font_weight(FontWeight::SEMIBOLD).child(server);
                let about = div().truncate().text_color(dim).child(Kind::of(&added.proxy.r#type).label());
                let back = link(("proxy-back", key), t("lng_proxy_menu_restore"), "windowActiveTextFg")
                    .flex_none()
                    .on_click(cx.listener(move |this, _, _, cx| this.restore_proxy(id, cx)));
                // The space of the radio button, so that the names stay in line
                return div().flex_none().child(row.cursor_default().pl(px(58.)).child(words.child(name).child(about)).child(back));
            }
            let row = row
                .child(crate::kit::toggles::radio("radio", added.is_enabled))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(server),
                        )
                        .child(div().truncate().text_color(dim).child(about)),
                )
                .child(
                    div()
                        .id(("proxy-more", key))
                        .flex_none()
                        .size(px(30.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .hover(|s| s.bg(c("windowBgRipple")))
                        .child(icon("title_menu_dots", c("menuIconFg"), scale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(proxies) = this.proxies() {
                                proxies.open = (!open).then_some(id);
                            }
                            cx.notify();
                        })),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.choose_proxy(Some(id), cx)));
            div().flex_none().child(row).children(more)
        });
        let rows: Vec<_> = rows.collect();
        let list = div()
            .mx(px(-24.))
            .child(
                line("proxy-none")
                    .child(crate::kit::toggles::radio("radio", none))
                    .child(t("own_without_a_proxy"))
                    .on_click(cx.listener(|this, _, _, cx| this.choose_proxy(None, cx))),
            )
            .child(
                line("proxy-system")
                    .child(crate::kit::toggles::radio("radio", system))
                    .child(div().min_w_0().child(t("lng_proxy_use_system_settings")))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.proxy_system(true, cx);
                        this.proxy_of_windows(true, cx);
                    })),
            )
            .children(rows);
        let note = t("own_the_proxy_works_for");
        let all = div()
            .mt(px(8.))
            .ml(px(-4.))
            .flex()
            .flex_col()
            .items_start()
            .gap(px(6.))
            .child(
                link(("proxy-all", 0), t("lng_proxy_add_from_clipboard"), "windowActiveTextFg")
                    .on_click(cx.listener(|this, _, _, cx| this.proxy_from_clipboard(cx))),
            )
            .when(proxies.list.iter().flatten().any(|added| shares(&added.proxy)), |el| {
                let words = t("lng_proxy_edit_share_list_button");
                el.child(
                    link(("proxy-all", 1), words, "windowActiveTextFg")
                        .on_click(cx.listener(|this, _, _, cx| this.proxy_share(None, cx))),
                )
            })
            .when(proxies.list.iter().flatten().next().is_some(), |el| {
                let words = if proxies.sure { t("own_proxy_drop_sure") } else { t("lng_group_invite_context_delete_all") };
                el.child(
                    link(("proxy-all", 2), words, "attentionButtonFg")
                        .on_click(cx.listener(|this, _, _, cx| this.proxy_drop_all(cx))),
                )
            });
        let ipv6 = boxes::checkbox("proxy-ipv6", t("lng_connection_try_ipv6").into(), proxies.ipv6, scale)
            .mt(px(14.))
            .on_click(cx.listener(|this, _, _, cx| this.proxy_ipv6(cx)));
        let switches = self.layout.proxy_switch;
        let turns = boxes::checkbox("proxy-switch", t("lng_proxy_auto_switch").into(), switches, scale)
            .mt(px(12.))
            .on_click(cx.listener(|this, _, _, cx| {
                this.change_layout(|layout| layout.proxy_switch = !layout.proxy_switch, cx)
            }));
        let wait = self.layout.proxy_wait.unwrap_or(WAIT);
        let waits = switches.then(|| {
            let of = |seconds: u32| {
                let words = tn("lng_proxy_auto_switch_timeout", seconds.into(), &[]);
                let look = if seconds == wait { ("windowBgActive", "windowFgActive") } else { ("windowBgOver", "windowFg") };
                let place = div().id(("proxy-wait", seconds as u64)).px(px(9.)).py(px(3.)).rounded(px(11.)).cursor_pointer();
                crate::ui::key_stop(place, look.0).bg(c(look.0)).text_color(c(look.1)).child(words).on_click(cx.listener(
                    move |this, _, _, cx| this.change_layout(|layout| layout.proxy_wait = Some(seconds), cx),
                ))
            };
            let about = div().mt(px(8.)).text_color(dim).child(t("lng_proxy_auto_switch_about"));
            div().child(div().mt(px(8.)).flex().gap(px(6.)).children(WAITS.map(of))).child(about)
        });
        let body = div().px(px(24.)).child(list).child(all).child(ipv6).child(turns).children(waits);
        let body = body.child(div().mt(px(8.)).text_color(dim).child(note));
        // With the title and the buttons it still fits into the smallest window.
        let body = div().id("proxies").max_h(px(350.)).overflow_y_scroll().child(body);
        let body = div().mx(px(-24.)).child(crate::kit::scroll::scrolled("proxies-scroll", body, |bar| bar.solid().edges()));
        (body, t("lng_proxy_add"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_answer_counts_only_for_the_proxy_that_was_asked() {
        let of = |server| made(Kind::Http, server, "1", ("", ""), "").unwrap();
        let added = |id, server| types::AddedProxy { id, last_used_date: 0, is_enabled: false, proxy: of(server) };
        let mut proxies = Proxies { list: Some(vec![added(1, "a"), added(2, "b")]), ..Proxies::default() };
        assert!(proxies.has(&added(1, "a")) && !proxies.has(&added(1, "b")) && !proxies.has(&added(3, "a")));
        proxies.list = Some(vec![added(1, "c")]);
        assert!(!proxies.has(&added(1, "a")));
    }

    #[test]
    fn what_was_deleted_is_shown_where_it_stood() {
        let added = |id: i32| {
            let proxy = made(Kind::Http, &format!("s{id}"), "1", ("", ""), "").unwrap();
            types::AddedProxy { id, last_used_date: 0, is_enabled: false, proxy }
        };
        let see = |proxies: &Proxies| {
            proxies.shown().iter().map(|(there, added)| if *there { added.id } else { -added.id }).collect::<Vec<_>>()
        };
        let mut proxies = Proxies { list: Some([1, 2, 3].map(added).into()), ..Proxies::default() };
        proxies.remove(2);
        proxies.remove(1);
        assert_eq!(see(&proxies), [-1, -2, 3]);
        proxies.remove(3);
        proxies.remove(3);
        assert_eq!(see(&proxies), [-1, -2, -3]);
        // It is back under another number, and at the end, where Telegram puts it.
        proxies.list = Some(vec![types::AddedProxy { id: 9, ..added(2) }]);
        assert_eq!(see(&proxies), [-1, 9, -3]);
        proxies.remove(9);
        assert_eq!(see(&proxies), [-1, -9, -3]);
    }

    #[test]
    fn proxies_are_checked_before_saving() {
        let none = ("", "");
        let good = made(Kind::Socks, " 10.0.0.1 ", "1080", none, "").unwrap();
        assert_eq!((good.server.as_str(), good.port), ("10.0.0.1", 1080));
        assert!(made(Kind::Socks, "http://a.b", "1080", none, "").is_err());
        assert!(made(Kind::Http, "a.b", "70000", none, "").is_err());
        assert!(made(Kind::Http, "a.b", "0", none, "").is_err());
        assert!(made(Kind::Telegram, "a.b", "443", none, " ").is_err());
        let own = made(Kind::Telegram, "a.b", "443", none, "ee12").unwrap();
        assert_eq!(Kind::of(&own.r#type), Kind::Telegram);
    }
}