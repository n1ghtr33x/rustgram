//! What is passed on: the bar above the composer with what waits to go to the
//! chat, whether names and captions go along, and the box where the chats are
//! chosen.

use crate::{
    kit::boxes::Dialog,
    chats::rows::veiled_text,
    kit::emoji,
    kit::input::{InputEvent, TextInput},
    kit::lang::{t, tf, tn},
    kit::theme::c,
    messages::forward::{Parcel, finding},
    messages::later::How,
    messages::quotes::Replied,
    messages::thumb,
    telegram::model::{self, ALL, Message},
    telegram::td::fill,
    telegram::written::Written,
    ui::{Rustgram, field_bar, menu_item, popup, strip_tab},
};
use gpui::{AnyElement, Context, Div, Entity, Pixels, Point, Window, div, prelude::*, px};
use std::collections::HashMap;
use tdlib_rs::{enums::MessageContent, types};

/// What waits above the composer of a chat
#[derive(Clone)]
pub struct Waiting {
    pub parcel: Parcel,
    /// Without the captions too
    pub bare: bool,
}

#[derive(Default)]
pub struct Passing {
    /// By chat and topic or post, like the texts of `chats/drafts.rs`
    pub waiting: HashMap<(i64, i64), Waiting>,
    /// Messages of other chats that the next message answers, with their chats
    pub away: HashMap<(i64, i64), (i64, Message)>,
    /// Whether the box asks where to answer, and passes nothing on
    pub answers: bool,
    /// Where the menu of the bar is open
    pub menu: Option<Point<Pixels>>,
    /// In the box: the folder whose chats are shown, what is written to go
    /// before the messages, and whether they lose their captions
    pub folder: i32,
    comment: Option<Entity<TextInput>>,
    pub bare: bool,
    /// The chat whose menu is open there, and where
    pub mark: Option<(i64, Point<Pixels>)>,
    /// Where the menu of the button that sends is open
    pub ways: Option<Point<Pixels>>,
}

/// What TDLib is told about messages that are passed on
#[derive(Debug, PartialEq)]
pub struct Request {
    pub ids: Vec<i64>,
    pub options: Option<types::MessageSendOptions>,
    /// As messages of the user, without a word of who wrote them
    pub copy: bool,
    pub bare: bool,
}

/// TDLib keeps the captions unless the messages are copies, so without them
/// the names never go along: Data::ForwardOptions has no such choice either.
pub fn request(parcel: &Parcel, bare: bool, how: How) -> Request {
    let mut ids: Vec<i64> = parcel.messages.iter().map(|message| message.id).collect();
    // They have to be in this order.
    ids.sort_unstable();
    ids.dedup();
    // An effect belongs to what is written.
    let options = How { effect: 0, ..how }.times(ids.len()).options();
    Request { ids, options, copy: parcel.nameless || bare, bare }
}

/// ItemsForwardCaptionsCount: how many of the messages have a caption
fn captions<'a>(messages: impl IntoIterator<Item = &'a Message>) -> usize {
    let has = |m: &&Message| (m.media.is_some() || m.card.is_some()) && !m.text.is_empty();
    messages.into_iter().filter(has).count()
}

/// The names of those who wrote the messages first, each once
fn authors<'a>(messages: impl IntoIterator<Item = &'a Message>) -> Vec<&'a str> {
    let mut found: Vec<(i64, &str)> = Vec::new();
    for message in messages {
        let one = match &message.origin {
            Some(origin) => (origin.id, origin.name.as_str()),
            None => (message.sender_id, message.sender.as_str()),
        };
        if !found.iter().any(|known| if one.0 == 0 { *known == one } else { known.0 == one.0 }) {
            found.push(one);
        }
    }
    found.into_iter().map(|(_, name)| name).collect()
}

/// The first line of the bar: ForwardPanel::updateTexts
fn title(nameless: bool, names: &[&str]) -> String {
    match names {
        _ if nameless => t("lng_forward_sender_names_removed").into(),
        [] => String::new(),
        [one] => one.to_string(),
        [one, two] => tf("lng_forwarding_from_two", &[("user", one), ("second_user", two)]),
        [first, ..] => tn("lng_forwarding_from", names.len() as i64 - 1, &[("user", first)]),
    }
}

