//! Private messages to channels. For a reader they are an ordinary chat; whoever
//! runs the channel has one conversation with every reader in the same chat.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::lang::t,
    kit::scroll::scrolled,
    messages::passing::Waiting,
    telegram::model::{self, ALL, Chat, ChatKind, Message},
    kit::theme::c,
    ui::{Rustgram, Thread, avatar},
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use std::collections::{HashMap, HashSet};
use tdlib_rs::{enums::MessageSender, functions, types};

pub const DEMO: i64 = 105;

/// A conversation of the channel with one reader
#[derive(Clone, Debug, Default)]
struct Talk {
    id: i64,
    who: i64,
    order: i64,
    unread: i32,
    last: Option<Message>,
}

/// What waits for the one who will be chosen: messages to pass on, and one of
/// another chat to answer
type Waits = (Option<Waiting>, Option<(i64, Message)>);

#[derive(Default)]
pub struct Letters {
    /// The chat for messages of every channel that has one
    of: HashMap<i64, i64>,
    /// Such chats, whoever runs the channel
    chats: HashSet<i64>,
    /// Those of the user's own channels
    ours: HashSet<i64>,
    talks: HashMap<i64, Vec<Talk>>,
    loaded: HashSet<i64>,
}

fn put(talks: &mut Vec<Talk>, talk: Talk) {
    talks.retain(|known| known.id != talk.id);
    if talk.order != 0 {
        talks.push(talk);
        talks.sort_by_key(|talk| std::cmp::Reverse(talk.order));
    }
}

impl Letters {
    pub fn note_group(&mut self, id: i64, letters: bool, ours: bool) {
        for (set, on) in [(&mut self.chats, letters), (&mut self.ours, letters && ours)] {
            if on {
                set.insert(id);
            } else {
                set.remove(&id);
            }
        }
    }

    pub fn note_channel(&mut self, channel: i64, chat: i64) {
        self.of.insert(channel, chat);
    }

    pub fn to(&self, channel: i64) -> Option<i64> {
        self.of.get(&channel).copied().filter(|chat| *chat != 0)
    }

    pub fn holds(&self, chat: i64) -> bool {
        self.chats.contains(&chat)
    }

    pub fn is_ours(&self, chat: i64) -> bool {
        self.ours.contains(&chat)
    }
}

impl Rustgram {
    pub fn on_talk(&mut self, topic: types::DirectMessagesChatTopic) {
        let last = topic.last_message.map(|m| crate::telegram::td::convert(&m, &self.chats, &self.people));
        let who = match topic.sender_id {
            MessageSender::User(user) => user.user_id,
            MessageSender::Chat(chat) => chat.chat_id,
        };
        let unread = topic.unread_count as i32;
        let talk = Talk { id: topic.id, who, order: topic.order, unread, last };
        put(self.letters.talks.entry(topic.chat_id).or_default(), talk);
    }

    fn talker_name(&self, who: i64) -> String {
        match self.people.get(&who) {
            Some(person) => person.name.clone(),
            None => self.chat_name(who),
        }
    }

    /// Who the open conversation of a channel is with.
    pub fn open_talk(&self) -> Option<String> {
        let thread = self.thread.as_ref().filter(|thread| thread.direct)?;
        let talk = self.letters.talks.get(&thread.chat)?.iter().find(|t| t.id == thread.root)?;
        Some(self.talker_name(talk.who))
    }

    /// Whether a reader has to be chosen before one can answer.
    pub fn talk_missing(&self) -> bool {
        self.thread.is_none() && self.selected.is_some_and(|chat| self.letters.is_ours(chat))
    }

    pub fn write_channel(&mut self, channel: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        if let Some(chat) = self.letters.to(channel) {
            self.section_forward();
            self.open_far(chat, window, cx);
        }
    }

