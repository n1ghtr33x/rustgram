//! Search inside the open chat: the field in place of the top bar, the list of
//! what was found and the words that are marked in the messages.

use crate::kit::lang::{say, t};
use crate::{
    chats::rows::veiled_text,
    kit::emoji,
    search::{Wanted, filters::Filters, in_chat, paged},
    kit::icons::icon,
    telegram::model::{self, Mark, Message},
    kit::theme::c,
    ui::{Row, Rustgram},
};
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, MouseButton, ScrollHandle, Window, div,
    point, prelude::*, px,
};
use std::{ops::Range, time::Duration};
use tdlib_rs::functions;

/// Found messages that are asked for at once
const PAGE: i32 = 50;
/// The search begins when the user stops typing for this long.
const PAUSE: Duration = Duration::from_millis(350);

pub struct Found {
    id: i64,
    author: String,
    text: String,
    custom: Vec<Mark>,
    date: i64,
}

#[derive(Default)]
pub struct Finder {
    pub open: bool,
    query: String,
    pub filters: Filters,
    /// Reactions on the notes in «Избранное», and the chosen one
    pub tags: Vec<crate::chats::tags::Tag>,
    pub tag: Option<model::ReactionKind>,
    /// Newest first
    found: Vec<Found>,
    /// How many there are, together with those not loaded yet
    total: i32,
    /// Where the next page begins; empty when there is none
    next: String,
    /// The one that is shown in the chat
    at: Option<usize>,
    listed: bool,
    loading: bool,
    failed: bool,
    scroll: ScrollHandle,
    /// Changes with every search, so that late answers are dropped
    number: u64,
}

/// Lowercase text and, for each of its bytes, where that letter was.
fn lower(text: &str) -> (String, Vec<usize>) {
    let (mut low, mut from) = (String::with_capacity(text.len()), Vec::with_capacity(text.len() + 1));
    for (at, ch) in text.char_indices() {
        for small in ch.to_lowercase() {
            // People rarely type the dots.
            let small = if small == 'ё' { 'е' } else { small };
            low.push(small);
            from.extend(std::iter::repeat_n(at, small.len_utf8()));
        }
    }
    from.push(text.len());
    (low, from)
}

/// The parts of a text that begin with a word of the query, in order.
pub fn marks(text: &str, query: &str) -> Vec<Range<usize>> {
    let (low, from) = lower(text);
    let query = lower(query).0;
    let mut found: Vec<Range<usize>> = Vec::new();
    for word in query.split_whitespace() {
        for (at, _) in low.match_indices(word) {
            let inside = low[..at].chars().next_back().is_some_and(char::is_alphanumeric);
            if !inside {
                found.push(from[at]..from[at + word.len()]);
            }
        }
    }
    found.sort_by_key(|range| range.start);
    found.dedup();
    found
}

/// Every place of a text that has the query as it is written.
pub fn parts(text: &str, query: &str) -> Vec<Range<usize>> {
    let ((low, from), query) = (lower(text), lower(query).0);
    low.match_indices(&query).map(|(at, _)| from[at]..from[at + query.len()]).collect()
}

/// Whether all words of the query are in the text.
pub fn matches(text: &str, query: &str) -> bool {
    query.split_whitespace().all(|word| !marks(text, word).is_empty())
}

impl Found {
    fn new(message: &Message) -> Self {
        Self {
            id: message.id,
            author: message.sender.clone(),
            text: message.covered(),
            custom: message.marks(),
            date: message.date,
        }
    }
}

impl Finder {
    /// What to mark in the messages.
    pub fn marked(&self) -> Option<String> {
        (self.open && !self.query.is_empty()).then(|| self.query.clone())
    }

    fn state(&self) -> String {
        match self.at {
            _ if self.query.is_empty() && !self.filters.active() && self.tag.is_none() => {
                String::new()
            }
            _ if self.failed => t("own_error").into(),
            _ if self.loading && self.found.is_empty() => t("own_searching").into(),
            _ if self.found.is_empty() => t("own_not_found").into(),
            Some(at) => say("own_of", &[("value", &(at + 1)), ("total", &self.total)]),
            None => say("own_found_2", &[("total", &self.total)]),
        }
    }
}

