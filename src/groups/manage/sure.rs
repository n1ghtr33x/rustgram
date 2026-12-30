//! What cannot be undone, and asking about it first.

use super::*;
use crate::{
    kit::{
        boxes::{checkbox, label, label_rich},
        lang::tn,
    },
    telegram::model::{ALL, ARCHIVE},
};

impl Rustgram {
    /// The title, the question, its choice and the main button
    pub fn sure_words(&self, sure: &Sure) -> (&'static str, String, &'static str) {
        match sure {
            Sure::Kick { chat, user } => {
                let text = self.kick_words(*chat, *user).unwrap_or_else(|| t("lng_error_cant_ban_admin").into());
                ("", text, t("lng_box_remove"))
            }
            Sure::Unban { user, .. } => {
                let text = tf("lng_context_unban_sure", &[("user", &self.name_seen(*user))]);
                ("", text, t("lng_context_unban_user"))
            }
            Sure::DropChat { chat } => {
                let (name, text) = match self.is_channel(*chat) {
                    true => ("lng_profile_delete_channel", "lng_sure_delete_channel"),
                    false => ("lng_profile_delete_group", "lng_sure_delete_group"),
                };
                (t(name), t(text).to_string(), t("lng_box_delete"))
            }
            Sure::DropTopic { .. } => ("", t("lng_forum_topic_delete_sure").into(), t("lng_box_delete")),
            Sure::Everybody { chat, approve } => {
                let count = self.chat(*chat).map_or(0, |chat| chat.requests);
                if *approve {
                    ("", tf("own_manage_sure_let_all", &[("count", &count.to_string())]), t("own_manage_let_all"))
                } else {
                    ("", tf("own_manage_sure_dismiss_all", &[("count", &count.to_string())]), t("own_manage_dismiss_all"))
                }
            }
            Sure::UnpinAll { .. } | Sure::UnpinTopic { .. } => {
                ("", t("lng_pinned_unpin_all_sure").into(), t("lng_pinned_unpin"))
            }
            Sure::DropAlbum { .. } => {
                ("", t("lng_stories_album_delete_sure").into(), t("lng_stories_album_delete_button"))
            }
            Sure::DropSticker { .. } => ("", t("lng_stickers_context_delete_sure").into(), t("lng_box_delete")),
            Sure::Stickers(ask) => {
                let (text, button) = crate::stickers::set_box::ask_words(ask);
                ("", text, button)
            }
            Sure::DropCalls { .. } => ("", t("lng_call_box_clear_sure").into(), t("lng_call_box_clear_button")),
            Sure::DropSet { .. } => {
                ("", t("lng_stickers_delete_pack_sure").into(), t("lng_stickers_remove_pack_confirm"))
            }
            // ConfirmChatListText of menu_mark_as_read.cpp, whose box has no title
            Sure::HideSeen(_) => ("", t("lng_edit_privacy_lastseen_warning").into(), t("lng_continue")),
            Sure::ReadAll { folder } => {
                let text = match *folder {
                    ALL => t("lng_context_mark_read_all_sure"),
                    ARCHIVE => t("lng_context_mark_read_archive_sure"),
                    _ => t("lng_context_mark_read_sure"),
                };
                ("", text.into(), t("lng_box_ok"))
            }
            Sure::Days { from, to, .. } => {
                let text = if from == to {
                    tf("lng_sure_delete_by_date_one", &[("date", &crate::messages::dates::date_name(*from))])
                } else {
                    let days = tn("lng_sure_delete_selected_days", to - from + 1, &[]);
                    tf("lng_sure_delete_by_date_many", &[("days", &days)])
                };
                ("", text, t("lng_box_delete"))
            }
        }
    }

