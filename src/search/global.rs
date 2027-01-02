//! Search from the field above the chat list: chats, public names and the
//! messages of all chats.

use crate::kit::lang::say;
use crate::{
    chats::rows::veiled_text,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf},
    search::filters::{Filters, Kind},
    search::finder::{around_marked, matches},
    search::{Wanted, in_chat},
    telegram::model::{self, ARCHIVE, ChatKind, Mark, Message},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, Stateful, canvas, div, prelude::*, px,
};
use std::{cell::Cell, rc::Rc, time::Duration};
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

/// defaultDialogRow, and how many of them are made beyond what is seen
const ROW: f32 = 62.;
const SPARE: usize = 5;
/// searchedBarHeight
const HEADER: f32 = 28.;

pub struct Hit {
    pub chat: i64,
    pub id: i64,
    author: Option<String>,
    text: String,
    custom: Vec<Mark>,
    pub date: i64,
    pub message: Message,
}

impl Hit {
    fn new(chat: i64, message: &Message) -> Self {
        let author = if message.out { t("lng_from_you") } else { message.sender.as_str() };
        Self {
            chat,
            id: message.id,
            author: Some(author.to_string()).filter(|author| !author.is_empty()),
            text: message.covered(),
            custom: message.marks(),
            date: message.date,
            message: message.clone(),
        }
    }
}

#[derive(Default)]
pub struct Global {
    pub query: String,
    pub filters: Filters,
    /// Posts of all public channels instead of the user's own chats
    pub posts: bool,
    /// Only channels: a tab without messages
    pub channels: bool,
    /// The same for the mini apps, and what is known about them
    pub apps: bool,
    pub mini: Option<super::apps::Apps>,
    /// The moving picture where nothing is found
    picture: super::picture::Once,
    pub menu: Option<super::found::Menu>,
    /// The only chat whose messages are looked for
    pub inside: Option<i64>,
    /// Channels that Telegram suggests, once it was asked
    pub advised: Option<Vec<i64>>,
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
    /// The hashtags that begin like the one in the field, used lately
    tags: Vec<String>,
    /// Changes with every search, so that late answers are dropped
    pub number: u64,
    /// Where the messages begin in the list, as it was drawn last
    top: Rc<Cell<f32>>,
}

impl Global {
    /// The messages that were found, the newest first
    pub fn hits(&self) -> &[Hit] {
        &self.messages
    }

    pub fn message(&self, chat: i64, id: i64) -> Option<&Message> {
        self.messages.iter().find(|hit| (hit.chat, hit.id) == (chat, id)).map(|hit| &hit.message)
    }

