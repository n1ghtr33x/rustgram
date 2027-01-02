//! In whose name the user writes to a group.

use crate::{
    groups::manage::mark,
    kit::{
        boxes::Dialog,
        emoji,
        lang::{t, tf},
        scroll::scrolled,
        theme::c,
    },
    telegram::{model::ChatKind, td::CHANNELS},
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, FontWeight, Stateful, div, prelude::*, px};
use tdlib_rs::{
    enums::{self, ChatMessageSenders, MessageSender},
    functions, types,
};

/// In whose name one can write to a group
#[derive(Clone, Default)]
pub struct Speakers {
    /// Zero until it is known
    now: i64,
    /// With whether it needs Premium
    all: Vec<(i64, bool)>,
}

pub fn id_of(sender: &MessageSender) -> i64 {
    match sender {
        MessageSender::User(user) => user.user_id,
        MessageSender::Chat(chat) => chat.chat_id,
    }
}

pub fn sender(id: i64) -> MessageSender {
    if id > 0 {
        MessageSender::User(types::MessageSenderUser { user_id: id })
    } else {
        MessageSender::Chat(types::MessageSenderChat { chat_id: id })
    }
}

impl Rustgram {
    pub fn want_speakers(&mut self, chat: i64, cx: &mut Context<Self>) {
        let group = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Group);
        if !group {
            return;
        }
        let me = self.me;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if chat == 12 {
                // Those who ask to be let in are in the bar above it.
                self.make_up_known(chat);
                let all = vec![(me, false), (101, false)];
                self.speakers.entry(chat).or_insert(Speakers { now: me, all });
            }
            return;
        };
        if chat >= CHANNELS {
            return;
        }
        cx.spawn(async move |this, cx| {
            let found = functions::get_chat_available_message_senders(chat, client).await;
            let Ok(ChatMessageSenders::ChatMessageSenders(found)) = found else { return };
            let now = match functions::get_chat(chat, client).await {
                Ok(enums::Chat::Chat(raw)) => {
                    raw.message_sender_id.as_ref().map_or(0, id_of)
                }
                Err(_) => 0,
            };
            let all = found.senders.iter().map(|one| (id_of(&one.sender), one.needs_premium));
            let speakers = Speakers { now, all: all.collect() };
            let _ = this.update(cx, |this, cx| {
                this.speakers.insert(chat, speakers);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn put_speaker(&mut self, chat: i64, now: Option<MessageSender>, cx: &mut Context<Self>) {
        if let Some(speakers) = self.speakers.get_mut(&chat) {
            speakers.now = now.as_ref().map_or(0, id_of);
            cx.notify();
        }
    }

    /// A name as others see it: the user is not «Избранное» here.
    pub fn name_seen(&self, id: i64) -> String {
        match self.people.get(&id) {
            Some(person) if !person.name.is_empty() => person.name.clone(),
            _ => self.chat_name(id),
        }
    }

    pub fn speaker_face(&self, id: i64, size: f32) -> Div {
        let photo = self.people.get(&id).and_then(|person| self.files.get(&person.photo));
        let photo = photo.or(self.chat(id).and_then(|chat| chat.photo.as_ref()));
        avatar(id, &self.name_seen(id), photo, size)
    }

    /// The face beside the message field, if there is a choice
    pub fn speaker_button(&self, chat: i64, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let speakers = self.speakers.get(&chat).filter(|speakers| speakers.all.len() > 1)?;
        let now = if speakers.now == 0 { self.me } else { speakers.now };
        let button = div()
            .id("speaker")
            .flex_none()
            .h(px(46.))
            .pl(px(10.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(self.speaker_face(now, 28.))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.ask(Dialog::Speaker { chat }, window, cx)
            }));
        Some(button)
    }

    pub fn speaker_box(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let Some(speakers) = self.speakers.get(&chat) else { return div() };
        let now = if speakers.now == 0 { self.me } else { speakers.now };
        let rows: Vec<_> = speakers
            .all
            .iter()
            .map(|&(id, premium)| {
                let about = match (id == self.me, premium) {
                    (true, _) => t("lng_group_call_join_as_personal"),
                    (_, true) => t("own_telegram_premium_is_needed"),
                    _ if id == chat => t("lng_send_as_anonymous_admin"),
                    _ => t("lng_channel_status"),
                };
                div()
                    .id(("speaker", id as u64))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(self.speaker_face(id, 36.).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&self.name_seen(id))),
                            )
                            .child(div().text_color(c("windowSubTextFg")).child(about)),
                    )
                    .when(id == now, |el| el.child(mark()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if premium {
                            let link = t("lng_send_as_premium_required_link");
                            return this.premium_needed("", tf("lng_send_as_premium_required", &[("link", link)]), cx);
                        }
                        this.close_dialog(window, cx);
                        this.set_speaker(chat, id, cx);
                    }))
            })
            .collect();
        div().child(
            scrolled("speakers-scroll", div().id("speakers").mx(px(-24.)).max_h(px(380.)).overflow_y_scroll().children(rows), |bar| bar.solid().edges()),
        )
    }

    fn set_speaker(&mut self, chat: i64, id: i64, cx: &mut Context<Self>) {
        let Some(speakers) = self.speakers.get_mut(&chat) else { return };
        let old = std::mem::replace(&mut speakers.now, id);
        cx.notify();
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_chat_message_sender(chat, sender(id), client).await {
                eprintln!("TDLib: {} {}", error.code, error.message);
                let _ = this.update(cx, |this, cx| {
                    if let Some(speakers) = this.speakers.get_mut(&chat) {
                        speakers.now = old;
                    }
                    this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                });
            }
        })
        .detach();
    }
}
