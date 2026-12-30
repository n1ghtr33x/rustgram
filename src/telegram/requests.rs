//! Talking to TDLib about buttons of bots, reactions, polls, comments, links
//! to chats and stories. `td` has the rest.

use crate::kit::lang::{say, t};
use crate::{
    bots::joining::Scope,
    kit::boxes::Dialog,
    telegram::model::{
        CustomEmoji, Mark,
        Button, ButtonLook, ChatKind, Clip, Keyboard, Media, MediaKind, Poll, PollChoice, Press,
        Reaction, ReactionKind, Message,
    },
    messages::rich::{Entity, Kind, Link},
    stories::story::{Stories, Story},
    telegram::td::{CHANNELS, blurred, photo_media, still_file},
    ui::{Rustgram, Thread},
};
use gpui::{AsyncWindowContext, Context, WeakEntity, Window};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{
        self, ButtonStyle, CallbackQueryPayload, ChatType, InlineKeyboardButtonType, InputMessageContent,
        InputMessageReplyTo, InternalLinkType, KeyboardButtonType, MessageTopic, PollType,
        ReactionType, ReplyMarkup, StickerFullType, Stickers, StoryContent, StoryList,
        TextEntityType, UserFullInfo,
    },
    functions, types,
};

pub fn forum_topic(id: i32) -> MessageTopic {
    MessageTopic::Forum(types::MessageTopicForum { forum_topic_id: id })
}

/// What is known about a group or channel, perhaps before its chat.
#[derive(Clone)]
pub struct Group {
    status: String,
    joined: bool,
    forum: bool,
    manages: bool,
    power: crate::groups::manage::Power,
}

impl Group {
    pub fn describe(&self, chat: &mut crate::telegram::model::Chat) {
        chat.status = self.status.clone();
        (chat.joined, chat.forum, chat.manages) = (self.joined, self.forum, self.manages);
        chat.power = self.power;
    }
}

/// Formatting by bytes instead of Telegram's UTF-16 units.
pub fn entities(text: &types::FormattedText) -> Vec<Entity> {
    // Byte offset of every unit; both halves of a pair point to the start.
    let mut bytes = Vec::with_capacity(text.text.len() + 1);
    for (at, ch) in text.text.char_indices() {
        bytes.extend(std::iter::repeat_n(at, ch.len_utf16()));
    }
    bytes.push(text.text.len());
    let byte = |unit: i32| bytes[(unit.max(0) as usize).min(bytes.len() - 1)];
    let convert = |entity: &types::TextEntity| {
        let range = byte(entity.offset)..byte(entity.offset.saturating_add(entity.length));
        let inside = text.text.get(range.clone()).filter(|inside| !inside.is_empty())?.to_string();
        let kind = match &entity.r#type {
            TextEntityType::Bold => Kind::Bold,
            TextEntityType::Italic => Kind::Italic,
            TextEntityType::Underline => Kind::Underline,
            TextEntityType::Strikethrough => Kind::Strike,
            TextEntityType::Spoiler => Kind::Spoiler,
            TextEntityType::Code => Kind::Code,
            TextEntityType::Pre => Kind::Pre(String::new()),
            TextEntityType::PreCode(code) => Kind::Pre(code.language.clone()),
            TextEntityType::BlockQuote => Kind::Quote(false),
            TextEntityType::ExpandableBlockQuote => Kind::Quote(true),
            TextEntityType::Url => Kind::Link(Link::Url(inside)),
            TextEntityType::TextUrl(link) => Kind::Link(Link::Hidden(link.url.clone())),
            TextEntityType::Mention => Kind::Link(Link::Mention(inside)),
            TextEntityType::MentionName(m) => Kind::Link(Link::User(m.user_id)),
            TextEntityType::Hashtag | TextEntityType::Cashtag => Kind::Link(Link::Tag(inside)),
            TextEntityType::BotCommand => Kind::Link(Link::Command(inside)),
            TextEntityType::EmailAddress => Kind::Link(Link::Email(inside)),
            TextEntityType::PhoneNumber | TextEntityType::BankCardNumber => {
                Kind::Link(Link::Phone(inside))
            }
            TextEntityType::CustomEmoji(custom) => Kind::Custom(custom.custom_emoji_id),
            TextEntityType::MediaTimestamp(moment) => {
                Kind::Link(Link::Time(moment.media_timestamp))
            }
        };
        Some(Entity { range, kind })
    };
    text.entities.iter().filter_map(convert).collect()
}

fn look(style: &ButtonStyle) -> ButtonLook {
    match style {
        ButtonStyle::Default => ButtonLook::Usual,
        ButtonStyle::Primary => ButtonLook::Primary,
        ButtonStyle::Danger => ButtonLook::Danger,
        ButtonStyle::Success => ButtonLook::Success,
    }
}

