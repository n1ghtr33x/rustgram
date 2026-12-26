//! What Telegram warns about and offers: people who are not among the contacts,
//! sign-ins that nobody confirmed, and the sticker set behind a sticker.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    telegram::model::{ChatKind, StickerItem},
    messages::pinned::HEIGHT,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, SharedString, Stateful, Window, div, img, prelude::*, px};
use tdlib_rs::{
    enums::{ChatActionBar, Message, MessageContent, StickerSet},
    functions, types,
};

/// What is offered above a chat
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer {
    /// To add the person, and with `block` to block them
    Person { block: bool },
    /// Somebody unknown has brought the user into this group.
    Group,
}

impl Offer {
    pub fn new(bar: &ChatActionBar, kind: ChatKind) -> Option<Self> {
        match bar {
            ChatActionBar::ReportAddBlock(_) => Some(Self::Person { block: true }),
            ChatActionBar::AddContact => Some(Self::Person { block: false }),
            ChatActionBar::ReportSpam(_) if kind == ChatKind::Private => {
                Some(Self::Person { block: true })
            }
            ChatActionBar::ReportSpam(_) => Some(Self::Group),
            _ => None,
        }
    }
}

/// A sign-in that Telegram asks about
#[derive(Clone, Debug)]
pub struct Entrance {
    pub id: i64,
    pub place: String,
}

impl Entrance {
    pub fn new(session: types::UnconfirmedSession) -> Self {
        let parts = [session.device_model, session.location];
        let known: Vec<String> = parts.into_iter().filter(|part| !part.is_empty()).collect();
        Self { id: session.id, place: known.join(", ") }
    }
}

/// A sticker set in its box
#[derive(Clone, Debug)]
pub struct Set {
    pub id: i64,
    pub title: String,
    pub installed: bool,
    pub items: Vec<StickerItem>,
    /// Made by the user, who may take stickers out
    pub owned: bool,
}

/// The number of people that are there now, for the line under the title
pub fn with_online(status: &str, online: i32) -> String {
    match online {
        // The user alone is not worth a word.
        ..=1 => status.to_string(),
        online => format!("{status}, {online} в сети"),
    }
}

fn button(id: &'static str, label: &'static str, color: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(color))
        .hover(|s| s.bg(c("windowBgOver")))
        .child(div().truncate().child(label))
}

impl Rustgram {
    // People the user does not know

