//! The menu of the paper clip: what can be sent to a chat beside words.
//! MakeAttachBotsMenu.

use crate::{
    kit::lang::{say, t, tf},
    settings::account::Step,
    telegram::model::{ChatKind, clock, exact},
    ui::{Rustgram, menu_item, menu_stop, popup_of},
};
use gpui::{AnyElement, Context, Window, div, point, prelude::*, px};
use std::{collections::HashMap, time::Duration};
use tdlib_rs::{
    enums::{Chat, ChatMember, ChatMemberStatus as Status, MessageSender},
    functions,
    types::{self, AttachmentMenuBot, ChatPermissions},
};

#[derive(Default)]
pub struct Attaching {
    pub open: bool,
    /// Whether the mouse is over the clip, and over the menu
    over: [bool; 2],
    /// What the open chat takes
    allowed: ChatPermissions,
    /// The bots that the user has put into the menu
    pub bots: Vec<AttachmentMenuBot>,
    /// How long a text and a caption may be, as Telegram tells it
    pub limits: [usize; 2],
    /// Who may write where, as the updates tell it
    writing: HashMap<i64, Writing>,
}

/// What keeps the user from writing to a chat, which need not be open
#[derive(Clone, Copy, Default)]
struct Writing {
    /// Nothing does: the user runs the group.
    runs: bool,
    /// Nobody may write, or the user may not.
    closed: bool,
    barred: bool,
    /// A message costs something.
    paid: bool,
}

impl Attaching {
    pub fn note_chat(&mut self, chat: i64, all: &ChatPermissions) {
        self.writing.entry(chat).or_default().closed = !all.can_send_basic_messages;
    }

    pub fn note_price(&mut self, chat: i64, stars: i64) {
        self.writing.entry(chat).or_default().paid = stars > 0;
    }

    pub fn note_status(&mut self, chat: i64, status: &Status) {
        let writing = self.writing.entry(chat).or_default();
        writing.runs = matches!(status, Status::Creator(_) | Status::Administrator(_));
        writing.barred = match status {
            Status::Restricted(limit) => !limit.is_member || !limit.permissions.can_send_basic_messages,
            Status::Left | Status::Banned(_) => true,
            _ => false,
        };
    }

    /// Data::CanSendTexts and not PeerData::starsPerMessageChecked
    fn free(&self, chat: i64) -> bool {
        self.writing.get(&chat).is_none_or(|now| now.runs || !(now.closed || now.barred || now.paid))
    }
}

fn all() -> ChatPermissions {
    ChatPermissions {
        can_send_basic_messages: true,
        can_send_audios: true,
        can_send_documents: true,
        can_send_photos: true,
        can_send_videos: true,
        can_send_video_notes: true,
        can_send_voice_notes: true,
        can_send_polls: true,
        can_send_other_messages: true,
        ..Default::default()
    }
}

/// What a group lets everybody send and what is left of it for the user.
/// Those who run it are above that.
fn left(group: ChatPermissions, status: &Status) -> ChatPermissions {
    match status {
        Status::Creator(_) | Status::Administrator(_) => all(),
        Status::Restricted(limit) => {
            let own = &limit.permissions;
            ChatPermissions {
                can_send_basic_messages: group.can_send_basic_messages && own.can_send_basic_messages,
                can_send_audios: group.can_send_audios && own.can_send_audios,
                can_send_documents: group.can_send_documents && own.can_send_documents,
                can_send_photos: group.can_send_photos && own.can_send_photos,
                can_send_videos: group.can_send_videos && own.can_send_videos,
                can_send_video_notes: group.can_send_video_notes && own.can_send_video_notes,
                can_send_voice_notes: group.can_send_voice_notes && own.can_send_voice_notes,
                can_send_polls: group.can_send_polls && own.can_send_polls,
                can_send_other_messages: group.can_send_other_messages && own.can_send_other_messages,
                ..Default::default()
            }
        }
        _ => group,
    }
}

