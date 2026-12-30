//! The reaction of a double click, signing in to sites with a bot's button and
//! one's own picture for a contact.

use crate::{
    kit::boxes::{Dialog, button, checkbox, label_rich},
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf},
    telegram::model::ReactionKind,
    messages::rich::Link,
    settings::window::{row, toggle},
    kit::theme::c,
    ui::{Rustgram, rounded_avatar},
};
use gpui::{Context, Div, FontWeight, Stateful, Window, div, prelude::*, px};
use std::time::{Duration, Instant};
use tdlib_rs::{
    enums::{HttpUrl, LoginUrlInfo},
    functions, types,
};

const CHOICES: [&str; 16] = [
    "❤️", "👍", "👎", "🔥", "🥰", "👏", "😁", "🤔", "🤯", "😱", "🤬", "😢", "🎉", "🤩", "🙏", "👌",
];

/// Telegram writes the heart without the sign that makes it colored.
fn plain(emoji: &str) -> String {
    emoji.replace('\u{fe0f}', "")
}

/// Signing in to a site as the user, before it is allowed
#[derive(Clone)]
pub struct Login {
    chat: i64,
    message: i64,
    button: i64,
    url: String,
    domain: String,
    bot: i64,
    /// Whether the bot asks to write to the user
    asks: bool,
    enter: bool,
    write: bool,
    /// Whether the site asks for the phone number, and whether that question
    /// is the one that is open
    phone: bool,
    sure: bool,
    /// The link that was followed, unless it is a button under a message
    link: Option<String>,
    /// The system and the program, the address and the place of who signs in
    from: [[String; 2]; 2],
    /// Since when it can be read
    since: Instant,
}

impl Login {
    /// Whether the box is `login_details`
    pub fn has_details(&self) -> bool {
        self.link.is_some() && !self.sure
    }
}

/// A page can bring the box where the user is about to press: that long a
/// yes does not count.
const GRACE: Duration = Duration::from_millis(500);

/// tg://oauth: a site or a program lets somebody sign in with a link.
pub fn is_oauth(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let path = lower.strip_prefix("tg:").map(|rest| rest.trim_start_matches('/'));
    path.is_some_and(|path| path.split(['?', '/', '#']).next() == Some("oauth"))
}

/// InternalPassportOrOAuthLink: such a link lets somebody else in, so it is
/// followed only when Windows hands it over, never from a message or a page.
pub fn is_outer(url: &str) -> bool {
    if !crate::messages::interact::is_telegram(url) {
        return false;
    }
    let lower = url.trim().to_ascii_lowercase();
    let (path, query) = crate::app::outside::parts(&lower);
    // name.t.me is t.me/name.
    let site = lower.split_once("://").map_or(lower.as_str(), |(_, rest)| rest);
    let path = site.split_once(".t.me").map(|(name, _)| name).filter(|name| !name.contains('/')).unwrap_or(path);
    let name = path.split(['/', '#']).next().unwrap_or_default();
    let domain = query.split('&').find_map(|pair| pair.strip_prefix("domain=")).filter(|_| name == "resolve");
    ["oauth", "passport", "telegrampassport"].contains(&domain.unwrap_or(name))
}

impl Rustgram {
    pub fn quick_reaction(&self) -> ReactionKind {
        self.quick.clone().unwrap_or_else(|| ReactionKind::Emoji(plain(CHOICES[0])))
    }

    pub fn react_quickly(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        let kind = self.quick_reaction();
        self.react(chat, message, kind, cx);
    }