impl Rustgram {
    pub fn open_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_none() || self.journal_find(window, cx) {
            return;
        }
        self.finder.open = true;
        self.menu = None;
        self.load_tags(cx);
        window.focus(&self.find_input.focus_handle(cx), cx);
        cx.notify();
    }

    /// Forgets the search. The caller decides about the focus.
    pub fn reset_finder(&mut self, cx: &mut Context<Self>) {
        self.finder = Finder { number: self.finder.number + 1, ..Finder::default() };
        self.find_input.update(cx, |input, cx| input.set("", cx));
    }

    pub fn close_finder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.reset_finder(cx);
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Searches again after the text of the field has changed.
    pub fn find(&mut self, cx: &mut Context<Self>) {
        if self.finder.open && self.find_input.read(cx).text().trim() != self.finder.query {
            self.search_inside(cx);
        }
    }

    pub fn search_inside(&mut self, cx: &mut Context<Self>) {
        let query = self.find_input.read(cx).text().trim().to_string();
        let number = self.finder.number + 1;
        let filters = std::mem::take(&mut self.finder.filters);
        let tags = std::mem::take(&mut self.finder.tags);
        let tag = self.finder.tag.take();
        let loading = !query.is_empty() || filters.active() || tag.is_some();
        self.finder = Finder {
            open: true,
            query,
            filters,
            tags,
            tag,
            number,
            loading,
            listed: true,
            ..Finder::default()
        };
        cx.notify();
        if !loading {
            return;
        }
        if self.td.is_none() {
            self.find_demo();
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                if this.finder.number == number {
                    this.find_page(None, cx);
                }
            });
        })
        .detach();
    }

    fn find_demo(&mut self) {
        let shown = self.rows.iter().rev().filter_map(|row| match row {
            Row::Message { message, .. } => Some(message),
            Row::Day(_) | Row::Unread | Row::Ad(_) => None,
        });
        let (query, filters, now) = (&self.finder.query, &self.finder.filters, model::now());
        let tag = self.finder.tag.as_ref();
        let tagged = |m: &Message| tag.is_none_or(|tag| m.reactions.iter().any(|r| r.kind == *tag));
        let found: Vec<Found> = shown
            .filter(|m| matches(&m.preview(), query) && filters.fits(m, now) && tagged(m))
            .map(Found::new)
            .collect();
        self.finder.total = found.len() as i32;
        self.finder.found = found;
        self.finder.loading = false;
    }

    /// Asks for the next part and then shows the message at `then`.
    fn find_page(&mut self, then: Option<usize>, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let Some(chat) = self.selected else { return };
        self.finder.loading = true;
        let (number, query, from) =
            (self.finder.number, self.finder.query.clone(), self.finder.next.clone());
        let saved = self.thread.as_ref().filter(|thread| thread.saved).map(|thread| {
            tdlib_rs::enums::MessageTopic::SavedMessages(tdlib_rs::types::MessageTopicSavedMessages {
                saved_messages_topic_id: thread.root,
            })
        });
        let topic = saved.or_else(|| self.topic(chat));
        // PinnedWidget::searchInPinned
        let pinned = self.pins_open().then_some(tdlib_rs::enums::SearchMessagesFilter::Pinned);
        let (kind, sender) = (pinned.or_else(|| self.finder.filters.kind()), self.finder.filters.sender());
        let (tag, part) = (self.finder.tag.clone(), self.tag_part());
        let secret = self.chat(chat).is_some_and(|chat| chat.secret.is_some());
        cx.spawn(async move |this, cx| {
            let answer = match tag.map(crate::telegram::requests::reaction_type) {
                None => in_chat(Wanted { chat, secret, topic, query, sender, kind }, from, PAGE, client).await,
                tag => {
                    let from = from.parse().unwrap_or(0);
                    functions::search_saved_messages(part, tag, query, from, 0, PAGE, client).await.map(paged)
                }
            };
            let _ = this.update(cx, |this, cx| {
                if this.finder.number != number {
                    return;
                }
                this.finder.loading = false;
                match answer {
                    Ok(page) => {
                        let new: Vec<Found> = page
                            .messages
                            .iter()
                            .map(|m| Found::new(&crate::telegram::td::convert(m, &this.chats, &this.people)))
                            .collect();
                        let custom: Vec<Mark> =
                            new.iter().flat_map(|found| found.custom.clone()).collect();
                        this.want_marks(&custom, cx);
                        let finder = &mut this.finder;
                        finder.found.extend(new);
                        finder.next = page.next_offset;
                        finder.total = page.total_count.max(finder.found.len() as i32);
                        if let Some(at) = then.filter(|at| *at < finder.found.len()) {
                            this.show_found(at, cx);
                        }
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.finder.failed = this.finder.found.is_empty();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn show_found(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(id) = self.finder.found.get(at).map(|found| found.id) else { return };
        self.finder.at = Some(at);
        self.finder.listed = false;
        self.jump_to(id, cx);
        cx.notify();
    }

    /// Goes to the next older message, or to a newer one.
    pub fn step_found(&mut self, older: bool, cx: &mut Context<Self>) {
        let to = match (self.finder.at, older) {
            (None, _) => 0,
            (Some(at), true) => at + 1,
            (Some(0), false) => return,
            (Some(at), false) => at - 1,
        };
        if to < self.finder.found.len() {
            self.show_found(to, cx);
        } else if !self.finder.next.is_empty() && !self.finder.loading {
            self.find_page(Some(to), cx);
        }
    }

    /// A page up or down in what was found. Returns whether it is shown.
    pub fn found_page(&self, key: &str, cx: &mut Context<Self>) -> bool {
        let finder = &self.finder;
        if !finder.listed || finder.found.is_empty() {
            return false;
        }
        let (now, page) = (finder.scroll.offset().y, finder.scroll.bounds().size.height);
        let to = if key == "pageup" { now + page } else { now - page };
        finder.scroll.set_offset(point(px(0.), to.clamp(-finder.scroll.max_offset().y, px(0.))));
        cx.notify();
        true
    }

    /// Takes the place of the top bar while the user searches.
    pub fn finder_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let finder = &self.finder;
        if !finder.open {
            return None;
        }
        let button = |id: &'static str, name: &'static str, on: bool| {
            let color = c("menuIconFg");
            div()
                .id(id)
                .flex_none()
                .w(px(36.))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .when(on, |el| el.cursor_pointer())
                .child(icon(name, if on { color } else { color.opacity(0.35) }, scale))
        };
        let count = finder.found.len();
        let older = match finder.at {
            None => count > 0,
            Some(at) => at + 1 < count || !finder.next.is_empty(),
        };
        let newer = finder.at.is_some_and(|at| at > 0);
        Some(
            div()
                .size_full()
                .flex()
                .items_center()
                .pl(px(10.))
                .pr(px(4.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .h(px(35.))
                        .rounded(px(17.5))
                        .bg(c("filterInputInactiveBg"))
                        .px(px(17.))
                        .pt(px(8.))
                        .child(self.find_input.clone()),
                )
                .child(
                    div()
                        .id("found-count")
                        .flex_none()
                        .px(px(10.))
                        .text_color(c("windowSubTextFg"))
                        .child(finder.state())
                        .when(count > 0, |el| {
                            el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                                this.finder.listed = !this.finder.listed;
                                cx.notify();
                            }))
                        }),
                )
                .child(button("to-date", "menu_calendar", true).on_click(cx.listener(
                    |this, _, window, cx| this.ask_day(this.date_in_view(), window, cx),
                )))
                .child(
                    button("found-older", "history_up_arrow", older)
                        .on_click(cx.listener(|this, _, _, cx| this.step_found(true, cx))),
                )
                .child(
                    button("found-newer", "history_down_arrow", newer)
                        .on_click(cx.listener(|this, _, _, cx| this.step_found(false, cx))),
                )
                .child(
                    button("close-finder", "box_button_close", true)
                        .on_click(cx.listener(|this, _, window, cx| this.close_finder(window, cx))),
                ),
        )
    }

    /// What was found, over the messages.
    pub fn found_list(&self, cx: &mut Context<Self>) -> Option<Div> {
        let finder = &self.finder;
        if !finder.open || !finder.listed || finder.found.is_empty() {
            return None;
        }
        let rows = finder.found.iter().enumerate().map(|(at, found)| {
            div()
                .id(("found", at))
                .flex_none()
                .h(px(52.))
                .px(px(17.))
                .pt(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(emoji::text(&found.author)),
                        )
                        .child(
                            div()
                                .flex_none()
                                .text_color(c("windowSubTextFg"))
                                .child(model::list_date(found.date)),
                        ),
                )
                .child(
                    div()
                        .truncate()
                        .text_color(c("windowSubTextFg"))
                        .child({
                            let (text, custom) =
                                around_marked(&found.text, &found.custom, &finder.query);
                            veiled_text(&text, self.own_marks(&custom))
                        }),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.show_found(at, cx)))
                .into_any_element()
        });
        let rows: Vec<AnyElement> = rows.collect();
        let more = !finder.next.is_empty();
        let list = div()
            .id("found-list")
            .track_scroll(&finder.scroll)
            .occlude()
            .max_h(px(364.))
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .bg(c("windowBg"))
            .border_b_1()
            .border_color(c("shadowFg"))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(rows)
            .when(more, |el| {
                el.child(
                    div()
                        .id("found-more")
                        .flex_none()
                        .h(px(40.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .text_color(c("windowActiveTextFg"))
                        .child(if finder.loading { t("lng_community_chat_loading") } else { t("lng_view_button_full_article") })
                        .on_click(cx.listener(|this, _, _, cx| {
                            if !this.finder.loading {
                                this.find_page(None, cx);
                                cx.notify();
                            }
                        })),
                )
            });
        let bar = crate::kit::scroll::bar(&finder.scroll).solid();
        Some(div().absolute().top_0().left_0().right_0().child(list).child(bar))
    }
}

/// The text from a little before the found word, for one line.
pub fn around(text: &str, query: &str) -> String {
    let start = marks(text, query).first().map_or(0, |range| range.start);
    let skipped = text[..start].chars().count();
    if skipped <= 24 {
        return text.to_string();
    }
    // Do not begin in the middle of a word.
    let from = text[..start].char_indices().rev().nth(15).map_or(0, |(at, _)| at);
    let from = text[from..start].find(' ').map_or(start, |space| from + space + 1);
    format!("...{}", &text[from..])
}

/// The same together with the places of custom emoji.
pub fn around_marked(text: &str, custom: &[Mark], query: &str) -> (String, Vec<Mark>) {
    let cut = around(text, query);
    if cut == text {
        return (cut, custom.to_vec());
    }
    let skipped = text.len() + "...".len() - cut.len();
    let moved = |at: usize| at - skipped + "...".len();
    let kept = custom.iter().filter(|(range, _)| range.start >= skipped);
    let custom = kept.map(|(range, id)| (moved(range.start)..moved(range.end), *id)).collect();
    (cut, custom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts<'a>(text: &'a str, query: &str) -> Vec<&'a str> {
        marks(text, query).into_iter().map(|range| &text[range]).collect()
    }

    #[test]
    fn words_are_found_in_any_case() {
        assert_eq!(parts("Привет, ПРИВЕТИК и неприветливый", "привет"), ["Привет", "ПРИВЕТ"]);
        assert_eq!(parts("Ёлка и елка", "ёлка"), ["Ёлка", "елка"]);
        assert_eq!(parts("🦀 Rust 😀 rust", "RUST"), ["Rust", "rust"]);
        assert_eq!(parts("один два", "два один"), ["один", "два"]);
        assert!(parts("текст", "").is_empty());
        // Letters whose small form is longer
        assert_eq!(parts("İstanbul да", "да"), ["да"]);
    }

    #[test]
    fn all_words_are_needed() {
        assert!(matches("Опоздаю минут на двадцать", "на минут"));
        assert!(!matches("Опоздаю минут на двадцать", "минут тридцать"));
    }

    #[test]
    fn long_texts_begin_near_the_word() {
        assert_eq!(around("коротко о главном", "главном"), "коротко о главном");
        let text = "очень длинное начало сообщения и потом нужное слово дальше";
        let cut = around(text, "нужное");
        assert!(cut.starts_with("...") && cut.contains("нужное слово"), "{cut}");
        assert!(text.contains(&cut[3..]));
        let place = |word: &str| text.find(word).map(|at| at..at + word.len()).unwrap();
        let custom = [(place("длинное"), 1), (place("слово"), 2)];
        let (cut, custom) = around_marked(text, &custom, "нужное");
        let [(range, 2)] = &custom[..] else { panic!("one is left") };
        assert_eq!(&cut[range.clone()], "слово");
    }
}
