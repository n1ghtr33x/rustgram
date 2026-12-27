//! What others see about the user: the colour of the name and the channel in
//! the profile. Also small things that Telegram Desktop keeps nearby.

use crate::{
    kit::boxes::Dialog,
    kit::theme::{self, c},
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{Chats, MessageLink},
    functions, types,
};

impl Rustgram {
    // The colour of the name

    pub fn ask_color(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Dialog::Color, window, cx);
    }

    fn put_color(&mut self, color: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        let Some(client) = self.client() else {
            theme::paint(self.me, color as i32);
            return cx.notify();
        };
        // The new colour comes back with an update.
        let request = functions::set_accent_color(color as i32, self.own_pattern, client);
        self.attempt("Не удалось изменить цвет", cx, request);
    }

    pub fn color_box(&self, cx: &mut Context<Self>) -> Div {
        let now = theme::accent(self.me);
        let circles = (0..theme::ACCENTS).map(|color| {
            div()
                .id(("color", color))
                .size(px(34.))
                .rounded_full()
                .p(px(3.))
                .border_2()
                .border_color(if now == color { theme::accent_name(color) } else { c("boxBg") })
                .cursor_pointer()
                .child(div().size_full().rounded_full().bg(theme::accent_name(color)))
                .on_click(cx.listener(move |this, _, window, cx| this.put_color(color, window, cx)))
        });
        div()
            .child("Им написано ваше имя в группах, а ещё он виден на аватарке без фото.")
            .child(div().mt(px(16.)).flex().justify_between().children(circles))
            .children(self.tints_part(cx))
    }

    // The channel in the profile

    pub fn ask_own_channel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let ids = self.chats.iter().filter(|chat| {
                chat.kind == crate::telegram::model::ChatKind::Channel && chat.power.owner
            });
            let ids = ids.map(|chat| chat.id).collect();
            return self.ask(Dialog::OwnChannel(Some(ids)), window, cx);
        };
        self.ask(Dialog::OwnChannel(None), window, cx);
        cx.spawn(async move |this, cx| {
            let found = functions::get_suitable_personal_chats(client).await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(Chats::Chats(found)) => {
                        if let Some(Dialog::OwnChannel(list)) = &mut this.dialog {
                            *list = Some(found.chat_ids);
                        }
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user("Не удалось загрузить каналы".into(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn put_own_channel(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        let mut old = None;
        self.change_settings(|settings| old = settings.channel.replace(id), cx);
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_personal_chat(id, client).await {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|settings| settings.channel = old, cx);
                    this.notify_user(format!("Не удалось изменить: {}", error.message), cx);
                });
            }
        })
        .detach();
    }

    pub fn own_channel_box(&self, ids: Option<&[i64]>, cx: &mut Context<Self>) -> Div {
        let dim = c("windowSubTextFg");
        let Some(ids) = ids else { return div().text_color(dim).child("Загружаем...") };
        let now = self.settings.as_ref().and_then(|settings| settings.channel).unwrap_or(0);
        let line = |id: i64, name: String, cx: &mut Context<Self>| {
            div()
                .id(("own-channel", id.unsigned_abs()))
                .mx(px(-24.))
                .px(px(24.))
                .py(px(9.))
                .truncate()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .when(id == now, |el| el.text_color(c("windowActiveTextFg")))
                .child(crate::kit::emoji::text(&name))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.put_own_channel(id, window, cx)
                }))
        };
        let mut rows = vec![line(0, "Не показывать".into(), cx)];
        rows.extend(ids.iter().map(|id| line(*id, self.chat_name(*id), cx)));
        div()
            .when(ids.is_empty(), |el| {
                el.child(div().mb(px(10.)).text_color(dim).child(
                    "У вас нет открытых каналов. Подойдёт только свой канал с именем пользователя.",
                ))
            })
            .child(crate::kit::scroll::scrolled("own-channels-scroll", div().id("own-channels").max_h(px(320.)).overflow_y_scroll().children(rows), |bar| bar.solid().edges()))
    }

    // Where the user is signed in

    /// Whether another device rings, or takes secret chats.
    pub fn allow_session(&mut self, id: i64, calls: bool, on: bool, cx: &mut Context<Self>) {
        let change = move |this: &mut Self, on: bool, cx: &mut Context<Self>| {
            this.change_settings(
                |settings| {
                    let mut all = settings.sessions.iter_mut().flatten();
                    if let Some(session) = all.find(|session| session.id == id) {
                        match calls {
                            true => session.can_accept_calls = on,
                            false => session.can_accept_secret_chats = on,
                        }
                    }
                },
                cx,
            )
        };
        change(self, on, cx);
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let done = match calls {
                true => functions::toggle_session_can_accept_calls(id, on, client).await,
                false => functions::toggle_session_can_accept_secret_chats(id, on, client).await,
            };
            if let Err(error) = done {
                let _ = this.update(cx, |this, cx| {
                    change(this, !on, cx);
                    this.notify_user(format!("Не удалось изменить: {}", error.message), cx);
                });
            }
        })
        .detach();
    }

    // Topics

    pub fn copy_topic_link(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return self.notify_user("В примере у тем нет ссылок".into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_forum_topic_link(chat, id, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(MessageLink::MessageLink(found)) => {
                    this.copy_text(found.link, cx);
                    if !found.is_public {
                        let text = "Ссылка скопирована. Она откроется только у участников группы";
                        this.notify_user(text.into(), cx);
                    }
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user("Не удалось получить ссылку".into(), cx);
                }
            });
        })
        .detach();
    }
}

/// Gives a group or channel to somebody else. Telegram wants to be sure that it
/// is the owner: there must be a password, and it must not be new.
pub async fn give(
    chat: i64,
    user: i64,
    password: String,
    client: i32,
) -> Result<(), types::Error> {
    use tdlib_rs::enums::CanTransferOwnershipResult as May;
    let refuse = |message: String| Err(types::Error { code: 400, message });
    match functions::can_transfer_ownership(client).await? {
        May::Ok => functions::transfer_chat_ownership(chat, user, password, client).await,
        May::PasswordNeeded => refuse("PASSWORD_MISSING".into()),
        May::PasswordTooFresh(wait) => refuse(format!("PASSWORD_TOO_FRESH_{}", wait.retry_after)),
        May::SessionTooFresh(wait) => refuse(format!("SESSION_TOO_FRESH_{}", wait.retry_after)),
    }
}
