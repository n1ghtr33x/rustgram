//! What has not been read in the open chat: the line above it, marking as
//! read what is seen, and the buttons to mentions and reactions.

use crate::kit::lang::{say, t};
use crate::{
    telegram::model::{Chat, Message},
    telegram::td::HISTORY,
    kit::theme::c,
    ui::{Row, Rustgram},
};
use gpui::{Context, FontWeight, ListOffset, Stateful, div, prelude::*, px};
use std::time::Duration;
use tdlib_rs::{
    enums::{FoundChatMessages, Messages, SearchMessagesFilter},
    functions, types,
};

/// How long a message has to be there before it counts as read
const LOOK: Duration = Duration::from_millis(250);

#[derive(Default)]
pub struct Bar {
    /// The last message that was read before the chat was opened. The line
    /// comes after it; zero means that there is no line.
    pub after: i64,
    /// Whether the chat still has to be scrolled there
    pub pending: bool,
    /// Everything up to this message has been reported as read.
    read: i64,
    /// Whether a look at what is visible is planned
    soon: bool,
    /// How the chat is shown. It lives here because this is what every chat
    /// begins anew with.
    pub shown: crate::messages::history::Shown,
}

#[derive(Clone, Copy, PartialEq)]
pub enum Thing {
    Mention,
    Reaction,
}

/// The first message below the line.
pub fn first_unread(messages: &[&Message], after: i64) -> Option<i64> {
    if after == 0 {
        return None;
    }
    messages.iter().find(|m| m.id > after && !m.out).map(|m| m.id)
}

/// Whether a row begins below the lower edge `bottom` of the list, which shows
/// the rows from `top` on. Its own upper edge is `place`: the list measures
/// the rows that are near, so one without a place is far below.
fn is_below(row: usize, top: usize, place: Option<f32>, bottom: f32) -> bool {
    row >= top && place.is_none_or(|place| place >= bottom)
}

/// In made-up chats the last message that is read follows from the count.
fn read_in_demo(chat: &Chat) -> i64 {
    let incoming = chat.messages.iter().rev().filter(|m| !m.out);
    let first = incoming.take(chat.unread as usize).last().map_or(0, |m| m.id);
    chat.messages.iter().rev().find(|m| m.id < first).map_or(0, |m| m.id)
}

pub fn line(wide: bool) -> gpui::Div {
    div().w_full().py(px(8.)).child(
        // historyUnreadBarHeight
        div()
            .w_full()
            .h(px(32.))
            .flex()
            .items_center()
            .bg(c("historyUnreadBarBg"))
            .text_color(c("historyUnreadBarFg"))
            .font_weight(FontWeight::SEMIBOLD)
            .child(
                div()
                    .w_full()
                    .when(wide, |el| el.max_w(px(crate::ui::WIDE_LINE)))
                    .text_center()
                    .child(t("lng_unread_bar_some")),
            )
    )
}

impl Rustgram {
    /// Shows the chat from its first unread message on. Returns whether there
    /// is one; otherwise the chat is opened at its end.
    pub fn open_at_unread(&mut self, id: i64, cx: &mut Context<Self>) -> bool {
        let client = self.td.as_ref().map(|td| td.client);
        let Some(chat) = self.chat(id).filter(|chat| chat.unread > 0) else { return false };
        let after = if client.is_some() { chat.read_inbox } else { read_in_demo(chat) };
        if after == 0 {
            return false;
        }
        let there = chat.loaded
            && chat.end == i64::MAX
            && chat.start <= after
            && chat.messages.iter().any(|m| m.id > after && !m.out);
        self.bar = Bar { after, pending: true, read: after, ..Bar::default() };
        let Some(client) = client.filter(|_| !there) else {
            self.show_line(cx);
            return true;
        };
        cx.spawn(async move |this, cx| {
            let mut found: Vec<types::Message> = Vec::new();
            // The first answer may hold only what is already on the computer.
            for _ in 0..3 {
                let half = HISTORY as i32 / 2;
                let page =
                    functions::get_chat_history(id, after, -half, 2 * half, false, client).await;
                let Ok(Messages::Messages(page)) = page else { break };
                found = page.messages.into_iter().flatten().collect();
                if found.iter().any(|m| m.id > after) {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| {
                let here = this.selected == Some(id) && this.thread.is_none();
                // The user may have gone to another message meanwhile.
                if !here || !this.bar.pending || this.bar.after != after {
                    return;
                }
                if !found.iter().any(|m| m.id > after) {
                    this.bar = Bar::default();
                    this.load_history(id, cx);
                    return;
                }
                if let Some(chat) = this.chat_mut(id) {
                    let newest = found.iter().map(|m| m.id).max().unwrap_or(after);
                    let whole = chat.last.as_ref().is_some_and(|last| newest >= last.id);
                    chat.start = found.iter().map(|m| m.id).min().unwrap_or(after);
                    chat.end = if whole { i64::MAX } else { newest };
                    (chat.loaded, chat.complete, chat.loading) = (true, false, false);
                }
                for message in found.iter().rev() {
                    this.insert(message, cx);
                }
                this.show_line(cx);
            });
        })
        .detach();
        true
    }

    fn show_line(&mut self, cx: &mut Context<Self>) {
        self.bar.pending = false;
        self.rebuild();
        if let Some(item_ix) = self.rows.iter().position(|row| matches!(row, Row::Unread)) {
            self.list.scroll_to(ListOffset { item_ix, offset_in_item: px(0.) });
        }
        self.read_soon(cx);
        cx.notify();
    }

    /// Marks as read what is on the screen, once it is drawn.
    pub fn read_soon(&mut self, cx: &mut Context<Self>) {
        if self.thread.is_some() || std::mem::replace(&mut self.bar.soon, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(LOOK).await;
            let _ = this.update(cx, |this, cx| {
                this.bar.soon = false;
                this.read_visible(cx);
            });
        })
        .detach();
    }

