//! Loads older and newer messages while the chat is scrolled, and opens old
//! messages in the middle of the history.

use crate::kit::lang::{say, t};
use crate::{
    kit::anim,
    kit::icons::icon,
    telegram::model::{COVER, Media, MediaKind, Message, Reply},
    telegram::td::HISTORY,
    kit::theme::c,
    ui::{Row, Rustgram, Thread},
};
use gpui::{AnyElement, Bounds, Context, ListOffset, Pixels, Window, div, prelude::*, px};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    ops::Range,
    rc::Rc,
    sync::atomic::Ordering,
    time::Instant,
};
use tdlib_rs::{enums::Messages, functions, types};

/// How close to the edge, in rows, the next part is asked for.
const NEAR: usize = 12;

/// Where the rows that are drawn lie in the window, by their numbers. Each
/// row writes its place down while it is drawn: at its end the list itself
/// does not tell where its rows are.
pub type Spots = Rc<RefCell<BTreeMap<usize, Bounds<Pixels>>>>;

/// What an answer quotes of a message: the words in one line and where they
/// began, in UTF-16 units. They are looked for each time they are needed, for
/// the message may have been edited since.
#[derive(Clone, Debug, PartialEq)]
pub struct Quote {
    pub text: String,
    pub at: i32,
}

/// Where the lines of the quoted part of a message lie in the window
pub type Places = Rc<RefCell<Vec<Bounds<Pixels>>>>;

/// How the open chat is shown at the moment. Every chat begins with a new one.
#[derive(Default)]
pub struct Shown {
    pub spots: Spots,
    pub dates: crate::messages::floating::Dates,
    /// The scroll to a message that is on its way
    pub flight: Cell<Option<Flight>>,
    /// What an answer quotes of the message that the chat is going to
    quote: Option<(i64, Quote)>,
    /// What is quoted of the message that is marked, and where it is drawn
    pub part: Option<(i64, Quote)>,
    pub places: Places,
    /// Whether the bar over the chosen messages last let them be passed on
    pub shares: Cell<bool>,
    /// The drag at the edge of the chat that scrolls it
    pub pull: Option<crate::messages::batch::Pull>,
    /// Whether the message that the chat is going to is newer than what is seen
    newer: bool,
    /// The messages whose answers were followed: the button that leads down
    /// goes back to them, the last one first
    returns: Vec<i64>,
    /// Where the bubbles of the messages that are drawn lie
    pub bodies: Rc<RefCell<HashMap<i64, Bounds<Pixels>>>>,
    /// The same for the pictures of albums
    pub parts: RefCell<HashMap<i64, Bounds<Pixels>>>,
    /// The button of reactions beside the message under the mouse
    pub corner: RefCell<crate::messages::corner::Corner>,
    /// What has just been sent and flies to its place
    pub sending: crate::messages::sending::Sending,
    /// What the deleted messages have become
    pub dusts: RefCell<crate::messages::dust::Dusts>,
    /// The files that are held over the chat
    pub dropping: RefCell<crate::messages::dropping::Dropping>,
    /// Who runs the group
    pub ranks: crate::messages::ranks::Ranks,
    /// The polls whose votes were seen
    pub counts: crate::messages::polls::Counts,
    /// The chat is wide: all its messages stand at the left
    pub wide: Cell<bool>,
    /// How far the choosing of messages has come in
    pub choosing: Cell<Option<anim::Run>>,
    /// How many messages the bar of the chosen ones has counted last
    pub picked: Cell<usize>,
}

/// A scroll to a message: HistoryWidget::animatedScrollToY.
#[derive(Clone, Copy)]
pub struct Flight {
    to: i64,
    /// How far the message was from where it comes to rest when the way
    /// began, in pixels down the window. The first frame finds it out.
    from: Option<f32>,
    /// From which side a message comes that was too far to tell: below is 1
    side: f32,
    start: Instant,
}

/// How far below the upper edge of the list a row comes to rest, and whether
/// the chat is at its end then. HistoryWidget::itemTopForHighlight: in the
/// middle when it is lower than the list, as far as the ends of the chat
/// allow, and else with its `part` in sight, the upper and lower edge of what
/// is marked of it. `height` measures a row and `view` is the height of the
/// list.
fn rest(
    to: usize,
    view: f32,
    count: usize,
    part: Option<(f32, f32)>,
    height: &mut dyn FnMut(usize) -> f32,
) -> (f32, bool) {
    let own = height(to);
    let middle = match part {
        _ if own <= view => (view - own) / 2.,
        // AdjustScrollForRange: no farther than the end of the part needs,
        // and never past its beginning.
        Some((begin, end)) => -(end - view).max(0.).min(begin),
        None => 0.,
    };
    let need = view - middle - own;
    let (mut below, mut ix) = (0., to + 1);
    while ix < count && below < need {
        below += height(ix);
        ix += 1;
    }
    if below < need {
        return (view - own - below, true);
    }
    let (mut above, mut ix) = (0., to);
    while ix > 0 && above < middle {
        ix -= 1;
        above += height(ix);
    }
    (middle.min(above), false)
}

/// How far below the upper edge the row `to` is while the list begins `top.1`
/// into the row `top.0`, or with its last rows when that is past them.
/// Nothing when it is farther than two heights of the list.
fn lead(
    to: usize,
    top: (usize, f32),
    view: f32,
    count: usize,
    height: &mut dyn FnMut(usize) -> f32,
) -> Option<f32> {
    let mut sum = |rows: Range<usize>, mut sum: f32| {
        for ix in rows {
            sum += height(ix);
            if sum > 2. * view {
                return None;
            }
        }
        Some(sum)
    };
    if top.0 >= count {
        sum(to..count, 0.).map(|below| view - below)
    } else if to >= top.0 {
        sum(top.0..to, -top.1)
    } else {
        sum(to..top.0, top.1).map(|above| -above)
    }
}

