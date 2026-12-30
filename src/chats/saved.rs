//! The parts of «Избранное»: the user's own notes, and what was forwarded
//! from every chat.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    telegram::model::{self, ALL, Chat, ChatKind, Message, Origin},
    kit::theme::c,
    ui::{Rustgram, Thread, avatar},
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
        Some(part.map_or_else(|| "Избранное".into(), |part| self.part_name(part.source)))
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
            for _ in 0..5 {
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
            self.attempt("Не удалось изменить закрепление", cx, request);
        } else {
            part.pinned = pin;
            part.order += if pin { 1 << 40 } else { -(1 << 40) };
            self.saved.sort_by_key(|part| std::cmp::Reverse(part.order));
        }
        cx.notify();
    }

    pub fn saved_box(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let dim = c("windowSubTextFg");
        if self.saved.is_empty() {
            let none = self.saved_loaded || self.td.is_none();
            let note = if none { "В «Избранном» пока ничего нет" } else { "Загрузка..." };
            return div().text_color(dim).child(note);
        }
        let mut rows = Vec::new();
        for (at, part) in self.saved.iter().enumerate() {
            let id = part.id;
            let name = self.part_name(part.source);
            let peer = match part.source {
                Source::Chat(id) => id,
                Source::Notes | Source::Hidden => self.me,
            };
            let photo = self.chat(peer).and_then(|chat| chat.photo.as_ref()).or_else(|| {
                self.people.get(&peer).and_then(|person| self.files.get(&person.photo))
            });
            let photo = photo.filter(|_| matches!(part.source, Source::Chat(_)));
            let last = part.last.as_ref().map(Message::preview).unwrap_or_default();
            let color = c(if part.pinned { "windowActiveTextFg" } else { "windowSubTextFg" });
            let pin = div()
                .id(("saved-pin", at))
                .flex_none()
                .p(px(4.))
                .rounded(px(4.))
                .hover(|s| s.bg(c("windowBgRipple")))
                .child(icon("dialogs_dialogs_pinned", color, scale))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.pin_saved(id, cx);
                }));
            rows.push(
                div()
                    .id(("saved", at))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(avatar(peer, &name, photo, 42.).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&name)),
                            )
                            .child(div().truncate().text_color(dim).child(emoji::text(&last))),
                    )
                    .child(pin)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_boxes(window, cx);
                        this.open_saved(id, window, cx);
                    })),
            );
        }
        div().child(
            div()
                .id("saved-parts")
                .mx(px(-24.))
                .max_h(px(380.))
                .overflow_y_scroll()
                .children(rows),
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
                sender: "Вы".into(),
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
    }
}
