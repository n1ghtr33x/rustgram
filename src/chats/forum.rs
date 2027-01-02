//! Groups with topics: the list of topics in place of the chats, and the topics
//! themselves, which are shown like comments.

use crate::kit::lang::say;
use crate::{
    app::rooms::{Kind as Room, room_item},
    chats::drafts::Draft,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    telegram::model::{self, Chat, CustomEmoji, Message, Reaction, ReactionKind},
    search::words,
    telegram::requests,
    kit::theme::c,
    ui::{LINE, Rustgram, TOP_BAR, Thread, active_button, badge, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, Image, ImageFormat, MouseButton, Pixels, Point, Rgba,
    ScrollHandle, SharedString, Window, div, img, prelude::*, px,
};
use std::{
    cmp::Reverse,
    collections::{HashMap, HashSet},
    sync::Arc,
    time::Duration,
};
use tdlib_rs::{enums, functions, types};

/// The topic every forum has
pub(super) const GENERAL: i32 = 1;
/// The number of a topic that only the user sees: its first message makes it
/// (reserveCreatingId).
pub const DRAFT: i32 = -1;
/// kTopicsFirstLoad, and how many come after them
const FIRST: i32 = 20;
const PAGE: i32 = 100;
/// How long to wait for more news before a topic is asked for again
const PAUSE: Duration = Duration::from_millis(700);

#[derive(Clone, Debug, Default)]
pub struct Topic {
    pub id: i32,
    pub name: String,
    /// The colour of the bubble with the first letter
    pub(super) color: i32,
    /// The custom emoji shown instead of it, or zero
    pub emoji: i64,
    pub closed: bool,
    pub(super) hidden: bool,
    pub(super) pinned: bool,
    /// Created by the user
    own: bool,
    order: i64,
    pub(super) unread: i32,
    pub read_outbox: i64,
    /// Whether it is muted, unless it follows the group
    pub muted: Option<bool>,
    pub(super) settings: types::ChatNotificationSettings,
    last: Option<Message>,
}

impl Topic {
    /// Only what a picture of a topic needs
    pub(super) fn looks(name: &str, color: i32, emoji: i64) -> Self {
        Self { name: name.into(), color, emoji, ..Self::default() }
    }

    /// One that waits for its first message
    pub(super) fn draft(name: &str, color: i32, emoji: i64) -> Self {
        Self { id: DRAFT, own: true, ..Self::looks(name, color, emoji) }
    }
}

type Then = Box<dyn FnOnce(&mut Rustgram, &mut Context<Rustgram>)>;

#[derive(Default)]
pub struct Forums {
    /// The group whose topics are shown instead of the chats
    pub open: Option<i64>,
    /// The topic whose menu is open, and where
    pub menu: Option<(i64, i32, Point<Pixels>)>,
    topics: HashMap<i64, Vec<Topic>>,
    loading: HashSet<i64>,
    /// Where the topics of a forum go on, until all of them have come
    pub(super) next: HashMap<i64, (i32, i64, i32)>,
    scroll: ScrollHandle,
    /// The box with a topic, and the icons that it offers
    pub(super) edit: Option<super::topic_box::Edit>,
    pub(super) icons: Vec<i64>,
    /// Topics that will soon be asked for again
    stale: HashSet<(i64, i32)>,
    /// Forums whose first topics were asked for their rows in the list of
    /// chats, and how many of these requests are on their way
    asked: HashSet<i64>,
    asking: usize,
    /// The topic that waits for its first message, and in which chat
    pub draft: Option<(i64, Topic)>,
    /// Telegram makes that topic at the moment.
    /// What goes to the topic that is being made, as soon as it is there
    making: Vec<Then>,
    /// The topics that are tabs beside the messages
    pub tabs: super::tabs::Tabs,
}

impl Forums {
    pub fn topic(&self, chat: i64, id: i32) -> Option<&Topic> {
        if id == DRAFT {
            return self.draft.as_ref().filter(|(of, _)| *of == chat).map(|(_, topic)| topic);
        }
        self.topics.get(&chat)?.iter().find(|topic| topic.id == id)
    }

    /// The topics of a chat as they stand in the list
    pub(super) fn listed(&self, chat: i64) -> impl Iterator<Item = &Topic> {
        self.topics.get(&chat).into_iter().flatten()
    }

    pub(super) fn topic_mut(&mut self, chat: i64, id: i32) -> Option<&mut Topic> {
        self.topics.get_mut(&chat)?.iter_mut().find(|topic| topic.id == id)
    }

    fn place(&mut self, chat: i64, topic: Topic) {
        let topics = self.topics.entry(chat).or_default();
        match topics.iter_mut().find(|known| known.id == topic.id) {
            Some(known) => *known = topic,
            None => topics.push(topic),
        }
        topics.sort_by_key(|topic| Reverse((topic.pinned, topic.order, topic.id)));
    }

    #[cfg(test)]
    pub fn add_test(&mut self, chat: i64, id: i32, order: i64, pinned: bool) {
        self.place(chat, Topic { id, order, pinned, ..Topic::default() });
    }

    /// Puts a pinned topic before or after another one. Gives the order of
    /// the pinned ones before and now, unless it stays the same.
    pub fn arrange(
        &mut self,
        chat: i64,
        id: i32,
        target: i32,
        after: bool,
    ) -> Option<(Vec<i32>, Vec<i32>)> {
        let pinned = self.topics.get(&chat)?.iter().filter(|topic| topic.pinned);
        let old: Vec<i32> = pinned.map(|topic| topic.id).collect();
        let wide: Vec<i64> = old.iter().map(|id| *id as i64).collect();
        let new = crate::chats::order::moved(&wide, id as i64, target as i64, after);
        let new: Vec<i32> = new.into_iter().map(|id| id as i32).collect();
        if new == old {
            return None;
        }
        self.put_in_order(chat, &new);
        Some((old, new))
    }

    /// The pinned topics trade places, and Telegram's numbers stay the same.
    pub fn put_in_order(&mut self, chat: i64, order: &[i32]) {
        let Some(topics) = self.topics.get_mut(&chat) else { return };
        let mut numbers: Vec<i64> =
            topics.iter().filter(|topic| topic.pinned).map(|topic| topic.order).collect();
        numbers.sort_by_key(|number| Reverse(*number));
        for (id, number) in order.iter().zip(numbers) {
            if let Some(topic) = topics.iter_mut().find(|topic| topic.id == *id && topic.pinned) {
                topic.order = number;
            }
        }
        topics.sort_by_key(|topic| Reverse((topic.pinned, topic.order, topic.id)));
    }

    pub fn forget(&mut self, chat: i64, id: i32) {
        if let Some(topics) = self.topics.get_mut(&chat) {
            topics.retain(|topic| topic.id != id);
        }
    }

    /// A made-up topic, or a new name for one
    pub fn make_up(&mut self, chat: i64, id: Option<i32>, name: String, color: i32) -> i32 {
        if let Some(topic) = id.and_then(|id| self.topic_mut(chat, id)) {
            topic.name = name;
            return topic.id;
        }
        let known = self.topics.get(&chat).map(Vec::as_slice).unwrap_or_default();
        let id = known.iter().map(|topic| topic.id).max().unwrap_or(GENERAL) + 1;
        let order = model::now();
        self.place(chat, Topic { id, name, color, order, own: true, ..Topic::default() });
        id
    }

    /// Made-up topics for the messages of a chat
    pub fn add_demo(&mut self, chat: &Chat) {
        for (id, name, color, emoji, closed, pinned, unread) in [
            (GENERAL, "Общее", 0, 0, false, true, 0),
            (2, "Вопросы новичков", 0x6FB9F0, 0, false, false, 3),
            (3, "Релизы", 0, model::DEMO_EMOJI, false, false, 0),
            (4, "Оффтоп", 0x8EEE98, 0, false, false, 12),
            (5, "Правила", 0xFB6F5F, 0, true, false, 0),
        ] {
            let last = chat.messages.iter().rev().find(|m| m.thread == id as i64).cloned();
            let topic = Topic {
                id,
                name: name.into(),
                color,
                emoji,
                closed,
                pinned,
                unread,
                order: last.as_ref().map_or(0, |m| m.date),
                read_outbox: i64::MAX,
                muted: (id == 4).then_some(true),
                last,
                ..Topic::default()
            };
            self.place(chat.id, topic);
        }
    }
}

/// The place of a topic; `whole` when all its messages are here
fn topic_thread(chat: i64, id: i32, whole: bool) -> Thread {
    Thread {
        chat,
        root: id as i64,
        roots: Vec::new(),
        channel: chat,
        post: 0,
        count: 0,
        topic: Some(id),
        saved: false,
        direct: false,
        start: if whole { 0 } else { i64::MAX },
        end: i64::MAX,
        complete: whole,
        loading: false,
    }
}

/// The picture for a colour of Telegram's
fn bubble(color: i32) -> &'static [u8] {
    match color {
        0x6FB9F0 => include_bytes!("../../assets/topics/blue.svg"),
        0xFFD67E => include_bytes!("../../assets/topics/yellow.svg"),
        0xCB86DB => include_bytes!("../../assets/topics/violet.svg"),
        0x8EEE98 => include_bytes!("../../assets/topics/green.svg"),
        0xFF93B2 => include_bytes!("../../assets/topics/rose.svg"),
        0xFB6F5F => include_bytes!("../../assets/topics/red.svg"),
        _ => include_bytes!("../../assets/topics/gray.svg"),
    }
}