/// Where the list has to begin so that the row `to` begins `lead` pixels
/// below its upper edge: a row and how far into it.
fn start_for(to: usize, lead: f32, count: usize, height: &mut dyn FnMut(usize) -> f32) -> (usize, f32) {
    let (mut ix, mut left) = (to, lead);
    while ix > 0 && left > 0. {
        ix -= 1;
        left -= height(ix);
    }
    // The upper edge is this far into the row, or past it.
    let mut into = (-left).max(0.);
    while ix + 1 < count && into >= height(ix) {
        into -= height(ix);
        ix += 1;
    }
    (ix, into)
}

/// How a message is marked this many milliseconds after the chat has gone to
/// it: how solid the mark over its row is, and how far the mark has drawn
/// itself together on the quoted part, when there is one.
/// ElementHighlighter::AnimationManager.
fn marked_at(ms: f32, part: bool, still: bool) -> (f32, f32) {
    let (come, stay) = (anim::ACTIVE_FADE_IN_DURATION as f32, anim::ACTIVE_FADE_OUT_DURATION as f32);
    if still {
        // anim::Disabled: it is there and then it is not.
        let (until, folded) = if part { (come + stay, ms >= come) } else { (stay, false) };
        return ((ms < until) as u8 as f32, folded as u8 as f32);
    }
    if !part {
        let solid = if ms < come { ms / come } else { 1. - (ms - come) / stay };
        return (solid.max(0.), 0.);
    }
    // It comes, waits, draws itself together in fadeWrapDuration, stays,
    // and goes as fast as it came.
    let fold = anim::FADE_WRAP_DURATION as f32;
    let leaves = come + come + fold + stay;
    let solid = if ms < come { ms / come } else { 1. - (ms - leaves) / come };
    (solid.clamp(0., 1.), ((ms - come - come) / fold).clamp(0., 1.))
}

/// The same for a message that was gone to at `start`.
pub fn marked(start: Instant, part: bool) -> (f32, f32) {
    let still = anim::STILL.load(Ordering::Relaxed);
    let ms = if still { start.elapsed().as_secs_f32() * 1000. } else { anim::since(start) };
    marked_at(ms, part, still)
}

/// The part of a text that an answer quotes: Element::FindSelectionFromQuote.
/// Of the places that say the same it is the nearest to where the quote was.
pub fn quoted_part(text: &str, quote: &Quote) -> Option<Range<usize>> {
    if quote.text.is_empty() {
        return None;
    }
    let line = text.replace('\n', " ");
    let mut units = 0;
    let reaches = |(_, ch): &(usize, char)| {
        let here = units >= quote.at;
        units += ch.len_utf16() as i32;
        here
    };
    let at = line.char_indices().find(reaches).map_or(line.len(), |(at, _)| at);
    // What is hidden in a quote may be any sign of the text.
    let found = line.char_indices().filter_map(|(start, _)| {
        let mut signs = line[start..].char_indices();
        let same = quote.text.chars().all(|sign| signs.next().is_some_and(|(_, own)| sign == own || sign == COVER));
        same.then(|| start..signs.next().map_or(line.len(), |(end, _)| start + end))
    });
    found.min_by_key(|part| (part.start.abs_diff(at), part.start < at))
}

/// What has to be replaced to turn `old` rows into `new` ones: a range of the
/// old rows and the number of rows that take its place.
fn changed(old: usize, new: usize, same: impl Fn(usize, usize) -> bool) -> (Range<usize>, usize) {
    let short = old.min(new);
    let before = (0..short).take_while(|&i| same(i, i)).count();
    let after = (1..=short - before).take_while(|&i| same(old - i, new - i)).count();
    (before..old - after, new - after - before)
}

/// The row of a message, if there are messages below it
fn before_newer(rows: &[Row], last: i64) -> Option<usize> {
    let at = rows.iter().rposition(|row| match row {
        Row::Message { message, album, .. } => message.id == last || album.iter().any(|part| part.id == last),
        _ => false,
    })?;
    rows[at + 1..].iter().any(|row| matches!(row, Row::Message { .. })).then_some(at)
}

fn same(a: &Row, b: &Row) -> bool {
    match (a, b) {
        (Row::Day(a), Row::Day(b)) => a == b,
        (Row::Unread, Row::Unread) => true,
        (Row::Ad(a), Row::Ad(b)) => a.id == b.id,
        (Row::Message { message: a, .. }, Row::Message { message: b, .. }) => a.id == b.id,
        _ => false,
    }
}

/// Where the messages of an open topic or of open comments come from.
#[derive(Clone, Copy, PartialEq)]
pub struct Place {
    pub chat: i64,
    root: i64,
    channel: i64,
    post: i64,
    topic: Option<i32>,
    saved: bool,
    direct: bool,
}

impl Place {
    pub fn of(thread: &Thread) -> Self {
        let Thread { chat, root, channel, post, topic, saved, direct, .. } = *thread;
        Self { chat, root, channel, post, topic, saved, direct }
    }

    async fn page(self, from: i64, limit: usize, client: i32) -> Result<Messages, types::Error> {
        self.around(from, 0, limit as i32, client).await
    }