/// What TDLib and Telegram say of a message that the user has no right to
/// send ("Not enough rights to send stickers to the chat" and
/// CHAT_SEND_STICKERS_FORBIDDEN), the words for it (`lng_restricted_send_`),
/// and the right itself
type Refusal = (&'static str, &'static str, &'static str, fn(&ChatPermissions) -> bool);
const REFUSALS: [Refusal; 16] = [
    ("text messages", "PLAIN", "message", |all| all.can_send_basic_messages),
    ("contacts", "MEDIA", "message", |all| all.can_send_basic_messages),
    ("locations", "MEDIA", "message", |all| all.can_send_basic_messages),
    ("venues", "MEDIA", "message", |all| all.can_send_basic_messages),
    ("photos", "PHOTOS", "photos", |all| all.can_send_photos),
    ("videos", "VIDEOS", "videos", |all| all.can_send_videos),
    ("music", "AUDIOS", "music", |all| all.can_send_audios),
    ("documents", "DOCS", "files", |all| all.can_send_documents),
    ("voice notes", "VOICES", "voice_messages", |all| all.can_send_voice_notes),
    ("video notes", "ROUNDVIDEOS", "video_messages", |all| all.can_send_video_notes),
    ("stickers", "STICKERS", "stickers", |all| all.can_send_other_messages),
    ("animations", "GIFS", "gifs", |all| all.can_send_other_messages),
    ("games", "GAME", "inline", |all| all.can_send_other_messages),
    ("dice", "INLINE", "inline", |all| all.can_send_other_messages),
    ("polls", "POLL", "polls", |all| all.can_send_polls),
    ("checklists", "POLL", "polls", |all| all.can_send_polls),
];

fn refusal(error: &str) -> Option<&'static Refusal> {
    let right = error.strip_prefix("Not enough rights to send ").and_then(|rest| rest.strip_suffix(" to the chat"));
    let code = error.strip_prefix("CHAT_SEND_").and_then(|rest| rest.strip_suffix("_FORBIDDEN"));
    REFUSALS.iter().find(|(words, name, ..)| right == Some(words) || code == Some(name))
}

/// RestrictionError: whether nobody may send it, or the user alone and until
/// when
fn refused(what: &str, all: bool, until: i64) -> String {
    let end = match what {
        _ if all => "_all",
        _ if until > 0 => "_until",
        "voice_messages" | "video_messages" => "_group",
        _ => "",
    };
    let (date, time) = (exact(until), clock(until));
    let date = date.split(' ').next().unwrap_or_default();
    tf(&format!("lng_restricted_send_{what}{end}"), &[("date", date), ("time", &time)])
}

/// What the user may send to a chat. Without an answer the server decides
/// about what is sent.
pub async fn allowed(chat: i64, me: i64, private: bool, client: i32) -> ChatPermissions {
    if private {
        // A person may take no voices: PeerData::amRestricted.
        let Ok(tdlib_rs::enums::UserFullInfo::UserFullInfo(user)) = functions::get_user_full_info(chat, client).await
        else {
            return all();
        };
        let free = !user.has_restricted_voice_and_video_note_messages;
        return ChatPermissions { can_send_voice_notes: free, can_send_video_notes: free, ..all() };
    }
    let Ok(Chat::Chat(known)) = functions::get_chat(chat, client).await else { return all() };
    let sender = MessageSender::User(types::MessageSenderUser { user_id: me });
    match functions::get_chat_member(chat, sender, client).await {
        Ok(ChatMember::ChatMember(member)) => left(known.permissions, &member.status),
        Err(_) => known.permissions,
    }
}

impl Rustgram {
    /// Why a message has not gone. What an admin has forbidden is said in the
    /// words of Telegram Desktop.
    pub fn tell_not_sent(&mut self, chat: i64, error: &types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        if self.premium_limit_met(&error.message, cx) {
            return;
        }
        let Some((client, &(_, _, what, right))) = self.client().zip(refusal(&error.message)) else {
            return self.notify_user(say("own_could_not_send", &[("message", &error.message)]), cx);
        };
        let sender = MessageSender::User(types::MessageSenderUser { user_id: self.me });
        cx.spawn(async move |this, cx| {
            let group = functions::get_chat(chat, client).await;
            let all = group.is_ok_and(|Chat::Chat(group)| !right(&group.permissions));
            let member = functions::get_chat_member(chat, sender, client).await;
            let until = match member.map(|ChatMember::ChatMember(member)| member.status) {
                Ok(Status::Restricted(limit)) => limit.restricted_until_date as i64,
                _ => 0,
            };
            let _ = this.update(cx, |this, cx| this.notify_user(refused(what, all, until), cx));
        })
        .detach();
    }