    pub fn ask_talks(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Dialog::Talks { chat }, window, cx);
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            // They arrive as updates; an error means that all have come.
            for _ in 0..5 {
                if functions::load_direct_messages_chat_topics(chat, 100, client).await.is_err() {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.letters.loaded.insert(chat);
                cx.notify();
            });
        })
        .detach();
    }

    fn enter_talk(&mut self, chat: i64, id: i64, waits: Waits, window: &mut Window, cx: &mut Context<Self>) {
        let again = waits.clone();
        if self.record_first(window, cx, move |this, window, cx| this.enter_talk(chat, id, again.clone(), window, cx)) {
            return;
        }
        let demo = self.td.is_none();
        self.forums.open = None;
        let thread = Thread {
            chat,
            root: id,
            roots: Vec::new(),
            channel: chat,
            post: 0,
            count: 0,
            topic: None,
            saved: false,
            direct: true,
            start: if demo { 0 } else { i64::MAX },
            end: i64::MAX,
            complete: demo,
            loading: false,
        };
        self.enter_thread(thread, window, cx);
        self.load_thread(0, cx);
        if waits.0.is_some() || waits.1.is_some() {
            let put = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.passing.waiting.extend(waits.0.map(|passed| ((chat, id), passed)));
                if let Some(away) = waits.1 {
                    this.passing_answers((chat, id), away, window, cx);
                }
                cx.notify();
            };
            self.room_then(put, window, cx);
        }
        if demo && let Some(talks) = self.letters.talks.get_mut(&chat) {
            talks.iter_mut().filter(|talk| talk.id == id).for_each(|talk| talk.unread = 0);
        }
    }

    pub fn talks_box(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let dim = c("windowSubTextFg");
        let talks = self.letters.talks.get(&chat).map_or(&[][..], |talks| talks);
        if talks.is_empty() {
            let none = self.letters.loaded.contains(&chat) || self.td.is_none();
            let note = if none { t("own_nobody_has_written_to") } else { t("lng_contacts_loading") };
            return div().text_color(dim).child(note);
        }
        let row = |(at, talk): (usize, &Talk)| {
            let (id, who, unread) = (talk.id, talk.who, talk.unread);
            let name = self.talker_name(who);
            let photo = self.chat(who).and_then(|chat| chat.photo.as_ref()).or_else(|| {
                self.people.get(&who).and_then(|person| self.files.get(&person.photo))
            });
            let last = talk.last.as_ref().map(Message::preview).unwrap_or_default();
            let words = div()
                .flex_1()
                .min_w_0()
                .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&name)))
                .child(div().truncate().text_color(dim).child(emoji::text(&last)));
            div()
                .id(("talk", at))
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(24.))
                .py(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(avatar(who, &name, photo, 42.).flex_none())
                .child(words)
                .when(unread > 0, |el| {
                    el.child(
                        div()
                            .flex_none()
                            .px(px(6.))
                            .rounded(px(10.))
                            .bg(c("dialogsUnreadBg"))
                            .text_color(c("dialogsUnreadFg"))
                            .text_size(px(12.))
                            .child(unread.to_string()),
                    )
                })
                .on_click(cx.listener(move |this, _, window, cx| {
                    let passing = &mut this.passing;
                    let waits = (passing.waiting.remove(&(chat, 0)), passing.away.remove(&(chat, 0)));
                    this.close_boxes(window, cx);
                    this.enter_talk(chat, id, waits, window, cx);
                }))
        };
        let rows = talks.iter().enumerate().map(row);
        let list = div().id("talks").mx(px(-24.)).max_h(px(380.)).overflow_y_scroll().children(rows);
        div().child(scrolled("talks-scroll", list, |bar| bar.solid().edges()))
    }

    pub fn add_demo_letters(&mut self) {
        let mut chat = Chat::new(DEMO, ChatKind::Group, "Мой блог: сообщения");
        (chat.loaded, chat.complete, chat.start, chat.joined) = (true, true, 0, true);
        chat.status = "сообщения каналу".into();
        chat.place(ALL, 2, false);
        let said = [(21, "Кирилл", "Привет! Когда следующая запись?"), (33, "Лена Соколова", "Спасибо за блог 👍")];
        for (at, (who, name, text)) in said.into_iter().enumerate() {
            let at = at as i64;
            let message = Message {
                id: at + 1,
                sender_id: who,
                sender: name.into(),
                text: text.into(),
                date: model::now() - 90_000 + at * 600,
                thread: who,
                ..Message::default()
            };
            let talk = Talk { id: who, who, order: at + 1, unread: 1, last: Some(message.clone()) };
            put(self.letters.talks.entry(DEMO).or_default(), talk);
            chat.messages.push(message);
        }
        chat.last = chat.messages.last().cloned();
        self.chats.push(chat);
        self.letters.note_group(DEMO, true, true);
        self.letters.note_channel(104, DEMO);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn talks_keep_their_order() {
        let mut talks = Vec::new();
        for (id, order) in [(1, 5), (2, 9), (1, 12)] {
            put(&mut talks, Talk { id, order, ..Talk::default() });
        }
        assert_eq!(talks.iter().map(|talk| talk.id).collect::<Vec<_>>(), [1, 2]);
        put(&mut talks, Talk { id: 1, ..Talk::default() });
        assert_eq!(talks.len(), 1);
    }

    #[test]
    fn only_own_channels_have_talks() {
        let mut letters = Letters::default();
        letters.note_group(-5, true, false);
        assert!(letters.holds(-5) && !letters.is_ours(-5));
        letters.note_group(-5, false, true);
        assert!(!letters.holds(-5) && !letters.is_ours(-5));
        letters.note_channel(-7, 0);
        assert_eq!(letters.to(-7), None);
    }
}