    pub fn sure_box(&self, sure: &Sure, scale: f32, cx: &mut Context<Self>) -> Div {
        let text = self.sure_words(sure).1;
        let body = if matches!(sure, Sure::Days { .. }) { label_rich(&text) } else { label(&text) };
        match sure {
            Sure::DropCalls { revoke } => {
                let label = t("lng_delete_for_everyone_check").to_string();
                body.child(checkbox("revoke-calls", label, *revoke, scale).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(Dialog::Sure(Sure::DropCalls { revoke })) = &mut this.dialog {
                            *revoke = !*revoke;
                        }
                        cx.notify();
                    },
                )))
            }
            Sure::Days { chat, revoke, .. }
                if *chat != self.me && self.is_kind(*chat, ChatKind::Private) =>
            {
                let label = tf("lng_delete_for_other_check", &[("user", &self.chat_name(*chat))]);
                body.child(checkbox("revoke-days", label, *revoke, scale).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(Dialog::Sure(Sure::Days { revoke, .. })) = &mut this.dialog {
                            *revoke = !*revoke;
                        }
                        cx.notify();
                    },
                )))
            }
            _ => body,
        }
    }

    pub fn do_sure(&mut self, sure: Sure, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        match sure {
            Sure::Days { chat, from, to, revoke } => {
                let (start, end) = crate::messages::dates::day_bounds(from, to);
                if let Some(client) = client {
                    let (start, end) = (start as i32, end as i32);
                    let request =
                        functions::delete_chat_messages_by_date(chat, start, end, revoke, client);
                    self.attempt(t("own_manage_delete_failed"), cx, request);
                } else if let Some(chat) = self.chat_mut(chat) {
                    chat.messages.retain(|message| !(start..=end).contains(&message.date));
                    self.rebuild();
                }
            }
            Sure::DropSet { name, .. } => self.drop_set(name, cx),
            Sure::DropSticker { file } => self.drop_sticker(file, cx),
            Sure::Stickers(ask) => self.do_about_stickers(ask, cx),
            Sure::UnpinTopic { chat, id } => self.unpin_topic(chat, id, cx),
            Sure::DropAlbum { id, .. } => self.drop_album(id, cx),
            Sure::DropCalls { revoke } => self.drop_calls(revoke, cx),
            Sure::UnpinAll { chat } => match client {
                Some(client) => {
                    let request = functions::unpin_all_chat_messages(chat, client);
                    self.attempt(t("own_manage_unpin_failed"), cx, request);
                }
                None => {
                    let all = self.chat(chat).map_or(Vec::new(), |chat| {
                        chat.messages.iter().filter(|m| m.pinned).map(|m| m.id).collect()
                    });
                    for id in all {
                        self.mark_pinned(chat, id, false, cx);
                    }
                }
            },
            Sure::HideSeen(access) => {
                self.change_layout(|layout| layout.seen_warned = true, cx);
                self.store_rules(crate::settings::window::Private::Status, access, window, cx);
            }
            Sure::ReadAll { folder } => match client {
                Some(client) => {
                    let request = functions::read_chat_list(crate::telegram::td::list_of(folder), client);
                    self.attempt(t("own_read_all_failed"), cx, request);
                }
                None => {
                    for chat in &mut self.chats {
                        if chat.lists.contains_key(&folder) {
                            (chat.unread, chat.marked, chat.mentions, chat.hearts) = (0, false, 0, 0);
                        }
                    }
                }
            },
            Sure::Kick { chat, user } => {
                self.set_member(chat, user, Status::Banned(Default::default()), None, window, cx)
            }
            Sure::Unban { chat, user: id } => {
                let known = self.known.get_mut(&chat).and_then(|known| known.statuses.get_mut(&id));
                let status = freed(known.as_deref());
                let Some(client) = client else {
                    if let Some(known) = known {
                        *known = status;
                    }
                    return self.notify_user(t("lng_context_unban_done").into(), cx);
                };
                self.act(t("lng_context_unban_done"), None, window, cx, async move {
                    functions::set_chat_member_status(chat, user(id), status, client).await?;
                    Ok(chat)
                });
            }
            Sure::DropChat { chat } => {
                if let Some(client) = client {
                    let request = functions::delete_chat(chat, client);
                    self.attempt(t("own_manage_delete_failed"), cx, request);
                } else {
                    self.forget_chat(chat, cx);
                }
            }
            Sure::DropTopic { chat, id } => {
                if let Some(client) = client {
                    let view = cx.weak_entity();
                    let mut app = cx.to_async();
                    self.act("", None, window, cx, async move {
                        functions::delete_forum_topic(chat, id, client).await?;
                        let _ = view.update(&mut app, |this, cx| this.forget_topic(chat, id, cx));
                        Ok(chat)
                    });
                } else {
                    self.forget_topic(chat, id, cx);
                }
            }
            Sure::Everybody { chat, approve } => {
                self.ask_manage(chat, Page::Crew(Role::Asking), window, cx);
                self.answer_asks(chat, None, approve, cx);
            }
        }
    }
}