fn letter(name: &str) -> String {
    let first = name.chars().find(|ch| ch.is_alphanumeric());
    first.map_or(String::new(), |ch| ch.to_uppercase().collect())
}

/// defaultForumTopicIcon with a side of 21, and largeForumTopicIcon with 26
pub fn topic_icon(
    topic: &Topic,
    own: Option<gpui::Img>,
    custom: &HashMap<i64, CustomEmoji>,
    active: bool,
    side: f32,
) -> Div {
    let (letters, top) = if side > 21. { (side / 2., side * 3. / 26.) } else { (11., 2.) };
    let base = div().relative().flex_none().size(px(side));
    if own.is_some() {
        return base.children(own);
    }
    if let Some(CustomEmoji { emoji: text, .. }) = custom.get(&topic.emoji) {
        let base = base.flex().items_center().justify_center();
        return base.text_size(px(side * 0.8)).child(emoji::text(text));
    }
    let svg = |bytes: Vec<u8>| img(Arc::new(Image::from_bytes(ImageFormat::Svg, bytes)));
    if topic.id == GENERAL {
        let color = Rgba::from(c(if active { "dialogsTextFgActive" } else { "dialogsTextFg" }));
        let [r, g, b] = [color.r, color.g, color.b].map(|part| (part * 255.).round() as u8);
        let picture = include_str!("../../assets/topics/general.svg")
            .replace("#FFFFFF", &format!("#{r:02X}{g:02X}{b:02X}"));
        return base.p(px(2.)).child(svg(picture.into_bytes()).size_full());
    }
    base.child(svg(bubble(topic.color).to_vec()).size_full()).child(
        div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(top)) // textTop
            .flex()
            .justify_center()
            .text_size(px(letters))
            .line_height(px(letters + 4.))
            .font_weight(FontWeight::BOLD)
            .text_color(c("historyPeerUserpicFg"))
            .child(letter(&topic.name)),
    )
}

/// What the row of a forum in the list of chats shows of its topics
#[derive(Default)]
pub struct RowTopics {
    /// The names with their pictures, the newest first
    pub titles: Vec<Div>,
    /// The topic of the last message, when something in it is unread: a click
    /// on it and on the message opens it at once.
    pub jump: Option<i32>,
}

/// TopicsView::prepare: the topics that were written in last, with the one
/// of the last message in front. That one can be jumped to while something
/// in it is unread.
fn recent_topics(known: &[Topic], front: Option<i32>) -> (Vec<&Topic>, Option<i32>) {
    let mut recent: Vec<&Topic> = known.iter().filter(|topic| !topic.hidden).collect();
    recent.sort_by_key(|topic| Reverse(topic.last.as_ref().map_or(0, |last| last.date)));
    let front = front.and_then(|id| recent.iter().position(|topic| topic.id == id));
    if let Some(at) = front {
        recent[..=at].rotate_right(1);
    }
    let jump = front.map(|_| recent[0]).filter(|topic| topic.unread > 0).map(|topic| topic.id);
    (recent, jump)
}

impl Rustgram {
    /// The names of the last topics of a forum for its row.
    pub fn forum_row_topics(&self, chat: &Chat, active: bool, scale: f32) -> RowTopics {
        let known = self.forums.topics.get(&chat.id).map(Vec::as_slice).unwrap_or_default();
        let front = chat.last.as_ref().map(|last| (last.thread as i32).max(GENERAL));
        let (recent, jump) = recent_topics(known, front);
        // kShowTopicNamesCount
        let titles = recent.iter().take(8).map(|topic| {
            let own = self.topic_emoji(topic.emoji, 21., scale);
            // dialogsTextPaletteArchive: unread ones are bold links, and the
            // colour of its links is dialogsArchiveFg.
            let color = match (active, topic.unread > 0) {
                (true, _) => "dialogsTextFgActive",
                (false, true) => "dialogsArchiveFg",
                (false, false) => "dialogsTextFg",
            };
            div()
                .flex_none()
                .flex()
                .gap(px(3.))
                .whitespace_nowrap()
                .text_color(c(color))
                .when(topic.unread > 0, |el| el.font_weight(FontWeight::SEMIBOLD))
                .child(topic_icon(topic, own, &self.custom, active, 21.))
                .child(div().pt(px(1.)).child(emoji::text(&topic.name)))
        });
        RowTopics { titles: titles.collect(), jump }
    }

