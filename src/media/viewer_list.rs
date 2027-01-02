//! The photos and videos of a whole chat for the viewer, also those that
//! the chat has not loaded: Telegram is asked for the ones around the shown one.

use crate::{
    media::viewer::{Shot, Sort, kinds},
    telegram::model::Message,
    telegram::td::convert,
    ui::Rustgram,
};
use gpui::Context;
use std::{
    rc::Rc,
    sync::atomic::{AtomicU64, Ordering},
};
use tdlib_rs::{
    enums::{Count, FoundChatMessages, SearchMessagesFilter},
    functions,
};

/// kIdsLimit: how many are asked for on each side of the shown one.
const SIDE: i32 = 48;
/// kIdsPreloadAfter: more are asked for this close to the end of what is known.
const NEAR: usize = 28;
/// How many questions in a row look for the next picture among the files
const LOOKS: u32 = 10;
/// Every question has its own number, whichever viewer asks.
static ASKED: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Default)]
pub(super) struct List {
    /// The whole chat is leafed through, not only what was given
    pub whole: bool,
    /// What Telegram has found, oldest first
    pub found: Rc<Vec<Message>>,
    /// How many older ones are not in the list, and how many there are in all
    before: Option<usize>,
    total: Option<usize>,
    /// The question that is not answered yet
    asked: Option<u64>,
    /// Nothing older, nothing newer is left to ask for
    first: bool,
    last: bool,
    /// How many questions have gone on by themselves past files without pictures
    looks: u32,
}

impl List {
    /// The message around which more is asked for. Of the files only some are
    /// pictures: there it goes on from the last one that was looked through on
    /// that side, or everything beyond many others would never be found.
    fn next(&self, sort: Sort, shown: i64, (older, newer): (bool, bool)) -> i64 {
        // On both sides by turns
        let back = older && (!newer || self.looks % 2 == 0);
        let edge = match back {
            _ if sort != Sort::Files => None,
            true => self.found.first().map(|message| message.id.min(shown)),
            false => self.found.last().filter(|_| newer).map(|message| message.id.max(shown)),
        };
        edge.unwrap_or(shown)
    }

    /// Which one of how many the picture at `at` is, counted from the oldest.
    pub fn counted(&self, at: usize, len: usize) -> (usize, usize) {
        match (self.before, self.total) {
            (Some(before), Some(total)) if before + len <= total => (before + at, total),
            _ => (at, len),
        }
    }
}

/// Whether an answer around `asked` has come to the oldest and to the newest
/// picture of the chat: on that side fewer came than were asked for, and
/// nothing is known beyond them. An answer that only repeats what is known
/// tells nothing about the ends.
fn reached(asked: i64, came: &[i64], known: &[Shot]) -> (bool, bool) {
    let older = came.iter().filter(|id| **id < asked);
    let newer = came.iter().filter(|id| **id > asked);
    let oldest = older.clone().min().copied().unwrap_or(asked);
    let newest = newer.clone().max().copied().unwrap_or(asked);
    let first = older.count() < SIDE as usize && known.iter().all(|shot| shot.message >= oldest);
    let last = newer.count() < SIDE as usize && known.iter().all(|shot| shot.message <= newest);
    (first, last)
}

/// Puts found pictures among the known ones, oldest first and each once.
pub(super) fn merged(known: &[Shot], found: Vec<Shot>) -> Vec<Shot> {
    let new = found.into_iter().filter(|shot| known.iter().all(|old| old.message != shot.message));
    let mut all: Vec<Shot> = known.iter().cloned().chain(new).collect();
    all.sort_by_key(|shot| shot.message);
    all
}

impl Rustgram {
    /// Asks for the pictures around the shown one when it is close to the
    /// end of the known ones (validateSharedMedia).
    pub(super) fn viewer_load(&mut self, cx: &mut Context<Self>) {
        if let Some(viewer) = &mut self.viewer {
            viewer.list.looks = 0;
        }
        self.viewer_look(cx);
    }

