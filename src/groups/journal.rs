//! What admins see and set beside the usual: the recent actions in a group,
//! who sees the old messages, which reactions there are. Also in whose name
//! the user writes to a group.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::input::{InputEvent, TextInput},
    groups::manage::{Known, Manage, Page, mark},
    telegram::model::{self, ChatKind},
    settings::window::toggle,
    telegram::td::{CHANNELS, content_text},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    Context, Div, Entity, Focusable, FontWeight, Stateful, Window, div, prelude::*, px,
};
use tdlib_rs::{
    enums::{
        ChatAvailableReactions, ChatEventAction as Action, ChatEvents, ChatMemberStatus as Status,
        ChatMessageSenders, MessageSender, ReactionType,
    },
    functions, types,
};

/// How many actions are asked for at once
const PART: i32 = 50;

/// Reactions that everybody has, in Telegram's spelling
const REACTIONS: [&str; 32] = [
    "👍", "👎", "❤", "🔥", "🥰", "👏", "😁", "🤔", "🤯", "😱", "🤬", "😢", "🎉", "🤩", "🤮", "💩",
    "🙏", "👌", "🕊", "🤡", "🥱", "🥴", "😍", "🐳", "🌚", "🌭", "💯", "🤣", "⚡", "🍌", "🏆", "💔",
];

/// Which reactions a chat allows
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Allowed {
    #[default]
    All,
    Some(Vec<String>),
}

/// Settings of a group that few admins need
#[derive(Clone, Default)]
pub struct Extra {
    /// The other half of a channel and its group, or zero
    pub linked: i64,
    /// Whether new members see older messages
    history: bool,
    hidden: bool,
    may_hide: bool,
    /// Whether Telegram removes spam more eagerly
    spam: bool,
    may_spam: bool,
    /// The sticker set of the group, or zero
    pub stickers: i64,
    may_stickers: bool,
    /// Whether one has to join to comment
    pub members: bool,
    /// Whether readers may write to the channel
    letters: bool,
    /// Whether nothing can be copied or forwarded
    protected: bool,
    reactions: Allowed,
    /// Emoji of the owner's own among the allowed reactions, which are kept
    own: Vec<ReactionType>,
    /// How many reactions a message may have
    most: i32,
}

impl Extra {
    pub fn read(&mut self, chat: &types::Chat) {
        self.protected = chat.has_protected_content;
        match &chat.available_reactions {
            ChatAvailableReactions::All(all) => {
                (self.reactions, self.most) = (Allowed::All, all.max_reaction_count)
            }
            ChatAvailableReactions::Some(some) => {
                let mut plain = Vec::new();
                for reaction in &some.reactions {
                    match reaction {
                        ReactionType::Emoji(emoji) => plain.push(emoji.emoji.clone()),
                        other => self.own.push(other.clone()),
                    }
                }
                (self.reactions, self.most) = (Allowed::Some(plain), some.max_reaction_count);
            }
        }
    }

    pub fn read_full(&mut self, full: &types::SupergroupFullInfo) {
        self.linked = full.linked_chat_id;
        self.history = full.is_all_history_available;
        self.hidden = full.has_hidden_members;
        self.may_hide = full.can_hide_members;
        self.letters = full.direct_messages_chat_id != 0;
        self.spam = full.has_aggressive_anti_spam_enabled;
        (self.stickers, self.may_stickers) = (full.sticker_set_id, full.can_set_sticker_set);
        self.may_spam = full.can_toggle_aggressive_anti_spam;
    }

    pub fn allowed(&self) -> Allowed {
        self.reactions.clone()
    }

    fn reactions_word(&self) -> String {
        match &self.reactions {
            Allowed::All => "Все".into(),
            Allowed::Some(some) if some.len() + self.own.len() == 0 => "Выключены".into(),
            Allowed::Some(some) => (some.len() + self.own.len()).to_string(),
        }
    }
}

#[derive(Clone, Copy)]
enum Flag {
    History,
    Hidden,
    Protected,
    Spam,
    Members,
    Letters,
}

/// Something that was done in a group
#[derive(Clone, Debug, PartialEq)]
struct Deed {
    id: i64,
    date: i64,
    who: i64,
    text: String,
}

