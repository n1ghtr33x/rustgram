//! Messages that are written once and sent many times: quick replies, which
//! the greeting and the message about being away are too.
//! settings_quick_replies.cpp, settings_shortcut_messages.cpp and
//! data_shortcut_messages.cpp

use super::{Area, Ask, Draft, Form, Menu, explained, stickers::For};
use crate::{
    kit::{
        anim,
        boxes::{Dialog, label},
        emoji,
        field::field,
        icons::icon,
        input::{InputEvent, TextInput},
        lang::{say, t, tf, tn},
        theme::c,
    },
    media::attach::{Attachment, Source, outgoing, prepare},
    messages::reactions::pixels,
    settings::window::{Page, WIDTH, gap, note, plain_row, row},
    telegram::{
        model::{ChatKind, Message, StickerItem, Way},
        td::{attachment_content, editable, fill},
        written::{Written, markdown},
    },
    ui::{RowMore, Rustgram, Tick, bubble, field_bar, menu_item},
};
use gpui::{AnyElement, ClickEvent, Context, Div, Entity, FontWeight, PathPromptOptions, Stateful, Window, div, prelude::*, px};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{InputFile, InputMessageContent, MessageContent, MessageSendingState, Update},
    functions, types,
};

/// kShortcutLimit
const NAME: usize = 32;
/// How many files go as one album
const ALBUM: usize = 10;

/// Whose page with messages it is. The greeting and the message about being
/// away are quick replies too, and these are the names that they are made with.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Hello,
    Away,
    /// The one that was opened from the list: `Replies::open`
    Own,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Hello => "hello",
            Self::Away => "away",
            Self::Own => "",
        }
    }
}

/// What an open page says of itself by the name: its title, what stands in the
/// empty field, and the two lines while there is nothing
fn words(kind: Kind, name: &str) -> (String, &'static str, &'static str, String) {
    match (kind, name) {
        (Kind::Hello, _) | (_, "hello") => (
            t("lng_greeting_title").into(),
            t("lng_greeting_message_placeholder"),
            t("lng_greeting_empty_title"),
            t("lng_greeting_empty_about").into(),
        ),
        (Kind::Away, _) | (_, "away") => (
            t("lng_away_title").into(),
            t("lng_away_message_placeholder"),
            t("lng_away_empty_title"),
            t("lng_away_empty_about").into(),
        ),
        (Kind::Own, name) => (
            format!("/{name}"),
            t("lng_replies_message_placeholder"),
            t("lng_replies_empty_title"),
            tf("lng_replies_empty_about", &[("shortcut", &format!("/{name}"))]),
        ),
    }
}

/// ValidShortcutName
fn is_name(name: &str) -> bool {
    let fits = |sign: char| sign.is_alphanumeric() || matches!(sign, '_' | '\u{200c}' | '\u{b7}' | '\u{d80}'..='\u{dff}');
    (1..=NAME).contains(&name.chars().count()) && name.chars().all(fits)
}

/// A message of a quick reply
#[derive(Clone)]
pub struct Item {
    message: Message,
    may_edit: bool,
    /// What Telegram has; the example has none for stickers.
    content: Option<MessageContent>,
}

impl Item {
    fn read(from: &types::QuickReplyMessage) -> Self {
        // It was not sent to anybody yet, so there is no time in its corner.
        let mut message = Message { id: from.id, out: true, album: from.media_album_id, ..Message::default() };
        message.way = match &from.sending_state {
            None => Way::Sent,
            Some(MessageSendingState::Pending(_)) => Way::Sending,
            Some(MessageSendingState::Failed(_)) => Way::Failed,
        };
        fill(&mut message, &from.content);
        Self { message, may_edit: from.can_be_edited, content: Some(from.content.clone()) }
    }

    /// The words that can be changed, or nothing if none can
    fn words(&self) -> Option<Written> {
        let content = self.content.as_ref().filter(|_| self.may_edit)?;
        rewritten(content, types::FormattedText::default())?;
        editable(content).map(|text| Written::read(&text))
    }
}

/// The same content with other words. Nothing for what can only be deleted.
// ponytail: music, voice messages and files of other kinds keep their words,
// because Telegram wants all of the file described again.
fn rewritten(content: &MessageContent, text: types::FormattedText) -> Option<InputMessageContent> {
    let file = |file: &types::File| InputFile::Id(types::InputFileId { id: file.id });
    let caption = Some(text.clone());
    Some(match content {
        MessageContent::MessageText(m) => InputMessageContent::InputMessageText(types::InputMessageText {
            text,
            link_preview_options: m.link_preview_options.clone(),
            clear_draft: false,
        }),
        MessageContent::MessageAnimatedEmoji(_) => {
            InputMessageContent::InputMessageText(types::InputMessageText { text, link_preview_options: None, clear_draft: false })
        }
        MessageContent::MessagePhoto(m) => {
            let size = m.photo.sizes.last()?;
            InputMessageContent::InputMessagePhoto(types::InputMessagePhoto {
                photo: file(&size.photo),
                thumbnail: None,
                added_sticker_file_ids: Vec::new(),
                width: size.width,
                height: size.height,
                caption,
                show_caption_above_media: m.show_caption_above_media,
                self_destruct_type: None,
                has_spoiler: m.has_spoiler,
            })
        }
        MessageContent::MessageVideo(m) => InputMessageContent::InputMessageVideo(types::InputMessageVideo {
            video: file(&m.video.video),
            thumbnail: None,
            cover: None,
            start_timestamp: m.start_timestamp,
            added_sticker_file_ids: Vec::new(),
            duration: m.video.duration,
            width: m.video.width,
            height: m.video.height,
            supports_streaming: m.video.supports_streaming,
            caption,
            show_caption_above_media: m.show_caption_above_media,
            self_destruct_type: None,
            has_spoiler: m.has_spoiler,
        }),
        MessageContent::MessageDocument(m) => InputMessageContent::InputMessageDocument(types::InputMessageDocument {
            document: file(&m.document.document),
            thumbnail: None,
            disable_content_type_detection: true,
            caption,
        }),
        _ => return None,
    })
}

