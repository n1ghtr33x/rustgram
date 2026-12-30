//! The parts of «Избранное»: the user's own notes, and what was forwarded
//! from every chat.

use crate::{
    chats::secret::Ask,
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    telegram::model::{self, ALL, Chat, ChatKind, Message, Origin},
    kit::theme::c,
    ui::{Rustgram, Sign, Thread, avatar, sign_avatar},
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{enums::SavedMessagesTopicType, functions, types};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Source {
    Notes,
    Hidden,
    Chat(i64),
}

pub struct Part {
    pub id: i64,
    source: Source,
    order: i64,
    pinned: bool,
    last: Option<Message>,
}

/// The pinned parts trade places, and Telegram's numbers stay the same. Gives
/// the pinned ones before, unless nothing has changed.
fn arrange(parts: &mut [Part], id: i64, target: i64, after: bool) -> Option<Vec<i64>> {
    let old: Vec<i64> = parts.iter().filter(|part| part.pinned).map(|part| part.id).collect();
    let new = crate::chats::order::moved(&old, id, target, after);
    (new != old).then(|| {
        put_in_order(parts, &new);
        old
    })
}

fn put_in_order(parts: &mut [Part], pinned: &[i64]) {
    let orders: Vec<i64> = parts.iter().filter(|part| part.pinned).map(|part| part.order).collect();
    for (id, order) in pinned.iter().zip(orders) {
        if let Some(part) = parts.iter_mut().find(|part| part.id == *id && part.pinned) {
            part.order = order;
        }
    }
    parts.sort_by_key(|part| std::cmp::Reverse(part.order));
}

/// Puts a part in its place; an order of zero takes it away.
fn place(parts: &mut Vec<Part>, part: Part) {
    parts.retain(|known| known.id != part.id);
    if part.order != 0 {
        parts.push(part);
        parts.sort_by_key(|part| std::cmp::Reverse(part.order));
    }
}

impl Rustgram {
    pub fn on_saved(&mut self, topic: types::SavedMessagesTopic) {
        let source = match topic.r#type {
            SavedMessagesTopicType::MyNotes => Source::Notes,
            SavedMessagesTopicType::AuthorHidden => Source::Hidden,
            SavedMessagesTopicType::SavedFromChat(from) => Source::Chat(from.chat_id),
        };
        let last = topic.last_message.map(|m| crate::telegram::td::convert(&m, &self.chats, &self.people));
        let (id, order, pinned) = (topic.id, topic.order, topic.is_pinned);
        place(&mut self.saved, Part { id, source, order, pinned, last });
    }

    fn part_name(&self, source: Source) -> String {
        match source {
            Source::Notes => t("lng_my_notes").into(),
            Source::Hidden => t("lng_hidden_author_messages").into(),
            Source::Chat(id) if id == self.me => t("lng_my_notes").into(),
            Source::Chat(id) => match self.people.get(&id) {
                Some(person) if self.chat(id).is_none() => person.name.clone(),
                _ => self.chat_name(id),
            },
        }
    }

    /// The name of the open part, if one is open.
    pub fn open_part(&self) -> Option<String> {
        let thread = self.thread.as_ref().filter(|thread| thread.saved)?;
        let part = self.saved.iter().find(|part| part.id == thread.root);
        Some(part.map_or_else(|| t("lng_saved_messages").into(), |part| self.part_name(part.source)))
    }

    /// Whether the open part only holds what was forwarded there.
    pub fn part_closed(&self) -> bool {
        self.thread.as_ref().is_some_and(|thread| {
            let notes = |part: &Part| part.id == thread.root && part.source == Source::Notes;
            thread.saved && thread.root != self.me && !self.saved.iter().any(notes)
        })
    }

    /// The chat that the open part was forwarded from.
    pub fn part_source(&self) -> Option<i64> {
        let thread = self.thread.as_ref().filter(|thread| thread.saved)?;
        match self.saved.iter().find(|part| part.id == thread.root)?.source {
            Source::Chat(id) if id != self.me => Some(id),
            _ => None,
        }
    }

    pub fn ask_saved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        self.ask(Dialog::Saved, window, cx);
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            // The parts arrive as updates; an error means that all have come.
            // ponytail: at most 5000 of them, and all at once
            for _ in 0..50 {
                if functions::load_saved_messages_topics(100, client).await.is_err() {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.saved_loaded = true;
                cx.notify();
            });
        })
        .detach();
    }

    fn open_saved(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.record_first(window, cx, move |this, window, cx| this.open_saved(id, window, cx)) {
            return;
        }
        let demo = self.td.is_none();
        self.forums.open = None;
        let thread = Thread {
            chat: self.me,
            root: id,
            roots: Vec::new(),
            channel: self.me,
            post: 0,
            count: 0,
            topic: None,
            saved: true, direct: false,
            start: if demo { 0 } else { i64::MAX },
            end: i64::MAX,
            complete: demo,
            loading: false,
        };
        self.enter_thread(thread, window, cx);
        self.load_thread(0, cx);
    }

    fn pin_saved(&mut self, id: i64, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(part) = self.saved.iter_mut().find(|part| part.id == id) else { return };
        let pin = !part.pinned;
        if let Some(client) = client {
            let request = functions::toggle_saved_messages_topic_is_pinned(id, pin, client);
            self.attempt(t("own_could_not_change_what"), cx, request);
        } else {
            part.pinned = pin;
            part.order += if pin { 1 << 40 } else { -(1 << 40) };
            self.saved.sort_by_key(|part| std::cmp::Reverse(part.order));
        }
        cx.notify();
    }

    /// reorderPinnedSavedSublists
    pub fn arrange_saved(&mut self, id: i64, target: i64, after: bool, cx: &mut Context<Self>) {
        let Some(old) = arrange(&mut self.saved, id, target, after) else { return };
        let Some(client) = self.client() else { return };
        let new = self.saved.iter().filter(|part| part.pinned).map(|part| part.id).collect();
        cx.spawn(async move |this, cx| {
            let done = functions::set_pinned_saved_messages_topics(new, client).await;
            let Err(error) = done else { return };
            let _ = this.update(cx, |this, cx| {
                put_in_order(&mut this.saved, &old);
                this.notify_user(format!("{}: {}", t("own_order_failed"), error.message), cx);
            });
        })
        .detach();
    }

    pub fn part_named(&self, id: i64) -> String {
        self.saved.iter().find(|part| part.id == id).map(|part| self.part_name(part.source)).unwrap_or_default()
    }

    /// Api::deleteSublistHistory
    pub fn drop_part(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        // The rest of the parts stay in sight.
        self.ask_saved(window, cx);
        if let Some(client) = self.client() {
            let request = functions::delete_saved_messages_topic_history(id, client);
            return self.attempt(t("own_part_failed"), cx, request);
        }
        self.saved.retain(|part| part.id != id);
        let me = self.me;
        if let Some(chat) = self.chat_mut(me) {
            chat.messages.retain(|message| message.thread != id);
            chat.last = chat.messages.last().cloned();
        }
        cx.notify();
    }

    pub fn saved_box(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let dim = c("windowSubTextFg");
        if self.saved.is_empty() {
            let none = self.saved_loaded || self.td.is_none();
            let note = if none { t("own_nothing_in_saved_messages") } else { t("lng_community_chat_loading") };
            return div().text_color(dim).child(note);
        }
        let mut rows = Vec::new();
        for (at, part) in self.saved.iter().enumerate() {
            let id = part.id;
            let name = self.part_name(part.source);
            let face = match part.source {
                Source::Hidden => sign_avatar(Sign::Hidden, 42., 21.),
                Source::Chat(peer) if peer != self.me => {
                    let photo = self.chat(peer).and_then(|chat| chat.photo.as_ref()).or_else(|| {
                        self.people.get(&peer).and_then(|person| self.files.get(&person.photo))
                    });
                    avatar(peer, &name, photo, 42.)
                }
                _ => sign_avatar(Sign::Notes, 42., 21.),
            };
            let last = part.last.as_ref().map(Message::preview).unwrap_or_default();
            let color = c(if part.pinned { "windowActiveTextFg" } else { "windowSubTextFg" });
            let button = |id: &'static str, name, color| {
                div()
                    .id((id, at))
                    .flex_none()
                    .p(px(4.))
                    .rounded(px(4.))
                    .hover(|s| s.bg(c("windowBgRipple")))
                    .child(icon(name, color, scale))
            };
            let drop = button("saved-drop", "menu_delete", c("menuIconFg")).invisible();
            let drop = drop.group_hover("saved-part", |s| s.visible()).on_click(cx.listener(move |this, _, window, cx| {
                cx.stop_propagation();
                this.ask(Dialog::Secret(Ask::Part(id)), window, cx);
            }));
            let pin = button("saved-pin", "dialogs_dialogs_pinned", color)
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.pin_saved(id, cx);
                }));
            let row = div()
                    .id(("saved", at))
                    .flex_none()
                    .group("saved-part")
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(face)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(emoji::text(&name)),
                                    )
                                    .children(part.last.as_ref().map(|last| {
                                        div().flex_none().text_color(dim).child(model::list_date(last.date))
                                    })),
                            )
                            .child(div().truncate().text_color(dim).child(emoji::text(&last))),
                    )
                    .child(drop)
                    .child(pin)
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        this.close_boxes(window, cx);
                        match event.modifiers().control {
                            true => this.room_ask(crate::app::rooms::Kind::Saved(id), window, cx),
                            false => this.open_saved(id, window, cx),
                        }
                    }));
            rows.push(if part.pinned { self.movable_topic(row, (self.me, id), name, 320., false, cx) } else { row });
        }
        div().child(
            crate::kit::scroll::scrolled(
                "saved-parts-scroll",
                div()
                    .id("saved-parts")
                    .mx(px(-24.))
                    .max_h(px(380.))
                    .overflow_y_scroll()
                    .on_drop(cx.listener(|this, drag: &crate::chats::tidy::DragTopic, _, cx| {
                        this.drop_topic_here(drag, cx)
                    }))
                    .children(rows),
                |bar| bar.solid().edges(),
            ),
        )
    }

    pub fn add_demo_saved(&mut self) {
        let mut chat = Chat::new(self.me, ChatKind::Private, "Избранное");
        chat.place(ALL, 1, false);
        (chat.loaded, chat.complete, chat.start) = (true, true, 0);
        let kinds = [(self.me, Source::Notes), (101, Source::Chat(101)), (3, Source::Chat(3))];
        let texts = [
            (self.me, "Купить лампочки"),
            (101, "Вышел новый стабильный выпуск"),
            (3, "Адрес: улица Садовая, 5"),
            (self.me, "Позвонить в сервис"),
        ];
        let tag = |emoji: &str| model::Reaction {
            kind: model::ReactionKind::Emoji(emoji.into()),
            count: 1,
            chosen: true,
        };
        for (at, (part, text)) in texts.into_iter().enumerate() {
            let from = self.chat(part).map(|chat| Origin { id: part, name: chat.title.clone() });
            chat.messages.push(Message {
                id: at as i64 + 1,
                out: true,
                sender_id: self.me,
                sender: t("lng_from_you").into(),
                text: text.into(),
                date: model::now() - 7200 + at as i64 * 600,
                origin: from,
                thread: part,
                reactions: match at {
                    0 | 3 => vec![tag("🏠")],
                    1 => vec![tag("🔥"), tag("🏠")],
                    _ => Vec::new(),
                },
                ..Message::default()
            });
        }
        chat.last = chat.messages.last().cloned();
        for (at, (id, source)) in kinds.into_iter().enumerate() {
            let last = chat.messages.iter().rev().find(|m| m.thread == id).cloned();
            place(&mut self.saved, Part { id, source, order: 9 - at as i64, pinned: false, last });
        }
        self.chats.push(chat);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_move_and_go_away() {
        let part =
            |id, order| Part { id, source: Source::Chat(id), order, pinned: false, last: None };
        let mut parts = Vec::new();
        for (id, order) in [(1, 5), (2, 9), (1, 12), (3, 7)] {
            place(&mut parts, part(id, order));
        }
        let ids = |parts: &[Part]| parts.iter().map(|part| part.id).collect::<Vec<_>>();
        assert_eq!(ids(&parts), [1, 2, 3]);
        place(&mut parts, part(2, 0));
        assert_eq!(ids(&parts), [1, 3]);
        // Only the pinned ones trade places.
        place(&mut parts, part(4, 20));
        parts[0].pinned = true;
        parts[1].pinned = true;
        assert_eq!(arrange(&mut parts, 4, 1, true), Some(vec![4, 1]));
        assert_eq!(ids(&parts), [1, 4, 3]);
        assert_eq!(arrange(&mut parts, 4, 1, true), None);
    }
}