/// editToNextOption: the names go, then the captions, and all is back again.
fn next(nameless: bool, bare: bool, captions: usize) -> (bool, bool) {
    match (nameless, bare) {
        (false, _) => (true, false),
        (true, false) if captions > 0 => (true, true),
        _ => (false, false),
    }
}

/// Whether a message of `from` is one of the chat and the topic where it is
/// answered
fn at_home(from: i64, message: &Message, (chat, root): (i64, i64)) -> bool {
    from == chat && (root == 0 || message.thread == root)
}

impl Rustgram {
    pub fn passing_key(&self) -> Option<(i64, i64)> {
        let chat = self.selected.filter(|_| self.can_write())?;
        Some((chat, self.thread.as_ref().map_or(0, |thread| thread.root)))
    }

    /// The messages as they are now: what has been edited since has its new
    /// contents, and what has been deleted is left out.
    fn passing_now<'a>(&'a self, parcel: &'a Parcel) -> Vec<&'a Message> {
        let chat = self.chat(parcel.from);
        let now = |old: &'a Message| {
            let Some(chat) = chat else { return Some(old) };
            let found = chat.messages.iter().find(|message| message.id == old.id);
            // Between those that are loaded without gaps it would be known.
            let first = chat.messages.first().map_or(i64::MAX, |first| first.id.max(chat.start));
            let gone = chat.messages.last().is_some_and(|last| (first..last.id).contains(&old.id));
            found.or((!gone).then_some(old))
        };
        parcel.messages.iter().filter_map(now).collect()
    }

    /// Whether something waits to go to the open chat.
    pub fn passing_waits(&self) -> bool {
        !self.passing_shown().is_empty()
    }

    /// What waits to go to the open chat
    pub fn passing_shown(&self) -> Vec<&Message> {
        let waiting = self.passing_key().and_then(|key| self.passing.waiting.get(&key));
        waiting.map(|waiting| self.passing_now(&waiting.parcel)).unwrap_or_default()
    }

    /// What waits for the open chat, to be sent.
    pub fn passing_take(&mut self) -> Option<Waiting> {
        let key = self.passing_key()?;
        let mut waiting = self.passing.waiting.remove(&key)?;
        waiting.parcel.messages = self.passing_now(&waiting.parcel).into_iter().cloned().collect();
        self.passing.menu = None;
        Some(waiting).filter(|waiting| !waiting.parcel.messages.is_empty())
    }

    /// ShowReplyToChatBox: asks for the chat where a message is answered.
    pub fn passing_answer(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        let Some(from) = self.selected else { return };
        self.ask_forward(Parcel { from, messages: vec![message], nameless: false, may_hide: false, at: None }, window, cx);
        self.passing.answers = true;
    }

    /// The chat or the topic where it is answered was chosen and is open: its own
    /// messages are answered there as usual.
    pub fn passing_answers(
        &mut self,
        place: (i64, i64),
        (from, message): (i64, Message),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if at_home(from, &message, place) {
            return self.start_reply(message, window, cx);
        }
        self.cancel_edit(cx);
        // Nor does the answer of the draft come later in its place.
        (self.reply_to, self.drafts.reply) = (None, 0);
        self.passing.away.insert(place, (from, message));
    }

    /// The message of another chat that is answered in the open one
    pub fn passing_away(&self) -> Option<&Message> {
        let key = self.passing_key().filter(|_| self.reply_to.is_none())?;
        self.passing.away.get(&key).map(|(_, message)| message)
    }

    pub fn passing_away_take(&mut self) -> Option<(i64, Message)> {
        self.passing_key().and_then(|key| self.passing.away.remove(&key))
    }

    /// What is sent to the chat answers `answered`, or what waits here for that.
    /// Under an edit it waits on.
    pub fn replied(&mut self, chat: i64, answered: Option<i64>) -> Option<Replied> {
        let free = self.selected == Some(chat) && self.reply_to.is_none() && self.editing.is_none();
        match answered {
            Some(id) => Some(Replied::Here(id, self.take_quoted(id))),
            None if free => self.passing_away_take().map(Box::new).map(Replied::Away),
            None => None,
        }
    }

    /// Telegram did not take them: they wait again, unless others do by now.
    pub fn passing_back(&mut self, chat: i64, root: i64, waiting: Waiting) {
        self.passing.waiting.entry((chat, root)).or_insert(waiting);
    }

    /// ApiWrap::finishForwarding: what waits goes after whatever was sent.
    pub fn passing_go(&mut self, chat: i64, cx: &mut Context<Self>) {
        // In slow mode it waits on, and nothing of it is lost.
        if let Some(text) = self.slow_refusal(chat, true, &self.passing_shown()).filter(|_| self.passing_waits()) {
            return self.notify_user(text, cx);
        }
        let count = self.passing_shown().len();
        if count > 0 && !self.star_may_send(&[chat], count, cx, move |this, _, cx| this.passing_go(chat, cx)) {
            return;
        }
        if let Some(waiting) = self.passing_take() {
            self.forward_to(waiting, chat, self.topic(chat), None, None, cx);
        }
    }

    /// A message has other contents, or none when it is gone: the copies that
    /// wait follow, and what is hidden from now on does not stay in sight.
    pub fn passing_changed(&mut self, chat: i64, id: i64, content: Option<&MessageContent>) {
        let change = |parcel: &mut Parcel| {
            parcel.messages.retain_mut(|message| match content {
                Some(content) if message.id == id => {
                    fill(message, content);
                    true
                }
                _ => message.id != id,
            });
        };
        self.passing.waiting.values_mut().map(|waiting| &mut waiting.parcel).filter(|parcel| parcel.from == chat).for_each(change);
        // So does what the open box is about to send.
        let asked = self.open_box(|dialog| match dialog {
            Dialog::Forward { parcel, .. } if parcel.from == chat => Some(parcel),
            _ => None,
        });
        asked.into_iter().for_each(change);
        self.passing.waiting.retain(|_, waiting| !waiting.parcel.messages.is_empty());
    }

    /// Esc takes the menu away, then what waits: HistoryWidget::escape.
    pub fn passing_escape(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.close_corner_menu() {
            let free = self.editing.is_none()
                && self.chosen.ids.is_empty()
                && self.menu.is_none()
                && self.send_menu.is_none()
                && self.commands_open.is_none()
                && !self.panel.open;
            if free && self.passing_away().is_some() {
                self.passing_away_take();
            } else if free && self.passing_waits() {
                self.passing_drop();
            } else {
                return false;
            }
        }
        cx.notify();
        true
    }

    fn passing_drop(&mut self) {
        self.passing.menu = None;
        if let Some(key) = self.passing_key() {
            self.passing.waiting.remove(&key);
        }
    }

    fn passing_set(&mut self, nameless: bool, bare: bool, cx: &mut Context<Self>) {
        self.passing.menu = None;
        if let Some(waiting) = self.passing_key().and_then(|key| self.passing.waiting.get_mut(&key))
            && waiting.parcel.may_hide
        {
            (waiting.parcel.nameless, waiting.bare) = (nameless || bare, bare);
        }
        cx.notify();
    }

    /// The bar above the composer: ForwardPanel.
    pub fn passing_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let waiting = self.passing.waiting.get(&self.passing_key()?)?;
        let messages = self.passing_now(&waiting.parcel);
        let first = *messages.first()?;
        let (nameless, bare) = (waiting.parcel.nameless || waiting.bare, waiting.bare);
        let captions = captions(messages.iter().copied());
        let title = title(nameless, &authors(messages.iter().copied()));
        let one = messages.len() == 1;
        let words = match one {
            true if bare && captions > 0 => {
                emoji::text(&Message { text: String::new(), entities: Vec::new(), ..first.clone() }.preview())
            }
            true => veiled_text(&first.covered(), self.own_marks(&first.marks())),
            false => emoji::text(&tn("lng_forward_messages", messages.len() as i64, &[])),
        };
        let picture = thumb::of(first).filter(|_| one);
        let picture = picture.and_then(|(media, hidden)| thumb::square(media, hidden, &self.files, 32.));
        let bar = field_bar("chat_input_forward", &title, words, picture, scale, cx, |this, cx| {
            this.passing_drop();
            cx.notify();
        });
        let open = div()
            .id("passing-bar")
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .right(px(49.))
            .cursor_pointer()
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                this.passing.menu = Some(event.position());
                cx.notify();
            }))
            .on_mouse_down(gpui::MouseButton::Right, cx.listener(move |this, _, _, cx| {
                let (nameless, bare) = next(nameless, bare, captions);
                this.passing_set(nameless, bare, cx);
            }));
        Some(bar.child(open).into_any_element())
    }

    /// What can be done with the messages that wait: the rows of
    /// AddForwardOptions in history_view_draft_options.cpp.
    /// ponytail: a menu instead of the box, which also shows the messages.
    pub fn passing_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.passing.menu?;
        let waiting = self.passing.waiting.get(&self.passing_key()?)?;
        let messages = self.passing_now(&waiting.parcel);
        let (nameless, bare) = (waiting.parcel.nameless || waiting.bare, waiting.bare);
        let mut items = Vec::new();
        if waiting.parcel.may_hide {
            items.extend(hiding(&messages, nameless, bare).into_iter().enumerate().map(|(i, row)| {
                let (name, label, nameless, bare) = row;
                menu_item(("passing", i), name, label, scale)
                    .on_click(cx.listener(move |this, _, _, cx| this.passing_set(nameless, bare, cx)))
            }));
        }
        let (other, remove) = (t("lng_forward_action_change_recipient"), t("lng_forward_action_remove"));
        items.push(
            menu_item("passing-other", "chat_input_replace", other, scale).on_click(
                cx.listener(|this, _, window, cx| {
                    if let Some(waiting) = this.passing_take() {
                        this.ask_forward(waiting.parcel, window, cx);
                        this.passing.bare = waiting.bare;
                    }
                }),
            ),
        );
        let remove = menu_item("passing-remove", "menu_delete", remove, scale);
        items.push(remove.text_color(c("attentionButtonFg")).on_click(cx.listener(|this, _, _, cx| {
            this.passing_drop();
            cx.notify();
        })));
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.passing.menu = None;
                cx.notify();
            }),
        ))
    }

    /// The box for the chats begins anew.
    pub fn passing_begin(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let comment = cx.new(|cx| TextInput::new(t("lng_photos_comment"), cx).multiline());
        cx.subscribe_in(&comment, window, |this, field, event, window, cx| match event {
            InputEvent::Submitted => this.passing_submit(How::default(), window, cx),
            InputEvent::Link => this.ask_link(field.clone(), window, cx),
            InputEvent::Code => this.ask_code(field.clone(), window, cx),
            _ => cx.notify(),
        })
        .detach();
        (self.passing.folder, self.passing.bare) = (ALL, false);
        (self.passing.comment, self.passing.mark, self.passing.menu) = (Some(comment), None, None);
        (self.passing.ways, self.passing.answers) = (None, false);
    }

    /// Whether a part of the chat has to be chosen for what is passed on: a
    /// topic, or somebody who writes to the user's channel.
    pub fn passing_parts(&self, chat: i64) -> bool {
        self.letters.is_ours(chat) || self.chat(chat).is_some_and(|chat| chat.forum)
    }

    /// A chat in the box was clicked while none was marked: it opens and the
    /// messages wait there. The user's own notes get them at once.
    pub fn passing_choose(&mut self, to: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat(to).is_some_and(|chat| chat.forum) {
            // ShowChooseTopicBox
            self.load_topics(to, cx);
            let find = finding(cx);
            return self.ask(Dialog::Topic { chat: to, find }, window, cx);
        }
        self.passing_put(to, 0, window, cx)
    }

    /// A topic was clicked in the box over the box with the chats.
    pub fn passing_topic(&mut self, chat: i64, topic: i32, window: &mut Window, cx: &mut Context<Self>) {
        if self.topic_shut(chat, topic) {
            return self.notify_user(t("lng_forward_cant").into(), cx);
        }
        self.close_dialog(window, cx);
        self.passing_put(chat, topic, window, cx)
    }

    pub fn passing_put(&mut self, to: i64, topic: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Forward { parcel, .. }) = &self.dialog else { return };
        let (parcel, bare) = (parcel.clone(), self.passing.bare);
        self.close_boxes(window, cx);
        // All of them were deleted while the box was open.
        if parcel.messages.is_empty() {
            return;
        }
        self.chosen_done();
        let answers = self.passing.answers;
        if to == self.me && !answers {
            self.passing.bare = bare;
            return self.forward(parcel, vec![to], Written::default(), cx);
        }
        self.section_forward();
        match topic {
            0 => self.open_at(to, true, window, cx),
            topic => self.open_topic(to, topic, 0, window, cx),
        }
        let bare = bare && parcel.nameless;
        let put = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let (place, ours) = ((to, topic as i64), this.letters.is_ours(to));
            match parcel.messages.first().map(|message| (parcel.from, message.clone())) {
                Some(away) if answers && ours => drop(this.passing.away.insert(place, away)),
                Some(away) if answers => this.passing_answers(place, away, window, cx),
                _ => drop(this.passing.waiting.insert(place, Waiting { parcel, bare })),
            }
            if ours {
                // chooseMonoforumSublist: they wait for whom they go to.
                return this.ask_talks(to, window, cx);
            }
            window.focus(&gpui::Focusable::focus_handle(this.composer.read(cx), cx), cx);
            cx.notify();
        };
        self.room_then(put, window, cx);
    }

    /// The box sends to all the chats that are marked in it.
    pub fn passing_submit(&mut self, how: How, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Forward { parcel, to, .. }) = &self.dialog else { return };
        let (parcel, to) = (parcel.clone(), to.clone());
        if to.is_empty() {
            return;
        }
        if parcel.messages.is_empty() {
            return self.close_dialog(window, cx);
        }
        let comment = self.passing.comment.as_ref().map(|field| field.read(cx).written().trim()).unwrap_or_default();
        let passed: Vec<&Message> = parcel.messages.iter().collect();
        let words = !comment.text.is_empty();
        if let Some(text) = to.iter().find_map(|chat| self.slow_refusal(*chat, words, &passed)) {
            return self.notify_user(text, cx);
        }
        let count = passed.len() + self.pieces(&comment);
        if !self.star_may_send(&to, count, cx, move |this, window, cx| this.passing_submit(how, window, cx)) {
            return;
        }
        self.how = how;
        self.forward(parcel, to, comment, cx);
        self.how = How::default();
        self.close_dialog(window, cx);
    }

    /// The right button marks a chat, so that more of them can follow.
    pub fn passing_mark(&mut self, id: i64, at: Point<Pixels>, cx: &mut Context<Self>) {
        let forum = self.passing_parts(id) || self.passing.answers;
        if matches!(&self.dialog, Some(Dialog::Forward { to, .. }) if !forum && !to.contains(&id)) {
            self.passing.mark = Some((id, at));
            cx.notify();
        }
    }

    /// The folders over the list of the box: ChatsFiltersTabsStrip.
    pub fn passing_folders(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tabs = self.folders.iter().map(|folder| {
            let (id, active) = (folder.id, self.passing.folder == folder.id);
            let name = if id == ALL { t("lng_filters_all_short") } else { &folder.name };
            strip_tab("passing-tabs", id as u64, active, 6.).child(emoji::text(name)).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.passing.folder = id;
                    cx.notify();
                },
            ))
        });
        let row = div().id("passing-tabs").flex().overflow_x_scroll().mx(px(-24.)).px(px(15.));
        let row = row.border_b_1().border_color(c("shadowFg")).children(tabs);
        (self.folders.len() > 1).then(|| row.into_any_element())
    }

    /// Ctrl+Tab in the box goes round and round through its folders, which are
    /// away while something is looked for. Returns whether the box is there.
    pub fn passing_step(&mut self, forward: bool, cx: &mut Context<Self>) -> bool {
        let Some(Dialog::Forward { find, .. }) = &self.dialog else { return false };
        let count = self.folders.len();
        if count > 1 && find.read(cx).text().trim().is_empty() {
            let now = self.folders.iter().position(|folder| folder.id == self.passing.folder).unwrap_or(0);
            self.passing.folder = self.folders[(now + if forward { 1 } else { count - 1 }) % count].id;
            let picker = &mut cx.global_mut::<crate::app::keys::Keys>().picker;
            (picker.at, picker.scroll) = (None, Default::default());
            cx.notify();
        }
        true
    }

    /// Below the list: the comment, once a chat is marked, and the menu of a row.
    pub fn passing_below(&self, marked: bool, scale: f32, cx: &mut Context<Self>) -> Div {
        let comment = self.passing.comment.as_ref().filter(|_| marked).map(|comment| {
            // shareComment with shareCommentPadding
            let text = div()
                .id("passing-comment")
                .min_h(px(36.))
                .max_h(px(72.))
                .overflow_y_scroll()
                .track_scroll(comment.read(cx).scroll())
                .px(px(8.))
                .pt(px(8.))
                .pb(px(6.))
                .child(comment.clone());
            div().mx(px(-24.)).p(px(5.)).border_t_1().border_color(c("shadowFg")).child(text)
        });
        let menu = self.passing.mark.map(|(id, at)| {
            let choose = t("lng_bot_choose_chat");
            let choose = menu_item("passing-mark", "menu_select", choose, scale);
            let choose = choose.on_click(cx.listener(move |this, _, _, cx| {
                this.passing.mark = None;
                if let Some(Dialog::Forward { to, .. }) = &mut this.dialog {
                    to.push(id);
                }
                cx.notify();
            }));
            popup(at, vec![choose], cx.listener(|this, _, _, cx| {
                this.passing.mark = None;
                cx.notify();
            }))
        });
        div().children(comment).children(menu).children(self.passing_ways(scale, cx))
    }

    /// The right button of the mouse on what sends in the box.
    pub fn passing_ask(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.passing.ways = Some(at);
        cx.notify();
    }

    /// How the marked chats get the messages: ShareBox::showMenu.
    fn passing_ways(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.passing.ways?;
        let Some(Dialog::Forward { parcel, to, .. }) = &self.dialog else { return None };
        let messages: Vec<&Message> = parcel.messages.iter().collect();
        let mut items = Vec::new();
        if parcel.may_hide {
            let rows = hiding(&messages, parcel.nameless, parcel.nameless && self.passing.bare);
            items.extend(rows.into_iter().enumerate().map(|(i, (name, label, nameless, bare))| {
                menu_item(("passing-way", i), name, label, scale).on_click(cx.listener(move |this, _, _, cx| {
                    (this.passing.ways, this.passing.bare) = (None, bare);
                    if let Some(Dialog::Forward { parcel, .. }) = &mut this.dialog {
                        parcel.nameless = nameless || bare;
                    }
                    cx.notify();
                }))
            }));
        }
        // AddAlternateSendAction: what is not usual for them
        let quiet = !to.iter().all(|chat| self.goes_quietly(*chat));
        let (name, label) = match quiet {
            true => ("menu_silent", t("lng_send_silent_message")),
            false => ("menu_send", t("lng_shortcuts_just_send")),
        };
        items.push(menu_item("passing-quiet", name, label, scale).on_click(cx.listener(
            move |this, _, window, cx| this.passing_submit(How { quiet: Some(quiet), ..How::default() }, window, cx),
        )));
        // The server cannot keep what it cannot read.
        let secret = to.iter().any(|id| self.chat(*id).is_some_and(|chat| chat.secret.is_some()));
        if !secret {
            let later = t("lng_schedule_button");
            items.push(menu_item("passing-later", "menu_calendar", later, scale).on_click(cx.listener(
                |this, _, window, cx| {
                    this.passing.ways = None;
                    this.ask_when(0, None, model::now() + 3600, window, cx);
                },
            )));
        }
        Some(popup(at, items, cx.listener(|this, _, _, cx| {
            this.passing.ways = None;
            cx.notify();
        })))
    }

    /// The text of the composer goes first, and what waits goes after it.
    pub fn passing_send(
        &mut self,
        chat: i64,
        waiting: Waiting,
        text: Written,
        reply_to: Option<Message>,
        cx: &mut Context<Self>,
    ) {
        let first = self.composed(text, reply_to.map(|message| message.id));
        self.forward_to(waiting, chat, self.topic(chat), Some(first), None, cx);
    }
}