/// Shortcut of data_shortcut_messages.h
#[derive(Clone)]
pub struct Reply {
    pub id: i32,
    pub name: String,
    pub count: i32,
    /// Nothing before they were asked for
    items: Option<Vec<Item>>,
}

/// What is being written on the page of one of them. It stays when the page is left.
#[derive(Clone)]
struct Writing {
    field: Entity<TextInput>,
    /// The message that is changed
    editing: Option<i64>,
    /// What was being written before that. It comes back afterwards.
    kept: Written,
}

/// What stands in the field, the message that is changed there, and what was
/// being written before that
type Desk = (Written, Option<i64>, Written);

/// Telegram has not taken `text`, which was to be a new message or a changed
/// one. It comes back, and so does everything that is written by now.
fn given_back(text: Written, editing: Option<i64>, (now, changing, kept): Desk) -> Desk {
    match (editing, changing) {
        (_, Some(_)) => (now, changing, text.over(&kept)),
        (None, None) => (text.over(&now), None, kept),
        (Some(_), None) => (text, editing, now),
    }
}

#[derive(Default)]
pub struct Replies {
    asked: bool,
    /// Telegram has told of all of them.
    known: bool,
    /// By id, so the newest one is the last.
    list: Vec<Reply>,
    /// The name of the one whose page is open with `Kind::Own`
    open: String,
    writing: HashMap<String, Writing>,
}

impl Replies {
    pub fn are_known(&self) -> bool {
        self.known
    }

    fn find(&self, name: &str) -> Option<&Reply> {
        self.list.iter().find(|reply| reply.name == name)
    }

    /// The one with this number, or else with this name
    fn of(&self, id: i32, name: &str) -> Option<&Reply> {
        self.list.iter().find(|reply| reply.id == id).or_else(|| self.find(name))
    }

    fn told(&mut self, shortcut: &types::QuickReplyShortcut) {
        let (id, count) = (shortcut.id, shortcut.message_count);
        self.renamed(id, &shortcut.name);
        match self.list.iter_mut().find(|reply| reply.id == id) {
            Some(reply) => reply.count = count,
            None => {
                self.list.push(Reply { id, name: shortcut.name.clone(), count, items: None });
                self.list.sort_by_key(|reply| reply.id);
            }
        }
    }

    /// The open page and what is written there go along with the name. The
    /// update tells of it before the request has its answer.
    fn renamed(&mut self, id: i32, name: &str) {
        let Some(reply) = self.list.iter_mut().find(|reply| reply.id == id && reply.name != name) else { return };
        let old = std::mem::replace(&mut reply.name, name.into());
        if let Some(writing) = self.writing.remove(&old) {
            self.writing.insert(name.into(), writing);
        }
        if self.open == old {
            self.open = name.into();
        }
    }

    /// What can be sent after `/` with these letters, the oldest first
    pub fn fitting(&self, query: &str) -> Vec<Reply> {
        let query = query.to_lowercase();
        let fits = |reply: &&Reply| reply.count > 0 && reply.name.to_lowercase().starts_with(&query);
        self.list.iter().filter(fits).map(|reply| Reply { items: None, ..reply.clone() }).collect()
    }
}

impl Rustgram {
    /// An option of Telegram that says how many of something there may be
    pub fn business_most(&self, option: &str, usual: i64) -> i64 {
        self.premium.most.get(option).copied().unwrap_or(usual)
    }

