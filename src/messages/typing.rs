//! "Is typing": what the others in a chat are doing now.

use crate::kit::lang::{say, t};
use crate::{telegram::model::ChatKind, ui::Rustgram};
use gpui::Context;
use std::time::{Duration, Instant};
use tdlib_rs::{enums::ChatAction, functions};

/// Telegram repeats an action every five seconds while it lasts.
const LASTS: Duration = Duration::from_secs(6);
const REPEAT: Duration = Duration::from_secs(5);

struct Doing {
    chat: i64,
    who: i64,
    name: String,
    what: &'static str,
    number: u64,
}

#[derive(Default)]
pub struct Typing {
    now: Vec<Doing>,
    number: u64,
    /// When the others were last told that the user is typing, and in which chat
    told: Option<(i64, Instant)>,
}

fn describe(action: &ChatAction) -> Option<&'static str> {
    Some(match action {
        ChatAction::Typing => t("lng_typing"),
        ChatAction::RecordingVideo => t("lng_send_action_record_video"),
        ChatAction::UploadingVideo(_) => t("lng_send_action_upload_video"),
        ChatAction::RecordingVoiceNote => t("own_is_recording_a_voice"),
        ChatAction::UploadingVoiceNote(_) => t("own_is_sending_a_voice"),
        ChatAction::UploadingPhoto(_) => t("lng_send_action_upload_photo"),
        ChatAction::UploadingDocument(_) => t("lng_send_action_upload_file"),
        ChatAction::ChoosingSticker => t("lng_send_action_choose_sticker"),
        ChatAction::RecordingVideoNote => t("own_is_recording_a_video"),
        ChatAction::UploadingVideoNote(_) => t("own_is_sending_a_video"),
        ChatAction::ChoosingLocation => t("own_is_choosing_a_location"),
        ChatAction::ChoosingContact => t("own_is_choosing_a_contact"),
        ChatAction::StartPlayingGame => t("lng_playing_game"),
        _ => return None,
    })
}

impl Typing {
    /// Returns the number by which this action can be ended later.
    fn begin(&mut self, chat: i64, who: i64, name: String, what: &'static str) -> u64 {
        self.end(chat, who);
        self.number += 1;
        self.now.push(Doing { chat, who, name, what, number: self.number });
        self.number
    }

    /// For the made-up chats
    pub fn show(&mut self, chat: i64, name: &str) {
        self.begin(chat, 0, name.into(), t("lng_typing"));
    }

    pub fn end(&mut self, chat: i64, who: i64) {
        self.now.retain(|doing| (doing.chat, doing.who) != (chat, who));
    }

    pub fn text(&self, chat: i64, group: bool) -> Option<String> {
        let mut here = self.now.iter().filter(|doing| doing.chat == chat);
        let first = here.next()?;
        Some(match 1 + here.count() {
            1 if !group => format!("{}...", first.what),
            1 => {
                let name = first.name.split_whitespace().next().unwrap_or(t("own_someone"));
                format!("{name} {}...", first.what)
            }
            many => say("own_are_typing", &[("many", &many)]),
        })
    }
}

impl Rustgram {
    pub fn typing_in(&self, chat: i64) -> Option<String> {
        let group = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Group);
        self.typing.text(chat, group)
    }

    pub fn on_action(&mut self, chat: i64, who: i64, action: &ChatAction, cx: &mut Context<Self>) {
        let Some(what) = describe(action) else {
            self.typing.end(chat, who);
            return;
        };
        let name = self.chat_name(who);
        let number = self.typing.begin(chat, who, name, what);
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LASTS).await;
            let _ = this.update(cx, |this, cx| {
                this.typing.now.retain(|doing| doing.number != number);
                cx.notify();
            });
        })
        .detach();
    }

    /// Tells the others that the user is typing.
    pub fn tell_typing(&mut self, cx: &mut Context<Self>) {
        let (Some(td), Some(chat)) = (&self.td, self.selected) else { return };
        let recently = self
            .typing
            .told
            .is_some_and(|(told, when)| told == chat && when.elapsed() < REPEAT);
        if recently
            || chat == self.me
            || self.editing.is_some()
            || !self.can_write()
            || self.thread.as_ref().is_some_and(|thread| thread.topic == Some(crate::chats::forum::DRAFT))
            || self.composer.read(cx).text().trim().is_empty()
        {
            return;
        }
        let topic = self.topic(chat);
        let request =
            functions::send_chat_action(chat, topic, Some(ChatAction::Typing), td.client);
        self.request(cx, request);
        self.typing.told = Some((chat, Instant::now()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_says_who_is_typing() {
        let mut typing = Typing::default();
        assert_eq!(typing.text(1, true), None);
        typing.begin(1, 5, "Лена Соколова".into(), "печатает");
        assert_eq!(typing.text(1, false).unwrap(), "печатает...");
        assert_eq!(typing.text(1, true).unwrap(), "Лена печатает...");
        assert_eq!(typing.text(2, true), None);
        // The same person does something else.
        typing.begin(1, 5, "Лена Соколова".into(), "выбирает стикер");
        assert_eq!(typing.text(1, true).unwrap(), "Лена выбирает стикер...");
        typing.begin(1, 6, "Тимур".into(), "печатает");
        assert_eq!(typing.text(1, true).unwrap(), "2 печатают...");
        typing.end(1, 5);
        assert_eq!(typing.text(1, true).unwrap(), "Тимур печатает...");
        assert_eq!(describe(&ChatAction::Cancel), None);
    }
}
