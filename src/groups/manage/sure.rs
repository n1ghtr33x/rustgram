//! What cannot be undone, and asking about it first.

use super::*;
use crate::{
    kit::boxes::{Dialog, checkbox, label},
    kit::lang::t,
    telegram::model::{ALL, ARCHIVE, ChatKind},
    telegram::td::CHANNELS,
    ui::Rustgram,
};
use gpui::{Context, Div, Window};
use tdlib_rs::{
    enums::ChatMemberStatus as Status,
    functions,
};

impl Rustgram {
    /// The title, the question, its choice and the main button
    pub fn sure_words(&self, sure: &Sure) -> (&'static str, String, &'static str) {
        match sure {
            Sure::Ban { chat, user, .. } => {
                let name = self.chat_name(*user);
                let place = self.chat_name(*chat);
                let text = format!("Удалить {name} из «{place}»? Вернуться по ссылке не получится, пока вы это не разрешите.");
                ("Удаление участника", text, "Удалить")
            }
            Sure::Erase { chat, user } => {
                let (name, place) = (self.chat_name(*user), self.chat_name(*chat));
                let text = format!("{name}: удалить все сообщения из «{place}» у всех? Вернуть их не получится.");
                ("Удаление сообщений", text, "Удалить")
            }
            Sure::Dismiss { user, .. } => {
                let name = self.chat_name(*user);
                ("Права админа", format!("{name}: забрать все права админа?"), "Забрать")
            }
            Sure::DropChat { chat } => {
                let name = self.chat_name(*chat);
                let text = format!("Удалить «{name}» у всех участников вместе с перепиской? Вернуть её не получится.");
                ("Удаление", text, "Удалить у всех")
            }
            Sure::DropTopic { chat, id } => {
                let name = self.forums.topic(*chat, *id).map(|topic| topic.name.clone());
                let name = name.unwrap_or_default();
                let text = format!("Удалить тему «{name}» и все её сообщения у всех? Вернуть их не получится.");
                ("Удаление темы", text, "Удалить")
            }
            Sure::Everybody { chat, approve } => {
                let count = self.chat(*chat).map_or(0, |chat| chat.requests);
                if *approve {
                    ("Заявки", format!("Принять все заявки ({count})?"), "Принять все")
                } else {
                    ("Заявки", format!("Отклонить все заявки ({count})?"), "Отклонить все")
                }
            }
            Sure::UnpinAll { .. } => {
                let text = "Открепить все сообщения в этом чате?".to_string();
                ("Открепление", text, "Открепить")
            }
            Sure::DropAlbum { name, .. } => {
                let text = format!("Удалить альбом «{name}»? Сами истории останутся в профиле.");
                ("Удаление альбома", text, "Удалить")
            }
            Sure::DropRevoked { link, .. } => {
                let text = match link {
                    Some(link) => format!("Удалить отозванную ссылку {link}?"),
                    None => "Удалить все отозванные ссылки?".into(),
                };
                ("Отозванные ссылки", text, "Удалить")
            }
            Sure::UnpinTopic { .. } => {
                ("Открепление", "Открепить все сообщения в этой теме?".into(), "Открепить")
            }
            Sure::DropSticker { .. } => {
                let text = "Убрать стикер из набора у всех, кто его добавил?".into();
                ("Удаление стикера", text, "Удалить")
            }
            Sure::Stickers(ask) => {
                let (text, button) = crate::stickers::set_box::ask_words(ask);
                ("", text, button)
            }
            Sure::DropCalls { .. } => {
                let text = "Удалить все записи о звонках? Вернуть их не получится.".into();
                ("Очистка звонков", text, "Удалить")
            }
            Sure::DropSet { title, .. } => {
                let text = format!("Удалить набор «{title}» у всех, кто его добавил? Вернуть его нельзя.");
                ("Удаление набора", text, "Удалить")
            }
            // ConfirmChatListText of menu_mark_as_read.cpp, whose box has no title
            Sure::HideSeen(_) => ("", t("lng_edit_privacy_lastseen_warning").into(), t("lng_continue")),
            Sure::ReadAll { folder } => {
                let text = match *folder {
                    ALL => t("lng_context_mark_read_all_sure"),
                    ARCHIVE => t("lng_context_mark_read_archive_sure"),
                    _ => t("lng_context_mark_read_sure"),
                };
                ("Telegram", text.into(), t("lng_box_ok"))
            }
            Sure::Days { from, to, .. } => {
                let name = crate::messages::dates::date_name;
                let when = if from == to {
                    format!("за {}", name(*from))
                } else {
                    format!("с {} по {}", name(*from), name(*to))
                };
                let text = format!("Удалить все сообщения {when}? Вернуть их не получится.");
                ("Удаление сообщений", text, "Удалить")
            }
            Sure::Revoke { primary, .. } => {
                let more = if *primary { " Вместо неё появится новая." } else { "" };
                let text = format!("Отозвать ссылку? По ней больше никто не вступит.{more}");
                ("Отзыв ссылки", text, "Отозвать")
            }
        }
    }