/// The buttons under a message.
pub fn buttons(markup: &Option<ReplyMarkup>) -> Vec<Vec<Button>> {
    let Some(ReplyMarkup::InlineKeyboard(keyboard)) = markup else { return Vec::new() };
    let button = |button: &types::InlineKeyboardButton| Button {
        text: button.text.clone(),
        look: look(&button.style),
        press: match &button.r#type {
            InlineKeyboardButtonType::Url(link) => Press::Url(link.url.clone()),
            InlineKeyboardButtonType::LoginUrl(link) => {
                Press::Login { url: link.url.clone(), button: link.id }
            }
            InlineKeyboardButtonType::Callback(call) => Press::Callback(call.data.clone()),
            InlineKeyboardButtonType::CopyText(copy) => Press::Copy(copy.text.clone()),
            InlineKeyboardButtonType::User(user) => Press::User(user.user_id),
            InlineKeyboardButtonType::WebApp(app) => Press::App(app.url.clone()),
            InlineKeyboardButtonType::CallbackWithPassword(call) => Press::Secret(call.data.clone()),
            InlineKeyboardButtonType::CallbackGame => Press::Game,
            InlineKeyboardButtonType::SwitchInline(inline) => Press::Inline {
                question: inline.query.clone(),
                to: match &inline.target_chat {
                    enums::TargetChat::Chosen(chosen) => Some(chosen.types.clone()),
                    _ => None,
                },
            },
            InlineKeyboardButtonType::Buy => Press::Buy,
        },
    };
    keyboard.rows.iter().map(|row| row.iter().map(button).collect()).collect()
}

fn keyboard(message: i64, markup: &Option<ReplyMarkup>) -> Option<Keyboard> {
    let shown = match markup {
        Some(ReplyMarkup::ShowKeyboard(shown)) => shown,
        Some(ReplyMarkup::ForceReply(asked)) => {
            let hint = asked.input_field_placeholder.clone();
            return Some(Keyboard { message, force: true, hint, ..Keyboard::default() });
        }
        _ => return None,
    };
    let button = |button: &types::KeyboardButton| Button {
        text: button.text.clone(),
        look: look(&button.style),
        press: match &button.r#type {
            KeyboardButtonType::Text => Press::Text(button.text.clone()),
            KeyboardButtonType::RequestPhoneNumber => Press::Phone,
            KeyboardButtonType::RequestLocation => Press::Place,
            KeyboardButtonType::RequestPoll(poll) => Press::Poll { quiz: poll.force_quiz },
            KeyboardButtonType::RequestUsers(ask) => {
                Press::Hand { button: ask.id, want: crate::bots::asks::Want::people(ask) }
            }
            KeyboardButtonType::RequestChat(ask) => {
                Press::Hand { button: ask.id, want: crate::bots::asks::Want::chat(ask) }
            }
            KeyboardButtonType::WebApp(app) => {
                Press::KeyboardApp { url: app.url.clone(), text: button.text.clone() }
            }
        },
    };
    let rows = shown.rows.iter().map(|row| row.iter().map(button).collect()).collect();
    Some(Keyboard {
        message,
        rows,
        one_time: shown.one_time,
        lasting: shown.is_persistent,
        tall: !shown.resize_keyboard,
        hint: shown.input_field_placeholder.clone(),
        ..Keyboard::default()
    })
}

pub fn reaction_kind(kind: &ReactionType) -> ReactionKind {
    match kind {
        ReactionType::Emoji(emoji) => ReactionKind::Emoji(emoji.emoji.clone()),
        ReactionType::CustomEmoji(custom) => ReactionKind::Custom(custom.custom_emoji_id),
        ReactionType::Paid => ReactionKind::Paid,
    }
}

pub fn reactions(info: &Option<types::MessageInteractionInfo>) -> Vec<Reaction> {
    let found = info.as_ref().and_then(|info| info.reactions.as_ref());
    let reaction = |reaction: &types::MessageReaction| Reaction {
        kind: reaction_kind(&reaction.r#type),
        count: reaction.total_count,
        chosen: reaction.is_chosen,
    };
    found.map(|found| found.reactions.iter().map(reaction).collect()).unwrap_or_default()
}

/// The number of comments when a post can have them.
pub fn comments(info: &Option<types::MessageInteractionInfo>) -> Option<i32> {
    Some(info.as_ref()?.reply_info.as_ref()?.reply_count)
}

pub fn thread_of(topic: &Option<MessageTopic>) -> i64 {
    match topic {
        Some(MessageTopic::Thread(thread)) => thread.message_thread_id,
        Some(MessageTopic::Forum(topic)) => topic.forum_topic_id as i64,
        Some(MessageTopic::SavedMessages(topic)) => topic.saved_messages_topic_id,
        Some(MessageTopic::DirectMessages(topic)) => topic.direct_messages_chat_topic_id,
        _ => 0,
    }
}

pub fn poll(poll: &types::Poll) -> Poll {
    let (multiple, quiz) = match &poll.r#type {
        PollType::Regular(kind) => (kind.allow_multiple_answers, None),
        PollType::Quiz(kind) => (false, Some(kind.correct_option_id)),
    };
    let choice = |option: &types::PollOption| PollChoice {
        text: option.text.text.clone(),
        votes: option.voter_count,
        percent: option.vote_percentage,
        chosen: option.is_chosen,
    };
    Poll {
        question: poll.question.text.clone(),
        options: poll.options.iter().map(choice).collect(),
        total: poll.total_voter_count,
        anonymous: poll.is_anonymous,
        closed: poll.is_closed,
        multiple,
        quiz,
    }
}