    /// The bots of the menu that work in a chat: PeerMatchesTypes.
    fn attach_bots(&self, chat: i64, kind: ChatKind) -> Vec<(i64, String)> {
        if self.td.is_none() {
            return vec![(chat, "Погода".into())];
        }
        let robot = self.people.get(&chat).is_some_and(|person| person.bot);
        let fits = |bot: &&AttachmentMenuBot| {
            bot.show_in_attachment_menu && crate::bots::menus::works_in(bot, kind, chat == self.me, robot)
        };
        self.attaching.bots.iter().filter(fits).map(|bot| (bot.bot_user_id, bot.name.clone())).collect()
    }

    /// Whether a notification of the chat has a button for an answer
    pub fn may_answer(&self, chat: i64) -> bool {
        self.attaching.free(chat) && self.slow_left(chat).is_none()
    }

    /// The mouse comes to the clip or to its menu, or leaves them.
    pub fn attach_under(&mut self, menu: bool, over: bool, cx: &mut Context<Self>) {
        self.attaching.over[usize::from(menu)] = over;
        let Some(chat) = self.selected else { return };
        if over {
            if !menu && !self.attaching.open && self.editing.is_none() {
                self.attach_open(chat, cx);
            }
            return;
        }
        cx.spawn(async move |this, cx| {
            // InnerDropdown::leaveEvent
            cx.background_executor().timer(Duration::from_millis(300)).await;
            let _ = this.update(cx, |this, cx| {
                if this.attaching.over == [false; 2] && std::mem::take(&mut this.attaching.open) {
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The menu goes, and the mouse does not leave what is no longer there.
    pub fn attach_close(&mut self) {
        (self.attaching.open, self.attaching.over) = (false, [false; 2]);
    }

    fn attach_open(&mut self, chat: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            (self.attaching.allowed, self.attaching.open) = (all(), true);
            return cx.notify();
        };
        let private = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Private);
        // In a secret chat the person has another number than the chat.
        let peer = self.chat(chat).map_or(chat, |chat| chat.peer);
        let me = self.me;
        cx.spawn(async move |this, cx| {
            let allowed = allowed(if private { peer } else { chat }, me, private, client).await;
            let _ = this.update(cx, |this, cx| {
                if this.selected == Some(chat) && this.attaching.over[0] {
                    (this.attaching.allowed, this.attaching.open) = (allowed, true);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn attach_menu(&self, scale: f32, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.selected.filter(|_| self.attaching.open && self.can_write())?;
        let known = self.chat(chat)?;
        let (kind, may) = (known.kind, &self.attaching.allowed);
        let private = kind == ChatKind::Private;
        // The server cannot run what it cannot read.
        let open = known.secret.is_none();
        let robot = self.people.get(&known.peer).is_some_and(|person| person.bot);
        let mut items = Vec::new();
        let mut add = |id, icon, label: &str, act: fn(&mut Self, i64, &mut Window, &mut Context<Self>)| {
            items.push(menu_item(id, icon, label.to_string(), scale).on_click(cx.listener(move |this, _, window, cx| {
                this.attach_close();
                act(this, chat, window, cx);
                cx.notify();
            })));
        };
        if may.can_send_photos {
            add("attach-photo", "menu_image", t("lng_attach_photo_or_video"), |this, _, window, cx| {
                this.pick_files(Some(false), window, cx)
            });
        }
        if may.can_send_documents || may.can_send_videos || may.can_send_audios || may.can_send_other_messages {
            add("attach-file", "menu_file", t("lng_attach_document"), |this, _, window, cx| {
                this.pick_files(Some(true), window, cx)
            });
        }
        // canCreatePolls: people take none, but bots and own notes do.
        if open && may.can_send_polls && (!private || robot || chat == self.me) {
            add("attach-poll", "menu_create_poll", t("lng_polls_menu_item"), |this, chat, window, cx| {
                this.ask_poll(chat, window, cx)
            });
        }
        // canCreateTodoLists
        if open && may.can_send_polls && kind != ChatKind::Channel && self.may_have_status() {
            add("attach-tasks", "menu_select", t("lng_todo_menu_item"), |this, chat, window, cx| {
                this.ask_tasks(chat, window, cx)
            });
        }
        if may.can_send_other_messages {
            add("attach-place", "menu_payment_address", t("lng_maps_point"), |this, chat, window, cx| {
                this.ask_form(Step::Place { chat }, window, cx)
            });
        }
        // ponytail: a file is chosen; MusicAttachBox also has the saved music
        // and the search of Telegram.
        if may.can_send_audios {
            add("attach-music", "menu_sound_enable", t("lng_all_music"), |this, _, window, cx| {
                this.pick_files(Some(true), window, cx)
            });
        }
        if open && may.can_send_other_messages {
            for (index, (bot, name)) in self.attach_bots(chat, kind).into_iter().enumerate() {
                items.push(self.attach_bot_row(index, (chat, bot), name, scale, cx));
            }
        }
        if items.is_empty() {
            return None;
        }
        // One entry around all of them, so that the menu knows of the mouse.
        let body = div()
            .id("attach-menu")
            .my(px(-5.))
            .py(px(5.))
            .on_hover(cx.listener(|this, over, _, cx| this.attach_under(true, *over, cx)))
            .children(items.into_iter().map(menu_stop));
        // It stands on the row of the clip: moveFieldControls.
        let at = point(self.list.viewport_bounds().left(), window.viewport_size().height - px(46.));
        Some(popup_of(at, vec![body], cx.listener(|this, _, _, cx| {
            this.attach_close();
            cx.notify();
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_refusal_is_told_in_words() {
        let what = |error| refusal(error).map(|(_, _, what, _)| *what);
        assert_eq!(what("Not enough rights to send animations to the chat"), Some("gifs"));
        assert_eq!(what("CHAT_SEND_VOICES_FORBIDDEN"), Some("voice_messages"));
        assert_eq!(what("Chat not found"), None);
        for (_, _, what, _) in REFUSALS {
            for (all, until) in [(true, 0), (false, 0), (false, 1_800_000_000)] {
                let words = refused(what, all, until);
                assert!(!words.contains("lng_") && !words.contains('{'), "{words}");
            }
        }
    }

    #[test]
    fn the_rules_of_a_group_and_of_the_user_come_together() {
        let group = ChatPermissions { can_send_polls: false, ..all() };
        let member = Status::Member(Default::default());
        assert_eq!(left(group.clone(), &member), group);
        let own = ChatPermissions { can_send_photos: false, can_send_polls: true, ..all() };
        let limited = Status::Restricted(types::ChatMemberStatusRestricted { permissions: own, ..Default::default() });
        let both = left(group.clone(), &limited);
        assert!(!both.can_send_polls && !both.can_send_photos && both.can_send_voice_notes);
        assert_eq!(left(group, &Status::Creator(Default::default())), all());
    }

    #[test]
    fn a_notification_is_answered_where_the_user_may_write() {
        let mut attaching = Attaching::default();
        assert!(attaching.free(5));
        attaching.note_price(5, 10);
        assert!(!attaching.free(5));
        attaching.note_chat(-1, &ChatPermissions::default());
        attaching.note_status(-1, &Status::Member(Default::default()));
        assert!(!attaching.free(-1));
        // Those who run the group are above its rules.
        attaching.note_status(-1, &Status::Administrator(Default::default()));
        assert!(attaching.free(-1));
        attaching.note_status(-1, &Status::Left);
        attaching.note_chat(-1, &all());
        assert!(!attaching.free(-1));
    }
}
