//! Pinned messages: the bar above the chat, pinning and unpinning.

use crate::{
    kit::emoji,
    kit::icons::icon,
    telegram::model::{ChatKind, Mark, Message},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, div, prelude::*, px};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{FoundChatMessages, SearchMessagesFilter},
    functions,
};

pub const HEIGHT: f32 = 49.; // historyReplyHeight

#[derive(Default)]
pub struct Pins {
    chat: i64,
    /// Identifiers and texts, newest first
    items: Vec<(i64, String)>,
    /// Custom emoji in these texts
    custom: HashMap<i64, Vec<Mark>>,
    /// The one that a click opens
    at: usize,
    /// The newest pinned message of the chats whose bar was closed
    closed: HashMap<i64, i64>,
}

impl Pins {
    fn set(&mut self, chat: i64, items: Vec<(i64, String)>) {
        if self.chat != chat || self.items.first().map(|i| i.0) != items.first().map(|i| i.0) {
            self.at = 0;
        }
        self.at = self.at.min(items.len().saturating_sub(1));
        (self.chat, self.items) = (chat, items);
    }

    fn shown(&self, chat: i64) -> Option<&(i64, String)> {
        let newest = self.items.first().filter(|_| self.chat == chat)?;
        (self.closed.get(&chat) != Some(&newest.0)).then(|| &self.items[self.at])
    }

    /// The message to go to; the next click goes to an older one.
    fn step(&mut self) -> Option<i64> {
        let id = self.items.get(self.at)?.0;
        self.at = (self.at + 1) % self.items.len();
        Some(id)
    }
}

impl Rustgram {
    /// Finds out what is pinned in the open chat.
    pub fn load_pins(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        if self.pins.chat != id {
            self.pins.set(id, Vec::new());
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let pinned: Vec<Message> = self.chat(id).map_or(Vec::new(), |chat| {
                chat.messages.iter().rev().filter(|m| m.pinned).cloned().collect()
            });
            self.pins.custom = pinned.iter().map(|m| (m.id, m.marks())).collect();
            self.pins.set(id, pinned.iter().map(|m| (m.id, m.covered())).collect());
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::search_chat_messages(
                id,
                None,
                String::new(),
                None,
                0,
                0,
                50,
                Some(SearchMessagesFilter::Pinned),
                client,
            )
            .await;
            let Ok(FoundChatMessages::FoundChatMessages(found)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                if this.selected != Some(id) {
                    return;
                }
                let messages: Vec<Message> = found
                    .messages
                    .iter()
                    .map(|m| crate::telegram::td::convert(m, &this.chats, &this.people))
                    .collect();
                this.pins.custom = messages.iter().map(|m| (m.id, m.marks())).collect();
                let all: Vec<Mark> = messages.iter().flat_map(Message::marks).collect();
                this.want_marks(&all, cx);
                this.pins.set(id, messages.iter().map(|m| (m.id, m.covered())).collect());
                cx.notify();
            });
        })
        .detach();
    }

    /// `more` tells the members of a group, or pins for the other person too.
    pub fn pin(&mut self, chat: i64, message: i64, more: bool, cx: &mut Context<Self>) {
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let private = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Private);
            let own = private && !more && chat != self.me;
            let silent = private || !more;
            let request = functions::pin_chat_message(chat, message, silent, own, client);
            self.attempt("Не удалось закрепить", cx, request);
            return;
        }
        self.mark_pinned(chat, message, true, cx);
    }

    pub fn unpin(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::unpin_chat_message(chat, message, client);
            self.attempt("Не удалось открепить", cx, request);
            return;
        }
        self.mark_pinned(chat, message, false, cx);
    }

    /// A message was pinned or unpinned by anybody.
    pub fn mark_pinned(&mut self, chat: i64, id: i64, pinned: bool, cx: &mut Context<Self>) {
        if let Some(message) = self.message_mut(chat, id) {
            message.pinned = pinned;
        }
        if self.selected == Some(chat) {
            self.refresh();
            self.load_pins(cx);
            cx.notify();
        }
    }

    /// How many pinned messages the open chat is known to have.
    pub fn pin_count(&self, chat: i64) -> usize {
        if self.pins.chat == chat { self.pins.items.len() } else { 0 }
    }

    pub fn has_pins(&self) -> bool {
        let chat = self.selected.filter(|_| self.thread.is_none());
        chat.is_some_and(|chat| self.pins.shown(chat).is_some())
    }

    pub fn pinned_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.selected.filter(|_| self.thread.is_none())?;
        let (id, text) = self.pins.shown(chat)?;
        let own = self.own_marks(self.pins.custom.get(id).map_or(&[], Vec::as_slice));
        let label = match (self.pins.items.len(), self.pins.at) {
            (1, _) | (_, 0) => "Закреплённое сообщение".to_string(),
            (count, at) => format!("Закреплённое сообщение #{}", count - at),
        };
        let line = || div().h(px(18.)).truncate();
        Some(
            div()
                .flex_none()
                .h(px(HEIGHT))
                .flex()
                .bg(c("topBarBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(
                    div()
                        .id("pinned")
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .pl(px(17.))
                        .flex()
                        .items_center()
                        .gap(px(10.)) // msgReplyBarSkip
                        .cursor_pointer()
                        .child(
                            // msgReplyBarSize
                            div()
                                .flex_none()
                                .w(px(2.))
                                .h(px(36.))
                                .rounded(px(1.))
                                .bg(c("windowActiveTextFg")),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    line()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_color(c("windowActiveTextFg"))
                                        .child(label),
                                )
                                .child(
                                    line()
                                        .text_color(c("historyComposeAreaFg"))
                                        .child(emoji::text_with(text, own)),
                                ),
                        )
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(id) = this.pins.step() {
                                this.jump_to(id, cx);
                                cx.notify();
                            }
                        })),
                )
                .child(
                    div()
                        .id("close-pinned")
                        .flex_none()
                        .w(px(49.)) // historyReplyCancel
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icon("box_button_close", c("historyReplyCancelFg"), scale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some((newest, _)) = this.pins.items.first() {
                                this.pins.closed.insert(chat, *newest);
                            }
                            cx.notify();
                        })),
                ),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_go_through_the_pinned() {
        let mut pins = Pins::default();
        assert_eq!(pins.step(), None);
        let items: Vec<_> = [30, 20, 10].map(|id| (id, id.to_string())).to_vec();
        pins.set(1, items.clone());
        assert_eq!([pins.step(), pins.step()], [Some(30), Some(20)]);
        assert_eq!(pins.shown(1).unwrap().0, 10);
        assert!(pins.shown(2).is_none());
        // The oldest one was unpinned.
        pins.set(1, items[..2].to_vec());
        assert_eq!(pins.step(), Some(20));
        assert_eq!(pins.step(), Some(30));
        // A closed bar comes back with a newly pinned message.
        pins.closed.insert(1, 30);
        assert!(pins.shown(1).is_none());
        pins.set(1, vec![(40, String::new())]);
        assert_eq!(pins.shown(1).unwrap().0, 40);
    }
}