#[derive(Clone)]
pub struct Journal {
    chat: i64,
    find: Entity<TextInput>,
    /// Nothing until Telegram has answered
    deeds: Option<Vec<Deed>>,
    /// Whether there is nothing older
    end: bool,
    busy: bool,
    number: u64,
}

/// In whose name one can write to a group
#[derive(Clone, Default)]
pub struct Speakers {
    /// Zero until it is known
    now: i64,
    /// With whether it needs Premium
    all: Vec<(i64, bool)>,
}

fn id_of(sender: &MessageSender) -> i64 {
    match sender {
        MessageSender::User(user) => user.user_id,
        MessageSender::Chat(chat) => chat.chat_id,
    }
}

fn sender(id: i64) -> MessageSender {
    if id > 0 {
        MessageSender::User(types::MessageSenderUser { user_id: id })
    } else {
        MessageSender::Chat(types::MessageSenderChat { chat_id: id })
    }
}

fn cut(text: &str) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(160) {
        Some((at, _)) => format!("{}...", &line[..at]),
        None => line,
    }
}

/// What was done, in words that follow a name.
fn words(action: &Action, name: &dyn Fn(i64) -> String) -> String {
    let quoted = |message: &types::Message| match cut(&content_text(&message.content)) {
        text if text.is_empty() => "сообщение".to_string(),
        text => format!("«{text}»"),
    };
    let switched = |on: bool, what: &str| {
        format!("{} {what}", if on { "включает" } else { "выключает" })
    };
    let changed = |what: &str, new: &str| match new {
        "" => format!("убирает {what}"),
        new => format!("меняет {what}: «{}»", cut(new)),
    };
    let topic = |topic: &types::ForumTopicInfo| format!("тему «{}»", cut(&topic.name));
    match action {
        Action::ChatEventMessageEdited(e) => {
            let old = quoted(&e.old_message);
            format!("правит сообщение. Было: {old}. Стало: {}", quoted(&e.new_message))
        }
        Action::ChatEventMessageDeleted(e) => {
            let author = name(id_of(&e.message.sender_id));
            format!("удаляет сообщение от {author}: {}", quoted(&e.message))
        }
        Action::ChatEventMessagePinned(e) => format!("закрепляет {}", quoted(&e.message)),
        Action::ChatEventMessageUnpinned(e) => format!("открепляет {}", quoted(&e.message)),
        Action::ChatEventPollStopped(e) => format!("останавливает опрос {}", quoted(&e.message)),
        Action::ChatEventMemberJoined => "вступает".into(),
        Action::ChatEventMemberJoinedByInviteLink(_) => "вступает по ссылке".into(),
        Action::ChatEventMemberJoinedByRequest(e) => {
            format!("вступает по заявке, её принимает {}", name(e.approver_user_id))
        }
        Action::ChatEventMemberInvited(e) => format!("добавляет: {}", name(e.user_id)),
        Action::ChatEventMemberLeft => "выходит".into(),
        Action::ChatEventMemberPromoted(e) => {
            let admin = |status: &Status| {
                matches!(status, Status::Administrator(_) | Status::Creator(_))
            };
            let what = match (admin(&e.old_status), admin(&e.new_status)) {
                (false, true) => "назначает админом",
                (true, false) => "снимает с админов",
                _ => "меняет права админа",
            };
            format!("{what}: {}", name(e.user_id))
        }
        Action::ChatEventMemberRestricted(e) => {
            let what = match (&e.old_status, &e.new_status) {
                (_, Status::Banned(_)) => "блокирует",
                (Status::Banned(_), _) => "разблокирует",
                (_, Status::Restricted(_)) => "ограничивает",
                _ => "снимает ограничения",
            };
            format!("{what}: {}", name(id_of(&e.member_id)))
        }
        Action::ChatEventAvailableReactionsChanged(_) => "меняет набор реакций".into(),
        Action::ChatEventDescriptionChanged(e) => changed("описание", &e.new_description),
        Action::ChatEventTitleChanged(e) => changed("название", &e.new_title),
        Action::ChatEventUsernameChanged(e) => changed("публичную ссылку", &e.new_username),
        Action::ChatEventLinkedChatChanged(e) if e.new_linked_chat_id == 0 => {
            "отвязывает чат обсуждений".into()
        }
        Action::ChatEventLinkedChatChanged(e) => {
            format!("привязывает чат обсуждений: {}", name(e.new_linked_chat_id))
        }
        Action::ChatEventMessageAutoDeleteTimeChanged(e) => {
            let time = crate::chats::secret::timer_name(e.new_message_auto_delete_time);
            format!("меняет автоудаление: {}", time.to_lowercase())
        }
        Action::ChatEventPermissionsChanged(_) => "меняет разрешения участников".into(),
        Action::ChatEventPhotoChanged(e) if e.new_photo.is_none() => "удаляет фото".into(),
        Action::ChatEventPhotoChanged(_) => "меняет фото".into(),
        Action::ChatEventSlowModeDelayChanged(e) => match e.new_slow_mode_delay {
            0 => "выключает медленный режим".into(),
            delay => format!("включает медленный режим: {delay} с"),
        },
        Action::ChatEventHasProtectedContentToggled(e) => {
            switched(e.has_protected_content, "запрет копирования")
        }
        Action::ChatEventInvitesToggled(e) => {
            switched(e.can_invite_users, "приглашения от участников")
        }
        Action::ChatEventIsAllHistoryAvailableToggled(e) => {
            switched(e.is_all_history_available, "историю для новых участников")
        }
        Action::ChatEventHasAggressiveAntiSpamEnabledToggled(e) => {
            switched(e.has_aggressive_anti_spam_enabled, "защиту от спама")
        }
        Action::ChatEventSignMessagesToggled(e) => switched(e.sign_messages, "подписи к записям"),
        Action::ChatEventIsForumToggled(e) => switched(e.is_forum, "темы"),
        Action::ChatEventInviteLinkEdited(_) => "меняет пригласительную ссылку".into(),
        Action::ChatEventInviteLinkRevoked(_) => "отзывает пригласительную ссылку".into(),
        Action::ChatEventInviteLinkDeleted(_) => "удаляет пригласительную ссылку".into(),
        Action::ChatEventVideoChatCreated(_) => "начинает видеочат".into(),
        Action::ChatEventVideoChatEnded(_) => "завершает видеочат".into(),
        Action::ChatEventForumTopicCreated(e) => format!("создаёт {}", topic(&e.topic_info)),
        Action::ChatEventForumTopicEdited(e) => format!("меняет {}", topic(&e.new_topic_info)),
        Action::ChatEventForumTopicDeleted(e) => format!("удаляет {}", topic(&e.topic_info)),
        Action::ChatEventForumTopicToggleIsClosed(e) => {
            let what = if e.topic_info.is_closed { "закрывает" } else { "открывает" };
            format!("{what} {}", topic(&e.topic_info))
        }
        _ => "меняет настройки".into(),
    }
}

