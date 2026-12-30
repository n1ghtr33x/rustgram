//! Secret chats: starting and ending them, their key and the timer of their
//! messages. TDLib does the encryption itself.

use crate::{
    kit::boxes::Dialog,
    kit::lang::{t, tf},
    telegram::model::{Chat, ChatKind},
    settings::window::row,
    kit::theme::c,
    ui::Rustgram,
};
use base64::{Engine as _, prelude::BASE64_STANDARD as BASE64};
use gpui::{Context, Div, Window, div, prelude::*, px, rgb};
use tdlib_rs::{enums, functions, types};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum State {
    /// The other person has not been online since it was started.
    #[default]
    Waiting,
    Ready,
    Closed,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Secret {
    pub id: i32,
    pub state: State,
    /// The hash of the key, coded in BASE64
    pub key: String,
}

impl Secret {
    pub fn read(raw: &types::SecretChat) -> Self {
        let state = match raw.state {
            enums::SecretChatState::Pending => State::Waiting,
            enums::SecretChatState::Ready => State::Ready,
            enums::SecretChatState::Closed => State::Closed,
        };
        Self { id: raw.id, state, key: raw.key_hash.clone() }
    }

    /// What stands under the name instead of when the person was online
    pub fn status(&self) -> Option<&'static str> {
        match self.state {
            State::Waiting => Some("ждём, пока собеседник появится в сети"),
            State::Ready => None,
            State::Closed => Some("секретный чат завершён"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ask {
    Start { user: i64 },
    End { chat: i64 },
    Timer { chat: i64 },
    Key { chat: i64 },
    /// It is about several chats, which are not secret ones. This is only
    /// their way to a box: `chats/choose.rs`.
    Several(crate::chats::choose::Several),
    /// The same for what is about the archive: `chats/archive.rs`
    Archive(crate::chats::archive::Page),
    /// About what was found lately: `chats/recent.rs`
    Forget(crate::chats::recent::Forget),
    /// And about the notifications of a chat: `chats/mute.rs`
    Mute(crate::chats::mute::Page),
    /// The name and the icon of a topic: `chats/topic_box.rs`
    Topic,
    /// Everything in a part of «Избранное» goes away: `chats/saved.rs`
    Part(i64),
    /// The chats of a shared folder: `chats/shared.rs`
    Shared(crate::chats::shared::Pick),
    /// Where the folders stand: `chats/folder_look.rs`
    FolderLook,
}

/// The timers that Telegram offers, in seconds
const TIMERS: [(i32, &str); 9] = [
    (0, "Выключен"),
    (5, "5 секунд"),
    (15, "15 секунд"),
    (30, "30 секунд"),
    (60, "1 минута"),
    (3600, "1 час"),
    (86400, "1 день"),
    (7 * 86400, "1 неделя"),
    (31 * 86400, "1 месяц"),
];

pub fn timer_name(seconds: i32) -> String {
    match TIMERS.iter().find(|(time, _)| *time == seconds) {
        Some((_, name)) => (*name).into(),
        None if seconds % 86400 == 0 => format!("{} дн.", seconds / 86400),
        None if seconds % 3600 == 0 => format!("{} ч", seconds / 3600),
        None => format!("{seconds} сек."),
    }
}

/// The picture of a key has 12 by 12 squares of four colours: two bits for each.
fn squares(hash: &[u8]) -> Option<Vec<u32>> {
    const COLORS: [u32; 4] = [0xFFFFFF, 0xD5E6F3, 0x2D5775, 0x2F99C9];
    let bits = hash.get(..36)?.iter().flat_map(|byte| (0..4).map(move |i| byte >> (2 * i) & 3));
    Some(bits.map(|bits| COLORS[bits as usize]).collect())
}

/// The same key as numbers, in four lines
fn digits(hash: &[u8]) -> Vec<String> {
    let pairs: Vec<String> = hash.iter().take(32).map(|byte| format!("{byte:02X}")).collect();
    pairs.chunks(8).map(|line| line.join(" ")).collect()
}

impl Rustgram {
    /// Whether a secret chat can be started from this chat.
    pub fn may_be_secret(&self, user: i64) -> bool {
        user != self.me
            && user != crate::chats::chat_menu::SERVICE
            && self.people.get(&user).is_some_and(|person| !person.bot)
    }

    pub fn secret_ready(&self, chat: &Chat) -> bool {
        chat.secret.as_ref().is_none_or(|secret| secret.state == State::Ready)
    }

    pub fn on_secret(&mut self, raw: &types::SecretChat) {
        let secret = Secret::read(raw);
        let found = self.chats.iter_mut().find(|chat| {
            chat.secret.as_ref().is_some_and(|old| old.id == secret.id)
        });
        if let Some(chat) = found {
            chat.secret = Some(secret.clone());
        }
        self.secrets.insert(secret.id, secret);
    }

    /// The title, the text and the main button of a box
    pub fn secret_box(
        &self,
        ask: Ask,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str, &'static str) {
        let note = |text: String| crate::kit::boxes::label(&text);
        match ask {
            Ask::Start { user } => {
                let text = format!(
                    "Начать секретный чат: {}? Прочитать его можно только на двух устройствах: \
                     этом и том, где собеседник его примет. Пересылать сообщения нельзя.",
                    self.chat_name(user)
                );
                ("Секретный чат", note(text), "Начать", "lightButtonFg")
            }
            Ask::End { chat } => {
                let text = format!(
                    "Завершить секретный чат: {}? Писать в нём больше никто не сможет, \
                     для нового разговора понадобится новый чат.",
                    self.chat_name(chat)
                );
                ("Завершение чата", note(text), "Завершить", "attentionButtonFg")
            }
            Ask::Timer { chat } => {
                let now = self.chat(chat).map_or(0, |chat| chat.timer);
                let rows = TIMERS.map(|(seconds, label)| {
                    let mark = if seconds == now { "✓" } else { "" };
                    row(label, label, mark.into()).on_click(cx.listener(
                        move |this, _, window, cx| {
                            this.close_dialog(window, cx);
                            this.set_timer(chat, seconds, cx);
                        },
                    ))
                });
                let text = "Новые сообщения исчезнут у обоих через это время после прочтения.";
                let body = note(text.into()).child(
                    crate::kit::scroll::scrolled(
                        "timers-scroll",
                        div()
                            .id("timers")
                            .mt(px(8.))
                            .mx(px(-24.))
                            .max_h(px(330.))
                            .overflow_y_scroll()
                            .children(rows),
                        |bar| bar.solid().edges(),
                    ),
                );
                ("Таймер удаления", body, "", "lightButtonFg")
            }
            Ask::Key { chat } => ("Ключ шифрования", self.key_box(chat), "", "lightButtonFg"),
            Ask::Several(several) => self.choice_box(several),
            Ask::Mute(page) => {
                let (body, button) = self.mute_page(page, cx);
                (crate::kit::lang::t("lng_mute_box_title"), body, button, "lightButtonFg")
            }
            Ask::Part(id) => {
                let words = tf("lng_sure_delete_history", &[("contact", &self.part_named(id))]);
                (t("lng_profile_delete_conversation"), note(words), t("lng_box_delete"), "attentionButtonFg")
            }
            Ask::Shared(pick) => {
                let (title, body) = self.shared_box(pick, cx);
                (title, body, "", "lightButtonFg")
            }
            Ask::FolderLook => (t("own_folder_look"), self.folder_look_box(cx), "", "lightButtonFg"),
            Ask::Topic => {
                let (title, body, button) = self.topic_box(cx);
                (title, body, button, "lightButtonFg")
            }
            Ask::Forget(forget) => {
                let (body, button) = self.recent_box(forget);
                ("", body, button, "attentionButtonFg")
            }
            Ask::Archive(page) => {
                let (title, body) = self.archive_box(page, cx);
                (title, body, "", "lightButtonFg")
            }
        }
    }

    fn key_box(&self, id: i64) -> Div {
        let key = self.chat(id).and_then(|chat| chat.secret.as_ref()).map(|secret| &secret.key);
        let hash = key.and_then(|key| BASE64.decode(key).ok()).unwrap_or_default();
        let Some(squares) = squares(&hash) else {
            return div().child("Ключ появится, когда собеседник примет чат.");
        };
        let text = format!(
            "Сравните с картинкой в этом чате на устройстве собеседника: {}. Если они \
             одинаковые, переписку не может прочитать никто другой.",
            self.chat_name(id)
        );
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(12.))
            .child(div().children(squares.chunks(12).map(|line| {
                div().flex().children(line.iter().map(|color| div().size(px(16.)).bg(rgb(*color))))
            })))
            .child(
                div()
                    .font_family("Consolas")
                    .children(digits(&hash).into_iter().map(|line| div().child(line))),
            )
            .child(div().w_full().text_color(c("windowSubTextFg")).child(crate::kit::emoji::text(&text)))
    }

    pub fn do_secret(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Ask::Start { user } => self.start_secret(user, window, cx),
            Ask::End { chat } => self.end_secret(chat, cx),
            Ask::Timer { .. } | Ask::Key { .. } | Ask::Archive(_) | Ask::FolderLook => {}
            Ask::Several(several) => self.choice_agreed(several, cx),
            Ask::Forget(forget) => self.recent_forget(forget, cx),
            Ask::Mute(page) => self.mute_agreed(page, cx),
            Ask::Topic => self.topic_save(window, cx),
            Ask::Part(id) => self.drop_part(id, window, cx),
            Ask::Shared(pick) => self.shared_agreed(pick, window, cx),
        }
    }

    fn start_secret(&mut self, user: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let id = crate::telegram::td::SECRETS + 1 + self.secrets.len() as i64;
            let mut chat = Chat::new(id, ChatKind::Private, self.chat_name(user));
            let secret = Secret { id: self.secrets.len() as i32 + 1, ..Secret::default() };
            self.secrets.insert(secret.id, secret.clone());
            (chat.peer, chat.secret) = (user, Some(secret));
            (chat.loaded, chat.complete) = (true, true);
            chat.photo = self.chat(user).and_then(|chat| chat.photo.clone());
            chat.place(crate::telegram::model::ALL, crate::telegram::model::now(), false);
            self.chats.push(chat);
            return self.open(id, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let made = functions::create_new_secret_chat(user, client).await;
            let _ = this.update_in(cx, |this, window, cx| match made {
                Ok(enums::Chat::Chat(chat)) => this.open(chat.id, window, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    let text = format!("Не удалось начать секретный чат: {}", error.message);
                    this.notify_user(text, cx);
                }
            });
        })
        .detach();
    }

    fn end_secret(&mut self, id: i64, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        let Some(secret) = self.chat_mut(id).and_then(|chat| chat.secret.as_mut()) else { return };
        match client {
            Some(client) => {
                let request = functions::close_secret_chat(secret.id, client);
                self.attempt("Не удалось завершить секретный чат", cx, request);
            }
            None => secret.state = State::Closed,
        }
        cx.notify();
    }

    fn set_timer(&mut self, id: i64, seconds: i32, cx: &mut Context<Self>) {
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::set_chat_message_auto_delete_time(id, seconds, client);
            self.attempt("Не удалось изменить таймер", cx, request);
        } else if let Some(chat) = self.chat_mut(id) {
            chat.timer = seconds;
        }
        cx.notify();
    }

    pub fn ask_secret(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Dialog::Secret(ask), window, cx);
    }
}

