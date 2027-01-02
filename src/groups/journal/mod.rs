//! The recent actions of a group or channel, shown as messages in its place:
//! history/admin_log.

mod deeds;
pub mod demo;
mod filter;
mod rows;
mod view;

#[cfg(test)]
pub use demo::message as raw;
pub use filter::Journal;

use crate::{
    groups::{
        manage::rank,
        speakers::id_of,
    },
    kit::{
        boxes::Dialog,
        input::{InputEvent, TextInput},
        lang::{t, tf, tn},
        theme::c,
    },
    messages::{previews::Page, rich::Link},
    telegram::{
        model::{ChatKind, MediaKind, Message, Press},
        td::{CHANNELS, content_media, convert},
        written::Written,
    },
    ui::{BESIDE, Row, Rustgram},
};
use deeds::{Before, Scene, Told, told};
use filter::Filter;
use gpui::{
    Context, Div, Entity, FocusHandle, Focusable, FontWeight, ListAlignment, ListState, Pixels, Point, Task, Window,
    div, prelude::*, px,
};
use rows::{rows_of, stay};
use std::{rc::Rc, time::Duration};
use tdlib_rs::{
    enums::{self, ChatEventAction as Action, ChatEvents, ChatMemberStatus as Status, MessageContent},
    functions,
    types::{self, ChatEvent},
};

/// kEventsPerPage
const PART: i32 = 100;
/// kNewEventsCheckInterval
const PAUSE: Duration = Duration::from_secs(5);
/// AutoSearchTimeout
const TYPED: Duration = Duration::from_millis(900);
/// kPreloadUpDisplayItemsBuffer
const NEAR: usize = 4;
/// Links with this in front of them are not addresses: a pack of deleted
/// messages is folded or unfolded by them.
const PACK: &str = "journal:";

/// Something that was done
pub struct Deed {
    id: i64,
    date: i64,
    who: i64,
    /// The number that a deleted message had, and whether it was the spam
    /// filter that has deleted it and may be told that it was wrong
    gone: Option<(i64, bool)>,
    /// What tells of it, from above
    shown: Vec<Message>,
}

/// The menu of a message of the log, or of somebody in it
#[derive(Clone)]
struct Menu {
    at: Point<Pixels>,
    message: i64,
    who: Option<i64>,
}

/// The recent actions of the open chat
pub struct Log {
    pub chat: i64,
    /// `Glide::number` as it was then: with another chat it grows, and the
    /// log is over.
    visit: u64,
    focus: FocusHandle,
    find: Entity<TextInput>,
    finding: bool,
    query: String,
    filter: Filter,
    /// The newest first; nothing until Telegram has answered
    deeds: Option<Vec<Deed>>,
    /// The packs of deleted messages that are unfolded, by any of their deeds
    open: Vec<i64>,
    rows: Rc<Vec<Row>>,
    list: ListState,
    /// Whether there is nothing older
    end: bool,
    busy: bool,
    /// How many have come below what is seen
    fresh: usize,
    /// The number of the last message that was made up here. All of them are
    /// below zero, where no message of Telegram has its number.
    last: i64,
    /// Tells an answer to this question from one to an earlier one, also in
    /// the log of another chat
    number: u64,
    menu: Option<Menu>,
    _typed: Option<Task<()>>,
    _news: Option<Task<()>>,
}

/// What has come since `known`, the newest first. `ask` gives the next part
/// from an action on. Nothing if a part could not be had: without it what is
/// new would not meet what is known, and there would be no way to the rest.
async fn newer(known: i64, mut ask: impl AsyncFnMut(i64) -> Option<Vec<ChatEvent>>) -> Option<Vec<ChatEvent>> {
    let mut events = ask(0).await?;
    while let Some(last) = events.last().map(|last| last.id).filter(|last| known != 0 && *last > known) {
        let more = ask(last).await?;
        if more.is_empty() {
            break;
        }
        events.extend(more);
    }
    events.retain(|event| event.id > known);
    Some(events)
}

impl Rustgram {
    /// The log, while it is shown in the place of its chat
    pub fn log_shown(&self) -> Option<&Log> {
        self.log.as_ref().filter(|log| {
            log.visit == self.glide.number && self.selected == Some(log.chat) && self.thread.is_none()
        })
    }

