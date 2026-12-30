//! Connecting through a proxy: SOCKS5, HTTP or Telegram's own MTProto.
//! TDLib keeps the list, for each account its own.

use crate::kit::lang::{say, t};
use crate::{
    kit::boxes::Dialog,
    kit::input::TextInput,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, Entity, FontWeight, Stateful, Window, div, prelude::*, px};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{AddedProxies, ProxyType, Seconds},
    functions, types,
};

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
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

    fn of(kind: &ProxyType) -> Self {
        match kind {
            ProxyType::Socks5(_) => Self::Socks,
            ProxyType::Http(_) => Self::Http,
            ProxyType::Mtproto(_) => Self::Telegram,
        }
    }
}

/// A proxy that is being typed in
#[derive(Clone)]
struct Edit {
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
}

/// Puts the fields together, or says what is wrong with them.
fn made(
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
    fn proxies(&mut self) -> Option<&mut Proxies> {
        match &mut self.dialog {
            Some(Dialog::Proxies(proxies)) => Some(proxies),
            _ => None,
        }
    }

    pub fn ask_proxies(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut proxies = Proxies::default();
        if self.td.is_none() {
            let made = made(Kind::Telegram, "proxy.example.org", "443", ("", ""), "ee00");
            let proxy = made.expect("a valid example");
            let example = types::AddedProxy { id: 1, last_used_date: 0, is_enabled: false, proxy };
            proxies.pings.insert(1, Some(0.084));
            proxies.list = Some(vec![example]);
        }
        self.ask(Dialog::Proxies(proxies), window, cx);
        self.load_proxies(cx);
    }

    fn load_proxies(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let found = match functions::get_proxies(client).await {
                Ok(AddedProxies::AddedProxies(found)) => found.proxies,
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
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
                let ping = functions::ping_proxy(Some(added.proxy), client).await;
                let time = ping.ok().map(|Seconds::Seconds(time)| time.seconds);
                let _ = this.update(cx, |this, cx| {
                    if let Some(proxies) = this.proxies() {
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
                    // The message never contains the password.
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                }
                this.load_proxies(cx);
            });
        })
        .detach();
    }

    /// Without a number the proxies are turned off.
    fn choose_proxy(&mut self, id: Option<i32>, cx: &mut Context<Self>) {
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

    fn drop_proxy(&mut self, id: i32, cx: &mut Context<Self>) {
        if let Some(list) = self.proxies().and_then(|proxies| proxies.list.as_mut()) {
            list.retain(|added| added.id != id);
        }
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            self.change_proxies(cx, functions::remove_proxy(id, client));
        }
        cx.notify();
    }

    /// Saves a proxy and connects through it.
    pub fn use_proxy(&mut self, proxy: types::Proxy, cx: &mut Context<Self>) {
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

    /// The main button: from the list to the fields, and from there back.
    pub fn submit_proxy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let edit = self.proxies().and_then(|proxies| proxies.edit.clone());
        let Some(edit) = edit else {
            let server = self.box_field(t("lng_proxy_box_server"), "", window, cx);
            let edit = Edit {
                kind: Kind::Socks,
                port: self.box_field(t("lng_connection_port_ph"), "", window, cx),
                user: self.box_field(t("own_name_if_needed"), "", window, cx),
                password: self.box_field(t("own_password_if_needed"), "", window, cx),
                secret: self.box_field(t("lng_connection_proxy_secret_ph"), "", window, cx),
                server: server.clone(),
            };
            if let Some(proxies) = self.proxies() {
                proxies.edit = Some(edit);
            }
            window.focus(&gpui::Focusable::focus_handle(&server, cx), cx);
            cx.notify();
            return;
        };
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
                self.use_proxy(proxy, cx);
            }
            Err(mistake) => self.notify_user(mistake.into(), cx),
        }
    }

    pub fn proxies_box(&self, proxies: &Proxies, cx: &mut Context<Self>) -> (Div, &'static str) {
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
            let field = |input: &Entity<TextInput>| {
                div()
                    .mt(px(12.))
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .child(input.clone())
            };
            let mut fields = vec![&edit.server, &edit.port];
            match edit.kind {
                Kind::Telegram => fields.push(&edit.secret),
                _ => fields.extend([&edit.user, &edit.password]),
            }
            let body = div().child(div().flex().gap(px(20.)).children(kinds));
            return (body.children(fields.into_iter().map(field)), t("lng_ai_compose_tone_save"));
        }
        let Some(list) = &proxies.list else {
            return (div().text_color(dim).child(t("lng_community_chat_loading")), t("lng_proxy_add"));
        };
        let none = !list.iter().any(|added| added.is_enabled);
        let rows = list.iter().map(|added| {
            let id = added.id;
            let state = match proxies.pings.get(&id) {
                None => t("own_checking").to_string(),
                Some(None) => t("lng_proxy_unavailable").into(),
                Some(Some(time)) => say("own_answers_in_ms", &[("round", &(time * 1000.).round())]),
            };
            let about = format!("{}, {state}", Kind::of(&added.proxy.r#type).label());
            line(("proxy", id as u64))
                .child(crate::kit::toggles::radio("radio", added.is_enabled))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(format!("{}:{}", added.proxy.server, added.proxy.port)),
                        )
                        .child(div().truncate().text_color(dim).child(about)),
                )
                .child(
                    div()
                        .id(("proxy-drop", id as u64))
                        .flex_none()
                        .text_color(c("attentionButtonFg"))
                        .child(t("lng_box_delete"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.drop_proxy(id, cx);
                        })),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.choose_proxy(Some(id), cx)))
        });
        let rows: Vec<_> = rows.collect();
        let list = div()
            .id("proxies")
            .mx(px(-24.))
            .max_h(px(320.))
            .overflow_y_scroll()
            .child(
                line("proxy-none")
                    .child(crate::kit::toggles::radio("radio", none))
                    .child(t("own_without_a_proxy"))
                    .on_click(cx.listener(|this, _, _, cx| this.choose_proxy(None, cx))),
            )
            .children(rows);
        let note = t("own_the_proxy_works_for");
        let body = div().child(list).child(div().mt(px(8.)).text_color(dim).child(note));
        (body, t("lng_proxy_add"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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