    fn read_visible(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return };
        // Under the log of its actions nobody sees the messages.
        if self.thread.is_some() || self.bar.pending || self.log_shown().is_some() {
            return;
        }
        let (id, read) = (chat.id, self.bar.read.max(chat.read_inbox));
        let view = self.list.viewport_bounds();
        // At the very end the list does not say where its rows are.
        let at_end = self.list.logical_scroll_top().item_ix >= self.rows.len();
        let seen = |ix: usize| {
            at_end || self.list.bounds_for_item(ix).is_some_and(|row| {
                let edge = row.top() + row.size.height.min(px(20.));
                edge <= view.bottom() && row.bottom() > view.top()
            })
        };
        let mut ids = Vec::new();
        for (ix, row) in self.rows.iter().enumerate() {
            let Row::Message { message, album, .. } = row else { continue };
            if message.out || !seen(ix) {
                continue;
            }
            ids.push(message.id);
            ids.extend(album.iter().map(|part| part.id));
        }
        ids.retain(|id| *id > read);
        ids.sort();
        ids.dedup();
        let Some(newest) = ids.last().copied() else { return };
        self.bar.read = newest;
        if self.td.is_none() {
            if let Some(chat) = self.chat_mut(id) {
                let left = chat.messages.iter().filter(|m| m.id > newest && !m.out).count();
                chat.unread = chat.unread.min(left as i32);
            }
            cx.notify();
        }
        self.mark_read(id, ids, cx);
    }

    /// The round buttons to the mentions and to the reactions that have not
    /// been seen, and whether each is wanted.
    pub fn thing_buttons(&self, scale: f32, cx: &mut Context<Self>) -> [(bool, Stateful<gpui::Div>); 2] {
        let chat = self.selected.and_then(|id| self.chat(id)).filter(|_| self.thread.is_none());
        let (mentions, hearts) = chat.map_or((0, 0), |chat| (chat.mentions, chat.hearts));
        [
            (Thing::Mention, "to-mention", "history_unread_mention", mentions),
            (Thing::Reaction, "to-reaction", "history_unread_reaction", hearts),
        ]
        .map(|(thing, id, name, count)| {
            let button = crate::messages::history::round_button(id, name, scale)
                .when(count > 0, |el| el.child(count_above(count)))
                .on_click(cx.listener(move |this, _, _, cx| this.next_thing(thing, cx)))
                .on_mouse_down(
                    gpui::MouseButton::Right,
                    cx.listener(move |this, _, _, cx| this.read_things(thing, cx)),
                );
            (count > 0, button)
        })
    }

    /// Whether the first message that has not been read lies below what is
    /// seen: the button that leads down is there for it.
    pub fn unread_below(&self) -> bool {
        let chat = self.selected.and_then(|id| self.chat(id));
        let Some(chat) = chat.filter(|chat| chat.unread > 0 && self.thread.is_none()) else { return false };
        let read = if self.td.is_some() { chat.read_inbox } else { read_in_demo(chat) };
        let read = read.max(self.bar.read);
        let unread = |row: &Row| matches!(row, Row::Message { message, .. } if message.id > read && !message.out);
        let Some(first) = self.rows.iter().position(unread) else { return false };
        let top = self.list.logical_scroll_top().item_ix;
        let known = top < self.rows.len() && self.list.bounds_for_item(top).is_some();
        let place = self.list.bounds_for_item(first).map(|row| row.top().as_f32());
        known && is_below(first, top, place, self.list.viewport_bounds().bottom().as_f32())
    }

    /// The right button marks all of them as seen.
    fn read_things(&mut self, thing: Thing, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(id) = self.selected else { return };
        let Some(chat) = self.chat_mut(id) else { return };
        match thing {
            Thing::Mention => chat.mentions = 0,
            Thing::Reaction => chat.hearts = 0,
        }
        cx.notify();
        let Some(client) = client else { return };
        const FAILURE: &str = "own_could_not_mark_as_read";
        match thing {
            Thing::Mention => {
                self.attempt(t(FAILURE), cx, functions::read_all_chat_mentions(id, client))
            }
            Thing::Reaction => {
                self.attempt(t(FAILURE), cx, functions::read_all_chat_reactions(id, client))
            }
        }
    }

    /// Goes to the oldest mention or reaction that has not been seen.
    fn next_thing(&mut self, thing: Thing, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let own = thing == Thing::Reaction;
            let Some(chat) = self.chat_mut(id) else { return };
            let found = chat.messages.iter().find(|m| m.out == own).map(|m| m.id);
            match thing {
                Thing::Mention => chat.mentions = 0,
                Thing::Reaction => chat.hearts = 0,
            }
            if let Some(found) = found {
                self.jump_to(found, cx);
            }
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let filter = match thing {
                Thing::Mention => SearchMessagesFilter::UnreadMention,
                Thing::Reaction => SearchMessagesFilter::UnreadReaction,
            };
            let text = String::new();
            let found =
                functions::search_chat_messages(id, None, text, None, 0, 0, 100, Some(filter), client)
                    .await;
            let _ = this.update(cx, |this, cx| {
                if this.selected != Some(id) || this.thread.is_some() {
                    return;
                }
                let FoundChatMessages::FoundChatMessages(found) = match found {
                    Ok(found) => found,
                    Err(error) => {
                        this.notify_user(say("own_could_not_find", &[("message", &error.message)]), cx);
                        return;
                    }
                };
                let Some(oldest) = found.messages.iter().map(|m| m.id).min() else {
                    // Deleted since then
                    if let Some(chat) = this.chat_mut(id) {
                        match thing {
                            Thing::Mention => chat.mentions = 0,
                            Thing::Reaction => chat.hearts = 0,
                        }
                    }
                    cx.notify();
                    return;
                };
                this.jump_to(oldest, cx);
                // Looking at it makes Telegram take it off the count.
                this.mark_read(id, vec![oldest], cx);
            });
        })
        .detach();
    }
}