    fn viewer_look(&mut self, cx: &mut Context<Self>) {
        // The made-up chats are loaded whole.
        let Some(client) = self.client() else { return };
        let Some(viewer) = &mut self.viewer else { return };
        let (at, len, list) = (viewer.at, viewer.shots.len(), &mut viewer.list);
        let (older, newer) = (at < NEAR && !list.first, len - 1 - at < NEAR && !list.last);
        if !list.whole || list.asked.is_some() || !(list.total.is_none() || older || newer) {
            return;
        }
        let number = ASKED.fetch_add(1, Ordering::Relaxed);
        list.asked = Some(number);
        let shot = &viewer.shots[at];
        let (chat, message) = (shot.chat, list.next(viewer.sort, shot.message, (older, newer)));
        let filter = match viewer.sort {
            Sort::Gifs => SearchMessagesFilter::Animation,
            Sort::Films => SearchMessagesFilter::PhotoAndVideo,
            Sort::Files => SearchMessagesFilter::Document,
        };
        let topic = self.topic(chat);
        cx.spawn(async move |this, cx| {
            let found = functions::search_chat_messages(
                chat,
                topic.clone(),
                String::new(),
                None,
                message,
                -SIDE,
                2 * SIDE + 1,
                Some(filter.clone()),
                client,
            )
            .await;
            // Counted from the newest one, which is the first.
            let place = functions::get_chat_message_position(chat, topic, filter, message, client).await;
            let _ = this.update(cx, |this, cx| {
                // Another viewer may be open by now, also one of the same chat.
                let Some(viewer) = this.viewer.as_mut().filter(|v| v.list.asked == Some(number))
                else {
                    return;
                };
                viewer.list.asked = None;
                let found = match found {
                    Ok(FoundChatMessages::FoundChatMessages(found)) => found,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        // What is loaded can still be leafed through.
                        (viewer.list.first, viewer.list.last) = (true, true);
                        return;
                    }
                };
                let place = match place {
                    Ok(Count::Count(place)) => Some(place.count.max(1) as usize),
                    Err(_) => None,
                };
                let mut messages: Vec<Message> =
                    found.messages.iter().map(|m| convert(m, &this.chats, &this.people)).collect();
                messages.reverse();
                this.viewer_found(message, messages, found.total_count, place, cx);
            });
        })
        .detach();
    }

    /// Takes in what Telegram has found around `message`: `place` is its
    /// number among `total`, counted from the newest.
    fn viewer_found(
        &mut self,
        message: i64,
        messages: Vec<Message>,
        total: i32,
        place: Option<usize>,
        cx: &mut Context<Self>,
    ) {
        let Some(viewer) = &mut self.viewer else { return };
        let shown = viewer.shot().message;
        let chat = viewer.shot().chat;
        let came: Vec<i64> = messages.iter().map(|m| m.id).collect();
        let mut found = kinds(chat, &messages, viewer.sort);
        found.retain(|shot| !shot.vanishes);
        let all = merged(&viewer.shots, found);
        let (first, last) = reached(message, &came, &all);
        viewer.list.first |= first;
        viewer.list.last |= last;
        let known: Vec<Message> = viewer.list.found.iter().cloned().collect();
        let fresh = messages.into_iter().filter(|m| known.iter().all(|old| old.id != m.id));
        let mut kept: Vec<Message> = known.iter().cloned().chain(fresh).collect();
        kept.sort_by_key(|m| m.id);
        viewer.list.found = Rc::new(kept);
        viewer.at = all.iter().position(|shot| shot.message == shown).unwrap_or(0);
        let asked = all.iter().position(|shot| shot.message == message);
        viewer.shots = Rc::new(all);
        // Among the files there are others than pictures, which are not leafed through.
        let place = place.filter(|_| viewer.sort != Sort::Files);
        if let (Some(place), Some(asked), Ok(total)) = (place, asked, usize::try_from(total)) {
            // Older than the asked one are those that are not newer and not itself.
            viewer.list.total = Some(total);
            viewer.list.before = total.checked_sub(place).and_then(|older| older.checked_sub(asked));
        } else {
            // Without a count the list is what it is.
            viewer.list.total = Some(0);
            viewer.list.before = None;
        }
        // No picture to leaf to may mean that there are only other files so far.
        let (at, len, list) = (viewer.at, viewer.shots.len(), &mut viewer.list);
        let stuck = (at == 0 && !list.first) || (at + 1 == len && !list.last);
        if viewer.sort == Sort::Files && stuck && list.looks + 1 < LOOKS {
            list.looks += 1;
            self.viewer_look(cx);
        }
        self.viewer_index();
        self.viewer_strip_moved(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::{self, MediaKind};

    fn shot(message: i64) -> Shot {
        let media = model::demo_media(MediaKind::Photo);
        Shot { chat: 1, message, title: String::new(), date: 0, caption: String::new(), media, vanishes: false }
    }

    #[test]
    fn found_pictures_join_the_known_ones_in_their_order() {
        let known = [shot(30), shot(40)];
        let all = merged(&known, vec![shot(10), shot(30), shot(35), shot(50)]);
        assert_eq!(all.iter().map(|shot| shot.message).collect::<Vec<_>>(), [10, 30, 35, 40, 50]);
    }

    #[test]
    fn an_answer_that_is_known_already_does_not_end_the_list() {
        // A chat that has loaded 160 pictures; the 101st is shown and asked about.
        let known: Vec<Shot> = (1..=160).map(|n| shot(n * 10)).collect();
        let page = |from: i64, to: i64| (from..=to).map(|n| n * 10).collect::<Vec<i64>>();
        let came = page(101 - SIDE as i64, 101 + SIDE as i64);
        let all = merged(&known, came.iter().map(|id| shot(*id)).collect());
        assert_eq!(all.len(), 160);
        assert_eq!(reached(1010, &came, &all), (false, false));
        // Fewer than were asked for, and nothing known beyond them: that is an end.
        assert_eq!(reached(30, &page(1, 3 + SIDE as i64), &known), (true, false));
        assert_eq!(reached(1600, &page(160 - SIDE as i64, 160), &known), (false, true));
        // A short answer in the middle of what is known is not.
        assert_eq!(reached(1010, &page(100, 102), &known), (false, false));
    }

    #[test]
    fn files_without_pictures_are_looked_past() {
        let message = |id| Message { id, ..Message::default() };
        let mut list = List { found: Rc::new((3..=9).map(message).collect()), ..List::default() };
        let (back, on, both) = ((true, false), (false, true), (true, true));
        assert_eq!((list.next(Sort::Files, 5, back), list.next(Sort::Files, 5, on)), (3, 9));
        // By turns when there is nothing on both sides
        assert_eq!(list.next(Sort::Files, 5, both), 3);
        list.looks = 1;
        assert_eq!(list.next(Sort::Files, 5, both), 9);
        // A shown one that lies beyond all of them is asked about itself.
        assert_eq!((list.next(Sort::Files, 1, back), list.next(Sort::Files, 20, on)), (1, 20));
        // All that is found of the others is a picture.
        assert_eq!(list.next(Sort::Films, 5, back), 5);
        assert_eq!(List::default().next(Sort::Files, 5, both), 5);
    }

    #[test]
    fn pictures_are_counted_from_the_oldest_of_the_chat() {
        let list = List { before: Some(100), total: Some(120), ..List::default() };
        assert_eq!(list.counted(3, 20), (103, 120));
        // A count that does not fit what is there is not shown.
        assert_eq!(list.counted(3, 30), (3, 30));
        assert_eq!(List::default().counted(0, 2), (0, 2));
    }
}
