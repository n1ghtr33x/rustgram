//! Search from the field above the chat list: chats, public names and the
//! messages of all chats.

use crate::{
    kit::emoji,
    search::filters::Filters,
    search::finder::{around_marked, matches},
    telegram::model::{self, ChatKind, Mark, Message, plural},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{AnyElement, Context, Div, FontWeight, Stateful, div, prelude::*, px};
use std::time::Duration;
use tdlib_rs::{
    enums::{self, Chats, FoundMessages, Users},
    functions, types,
};

/// Messages that are asked for at once
const PAGE: i32 = 40;
/// The search begins when the user stops typing for this long.
pub const PAUSE: Duration = Duration::from_millis(350);
/// The hashtag that is looked for. Posts are searched by those as often as one likes.
pub fn hashtag(query: &str) -> Option<&str> {
    let word = query.split_whitespace().next()?;
    (word.starts_with(['#', '$']) && word.chars().count() > 1).then_some(word)
}

/// searchedBarHeight
const HEADER: f32 = 28.;

struct Hit {
    chat: i64,
    id: i64,
    author: Option<String>,
    text: String,
    custom: Vec<Mark>,
    date: i64,
}

impl Hit {
    fn new(chat: i64, message: &Message) -> Self {
        let author = if message.out { "Вы" } else { message.sender.as_str() };
        Self {
            chat,
            id: message.id,
            author: Some(author.to_string()).filter(|author| !author.is_empty()),
            text: message.covered(),
            custom: message.marks(),
            date: message.date,
        }
    }
}

#[derive(Default)]
pub struct Global {
    pub query: String,
    pub filters: Filters,
    /// Posts of all public channels instead of the user's own chats
    pub posts: bool,
    /// How often posts can still be searched by any words
    pub limits: Option<types::PublicPostSearchLimits>,
    /// Whether that search has been started
    asked: bool,
    /// Chats and contacts of the user that Telegram has found
    known: Vec<i64>,
    /// Public chats that the user is not in
    public: Vec<i64>,
    /// Newest first
    messages: Vec<Hit>,
    /// Zero when it is not known
    total: i32,
    /// Where the next page begins; empty when there is none
    next: String,
    /// How many answers are still on their way
    waiting: usize,
    failed: bool,
    /// Changes with every search, so that late answers are dropped
    pub number: u64,
}

impl Rustgram {
    fn global_query(&self, cx: &Context<Self>) -> String {
        self.search.read(cx).text().trim().to_string()
    }

    /// Searches again after the text of the field has changed.
    pub fn find_everywhere(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        if self.global_query(cx) != self.global.query {
            self.search_everywhere(cx);
        }
    }

    pub fn search_everywhere(&mut self, cx: &mut Context<Self>) {
        let query = self.global_query(cx);
        let number = self.global.number + 1;
        let filters = std::mem::take(&mut self.global.filters);
        let posts = self.global.posts;
        let costly = posts && hashtag(&query).is_none();
        self.global = Global { query, number, posts, ..Global::default() };
        if self.global.query.is_empty() {
            return;
        }
        self.global.filters = filters;
        if costly {
            return self.load_post_limits(number, cx);
        }
        if self.td.is_none() {
            self.find_demo_messages();
            return;
        }
        self.global.waiting = if posts { 1 } else { 2 };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                if this.global.number == number {
                    if !posts {
                        this.find_chats(cx);
                    }
                    this.find_messages(cx);
                }
            });
        })
        .detach();
    }

    /// Whether the search waits for a click, as there are only a few a day.
    fn posts_wait(&self) -> bool {
        let global = &self.global;
        global.posts && !global.asked && hashtag(&global.query).is_none()
    }

    pub fn find_posts(&mut self, cx: &mut Context<Self>) {
        self.global.asked = true;
        cx.notify();
        if self.td.is_none() {
            return self.find_demo_messages();
        }
        self.global.waiting = 1;
        self.find_messages(cx);
    }

    fn find_demo_messages(&mut self) {
        let (query, filters, now) = (&self.global.query, &self.global.filters, model::now());
        let posts = self.global.posts;
        let chats = self
            .chats
            .iter()
            .filter(|chat| !chat.lists.is_empty() && (!posts || chat.kind == ChatKind::Channel))
            .filter(|chat| filters.place.is_none_or(|kind| kind == chat.kind));
        let mut found: Vec<Hit> = chats
            .flat_map(|chat| chat.messages.iter().map(move |message| (chat.id, message)))
            .filter(|(_, message)| matches(&message.preview(), query) && filters.fits(message, now))
            .map(|(chat, message)| Hit::new(chat, message))
            .collect();
        found.sort_by_key(|hit| std::cmp::Reverse(hit.date));
        self.global.total = found.len() as i32;
        self.global.messages = found;
    }

    fn find_chats(&self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let number = self.global.number;
        let query = self.global.query.trim_start_matches('@').to_string();
        cx.spawn(async move |this, cx| {
            let ids = |found: Result<Chats, _>| match found {
                Ok(Chats::Chats(found)) => found.chat_ids,
                Err(_) => Vec::new(),
            };
            let mut known = ids(functions::search_chats_on_server(query.clone(), 30, client).await);
            if let Ok(Users::Users(users)) =
                functions::search_contacts(query.clone(), 20, client).await
            {
                for user in users.user_ids {
                    // This only tells about the chat, nobody else notices.
                    if let Ok(enums::Chat::Chat(chat)) =
                        functions::create_private_chat(user, false, client).await
                        && !known.contains(&chat.id)
                    {
                        known.push(chat.id);
                    }
                }
            }
            let public = ids(functions::search_public_chats(query, client).await);
            let _ = this.update(cx, |this, cx| {
                if this.global.number == number {
                    this.global.known = known;
                    this.global.public = public;
                    this.global.waiting = this.global.waiting.saturating_sub(1);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Asks for the next part of the messages.
    fn find_messages(&self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let global = &self.global;
        let (number, query, next) = (global.number, global.query.clone(), global.next.clone());
        let (kind, place) = (global.filters.kind(), global.filters.place());
        let since = global.filters.since(model::now()) as i32;
        let posts = global.posts;
        let tag = hashtag(&query).filter(|_| posts).map(String::from);
        cx.spawn(async move |this, cx| {
            let answer = match tag {
                Some(tag) => {
                    functions::search_public_messages_by_tag(tag, next, PAGE, client).await
                }
                None if posts => {
                    // Never for stars
                    functions::search_public_posts(query, next, PAGE, 0, client).await.and_then(
                        |found| {
                            let enums::FoundPublicPosts::FoundPublicPosts(found) = found;
                            if found.are_limits_exceeded {
                                let message = "no free searches left".into();
                                return Err(types::Error { code: 429, message });
                            }
                            Ok(FoundMessages::FoundMessages(types::FoundMessages {
                                total_count: 0,
                                messages: found.messages,
                                next_offset: found.next_offset,
                            }))
                        },
                    )
                }
                None => {
                    functions::search_messages(
                        None, query, next, PAGE, kind, place, since, 0, client,
                    )
                    .await
                }
            };
            let _ = this.update(cx, |this, cx| {
                if this.global.number != number {
                    return;
                }
                this.global.waiting = this.global.waiting.saturating_sub(1);
                match answer {
                    Ok(FoundMessages::FoundMessages(page)) => {
                        let hits: Vec<Hit> = page
                            .messages
                            .iter()
                            .map(|m| {
                                let message = crate::telegram::td::convert(m, &this.chats, &this.people);
                                Hit::new(m.chat_id, &message)
                            })
                            .collect();
                        let custom: Vec<Mark> =
                            hits.iter().flat_map(|hit| hit.custom.clone()).collect();
                        this.want_marks(&custom, cx);
                        this.global.messages.extend(hits);
                        this.global.next = page.next_offset;
                        this.global.total = page.total_count.max(0);
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.global.failed = true;
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Chats of the user that Telegram found and that are not in `shown`.
    pub fn more_known(&self, shown: &[i64]) -> Vec<i64> {
        let new = |id: &i64| !shown.contains(id) && self.chat(*id).is_some();
        self.global.known.iter().copied().filter(new).collect()
    }

    /// Everything below the chats of the user. `shown` are those chats.
    pub fn global_rows(&self, shown: &[i64], cx: &mut Context<Self>) -> Vec<AnyElement> {
        let global = &self.global;
        let mut rows: Vec<AnyElement> = Vec::new();
        if self.posts_wait() {
            return vec![self.posts_button(cx)];
        }
        let public: Vec<_> = global
            .public
            .iter()
            .filter(|id| !shown.contains(id) && !global.filters.active())
            .filter_map(|id| self.chat(*id))
            .collect();
        if !public.is_empty() {
            rows.push(header("Глобальный поиск".into()).into_any_element());
        }
        for chat in public {
            let id = chat.id;
            let status = if chat.kind == ChatKind::Private && chat.status.is_empty() {
                "пользователь".to_string()
            } else {
                chat.status.clone()
            };
            let row = found_row(("public", id as u64), None, &chat.title, None, emoji::text(&status));
            let photo = avatar(id, &chat.title, chat.photo.as_ref(), 46.);
            rows.push(
                row.child(photo.absolute().left(px(10.)).top(px(8.)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.add_recent(id, cx);
                        this.open(id, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        if !global.messages.is_empty() {
            let label = if global.total > 0 {
                let words = ["сообщение", "сообщения", "сообщений"];
                format!("Найдено: {} {}", global.total, plural(global.total, words))
            } else {
                "Сообщения".to_string()
            };
            rows.push(header(label).into_any_element());
        }
        for (at, hit) in global.messages.iter().enumerate() {
            // A chat is announced a little later than its messages are found.
            let Some(chat) = self.chat(hit.chat) else { continue };
            let author = hit.author.as_ref().filter(|author| **author != chat.title);
            let (text, custom) = around_marked(&hit.text, &hit.custom, &global.query);
            let text = emoji::text_with(&text, self.own_marks(&custom));
            let row = found_row(("hit", at as u64), Some(hit.date), &chat.title, author, text);
            let photo = avatar(chat.id, &chat.title, chat.photo.as_ref(), 46.);
            let (chat, id) = (hit.chat, hit.id);
            rows.push(
                row.child(photo.absolute().left(px(10.)).top(px(8.)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_message(chat, id, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        if !global.next.is_empty() && !global.messages.is_empty() {
            let loading = global.waiting > 0;
            rows.push(
                div()
                    .id("more-messages")
                    .flex_none()
                    .h(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(c("windowActiveTextFg"))
                    .child(if loading { "Загрузка..." } else { "Показать ещё" })
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.global.waiting == 0 {
                            this.global.waiting = 1;
                            this.find_messages(cx);
                            cx.notify();
                        }
                    }))
                    .into_any_element(),
            );
        }
        rows
    }

    /// What to say when there is nothing to show.
    pub fn global_state(&self) -> &'static str {
        match &self.global {
            global if global.waiting > 0 => "Поиск...",
            global if global.failed && global.posts => {
                "Посты не нашлись. Возможно, нужен Telegram Premium"
            }
            global if global.failed => "Не удалось выполнить поиск",
            _ => "Ничего не найдено",
        }
    }

    /// Whether there was anything to clear.
    pub fn clear_search(&mut self, cx: &mut Context<Self>) -> bool {
        if self.carry_forget() {
            cx.notify();
            return true;
        }
        // cancelSelection: Esc gives up the chosen chats before anything else.
        if self.choice_clear(cx) {
            return true;
        }
        let some = !self.search.read(cx).text().is_empty();
        if some {
            self.search.update(cx, |input, cx| input.set("", cx));
            self.find_everywhere(cx);
        }
        some
    }
}

fn header(text: String) -> Div {
    div()
        .flex_none()
        .h(px(HEADER))
        .px(px(10.))
        .pt(px(5.))
        .truncate()
        .bg(c("searchedBarBg"))
        .text_color(c("searchedBarFg"))
        .child(text)
}

/// Looks like a chat; the photo is added by the caller.
fn found_row(
    id: (&'static str, u64),
    date: Option<i64>,
    title: &str,
    author: Option<&String>,
    text: AnyElement,
) -> Stateful<Div> {
    let line = |top: f32| {
        div().absolute().left(px(68.)).right(px(10.)).top(px(top)).h(px(19.)).flex()
    };
    div()
        .id(id)
        .relative()
        .flex_none()
        .w_full()
        .h(px(62.))
        .cursor_pointer()
        .hover(|s| s.bg(c("dialogsBgOver")))
        .child(
            line(10.)
                .gap(px(5.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("dialogsNameFg"))
                        .child(emoji::text(title)),
                )
                .children(date.map(|date| {
                    div()
                        .flex_none()
                        .text_color(c("dialogsDateFg"))
                        .child(model::list_date(date))
                })),
        )
        .child(
            line(34.)
                .children(author.map(|author| {
                    let first = author.split_whitespace().next().unwrap_or(author);
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .mr(px(3.))
                        .text_color(c("dialogsTextFgService"))
                        .child(emoji::text(&format!("{first}:")))
                }))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c("dialogsTextFg"))
                        .child(text),
                ),
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_whole_hashtag_finds_posts() {
        assert_eq!(hashtag("#rust и ещё"), Some("#rust"));
        assert_eq!(hashtag("$TON"), Some("$TON"));
        assert!(hashtag("#").is_none() && hashtag("rust #a").is_none() && hashtag("").is_none());
    }

    #[test]
    fn authors_are_named() {
        let message = Message { id: 4, sender: "Лена".into(), text: "а\nб".into(), ..Message::default() };
        let hit = Hit::new(7, &message);
        assert_eq!((hit.chat, hit.id, hit.author.as_deref()), (7, 4, Some("Лена")));
        assert!(!hit.text.contains('\n'));
        let own = Hit::new(7, &Message { out: true, ..message.clone() });
        assert_eq!(own.author.as_deref(), Some("Вы"));
        assert_eq!(Hit::new(7, &Message { sender: String::new(), ..message }).author, None);
    }
}