    pub fn quick_box(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let now = self.quick_reaction();
        let cells = CHOICES.iter().filter_map(|symbol| {
            let kind = ReactionKind::Emoji(plain(symbol));
            let index = *emoji::isolated(symbol)?.first()?;
            let on = kind == now;
            Some(
                div()
                    .id(*symbol)
                    .size(px(34.))
                    .rounded(px(8.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .when(on, |el| el.bg(c("windowBgActive")))
                    .when(!on, |el| el.hover(|s| s.bg(c("windowBgOver"))))
                    .child(emoji::picture(index, 24., scale))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_dialog(window, cx);
                        this.choose_quick(kind.clone(), cx);
                    })),
            )
        });
        let cells: Vec<_> = cells.collect();
        div().flex().flex_wrap().children(cells)
    }

    pub fn choose_quick(&mut self, kind: ReactionKind, cx: &mut Context<Self>) {
        self.quick = Some(kind.clone());
        cx.notify();
        if let Some(client) = self.client() {
            let kind = crate::telegram::requests::reaction_type(kind);
            let request = functions::set_default_reaction_type(kind, client);
            self.attempt("Не удалось сменить реакцию", cx, request);
        }
    }

    /// A button of a bot that signs in to a site.
    pub fn press_login(
        &mut self,
        (chat, message, button): (i64, i64, i64),
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let login = Login {
            chat,
            message,
            button,
            url,
            domain: "example.com".into(),
            bot: chat,
            asks: true,
            enter: true,
            write: false,
            phone: false,
            sure: false,
            link: None,
            from: Default::default(),
            since: Instant::now(),
        };
        let Some(client) = self.client() else {
            return self.ask(Dialog::Login(login), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let info = functions::get_login_url_info(chat, message, button, client).await;
            let _ = this.update_in(cx, |this, window, cx| match info {
                Ok(LoginUrlInfo::Open(info)) => this.follow(Link::Hidden(info.url), window, cx),
                Ok(LoginUrlInfo::RequestConfirmation(info)) => {
                    let login = Login {
                        url: info.url,
                        domain: info.domain,
                        bot: info.bot_user_id,
                        asks: info.request_write_access,
                        ..login
                    };
                    this.ask(Dialog::Login(login), window, cx);
                }
                // The address still works, only without signing in.
                Err(_) => this.follow(Link::Hidden(login.url), window, cx),
            });
        })
        .detach();
    }

    /// RequestUrl: a link that signs in
    pub fn press_oauth(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if crate::app::lock::on() {
            return;
        }
        let link = Some(url.clone());
        let login = move |info: types::LoginUrlInfoRequestConfirmation| Login {
            chat: 0,
            message: 0,
            button: 0,
            url: info.url,
            domain: info.domain,
            bot: info.bot_user_id,
            asks: info.request_write_access,
            enter: true,
            write: false,
            phone: info.request_phone_number_access,
            sure: false,
            link,
            from: [[info.platform, info.browser], [info.ip_address, info.location]],
            since: Instant::now(),
        };
        let Some(client) = self.client() else {
            let info = types::LoginUrlInfoRequestConfirmation {
                url,
                domain: "example.com".into(),
                bot_user_id: self.selected.unwrap_or_default(),
                request_write_access: true,
                request_phone_number_access: true,
                browser: "Firefox 140".into(),
                platform: "Windows 11".into(),
                ip_address: "192.0.2.7".into(),
                location: "Германия".into(),
            };
            return self.ask(Dialog::Login(login(info)), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let info = functions::get_external_link_info(url, client).await;
            let _ = this.update_in(cx, |this, window, cx| match info {
                Ok(LoginUrlInfo::RequestConfirmation(info)) if !crate::app::lock::on() => {
                    this.ask(Dialog::Login(login(info)), window, cx)
                }
                // Only a site can be opened then.
                Ok(LoginUrlInfo::Open(info)) if crate::messages::interact::web_address(&info.url).is_some() => {
                    this.follow(Link::Hidden(info.url), window, cx)
                }
                Ok(_) | Err(_) => this.notify_user(t("lng_url_auth_phone_toast_bad_expired").into(), cx),
            });
        })
        .detach();
    }

    /// The words of the button that closes the box
    pub fn login_no(login: &Login) -> &'static str {
        if login.sure { t("lng_url_auth_phone_sure_deny") } else { "Отмена" }
    }

    pub fn login_box(&self, login: &Login, scale: f32, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        if login.sure {
            let phone = self.people.get(&self.me).map(|me| format!("+{}", me.phone)).unwrap_or_default();
            let words = tf("lng_url_auth_phone_sure_text", &[("domain", &login.domain), ("phone", &phone)]);
            return (t("lng_url_auth_phone_sure_title"), label_rich(&words), t("lng_allow_bot"));
        }
        let me = self.people.get(&self.me).map(|me| me.name.clone()).unwrap_or_default();
        let bot = self.people.get(&login.bot).map(|bot| bot.name.clone());
        let bot = bot.unwrap_or_else(|| self.chat_name(login.bot));
        let turn = |id, label, on: bool, flag: fn(&mut Login) -> &mut bool| {
            checkbox(id, label, on, scale).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(Dialog::Login(login)) = &mut this.dialog {
                    let flag = flag(login);
                    *flag = !*flag;
                }
                cx.notify();
            }))
        };
        let enter = turn(
            "login-enter",
            format!("Войти на {} как {me}", login.domain),
            login.enter,
            |login| &mut login.enter,
        );
        let write = (login.asks && login.enter).then(|| {
            let label = format!("Разрешить «{bot}» писать мне");
            turn("login-write", label, login.write, |login| &mut login.write)
        });
        let body = div()
            .child(format!("Открыть {} в браузере?", login.domain))
            .child(enter)
            .children(write)
            .when(login.enter, |el| {
                let words = "Сайт узнает ваше имя, имя пользователя и фото, но не номер телефона.";
                el.child(div().mt(px(12.)).text_color(c("windowSubTextFg")).child(words))
            });
        ("Вход на сайт", body, "Открыть")
    }

    /// Nothing opens here when a link asks: it is another device that gets
    /// in, so the box is about that one. UrlAuthBox::ShowDetails, the whole
    /// box with its buttons.
    pub fn login_details(&self, login: &Login, scale: f32, cx: &mut Context<Self>) -> Div {
        let bot = self.chat_name(login.bot);
        let face = |id: i64, name: &str, side: f32, round: f32| {
            let photo = self.chat(id).and_then(|chat| chat.photo.as_ref());
            let photo = photo.or_else(|| self.files.get(&self.people.get(&id)?.photo));
            rounded_avatar(id, name, photo, side, side * round)
        };
        // SwitchableUserpicButton: whose account it is
        let me = self.people.get(&self.me).map(|me| me.name.clone()).unwrap_or_default();
        let account = div().absolute().right(px(18.)).top(px(12.)).child(face(self.me, &me, 22., 0.5));
        let (before, after) = t("lng_url_auth_login_title").split_once("{domain}").unwrap_or_default();
        let site = format!("https://{}", login.domain);
        let domain = div()
            .id("login-domain")
            .cursor_pointer()
            .text_color(c("windowActiveTextFg"))
            .hover(|el| el.underline())
            .child(login.domain.clone())
            .on_click(cx.listener(move |this, _, _, cx| this.open_address(&site, cx)));
        let title = div()
            .flex()
            .flex_wrap()
            .justify_center()
            .text_size(px(16.))
            .line_height(px(22.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("boxTitleFg"))
            .child(before.to_string())
            .child(domain)
            .child(after.to_string());
        let about = div().mt(px(8.)).mb(px(16.)).text_center().text_size(px(12.)).line_height(px(22.));
        let about = about.text_color(c("membersAboutLimitFg")).child(emoji::rich(t("lng_url_auth_site_access")));
        // AddAuthInfoRow
        let rows = [("lng_url_auth_device_label", "menu_devices"), ("lng_url_auth_ip_label", "menu_ip_address")];
        let rows = rows.into_iter().zip(&login.from).filter(|(_, [top, under])| !top.is_empty() || !under.is_empty());
        let rows = rows.map(|((name, sign), [top, under])| {
            let line = || div().max_w_full().truncate();
            div()
                .mb(px(16.))
                .flex()
                .items_center()
                .child(div().flex_none().w(px(37.)).child(icon(sign, c("menuIconFg"), scale)))
                .child(div().flex_none().child(t(name)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .pl(px(8.))
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(line().line_height(px(22.)).child(top.clone()))
                        .child(line().text_size(px(13.)).text_color(c("windowSubTextFg")).child(under.clone())),
                )
        });
        // AddDividerText
        let told = |words: String| {
            let place = div().px(px(22.)).pt(px(8.)).pb(px(16.)).mb(px(8.)).bg(c("boxDividerBg"));
            place.text_size(px(13.)).text_color(c("windowSubTextFg")).child(emoji::text(&words))
        };
        let write = login.asks.then(|| {
            let turn = toggle("login-write", t("lng_url_auth_allow_messages_label"), login.write);
            let turn = turn.on_click(cx.listener(|this, _, _, cx| {
                if let Some(Dialog::Login(login)) = &mut this.dialog {
                    login.write = !login.write;
                }
                cx.notify();
            }));
            div().child(turn.mb(px(8.))).child(told(tf("lng_url_auth_allow_messages_about", &[("bot", &bot)])))
        });
        // StackedBoxActions
        let wide = |button: Stateful<Div>| button.w_full().rounded_full().justify_center();
        let enter = wide(button("box-ok", t("lng_url_auth_login_button"), "lightButtonFg"))
            .on_click(cx.listener(|this, _, window, cx| this.confirm(window, cx)));
        let refuse = wide(button("box-cancel", t("lng_suggest_action_decline"), "attentionButtonFg"))
            .on_click(cx.listener(|this, _, window, cx| this.refuse_box(window, cx)));
        div()
            .relative()
            .pt(px(24.))
            .pb(px(12.))
            .child(account)
            .child(div().flex().justify_center().mb(px(16.)).child(face(login.bot, &bot, 72., 0.3)))
            .child(div().px(px(24.)).child(title).child(about).children(rows))
            .child(told(t("lng_url_auth_login_attempt").into()))
            .children(write)
            .child(div().px(px(24.)).pt(px(8.)).child(enter).child(refuse.mt(px(8.))))
    }

    /// The main button of the box
    pub fn do_login(&mut self, mut login: Login, window: &mut Window, cx: &mut Context<Self>) {
        if login.since.elapsed() < GRACE {
            // Somebody who clicks on and on has not read it either.
            login.since = Instant::now();
            return self.ask(Dialog::Login(login), window, cx);
        }
        if login.enter && login.phone && !login.sure {
            (login.sure, login.since) = (true, Instant::now());
            return self.ask(Dialog::Login(login), window, cx);
        }
        let phone = login.sure;
        self.sign_in(login, phone, cx)
    }

    /// The button that closes a box. A no to the phone number is no refusal
    /// to sign in, while any other way out of that box is.
    pub fn refuse_box(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let login = match &self.dialog {
            Some(Dialog::Login(login)) if login.sure && login.since.elapsed() >= GRACE => Some(login.clone()),
            _ => None,
        };
        if !self.manage_escape(window, cx) {
            self.close_dialog(window, cx);
        }
        if let Some(login) = login {
            self.sign_in(login, false, cx);
        }
    }

    fn sign_in(&mut self, login: Login, phone: bool, cx: &mut Context<Self>) {
        let client = self.client().filter(|_| login.enter);
        let Some(client) = client else {
            // Nothing is opened from made-up chats.
            if self.td.is_none() {
                let words = if phone { "lng_url_auth_phone_toast_good" } else { "lng_url_auth_phone_toast_good_no_phone" };
                self.notify_user(tf(words, &[("domain", &login.domain)]), cx);
            } else if !is_oauth(&login.url) {
                self.open_address(&login.url, cx);
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let Login { chat, message, button, write, domain, link, .. } = login;
            let write = write && login.asks;
            let answer = match link {
                Some(link) => functions::get_external_link(link, write, phone, client).await,
                None => functions::get_login_url(chat, message, button, write, client).await,
            };
            let _ = this.update(cx, |this, cx| match answer {
                // Nothing is to be opened: the site knows already.
                Ok(HttpUrl::HttpUrl(found)) if found.url.is_empty() || is_oauth(&found.url) => {
                    let words = tf("lng_url_auth_phone_toast_good", &[("domain", &domain)]);
                    this.notify_user(words, cx)
                }
                Ok(HttpUrl::HttpUrl(found)) => this.open_address(&found.url, cx),
                Err(error) => {
                    this.notify_user(format!("Не удалось войти: {}", error.message), cx)
                }
            });
        })
        .detach();
    }

    /// What can be done with the picture of a contact.
    pub fn face_box(&self, user: i64, cx: &mut Context<Self>) -> Div {
        let line = |id: &'static str, label: &'static str| row(id, label, String::new());
        let pick = |id, label, suggest| {
            line(id, label).on_click(cx.listener(move |this, _, window, cx| {
                this.close_dialog(window, cx);
                this.suggesting = suggest;
                this.pick_picture(user, window, cx);
            }))
        };
        let note = "Ваше фото для контакта видите только вы. Предложенное фото человек \
                    получит сообщением и сам решит, ставить ли его.";
        div()
            .mx(px(-22.))
            .child(pick("face-own", "Поставить своё фото", false))
            .child(pick("face-offer", "Предложить фото", true))
            .child(line("face-reset", "Вернуть фото контакта").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_dialog(window, cx);
                    if let Some(client) = this.client() {
                        let request =
                            functions::set_user_personal_profile_photo(user, None, client);
                        this.attempt("Не удалось вернуть фото", cx, request);
                    }
                },
            )))
            .child(
                div().px(px(22.)).pt(px(8.)).text_color(c("windowSubTextFg")).child(note),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_links_sign_in() {
        for link in ["tg://oauth?token=a", "TG://OAuth?token=a", "tg:oauth?token=a", " tg://oauth"] {
            assert!(is_oauth(link), "{link}");
        }
        for link in ["tg://oauthx?token=a", "https://oauth", "tg://resolve?domain=oauth", "oauth", ""] {
            assert!(!is_oauth(link), "{link}");
        }
        for link in [
            "tg://oauth?token=a", "TG:OAuth/?token=a", "tg://passport?bot_id=1", "tg://resolve?domain=oauth&startapp=a",
            "tg://resolve?start=a&domain=TelegramPassport", "https://t.me/oauth?startapp=a", "t.me/oauth/a", "https://oauth.t.me/a",
        ] {
            assert!(is_outer(link), "{link}");
        }
        for link in ["tg://resolve?domain=oauthor", "https://example.com/oauth", "t.me/durov?start=oauth", "tg://join?invite=oauth"] {
            assert!(!is_outer(link), "{link}");
        }
    }

    #[test]
    fn every_quick_reaction_has_a_picture() {
        assert!(CHOICES.iter().all(|symbol| emoji::isolated(symbol).is_some()));
        assert_eq!(plain("❤️"), "❤");
    }
}