/// The reaction as a word in a line
pub fn reaction_text(kind: &ReactionType) -> String {
    match kind {
        ReactionType::Emoji(emoji) => emoji.emoji.clone(),
        ReactionType::Paid => "⭐".into(),
        // Its picture would have to be asked for.
        ReactionType::CustomEmoji(_) => String::new(),
    }
}

pub fn reaction_type(kind: ReactionKind) -> ReactionType {
    match kind {
        ReactionKind::Emoji(emoji) => ReactionType::Emoji(types::ReactionTypeEmoji { emoji }),
        ReactionKind::Custom(custom_emoji_id) => {
            ReactionType::CustomEmoji(types::ReactionTypeCustomEmoji { custom_emoji_id })
        }
        ReactionKind::Paid => ReactionType::Paid,
    }
}

/// A chat that was just found is announced by an update of its own, which may
/// be handled a little later than the answer.
pub async fn wait_for_chat(
    this: &WeakEntity<Rustgram>,
    id: i64,
    cx: &mut AsyncWindowContext,
) -> bool {
    for _ in 0..60 {
        match this.update(cx, |this, _| this.chat(id).is_some()) {
            Ok(true) => return true,
            Ok(false) => {}
            Err(_) => return false,
        }
        cx.background_executor().timer(Duration::from_millis(50)).await;
    }
    false
}

impl Rustgram {
    /// The group where a channel is discussed, or the channel of such a group.
    pub fn linked_to(&self, chat: i64) -> Option<i64> {
        self.linked.get(&chat).copied().filter(|linked| *linked != 0)
    }

    pub fn open_linked(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        if let Some(linked) = self.linked_to(chat) {
            self.section_forward();
            self.open_far(linked, window, cx);
        }
    }

    /// Opens a chat that may not be known yet.
    pub fn open_far(&mut self, linked: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client().filter(|_| self.chat(linked).is_none()) else {
            self.open_peer(linked, window, cx);
            return;
        };
        let way = self.sections.next;
        cx.spawn_in(window, async move |this, cx| {
            let known = functions::get_chat(linked, client).await.is_ok();
            let here = known && wait_for_chat(&this, linked, cx).await;
            let _ = this.update_in(cx, |this, window, cx| match here {
                true => {
                    this.sections.next = way;
                    this.open_peer(linked, window, cx)
                }
                false => this.notify_user(t("own_this_chat_is_not").into(), cx),
            });
        })
        .detach();
    }

    pub fn client(&self) -> Option<i32> {
        self.td.as_ref().map(|td| td.client)
    }

    pub fn message(&self, chat: i64, id: i64) -> Option<&Message> {
        let own = self.chat(chat)?.messages.iter().find(|m| m.id == id);
        own.or_else(|| self.log_message(id))
    }

    pub fn message_mut(&mut self, chat: i64, id: i64) -> Option<&mut Message> {
        self.chat_mut(chat)?.messages.iter_mut().find(|m| m.id == id)
    }

    /// Lets Telegram know which chat is in front of the user, or it would not
    /// send news of chats that the user has not joined.
    pub fn attend(&self, old: Option<i64>, new: Option<i64>, cx: &mut Context<Self>) {
        let Some(client) = self.client().filter(|_| old != new) else { return };
        cx.spawn(async move |_, _| {
            if let Some(new) = new {
                let _ = functions::open_chat(new, client).await;
            }
            if let Some(old) = old {
                let _ = functions::close_chat(old, client).await;
            }
        })
        .detach();
    }

    /// Sends a text to the open chat, not from the composer.
    pub fn send_plain(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        if self.td.is_some() {
            self.send_text(id, text.into(), None, false, cx);
        } else {
            self.add_demo_message(id, text, None, None, None);
        }
        cx.notify();
    }

    /// Stops the loading on a button, unless another one was pressed since.
    fn answered(&mut self, key: &(i64, i64, String), cx: &mut Context<Self>) {
        if self.waiting.as_ref() == Some(key) {
            self.waiting = None;
            cx.notify();
        }
    }

    /// What a bot answers to a pressed button
    pub fn bot_said(&mut self, answer: types::CallbackQueryAnswer, cx: &mut Context<Self>) {
        if !answer.url.is_empty() {
            self.dialog = Some(Dialog::Open(answer.url));
        } else if answer.show_alert && !answer.text.is_empty() {
            self.dialog = Some(Dialog::Alert(answer.text));
        } else if !answer.text.is_empty() {
            self.notify_user(answer.text, cx);
        }
    }