impl Rustgram {
    // Recent actions

    fn journal(&mut self) -> Option<&mut Journal> {
        match &mut self.dialog {
            Some(Dialog::Journal(journal)) => Some(journal),
            _ => None,
        }
    }

    pub fn ask_journal(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| TextInput::new("Поиск по действиям", cx));
        cx.subscribe(&find, |this, _, event, cx| {
            if matches!(event, InputEvent::Submitted) {
                if let Some(journal) = this.journal() {
                    (journal.deeds, journal.end, journal.busy) = (None, false, false);
                    journal.number += 1;
                }
                this.load_journal(cx);
            }
        })
        .detach();
        let focus = find.focus_handle(cx);
        let journal = Journal { chat, find, deeds: None, end: false, busy: false, number: 0 };
        self.ask(Dialog::Journal(journal), window, cx);
        window.focus(&focus, cx);
        self.load_journal(cx);
    }

    /// The next part of the actions, from the newest
    pub fn load_journal(&mut self, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        let me = self.me;
        let Some(journal) = self.journal().filter(|journal| !journal.busy && !journal.end) else {
            return;
        };
        let Some(client) = client else {
            let query = journal.find.read(cx).text().trim().to_lowercase();
            let now = model::now();
            let deed = |id: i64, who, text: &str| Deed {
                id,
                date: now - id * 5000,
                who,
                text: text.into(),
            };
            let mut deeds = vec![
                deed(1, me, "закрепляет «Опоздаю минут на двадцать, начинайте без меня»"),
                deed(2, 21, "правит сообщение. Было: «в семь». Стало: «в восемь»"),
                deed(3, 33, "вступает по ссылке"),
                deed(4, me, "включает медленный режим: 10 с"),
            ];
            deeds.retain(|deed| deed.text.to_lowercase().contains(&query));
            (journal.deeds, journal.end) = (Some(deeds), true);
            cx.notify();
            return;
        };
        journal.busy = true;
        let (chat, number) = (journal.chat, journal.number);
        let query = journal.find.read(cx).text().trim().to_string();
        let from = journal.deeds.iter().flatten().last().map_or(0, |deed| deed.id);
        cx.spawn(async move |this, cx| {
            let found =
                functions::get_chat_event_log(chat, query, from, PART, None, Vec::new(), client)
                    .await;
            let _ = this.update(cx, |this, cx| {
                let found = match found {
                    Ok(ChatEvents::ChatEvents(found)) => found.events,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(format!("Не получилось: {}", error.message), cx);
                        Vec::new()
                    }
                };
                let name = |id: i64| match this.name_seen(id) {
                    name if name.is_empty() => "участник".to_string(),
                    name => name,
                };
                let new: Vec<Deed> = found
                    .iter()
                    .map(|event| Deed {
                        id: event.id,
                        date: event.date as i64,
                        who: id_of(&event.member_id),
                        text: words(&event.action, &name),
                    })
                    .collect();
                if let Some(journal) = this.journal().filter(|journal| journal.number == number) {
                    journal.busy = false;
                    journal.end = new.is_empty();
                    journal.deeds.get_or_insert_default().extend(new);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    pub fn journal_box(&self, journal: &Journal, cx: &mut Context<Self>) -> (Div, &'static str) {
        let dim = c("windowSubTextFg");
        let deeds = journal.deeds.as_deref().unwrap_or_default();
        let empty = match &journal.deeds {
            None => Some("Загрузка..."),
            Some(deeds) if deeds.is_empty() => {
                Some("Ничего не найдено. Telegram хранит действия за последние 48 часов.")
            }
            _ => None,
        };
        let rows: Vec<_> = deeds
            .iter()
            .map(|deed| {
                let who = deed.who;
                let name = self.name_seen(who);
                let photo = self.people.get(&who).and_then(|person| self.files.get(&person.photo));
                div()
                    .id(("deed", deed.id as u64))
                    .flex()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(avatar(who, &name, photo, 32.).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .flex()
                                    .gap(px(8.))
                                    .child(
                                        div()
                                            .flex_1()
                                            .min_w_0()
                                            .truncate()
                                            .font_weight(FontWeight::SEMIBOLD)
                                            .child(emoji::text(&name)),
                                    )
                                    .child(
                                        div()
                                            .flex_none()
                                            .text_color(dim)
                                            .text_size(px(12.))
                                            .child(model::date_time(deed.date)),
                                    ),
                            )
                            .child(div().text_color(dim).child(emoji::text(&deed.text))),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_dialog(window, cx);
                        this.open_profile(who, cx);
                    }))
            })
            .collect();
        let body = div()
            .child(
                div()
                    .mb(px(10.))
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .child(journal.find.clone()),
            )
            .child(
                div()
                    .id("journal")
                    .mx(px(-24.))
                    .h(px(380.))
                    .overflow_y_scroll()
                    .children(empty.map(|text| div().px(px(24.)).text_color(dim).child(text)))
                    .children(rows),
            );
        let more = !journal.end && !journal.busy && journal.deeds.is_some();
        (body, if more { "Показать ещё" } else { "" })
    }

    // Rare settings of a group

    /// The rows for the box of a group
    pub fn extra_rows(
        &self,
        chat: i64,
        known: Option<&Known>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let (Some(found), Some(known)) = (self.chat(chat), known) else { return Vec::new() };
        let (power, extra) = (found.power, &known.extra);
        let group = found.kind == ChatKind::Group;
        let large = self.td.is_none() || chat < CHANNELS;
        let mut rows = Vec::new();
        if (power.info || power.ban || power.promote) && large {
            rows.push(
                crate::settings::window::row("Недавние действия", "Недавние действия", String::new())
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_journal(chat, window, cx)
                    })),
            );
        }
        if power.info {
            rows.push(
                crate::settings::window::row("Реакции", "Реакции", extra.reactions_word()).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.ask_manage(chat, Page::Reactions, window, cx)
                    }),
                ),
            );
        }
        if power.info && group && (extra.may_stickers || self.td.is_none()) {
            let word = self.group_set_word(chat);
            rows.push(crate::settings::window::row("group-set", "Стикеры группы", word).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.ask_manage(chat, Page::Stickers, window, cx)
                }),
            ));
        }
        let mut flag = |id, label, on: bool, flag: Flag| {
            rows.push(toggle(id, label, on).on_click(cx.listener(move |this, _, window, cx| {
                this.set_extra(chat, flag, !on, window, cx)
            })));
        };
        // In a public group everybody sees everything anyway.
        if power.info && group && large && self.public_link(chat).is_empty() {
            flag("extra-history", "Старые сообщения для новых", extra.history, Flag::History);
        }
        if power.ban && group && extra.may_hide {
            flag("extra-hidden", "Скрыть список участников", extra.hidden, Flag::Hidden);
        }
        if power.ban && group && extra.may_spam {
            flag("extra-spam", "Усиленная защита от спама", extra.spam, Flag::Spam);
        }
        if power.info && group && extra.linked != 0 {
            flag("extra-members", "Писать могут только участники", extra.members, Flag::Members);
        }
        if power.owner && !group {
            flag("extra-letters", "Сообщения каналу", extra.letters, Flag::Letters);
        }
        if power.owner {
            flag("extra-protected", "Запретить копирование", extra.protected, Flag::Protected);
        }
        rows
    }

    fn set_extra(
        &mut self,
        chat: i64,
        flag: Flag,
        on: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(extra) = self.known.get_mut(&chat).map(|known| &mut known.extra) {
                match flag {
                    Flag::History => extra.history = on,
                    Flag::Hidden => extra.hidden = on,
                    Flag::Protected => extra.protected = on,
                    Flag::Spam => extra.spam = on,
                    Flag::Members => extra.members = on,
                    Flag::Letters => extra.letters = on,
                }
            }
            return cx.notify();
        };
        self.act("Сохранено", Some(Page::Main), window, cx, async move {
            let id = CHANNELS - chat;
            match flag {
                Flag::History => {
                    functions::toggle_supergroup_is_all_history_available(id, on, client).await?
                }
                Flag::Hidden => {
                    functions::toggle_supergroup_has_hidden_members(id, on, client).await?
                }
                Flag::Protected => {
                    functions::toggle_chat_has_protected_content(chat, on, client).await?
                }
                Flag::Spam => {
                    functions::toggle_supergroup_has_aggressive_anti_spam_enabled(id, on, client)
                        .await?
                }
                Flag::Letters => {
                    functions::set_chat_direct_messages_group(chat, on, 0, client).await?
                }
                Flag::Members => {
                    functions::toggle_supergroup_join_to_send_messages(id, on, client).await?
                }
            }
            Ok(chat)
        });
    }

    pub fn save_reactions(
        &mut self,
        chat: i64,
        allowed: Allowed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(extra) = self.known.get_mut(&chat).map(|known| &mut known.extra) else { return };
        let most = extra.most;
        let mut kept = extra.own.clone();
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            extra.reactions = allowed;
            return self.ask_manage(chat, Page::Main, window, cx);
        };
        let new = match allowed {
            Allowed::All => ChatAvailableReactions::All(types::ChatAvailableReactionsAll {
                max_reaction_count: most,
            }),
            Allowed::Some(some) => {
                if some.is_empty() {
                    kept.clear();
                }
                let plain = some
                    .into_iter()
                    .map(|emoji| ReactionType::Emoji(types::ReactionTypeEmoji { emoji }));
                ChatAvailableReactions::Some(types::ChatAvailableReactionsSome {
                    reactions: plain.chain(kept).collect(),
                    max_reaction_count: most,
                })
            }
        };
        self.act("Реакции сохранены", Some(Page::Main), window, cx, async move {
            functions::set_chat_available_reactions(chat, new, client).await?;
            Ok(chat)
        });
    }

    pub fn reactions_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let all = manage.reactions == Allowed::All;
        let head = toggle("reactions-all", "Все реакции", all).on_click(cx.listener(
            move |this, _, _, cx| {
                if let Some(manage) = this.manage() {
                    manage.reactions = match all {
                        true => Allowed::Some(REACTIONS[..7].iter().map(|r| r.to_string()).collect()),
                        false => Allowed::All,
                    };
                }
                cx.notify();
            },
        ));
        let body = div().child(div().mx(px(-24.)).child(head));
        let Allowed::Some(some) = &manage.reactions else { return body };
        // Also those that are allowed but not in the list here
        let more = some.iter().map(String::as_str).filter(|emoji| !REACTIONS.contains(emoji));
        let cells: Vec<_> = REACTIONS
            .into_iter()
            .chain(more)
            .map(|emoji| {
                let on = some.iter().any(|other| other == emoji);
                let name = emoji.to_string();
                div()
                    .id(gpui::SharedString::from(format!("allow-{emoji}")))
                    .size(px(34.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .text_size(px(20.))
                    .cursor_pointer()
                    .when(on, |el| el.bg(c("windowBgOver")))
                    .when(!on, |el| el.opacity(0.45))
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(emoji::text(emoji))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Allowed::Some(some)) =
                            this.manage().map(|manage| &mut manage.reactions)
                        {
                            match some.iter().position(|other| *other == name) {
                                Some(at) => drop(some.remove(at)),
                                None => some.push(name.clone()),
                            }
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let note = "Если не выбрать ни одной, реакции выключатся.";
        body.child(div().mt(px(8.)).flex().flex_wrap().children(cells))
            .child(div().mt(px(10.)).text_color(c("windowSubTextFg")).child(note))
    }

    // Writing in another name

    pub fn want_speakers(&mut self, chat: i64, cx: &mut Context<Self>) {
        let group = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Group);
        if !group {
            return;
        }
        let me = self.me;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if chat == 12 {
                let all = vec![(me, false), (101, false)];
                self.speakers.entry(chat).or_insert(Speakers { now: me, all });
            }
            return;
        };
        if chat >= CHANNELS {
            return;
        }
        cx.spawn(async move |this, cx| {
            let found = functions::get_chat_available_message_senders(chat, client).await;
            let Ok(ChatMessageSenders::ChatMessageSenders(found)) = found else { return };
            let now = match functions::get_chat(chat, client).await {
                Ok(tdlib_rs::enums::Chat::Chat(raw)) => {
                    raw.message_sender_id.as_ref().map_or(0, id_of)
                }
                Err(_) => 0,
            };
            let all = found.senders.iter().map(|one| (id_of(&one.sender), one.needs_premium));
            let speakers = Speakers { now, all: all.collect() };
            let _ = this.update(cx, |this, cx| {
                this.speakers.insert(chat, speakers);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn put_speaker(&mut self, chat: i64, now: Option<MessageSender>, cx: &mut Context<Self>) {
        if let Some(speakers) = self.speakers.get_mut(&chat) {
            speakers.now = now.as_ref().map_or(0, id_of);
            cx.notify();
        }
    }

    /// A name as others see it: the user is not «Избранное» here.
    pub fn name_seen(&self, id: i64) -> String {
        match self.people.get(&id) {
            Some(person) if !person.name.is_empty() => person.name.clone(),
            _ => self.chat_name(id),
        }
    }

    fn speaker_face(&self, id: i64, size: f32) -> Div {
        let photo = self.people.get(&id).and_then(|person| self.files.get(&person.photo));
        let photo = photo.or(self.chat(id).and_then(|chat| chat.photo.as_ref()));
        avatar(id, &self.name_seen(id), photo, size)
    }

    /// The face beside the message field, if there is a choice
    pub fn speaker_button(&self, chat: i64, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let speakers = self.speakers.get(&chat).filter(|speakers| speakers.all.len() > 1)?;
        let now = if speakers.now == 0 { self.me } else { speakers.now };
        let button = div()
            .id("speaker")
            .flex_none()
            .h(px(46.))
            .pl(px(10.))
            .flex()
            .items_center()
            .cursor_pointer()
            .child(self.speaker_face(now, 28.))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.ask(Dialog::Speaker { chat }, window, cx)
            }));
        Some(button)
    }

    pub fn speaker_box(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let Some(speakers) = self.speakers.get(&chat) else { return div() };
        let now = if speakers.now == 0 { self.me } else { speakers.now };
        let rows: Vec<_> = speakers
            .all
            .iter()
            .map(|&(id, premium)| {
                let about = match (id == self.me, premium) {
                    (true, _) => "личный аккаунт",
                    (_, true) => "нужен Telegram Premium",
                    _ if id == chat => "анонимный админ",
                    _ => "канал",
                };
                div()
                    .id(("speaker", id as u64))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(6.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(self.speaker_face(id, 36.).flex_none())
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&self.name_seen(id))),
                            )
                            .child(div().text_color(c("windowSubTextFg")).child(about)),
                    )
                    .when(id == now, |el| el.child(mark()))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if premium {
                            let text = "Писать от имени этого канала можно только с Premium";
                            return this.notify_user(text.into(), cx);
                        }
                        this.close_dialog(window, cx);
                        this.set_speaker(chat, id, cx);
                    }))
            })
            .collect();
        div().child(
            crate::kit::scroll::scrolled("speakers-scroll", div().id("speakers").mx(px(-24.)).max_h(px(380.)).overflow_y_scroll().children(rows), |bar| bar.solid().edges()),
        )
    }

    fn set_speaker(&mut self, chat: i64, id: i64, cx: &mut Context<Self>) {
        let Some(speakers) = self.speakers.get_mut(&chat) else { return };
        let old = std::mem::replace(&mut speakers.now, id);
        cx.notify();
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_chat_message_sender(chat, sender(id), client).await {
                eprintln!("TDLib: {} {}", error.code, error.message);
                let _ = this.update(cx, |this, cx| {
                    if let Some(speakers) = this.speakers.get_mut(&chat) {
                        speakers.now = old;
                    }
                    this.notify_user(format!("Не получилось: {}", error.message), cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn actions_have_words() {
        let name = |id: i64| format!("№{id}");
        let title = |new: &str| {
            Action::ChatEventTitleChanged(types::ChatEventTitleChanged {
                old_title: "Старое".into(),
                new_title: new.into(),
            })
        };
        assert_eq!(words(&title("Новое"), &name), "меняет название: «Новое»");
        let gone = types::ChatEventMemberRestricted {
            member_id: sender(7),
            old_status: Status::Member(Default::default()),
            new_status: Status::Banned(Default::default()),
        };
        assert_eq!(words(&Action::ChatEventMemberRestricted(gone), &name), "блокирует: №7");
        let slow = |delay| {
            Action::ChatEventSlowModeDelayChanged(types::ChatEventSlowModeDelayChanged {
                old_slow_mode_delay: 5,
                new_slow_mode_delay: delay,
            })
        };
        assert_eq!(words(&slow(0), &name), "выключает медленный режим");
        assert_eq!(words(&slow(30), &name), "включает медленный режим: 30 с");
    }

    #[test]
    fn long_text_is_cut_between_letters() {
        assert_eq!(cut(" а \n б "), "а б");
        let long = cut(&"я".repeat(500));
        assert_eq!(long.chars().count(), 163);
    }

    #[test]
    fn reactions_are_counted() {
        let mut extra = Extra::default();
        assert_eq!(extra.reactions_word(), "Все");
        extra.reactions = Allowed::Some(Vec::new());
        assert_eq!(extra.reactions_word(), "Выключены");
        extra.reactions = Allowed::Some(vec!["👍".into()]);
        assert_eq!(extra.reactions_word(), "1");
    }
}