    /// A negative offset asks for that many messages newer than `from`.
    pub async fn around(
        self,
        from: i64,
        offset: i32,
        limit: i32,
        client: i32,
    ) -> Result<Messages, types::Error> {
        match self.topic {
            Some(id) => {
                functions::get_forum_topic_history(self.chat, id, from, offset, limit, client).await
            }
            None if self.saved => {
                functions::get_saved_messages_topic_history(self.root, from, offset, limit, client)
                    .await
            }
            None if self.direct => {
                let (chat, id) = (self.chat, self.root);
                functions::get_direct_messages_chat_topic_history(chat, id, from, offset, limit, client)
                    .await
            }
            None => {
                let (channel, post) = (self.channel, self.post);
                functions::get_message_thread_history(channel, post, from, offset, limit, client)
                    .await
            }
        }
    }
}

/// Gives the older messages that a made-up chat has just got something to
/// go to: the newest of them answers a part of one far above it, and one in
/// the middle answers its neighbour; another one has a photo on its way.
fn dress_older(made: &mut [Message]) {
    let (Some(far), Some(near)) = (made.get(3).cloned(), made.get(19).cloned()) else { return };
    let part = "только на одну его часть";
    made[3].text = format!("{}: длинный текст, а отвечают {part}, и её видно после перехода", far.text);
    made[29].reply = Some(answer_to_part(&made[3], part));
    // And one is higher than the window, quoted near its end.
    let lines = (1..=60).map(|line| format!("Строка {line} длинного сообщения"));
    made[8].text = lines.collect::<Vec<_>>().join("\n");
    made[28].reply = Some(answer_to_part(&made[8], "Строка 48 длинного"));
    made[20].reply = Some(near.as_reply());
    // A photo that never comes shows what stands for it meanwhile.
    made[12].media = Some(Media {
        file: NEVER,
        full: NEVER,
        thumb: NEVER,
        preview: Some(crate::messages::thumb::made_up()),
        ..crate::telegram::model::demo_media(MediaKind::Photo)
    });
}

fn answer_to_part(message: &Message, part: &str) -> Reply {
    let before = message.text.split(part).next().unwrap_or_default();
    Reply { text: part.into(), quote: Some(before.encode_utf16().count() as i32), ..message.as_reply() }
}

/// A file that no made-up chat has
const NEVER: i32 = 990_001;

/// Messages before `from`, newest first. `None` when Telegram refuses.
async fn before(chat: i64, from: i64, client: i32) -> Option<Vec<types::Message>> {
    let mut found: Vec<types::Message> = Vec::new();
    while found.len() < HISTORY {
        let from = found.last().map_or(from, |m| m.id);
        let left = (HISTORY - found.len()) as i32;
        match functions::get_chat_history(chat, from, 0, left, false, client).await {
            Ok(Messages::Messages(page)) => {
                let count = found.len();
                found.extend(page.messages.into_iter().flatten().filter(|m| m.id < from));
                if found.len() == count {
                    break;
                }
            }
            Err(error) => {
                eprintln!("TDLib: {} {}", error.code, error.message);
                return (!found.is_empty()).then_some(found);
            }
        }
    }
    Some(found)
}

impl Rustgram {
    /// Shows changes in the open chat without moving what is being read.
    pub fn refresh(&mut self) {
        let old = self.rows.clone();
        self.update_rows();
        let new = self.rows.clone();
        if self.list.item_count() != old.len() {
            self.list.reset(new.len());
            return;
        }
        let (range, count) = changed(old.len(), new.len(), |a, b| same(&old[a], &new[b]));
        if range.is_empty() && count == 0 {
            return;
        }
        let top = self.list.logical_scroll_top();
        self.list.splice(range.clone(), count);
        self.bar.shown.dates.moved();
        // Days move when older messages come, so hold on to a message.
        let day = matches!(old.get(top.item_ix), Some(Row::Day(_) | Row::Unread | Row::Ad(_)));
        if !day && !range.contains(&top.item_ix) {
            return;
        }
        let kept = (top.item_ix..old.len())
            .filter(|&at| matches!(old[at], Row::Message { .. }))
            .find_map(|at| Some((at, new.iter().position(|row| same(row, &old[at]))?)));
        if let Some((at, item_ix)) = kept {
            let offset_in_item = if at == top.item_ix { top.offset_in_item } else { px(0.) };
            self.list.scroll_to(ListOffset { item_ix, offset_in_item });
        }
    }

    /// Asks for more when an edge of what is loaded is near.
    pub fn on_scroll(&mut self, visible_end: usize, cx: &mut Context<Self>) {
        // Before older messages come and change the numbers of the rows.
        self.dates_scrolled(cx);
        if self.list.logical_scroll_top().item_ix < NEAR {
            self.load_older(cx);
        }
        if visible_end + NEAR >= self.rows.len() {
            self.load_newer(cx);
        }
        // Whoever scrolls takes the chat off its way to a message.
        self.bar.shown.flight.set(None);
        self.check_returns();
        self.read_soon(cx);
        self.ad_settle(true, cx);
    }