    pub fn call_back(&mut self, chat: i64, message: i64, data: String, cx: &mut Context<Self>) {
        let key = (chat, message, data.clone());
        if self.waiting.as_ref() == Some(&key) {
            return;
        }
        self.waiting = Some(key.clone());
        cx.notify();
        let Some(client) = self.client() else {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(Duration::from_secs(2)).await;
                let _ = this.update(cx, |this, cx| {
                    this.answered(&key, cx);
                    this.notify_user(t("own_the_bot_has_got").into(), cx);
                });
            })
            .detach();
            return;
        };
        let pressed = Instant::now();
        let payload = CallbackQueryPayload::Data(types::CallbackQueryPayloadData { data });
        cx.spawn(async move |this, cx| {
            let answer = functions::get_callback_query_answer(chat, message, payload, client).await;
            let _ = this.update(cx, |this, cx| {
                match answer {
                    Ok(enums::CallbackQueryAnswer::CallbackQueryAnswer(answer)) => {
                        this.bot_said(answer, cx)
                    }
                    // Many bots do their work and never confirm the click.
                    Err(error) if error.code == 502 => {}
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(t("own_the_bot_did_not").into(), cx);
                    }
                }
                cx.notify();
            });
            // A quick answer must not hide that the button was pressed.
            let rest = Duration::from_millis(400).saturating_sub(pressed.elapsed());
            cx.background_executor().timer(rest).await;
            let _ = this.update(cx, |this, cx| this.answered(&key, cx));
        })
        .detach();
    }

    pub fn send_reaction(
        &mut self,
        chat: i64,
        message: i64,
        kind: ReactionKind,
        add: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else { return };
        let kind = reaction_type(kind);
        self.attempt(t("own_the_reaction_was_not"), cx, async move {
            if add {
                functions::add_message_reaction(chat, message, kind, false, true, client).await
            } else {
                functions::remove_message_reaction(chat, message, kind, client).await
            }
        });
        cx.notify();
    }

    pub fn send_vote(
        &mut self,
        chat: i64,
        message: i64,
        options: Vec<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else { return };
        let options = options.into_iter().map(|option| option as i32).collect();
        let request = functions::set_poll_answer(chat, message, options, client);
        self.attempt(t("own_the_vote_was_not"), cx, request);
    }

    /// Finds the ordinary emoji that stand for custom ones in reactions.
    pub fn want_custom(&mut self, reactions: &[Reaction], cx: &mut Context<Self>) {
        let Some(td) = &mut self.td else { return };
        let client = td.client;
        let new: Vec<i64> = reactions
            .iter()
            .filter_map(|reaction| match reaction.kind {
                ReactionKind::Custom(id) => Some(id),
                _ => None,
            })
            .filter(|id| td.custom_asked.insert(*id))
            .collect();
        if new.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let Ok(Stickers::Stickers(found)) =
                functions::get_custom_emoji_stickers(new, client).await
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                for sticker in found.stickers {
                    let StickerFullType::CustomEmoji(kind) = &sticker.full_type else { continue };
                    // Those that take the colour of the text stay ordinary.
                    let media = (!kind.needs_repainting).then(|| {
                        this.fetch(&sticker.sticker, cx);
                        crate::telegram::td::sticker_items(std::slice::from_ref(&sticker)).remove(0).media()
                    });
                    let known = CustomEmoji { emoji: sticker.emoji.clone(), media };
                    Rc::make_mut(&mut this.custom).insert(kind.custom_emoji_id, known);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The same for the custom emoji in a message and in what it answers.
    pub fn want_message_emoji(&mut self, message: &Message, cx: &mut Context<Self>) {
        self.want_marks(&crate::telegram::model::marks(&message.entities), cx);
        self.want_effects(vec![message.effect], cx);
        if let Some(reply) = &message.reply {
            self.want_marks(&reply.custom, cx);
        }
    }

    /// The ring of sparks that belongs to a reaction.
    pub fn load_burst(&self, emoji: String, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let Ok(tdlib_rs::enums::EmojiReaction::EmojiReaction(found)) =
                functions::get_emoji_reaction(emoji.clone(), client).await
            else {
                return;
            };
            let Some(around) = found.around_animation else { return };
            let _ = this.update(cx, |this, cx| {
                let kind = ReactionKind::Emoji(emoji);
                if let Some(burst) = this.burst.as_mut().filter(|burst| burst.kind == kind) {
                    burst.around = Some(around.sticker.id);
                    this.motions.restart(around.sticker.id);
                    this.fetch(&around.sticker, cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn want_marks(&mut self, marks: &[Mark], cx: &mut Context<Self>) {
        let wanted: Vec<Reaction> = marks
            .iter()
            .map(|(_, id)| Reaction { kind: ReactionKind::Custom(*id), count: 0, chosen: false })
            .collect();
        for some in wanted.chunks(100) {
            self.want_custom(some, cx);
        }
    }

    /// The keyboard and the commands of a chat with a bot.
    pub fn load_bot(&mut self, id: i64, cx: &mut Context<Self>) {
        self.load_keyboard(id, cx);
        let Some(client) = self.client() else { return };
        self.want_group_commands(id, cx);
        self.want_bot_about(id, cx);
        let Some(user) = self.chat(id).filter(|c| c.commands.is_empty()).map(|c| c.peer) else {
            return;
        };
        if !self.people.get(&user).is_some_and(|person| person.bot) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let Ok(UserFullInfo::UserFullInfo(info)) =
                functions::get_user_full_info(user, client).await
            else {
                return;
            };
            let Some(bot) = info.bot_info else { return };
            let app = bot.menu_button.filter(|button| !button.url.is_empty());
            let commands = bot.commands;
            let _ = this.update(cx, |this, cx| {
                if let Some(chat) = this.chat_mut(id) {
                    chat.app = app.map(|app| (app.text, app.url));
                    chat.commands =
                        commands.into_iter().map(|c| (c.command, c.description)).collect();
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn load_keyboard(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return self.answer_bot(None, cx) };
        let Some(chat) = self.chat(id) else { return };
        let message = chat.keyboard_message;
        if message == 0 {
            return self.change_keyboard(id, None, None, cx);
        }
        let known = chat.keyboard.as_ref().is_some_and(|keyboard| keyboard.message == message);
        if known && chat.messages.iter().any(|there| there.id == message) {
            if self.selected == Some(id) && self.composer.read(cx).text().trim().is_empty() {
                self.answer_bot(None, cx);
            }
            return;
        }
        cx.spawn(async move |this, cx| {
            let Ok(enums::Message::Message(found)) =
                functions::get_message(id, message, client).await
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if this.chat(id).is_some_and(|chat| chat.keyboard_message == message) {
                    let new = keyboard(message, &found.reply_markup);
                    let found = crate::telegram::td::convert(&found, &this.chats, &this.people);
                    this.change_keyboard(id, new, Some(found), cx);
                }
            });
        })
        .detach();
    }

    /// The button that begins a chat with a bot.
    pub fn start_bot(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        let parameter = self.start_param.take().map(|(_, text)| text).unwrap_or_default();
        let (Some(client), Some(bot)) = (self.client(), self.chat(id).map(|chat| chat.peer)) else {
            self.send_plain("/start".into(), cx);
            return;
        };
        self.attempt(t("own_could_not_start_2"), cx, async move {
            functions::send_bot_start_message(bot, id, parameter, client).await.map(|_| ())
        });
        cx.notify();
    }

    pub fn join(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(client) = self.client() {
            self.attempt(t("own_could_not_join"), cx, functions::join_chat(id, client));
        }
    }

    pub fn join_by_link(&mut self, link: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn_in(window, async move |this, cx| {
            match functions::join_chat_by_invite_link(link, client).await {
                Ok(enums::Chat::Chat(chat)) => {
                    if wait_for_chat(&this, chat.id, cx).await {
                        let _ = this.update_in(cx, |this, window, cx| {
                            this.section_forward();
                            this.open(chat.id, window, cx)
                        });
                    }
                }
                Err(error) => {
                    let text = match error.message.as_str() {
                        "INVITE_REQUEST_SENT" => t("own_the_request_is_sent").to_string(),
                        message => say("own_could_not_join_2", &[("message", &message)]),
                    };
                    let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
                }
            }
        })
        .detach();
    }

    /// Opens a chat by its public name. `start` is for bots.
    pub fn open_public(
        &mut self,
        name: String,
        start: Option<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else {
            self.notify_user(say("own_in_the_example_cant", &[("name", &name)]), cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::search_public_chat(name.clone(), client).await;
            let Ok(enums::Chat::Chat(chat)) = found else {
                let text = say("own_could_not_find_2", &[("name", &name)]);
                let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
                return;
            };
            if !wait_for_chat(&this, chat.id, cx).await {
                return;
            }
            let _ = this.update_in(cx, |this, window, cx| match &chat.r#type {
                ChatType::Private(p) if !this.people.get(&p.user_id).is_some_and(|p| p.bot) => {
                    this.open_profile(chat.id, cx)
                }
                _ => {
                    let id = chat.id;
                    let open = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                        this.section_forward();
                        this.open(id, window, cx);
                        this.start_param = start.clone().map(|start| (id, start));
                    };
                    if this.selected == Some(id) || !this.record_first(window, cx, open.clone()) {
                        open(this, window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Follows a link to something inside Telegram. A hidden one has other
    /// words over it, so it opens no app of a bot without a question.
    pub fn open_telegram_link(&mut self, url: String, hidden: bool, window: &mut Window, cx: &mut Context<Self>) {
        if crate::messages::quick::is_outer(&url) {
            return;
        }
        let Some(client) = self.client() else { return self.open_demo_link(url, hidden, window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let kind = functions::get_internal_link_type(url.clone(), client).await;
            match kind {
                Ok(InternalLinkType::PublicChat(link))
                    if link.draft_text.is_empty() && !link.open_profile =>
                {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.open_public(link.chat_username, None, window, cx)
                    });
                }
                // The strip under its head offers to join.
                Ok(InternalLinkType::VideoChat(link)) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.open_public(link.chat_username, None, window, cx)
                    });
                }
                Ok(InternalLinkType::GroupCall(link)) => {
                    let link = types::InputGroupCallLink { link: link.invite_link };
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.ask_link_call(enums::InputGroupCall::Link(link), window, cx)
                    });
                }
                Ok(InternalLinkType::BotStart(link)) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.open_public(link.bot_username, Some(link.start_parameter), window, cx)
                    });
                }
                Ok(InternalLinkType::Message(link)) => {
                    let found = functions::get_message_link_info(link.url, client).await;
                    let (chat, message, topic) = match found {
                        Ok(enums::MessageLinkInfo::MessageLinkInfo(info)) if info.chat_id != 0 => {
                            let topic = thread_of(&info.topic_id);
                            (info.chat_id, info.message.map_or(0, |m| m.id), topic)
                        }
                        _ => {
                            let text = t("own_this_message_is_not_available").to_string();
                            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
                            return;
                        }
                    };
                    if !wait_for_chat(&this, chat, cx).await {
                        return;
                    }
                    let _ = this.update_in(cx, |this, window, cx| {
                        let forum = this.chat(chat).is_some_and(|chat| chat.forum);
                        this.section_forward();
                        match (message, forum) {
                            (0, true) if topic != 0 => {
                                this.open_topic(chat, topic as i32, 0, window, cx)
                            }
                            (0, _) => this.open(chat, window, cx),
                            _ => this.show_message(chat, message, window, cx),
                        }
                    });
                }
                Ok(InternalLinkType::WebApp(link)) => {
                    let (bot, name) = (link.bot_username, Some(link.web_app_short_name));
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.open_app_link(bot, name, link.start_parameter, hidden, window, cx)
                    });
                }
                Ok(InternalLinkType::MainWebApp(link)) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.open_app_link(link.bot_username, None, link.start_parameter, hidden, window, cx)
                    });
                }
                Ok(InternalLinkType::AttachmentMenuBot(link)) => {
                    crate::bots::menus::follow_menu_link(&this, *link, hidden, client, cx).await
                }
                // `startgroup` and `startchannel`
                Ok(InternalLinkType::BotStartInGroup(link)) => {
                    let scope = if link.administrator_rights.is_some() { Scope::Groups } else { Scope::All };
                    let wants = (scope, link.administrator_rights);
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.ask_add_named_bot(link.bot_username, link.start_parameter, wants, window, cx)
                    });
                }
                Ok(InternalLinkType::BotAddToChannel(link)) => {
                    let wants = (Scope::Channels, Some(link.administrator_rights));
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.ask_add_named_bot(link.bot_username, String::new(), wants, window, cx)
                    });
                }
                Ok(InternalLinkType::ChatFolderInvite(link)) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.follow_folder_link(link.invite_link, window, cx)
                    });
                }
                Ok(InternalLinkType::Proxy(link)) => {
                    let _ = this.update_in(cx, |this, window, cx| match link.proxy {
                        Some(proxy) => this.ask(Dialog::UseProxy(proxy), window, cx),
                        None => this.notify_user(t("own_the_link_to_the").into(), cx),
                    });
                }
                Ok(InternalLinkType::Invoice(link)) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.open_invoice(link.invoice_name, false, window, cx)
                    });
                }
                Ok(InternalLinkType::ChatInvite(link)) => {
                    let link = link.invite_link;
                    let info = functions::check_chat_invite_link(link.clone(), client).await;
                    let _ = this.update_in(cx, |this, window, cx| match info {
                        Ok(enums::ChatInviteLinkInfo::ChatInviteLinkInfo(info)) => {
                            if info.chat_id != 0 && this.chat(info.chat_id).is_some() {
                                this.section_forward();
                                this.open(info.chat_id, window, cx);
                            } else {
                                let invite = crate::people::invite::Invite::new(link, info);
                                this.ask_invite(invite, window, cx);
                            }
                        }
                        Err(_) => this.notify_user(t("own_the_invitation_is_not").into(), cx),
                    });
                }
                Ok(kind) => crate::telegram::deep::follow(&this, kind, url, client, cx).await,
                // Not a link to something inside Telegram
                Err(_) => {
                    let _ = this.update_in(cx, |this, window, cx| {
                        match crate::messages::interact::web_address(&url) {
                            Some(url) => this.ask(Dialog::Open(url), window, cx),
                            None => this.notify_user(t("own_the_link_has_a").into(), cx),
                        }
                    });
                }
            }
        })
        .detach();
    }

    /// Opens the comments of a post.
    pub fn open_comments(
        &mut self,
        channel: i64,
        post: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.message(channel, post).and_then(|m| m.comments).unwrap_or(0);
        let Some(client) = self.client() else {
            let chat = crate::telegram::model::DEMO_COMMENTS;
            if let Some(root) = self.chat(chat).and_then(|c| c.messages.first()).map(|m| m.id) {
                let thread = Thread {
                    chat,
                    root,
                    roots: vec![root],
                    channel,
                    post,
                    count,
                    topic: None,
                    saved: false, direct: false,
                    start: 0,
                    end: i64::MAX,
                    complete: true,
                    loading: false,
                };
                self.section_forward();
                self.enter_thread(thread, window, cx);
            }
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let info = match functions::get_message_thread(channel, post, client).await {
                Ok(enums::MessageThreadInfo::MessageThreadInfo(info)) => info,
                Err(error) => {
                    let text = say("own_comments_are_not_available", &[("message", &error.message)]);
                    let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
                    return;
                }
            };
            let chat = info.chat_id;
            if !wait_for_chat(&this, chat, cx).await {
                return;
            }
            let thread = Thread {
                chat,
                root: info.message_thread_id,
                roots: info.messages.iter().map(|m| m.id).collect(),
                channel,
                post,
                count: info.reply_info.as_ref().map_or(count, |info| info.reply_count),
                topic: None,
                saved: false, direct: false,
                start: i64::MAX,
                end: i64::MAX,
                complete: false,
                loading: false,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                // The user may have gone elsewhere meanwhile.
                if this.selected != Some(channel) {
                    return;
                }
                for message in info.messages.iter().rev() {
                    this.insert(message, cx);
                }
                let enter = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    this.section_forward();
                    this.enter_thread(thread.clone(), window, cx);
                    this.load_thread(0, cx);
                };
                if !this.record_first(window, cx, enter.clone()) {
                    enter(this, window, cx);
                }
            });
        })
        .detach();
    }

    /// The topic that messages written now belong to.
    pub fn topic(&self, chat: i64) -> Option<MessageTopic> {
        let thread = self.thread.as_ref().filter(|t| t.chat == chat && !t.saved)?;
        Some(match thread.topic {
            Some(id) => forum_topic(id),
            None if thread.direct => {
                MessageTopic::DirectMessages(types::MessageTopicDirectMessages {
                    direct_messages_chat_topic_id: thread.root,
                })
            }
            None => {
                MessageTopic::Thread(types::MessageTopicThread { message_thread_id: thread.root })
            }
        })
    }

    pub fn load_stories(&self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |_, _| {
            // An error means that everything has been loaded.
            for _ in 0..5 {
                if functions::load_active_stories(StoryList::Main, client).await.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn on_stories(&mut self, active: types::ChatActiveStories) {
        // Those in the archive stay out of the strip.
        let main = matches!(active.list, Some(StoryList::Main));
        self.place_stories(Stories {
            chat: active.chat_id,
            order: if main { active.order } else { 0 },
            read: active.max_read_story_id,
            ids: active.stories.iter().filter(|s| !s.is_live).map(|s| s.story_id).collect(),
        });
    }

    pub fn load_story(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_story(chat, id, false, client).await;
            let story = match found {
                Ok(enums::Story::Story(story)) => {
                    // Who has gone on meanwhile has not seen it.
                    let here = this.update(cx, |this, _| {
                        this.story.as_ref().is_some_and(|watching| watching.now() == (chat, id))
                    });
                    if !here.unwrap_or(false) {
                        return;
                    }
                    let _ = functions::open_story(chat, id, client).await;
                    Story {
                        date: story.date as i64,
                        audience: story
                            .can_set_privacy_settings
                            .then(|| story.privacy_settings.clone()),
                        kept: story
                            .can_toggle_is_posted_to_chat_page
                            .then_some(story.is_posted_to_chat_page),
                        edit: story.can_be_edited.then_some(story.caption.entities.is_empty()),
                        media: story_media(&story.content),
                        caption: crate::telegram::written::Written::read(&story.caption),
                        liked: story.chosen_reaction_type.is_some(),
                        can_reply: story.can_be_replied,
                    }
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    Story {
                        date: crate::telegram::model::now(),
                        media: None,
                        caption: Default::default(),
                        liked: false,
                        can_reply: false,
                        audience: None,
                        kept: None,
                        edit: None,
                    }
                }
            };
            let _ = this.update(cx, |this, cx| this.story_loaded(chat, id, story, cx));
        })
        .detach();
    }

    pub fn leave_story(&self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |_, _| {
            let _ = functions::close_story(chat, id, client).await;
        })
        .detach();
    }

    pub fn send_story_like(&mut self, chat: i64, id: i32, liked: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let heart = liked.then(|| reaction_type(ReactionKind::Emoji("❤".into())));
        let request = functions::set_story_reaction(chat, id, heart, true, client);
        self.attempt(t("own_the_reaction_was_not"), cx, request);
    }

    pub fn send_story_answer(
        &mut self,
        chat: i64,
        id: i32,
        text: String,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else { return };
        let again = text.clone();
        if !self.star_may_send(&[chat], 1, cx, move |this, _, cx| this.send_story_answer(chat, id, again.clone(), cx)) {
            return;
        }
        let content = InputMessageContent::InputMessageText(types::InputMessageText {
            text: types::FormattedText { text, entities: Vec::new() },
            link_preview_options: None,
            clear_draft: false,
        });
        let story = InputMessageReplyTo::Story(types::InputMessageReplyToStory {
            story_poster_chat_id: chat,
            story_id: id,
        });
        let options = self.how_for(chat).options();
        cx.spawn(async move |this, cx| {
            let result =
                functions::send_message(chat, None, Some(story), options, content, client).await;
            let text = match result {
                Ok(_) => t("own_the_reply_is_sent").to_string(),
                Err(error) => say("own_could_not_send", &[("message", &error.message)]),
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        })
        .detach();
    }

    /// Member counts and whether the user is in the chat. They often arrive
    /// before the chat itself.
    pub fn on_group(
        &mut self,
        id: i64,
        count: i32,
        status: &enums::ChatMemberStatus,
        channel: bool,
        forum: bool,
    ) {
        use enums::ChatMemberStatus as Status;
        let joined = match status {
            Status::Creator(status) => status.is_member,
            Status::Administrator(_) | Status::Member(_) => true,
            Status::Restricted(status) => status.is_member,
            Status::Left | Status::Banned(_) => false,
        };
        let manages = matches!(status, Status::Creator(_) | Status::Administrator(_));
        let power = crate::groups::manage::Power::of(status);
        let status = crate::telegram::td::members(count, channel);
        let group = Group { status, joined, forum, manages, power };
        if let Some(chat) = self.chat_mut(id) {
            group.describe(chat);
        }
        if let Some(td) = &mut self.td {
            td.groups.insert(id, group);
        }
    }

    /// Whether the open chat only has to be joined, or a bot to be started.
    pub fn may_join(&self) -> bool {
        let chat = self.selected.and_then(|id| self.chat(id));
        // Comments may be written without joining.
        self.thread.as_ref().is_none_or(|thread| thread.topic.is_some())
            && chat.is_some_and(|c| !self.letters.holds(c.id))
            && chat.is_some_and(|c| !c.joined && c.kind != ChatKind::Private && c.id < 0)
    }

    pub fn may_start(&self) -> bool {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return false };
        let bot = self.people.get(&chat.peer).is_some_and(|person| person.bot);
        let asked = self.start_param.as_ref().is_some_and(|(id, _)| *id == chat.id);
        bot && (asked || chat.last.is_none() && chat.messages.is_empty())
    }
}

