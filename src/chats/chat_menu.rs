//! What can be done with a whole chat: the menu in the list and above the chat.

use crate::{
    app::rooms::room_item,
    kit::boxes::Dialog,
    telegram::model::{ALL, ARCHIVE, Chat, ChatKind},
    chats::secret::{Ask, State},
    kit::{lang::t, theme::c},
    ui::{Rustgram, title_height, TOP_BAR, menu_item, popup},
};
use gpui::{AnyElement, Context, Pixels, Point, div, prelude::*, px};
use tdlib_rs::functions;

/// The chat with messages from Telegram itself; it cannot be archived.
pub const SERVICE: i64 = 777000;

/// Whether the messages of a chat may be deleted: for the other person too,
/// and whether that is for the user to choose.
fn erasure(private: bool, own: bool, (alone, all): (bool, bool)) -> Option<(bool, bool)> {
    match (private, alone, all) {
        // In a group only the user's own copy is ever deleted from here.
        (false, alone, _) => alone.then_some((false, false)),
        (true, false, false) => None,
        (true, false, true) => Some((true, false)),
        (true, true, all) => Some((false, all && !own)),
    }
}

/// Filler::addInfo: the entry that shows a chat of this kind
pub fn info_words(kind: ChatKind) -> (&'static str, &'static str) {
    match kind {
        ChatKind::Private => ("menu_profile", t("lng_context_view_profile")),
        ChatKind::Group => ("menu_info", t("lng_context_view_group")),
        ChatKind::Channel => ("menu_info", t("lng_context_view_channel")),
    }
}

impl Rustgram {
    pub fn open_chat_menu(&mut self, chat: i64, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = None;
        self.profile_menu = None;
        self.folder_menu = None;
        self.global.menu = None;
        self.mute_forget();
        self.chat_menu = Some((chat, at));
        cx.notify();
    }

