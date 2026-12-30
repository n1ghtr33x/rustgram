//! The menu of the paper clip: what can be sent to a chat beside words.
//! MakeAttachBotsMenu.

use crate::{
    bots::webapp::{From, Launch},
    kit::lang::t,
    settings::account::Step,
    telegram::model::ChatKind,
    ui::{Rustgram, menu_item, menu_stop, popup_of},
};
use gpui::{AnyElement, Context, Window, div, point, prelude::*, px};
use std::time::Duration;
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
    /// The bots of the menu that work in a chat: PeerMatchesTypes.
    fn attach_bots(&self, chat: i64, kind: ChatKind) -> Vec<(i64, String)> {
        if self.td.is_none() {
            return vec![(chat, "Погода".into())];
        }
        let robot = self.people.get(&chat).is_some_and(|person| person.bot);
        let fits = |bot: &&AttachmentMenuBot| {
            bot.show_in_attachment_menu
                && match kind {
                    ChatKind::Private if chat == self.me => bot.supports_self_chat,
                    ChatKind::Private if robot => bot.supports_bot_chats,
                    ChatKind::Private => bot.supports_user_chats,
                    ChatKind::Group => bot.supports_group_chats,
                    ChatKind::Channel => bot.supports_channel_chats,
                }
        };
        self.attaching.bots.iter().filter(fits).map(|bot| (bot.bot_user_id, bot.name.clone())).collect()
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
                let item = menu_item(("attach-bot", index), "menu_bot", name, scale);
                items.push(item.on_click(cx.listener(move |this, _, window, cx| {
                    this.attach_close();
                    let from = From::Button { url: String::new() };
                    this.launch(Launch { chat, bot, from }, window, cx)
                })));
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
}