    /// The chats that were found by their names
    pub fn names(&self) -> impl Iterator<Item = i64> {
        self.known.iter().chain(&self.public).copied()
    }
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
        let Global { posts, channels, apps, inside, .. } = self.global;
        let (advised, mini) = (self.global.advised.take(), self.global.mini.take());
        let costly = posts && hashtag(&query).is_none();
        self.global = Global { query, number, posts, channels, apps, inside, advised, mini, ..Global::default() };
        // The media of all chats are there without a word.
        let kind = filters.kind;
        if self.global.query.is_empty() && (kind == Kind::Any && inside.is_none() || posts) {
            return;
        }
        if channels {
            return;
        }
        self.global.filters = filters;
        if !apps {
            self.find_tags(cx);
        }
        if costly {
            return self.load_post_limits(number, cx);
        }
        if self.td.is_none() {
            self.find_demo_messages();
            if !posts && inside.is_none() {
                self.ad_search(cx);
            }
            return;
        }
        // The names of chats are looked for only among all of them.
        let names = !posts && inside.is_none() && !self.global.query.is_empty();
        self.global.waiting = if names && !apps { 2 } else { 1 };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                if this.global.number == number {
                    let forum = inside.filter(|id| this.chat(*id).is_some_and(|chat| chat.forum));
                    if let Some(forum) = forum.filter(|_| !this.global.query.is_empty()) {
                        this.find_topics(forum, this.global.query.clone(), cx);
                    }
                    if names {
                        this.find_chats(cx);
                        if !apps {
                            this.ad_search(cx);
                        }
                    }
                    if !apps {
                        this.find_messages(cx);
                    }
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

    /// The next part of the messages, when the list is scrolled to its end:
    /// searchMore
    pub fn find_more(&mut self, cx: &mut Context<Self>) {
        let global = &self.global;
        if global.waiting == 0 && !global.failed && !global.next.is_empty() && !global.messages.is_empty() {
            self.global.waiting = 1;
            self.find_messages(cx);
            cx.notify();
        }
    }

    /// onHashtagFilterUpdate
    fn find_tags(&self, cx: &mut Context<Self>) {
        let Some(start) = self.global.query.strip_prefix('#').filter(|start| !start.contains(' ')) else { return };
        let (start, number, client) = (start.to_string(), self.global.number, self.client());
        cx.spawn(async move |this, cx| {
            let found = match client {
                Some(client) => functions::search_hashtags(start.clone(), 20, client).await.map(|found| {
                    let enums::Hashtags::Hashtags(found) = found;
                    found.hashtags
                }),
                None => Ok(["rust", "настолки", "погода"].map(String::from).to_vec()),
            };
            let Ok(found) = found else { return };
            let _ = this.update(cx, |this, cx| {
                if this.global.number == number {
                    this.global.tags = offered_tags(found, &start);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The hashtags above everything that is found
    fn tag_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let row = |(at, tag): (usize, &String)| {
            let (chosen, dropped) = (tag.clone(), tag.clone());
            div()
                .id(("search-tag", at))
                .flex_none()
                .h(px(40.)) // mentionHeight
                .px(px(10.))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .hover(|s| s.bg(c("dialogsBgOver")))
                .child(div().min_w_0().truncate().child(emoji::text(&format!("#{tag}"))))
                .child(
                    div()
                        .id("drop")
                        .flex_none()
                        .size(px(30.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("simple_close", c("dialogsMenuIconFg"), scale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.global.tags.retain(|tag| *tag != dropped);
                            cx.notify();
                            if let Some(client) = this.client() {
                                this.request(cx, functions::remove_recent_hashtag(dropped.clone(), client));
                            }
                        })),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.search.update(cx, |input, cx| input.set(&format!("#{chosen} "), cx));
                    this.find_everywhere(cx);
                }))
                .into_any_element()
        };
        self.global.tags.iter().enumerate().map(row).collect()
    }

    fn find_demo_messages(&mut self) {
        let (query, filters, now) = (&self.global.query, &self.global.filters, model::now());
        let (posts, inside) = (self.global.posts, self.global.inside);
        let chats = self
            .chats
            .iter()
            .filter(|chat| inside.is_none_or(|id| id == chat.id))
            .filter(|chat| !chat.lists.is_empty() && (!posts || chat.kind == ChatKind::Channel))
            .filter(|chat| filters.place.is_none_or(|kind| kind == chat.kind))
            .filter(|chat| !filters.unarchived || !chat.lists.contains_key(&ARCHIVE));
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
        let list = global.filters.unarchived.then_some(enums::ChatList::Main);
        let since = global.filters.since(model::now()) as i32;
        let (posts, inside) = (global.posts, global.inside);
        let secret = inside.and_then(|id| self.chat(id)).is_some_and(|chat| chat.secret.is_some());
        let tag = hashtag(&query).filter(|_| posts).map(String::from);
        cx.spawn(async move |this, cx| {
            let answer = match (inside, tag) {
                (Some(chat), _) => {
                    let wanted = Wanted { chat, secret, topic: None, query, sender: None, kind };
                    in_chat(wanted, next, PAGE, client).await.map(FoundMessages::FoundMessages)
                }
                (None, Some(tag)) => {
                    functions::search_public_messages_by_tag(tag, next, PAGE, client).await
                }
                (None, None) if posts => {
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
                (None, None) => {
                    functions::search_messages(
                        list, query, next, PAGE, kind, place, since, 0, client,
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
                        let media = hits.iter().filter_map(|hit| Some(hit.message.media.as_ref()?.thumb));
                        this.want_files(&media.collect::<Vec<_>>(), cx);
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
    pub fn global_rows(&self, shown: &[i64], width: f32, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let global = &self.global;
        if global.apps {
            return self.app_rows(cx);
        }
        let mut rows = self.tag_rows(scale, cx);
        if self.posts_wait() {
            return vec![self.posts_button(cx)];
        }
        rows.extend(self.found_topics(&global.query, scale, cx));
        let public = if global.channels && global.query.is_empty() {
            global.advised.as_ref().unwrap_or(&global.public)
        } else {
            &global.public
        };
        let public: Vec<_> = public
            .iter()
            .filter(|id| !shown.contains(id) && !global.filters.active())
            .filter_map(|id| self.chat(*id))
            .collect();
        // What was paid for stands above the rest.
        let paid = if global.channels || global.filters.active() { Vec::new() } else { self.ad_chats(shown) };
        if !public.is_empty() || !paid.is_empty() {
            let words = if global.channels { t("lng_channels_recommended") } else { t("lng_search_global_results") };
            rows.push(header(words.into()).into_any_element());
        }
        rows.extend(paid.into_iter().map(|ad| self.ad_row(ad, cx)));
        for chat in public {
            let id = chat.id;
            let status = if chat.kind == ChatKind::Private && chat.status.is_empty() {
                t("own_user").to_string()
            } else {
                chat.status.clone()
            };
            let row = found_row(("public", id as u64), None, &chat.title, None, emoji::text(&status));
            let photo = avatar(id, &chat.title, chat.photo.as_ref(), 46.);
            rows.push(
                row.on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.open_chat_menu(id, event.position, cx)
                }))
                    .child(photo.absolute().left(px(10.)).top(px(8.)))
                    // The middle button, as Ctrl: showInNewWindow
                    .on_aux_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if event.is_middle_click() {
                            this.room_ask_chat(id, window, cx);
                        }
                    }))
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                        if event.modifiers().control {
                            return this.room_ask_chat(id, window, cx);
                        }
                        this.add_recent(id, cx);
                        this.open(id, window, cx)
                    }))
                    .into_any_element(),
            );
        }
        if !global.messages.is_empty() {
            let label = if global.total > 0 {
                let words = "own_word_messages";
                say("own_found_3", &[("total", &global.total), ("value", &crate::kit::lang::word(global.total, words))])
            } else {
                t("lng_admin_log_filter_actions_messages_section").to_string()
            };
            rows.push(header(label).into_any_element());
        }
        // There may be hundreds of them: only those in sight are made.
        let grid = matches!(global.filters.kind, Kind::Photo | Kind::Video);
        if grid {
            rows.extend(self.found_grid(width, cx));
        }
        let count = if grid { 0 } else { global.messages.len() };
        let scroll = &self.chat_list.scroll;
        let view = Some(scroll.bounds().size.height.as_f32()).filter(|view| *view > 0.).unwrap_or(1200.);
        let first = ((-scroll.offset().y.as_f32() - global.top.get()) / ROW).floor().max(0.) as usize;
        let seen = first.saturating_sub(SPARE).min(count)..(first + (view / ROW) as usize + 2 + SPARE).min(count);
        let mut hits = Vec::with_capacity(seen.len());
        for (at, hit) in global.messages.iter().enumerate().take(seen.end).skip(seen.start) {
            // A chat is announced a little later than its messages are found.
            let Some(chat) = self.chat(hit.chat) else { continue };
            let author = hit.author.as_ref().filter(|author| **author != chat.title);
            let (text, custom) = around_marked(&hit.text, &hit.custom, &global.query);
            let text = veiled_text(&text, self.own_marks(&custom));
            let row = found_row(("hit", at as u64), Some(hit.date), &chat.title, author, text);
            let photo = avatar(chat.id, &chat.title, chat.photo.as_ref(), 46.);
            let (chat, id) = (hit.chat, hit.id);
            hits.push(
                row.on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    this.found_ask(chat, id, event.position, cx)
                }))
                    .absolute()
                    .top(px(at as f32 * ROW))
                    .child(photo.absolute().left(px(10.)).top(px(8.)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.show_message(chat, id, window, cx)
                    })),
            );
        }
        if count > 0 {
            let (scroll, top) = (scroll.clone(), global.top.clone());
            let measure = canvas(
                move |bounds, _, _| {
                    top.set((bounds.top() - scroll.bounds().top() - scroll.offset().y).as_f32());
                },
                |_, _, _, _| {},
            );
            let block = div().relative().flex_none().w_full().h(px(count as f32 * ROW));
            rows.push(block.child(measure.absolute().size_full()).children(hits).into_any_element());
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
                    .child(if loading { t("lng_community_chat_loading") } else { t("lng_view_button_full_article") })
                    // After an error the next part is only asked for here.
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.global.failed = false;
                        this.find_more(cx);
                    }))
                    .into_any_element(),
            );
        }
        rows
    }

    /// What to say when there is nothing to show: MakeSearchEmpty.
    pub fn search_empty(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let global = &self.global;
        let look = |words: String| {
            let name = if global.waiting > 0 { "search" } else { "noresults" };
            // recentPeersEmptySize and recentPeersEmptySkip
            let picture = self.own_picture(&global.picture, name, 100., scale);
            let picture = picture.unwrap_or_else(|| {
                div().size(px(48.)).child(icon("menu_search", c("windowSubTextFg"), scale * 2.).size(px(48.)))
            });
            div()
                .p(px(20.))
                .flex()
                .flex_col()
                .items_center()
                .text_center()
                .text_color(c("windowSubTextFg"))
                .child(picture.mb(px(10.)))
                .child(words)
        };
        if global.waiting > 0 {
            return look(t(if hashtag(&global.query).is_some() { "lng_search_tab_by_hashtag" } else { "lng_dlg_search_for_messages" }).into());
        } else if global.failed {
            return look(if global.posts {
                t("own_no_posts_were_found").into()
            } else {
                t("own_could_not_search").into()
            });
        }
        if global.channels && global.query.is_empty() {
            return look(t("lng_channels_none_about").into());
        }
        // kQueryPreviewLimit
        let query: String = global.query.chars().take(32).collect();
        let words = tf("lng_search_tab_no_results_text", &[("query", &query)]);
        let narrowed = global.filters.active() && !global.posts;
        look(String::new())
            .child(div().font_weight(FontWeight::SEMIBOLD).text_color(c("windowFg")).child(t("lng_search_tab_no_results")))
            .child(emoji::text(&words))
            .when(hashtag(&global.query).is_some() && !narrowed, |el| el.child(t("lng_search_tab_no_results_retry")))
            .when(narrowed, |el| {
                el.child(
                    div()
                        .id("search-all")
                        .mt(px(16.))
                        .cursor_pointer()
                        .text_color(c("windowActiveTextFg"))
                        .hover(|s| s.underline())
                        .child(t("lng_search_tab_try_in_all"))
                        .on_click(cx.listener(|this, _, _, cx| this.use_filters(false, Filters::default(), cx))),
                )
            })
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
        if self.search.read(cx).text().is_empty() && self.search_tab_reset(cx) {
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

/// The first hashtags that go on from `start`, without their sign
fn offered_tags(found: Vec<String>, start: &str) -> Vec<String> {
    let start = start.to_lowercase();
    let tags = found.into_iter().map(|tag| tag.trim_start_matches('#').to_string());
    let longer = |tag: &String| tag.to_lowercase().strip_prefix(&start).is_some_and(|rest| !rest.is_empty());
    // kHashtagResultsLimit
    tags.filter(longer).take(5).collect()
}

pub fn header(text: String) -> Div {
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
pub fn found_row(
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
        .h(px(ROW))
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
    fn a_hashtag_is_completed() {
        let found = || ["#rust", "Rustacean", "ruby"].map(String::from).to_vec();
        assert_eq!(offered_tags(found(), "rust"), ["Rustacean"]);
        assert_eq!(offered_tags(found(), "").len(), 3);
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