    pub fn render_chat_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, at) = self.chat_menu?;
        let chat = self.chat(id)?;
        let inner = self.mute_menu((id, None), at, scale, cx).or_else(|| self.tabs_look_menu(id, at, scale, cx));
        let inner = inner.or_else(|| self.found_menu(at, scale, cx));
        if inner.is_some() {
            return inner;
        }
        let (own, private) = (id == self.me, chat.kind == ChatKind::Private);
        let listed = !chat.lists.is_empty();
        let mut items = Vec::new();
        // addNewWindow: only for a row of the list, not for the menu above the chat
        if at.y > px(title_height() + TOP_BAR) {
            items.push(room_item("chat-window", scale).on_click(cx.listener(move |this, _, window, cx| {
                this.room_ask_chat(id, window, cx)
            })));
        }
        // addCreateTopic: not in the menu of a row of the list or of a tab
        let above = at.y <= px(title_height() + TOP_BAR);
        if above && chat.forum && chat.joined && !private {
            let line = div().absolute().left_0().right_0().bottom(px(-6.)).h(px(1.)).bg(c("menuSeparatorFg"));
            let words = t("lng_forum_create_topic");
            let item = menu_item("chat-new-topic", "menu_discussion", words, scale);
            items.push(item.mb(px(11.)).child(line).on_click(cx.listener(move |this, _, window, cx| {
                this.chat_menu = None;
                this.topic_ask(id, None, window, cx)
            })));
        }
        if own {
            let words = t("own_topics");
            let item = menu_item("chat-saved", "menu_saved_messages", words, scale);
            items.push(item.on_click(cx.listener(|this, _, window, cx| this.ask_saved(window, cx))));
        }
        if chat.forum && self.forums.open == Some(id) && self.topics_searched(id) {
            // addSearchTopics
            let words = t("lng_dlg_filter");
            let item = menu_item("chat-search-topics", "menu_search", words, scale);
            items.push(item.on_click(cx.listener(move |this, _, window, cx| {
                this.chat_menu = None;
                this.search_in_chat(id, window, cx);
            })));
        }
        // addViewAsMessages and addViewAsTopics. Tabs are both at once.
        if chat.forum && !self.forums.tabs.chats.contains(&id) {
            let listed = self.forums.open == Some(id);
            let (key, icon, label) = if listed {
                ("chat-whole", "menu_mode_messages", t("lng_forum_view_as_messages"))
            } else {
                ("chat-topics", "menu_mode_topics", t("lng_forum_view_as_topics"))
            };
            items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.view_as_topics(id, !listed, cx);
                    if listed {
                        this.open_whole(id, window, cx);
                    } else {
                        this.open(id, window, cx);
                    }
                    cx.notify();
                },
            )));
        }
        if self.translate_hidden(chat) {
            let words = t("lng_context_translate");
            items.push(menu_item("chat-translate", "menu_translate", words, scale).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.chat_menu = None;
                    this.translate_offer(id, true, cx)
                }),
            ));
        }
        let mut add = |key, icon, label, act: fn(&mut Self, i64, &mut Context<Self>)| {
            items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.chat_menu = None;
                    act(this, id, cx);
                    cx.notify();
                },
            )));
        };
        if self.search.read(cx).text().is_empty() && self.recent_chats().contains(&id) {
            let words = t("lng_recent_remove");
            add("chat-forget", "menu_remove", words, |this, id, cx| this.drop_recent(id, cx));
        }
        // An announcement that Telegram has put on top can be sent away.
        if matches!(chat.promo, Some(crate::telegram::model::Promo::News(_))) {
            let words = crate::kit::lang::t("lng_context_hide_psa");
            add("chat-hide-news", "menu_remove", words, |this, id, cx| this.hide_news_chat(id, cx));
        }
        let archived = chat.lists.contains_key(&ARCHIVE);
        if archived {
            add("chat-archive", "menu_unarchive", t("lng_archived_remove"), |this, id, cx| {
                this.archive_chat(id, false, cx)
            });
        } else if chat.lists.contains_key(&ALL) && !own && id != SERVICE {
            add("chat-archive", "menu_archive", t("lng_archived_add"), |this, id, cx| {
                this.archive_chat(id, true, cx)
            });
        }
        match chat.lists.get(&self.folder) {
            Some((_, true)) => add("chat-pin", "menu_unpin", t("lng_context_unpin_from_top"), |this, id, cx| {
                this.pin_chat(id, false, cx)
            }),
            Some((_, false)) => add("chat-pin", "menu_pin", t("lng_context_pin_msg"), |this, id, cx| {
                this.pin_chat(id, true, cx)
            }),
            None => {}
        }
        if listed && !archived {
            let words = t("own_folders");
            items.push(menu_item("chat-folder", "menu_add_to_folder", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.ask(Dialog::ToFolder { chat: id }, window, cx)
                }),
            ));
        }
        let mut add = |key, icon, label, act: fn(&mut Self, i64, &mut Context<Self>)| {
            items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.chat_menu = None;
                    act(this, id, cx);
                    cx.notify();
                },
            )));
        };
        if !own && (private || chat.joined) {
            if chat.muted {
                add("chat-mute", "menu_unmute", t("lng_context_unmute"), |this, id, cx| {
                    this.set_muted(id, false, cx)
                });
            } else {
                let look = if self.mute_silent((id, None)) { "menu_silent" } else { "menu_mute" };
                let words = t("own_mute_notifications");
                items.push(self.mute_item(menu_item("chat-mute", look, words, scale), (id, None), at, scale, cx));
            }
        }
        if self.linked_to(id).is_some() {
            let (icon, label) = match chat.kind {
                ChatKind::Channel => ("menu_discussion", t("lng_manage_discussion_group")),
                _ => ("menu_channel", t("lng_view_button_channel")),
            };
            items.push(menu_item("chat-linked", icon, label, scale).on_click(cx.listener(
                move |this, _, window, cx| this.open_linked(id, window, cx),
            )));
        }
        if self.letters.to(id).is_some() {
            let label = if chat.manages { t("lng_manage_monoforum") } else { t("own_message_the_channel") };
            items.push(menu_item("chat-letters", "menu_channel", label, scale).on_click(
                cx.listener(move |this, _, window, cx| this.write_channel(id, window, cx)),
            ));
        }
        if self.may_manage(id) {
            let label = match chat.kind {
                ChatKind::Channel => t("lng_manage_channel_title"),
                _ => t("lng_manage_group_title"),
            };
            items.push(menu_item("chat-manage", "menu_manage", label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.ask_manage(id, crate::groups::manage::Page::Main, window, cx)
                },
            )));
        }
        if self.has_stats(id) {
            let words = t("lng_stats_title");
            items.push(menu_item("chat-stats", "menu_stats", words, scale).on_click(
                cx.listener(move |this, _, window, cx| this.ask_stats(id, None, window, cx)),
            ));
        }
        if self.star_earns(id) {
            let words = t("lng_channel_earn_title");
            items.push(menu_item("chat-earn", "menu_earn", words, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.star_open_earn(id, window, cx)
                },
            )));
        }
        if !private && chat.joined && chat.power.calls && chat.room == 0 {
            let label = match chat.kind {
                ChatKind::Channel => t("lng_menu_start_group_call_channel"),
                _ => t("lng_menu_start_group_call"),
            };
            items.push(menu_item("chat-room", "menu_video_chat", label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.press_room_button(id, window, cx)
                },
            )));
        }
        if self.may_look(id) {
            let words = t("own_chat_theme");
            items.push(menu_item("chat-look", "menu_palette", words, scale).on_click(
                cx.listener(move |this, _, window, cx| this.ask_look(id, window, cx)),
            ));
        }
        let person = self.people.get(&chat.peer).filter(|_| private);
        // Telegram takes no polls for people, only for bots and for oneself.
        let polls = !private || own || person.is_some_and(|person| person.bot);
        if polls && self.selected == Some(id) && self.can_write() {
            let words = t("lng_polls_create");
            items.push(menu_item("chat-poll", "menu_create_poll", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.ask_poll(id, window, cx)
                }),
            ));
        }
        if self.selected == Some(id) && self.can_write() {
            let words = t("own_send_a_location");
            items.push(
                menu_item("chat-place", "chat_filled_location", words, scale)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.chat_menu = None;
                        this.ask_form(crate::settings::account::Step::Place { chat: id }, window, cx)
                    })),
            );
        }
        let mut add = |key, icon, label, act: fn(&mut Self, i64, &mut Context<Self>)| {
            items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.chat_menu = None;
                    act(this, id, cx);
                    cx.notify();
                },
            )));
        };
        let secret = chat.secret.as_ref().map(|secret| secret.state);
        if chat.is_unread() {
            add("chat-read", "menu_read", t("lng_context_mark_read"), Self::read_chat);
        } else if listed {
            add("chat-read", "menu_unread", t("lng_context_mark_unread"), |this, id, cx| {
                this.mark_chat(id, true, cx)
            });
        }
        // Small groups have no levels.
        if !private && chat.joined && (self.td.is_none() || id < crate::telegram::td::CHANNELS) {
            let words = if chat.kind == ChatKind::Channel { t("lng_boost_channel_button") } else { t("lng_boost_group_button") };
            items.push(menu_item("chat-boost", "menu_boosts", words, scale).on_click(
                cx.listener(move |this, _, window, cx| this.ask_boosts(id, window, cx)),
            ));
            if chat.manages {
                let words = t("lng_boosts_title");
                items.push(menu_item("chat-boosters", "menu_stats", words, scale).on_click(
                    cx.listener(move |this, _, window, cx| this.boost_overview(id, window, cx)),
                ));
            }
        }
        if person.is_some_and(|person| person.contact && !person.bot) {
            let user = chat.peer;
            let words = t("lng_contact_add_notes");
            items.push(menu_item("chat-note", "menu_edit", words, scale).on_click(
                cx.listener(move |this, _, window, cx| this.ask_note(user, window, cx)),
            ));
        }
        let may_unpin = private || chat.manages || chat.power.owner;
        if may_unpin && self.pin_count(id) > 1 {
            let words = t("own_unpin_all_messages");
            items.push(menu_item("chat-unpin-all", "menu_unpin", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.ask(Dialog::Sure(crate::groups::manage::Sure::UnpinAll { chat: id }), window, cx)
                }),
            ));
        }
        if self.may_export(id) {
            let words = t("own_export_chat_history");
            items.push(menu_item("chat-export", "menu_export", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.export_ask(crate::export::What::Chat { chat: id, topic: None }, window, cx)
                }),
            ));
        }
        let mut add = |key, icon, label, act: fn(&mut Self, i64, &mut Context<Self>)| {
            items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.chat_menu = None;
                    act(this, id, cx);
                    cx.notify();
                },
            )));
        };
        let (look, words) = info_words(chat.kind);
        add("chat-profile", look, words, |this, id, cx| {
            this.open_profile(id, cx)
        });
        let mut offer = |key, icon, label, ask: Ask| {
            items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                move |this, _, window, cx| this.ask_secret(ask, window, cx),
            )));
        };
        match secret {
            None if private && self.may_be_secret(chat.peer) => {
                let ask = Ask::Start { user: chat.peer };
                offer("chat-secret", "menu_lock", t("own_start_a_secret_chat"), ask);
            }
            Some(state) => {
                offer("chat-key", "menu_lock", t("own_encryption_key"), Ask::Key { chat: id });
                if state == State::Ready {
                    offer("chat-timer", "menu_timer", t("own_self_destruct_timer"), Ask::Timer { chat: id });
                }
                if state != State::Closed {
                    let label = t("own_end_the_secret_chat");
                    offer("chat-end", "menu_block", label, Ask::End { chat: id });
                }
            }
            None => {}
        }
        items.extend(self.block_stranger(chat, scale, cx));
        if let Some((revoke, choice)) = erasure(private, own, chat.erase).filter(|_| listed) {
            let mut erase = |key, icon, label, remove: bool| {
                items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                    move |this, _, window, cx| {
                        this.ask(Dialog::Erase { chat: id, remove, revoke, choice }, window, cx)
                    },
                )));
            };
            erase("chat-clear", "menu_clear", t("lng_profile_clear_history"), false);
            if private || !chat.joined {
                erase("chat-delete", "menu_delete", t("lng_profile_delete_conversation"), true);
            }
        }
        // «Select» of the chats begins with this one, where the list is in sight.
        if self.chat_list.drawn.get() && self.may_choose_here(id, cx) {
            let words = t("lng_dialogs_select");
            items.push(menu_item("chat-choose", "menu_select", words, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.chat_menu = None;
                    this.choose_chat(id, false, window, cx);
                },
            )));
        }
        if !private && chat.joined && listed {
            let label =
                if chat.kind == ChatKind::Channel { t("lng_profile_leave_channel") } else { t("lng_profile_leave_group") };
            items.push(menu_item("chat-leave", "menu_leave", label, scale).on_click(cx.listener(
                move |this, _, window, cx| this.ask(Dialog::Leave { chat: id }, window, cx),
            )));
        }
        items.extend(self.tabs_look_item(id, at, scale, cx));
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.chat_menu = None;
                cx.notify();
            }),
        ))
    }

    /// DeleteAndLeaveHandler: what the user is asked before a chat goes from
    /// the lists for good. Nothing if it cannot be deleted from here.
    pub fn deletion(&self, id: i64) -> Option<Dialog> {
        let chat = self.chat(id)?;
        if chat.kind != ChatKind::Private && chat.joined {
            return Some(Dialog::Leave { chat: id });
        }
        self.erasing(id, true)
    }

    /// The question before the messages of a chat are deleted, and with
    /// `remove` the chat itself
    pub fn erasing(&self, id: i64, remove: bool) -> Option<Dialog> {
        let chat = self.chat(id)?;
        let (revoke, choice) = erasure(chat.kind == ChatKind::Private, id == self.me, chat.erase)?;
        Some(Dialog::Erase { chat: id, remove, revoke, choice })
    }

    pub fn archive_chat(&mut self, id: i64, archive: bool, cx: &mut Context<Self>) {
        // Its row folds up.
        self.chat_list.moving.send(id);
        let (from, to) = if archive { (ALL, ARCHIVE) } else { (ARCHIVE, ALL) };
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::add_chat_to_list(id, crate::telegram::td::list_of(to), client);
            self.attempt(t("own_could_not_move_the_chat"), cx, request);
        } else if let Some(chat) = self.chat_mut(id)
            && let Some(place) = chat.lists.remove(&from)
        {
            chat.lists.insert(to, place);
        }
        let text = if archive { t("own_the_chat_is_moved") } else { t("own_the_chat_is_back") };
        self.notify_user(text.into(), cx);
    }

    pub fn pin_chat(&mut self, id: i64, pinned: bool, cx: &mut Context<Self>) {
        let folder = self.folder;
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let list = crate::telegram::td::list_of(folder);
            let request = functions::toggle_chat_is_pinned(list, id, pinned, client);
            let failed = if pinned {
                t("own_could_not_pin_the")
            } else {
                t("own_could_not_unpin_the")
            };
            self.attempt(failed, cx, request);
            return;
        }
        let kind = crate::premium::limits::Kind::pins(folder);
        if pinned && !self.premium_room(kind, self.pinned_here().len()) {
            return self.premium_limit(kind, cx);
        }
        let top = self.chats.iter().filter_map(|chat| Some(chat.lists.get(&folder)?.0)).max();
        if let Some(chat) = self.chat_mut(id) {
            let date = chat.last.as_ref().map_or(1, |message| message.date);
            let order = if pinned { top.unwrap_or(0).max(1 << 40) + 1 } else { date };
            chat.place(folder, order, pinned);
        }
    }

    /// The mark that the user puts on a chat to come back to it.
    pub fn mark_chat(&mut self, id: i64, marked: bool, cx: &mut Context<Self>) {
        if self.chat(id).is_none_or(|chat| chat.marked == marked) {
            return;
        }
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::toggle_chat_is_marked_as_unread(id, marked, client);
            self.attempt(t("own_could_not_change_the_mark"), cx, request);
        } else if let Some(chat) = self.chat_mut(id) {
            chat.marked = marked;
        }
    }

    pub fn read_chat(&mut self, id: i64, cx: &mut Context<Self>) {
        self.mark_chat(id, false, cx);
        let Some(chat) = self.chat_mut(id) else { return };
        let last = chat.last.as_ref().map(|message| message.id).filter(|_| chat.unread > 0);
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            if let Some(last) = last {
                let request = functions::view_messages(id, vec![last], None, true, client);
                self.attempt(t("own_could_not_mark_as"), cx, request);
            }
        } else if let Some(chat) = self.chat_mut(id) {
            chat.unread = 0;
        }
    }

    /// Deletes the messages of a chat, and with `remove` the chat itself.
    pub fn erase_chat(&mut self, id: i64, remove: bool, revoke: bool, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(chat) = self.chat_mut(id) {
                chat.messages.clear();
                (chat.last, chat.unread) = (None, 0);
            }
            if remove {
                self.forget_chat(id, cx);
            } else if self.selected == Some(id) {
                self.rebuild();
            }
            return;
        };
        let secret = self.chat(id).and_then(|chat| chat.secret.as_ref());
        let secret = secret.filter(|s| remove && s.state != State::Closed).map(|s| s.id);
        cx.spawn(async move |this, cx| {
            if let Some(secret) = secret {
                let _ = functions::close_secret_chat(secret, client).await;
            }
            let done = functions::delete_chat_history(id, remove, revoke, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) if remove => this.forget_chat(id, cx),
                Ok(()) => {}
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(t("own_could_not_delete_the").into(), cx);
                }
            });
        })
        .detach();
    }

    pub fn quit_chat(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.forget_chat(id, cx);
            return;
        };
        // Small groups stay in the list until they are deleted from it.
        let small = id > -1_000_000_000_000;
        cx.spawn(async move |this, cx| {
            let mut done = functions::leave_chat(id, client).await;
            if small && done.is_ok() {
                done = functions::delete_chat_history(id, true, false, client).await;
            }
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.forget_chat(id, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(t("own_could_not_leave_the").into(), cx);
                }
            });
        })
        .detach();
    }

    /// The chat is gone from the lists, so it should not stay open either.
    pub fn forget_chat(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.td.is_none()
            && let Some(chat) = self.chat_mut(id)
        {
            chat.lists.clear();
        }
        self.drop_draft(id, cx);
        self.sections.forget_chat(id);
        if self.selected == Some(id) {
            self.leave_chat(cx);
        }
        cx.notify();
    }
}

impl Chat {
    /// Whether it has something new or was marked by the user.
    pub fn is_unread(&self) -> bool {
        self.unread > 0 || self.marked
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nobody_else_loses_messages_unasked() {
        // The choice is offered, but not made.
        assert_eq!(erasure(true, false, (true, true)), Some((false, true)));
        assert_eq!(erasure(true, false, (true, false)), Some((false, false)));
        assert_eq!(erasure(true, true, (true, true)), Some((false, false)));
        assert_eq!(erasure(true, true, (false, true)), Some((true, false)));
        assert_eq!(erasure(true, false, (false, false)), None);
        // An owner of a group could delete it for all, but not from here.
        assert_eq!(erasure(false, false, (true, true)), Some((false, false)));
        assert_eq!(erasure(false, false, (false, true)), None);
    }

    #[test]
    fn a_mark_counts_as_unread() {
        let mut chat = Chat::new(1, ChatKind::Private, "Аня");
        assert!(!chat.is_unread());
        chat.marked = true;
        assert!(chat.is_unread());
    }
}
