//! Loads older and newer messages while the chat is scrolled, and opens old
//! messages in the middle of the history.

use crate::{
    kit::icons::icon,
    telegram::td::HISTORY,
    kit::theme::c,
    ui::{Row, Rustgram, Thread},
};
use gpui::{AnimationExt, AnyElement, Bounds, Context, ListOffset, Pixels, div, prelude::*, px};
use std::{cell::RefCell, collections::BTreeMap, ops::Range, rc::Rc};
use tdlib_rs::{enums::Messages, functions, types};

/// How close to the edge, in rows, the next part is asked for.
const NEAR: usize = 12;

/// Where the rows that are drawn lie in the window, by their numbers. Each
/// row writes its place down while it is drawn: at its end the list itself
/// does not tell where its rows are.
pub type Spots = Rc<RefCell<BTreeMap<usize, Bounds<Pixels>>>>;

/// How the open chat is shown at the moment. Every chat begins with a new one.
#[derive(Default)]
pub struct Shown {
    pub spots: Spots,
    pub dates: crate::messages::floating::Dates,
}

/// What has to be replaced to turn `old` rows into `new` ones: a range of the
/// old rows and the number of rows that take its place.
fn changed(old: usize, new: usize, same: impl Fn(usize, usize) -> bool) -> (Range<usize>, usize) {
    let short = old.min(new);
    let before = (0..short).take_while(|&i| same(i, i)).count();
    let after = (1..=short - before).take_while(|&i| same(old - i, new - i)).count();
    (before..old - after, new - after - before)
}

fn same(a: &Row, b: &Row) -> bool {
    match (a, b) {
        (Row::Day(a), Row::Day(b)) => a == b,
        (Row::Unread, Row::Unread) => true,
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
        // Days move when older messages come, so hold on to a message.
        let day = matches!(old.get(top.item_ix), Some(Row::Day(_) | Row::Unread));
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
        if self.list.logical_scroll_top().item_ix < NEAR {
            self.load_older(cx);
        }
        if visible_end + NEAR >= self.rows.len() {
            self.load_newer(cx);
        }
        self.dates_scrolled(cx);
        self.read_soon(cx);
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
                        let text = format!("Не удалось загрузить сообщения: {}", error.message);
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
        self.refresh();
        // The list would follow the end and skip everything new.
        if at_end && self.rows.len() > count && count > 0 {
            self.list.scroll_to(ListOffset { item_ix: count - 1, offset_in_item: px(0.) });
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
        self.bar.pending = false;
        if self.reveal(id) {
            self.read_soon(cx);
            cx.notify();
            return;
        }
        let Some(chat) = self.selected.filter(|_| id != 0) else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user("В примере этого сообщения нет".into(), cx);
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
                    this.notify_user("Сообщение удалено или недоступно".into(), cx);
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
            self.notify_user("Этого сообщения здесь нет".into(), cx);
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
                    this.notify_user("Сообщение удалено или недоступно".into(), cx);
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
                Row::Day(_) | Row::Unread => false,
            });
        if let Some(row) = row {
            if self.list.bounds_for_item(row).is_none() {
                let up = row < self.list.logical_scroll_top().item_ix;
                self.glide.start(0., if up { -40. } else { 40. });
            }
            let shown = match &self.rows[row] {
                Row::Message { message, .. } => message.id,
                Row::Day(_) | Row::Unread => id,
            };
            self.flash = Some((shown, std::time::Instant::now()));
            self.list.scroll_to_reveal_item(row);
        }
        row.is_some()
    }

    /// Goes to the newest messages.
    pub fn to_end(&mut self, cx: &mut Context<Self>) {
        if self.list.is_scrolled_to_end() == Some(false) {
            self.glide.start(0., 40.);
        }
        let away = self.selected.filter(|_| self.thread.is_none());
        if let Some(id) = away.filter(|id| self.chat(*id).is_some_and(|c| c.end != i64::MAX)) {
            // The rows stay until the new ones are here.
            self.load_history(id, cx);
        } else if self.thread.as_ref().is_some_and(|thread| thread.end != i64::MAX) {
            self.load_thread(0, cx);
        } else {
            self.list.reset(self.rows.len());
            self.read_soon(cx);
        }
        cx.notify();
    }

    /// Whether the newest messages are not on the screen.
    pub fn is_away(&self) -> bool {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return false };
        self.thread.as_ref().map_or(chat.end, |thread| thread.end) != i64::MAX
            || self.list.logical_scroll_top().item_ix < Rc::as_ref(&self.rows).len()
                && self.list.is_scrolled_to_end() != Some(true)
    }

    /// The round button that leads to the newest messages.
    pub fn down_button(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let chat = self.selected.and_then(|id| self.chat(id))?;
        let unread = if self.thread.is_none() { chat.unread } else { 0 };
        let muted = chat.muted;
        let button = div()
                .id("to-end")
                .absolute()
                .right(px(12.)) // historyToDownPosition
                .bottom(px(10.))
                .size(px(42.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .shadow(crate::kit::shadow::button())
                .bg(c("historyToDownBg"))
                .hover(|s| s.bg(c("historyToDownBgOver")))
                .child(icon("history_down_arrow", c("historyToDownFg"), scale))
                .when(unread > 0, |el| el.child(crate::messages::unread::count_above(unread, muted)))
                .on_click(cx.listener(|this, _, _, cx| this.to_end(cx)));
        let there = crate::kit::anim::spring(self.is_away());
        let button = button.with_spring(("to-end-in", chat.id as u64), there, |el, p| {
            let p = p.0.clamp(0., 1.);
            if p < 0.02 {
                return el.size(px(0.)).invisible();
            }
            el.opacity(p).bottom(px(10. - 30. * (1. - p)))
        });
        Some(button.into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::changed;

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