    /// Asks for all of them, once; Telegram tells of every change afterwards.
    pub fn business_want_replies(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        if std::mem::replace(&mut self.business.replies.asked, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let result = functions::load_quick_reply_shortcuts(client).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => this.business.replies.known = true,
                    Err(error) => {
                        this.business.replies.asked = false;
                        this.business_failed(explained(&error), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// What TDLib tells of them by itself
    pub fn business_reply_told(&mut self, update: Update, cx: &mut Context<Self>) {
        let replies = &mut self.business.replies;
        match update {
            Update::QuickReplyShortcut(told) => replies.told(&told.shortcut),
            Update::QuickReplyShortcutDeleted(told) => replies.list.retain(|reply| reply.id != told.shortcut_id),
            Update::QuickReplyShortcuts(told) => {
                replies.known = true;
                replies.list.retain(|reply| told.shortcut_ids.contains(&reply.id));
            }
            Update::QuickReplyShortcutMessages(told) => {
                let client = self.client();
                // The pictures of the messages are wanted only while they are looked at.
                let shown = self.business_reply_open().is_some_and(|open| open.id == told.shortcut_id);
                for content in told.messages.iter().map(|message| &message.content).filter(|_| shown && client.is_some()) {
                    self.fetch_content_in((self.me, ChatKind::Private), content, cx);
                }
                let items = told.messages.iter().map(Item::read).collect();
                let reply = self.business.replies.list.iter_mut().find(|reply| reply.id == told.shortcut_id);
                if let Some(reply) = reply {
                    reply.items = Some(items);
                }
                self.business_reply_end();
            }
            _ => return,
        }
        self.business_auto_follow();
        self.hints_of_replies(cx);
        // Its messages are wanted as soon as the first one has made it.
        self.business_want_items(cx);
        cx.notify();
    }

    fn business_reply_kind(&self) -> Option<Kind> {
        match self.business_area()? {
            Area::Reply(kind) => Some(kind),
            _ => None,
        }
    }

    /// The name that the open page is about
    fn business_reply_name(&self) -> Option<String> {
        let kind = self.business_reply_kind()?;
        let usual = if kind == Kind::Own { &self.business.replies.open } else { kind.name() };
        Some(self.business_reply_of(kind).map_or(usual, |reply| &reply.name).into())
    }

    fn business_reply_open(&self) -> Option<&Reply> {
        self.business_reply_of(self.business_reply_kind()?)
    }

    /// The quick reply that a page is about. Telegram says by its number which
    /// one greets, and it may have got another name since; the name finds only
    /// one that nothing is said of yet.
    pub fn business_reply_of(&self, kind: Kind) -> Option<&Reply> {
        let area = match kind {
            Kind::Hello => Area::Hello,
            Kind::Away => Area::Away,
            Kind::Own => return self.business.replies.find(&self.business.replies.open),
        };
        let told = match self.business.known.get(&area) {
            Some(Form::Auto(auto)) => auto.shortcut,
            _ => 0,
        };
        self.business.replies.of(told, kind.name())
    }

    fn business_writing(&self) -> Option<Writing> {
        self.business.replies.writing.get(&self.business_reply_name()?).cloned()
    }

    /// The messages of the open page may have gone and come again as another
    /// quick reply. Telegram has to be told which one is sent, so that counts
    /// for a change of the page.
    pub fn business_auto_follow(&mut self) {
        let Some(Draft { now: Form::Auto(auto), .. }) = &self.business.draft else { return };
        let Some(id) = self.business_reply_of(auto.kind()).map(|reply| reply.id) else { return };
        if let Some(Draft { now: Form::Auto(auto), error, .. }) = &mut self.business.draft
            && std::mem::replace(&mut auto.shortcut, id) != id
        {
            // There was nothing to send, and now there is.
            *error = None;
        }
    }

    /// Whether the open page has its field
    pub fn business_can_write(&self) -> bool {
        self.business_writing().is_some()
    }

    /// How many messages there are to send
    pub fn business_reply_count(&self, kind: Kind) -> i32 {
        self.business_reply_of(kind).map_or(0, |reply| reply.count)
    }

    /// ShortcutExistsValue and ShortcutsLimitValue: whether these messages have
    /// a place, or can have one
    pub fn business_has_room(&self, kind: Kind) -> bool {
        let most = self.business_most("quick_reply_shortcut_count_max", 100);
        self.business_reply_of(kind).is_some() || (self.business.replies.list.len() as i64) < most
    }

    fn business_want_items(&mut self, cx: &mut Context<Self>) {
        let (Some(client), Some(reply)) = (self.client(), self.business_reply_open()) else { return };
        if reply.items.is_some() {
            return;
        }
        let id = reply.id;
        if let Some(reply) = self.business.replies.list.iter_mut().find(|reply| reply.id == id) {
            // It is asked for once.
            reply.items = Some(Vec::new());
        }
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::load_quick_reply_shortcut_messages(id, client).await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(reply) = this.business.replies.list.iter_mut().find(|reply| reply.id == id) {
                        reply.items = None;
                    }
                    this.business_failed(explained(&error), cx)
                });
            }
        })
        .detach();
    }

    /// The page with the messages of one of them opens.
    pub fn business_reply_begin(&mut self, cx: &mut Context<Self>) {
        self.business_want_items(cx);
        let (Some(kind), Some(name)) = (self.business_reply_kind(), self.business_reply_name()) else { return };
        if let std::collections::hash_map::Entry::Vacant(place) = self.business.replies.writing.entry(name) {
            let hint = words(kind, place.key()).1;
            let field = cx.new(|cx| TextInput::new(hint, cx).multiline().rich());
            cx.subscribe(&field, |this, _, event, cx| match event {
                InputEvent::Submitted => this.business_reply_send(cx),
                _ => cx.notify(),
            })
            .detach();
            place.insert(Writing { field, editing: None, kept: Written::default() });
        }
        let pictures: Vec<_> = self.business_reply_open().iter().flat_map(|reply| reply.items.iter().flatten()).filter_map(|item| item.content.clone()).collect();
        for content in pictures {
            self.fetch_content_in((self.me, ChatKind::Private), &content, cx);
        }
        let Some(writing) = self.business_writing() else { return };
        self.star_with_window(cx, move |_, window, cx| window.focus(&gpui::Focusable::focus_handle(&writing.field, cx), cx));
        self.business_reply_end();
    }

    /// The last message is the one to look at.
    fn business_reply_end(&self) {
        if let Some(settings) = self.settings.as_ref().filter(|_| self.business_reply_name().is_some()) {
            settings.to_end();
        }
    }

    /// The button beside the field, or Enter in it
    fn business_reply_send(&mut self, cx: &mut Context<Self>) {
        let Some(writing) = self.business_writing() else { return };
        let text = writing.field.read(cx).written().trim();
        let Some(id) = writing.editing else {
            if text.text.is_empty() {
                return;
            }
            let content = InputMessageContent::InputMessageText(types::InputMessageText {
                text: text.write(),
                link_preview_options: None,
                clear_draft: false,
            });
            if self.business_reply_add(vec![vec![content]], Some(text), cx) {
                writing.field.update(cx, |field, cx| field.take(cx));
            }
            return;
        };
        let item = self.business_reply_open().and_then(|reply| reply.items.as_ref()?.iter().find(|item| item.message.id == id));
        // It was deleted somewhere else: what was written stays, for a new one.
        let Some(content) = item.and_then(|item| item.content.clone()) else { return self.business_edit_ends(false, cx) };
        let of_text = matches!(content, MessageContent::MessageText(_) | MessageContent::MessageAnimatedEmoji(_));
        if of_text && text.text.is_empty() {
            return;
        }
        self.business_edit_ends(true, cx);
        self.business_reply_edit(id, content, text, cx);
    }

    /// A message is changed in the field. What was being written there waits.
    fn business_edit_begins(&mut self, id: i64, words: &Written, cx: &mut Context<Self>) -> Option<Entity<TextInput>> {
        let name = self.business_reply_name()?;
        let writing = self.business.replies.writing.get_mut(&name)?;
        if writing.editing.replace(id).is_none() {
            writing.kept = writing.field.read(cx).written();
        }
        let field = writing.field.clone();
        field.update(cx, |field, cx| field.put(words, cx));
        Some(field)
    }

    /// Ends the changing of a message. With `done` its words are not wanted in
    /// the field any more.
    fn business_edit_ends(&mut self, done: bool, cx: &mut Context<Self>) {
        let Some(name) = self.business_reply_name() else { return };
        let Some(writing) = self.business.replies.writing.get_mut(&name) else { return };
        writing.editing = None;
        let (kept, field) = (std::mem::take(&mut writing.kept), writing.field.clone());
        let text = if done { kept } else { kept.over(&field.read(cx).written()) };
        field.update(cx, |field, cx| field.put(&text, cx));
        cx.notify();
    }

    /// What was written comes back to its field when Telegram has not taken it.
    /// The reply may have got another name meanwhile.
    fn business_give_back(&mut self, field: &Entity<TextInput>, text: Written, editing: Option<i64>, cx: &mut Context<Self>) {
        let Some(writing) = self.business.replies.writing.values_mut().find(|writing| writing.field == *field) else { return };
        let now = field.read(cx).written();
        let (text, editing, kept) = given_back(text, editing, (now.clone(), writing.editing, std::mem::take(&mut writing.kept)));
        (writing.editing, writing.kept) = (editing, kept);
        if text != now {
            field.update(cx, |field, cx| field.put(&text, cx));
        }
    }

    fn business_reply_edit(&mut self, message: i64, content: MessageContent, text: Written, cx: &mut Context<Self>) {
        let (Some(reply), Some(Writing { field, .. })) = (self.business_reply_open(), self.business_writing()) else { return };
        let id = reply.id;
        let Some(client) = self.client() else {
            let list = &mut self.business.replies.list;
            let items = list.iter_mut().filter(|reply| reply.id == id).flat_map(|reply| reply.items.iter_mut().flatten());
            for item in items.filter(|item| item.message.id == message) {
                let content = text_content(&text);
                fill(&mut item.message, &content);
                item.content = Some(content);
            }
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            let mut words = text.write();
            markdown(&mut words, client).await;
            let Some(new) = rewritten(&content, words) else { return };
            if let Err(error) = functions::edit_quick_reply_message(id, message, new, client).await {
                let _ = this.update(cx, |this, cx| {
                    this.business_give_back(&field, text, Some(message), cx);
                    this.notify_user(explained(&error), cx);
                });
            }
        })
        .detach();
    }

    /// Adds messages to the open quick reply, which the first one makes. Every
    /// part is a message, or an album. `text` comes back to the field when it
    /// fails. Says whether there is room for them.
    fn business_reply_add(&mut self, parts: Vec<Vec<InputMessageContent>>, text: Option<Written>, cx: &mut Context<Self>) -> bool {
        let (Some(kind), Some(name)) = (self.business_reply_kind(), self.business_reply_name()) else { return false };
        let most = self.business_most("quick_reply_shortcut_message_count_max", 20);
        let new: usize = parts.iter().map(Vec::len).sum();
        if self.business_reply_count(kind) as i64 + new as i64 > most {
            self.notify_user(tn("lng_business_limit_reached", most, &[]), cx);
            return false;
        }
        let Some(client) = self.client() else {
            if let Some(text) = text {
                self.business_reply_made_up(&name, Item { message: Message::default(), may_edit: true, content: Some(text_content(&text)) });
            }
            return true;
        };
        let back = text.zip(self.business_writing().map(|writing| writing.field));
        cx.spawn(async move |this, cx| {
            for mut part in parts {
                if let [InputMessageContent::InputMessageText(content)] = &mut part[..] {
                    markdown(&mut content.text, client).await;
                }
                let result = match part.len() {
                    1 => functions::add_quick_reply_shortcut_message(name.clone(), 0, part.remove(0), client).await.map(|_| ()),
                    _ => functions::add_quick_reply_shortcut_message_album(name.clone(), 0, part, client).await.map(|_| ()),
                };
                if let Err(error) = result {
                    let _ = this.update(cx, |this, cx| {
                        if let Some((text, field)) = back {
                            this.business_give_back(&field, text, None, cx);
                        }
                        this.notify_user(explained(&error), cx);
                    });
                    return;
                }
            }
        })
        .detach();
        true
    }

    /// What adding does in the example
    pub fn business_reply_made_up(&mut self, name: &str, mut item: Item) {
        let list = &mut self.business.replies.list;
        let next = list.iter().map(|reply| reply.id).max().unwrap_or(0) + 1;
        if !list.iter().any(|reply| reply.name == name) {
            list.push(Reply { id: next, name: name.into(), count: 0, items: None });
        }
        let Some(reply) = list.iter_mut().find(|reply| reply.name == name) else { return };
        let items = reply.items.get_or_insert_default();
        item.message.id = items.last().map_or(1, |item| item.message.id + 1);
        item.message.out = true;
        if let Some(content) = &item.content {
            fill(&mut item.message, content);
        }
        items.push(item);
        reply.count = items.len() as i32;
        self.business_auto_follow();
        self.business_reply_end();
    }

    pub fn business_reply_sticker(&mut self, sticker: &StickerItem, cx: &mut Context<Self>) {
        if self.client().is_none() {
            let Some(name) = self.business_reply_name() else { return };
            let message = Message { media: Some(sticker.media()), ..Message::default() };
            return self.business_reply_made_up(&name, Item { message, may_edit: false, content: None });
        }
        let content = InputMessageContent::InputMessageSticker(types::InputMessageSticker {
            sticker: InputFile::Id(types::InputFileId { id: sticker.file }),
            thumbnail: None,
            width: sticker.width as i32,
            height: sticker.height as i32,
            emoji: sticker.emoji.clone(),
        });
        self.business_reply_add(vec![vec![content]], None, cx);
    }

    // ponytail: files go at once, without the box where they can be looked at
    // and get words; the words can be added to a photo, a video and a file
    // afterwards.
    fn business_reply_files(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let prompt = Some(t("own_choose_files").into());
        let picked = cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: true, prompt });
        let name = self.business_reply_name();
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let look = move || paths.into_iter().map(|path| prepare(&Source::File(path), &outgoing())).collect::<Vec<_>>();
            let found = cx.background_spawn(async move { look() }).await;
            let _ = this.update(cx, |this, cx| {
                // Another page may be open by now.
                if this.business_reply_name() != name {
                    return;
                }
                let all = found.len();
                let found: Vec<Attachment> = found.into_iter().flatten().collect();
                if found.len() < all {
                    this.notify_user(t("own_business_file_unread").into(), cx);
                }
                this.business_reply_add(albums(found), None, cx);
            });
        })
        .detach();
    }

    pub fn business_reply_delete_message(&mut self, message: i64, cx: &mut Context<Self>) {
        let Some(reply) = self.business_reply_open() else { return };
        let (id, name) = (reply.id, reply.name.clone());
        if self.business_writing().is_some_and(|writing| writing.editing == Some(message)) {
            self.business_edit_ends(true, cx);
        }
        let Some(client) = self.client() else {
            let list = &mut self.business.replies.list;
            if let Some(reply) = list.iter_mut().find(|reply| reply.id == id) {
                reply.items.iter_mut().for_each(|items| items.retain(|item| item.message.id != message));
                reply.count = reply.items.as_ref().map_or(0, Vec::len) as i32;
            }
            // Without messages there is none.
            list.retain(|reply| reply.count > 0 || reply.name != name);
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::delete_quick_reply_shortcut_messages(id, vec![message], client).await {
                let _ = this.update(cx, |this, cx| this.notify_user(explained(&error), cx));
            }
        })
        .detach();
    }

    fn business_reply_again(&mut self, message: i64, cx: &mut Context<Self>) {
        let (Some(client), Some(name)) = (self.client(), self.business_reply_name()) else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::readd_quick_reply_shortcut_messages(name, vec![message], client).await {
                let _ = this.update(cx, |this, cx| this.notify_user(explained(&error), cx));
            }
        })
        .detach();
    }

    /// processShortcut: a quick reply was chosen after `/` in a chat.
    pub fn business_reply_to(&mut self, chat: i64, shortcut: i32, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let list = &self.business.replies.list;
            let items = list.iter().filter(|reply| reply.id == shortcut).flat_map(|reply| reply.items.iter().flatten());
            for message in items.map(|item| item.message.clone()).collect::<Vec<_>>() {
                self.add_demo_message(chat, message.text, message.media, message.card, None);
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::send_quick_reply_shortcut_messages(chat, shortcut, 0, client).await {
                let _ = this.update(cx, |this, cx| this.notify_user(explained(&error), cx));
            }
        })
        .detach();
    }

    // The list

    pub fn business_reply_list(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let replies = &self.business.replies;
        if !replies.known && self.client().is_some() {
            return self.business_waiting(Area::Replies, cx);
        }
        let mut rows = vec![note(t("lng_replies_about")).pt(px(14.)).into_any_element()];
        let most = self.business_most("quick_reply_shortcut_count_max", 100);
        if (replies.list.len() as i64) < most {
            rows.push(
                plain_row("business-reply-new")
                    .justify_start()
                    .text_color(c("windowActiveTextFg"))
                    .child(super::recipients::round("settings_add", 24.))
                    .child(t("lng_replies_add"))
                    .on_click(cx.listener(|this, _, window, cx| this.business_ask_name(None, window, cx)))
                    .into_any_element(),
            );
        }
        let full = replies.list.iter().rev().filter(|reply| reply.count > 0);
        let list: Vec<_> = full
            .map(|reply| {
                let name = reply.name.clone();
                row(format!("business-reply-{}", reply.id), format!("/{name}"), tn("lng_forum_messages", reply.count as i64, &[]))
                    .on_click(cx.listener(move |this, _, window, cx| this.business_open_reply(name.clone(), window, cx)))
                    .into_any_element()
            })
            .collect();
        if !list.is_empty() {
            rows.push(gap().into_any_element());
        }
        rows.extend(list);
        rows
    }

    fn business_open_reply(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.business.replies.open = name;
        self.turn_to(Page::Business(Area::Reply(Kind::Own)), window, cx);
    }

    // The name: EditShortcutNameBox

    fn business_ask_name(&mut self, old: Option<i32>, window: &mut Window, cx: &mut Context<Self>) {
        let name = old.and_then(|id| self.business.replies.list.iter().find(|reply| reply.id == id));
        let name = name.map(|reply| reply.name.clone()).unwrap_or_default();
        let field = self.box_field(t("lng_replies_add_placeholder"), &name, window, cx);
        field.update(cx, |field, cx| field.select_all(cx));
        self.ask(Dialog::Business(Box::new(Ask::Name { old, field, error: None })), window, cx);
    }

    pub fn business_name_box(&self, old: Option<i32>, name: &Entity<TextInput>, error: Option<&str>) -> Div {
        div()
            .child(label(t(if old.is_some() { "lng_replies_edit_about" } else { "lng_replies_add_shortcut" })))
            .child(div().mt(px(8.)).child(field(name).wrong(error.is_some())))
            .children(error.map(|error| {
                div().mt(px(6.)).text_color(c("boxTextFgError")).line_height(px(18.)).child(error.to_string())
            }))
    }

    pub fn business_named(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ask::Name { old, field, .. }) = self.business_ask() else { return };
        let (old, field) = (*old, field.clone());
        let name = field.read(cx).text().trim().to_string();
        let taken = self.business.replies.find(&name).map(|reply| reply.id);
        let wrong = match () {
            () if !is_name(&name) => Some(say("own_business_bad_name", &[("count", &NAME)])),
            () if old.is_some() && taken.is_some_and(|id| Some(id) != old) => Some(t("lng_replies_error_occupied").into()),
            () => None,
        };
        if wrong.is_some() {
            return self.business_name_wrong(wrong, cx);
        }
        let Some(id) = old else {
            // The one that there is already is opened: emplaceShortcut.
            self.close_dialog(window, cx);
            return self.business_open_reply(name, window, cx);
        };
        if taken == Some(id) {
            return self.close_dialog(window, cx);
        }
        let Some(client) = self.client() else { return self.business_renamed(id, name, window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let result = functions::set_quick_reply_shortcut_name(id, name.clone(), client).await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => this.business_renamed(id, name, window, cx),
                Err(error) if error.message == "SHORTCUT_OCCUPIED" => {
                    this.business_name_wrong(Some(t("lng_replies_error_occupied").into()), cx)
                }
                Err(error) => this.business_name_wrong(Some(explained(&error)), cx),
            });
        })
        .detach();
    }

    fn business_name_wrong(&mut self, wrong: Option<String>, cx: &mut Context<Self>) {
        if let Some(Ask::Name { error, .. }) = self.business_ask() {
            *error = wrong;
        }
        cx.notify();
    }

    fn business_renamed(&mut self, id: i32, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.business.replies.renamed(id, &name);
        if matches!(self.business_ask(), Some(Ask::Name { old: Some(other), .. }) if *other == id) {
            self.close_dialog(window, cx);
        }
        cx.notify();
    }

    /// The last button of the box that asks whether all of it goes
    pub fn business_reply_gone(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            self.business.replies.list.retain(|reply| reply.id != id);
            return self.turn_to(Page::Business(Area::Replies), window, cx);
        };
        // The update takes it from the list before the request has its answer.
        let name = self.business.replies.list.iter().find(|reply| reply.id == id).map(|reply| reply.name.clone());
        cx.spawn_in(window, async move |this, cx| {
            let result = functions::delete_quick_reply_shortcut(id, client).await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok(()) => {
                    this.business.replies.list.retain(|reply| reply.id != id);
                    // Another one may be open by now.
                    let open = Some(&this.business.replies.open) == name.as_ref();
                    if open && this.business_area() == Some(Area::Reply(Kind::Own)) {
                        this.turn_to(Page::Business(Area::Replies), window, cx);
                    }
                }
                Err(error) => this.notify_user(explained(&error), cx),
            });
        })
        .detach();
    }

    // The page with the messages

    /// The title of an open page whose name is not always the same
    pub fn business_reply_title(&self) -> Option<String> {
        Some(words(self.business_reply_kind()?, &self.business_reply_name()?).0)
    }

    pub fn business_reply_page(&self, window: &Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (Some(kind), Some(name)) = (self.business_reply_kind(), self.business_reply_name()) else { return Vec::new() };
        let context = self.plain_context(self.me, WIDTH, window.scale_factor(), cx);
        let open = self.business_reply_open();
        let items = open.and_then(|reply| reply.items.as_ref()).map(Vec::as_slice).unwrap_or_default();
        // They are on their way.
        if items.is_empty() && open.is_some_and(|reply| reply.count > 0) {
            return self.business_waiting(self.business_area().unwrap_or(Area::Replies), cx);
        }
        let rows = items.iter().map(|item| {
            let id = item.message.id;
            let sent = match item.message.way {
                Way::Sent => Tick::Sent,
                Way::Sending => Tick::Sending,
                Way::Failed => Tick::Failed,
            };
            let more = RowMore::default();
            let shown = bubble(&item.message, &[], true, true, Some(sent), WIDTH - 60., 0., None, &more, &context, window).0;
            let menu = move |this: &mut Self, at, cx: &mut Context<Self>| this.business_menu_at(Menu::Message(id), at, cx);
            // Nothing in it opens here; a click asks what to do with it.
            let over = div()
                .id(("business-message", id as u64))
                .absolute()
                .inset_0()
                .occlude()
                .cursor_pointer()
                .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| menu(this, event.position(), cx)))
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| menu(this, event.position, cx)),
                );
            div().flex().justify_end().px(px(12.)).py(px(2.)).child(div().relative().child(shown).child(over))
        });
        let rows: Vec<_> = rows.collect();
        let empty = rows.is_empty().then(|| {
            let (_, _, title, about) = words(kind, &name);
            div().flex_1().flex().items_center().justify_center().p(px(20.)).child(
                div()
                    .max_w(px(260.))
                    .px(px(20.))
                    .py(px(14.))
                    .rounded(px(18.))
                    .bg(crate::kit::backdrop::service_at(&self.business_wall_place()))
                    .text_color(c("msgServiceFg"))
                    .text_center()
                    .line_height(px(19.))
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                    .child(div().mt(px(6.)).child(emoji::text(&about))),
            )
        });
        let page = div()
            .relative()
            .w_full()
            .min_h(px(320.))
            .flex()
            .flex_col()
            .justify_end()
            .child(self.business_wall())
            .child(div().relative().flex_1().flex().flex_col().justify_end().py(px(8.)).children(empty).children(rows));
        vec![page.into_any_element()]
    }

    /// The field under the messages, and how high it is
    pub fn business_reply_foot(&self, cx: &mut Context<Self>) -> Option<(f32, AnyElement)> {
        let Writing { field, editing, .. } = self.business_writing()?;
        let has_text = !field.read(cx).text().trim().is_empty();
        let button = |id: &'static str, sign: &'static str, color: &'static str| {
            div()
                .id(id)
                .relative()
                .flex_none()
                .w(px(44.))
                .h(px(46.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
                .child(icon(sign, c(color), pixels()))
        };
        let items = self.business_reply_open().and_then(|reply| reply.items.as_ref());
        let edited = editing.and_then(|id| items?.iter().find(|item| item.message.id == id)).map(|item| {
            let words = emoji::text(&item.message.preview());
            field_bar("chat_input_edit", t("lng_edit_message"), words, None, pixels(), cx, |this, cx| {
                this.business_edit_ends(true, cx)
            })
        });
        let high = 47. + if edited.is_some() { 49. } else { 0. };
        let scroll = field.read(cx).scroll().clone();
        let line = div()
            .flex()
            .items_end()
            .min_h(px(46.))
            .bg(c("historyComposeAreaBg"))
            .when(editing.is_none(), |el| {
                el.child(button("business-attach", "chat_input_attach", "historyComposeIconFg").on_click(cx.listener(
                    |this, _, window, cx| this.business_reply_files(window, cx),
                )))
            })
            .when(editing.is_some(), |el| el.pl(px(14.)))
            .child(
                div()
                    .id("business-field")
                    .flex_1()
                    .min_w_0()
                    .my(px(14.))
                    .max_h(px(120.))
                    .overflow_y_scroll()
                    .track_scroll(&scroll)
                    .text_color(c("historyComposeAreaFg"))
                    .child(field),
            )
            .when(editing.is_none(), |el| {
                el.child(button("business-sticker", "menu_stickers", "historyComposeIconFg").on_click(cx.listener(
                    |this, _, window, cx| this.business_ask_sticker(For::Reply, window, cx),
                )))
            })
            .when(has_text || editing.is_some(), |el| {
                el.child(button("business-send", "chat_input_send", "historySendIconFg").on_click(cx.listener(
                    |this, _, _, cx| this.business_reply_send(cx),
                )))
            });
        let foot = div().flex_none().border_t_1().border_color(c("shadowFg")).children(edited).child(line);
        Some((high, foot.into_any_element()))
    }

    /// The entries over a message
    pub fn business_message_menu(&self, id: i64, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let items = self.business_reply_open().and_then(|reply| reply.items.as_ref());
        let Some(item) = items.and_then(|items| items.iter().find(|item| item.message.id == id)) else { return Vec::new() };
        // A test takes every name in such a call for the name of an icon.
        let [again, edit, copy, delete] =
            ["own_send_again", "lng_context_edit_msg", "lng_context_copy_text", "lng_context_delete_msg"].map(t);
        let (words, text) = (item.words(), item.message.text.clone());
        let mut rows = Vec::new();
        if item.message.way == Way::Failed {
            rows.push(menu_item("business-message-again", "menu_restore", again, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.business_menu_shut(cx);
                    this.business_reply_again(id, cx)
                },
            )));
        }
        rows.extend(words.map(|words| {
            menu_item("business-message-edit", "menu_edit", edit, scale).on_click(cx.listener(move |this, _, window, cx| {
                this.business_menu_shut(cx);
                let Some(field) = this.business_edit_begins(id, &words, cx) else { return };
                window.focus(&gpui::Focusable::focus_handle(&field, cx), cx);
            }))
        }));
        if !text.is_empty() {
            rows.push(menu_item("business-message-copy", "menu_copy", copy, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.business_menu_shut(cx);
                    this.copy_text(text.clone(), cx)
                },
            )));
        }
        rows.push(
            menu_item("business-message-delete", "menu_delete", delete, scale).text_color(c("attentionButtonFg")).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.business_menu_shut(cx);
                    this.ask(Dialog::Business(Box::new(Ask::DeleteMessage(id))), window, cx)
                }),
            ),
        );
        rows
    }

    /// Whether there is something behind the three dots of the page
    pub fn business_reply_dots(&self) -> bool {
        self.business_area() == Some(Area::Reply(Kind::Own)) && self.business_reply_open().is_some()
    }

    /// The entries behind the three dots of a quick reply
    pub fn business_reply_menu(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let Some(id) = self.business_reply_open().map(|reply| reply.id) else { return Vec::new() };
        let (edit, delete) = (t("lng_context_edit_shortcut"), t("lng_context_delete_shortcut"));
        vec![
            menu_item("business-reply-name", "menu_edit", edit, scale).on_click(cx.listener(move |this, _, window, cx| {
                this.business_menu_shut(cx);
                this.business_ask_name(Some(id), window, cx)
            })),
            menu_item("business-reply-delete", "menu_delete", delete, scale).text_color(c("attentionButtonFg")).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.business_menu_shut(cx);
                    this.ask(Dialog::Business(Box::new(Ask::DeleteReply(id))), window, cx)
                }),
            ),
        ]
    }
}

