//! The reaction of a double click, signing in to sites with a bot's button and
//! one's own picture for a contact.

use crate::{
    kit::boxes::{Dialog, checkbox},
    kit::emoji,
    telegram::model::ReactionKind,
    messages::rich::Link,
    settings::window::row,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{HttpUrl, LoginUrlInfo},
    functions,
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

    pub fn login_box(&self, login: &Login, scale: f32, cx: &mut Context<Self>) -> Div {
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
        div()
            .child(format!("Открыть {} в браузере?", login.domain))
            .child(enter)
            .children(write)
            .when(login.enter, |el| {
                let note = "Сайт узнает ваше имя, имя пользователя и фото, но не номер телефона.";
                el.child(div().mt(px(12.)).text_color(c("windowSubTextFg")).child(note))
            })
    }

    pub fn do_login(&mut self, login: Login, cx: &mut Context<Self>) {
        let client = self.client().filter(|_| login.enter);
        let Some(client) = client else {
            // Nothing is opened from made-up chats.
            if self.td.is_some() {
                self.open_address(&login.url, cx);
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let Login { chat, message, button, write, .. } = login;
            let write = write && login.asks;
            let answer = functions::get_login_url(chat, message, button, write, client).await;
            let _ = this.update(cx, |this, cx| match answer {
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
    fn every_quick_reaction_has_a_picture() {
        assert!(CHOICES.iter().all(|symbol| emoji::isolated(symbol).is_some()));
        assert_eq!(plain("❤️"), "❤");
    }
}