    fn load_older(&mut self, cx: &mut Context<Self>) {
        if self.thread.is_some() {
            self.load_older_comments(cx);
            return;
        }
        let client = self.td.as_ref().map(|td| td.client);
        let Some(chat) = self.selected.and_then(|id| self.chat_mut(id)) else { return };
        if chat.loading || chat.complete || chat.start == i64::MAX {
            return;
        }
        let (id, from) = (chat.id, chat.start);
        let Some(client) = client else {
            chat.make_up_older();
            dress_older(&mut chat.messages[..30]);
            self.refresh();
            cx.notify();
            return;
        };
        chat.loading = true;
        cx.spawn(async move |this, cx| {
            let found = before(id, from, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(chat) = this.chat_mut(id) else { return };
                chat.loading = false;
                // The user may have gone to another part of the history.
                if chat.start != from {
                    return;
                }
                let Some(found) = found else { return };
                match found.last() {
                    Some(oldest) => chat.start = oldest.id,
                    None => chat.complete = true,
                }
                for message in found.iter().rev() {
                    this.insert(message, cx);
                }
                if this.selected == Some(id) {
                    this.refresh();
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn thread_at(&mut self, place: Place) -> Option<&mut Thread> {
        self.thread.as_mut().filter(|thread| Place::of(thread) == place)
    }

    /// Loads the newest part of the open topic or comments and then goes to
    /// the message `jump`, unless it is zero.
    pub fn load_thread(&mut self, jump: i64, cx: &mut Context<Self>) {
        // It opens in another window, which loads it itself.
        if self.room_jumps(jump) {
            return;
        }
        let Some(place) = self.thread.as_ref().map(Place::of) else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if jump != 0 {
                self.jump_to(jump, cx);
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let mut found: Vec<types::Message> = Vec::new();
            let mut failed = None;
            while found.len() < HISTORY {
                let from = found.last().map_or(0, |m| m.id);
                match place.page(from, HISTORY - found.len(), client).await {
                    Ok(Messages::Messages(page)) => {
                        let before = found.len();
                        let older = page.messages.into_iter().flatten();
                        found.extend(older.filter(|m| from == 0 || m.id < from));
                        if found.len() == before {
                            break;
                        }
                    }
                    Err(error) => {
                        failed = Some(error);
                        break;
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                for message in found.iter().rev() {
                    this.insert(message, cx);
                }
                if let Some(thread) = this.thread_at(place) {
                    thread.start = found.last().map_or(0, |m| m.id);
                    thread.end = i64::MAX;
                    thread.loading = false;
                    thread.complete = found.is_empty() && failed.is_none();
                    let newest = found.first().map(|m| m.id).into_iter().collect();
                    this.mark_read(place.chat, newest, cx);
                    this.rebuild();
                    if jump != 0 {
                        this.jump_to(jump, cx);
                    }
                    if let Some(error) = failed {
                        let text = say("own_could_not_load_the_messages", &[("message", &error.message)]);
                        this.notify_user(text, cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn load_older_comments(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let Some(thread) = &mut self.thread else { return };
        // Before the first part comes there is nothing to go on from.
        let from = thread.start;
        if thread.loading || thread.complete || from == i64::MAX || from == 0 {
            return;
        }
        thread.loading = true;
        let place = Place::of(thread);
        cx.spawn(async move |this, cx| {
            let page = place.page(from, HISTORY, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(thread) = this.thread_at(place) else { return };
                thread.loading = false;
                // The user may have gone to another part of it.
                if thread.start != from {
                    return;
                }
                let Ok(Messages::Messages(page)) = page else { return };
                let ids = page.messages.iter().flatten().map(|m| m.id);
                match ids.min().filter(|oldest| *oldest < from) {
                    Some(oldest) => thread.start = oldest,
                    None => thread.complete = true,
                }
                for message in page.messages.iter().flatten().rev() {
                    this.insert(message, cx);
                }
                this.refresh();
                cx.notify();
            });
        })
        .detach();
    }

    /// Only needed after an old message was opened.
    fn load_newer(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        if self.thread.is_some() {
            self.load_newer_comments(client, cx);
            return;
        }
        let Some(chat) = self.selected.and_then(|id| self.chat_mut(id)) else { return };
        if chat.loading || chat.end == i64::MAX {
            return;
        }
        chat.loading = true;
        let (id, from) = (chat.id, chat.end);
        cx.spawn(async move |this, cx| {
            let limit = HISTORY as i32;
            // The offset asks for messages after `from`; one place is for itself.
            let page =
                functions::get_chat_history(id, from, 1 - limit, limit, false, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(chat) = this.chat_mut(id) else { return };
                chat.loading = false;
                if chat.end != from {
                    return;
                }
                let Ok(Messages::Messages(page)) = page else { return };
                let newest = page.messages.iter().flatten().map(|m| m.id).max();
                chat.end = newest.filter(|newest| *newest > from).unwrap_or(i64::MAX);
                for message in page.messages.iter().flatten().rev() {
                    this.insert(message, cx);
                }
                if this.selected != Some(id) || this.thread.is_some() {
                    return;
                }
                this.show_newer();
                cx.notify();
            });
        })
        .detach();
    }

    fn show_newer(&mut self) {
        let count = self.rows.len();
        let at_end = self.list.logical_scroll_top().item_ix >= count;
        let last = self.rows.iter().rev().find_map(|row| match row {
            Row::Message { message, .. } => Some(message.id),
            _ => None,
        });
        let place = self.ad_place();
        self.refresh();
        if !at_end || self.rows.len() <= count {
            return;
        }
        // The list would follow the end and skip everything new.
        match (last.and_then(|last| before_newer(&self.rows, last)), place) {
            (Some(item_ix), _) => self.list.scroll_to(ListOffset { item_ix, offset_in_item: px(0.) }),
            // An ad below the messages is nothing new.
            (None, Some(place)) => self.ad_keep(&place),
            _ => {}
        }
    }

    fn load_newer_comments(&mut self, client: i32, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else { return };
        let from = thread.end;
        if thread.loading || from == i64::MAX {
            return;
        }
        thread.loading = true;
        let place = Place::of(thread);
        cx.spawn(async move |this, cx| {
            let limit = HISTORY as i32;
            let page = place.around(from, 1 - limit, limit, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(thread) = this.thread_at(place) else { return };
                thread.loading = false;
                if thread.end != from {
                    return;
                }
                let Ok(Messages::Messages(page)) = page else { return };
                let newest = page.messages.iter().flatten().map(|m| m.id).max().unwrap_or(from);
                let whole = newest <= from;
                thread.end = if whole { i64::MAX } else { newest };
                for message in page.messages.iter().flatten().rev() {
                    this.insert(message, cx);
                }
                this.mark_read(place.chat, vec![newest], cx);
                this.show_newer();
                cx.notify();
            });
        })
        .detach();
    }

    /// Scrolls to a message of the open chat, loading that part of the
    /// history when it is not there.
    pub fn jump_to(&mut self, id: i64, cx: &mut Context<Self>) {
        // The chat is being opened in another window.
        if self.room_jumps(id) {
            return;
        }
        self.bar.shown.quote = None;
        self.go_to(id, cx);
    }

    /// Goes to the message that the message `from` answers and marks what
    /// the answer quotes of it. The button that leads down comes back to
    /// `from`: CornerButtons::pushReplyReturn.
    pub fn jump_to_answered(&mut self, from: i64, id: i64, quote: Option<Quote>, window: &mut Window, cx: &mut Context<Self>) {
        // The section of the pinned messages has nothing else.
        let away = self.pins_open() && !self.pinned(id);
        if let Some(chat) = self.selected.filter(|_| away) {
            self.open_whole(chat, window, cx);
        }
        let shown = &mut self.bar.shown;
        shown.quote = quote.map(|quote| (id, quote));
        if shown.returns.last() != Some(&from) {
            shown.returns.push(from);
        }
        self.go_to(id, cx);
    }

    /// The message of the first row that is drawn.
    fn first_drawn(&self) -> Option<i64> {
        let first = *self.bar.shown.spots.borrow().keys().next()?;
        self.rows.get(first..)?.iter().find_map(|row| match row {
            Row::Message { message, .. } => Some(message.id),
            Row::Day(_) | Row::Unread | Row::Ad(_) => None,
        })
    }

    fn go_to(&mut self, id: i64, cx: &mut Context<Self>) {
        // The message is in the chat, and the recent actions are not.
        self.log = None;
        self.bar.pending = false;
        self.bar.shown.newer = self.first_drawn().is_some_and(|first| id > first);
        if self.reveal(id) {
            self.read_soon(cx);
            cx.notify();
            return;
        }
        let Some(chat) = self.selected.filter(|_| id != 0) else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user(t("own_this_message_is_not").into(), cx);
            return;
        };
        if self.thread.is_some() {
            self.jump_to_comment(id, client, cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut found: Vec<types::Message> = Vec::new();
            // The first answer may hold only what is already on the computer.
            for _ in 0..3 {
                let half = HISTORY as i32 / 2;
                let page =
                    functions::get_chat_history(chat, id, -half, 2 * half, false, client).await;
                let Ok(Messages::Messages(page)) = page else { break };
                found = page.messages.into_iter().flatten().collect();
                if found.len() > 1 && found.iter().any(|m| m.id == id) {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if this.selected != Some(chat) || this.thread.is_some() {
                    return;
                }
                if this.reveal(id) {
                    cx.notify();
                    return;
                }
                if !found.iter().any(|m| m.id == id) {
                    if this.chat(chat).is_some_and(|chat| chat.start == i64::MAX) {
                        this.load_history(chat, cx);
                    }
                    this.notify_user(t("own_the_message_was_deleted").into(), cx);
                    return;
                }
                if let Some(chat) = this.chat_mut(chat) {
                    chat.start = found.iter().map(|m| m.id).min().unwrap_or(id);
                    chat.end = found.iter().map(|m| m.id).max().unwrap_or(id);
                    (chat.loaded, chat.complete, chat.loading) = (true, false, false);
                }
                for message in found.iter().rev() {
                    this.insert(message, cx);
                }
                this.rebuild();
                this.reveal(id);
                this.read_soon(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the part of a topic or of comments around a message.
    fn jump_to_comment(&mut self, id: i64, client: i32, cx: &mut Context<Self>) {
        let Some(thread) = &mut self.thread else { return };
        // It would be here already.
        if (thread.start..=thread.end).contains(&id) {
            self.notify_user(t("own_this_message_is_not_here").into(), cx);
            return;
        }
        let place = Place::of(thread);
        cx.spawn(async move |this, cx| {
            let half = HISTORY as i32 / 2;
            let page = place.around(id, -half, 2 * half, client).await;
            let _ = this.update(cx, |this, cx| {
                if this.thread_at(place).is_none() {
                    return;
                }
                let found = match page {
                    Ok(Messages::Messages(page)) => page.messages.into_iter().flatten().collect(),
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        Vec::new()
                    }
                };
                if !found.iter().any(|m: &types::Message| m.id == id) {
                    this.notify_user(t("own_the_message_was_deleted").into(), cx);
                    return;
                }
                for message in found.iter().rev() {
                    this.insert(message, cx);
                }
                if let Some(thread) = this.thread_at(place) {
                    thread.start = found.iter().map(|m| m.id).min().unwrap_or(id);
                    thread.end = found.iter().map(|m| m.id).max().unwrap_or(id);
                    (thread.complete, thread.loading) = (false, false);
                }
                this.rebuild();
                this.reveal(id);
                cx.notify();
            });
        })
        .detach();
    }

    fn reveal(&mut self, id: i64) -> bool {
        let row = self
            .rows
            .iter()
            .position(|row| match row {
                Row::Message { message, album, .. } => {
                    message.id == id || album.iter().any(|part| part.id == id)
                }
                Row::Day(_) | Row::Unread | Row::Ad(_) => false,
            });
        let Some(Row::Message { message, .. }) = row.map(|row| &self.rows[row]) else { return false };
        let (to, now) = (message.id, Instant::now());
        let quote = self.bar.shown.quote.take().filter(|(of, _)| *of == id);
        let shown = &mut self.bar.shown;
        shown.part = quote.map(|(_, quote)| (to, quote));
        let side = if shown.newer { 1. } else { -1. };
        shown.flight.set(Some(Flight { to, from: None, side, start: now }));
        self.flash = Some((to, now));
        true
    }

    /// The row that the chat is on its way to and has to show a part of, if
    /// there is one: `flight_step` wants to know where in the row that is.
    pub fn flight_to_part(&self) -> Option<usize> {
        let to = self.bar.shown.flight.get()?.to;
        self.bar.shown.part.as_ref().filter(|(id, _)| *id == to)?;
        self.rows.iter().position(|row| matches!(row, Row::Message { message, .. } if message.id == to))
    }

    /// Moves the chat a step along its way to a message; `height` measures a
    /// row, `view` is the height of the list, and `part` the upper and lower
    /// edge of what is marked in the row. The rows have to be measured
    /// where the list draws them, with the font that they have there. The
    /// list is put where the way has come to, so that the rows scroll by as
    /// HistoryWidget::animatedScrollToY lets them: over one height of the
    /// list at most, in slideDuration, along anim::sineInOut.
    /// Returns whether it was on its way.
    pub fn flight_step(
        &self,
        view: f32,
        part: Option<(f32, f32)>,
        height: &mut dyn FnMut(usize) -> f32,
    ) -> bool {
        let Some(mut flight) = self.bar.shown.flight.take() else { return false };
        let reaches = |row: &Row| matches!(row, Row::Message { message, .. } if message.id == flight.to);
        let Some(to) = self.rows.iter().position(reaches) else { return false };
        if view <= 0. {
            // There is no room to come from anywhere.
            self.list.scroll_to(ListOffset { item_ix: to, offset_in_item: px(0.) });
            return true;
        }
        let count = self.rows.len();
        let mut known = HashMap::new();
        let mut height = |ix: usize| *known.entry(ix).or_insert_with(|| height(ix));
        let (rest, at_end) = rest(to, view, count, part, &mut height);
        let from = flight.from.unwrap_or_else(|| {
            let top = self.list.logical_scroll_top();
            let top = (top.item_ix, top.offset_in_item.as_f32());
            // The way begins with the frame that shows its first step.
            flight.start = Instant::now();
            match lead(to, top, view, count, &mut height) {
                Some(lead) => (lead - rest).clamp(-view, view),
                None => flight.side * view,
            }
        });
        flight.from = Some(from);
        let passed = anim::progress(flight.start, anim::SLIDE_DURATION);
        let moving = passed < 1. && from.abs() >= 1.;
        if moving {
            self.bar.shown.flight.set(Some(flight));
        } else if at_end {
            // Past its last row the list stays with the newest messages.
            self.list.scroll_to(ListOffset { item_ix: count, offset_in_item: px(0.) });
            return true;
        }
        let left = if moving { from * (1. - anim::sine_in_out(passed)) } else { 0. };
        let (item_ix, into) = start_for(to, rest + left, count, &mut height);
        self.list.scroll_to(ListOffset { item_ix, offset_in_item: px(into) });
        true
    }

    /// CornerButtons::downClick: back to the message whose answer was
    /// followed last, or with `direct` and without such a message to the
    /// newest ones.
    pub fn go_down(&mut self, direct: bool, cx: &mut Context<Self>) {
        match self.bar.shown.returns.pop().filter(|_| !direct) {
            Some(back) => self.jump_to(back, cx),
            None => self.to_end(cx),
        }
    }

    /// HistoryWidget::checkReplyReturns: a message to come back to is
    /// forgotten once the chat has come down to it.
    fn check_returns(&mut self) {
        let at_end = self.list.logical_scroll_top().item_ix >= self.rows.len();
        let view = self.list.viewport_bounds();
        let newest = self.rows.iter().rev().find_map(|row| match row {
            Row::Message { message, .. } => Some(message.id),
            Row::Day(_) | Row::Unread | Row::Ad(_) => None,
        });
        let middle = view.top() + view.size.height / 2.;
        while let Some(back) = self.bar.shown.returns.last().copied() {
            let reaches = |row: &Row| matches!(row, Row::Message { message, .. } if message.id == back);
            let passed = match self.rows.iter().position(reaches) {
                Some(row) => {
                    let spots = self.bar.shown.spots.borrow();
                    at_end || spots.get(&row).is_some_and(|spot| spot.top() < middle)
                }
                None => newest.is_none_or(|newest| back < newest),
            };
            if !passed {
                break;
            }
            self.bar.shown.returns.pop();
        }
    }

    /// Goes to the newest messages.
    pub fn to_end(&mut self, cx: &mut Context<Self>) {
        self.bar.shown.returns.clear();
        let away = self.selected.filter(|_| self.thread.is_none());
        let newest = self.rows.iter().rev().find_map(|row| match row {
            Row::Message { message, .. } => Some(message.id),
            Row::Day(_) | Row::Unread | Row::Ad(_) => None,
        });
        if let Some(id) = away.filter(|id| self.chat(*id).is_some_and(|c| c.end != i64::MAX)) {
            // The rows stay until the new ones are here.
            self.load_history(id, cx);
        } else if self.thread.as_ref().is_some_and(|thread| thread.end != i64::MAX) {
            self.load_thread(0, cx);
        } else if let Some(to) = newest {
            let flight = Flight { to, from: None, side: 1., start: Instant::now() };
            self.bar.shown.flight.set(Some(flight));
            self.read_soon(cx);
        }
        cx.notify();
    }

    /// Whether the button that leads down is wanted:
    /// HistoryWidget::cornerButtonsDownShown.
    pub fn is_away(&self) -> bool {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return false };
        if self.thread.as_ref().map_or(chat.end, |thread| thread.end) != i64::MAX
            || !self.bar.shown.returns.is_empty()
        {
            return true;
        }
        let left = self.list.max_offset_for_scrollbar().y + self.list.scroll_px_offset_for_scrollbar().y;
        left > px(TO_DOWN_SHOWN_AFTER) || self.unread_below()
    }

    /// The round buttons in the corner of the open chat, where
    /// CornerButtons::updatePositions puts them: the one that leads down
    /// comes up from under the edge, those to mentions and reactions come in
    /// from the side above it, each in historyToDownDuration and evenly.
    /// `away` tells whether the first of them is wanted.
    pub fn corner_buttons(&self, away: bool, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.selected.and_then(|id| self.chat(id))?;
        let unread = if self.thread.is_none() { chat.unread } else { 0 };
        let down = round_button("to-end", "history_down_arrow", scale)
            .when(unread > 0, |el| el.child(crate::messages::unread::count_above(unread)))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                // With Ctrl it goes past the answers that were followed.
                this.go_down(event.modifiers().control, cx)
            }));
        let [(mentions, mention), (reactions, reaction)] = self.thing_buttons(scale, cx);
        let stash = crate::kit::tooltip::tip(round_button("stash", "history_stash", scale), t("lng_stash_restore"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.key_stash_message(window, cx);
            }));
        let wanted = [away, mentions, reactions, self.has_stash(cx)].map(f32::from);
        let id = ("corner-buttons", chat.id as u64);
        let corner = div().absolute().inset_0();
        let buttons = anim::follow(id, wanted, TO_DOWN_DURATION, corner, move |el, [down_in, mention_in, reaction_in, stash_in]| {
            // A button is 52 by 62 with its circle at (5, 15), and stands
            // historyToDownPosition (12, 10) from the corner; the next one
            // is historyUnreadThingsSkip 4 above it.
            let there = |shown: f32, button: gpui::Stateful<gpui::Div>| (shown > 0.).then_some(button);
            let from_side = |shown: f32| px(64. * shown - 47.);
            let above = 15. + 66. * down_in;
            el.children(there(down_in, down).map(|el| el.right(px(17.)).bottom(px(72. * down_in - 57.))))
                .children(there(mention_in, mention).map(|el| el.right(from_side(mention_in)).bottom(px(above))))
                .children(there(reaction_in, reaction).map(|el| {
                    el.right(from_side(reaction_in)).bottom(px(above + 66. * mention_in))
                }))
                .children(there(stash_in, stash).map(|el| {
                    el.right(from_side(stash_in)).bottom(px(above + 66. * (mention_in + reaction_in)))
                }))
        });
        Some(buttons.into_any_element())
    }
}

/// historyToDownShownAfter: how far from its end the chat shows the button
/// that leads there
const TO_DOWN_SHOWN_AFTER: f32 = 480.;
/// historyToDownDuration
const TO_DOWN_DURATION: u64 = 150;

/// historyToDown: the circle of a button in the corner of the chat, with its
/// shadow, its ripple and its icon. Whoever shows it says where it stands.
pub fn round_button(id: &'static str, name: &'static str, scale: f32) -> gpui::Stateful<gpui::Div> {
    div()
        .id(id)
        .absolute()
        .size(px(42.))
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        // The message under it is not clicked too.
        .block_mouse_except_scroll()
        .cursor_pointer()
        .shadow(crate::kit::shadow::button())
        .bg(c("historyToDownBg"))
        .hover(|s| s.bg(c("historyToDownBgOver")))
        .child(anim::ripple_of("ripple", anim::Shape::Circle(21.), "historyToDownBgRipple"))
        .child(icon(name, c("historyToDownFg"), scale))
}

#[cfg(test)]
mod tests {
    use super::{Message, Quote, Row, before_newer, changed, lead, marked_at, quoted_part, rest, start_for};

    #[test]
    fn an_ad_is_no_newer_message() {
        let row = |id: i64| Row::Message {
            message: Message { id, ..Message::default() },
            album: Vec::new(),
            first: true,
            last: true,
            read: true,
            face: None,
        };
        let ad = || Row::Ad(Default::default());
        assert_eq!(before_newer(&[row(1), row(2), ad()], 2), None);
        assert_eq!(before_newer(&[row(1), row(2), row(3), ad()], 2), Some(1));
        assert_eq!(before_newer(&[row(1), ad(), Row::Day("1 января".into()), row(3)], 1), Some(0));
        assert_eq!(before_newer(&[ad()], 1), None);
    }

    fn quote(text: &str, at: i32) -> Quote {
        Quote { text: text.into(), at }
    }

    #[test]
    fn a_message_comes_to_rest_in_the_middle() {
        // Rows of 50 in a list of 400.
        let mut even = |_: usize| 50.;
        assert_eq!(rest(10, 400., 30, None, &mut even), (175., false));
        // The last rows cannot leave the bottom of the list.
        assert_eq!(rest(29, 400., 30, None, &mut even), (350., true));
        assert_eq!(rest(27, 400., 30, None, &mut even), (250., true));
        // Only one row is above the second one.
        assert_eq!(rest(1, 400., 30, None, &mut even), (50., false));
        // A row higher than the list begins at its top.
        let mut tall = |ix: usize| if ix == 5 { 900. } else { 50. };
        assert_eq!(rest(5, 400., 30, None, &mut tall), (0., false));
        // What is quoted of it is in sight: already, at the lower edge, and
        // from its beginning when it is higher than the list itself.
        assert_eq!(rest(5, 400., 30, Some((100., 160.)), &mut tall), (0., false));
        assert_eq!(rest(5, 400., 30, Some((600., 660.)), &mut tall), (-260., false));
        assert_eq!(rest(5, 400., 30, Some((200., 800.)), &mut tall), (-200., false));
        // At the end of the chat the list goes no farther than its last row.
        assert_eq!(rest(5, 400., 6, Some((850., 910.)), &mut tall), (-500., true));
        // A message that has room enough comes to the middle all the same.
        assert_eq!(rest(10, 400., 30, Some((600., 660.)), &mut tall), (175., false));
    }

    #[test]
    fn the_way_to_a_message_is_measured_in_rows() {
        let mut even = |_: usize| 50.;
        // The list begins 20 into the fifth row.
        assert_eq!(lead(10, (4, 20.), 400., 30, &mut even), Some(280.));
        assert_eq!(lead(2, (4, 20.), 400., 30, &mut even), Some(-120.));
        // At its end it shows the last rows.
        assert_eq!(lead(28, (30, 0.), 400., 30, &mut even), Some(300.));
        assert_eq!(lead(25, (4, 0.), 400., 30, &mut even), None);
        assert_eq!(start_for(10, 175., 30, &mut even), (6, 25.));
        assert_eq!(start_for(10, 0., 30, &mut even), (10, 0.));
        assert_eq!(start_for(10, -120., 30, &mut even), (12, 20.));
        assert_eq!(start_for(1, 175., 30, &mut even), (0, 0.));
    }

    #[test]
    fn the_mark_of_a_message_comes_and_goes() {
        assert_eq!(marked_at(250., false, false), (0.5, 0.));
        assert_eq!(marked_at(2000., false, false), (0.5, 0.));
        assert_eq!(marked_at(3600., false, false), (0., 0.));
        // With a quoted part it draws itself together and stays longer.
        assert_eq!(marked_at(900., true, false), (1., 0.));
        assert_eq!(marked_at(1100., true, false), (1., 0.5));
        assert_eq!(marked_at(4450., true, false), (0.5, 1.));
        // Without animations it is there for three seconds.
        assert_eq!(marked_at(2999., false, true), (1., 0.));
        assert_eq!(marked_at(3001., false, true), (0., 0.));
    }

    #[test]
    fn a_quote_is_found_in_its_message() {
        assert_eq!(quoted_part("one two\nthree", &quote("two three", 0)), Some(4..13));
        assert_eq!(quoted_part("one two", &quote("one two", 0)), Some(0..7));
        // The nearest of several, by UTF-16 units: the emoji has two.
        assert_eq!(quoted_part("да 🎲 да да", &quote("да", 6)), Some(10..14));
        assert_eq!(quoted_part("да 🎲 да да", &quote("да", 9)), Some(15..19));
        assert_eq!(quoted_part("да 🎲 да да", &quote("да", 1)), Some(0..4));
        assert_eq!(quoted_part("да 🎲 да да", &quote("да", 99)), Some(15..19));
        assert_eq!(quoted_part("one two", &quote("four", 0)), None);
        // A quote with a part that is covered is found where that part is.
        assert_eq!(quoted_part("да, но ёж тут", &quote("но ▚▚", 0)), Some(6..15));
        assert_eq!(quoted_part("one two", &quote("", 0)), None);
        // The message is edited while it is marked: the part moves or goes.
        assert_eq!(quoted_part("ещё one two", &quote("two", 0)), Some(11..14));
        assert_eq!(quoted_part("да", &quote("two", 0)), None);
    }

    fn plan(old: &str, new: &str) -> (std::ops::Range<usize>, usize) {
        let (a, b) = (old.as_bytes(), new.as_bytes());
        changed(a.len(), b.len(), |i, j| a[i] == b[j])
    }

    #[test]
    fn only_what_changed_is_replaced() {
        assert_eq!(plan("abc", "abc"), (3..3, 0));
        // Older messages come first, new ones last.
        assert_eq!(plan("cde", "abcde"), (0..0, 2));
        assert_eq!(plan("abc", "abcd"), (3..3, 1));
        // A deleted one, and one that got its real number.
        assert_eq!(plan("abcd", "acd"), (1..2, 0));
        assert_eq!(plan("abc", "abd"), (2..3, 1));
        // The label of a day stays above what was loaded.
        assert_eq!(plan("Dxy", "Dabxy"), (1..1, 2));
        assert_eq!(plan("", "ab"), (0..0, 2));
        assert_eq!(plan("ab", ""), (0..2, 0));
        assert_eq!(plan("aa", "aaa"), (2..2, 1));
    }
}