    pub fn ask_journal(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.close_boxes(window, cx);
        // Nothing is recorded under the log.
        if self.record_first(window, cx, move |this, window, cx| this.ask_journal(chat, window, cx)) {
            return;
        }
        self.cancel_recording(cx);
        self.open_whole(chat, window, cx);
        // Something that is being recorded is asked about first.
        if self.selected != Some(chat) || self.thread.is_some() {
            return;
        }
        if self.columns(window).1 < BESIDE {
            self.profile = None;
        }
        self.load_known(chat, cx);
        // The chat keeps nothing that the keys could reach under the log.
        self.save_draft(cx);
        self.chosen = Default::default();
        self.reset_finder(cx);
        let number = self.next_number();
        let find = cx.new(|cx| TextInput::new(t("lng_dlg_filter"), cx));
        cx.subscribe(&find, |this, find, event, cx| match event {
            InputEvent::Submitted => this.log_search(cx),
            InputEvent::Changed if find.read(cx).text().is_empty() => this.log_search(cx),
            InputEvent::Changed => {
                let wait = cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(TYPED).await;
                    let _ = this.update(cx, |this, cx| this.log_search(cx));
                });
                if let Some(log) = &mut this.log {
                    log._typed = Some(wait);
                }
            }
            _ => {}
        })
        .detach();
        let list = ListState::new(0, ListAlignment::Bottom, px(600.));
        list.set_scroll_handler({
            let view = cx.weak_entity();
            move |_, _, cx| {
                // The list is busy until the handler returns.
                let view = view.clone();
                cx.defer(move |cx| {
                    let _ = view.update(cx, |this, cx| this.log_scrolled(cx));
                });
            }
        });
        let news = cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(PAUSE).await;
                let on = this.update(cx, |this, cx| match this.log_shown().is_some() {
                    true => this.log_news(cx),
                    // This ends the task as well.
                    false => this.log = None,
                });
                if on.is_err() {
                    return;
                }
            }
        });
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        self.log = Some(Log {
            chat,
            visit: self.glide.number,
            focus,
            find,
            finding: false,
            query: String::new(),
            filter: Filter::default(),
            deeds: None,
            open: Vec::new(),
            rows: Rc::default(),
            list,
            end: false,
            busy: false,
            fresh: 0,
            last: 0,
            number,
            menu: None,
            _typed: None,
            _news: Some(news),
        });
        self.load_log(cx);
    }

    /// Begins anew, when something else is looked for.
    fn log_again(&mut self, cx: &mut Context<Self>) {
        let number = self.next_number();
        let Some(log) = &mut self.log else { return };
        (log.deeds, log.rows, log.menu) = (None, Rc::default(), None);
        (log.end, log.busy, log.fresh, log.number) = (false, false, 0, number);
        log.list.reset(0);
        self.load_log(cx);
    }

    fn log_search(&mut self, cx: &mut Context<Self>) {
        let Some(log) = &mut self.log else { return };
        log._typed = None;
        let query = log.find.read(cx).text().trim().to_string();
        if query != log.query {
            log.query = query;
            self.log_again(cx);
        }
    }

    fn log_scrolled(&mut self, cx: &mut Context<Self>) {
        let Some(log) = &mut self.log else { return };
        if log.away() <= 0. {
            log.fresh = 0;
        }
        if log.list.logical_scroll_top().item_ix < NEAR {
            self.load_log(cx);
        }
        cx.notify();
    }

    /// The next part of the actions, from the newest
    fn load_log(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(log) = self.log.as_mut().filter(|log| !log.busy && !log.end) else { return };
        let Some(client) = client else {
            log.end = true;
            let (chat, query) = (log.chat, log.query.to_lowercase());
            let Filter { kinds, admins } = log.filter.clone();
            let mut events = self.demo_events(chat);
            events.retain(|event| {
                kinds.takes(&event.action) && admins.as_ref().is_none_or(|ids| ids.contains(&id_of(&event.member_id)))
            });
            return self.put_deeds(&events, query, cx);
        };
        log.busy = true;
        let number = log.number;
        let from = log.deeds.iter().flatten().last().map_or(0, |deed| deed.id);
        let ask = log.ask(from, client);
        cx.spawn(async move |this, cx| {
            let found = ask.await;
            let _ = this.update(cx, |this, cx| {
                let Some(log) = this.log.as_mut().filter(|log| log.number == number) else { return };
                log.busy = false;
                let events = match found {
                    Ok(events) => events,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                        Vec::new()
                    }
                };
                if let Some(log) = &mut this.log {
                    // After an error it would be asked again with every step of the wheel.
                    log.end = events.is_empty();
                }
                this.put_deeds(&events, String::new(), cx);
                // Not even the window may be full yet.
                if this.log.as_ref().is_some_and(|log| log.rows.len() < PART as usize / 4) {
                    this.load_log(cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// What was done since the newest action that is known
    fn log_news(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(log) = self.log.as_mut().filter(|log| !log.busy) else { return };
        let (Some(client), Some(deeds)) = (client, &log.deeds) else { return };
        let known = deeds.first().map_or(0, |deed| deed.id);
        let number = log.number;
        cx.spawn(async move |this, cx| {
            let events = newer(known, async |from| {
                let log = |this: &Self| Some(this.log.as_ref().filter(|log| log.number == number)?.ask(from, client));
                let next = this.update(cx, |this, _| log(this)).ok()??;
                next.await.ok()
            });
            // After a failure the next look begins from the same place.
            let Some(events) = events.await else { return };
            let _ = this.update(cx, |this, cx| {
                let same = this.log.as_ref().is_some_and(|log| {
                    // An answer for older ones may have come meanwhile, but not for newer.
                    log.number == number && log.deeds.iter().flatten().next().map_or(0, |deed| deed.id) == known
                });
                if same && !events.is_empty() {
                    this.put_deeds(&events, String::new(), cx);
                }
            });
        })
        .detach();
    }

    /// Takes in what Telegram tells: newer than what is known, or older. A
    /// made-up log is searched here.
    fn put_deeds(&mut self, events: &[ChatEvent], query: String, cx: &mut Context<Self>) {
        let mut new: Vec<Deed> = events.iter().map(|event| self.deed(event, cx)).collect();
        if !query.is_empty() {
            new.retain(|deed| deed.shown.iter().any(|message| message.text.to_lowercase().contains(&query)));
        }
        let mut faces: Vec<i32> = new.iter().flat_map(|deed| &deed.shown).map(|message| message.sender_id).filter_map(|id| Some(self.people.get(&id)?.photo)).collect();
        faces.sort_unstable();
        faces.dedup();
        self.want_files(&faces, cx);
        let Some(log) = &mut self.log else { return };
        let away = log.away() > 0.;
        let count = new.len();
        let deeds = log.deeds.get_or_insert_default();
        let newer = match (new.first(), deeds.first()) {
            (Some(new), Some(old)) => new.id > old.id,
            _ => false,
        };
        if newer {
            deeds.splice(0..0, new);
            if away {
                log.fresh += count;
            }
        } else {
            deeds.extend(new);
        }
        self.log_rows(cx);
    }

    /// Puts the rows together anew. What did not change stays in its place.
    fn log_rows(&mut self, cx: &mut Context<Self>) {
        let name = |id: i64| self.name_seen(id);
        let Some(log) = &self.log else { return };
        let rows = rows_of(log.deeds.as_deref().unwrap_or_default(), &log.open, log.query.is_empty(), &name);
        if let Some(log) = &mut self.log {
            let (above, below) = stay(&log.rows, &rows);
            log.list.splice(above..log.rows.len() - below, rows.len() - above - below);
            log.rows = Rc::new(rows);
        }
        cx.notify();
    }

    /// A pack of deleted messages is folded or unfolded by a link in it.
    /// Other links go their usual way.
    pub fn log_link(&mut self, link: &Link, cx: &mut Context<Self>) -> bool {
        let Link::Hidden(link) = link else { return false };
        let Some(id) = link.strip_prefix(PACK).and_then(|id| id.parse().ok()) else { return false };
        if let Some(log) = &mut self.log {
            let deeds = log.deeds.as_deref().unwrap_or_default();
            let pack = deeds.iter().position(|deed| deed.id == id).map(|at| &deeds[at..at + rows::pack(&deeds[at..])]);
            let pack: Vec<i64> = pack.unwrap_or_default().iter().map(|deed| deed.id).collect();
            let open = log.open.len();
            log.open.retain(|open| !pack.contains(open));
            if log.open.len() == open {
                log.open.push(id);
            }
        }
        self.log_rows(cx);
        true
    }

    /// A message of the log, which is not among those of its chat
    pub fn log_message(&self, id: i64) -> Option<&Message> {
        let log = self.log.as_ref().filter(|_| id < 0)?;
        log.rows.iter().find_map(|row| match row {
            Row::Message { message, .. } if message.id == id => Some(message),
            _ => None,
        })
    }

    /// What an action looks like
    fn deed(&mut self, event: &ChatEvent, cx: &mut Context<Self>) -> Deed {
        let who = id_of(&event.member_id);
        let chat = self.log.as_ref().map_or(0, |log| log.chat);
        let open = self.known.get(&chat).is_none_or(|known| known.permissions.can_invite_users);
        let told = {
            let name = |id: i64| self.name_seen(id);
            let username = |id: i64| match self.people.get(&id) {
                Some(person) => person.username.trim_start_matches('@').to_string(),
                None => self.public_link(id),
            };
            told(&event.action, who, &Scene { channel: self.is_channel(chat), open, me: self.me, name: &name, username: &username })
        };
        let shown = told.into_iter().map(|told| self.deed_message(told, who, event.date as i64, cx)).collect();
        let gone = match &event.action {
            Action::ChatEventMessageDeleted(e) => Some((e.message.id, e.can_report_anti_spam_false_positive)),
            _ => None,
        };
        Deed { id: event.id, date: event.date as i64, who, gone, shown }
    }

    fn deed_message(&mut self, told: Told, who: i64, date: i64, cx: &mut Context<Self>) -> Message {
        let chat = self.log.as_ref().map_or(0, |log| log.chat);
        let mut fetched = |this: &mut Self, content: &MessageContent| {
            this.fetch_content_in((chat, ChatKind::Group), content, cx);
            content_media(content).map(|(media, _)| media)
        };
        let page = |before: Before, picture: Option<crate::telegram::model::Media>| Page {
            site: before.label.into(),
            text: before.words,
            large: picture.is_some(),
            picture,
            ..Page::default()
        };
        let said = |words: Written| Message {
            sender_id: who,
            sender: self.name_seen(who),
            text: words.text,
            entities: words.entities,
            ..Message::default()
        };
        let mut message = match told {
            Told::Line(words, photo) => {
                let message = Message { service: Some(0), ..said(words) };
                let content = photo.map(|photo| {
                    MessageContent::MessageChatChangePhoto(types::MessageChatChangePhoto { photo })
                });
                Message { media: content.and_then(|content| fetched(self, &content)), ..message }
            }
            Told::Said(words, before) => {
                let page = before.map(|before| page(before, None));
                Message { page, ..said(words) }
            }
            Told::Message(original, before) => {
                fetched(self, &original.content);
                let mut message = convert(&original, &self.chats, &self.people);
                // The answers, reactions and views were left where it was.
                (message.out, message.edited, message.pinned, message.sums) = (false, 0, false, false);
                (message.comments, message.repliers, message.replies, message.views) = (None, Vec::new(), 0, 0);
                (message.reactions, message.given) = (Vec::new(), Vec::new());
                (message.thread, message.album, message.effect) = (0, 0, 0);
                message.way = Default::default();
                // Its bot has nothing to answer to any more.
                for row in &mut message.buttons {
                    row.retain(|button| matches!(button.press, Press::Url(_) | Press::Copy(_) | Press::User(_)));
                }
                message.buttons.retain(|row| !row.is_empty());
                if let Some(poll) = &mut message.poll {
                    poll.closed = true;
                }
                if let Some(tasks) = &mut message.tasks {
                    (tasks.mine, tasks.shared, tasks.grows) = (false, false, false);
                }
                if message.service.is_some() {
                    message.service = Some(0);
                }
                if let Some(mut before) = before {
                    let media = before.media.take().and_then(|content| fetched(self, &content));
                    message.page = Some(page(before, media));
                }
                message
            }
        };
        self.want_message_emoji(&message, cx);
        message.date = date;
        if let Some(log) = &mut self.log {
            log.last -= 1;
            message.id = log.last;
        }
        message
    }
}

impl Log {
    /// How far below what is seen the newest action is
    fn away(&self) -> f32 {
        (self.list.max_offset_for_scrollbar().y + self.list.scroll_px_offset_for_scrollbar().y).as_f32()
    }

    fn filtered(&self) -> bool {
        self.filter != Filter::default()
    }

    fn ask(&self, from: i64, client: i32) -> impl Future<Output = Result<Vec<ChatEvent>, types::Error>> + use<> {
        let (chat, query) = (self.chat, self.query.clone());
        let Filter { kinds, admins } = self.filter.clone();
        let asked = (kinds != Default::default()).then(|| kinds.asked());
        async move {
            let ChatEvents::ChatEvents(found) =
                functions::get_chat_event_log(chat, query, from, PART, asked, admins.unwrap_or_default(), client).await?;
            Ok(found.events)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_new_meets_what_is_known() {
        // Telegram has these actions, tells of three at once, and may fail
        // before one of them.
        let told = |known: i64, fails: i64| {
            let event = |id| {
                let member_id = enums::MessageSender::User(Default::default());
                ChatEvent { id, date: 0, member_id, action: Action::ChatEventMemberJoined }
            };
            let mut waker = std::task::Context::from_waker(std::task::Waker::noop());
            let found = newer(known, async |from| {
                let next = (1..=8).rev().filter(|id| from == 0 || *id < from).take(3);
                (from == 0 || from != fails).then(|| next.map(event).collect())
            });
            match std::pin::pin!(found).poll(&mut waker) {
                std::task::Poll::Ready(found) => found.map(|events| events.iter().map(|event| event.id).collect::<Vec<_>>()),
                std::task::Poll::Pending => unreachable!(),
            }
        };
        assert_eq!(told(8, 0), Some(vec![]));
        assert_eq!(told(7, 0), Some(vec![8]));
        assert_eq!(told(2, 0), Some(vec![8, 7, 6, 5, 4, 3]));
        // Without the second part nothing is shown, so nothing is missing.
        assert_eq!(told(2, 6), None);
    }
}