    pub fn sure_box(&self, sure: &Sure, scale: f32, cx: &mut Context<Self>) -> Div {
        let text = self.sure_words(sure).1;
        let body = label(&text);
        match sure {
            // Small groups have no such choice.
            Sure::Ban { chat, erase, .. } if self.td.is_none() || *chat < CHANNELS => {
                let label = "Удалить все сообщения участника".to_string();
                body.child(checkbox("erase", label, *erase, scale).on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(Dialog::Sure(Sure::Ban { erase, .. })) = &mut this.dialog {
                            *erase = !*erase;
                        }
                        cx.notify();
                    },
                )))
            }
            Sure::DropCalls { revoke } => {
                let label = "Удалить и у собеседников".to_string();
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
                let label = "Удалить и у собеседника".to_string();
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
                    self.attempt("Не удалось удалить", cx, request);
                } else if let Some(chat) = self.chat_mut(chat) {
                    chat.messages.retain(|message| !(start..=end).contains(&message.date));
                    self.rebuild();
                }
            }
            Sure::DropSet { name, .. } => self.drop_set(name, cx),
            Sure::DropSticker { file } => self.drop_sticker(file, cx),
            Sure::Stickers(ask) => self.do_about_stickers(ask, cx),
            Sure::DropRevoked { chat, link } => self.drop_revoked(chat, link, window, cx),
            Sure::UnpinTopic { chat, id } => self.unpin_topic(chat, id, cx),
            Sure::DropAlbum { id, .. } => self.drop_album(id, cx),
            Sure::DropCalls { revoke } => self.drop_calls(revoke, cx),
            Sure::UnpinAll { chat } => match client {
                Some(client) => {
                    let request = functions::unpin_all_chat_messages(chat, client);
                    self.attempt("Не удалось открепить", cx, request);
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
            Sure::Dismiss { chat, user } => {
                let status = Status::Member(Default::default());
                self.set_member(chat, user, status, Page::Main, window, cx);
            }
            Sure::Ban { chat, user: id, erase } => {
                let Some(client) = client else {
                    let status = Status::Banned(Default::default());
                    self.set_member(chat, id, status, Page::Main, window, cx);
                    if erase && let Some(chat) = self.chat_mut(chat) {
                        chat.messages.retain(|message| message.sender_id != id);
                        self.rebuild();
                    }
                    return;
                };
                self.act("Участник удалён", None, window, cx, async move {
                    functions::ban_chat_member(chat, user(id), 0, erase, client).await?;
                    Ok(chat)
                });
            }
            Sure::Erase { chat, user: id } => {
                if let Some(client) = client {
                    let request = functions::delete_chat_messages_by_sender(chat, user(id), client);
                    self.attempt("Не удалось удалить", cx, request);
                } else if let Some(chat) = self.chat_mut(chat) {
                    chat.messages.retain(|message| message.sender_id != id);
                    self.rebuild();
                }
            }
            Sure::DropChat { chat } => {
                if let Some(client) = client {
                    let request = functions::delete_chat(chat, client);
                    self.attempt("Не удалось удалить", cx, request);
                } else {
                    self.forget_chat(chat, cx);
                }
            }
            Sure::DropTopic { chat, id } => {
                if let Some(client) = client {
                    let view = cx.weak_entity();
                    let mut app = cx.to_async();
                    self.act("Тема удалена", None, window, cx, async move {
                        functions::delete_forum_topic(chat, id, client).await?;
                        let _ = view.update(&mut app, |this, cx| this.forget_topic(chat, id, cx));
                        Ok(chat)
                    });
                } else {
                    self.forget_topic(chat, id, cx);
                }
            }
            Sure::Everybody { chat, approve } => {
                self.ask_manage(chat, Page::Requests, window, cx);
                self.answer_asks(chat, None, approve, window, cx);
            }
            Sure::Revoke { chat, link, primary } => {
                self.ask_manage(chat, Page::Links, window, cx);
                let Some(client) = client else {
                    if let Some(known) = self.known.get_mut(&chat) {
                        known.links.retain(|other| other.url != link);
                        known.revoked.push(link);
                    }
                    return;
                };
                self.act("Ссылка отозвана", Some(Page::Links), window, cx, async move {
                    if primary {
                        functions::replace_primary_chat_invite_link(chat, client).await?;
                    } else {
                        functions::revoke_chat_invite_link(chat, link, client).await?;
                    }
                    Ok(chat)
                });
            }
        }
    }
}