/// A made-up secret chat, already accepted
pub fn demo() -> Secret {
    let key: Vec<u8> = (0..36u32).map(|i| (i * 73 + 41 * (i % 5)) as u8).collect();
    Secret { id: 0, state: State::Ready, key: BASE64.encode(key) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_become_pictures() {
        assert!(squares(&[0; 35]).is_none());
        let mut hash = [0; 36];
        // The lowest bits come first.
        hash[0] = 0b11_10_01_00;
        let picture = squares(&hash).unwrap();
        assert_eq!(picture.len(), 144);
        assert_eq!(picture[..5], [0xFFFFFF, 0xD5E6F3, 0x2D5775, 0x2F99C9, 0xFFFFFF]);
        let lines = digits(&hash);
        assert_eq!((lines.len(), lines[0].as_str()), (4, "E4 00 00 00 00 00 00 00"));
    }

    #[test]
    fn timers_have_names() {
        assert_eq!(timer_name(0), "Выключен");
        assert_eq!(timer_name(60), "1 минута");
        assert_eq!(timer_name(2 * 86400), "2 дн.");
        assert_eq!(timer_name(7), "7 сек.");
    }

    #[test]
    fn states_are_read() {
        let raw = types::SecretChat {
            id: 5,
            user_id: 9,
            state: enums::SecretChatState::Closed,
            is_outbound: true,
            key_hash: String::new(),
            layer: 0,
        };
        let secret = Secret::read(&raw);
        assert_eq!((secret.id, secret.state), (5, State::Closed));
        assert!(secret.status().is_some() && demo().status().is_none());
    }
}