pub fn story_media(content: &StoryContent) -> Option<Media> {
    match content {
        StoryContent::Photo(photo) => {
            let mut media = photo_media(&photo.photo.sizes, &photo.photo.minithumbnail)?.0;
            media.file = media.full;
            Some(media)
        }
        StoryContent::Video(content) => {
            let video = &content.video;
            let still = video.thumbnail.as_ref().and_then(still_file).map_or(0, |file| file.id);
            Some(Media {
                kind: MediaKind::Video,
                label: t("lng_in_dlg_story").into(),
                file: still,
                full: still,
                thumb: still,
                motion: None,
                clip: Some(Clip { file: video.video.id, seconds: video.duration as i32 }),
                width: video.width as f32,
                height: video.height as f32,
                preview: blurred(&video.minithumbnail),
                veiled: false,
            })
        }
        StoryContent::Live(_) | StoryContent::Unsupported => None,
    }
}

/// The chat id of a supergroup or channel.
pub fn supergroup(id: i64) -> i64 {
    CHANNELS - id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formatting_is_counted_in_bytes() {
        let entity = |offset, length, r#type| types::TextEntity { offset, length, r#type };
        let text = types::FormattedText {
            text: "да 😀 @durov".into(),
            entities: vec![
                entity(0, 2, TextEntityType::Bold),
                entity(3, 2, TextEntityType::Spoiler),
                entity(6, 6, TextEntityType::Mention),
                // Nonsense must not break anything.
                entity(90, 6, TextEntityType::Italic),
                entity(6, i32::MAX, TextEntityType::Italic),
            ],
        };
        let found = entities(&text);
        let parts: Vec<&str> = found.iter().map(|e| &text.text[e.range.clone()]).collect();
        assert_eq!(parts, ["да", "😀", "@durov", "@durov"]);
        assert_eq!(found[2].kind, Kind::Link(Link::Mention("@durov".into())));
    }

    #[test]
    fn posts_know_their_comments() {
        assert_eq!(comments(&None), None);
        assert_eq!(thread_of(&None), 0);
        let topic = types::MessageTopicThread { message_thread_id: 5 };
        assert_eq!(thread_of(&Some(MessageTopic::Thread(topic))), 5);
        assert_eq!(supergroup(7), -1_000_000_000_007);
    }
}