/// A text as Telegram would give it back
pub fn text_content(text: &Written) -> MessageContent {
    MessageContent::MessageText(types::MessageText { text: text.write(), link_preview: None, link_preview_options: None })
}

pub fn made_up_item(text: &str) -> Item {
    let content = Some(text_content(&Written::from(text.to_string())));
    Item { message: Message::default(), may_edit: true, content }
}

/// Photos and videos stand together, and so do files.
fn albums(files: Vec<Attachment>) -> Vec<Vec<InputMessageContent>> {
    let (plain, media): (Vec<_>, Vec<_>) = files.into_iter().partition(|file| file.plain);
    let mut parts = Vec::new();
    for (files, plain) in [(media, false), (plain, true)] {
        let mut contents = files.into_iter().map(|file| attachment_content(file, plain, None, false)).peekable();
        while contents.peek().is_some() {
            parts.push(contents.by_ref().take(ALBUM).collect());
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn names_of_quick_replies() {
        for good in ["hello", "привет_2", "a", &"я".repeat(NAME), "සිංහල"] {
            assert!(is_name(good), "{good}");
        }
        for bad in ["", "two words", "a-b", "/hello", "a.b", &"a".repeat(NAME + 1)] {
            assert!(!is_name(bad), "{bad}");
        }
    }

    fn shortcut(id: i32, name: &str, message_count: i32) -> types::QuickReplyShortcut {
        let first_message = types::QuickReplyMessage {
            id: 1,
            sending_state: None,
            can_be_edited: true,
            reply_to_message_id: 0,
            via_bot_user_id: 0,
            media_album_id: 0,
            content: text_content(&Written::default()),
            reply_markup: None,
        };
        types::QuickReplyShortcut { id, name: name.into(), first_message, message_count }
    }

    /// The greeting was renamed, and another reply has got its usual name.
    #[test]
    fn what_greets_is_found_by_its_number() {
        let mut replies = Replies::default();
        replies.told(&shortcut(4, "welcome", 1));
        replies.told(&shortcut(7, "hello", 3));
        let of = |id| replies.of(id, "hello").map(|reply| reply.id);
        assert_eq!((of(4), of(0), of(9)), (Some(4), Some(7), Some(7)));
        assert!(Replies::default().of(0, "hello").is_none());
    }

    #[test]
    fn an_open_reply_follows_its_new_name() {
        let mut replies = Replies { open: "price".into(), ..Replies::default() };
        for (id, name) in [(1, "price"), (2, "address")] {
            replies.told(&shortcut(id, name, 1));
        }
        replies.told(&shortcut(2, "where", 1));
        assert_eq!(replies.open, "price");
        // The answer to the request says the same after the update.
        replies.told(&shortcut(1, "prices", 1));
        replies.renamed(1, "prices");
        assert_eq!((replies.open.as_str(), replies.find(&replies.open).map(|reply| reply.id)), ("prices", Some(1)));
    }

    #[test]
    fn nothing_that_was_written_is_lost() {
        let text = |text: &str| Written::from(text.to_string());
        let none = Written::default;
        // A new message was refused: into an empty field, over the next one, and under a changed one
        assert_eq!(given_back(text("new"), None, (none(), None, none())), (text("new"), None, none()));
        assert_eq!(given_back(text("new"), None, (text("next"), None, none())), (text("new\nnext"), None, none()));
        let changed = (text("old one"), Some(5), text("next"));
        assert_eq!(given_back(text("new"), None, changed.clone()), (text("old one"), Some(5), text("new\nnext")));
        // A change was refused: it goes on, and what was begun after it waits.
        assert_eq!(given_back(text("better"), Some(4), (text("next"), None, none())), (text("better"), Some(4), text("next")));
        assert_eq!(given_back(text("better"), Some(4), changed).1, Some(5));
    }

    #[test]
    fn what_is_offered_after_the_slash() {
        let mut replies = Replies::default();
        for (id, name, count) in [(3, "Address", 1), (1, "adieu", 2), (2, "empty", 0)] {
            replies.told(&shortcut(id, name, count));
        }
        let names = |query| replies.fitting(query).into_iter().map(|reply| reply.name).collect::<Vec<_>>();
        // In the order they were made, whatever the letters are, and none without messages
        assert_eq!(names(""), ["adieu", "Address"]);
        assert_eq!(names("AD"), ["adieu", "Address"]);
        assert_eq!(names("addr"), ["Address"]);
        assert!(names("em").is_empty());
    }

    #[test]
    fn files_go_in_albums_of_their_kind() {
        let file = |plain| Attachment { plain, ..Attachment::plain(PathBuf::from("x")) };
        let files: Vec<_> = (0..12).map(|_| file(false)).chain([file(true)]).collect();
        assert_eq!(albums(files).iter().map(Vec::len).collect::<Vec<_>>(), [10, 2, 1]);
        assert!(albums(Vec::new()).is_empty());
    }

    #[test]
    fn only_what_can_be_written_again_is_edited() {
        let text = text_content(&Written::from("one".to_string()));
        let new = rewritten(&text, types::FormattedText { text: "two".into(), entities: Vec::new() });
        assert!(matches!(new, Some(InputMessageContent::InputMessageText(new)) if new.text.text == "two"));
        assert!(rewritten(&MessageContent::MessageExpiredPhoto, types::FormattedText::default()).is_none());
    }
}