    pub fn stranger_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.selected.filter(|_| self.thread.is_none())?;
        let chat = self.chat(id)?;
        let (offer, user) = (chat.offer?, chat.peer);
        let bar = div()
            .flex_none()
            .h(px(HEIGHT))
            .flex()
            .bg(c("topBarBg"))
            .border_b_1()
            .border_color(c("shadowFg"));
        let bar = match offer {
            Offer::Person { block } => bar
                .child(button("stranger-add", "Добавить в контакты", "windowActiveTextFg").on_click(
                    cx.listener(move |this, _, window, cx| this.ask_contact(user, window, cx)),
                ))
                .when(block, |el| {
                    el.child(
                        button("stranger-block", "Заблокировать", "attentionButtonFg").on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.ask(Dialog::Block { user }, window, cx)
                            }),
                        ),
                    )
                }),
            Offer::Group => bar.child(
                button("stranger-leave", "Вас добавил незнакомый человек. Выйти?", "attentionButtonFg")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask(Dialog::Leave { chat: id }, window, cx)
                    })),
            ),
        };
        Some(
            bar.child(
                div()
                    .id("stranger-close")
                    .flex_none()
                    .w(px(49.))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon("box_button_close", c("historyReplyCancelFg"), scale))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(chat) = this.chat_mut(id) {
                            chat.offer = None;
                        }
                        if let Some(client) = this.td.as_ref().map(|td| td.client) {
                            let request = functions::remove_chat_action_bar(id, client);
                            this.attempt("Не удалось скрыть", cx, request);
                        }
                        cx.notify();
                    })),
            ),
        )
    }

    // Sign-ins

    /// Whose birthday it is, above the list of chats
    pub fn birthday_plate(
        &self,
        narrow: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let first = *self.birthdays.first().filter(|_| !narrow)?;
        let names: Vec<String> = self.birthdays.iter().map(|user| self.chat_name(*user)).collect();
        let who = match names.as_slice() {
            [one] => one.clone(),
            [one, other] => format!("{one} и {other}"),
            [one, rest @ ..] => format!("{one} и ещё {}", rest.len()),
            [] => return None,
        };
        let line = || div().truncate();
        Some(
            div()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(10.))
                .pl(px(16.))
                .pr(px(8.))
                .py(px(8.))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .id("birthday")
                        .flex_1()
                        .min_w_0()
                        .cursor_pointer()
                        .child(
                            line()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("dialogsNameFg"))
                                .child(crate::kit::emoji::text("Сегодня день рождения 🎂")),
                        )
                        .child(
                            line()
                                .text_color(c("windowSubTextFg"))
                                .child(crate::kit::emoji::text(&who)),
                        )
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.write_to(first, window, cx)
                        })),
                )
                .child(
                    div()
                        .id("birthday-close")
                        .flex_none()
                        .size(px(32.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .hover(|s| s.bg(c("dialogsBgOver")))
                        .child(crate::kit::icons::icon("box_button_close", c("dialogsMenuIconFg"), scale))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.birthdays.clear();
                            cx.notify();
                        })),
                ),
        )
    }

    pub fn entrance_plate(&self, narrow: bool, cx: &mut Context<Self>) -> Option<Div> {
        let entrance = self.entrance.as_ref().filter(|_| !narrow)?;
        let id = entrance.id;
        let choice = |key: &'static str, label: &'static str, color: &str, mine: bool| {
            button(key, label, color).h(px(30.)).rounded(px(6.)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.entrance = None;
                    match this.td.as_ref().map(|td| td.client) {
                        Some(client) if mine => {
                            let request = functions::confirm_session(id, client);
                            this.attempt("Не удалось подтвердить вход", cx, request);
                        }
                        Some(_) => this.end_session(Some(id), cx),
                        None if mine => {}
                        None => this.notify_user("Сеанс завершён".into(), cx),
                    }
                    cx.notify();
                },
            ))
        };
        Some(
            div()
                .flex_none()
                .px(px(16.))
                .py(px(8.))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("dialogsNameFg"))
                        .child("Новый вход в аккаунт. Это вы?"),
                )
                .child(
                    div()
                        .line_clamp(2)
                        .text_color(c("windowSubTextFg"))
                        .child(entrance.place.clone()),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .flex()
                        .gap(px(8.))
                        .child(choice("entrance-yes", "Да, это я", "windowActiveTextFg", true))
                        .child(choice("entrance-no", "Нет, не я", "attentionButtonFg", false)),
                ),
        )
    }

    // Sticker sets

    /// Shows the set that the sticker of a message belongs to.
    pub fn show_set(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let items = crate::telegram::model::demo_stickers();
            let set = Set { id: 1, title: "Котики".into(), installed: false, items, owned: false };
            self.ask(Dialog::Stickers(set), window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = async {
                let Message::Message(message) =
                    functions::get_message(chat, message, client).await?;
                let set = match message.content {
                    MessageContent::MessageSticker(m) => m.sticker.set_id,
                    _ => 0,
                };
                if set == 0 {
                    return Ok(None);
                }
                let StickerSet::StickerSet(set) = functions::get_sticker_set(set, client).await?;
                Ok::<_, types::Error>(Some(set))
            };
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(Some(set)) => this.present_set(set, window, cx),
                Ok(None) => this.notify_user("Этот стикер не входит в набор".into(), cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user("Не удалось открыть набор".into(), cx);
                }
            });
        })
        .detach();
    }

    /// Adds the set to the user's own ones, or removes it.
    pub fn keep_set(&mut self, set: Set, cx: &mut Context<Self>) {
        let keep = !set.installed;
        let text = if keep { "Набор добавлен" } else { "Набор удалён" };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user(text.into(), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = functions::change_sticker_set(set.id, keep, false, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => {
                    this.notify_user(text.into(), cx);
                    this.reload_stickers(cx);
                    this.refresh_sets(cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
                }
            });
        })
        .detach();
    }

    pub fn set_box(&self, set: &Set, cx: &mut Context<Self>) -> (Div, &'static str, &'static str) {
        const SIDE: f32 = 68.;
        let write = self.can_write();
        let cells = set.items.iter().enumerate().map(|(i, item)| {
            let scale = (SIDE - 8.) / item.width.max(item.height).max(1.);
            let picture = self.files.get(&item.thumbnail).map(|path| {
                img(path.clone()).w(px(item.width * scale)).h(px(item.height * scale))
            });
            let (sticker, file, owned) = (item.clone(), item.file, set.owned);
            div()
                .id(("set-sticker", i))
                .flex_none()
                .size(px(SIDE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .map(|el| match picture {
                    Some(picture) => el.child(picture),
                    // Until the picture is there
                    None => el.text_size(px(26.)).child(emoji::text(&item.emoji)),
                })
                .when(owned, |el| {
                    el.on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, _, window, cx| {
                            this.ask_drop_sticker(file, window, cx)
                        }),
                    )
                })
                .when(write, |el| {
                    el.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.close_dialog(window, cx);
                            this.send_sticker(&sticker, cx);
                        },
                    ))
                })
        });
        let note = match (set.owned, write) {
            (true, _) => "Правая кнопка убирает стикер из набора.",
            (_, true) => "Нажмите на стикер, чтобы отправить его.",
            _ => "",
        };
        let body = div()
            .child(
                div()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(emoji::text(&set.title)),
            )
            .when(!note.is_empty(), |el| {
                el.child(div().text_color(c("windowSubTextFg")).child(SharedString::from(note)))
            })
            .child(
                div()
                    .id("set-stickers")
                    .mt(px(8.))
                    .max_h(px(340.))
                    .overflow_y_scroll()
                    .flex()
                    .flex_wrap()
                    .children(cells),
            );
        match set.installed {
            true => (body, "Удалить набор", "attentionButtonFg"),
            false => (body, "Добавить набор", "lightButtonFg"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strangers_can_be_blocked_and_groups_left() {
        let spam = ChatActionBar::ReportSpam(Default::default());
        assert_eq!(Offer::new(&spam, ChatKind::Group), Some(Offer::Group));
        assert_eq!(Offer::new(&spam, ChatKind::Private), Some(Offer::Person { block: true }));
        let add = Offer::new(&ChatActionBar::AddContact, ChatKind::Private);
        assert_eq!(add, Some(Offer::Person { block: false }));
        assert_eq!(Offer::new(&ChatActionBar::InviteMembers, ChatKind::Group), None);
    }

    #[test]
    fn people_online_are_counted() {
        assert_eq!(with_online("14 участников", 1), "14 участников");
        assert_eq!(with_online("14 участников", 5), "14 участников, 5 в сети");
    }

    #[test]
    fn entrances_say_what_is_known() {
        let session = types::UnconfirmedSession {
            device_model: "Pixel 9".into(),
            ..Default::default()
        };
        assert_eq!(Entrance::new(session).place, "Pixel 9");
    }
}