/// The number at the top of a round button: JumpDownButton::paintEvent. It
/// is historyToDownBadgeSize high, begins with the button of 52 by 62, which
/// is 15 above its circle, and never has the colour of a muted chat.
pub fn count_above(count: i32) -> gpui::Div {
    div().absolute().top(px(-15.)).left(px(-10.)).right(px(-10.)).flex().justify_center().child(
        div()
            .flex_none()
            .h(px(22.))
            .min_w(px(22.))
            .px(px(5.)) // dialogsUnreadPadding
            .rounded(px(11.))
            .flex()
            .items_center()
            .justify_center()
            .bg(c("dialogsUnreadBg"))
            .text_color(c("dialogsUnreadFg"))
            .font_weight(FontWeight::SEMIBOLD)
            .child(badge_text(count)),
    )
}

/// ComputeUnreadBadgeText with four digits allowed: longer numbers keep
/// their last four after two dots.
fn badge_text(count: i32) -> String {
    let text = count.to_string();
    if text.len() > 5 { format!("..{}", &text[text.len() - 4..]) } else { text }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::ChatKind;

    fn message(id: i64, out: bool) -> Message {
        Message { id, out, ..Message::default() }
    }

    #[test]
    fn the_line_comes_before_the_first_unread_message() {
        let all = [message(1, false), message(2, true), message(3, true), message(4, false)];
        let all: Vec<&Message> = all.iter().collect();
        assert_eq!(first_unread(&all, 2), Some(4));
        assert_eq!(first_unread(&all, 0), None);
        assert_eq!(first_unread(&all, 4), None);
    }

    #[test]
    fn a_row_below_the_edge_is_told() {
        // The list shows the rows from the fourth on and ends at 500.
        assert!(is_below(7, 4, Some(500.), 500.));
        assert!(!is_below(6, 4, Some(460.), 500.));
        // It has just come, or is too far to be measured.
        assert!(is_below(40, 4, None, 500.));
        // The list does not say where the rows above are.
        assert!(!is_below(2, 4, None, 500.));
    }

    #[test]
    fn long_numbers_keep_their_end() {
        assert_eq!(badge_text(7), "7");
        assert_eq!(badge_text(12345), "12345");
        assert_eq!(badge_text(123456), "..3456");
    }

    #[test]
    fn made_up_chats_know_what_was_read() {
        let mut chat = Chat::new(5, ChatKind::Group, "");
        chat.messages = vec![message(1, false), message(2, true), message(3, false), message(4, false)];
        chat.unread = 2;
        assert_eq!(read_in_demo(&chat), 2);
        // Nothing before them is known.
        chat.unread = 9;
        assert_eq!(read_in_demo(&chat), 0);
    }
}