    pub(super) fn topic_emoji(&self, id: i64, side: f32, scale: f32) -> Option<gpui::Img> {
        let motions = self.motions.of(crate::media::power::EMOJI_CHAT);
        crate::ui::custom_picture(id, side, scale, &self.custom, &self.files, &motions)
    }

    /// Asks for the first topics of the forums in the open folder, so that
    /// their rows can name them, and for more topics of the open forum when
    /// its last ones are near. Called with every frame.
    // ponytail: the first page of a forum is not measured yet when it comes,
    // so the second one is asked for with it.
    pub fn forum_rows_preload(&mut self, cx: &mut Context<Self>) {
        let (open, tabs) = (self.forums.open, self.tabs_shown().map(|chat| chat.id));
        if let Some(chat) = open.or(tabs).filter(|chat| self.forums.next.contains_key(chat)) {
            let scroll = if open.is_some() { &self.forums.scroll } else { &self.forums.tabs.scroll };
            // The tabs stand in a row or below each other.
            let (rest, room) = (scroll.max_offset() + scroll.offset(), scroll.bounds().size);
            // PreloadHeightsCount
            if rest.x + rest.y < room.width.max(room.height) * 3. {
                self.load_topics(chat, cx);
            }
        }
        let Some(client) = self.client() else { return };
        let (folder, forums) = (self.folder, &self.forums);
        let unknown = |chat: &&Chat| {
            chat.forum
                && chat.lists.contains_key(&folder)
                && !forums.asked.contains(&chat.id)
                && !forums.topics.contains_key(&chat.id)
        };
        // Three at a time; the next frames take the other forums.
        let room = 3usize.saturating_sub(forums.asking);
        let new: Vec<i64> = self.chats.iter().filter(unknown).map(|chat| chat.id).take(room).collect();
        for chat in new {
            self.forums.asked.insert(chat);
            self.forums.asking += 1;
            cx.spawn(async move |this, cx| {
                let page = functions::get_forum_topics(chat, String::new(), 0, 0, 0, 20, client).await;
                let _ = this.update(cx, |this, cx| {
                    this.forums.asking = this.forums.asking.saturating_sub(1);
                    if let Ok(enums::ForumTopics::ForumTopics(page)) = page {
                        for topic in page.topics {
                            this.put_topic(topic, cx);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
    }
}

impl Rustgram {
    /// The open topic, if one is open.
    pub fn open_topic_info(&self) -> Option<&Topic> {
        let thread = self.thread.as_ref()?;
        self.forums.topic(thread.chat, thread.topic?)
    }

    /// Whether the open topic no longer accepts messages from the user.
    pub fn topic_closed(&self) -> bool {
        self.thread.as_ref().is_some_and(|thread| thread.topic.is_some_and(|id| self.topic_shut(thread.chat, id)))
    }

    /// The same for any topic
    pub fn topic_shut(&self, chat: i64, id: i32) -> bool {
        let manages = self.chat(chat).is_some_and(|chat| chat.manages);
        self.forums.topic(chat, id).is_some_and(|topic| topic.closed && !topic.own && !manages)
    }

    /// The topics of a group in a box: ChooseTopicBoxController.
    pub fn topic_picker(
        &self,
        chat: i64,
        query: &str,
        scale: f32,
        cx: &mut Context<Self>,
        pick: impl Fn(&mut Self, i64, &mut Window, &mut Context<Self>) + Clone + 'static,
    ) -> Div {
        let query = query.trim().to_lowercase();
        let manages = self.chat(chat).is_some_and(|chat| chat.manages);
        let topics = self.forums.topics.get(&chat).into_iter().flatten();
        let shown = topics.filter(|topic| !topic.hidden || manages);
        let shown = shown.filter(|topic| topic.name.to_lowercase().contains(&query)).map(|topic| topic.id as i64);
        let nothing = match self.forums.loading.contains(&chat) {
            true => t("lng_community_chat_loading"),
            false => crate::kit::lang::t("lng_topics_not_found"),
        };
        self.picker_of(shown.collect(), nothing, cx, pick, |id, row| {
            let Some(topic) = self.forums.topic(chat, id as i32) else { return row };
            let motion = self.motions.of(crate::media::power::EMOJI_CHAT);
            let own = crate::ui::custom_picture(topic.emoji, 21., scale, &self.custom, &self.files, &motion);
            // chooseTopicListItem
            row.h(px(44.))
                .pl(px(16.))
                .pr(px(24.))
                .child(div().flex_none().w(px(55. - 16.)).child(topic_icon(topic, own, &self.custom, false, 21.)))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(emoji::text(&topic.name)),
                )
        })
    }

    /// Whether messages of this topic of a chat are in front of the user.
    pub fn sees(&self, chat: i64, topic: i64) -> bool {
        self.active
            && self.selected == Some(chat)
            && self.thread.as_ref().is_none_or(|thread| thread.root == topic)
    }

    /// What the field says in a group with topics and in a bot with them:
    /// updateFieldPlaceholder. Nothing where it says the usual.
    pub fn topic_field_hint(&self) -> Option<SharedString> {
        let chat = self.selected.and_then(|id| self.chat(id)).filter(|_| self.editing.is_none())?;
        let id = match &self.thread {
            Some(thread) => thread.topic?,
            None if !chat.forum => {
                let strict = self.forums.tabs.strict.contains(&chat.id) && self.has_tabs(chat.id);
                return strict.then(|| t("lng_bot_off_thread_ph").into());
            }
            None => self.reply_to.as_ref().map_or(GENERAL, |to| (to.thread as i32).max(GENERAL)),
        };
        let name = match self.forums.topic(chat.id, id) {
            Some(topic) => topic.name.as_str(),
            None if id == GENERAL => "General",
            None => "Topic",
        };
        let words = if self.reply_to.is_some() { "lng_forum_reply_in" } else { "lng_forum_message_in" };
        Some(crate::kit::lang::tf(words, &[("topic", name)]).into())
    }

    /// Shows the topics of a group in place of the chats.
    pub fn open_forum(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let leaves = crate::app::layout::is_single(window) && self.selected.is_some();
        if leaves && self.record_first(window, cx, move |this, window, cx| this.open_forum(chat, window, cx)) {
            return;
        }
        self.clear_search(cx);
        self.search_tab_reset(cx);
        self.forum_begin(chat, cx);
        if leaves {
            self.leave_chat(cx);
        }
        cx.notify();
    }

    /// Opens a topic and then, unless it is zero, a message in it.
    pub fn open_topic(
        &mut self,
        chat: i64,
        id: i32,
        message: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let here = self.thread.as_ref().is_some_and(|t| t.chat == chat && t.topic == Some(id));
        let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.open_topic(chat, id, message, window, cx)
        };
        if !here && self.record_first(window, cx, again) {
            return;
        }
        self.clear_search(cx);
        self.search_tab_reset(cx);
        if self.forums.open != Some(chat) && !self.forums.tabs.chats.contains(&chat) {
            self.forum_begin(chat, cx);
        }
        if here {
            if message != 0 {
                self.jump_to(message, cx);
            }
            return;
        }
        let draft = id == DRAFT;
        self.enter_thread(topic_thread(chat, id, draft || self.td.is_none()), window, cx);
        if draft {
            return;
        }
        if let Some(topic) = self.forums.topic_mut(chat, id) {
            topic.unread = 0;
        } else {
            self.refresh_topic(chat, id, cx);
        }
        self.load_thread(message, cx);
    }

    /// Before something is sent: a topic that waits for its first message is
    /// made, and so is one for what is written to a bot past its topics
    /// (prepareSendAction). `then` sends again when the topic is there; what
    /// was written stays in the field until then. Returns whether to wait.
    pub fn topic_first(&mut self, cx: &mut Context<Self>, then: impl FnOnce(&mut Self, &mut Context<Self>) + 'static) -> bool {
        let Some(chat) = self.selected.filter(|_| self.editing.is_none()) else { return false };
        let draft = self.thread.as_ref().is_some_and(|thread| thread.topic == Some(DRAFT));
        let tabs = &self.forums.tabs;
        let bot = tabs.chats.contains(&chat) && !tabs.strict.contains(&chat) && !self.chat(chat).is_some_and(|chat| chat.forum);
        let topic = match &self.forums.draft {
            Some((_, topic)) if draft => topic.clone(),
            _ if bot && self.thread.is_none() && self.reply_to.is_none() => {
                Topic::looks(t("lng_bot_new_chat"), super::topic_box::next_color(model::now() as i32), 0)
            }
            _ => return false,
        };
        let root = self.thread.as_ref().map(|thread| thread.root);
        // Later, without a sound or with an effect: whoever asks sets it only
        // for as long as the call lasts.
        let how = self.how;
        let then = move |this: &mut Self, cx: &mut Context<Self>| {
            let before = std::mem::replace(&mut this.how, how);
            then(this, cx);
            this.how = before;
        };
        let Some(client) = self.client() else {
            let id = self.forums.make_up(chat, None, topic.name, topic.color);
            if let Some(made) = self.forums.topic_mut(chat, id) {
                made.emoji = topic.emoji;
            }
            self.topic_made(chat, id, cx);
            then(self, cx);
            return true;
        };
        self.forums.making.push(Box::new(then));
        if self.forums.making.len() > 1 {
            return true;
        }
        cx.spawn(async move |this, cx| {
            let icon = types::ForumTopicIcon { color: topic.color, custom_emoji_id: topic.emoji };
            let made = functions::create_forum_topic(chat, topic.name.clone(), !draft, icon, client).await;
            let _ = this.update(cx, |this, cx| {
                let sent = std::mem::take(&mut this.forums.making);
                match made {
                    Ok(enums::ForumTopicInfo::ForumTopicInfo(info)) => {
                        let id = info.forum_topic_id;
                        this.forums.place(chat, Topic { id, order: i64::MAX, own: true, ..topic });
                        this.refresh_topic(chat, id, cx);
                        if this.selected == Some(chat) && this.thread.as_ref().map(|thread| thread.root) == root {
                            this.topic_made(chat, id, cx);
                            sent.into_iter().for_each(|then| then(this, cx));
                        } else if draft {
                            // Something else is open by now: what was written waits there.
                            let text = this.draft_of(chat, DRAFT as i64);
                            this.put_draft(chat, id as i64, text);
                        }
                    }
                    Err(error) => this.notify_user(format!("{}: {}", t("own_topic_failed"), error.message), cx),
                }
            });
        })
        .detach();
        true
    }

    /// The open chat goes on as this topic, with what is in the field.
    fn topic_made(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        // What is in the field goes along and is no draft of the old place.
        let text = self.composer.read(cx).written();
        self.composer.update(cx, |input, cx| input.take(cx));
        self.save_draft(cx);
        self.forums.draft = None;
        let root = self.thread.as_ref().map_or(0, |thread| thread.root);
        if let Some(waiting) = self.passing.waiting.remove(&(chat, root)) {
            self.passing.waiting.insert((chat, id as i64), waiting);
        }
        if let Some(away) = self.passing.away.remove(&(chat, root)) {
            self.passing.away.insert((chat, id as i64), away);
        }
        self.thread = Some(topic_thread(chat, id, true));
        self.composer.update(cx, |input, cx| input.put(&text, cx));
        // It is the same section as before, so nothing slides.
        self.sections.main = Default::default();
        self.tabs_follow(chat, Some(id), cx);
        self.rebuild();
    }

    /// EmptyPainter::fillAboutTopic: what an empty topic says
    pub fn render_empty_topic(&self) -> Option<Div> {
        let thread = self.thread.as_ref().filter(|thread| thread.complete && !thread.loading && self.rows.is_empty())?;
        let topic = self.forums.topic(thread.chat, thread.topic?)?;
        let (title, words) = match topic.own {
            true => ("lng_forum_topic_created_title_my", "lng_forum_topic_created_body_my"),
            false => ("lng_forum_topic_created_title", "lng_forum_topic_created_body"),
        };
        // historyGroupAboutPadding and historyGroupAboutHeaderSkip
        let plate = div()
            .px(px(24.))
            .py(px(16.))
            .rounded(px(12.5))
            .bg(crate::kit::backdrop::service_at(&self.room_wall()))
            .text_color(c("msgServiceFg"))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .child(div().font_weight(FontWeight::SEMIBOLD).child(t(title)))
            .child(div().pb(px(10.)).text_center().child(t(words)));
        Some(div().absolute().inset_0().flex().items_center().justify_center().child(plate))
    }

    /// Opens the topic a message is in and scrolls to it.
    pub fn show_in_topic(
        &mut self,
        chat: i64,
        message: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let known = self
            .chat(chat)
            .and_then(|chat| chat.messages.iter().find(|m| m.id == message && m.thread != 0))
            .map(|m| m.thread as i32);
        if let Some(topic) = known {
            self.open_topic(chat, topic, message, window, cx);
            return;
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.open_forum(chat, window, cx);
            return;
        };
        let way = self.sections.next;
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_message(chat, message, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(enums::Message::Message(m)) => {
                    let topic = requests::thread_of(&m.topic_id).max(GENERAL as i64);
                    this.sections.next = way;
                    this.open_topic(chat, topic as i32, message, window, cx)
                }
                Err(_) => this.open_forum(chat, window, cx),
            });
        })
        .detach();
    }

    fn forum_begin(&mut self, chat: i64, cx: &mut Context<Self>) {
        self.forums.open = Some(chat);
        self.forums.next.insert(chat, (0, 0, 0));
        self.forums.scroll.set_offset(Default::default());
        self.load_topics(chat, cx);
    }

    /// Forum::requestTopics
    pub fn load_topics(&mut self, chat: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let at = self.forums.next.get(&chat).copied().unwrap_or_default();
        if !self.forums.loading.insert(chat) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let count = if at == (0, 0, 0) { FIRST } else { PAGE };
            let page = functions::get_forum_topics(chat, String::new(), at.0, at.1, at.2, count, client).await;
            let _ = this.update(cx, |this, cx| {
                this.forums.loading.remove(&chat);
                // After an error no more are asked for until the forum is opened again.
                this.forums.next.remove(&chat);
                match page {
                    Ok(enums::ForumTopics::ForumTopics(page)) => {
                        let next =
                            (page.next_offset_date, page.next_offset_message_id, page.next_offset_forum_topic_id);
                        if !page.topics.is_empty() && next != at && next != (0, 0, 0) {
                            this.forums.next.insert(chat, next);
                        }
                        for topic in page.topics {
                            this.put_topic(topic, cx);
                        }
                        // The box looks only among those that are here, so it gets all.
                        let boxed = matches!(this.dialog, Some(crate::kit::boxes::Dialog::Topic { chat: of, .. }) if of == chat);
                        if boxed && this.forums.next.contains_key(&chat) {
                            this.load_topics(chat, cx);
                        }
                    }
                    Err(error) => {
                        this.forums.tabs.begun.remove(&chat);
                        this.notify_user(say("own_could_not_load_the_topics", &[("message", &error.message)]), cx)
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// kTopicsSearchMinCount: whether there is anything to look for.
    pub fn topics_searched(&self, chat: i64) -> bool {
        self.forums.topics.get(&chat).is_some_and(|topics| topics.len() > 1)
    }

    /// Dialogs::Widget::searchTopics: Telegram looks among those that have
    /// not come yet.
    pub fn find_topics(&mut self, chat: i64, query: String, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_forum_topics(chat, query, 0, 0, 0, FIRST, client).await;
            let Ok(enums::ForumTopics::ForumTopics(page)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                for topic in page.topics {
                    this.put_topic(topic, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The topics of the chat that the search is limited to
    pub fn found_topics(&self, query: &str, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(chat) = self.global.inside.and_then(|id| self.chat(id)).filter(|chat| chat.forum) else {
            return Vec::new();
        };
        let query = words::words(query);
        let topics = self.forums.topics.get(&chat.id).into_iter().flatten();
        let found = topics.filter(|topic| !query.is_empty() && words::fits(&words::index(&topic.name), &query));
        found.map(|topic| self.topic_row(chat, topic, false, scale, cx)).collect()
    }

    fn put_topic(&mut self, raw: types::ForumTopic, cx: &mut Context<Self>) {
        let (chat, id) = (raw.info.chat_id, raw.info.forum_topic_id);
        let settings = raw.notification_settings;
        let topic = Topic {
            id,
            order: raw.order,
            pinned: raw.is_pinned,
            // What is on the screen is being read.
            unread: if self.sees(chat, id as i64) { 0 } else { raw.unread_count },
            read_outbox: raw.last_read_outbox_message_id,
            muted: (!settings.use_default_mute_for).then_some(settings.mute_for > 0),
            settings,
            last: raw.last_message.map(|m| crate::telegram::td::convert(&m, &self.chats, &self.people)),
            ..Topic::default()
        };
        self.forums.place(chat, topic);
        self.on_topic_info(raw.info, cx);
        let draft = raw.draft_message.as_ref().and_then(Draft::read);
        self.on_draft(chat, id as i64, draft, cx);
    }

    pub fn on_topic_info(&mut self, info: types::ForumTopicInfo, cx: &mut Context<Self>) {
        let emoji = info.icon.custom_emoji_id;
        if let Some(topic) = self.forums.topic_mut(info.chat_id, info.forum_topic_id) {
            topic.name = info.name;
            topic.color = info.icon.color;
            topic.emoji = emoji;
            topic.closed = info.is_closed;
            topic.hidden = info.is_hidden;
            topic.own = info.is_outgoing;
        } else if self.forums.topics.contains_key(&info.chat_id) {
            self.refresh_topic(info.chat_id, info.forum_topic_id, cx);
        }
        if emoji != 0 {
            let icon = Reaction { kind: ReactionKind::Custom(emoji), count: 0, chosen: false };
            self.want_custom(&[icon], cx);
        }
    }

    /// Something was read, pinned or muted in a topic. Returns whether its
    /// messages are open.
    pub fn on_topic(&mut self, update: types::UpdateForumTopic, cx: &mut Context<Self>) -> bool {
        let (chat, id) = (update.chat_id, update.forum_topic_id);
        if let Some(topic) = self.forums.topic_mut(chat, id) {
            topic.read_outbox = update.last_read_outbox_message_id;
            if topic.last.as_ref().is_some_and(|m| m.id <= update.last_read_inbox_message_id) {
                topic.unread = 0;
            }
            // The number of unread messages and the place are not told.
            self.refresh_topic(chat, id, cx);
        }
        let draft = update.draft_message.as_ref().and_then(Draft::read);
        self.on_draft(chat, id as i64, draft, cx);
        self.selected == Some(chat)
    }

    pub fn on_topic_message(&mut self, message: &types::Message, cx: &mut Context<Self>) {
        let chat = message.chat_id;
        let id = requests::thread_of(&message.topic_id);
        let forums = &self.forums;
        if id == 0 || !(forums.topics.contains_key(&chat) || forums.asked.contains(&chat)) {
            return;
        }
        let seen = message.is_outgoing || self.sees(chat, id);
        let last = crate::telegram::td::convert(message, &self.chats, &self.people);
        self.want_message_emoji(&last, cx);
        let known = self.forums.topic_mut(chat, id as i32).map(|topic| {
            topic.last = Some(last);
            topic.unread += !seen as i32;
        });
        // That is enough for the row in the list of chats. A new topic is
        // asked for, and so is every one of the open forum, for its place
        // among the others.
        let shown = self.forums.open == Some(chat) || self.tabs_shown().is_some_and(|open| open.id == chat);
        if known.is_none() || shown {
            self.refresh_topic(chat, id as i32, cx);
        }
    }

    pub fn on_topic_deletion(&mut self, chat: i64, messages: &[i64], cx: &mut Context<Self>) {
        let Some(topics) = self.forums.topics.get(&chat) else { return };
        let gone = |topic: &&Topic| topic.last.as_ref().is_some_and(|m| messages.contains(&m.id));
        let ids: Vec<i32> = topics.iter().filter(gone).map(|topic| topic.id).collect();
        for id in ids {
            self.refresh_topic(chat, id, cx);
        }
    }

    /// Asks for a topic again, once for all that happens at the same time.
    pub fn refresh_topic(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        if !self.forums.stale.insert((chat, id)) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, _| this.forums.stale.remove(&(chat, id)));
            if let Ok(enums::ForumTopic::ForumTopic(topic)) =
                functions::get_forum_topic(chat, id, client).await
            {
                let _ = this.update(cx, |this, cx| {
                    this.put_topic(topic, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// openChildList: the topics stand beside the photos of the chats. Where
    /// there is room for photos only, they take the place of the chats, and
    /// a window of the topics has no chats.
    pub fn topics_beside(&self, narrow: bool, cx: &Context<Self>) -> Option<i64> {
        let forum = self.forums.open.filter(|_| !narrow && !self.searching(cx))?;
        (!self.room_lists(Room::Forum(forum))).then_some(forum)
    }

    /// The topics in the place of the list of chats, or beside it.
    pub fn render_topics(
        &self,
        forum: i64,
        width: f32,
        narrow: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let chat = self.chat(forum)?;
        let rows: Vec<_> = self
            .forums
            .topics
            .get(&forum)
            .into_iter()
            .flatten()
            .filter(|topic| !topic.hidden || chat.manages)
            .map(|topic| {
                let row = self.topic_row(chat, topic, narrow, scale, cx);
                // Only those who manage the group still see it.
                let row = div()
                    .id(("topic-place", topic.id as u64))
                    .flex_none()
                    .when(topic.hidden, |el| el.opacity(0.5))
                    .child(row);
                let row = self.takes_messages(forum, topic.id, row, cx);
                if topic.pinned && chat.manages {
                    self.movable_topic(row, (forum, topic.id as i64), topic.name.clone(), width, false, cx)
                } else {
                    row
                }
            })
            .collect();
        let note = match (rows.is_empty(), self.forums.loading.contains(&forum)) {
            (false, _) => None,
            (true, true) => Some(t("lng_community_chat_loading")),
            (true, false) => Some(t("lng_forum_no_topics")),
        };
        // _emptyTopicsButton
        let empty = rows.is_empty() && note.is_some_and(|_| !self.forums.loading.contains(&forum));
        let line = |top: f32| {
            div().absolute().left(px(4.)).right(px(3.)).top(px(top)).h(px(LINE)).truncate()
        };
        let top = div()
            .flex_none()
            .h(px(TOP_BAR))
            .flex()
            .bg(c("topBarBg"))
            .border_b_1()
            .border_color(c("shadowFg"))
            .children((!self.room_lists(Room::Forum(forum))).then(|| {
                div()
                    .id("leave-forum")
                    .flex_none()
                    .w(px(if narrow { width } else { 48. }))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon("info_back", c("menuIconFg"), scale))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.forums.open = None;
                        cx.notify();
                    }))
            }))
            .when(!narrow, |el| {
                el.child(
                    div()
                        .id("forum-title")
                        .when(self.room_lists(Room::Forum(forum)), |el| el.ml(px(12.)))
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.open_profile(forum, cx)))
                        .child(
                            line(8.)
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("dialogsNameFg"))
                                .child(emoji::text(&chat.title)),
                        )
                        .child(
                            line(28.)
                                .text_color(c("windowSubTextFg"))
                                .child(chat.status.clone()),
                        ),
                )
                .children(chat.joined.then(|| {
                    div()
                        .id("forum-add")
                        .flex_none()
                        .w(px(36.))
                        .h_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icon("menu_add", c("menuIconFg"), scale))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.topic_ask(forum, None, window, cx)
                        }))
                }))
                .child(
                    div()
                        .id("forum-menu")
                        .relative()
                        .flex_none()
                        .w(px(44.))
                        .h_full()
                        .cursor_pointer()
                        .child(
                            icon("title_menu_dots", c("menuIconFg"), scale)
                                .absolute()
                                .left(px(16.))
                                .top(px(17.)),
                        )
                        .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                            this.open_chat_menu(forum, event.position(), cx)
                        })),
                )
            });
        let list = div()
            .id("topics")
            .track_scroll(&self.forums.scroll)
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .on_drop(cx.listener(|this, drag: &crate::chats::tidy::DragTopic, _, cx| {
                this.drop_topic_here(drag, cx)
            }))
            .children(rows)
            .children(note.filter(|_| !narrow).map(|note| {
                div()
                    .p(px(20.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(16.))
                    .text_center()
                    .text_color(c("windowSubTextFg"))
                    .child(note)
                    .when(empty && chat.joined, |el| {
                        el.child(active_button("empty-forum-add", t("lng_forum_create_topic")).on_click(cx.listener(
                            move |this, _, window, cx| this.topic_ask(forum, None, window, cx),
                        )))
                    })
            }));
        // The fingers lead back to the chats.
        let list = div()
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(list)
            .child(crate::kit::scroll::bar(&self.forums.scroll).long())
            .child(self.list_gestures(cx));
        let base = div().flex_none().flex().flex_col().w(px(width)).h_full();
        Some(base.bg(c("dialogsBg")).child(top).child(list))
    }

    /// forumTopicRow
    fn topic_row(
        &self,
        chat: &Chat,
        topic: &Topic,
        narrow: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (forum, id) = (chat.id, topic.id);
        let active = self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.chat == forum && thread.topic == Some(id));
        let pick = |name: &str| c(&if active { format!("{name}Active") } else { name.to_string() });
        let muted = topic.muted.unwrap_or(chat.muted);
        let last = topic.last.as_ref();
        let draft = self
            .draft_of(forum, id as i64)
            .filter(|draft| !draft.text.text.is_empty() && !active);
        let service = pick("dialogsTextFgService");
        let (author, author_fg) = match (&draft, last) {
            (Some(_), _) => (t("own_draft").to_string(), c("dialogsDraftFg")),
            (None, Some(m)) if m.out => (t("own_you_2").into(), service),
            (None, Some(m)) if !m.sender.is_empty() => {
                let name = m.sender.split_whitespace().next().unwrap_or(&m.sender);
                (format!("{name}:"), service)
            }
            _ => (String::new(), service),
        };
        let date = draft.as_ref().map(|draft| draft.date).or(last.map(|m| m.date));
        let moving = self.own_emoji(last.filter(|_| draft.is_none()));
        let preview = draft
            .map(|draft| draft.text.text.replace('\n', " "))
            .or(last.map(Message::preview))
            .unwrap_or_default();
        let count = (topic.unread > 0).then(|| {
            let bg = if muted { "dialogsUnreadBgMuted" } else { "dialogsUnreadBg" };
            badge(topic.unread.to_string(), pick(bg), pick("dialogsUnreadFg"), 19.).px(px(5.))
        });
        let own = self.topic_emoji(topic.emoji, 21., scale);
        let picture = topic_icon(topic, own, &self.custom, active, 21.).absolute().top(px(7.));
        let mark = |name, color, top: f32| {
            div().flex_none().pl(px(4.)).pt(px(top)).child(icon(name, pick(color), scale))
        };
        let row = div()
            .id(("topic", id as u64))
            .relative()
            .flex_none()
            .w_full()
            .h(px(54.))
            .cursor_pointer()
            .map(|el| {
                if active {
                    el.bg(c("dialogsBgActive"))
                } else {
                    el.hover(|s| s.bg(c("dialogsBgOver")))
                }
            })
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                match event.modifiers().control {
                    true => this.room_ask(Room::Topic(forum, id), window, cx),
                    false => {
                        this.view_as_topics(forum, true, cx);
                        this.open_topic(forum, id, 0, window, cx)
                    }
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    this.menu = None;
                    this.chat_menu = None;
                    this.mute_forget();
                    this.forums.menu = Some((forum, id, event.position));
                    cx.notify();
                }),
            );
        let row = row.child(crate::kit::anim::ripple_of("ripple", crate::kit::anim::Shape::Rect, "dialogsRippleBg"));
        if narrow {
            return row
                .child(picture.left(px(22.)))
                .children(count.map(|count| count.absolute().right(px(4.)).top(px(29.))))
                .into_any_element();
        }
        let line = || div().absolute().left(px(39.)).right(px(10.)).flex();
        row.child(picture.left(px(10.)))
            .child(
                line()
                    .top(px(7.)) // nameTop
                    .h(px(LINE))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(pick("dialogsNameFg"))
                                    .child(emoji::text(&topic.name)),
                            )
                            .when(topic.closed, |el| {
                                el.child(mark("dialogs_dialogs_lock_on", "dialogsUnreadBgMuted", 0.))
                            })
                            .when(muted, |el| {
                                el.child(mark("dialogs_dialogs_mute", "dialogsUnreadBgMuted", 5.))
                            }),
                    )
                    .children(date.map(|date| {
                        div()
                            .flex_none()
                            .ml(px(5.))
                            .text_color(pick("dialogsDateFg"))
                            .child(model::list_date(date))
                    })),
            )
            .child(
                line()
                    .top(px(29.)) // textTop
                    .h(px(19.))
                    .gap(px(5.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .h(px(LINE))
                            .flex()
                            .when(!author.is_empty(), |el| {
                                el.child(
                                    div()
                                        .flex_none()
                                        .mr(px(3.))
                                        .whitespace_nowrap()
                                        .text_color(author_fg)
                                        .child(emoji::text(&author)),
                                )
                            })
                            .child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_color(pick("dialogsTextFg"))
                                    .child(emoji::text_with(&preview, moving)),
                            ),
                    )
                    .when(count.is_none() && topic.pinned, |el| {
                        el.child(icon("dialogs_dialogs_pinned", pick("dialogsUnreadBgMuted"), scale))
                    })
                    .children(count),
            )
            .into_any_element()
    }

    pub fn render_topic_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (forum, id, at) = self.forums.menu?;
        let close = |this: &mut Self, cx: &mut Context<Self>| {
            this.forums.menu = None;
            cx.notify();
        };
        if id == DRAFT {
            // Only the name and the icon are there to change.
            let words = t("lng_forum_topic_edit");
            let item = menu_item("topic-name", "menu_edit", words, scale);
            let item = item.on_click(cx.listener(move |this, _, window, cx| this.topic_ask(forum, Some(id), window, cx)));
            return Some(popup(at, vec![item], cx.listener(move |this, _, _, cx| close(this, cx))));
        }
        if let Some(menu) = self.mute_menu((forum, Some(id)), at, scale, cx) {
            return Some(menu);
        }
        let (chat, topic) = (self.chat(forum)?, self.forums.topic(forum, id)?);
        let mut items = Vec::new();
        items.push(room_item("topic-window", scale).on_click(cx.listener(move |this, _, window, cx| {
            this.forums.menu = None;
            this.room_ask(Room::Topic(forum, id), window, cx)
        })));
        let mut add = |key, icon, label, act: fn(&mut Self, i64, i32, &mut Context<Self>)| {
            items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.forums.menu = None;
                    act(this, forum, id, cx);
                    cx.notify();
                },
            )));
        };
        if chat.manages {
            let (name, label) = if topic.pinned {
                ("menu_unpin", t("lng_context_unpin_from_top"))
            } else {
                ("menu_pin", t("lng_context_pin_msg"))
            };
            add("topic-pin", name, label, Self::pin_topic);
        }
        if topic.muted.unwrap_or(chat.muted) {
            add("topic-mute", "menu_unmute", t("lng_context_unmute"), |this, chat, id, cx| {
                this.mute_topic(chat, id, 0, cx)
            });
        } else {
            let look = if self.mute_silent((forum, Some(id))) { "menu_silent" } else { "menu_mute" };
            let words = t("own_mute_notifications");
            items.push(self.mute_item(menu_item("topic-mute", look, words, scale), (forum, Some(id)), at, scale, cx));
        }
        let mut add = |key, icon, label, act: fn(&mut Self, i64, i32, &mut Context<Self>)| {
            items.push(menu_item(key, icon, label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.forums.menu = None;
                    act(this, forum, id, cx);
                    cx.notify();
                },
            )));
        };
        if topic.unread > 0 {
            add("topic-read", "menu_read", t("lng_context_mark_read"), Self::read_topic);
        }
        add("topic-link", "menu_link", t("own_copy_the_link"), Self::copy_topic_link);
        if chat.manages || topic.own {
            let (name, label) = if topic.closed {
                ("menu_unarchive", t("own_reopen_the_topic"))
            } else {
                ("menu_block", t("lng_forum_topic_close"))
            };
            add("topic-close", name, label, Self::close_topic);
        }
        if self.may_export(forum) {
            let words = t("lng_profile_export_topic");
            items.push(menu_item("topic-export", "menu_export", words, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.forums.menu = None;
                    this.export_ask(crate::export::What::Chat { chat: forum, topic: Some(id) }, window, cx)
                },
            )));
        }
        if chat.manages || topic.own {
            let words = t("lng_forum_topic_edit");
            items.push(menu_item("topic-name", "menu_edit", words, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.forums.menu = None;
                    // The general topic has no icon to choose.
                    if id == GENERAL {
                        this.ask_manage(forum, crate::groups::manage::Page::Topic(Some(id)), window, cx)
                    } else {
                        this.topic_ask(forum, Some(id), window, cx)
                    }
                },
            )));
        }
        if chat.manages {
            let words = t("own_unpin_all_messages");
            items.push(menu_item("topic-unpin", "menu_unpin", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.forums.menu = None;
                    let sure = crate::groups::manage::Sure::UnpinTopic { chat: forum, id };
                    this.ask(crate::kit::boxes::Dialog::Sure(sure), window, cx)
                }),
            ));
        }
        if chat.manages && id == GENERAL {
            let (name, label) = if topic.hidden {
                ("menu_unarchive", t("own_show_the_topic_to"))
            } else {
                ("menu_archive", t("own_hide_the_topic"))
            };
            items.push(menu_item("topic-hide", name, label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.forums.menu = None;
                    this.hide_topic(forum, id, cx);
                    cx.notify();
                },
            )));
        }
        // The general topic is always there.
        if chat.manages && id != GENERAL {
            let words = t("own_delete_the_topic");
            items.push(menu_item("topic-drop", "menu_delete", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.forums.menu = None;
                    let sure = crate::groups::manage::Sure::DropTopic { chat: forum, id };
                    this.ask(crate::kit::boxes::Dialog::Sure(sure), window, cx)
                }),
            ));
        }
        Some(popup(
            at,
            items,
            cx.listener(move |this, _, _, cx| close(this, cx)),
        ))
    }

    pub fn forget_topic(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        self.forums.forget(chat, id);
        self.sections.forget_topic(chat, id);
        if self.thread.as_ref().is_some_and(|t| t.chat == chat && t.topic == Some(id)) {
            // The tabs lead back to all the messages.
            match self.forums.tabs.chats.contains(&chat) {
                true => {
                    self.switch(Some(chat), None, cx);
                    self.load_history(chat, cx);
                }
                false => self.leave_chat(cx),
            }
        }
        cx.notify();
    }

    fn pin_topic(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let Some(mut topic) = self.forums.topic(chat, id).cloned() else { return };
        topic.pinned = !topic.pinned;
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::toggle_forum_topic_is_pinned(chat, id, topic.pinned, client);
            self.attempt(t("own_chat_theme_failed"), cx, request);
        } else {
            self.forums.place(chat, topic);
        }
    }

    /// Hides the general topic from the members, or shows it again.
    fn hide_topic(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(topic) = self.forums.topic_mut(chat, id) else { return };
        let hidden = !topic.hidden;
        if let Some(client) = client {
            let request = functions::toggle_general_forum_topic_is_hidden(chat, hidden, client);
            self.attempt(t("own_chat_theme_failed"), cx, request);
        } else {
            topic.hidden = hidden;
        }
    }

    fn close_topic(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        let Some(topic) = self.forums.topic_mut(chat, id) else { return };
        let closed = !topic.closed;
        if let Some(client) = client {
            let request = functions::toggle_forum_topic_is_closed(chat, id, closed, client);
            self.attempt(t("own_chat_theme_failed"), cx, request);
        } else {
            topic.closed = closed;
        }
    }

    /// No notifications from a topic for so many seconds
    pub fn mute_topic(&mut self, chat: i64, id: i32, seconds: i32, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        let Some(topic) = self.forums.topic_mut(chat, id) else { return };
        topic.muted = Some(seconds > 0);
        topic.settings.use_default_mute_for = false;
        topic.settings.mute_for = seconds;
        let settings = topic.settings.clone();
        if let Some(client) = client {
            let request =
                functions::set_forum_topic_notification_settings(chat, id, settings, client);
            self.attempt(t("own_could_not_change_the_notifications"), cx, request);
        }
    }

    fn read_topic(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        let Some(topic) = self.forums.topic_mut(chat, id) else { return };
        topic.unread = 0;
        if let (Some(client), Some(last)) = (client, topic.last.as_ref().map(|m| m.id)) {
            let source = Some(enums::MessageSource::ForumTopicHistory);
            let request = functions::view_messages(chat, vec![last], source, true, client);
            self.request(cx, request);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_names_the_topic_of_the_last_message_first() {
        let topic = |id, date, unread| {
            let last = Some(Message { date, ..Message::default() });
            Topic { id, unread, last, ..Topic::default() }
        };
        let known = [topic(1, 10, 0), topic(2, 30, 2), topic(3, 20, 0), Topic { hidden: true, ..topic(4, 40, 1) }];
        let ids = |front| {
            let (recent, jump) = recent_topics(&known, front);
            (recent.iter().map(|topic| topic.id).collect::<Vec<_>>(), jump)
        };
        assert_eq!(ids(None), (vec![2, 3, 1], None));
        // Nothing is unread in the third one, so there is nowhere to jump.
        assert_eq!(ids(Some(3)), (vec![3, 2, 1], None));
        assert_eq!(ids(Some(2)), (vec![2, 3, 1], Some(2)));
        assert_eq!(ids(Some(4)), (vec![2, 3, 1], None));
    }

    #[test]
    fn a_topic_that_waits_belongs_to_its_chat() {
        let mut forums = Forums { draft: Some((7, Topic::draft("a", 0, 0))), ..Forums::default() };
        assert!(forums.topic(7, DRAFT).is_some() && forums.topic(8, DRAFT).is_none());
        // It is not among the others.
        assert_eq!(forums.listed(7).count(), 0);
        forums.place(7, Topic { id: 3, ..Topic::default() });
        assert_eq!(forums.topic(7, 3).map(|topic| topic.id), Some(3));
    }

    #[test]
    fn topics_keep_their_order() {
        let mut forums = Forums::default();
        let topic = |id, order, pinned| Topic { id, order, pinned, ..Topic::default() };
        for topic in [topic(1, 5, false), topic(2, 9, false), topic(3, 1, true), topic(1, 10, false)]
        {
            forums.place(7, topic);
        }
        let ids: Vec<i32> = forums.topics[&7].iter().map(|topic| topic.id).collect();
        assert_eq!(ids, [3, 1, 2]);
        assert!(forums.topic(8, 1).is_none());
    }

    #[test]
    fn bubbles_have_a_letter() {
        assert_eq!(letter("🚀 релизы"), "Р");
        assert_eq!(letter("🚀"), "");
        assert_ne!(bubble(0x6FB9F0), bubble(12345));
    }

    #[test]
    fn made_up_topics_have_messages() {
        let chats = model::demo();
        let chat = chats.iter().find(|chat| chat.forum).unwrap();
        let mut forums = Forums::default();
        forums.add_demo(chat);
        assert!(forums.topics[&chat.id].iter().all(|topic| topic.last.is_some()));
    }
}