/// The rows that take the names and the captions away or bring them back:
/// the picture, the words, and what is chosen then.
pub fn hiding(messages: &[&Message], nameless: bool, bare: bool) -> Vec<(&'static str, &'static str, bool, bool)> {
    let (one, captions) = (authors(messages.iter().copied()).len() == 1, captions(messages.iter().copied()));
    let names = match (nameless, one) {
        (true, true) => t("lng_forward_action_show_sender"),
        (true, false) => t("lng_forward_action_show_senders"),
        (false, true) => t("lng_forward_action_hide_sender"),
        (false, false) => t("lng_forward_action_hide_senders"),
    };
    let words = match (bare, captions == 1) {
        (true, true) => t("lng_forward_action_show_caption"),
        (true, false) => t("lng_forward_action_show_captions"),
        (false, true) => t("lng_forward_action_hide_caption"),
        (false, false) => t("lng_forward_action_hide_captions"),
    };
    let mut rows = vec![(if nameless { "menu_name_show" } else { "menu_name_hide" }, names, !nameless, false)];
    if captions > 0 {
        rows.push((if bare { "menu_caption_show" } else { "menu_caption_hide" }, words, true, !bare));
    }
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::Origin;

    fn message(id: i64, sender: &str) -> Message {
        Message { id, sender_id: sender.len() as i64, sender: sender.into(), ..Message::default() }
    }

    #[test]
    fn a_chat_answers_its_own_messages_as_usual() {
        let in_topic = Message { thread: 7, ..message(5, "Аня") };
        assert!(at_home(1, &in_topic, (1, 0)) && at_home(1, &in_topic, (1, 7)));
        assert!(!at_home(1, &in_topic, (1, 8)) && !at_home(1, &in_topic, (2, 0)) && !at_home(1, &in_topic, (2, 7)));
    }

    #[test]
    fn names_go_along_only_when_nothing_is_hidden() {
        let parcel = |nameless| {
            let messages = vec![message(7, "Лена"), message(5, "Лена"), message(7, "Лена")];
            Parcel { from: 1, messages, nameless, may_hide: true, at: None }
        };
        let told = |nameless, bare| {
            let request = request(&parcel(nameless), bare, How::default());
            assert_eq!(request.ids, [5, 7]);
            (request.copy, request.bare)
        };
        assert_eq!(told(false, false), (false, false));
        assert_eq!(told(true, false), (true, false));
        // TDLib would keep the captions, and the names with them, without `copy`.
        assert_eq!([told(true, true), told(false, true)], [(true, true); 2]);
        // The time and the quiet go along, the effect does not.
        let how = How { quiet: Some(true), at: Some(100), effect: 3, ..How::default() };
        let options = request(&parcel(false), false, how).options.unwrap();
        assert!(options.disable_notification && options.scheduling_state.is_some());
        assert_eq!(options.effect_id, 0);
        assert_eq!(request(&parcel(false), false, How { effect: 3, ..How::default() }).options, None);
    }

    #[test]
    fn the_right_button_goes_through_the_ways() {
        assert_eq!(next(false, false, 2), (true, false));
        assert_eq!(next(true, false, 2), (true, true));
        assert_eq!(next(true, false, 0), (false, false));
        assert_eq!(next(true, true, 2), (false, false));
    }

    #[test]
    fn those_who_wrote_first_are_told_once() {
        let hidden = |id, name: &str| Message {
            origin: Some(Origin { id: 0, name: name.into() }),
            ..message(id, "Лена")
        };
        let all = [message(1, "Лена"), message(2, "Лена"), hidden(3, "Кто-то"), hidden(4, "Другой"), hidden(5, "Другой")];
        assert_eq!(authors(&all), ["Лена", "Кто-то", "Другой"]);
        assert_eq!(title(false, &["Лена"]), "Лена");
        // Not a name is left when they are hidden.
        assert!(!title(true, &["Лена"]).contains("Лена"));
    }
}
