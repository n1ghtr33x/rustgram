//! Suggestions while writing: people after `@`, commands of a bot after `/`,
//! emoji after `:` and hashtags that were used before after `#`.

use crate::{
    kit::{anim, emoji},
    telegram::model::ChatKind,
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{AnyElement, Context, Focusable, FontWeight, ScrollHandle, Window, div, prelude::*, px};
use std::{cell::RefCell, ops::Range, time::Instant};
use tdlib_rs::{
    enums::{ChatMembers, ChatMembersFilter, EmojiKeywords, Hashtags, MessageSender},
    functions, types,
};

const ROW: f32 = 40.; // mentionHeight

#[derive(Default)]
pub struct Hints {
    /// The part of the text that a choice replaces
    part: Range<usize>,
    query: String,
    found: Vec<Hint>,
    pick: usize,
    scroll: ScrollHandle,
    /// Changes with every question to Telegram
    number: u64,
    /// What was offered a moment ago and still fades, and what was picked of it
    left: RefCell<anim::Ghost<(Vec<Hint>, usize)>>,
}

#[derive(Clone, PartialEq)]
enum Hint {
    Person(i64),
    Command { name: String, about: String },
    Emoji { symbol: String, word: String },
    Tag(String),
}

/// The word before the cursor, if it asks for suggestions: where it begins,
/// its sign and what follows the sign.
pub fn asked(text: &str, cursor: usize) -> Option<(usize, char, &str)> {
    let before = text.get(..cursor)?;
    let part_of_word = |ch: char| ch.is_alphanumeric() || ch == '_';
    let head = before.trim_end_matches(part_of_word);
    let sign = head.chars().next_back()?;
    let start = head.len() - sign.len_utf8();
    let word = &before[head.len()..];
    let right = match sign {
        // Not inside of an address
        '@' => !head[..start].chars().next_back().is_some_and(part_of_word),
        '/' => start == 0,
        // Neither a time nor a smile
        ':' => {
            word.chars().count() >= 2
                && word.starts_with(char::is_alphabetic)
                && !head[..start].chars().next_back().is_some_and(|ch| part_of_word(ch) || ch == ':')
        }
        '#' => !word.is_empty() && !head[..start].chars().next_back().is_some_and(part_of_word),
        _ => false,
    };
    (right && word.chars().count() <= 32).then_some((start, sign, word))
}

/// Whether a person is meant by the beginning of the name.
fn fits(name: &str, username: &str, query: &str) -> bool {
    let query = query.to_lowercase();
    username.to_lowercase().starts_with(&query)
        || name.to_lowercase().split_whitespace().any(|word| word.starts_with(&query))
}

impl Rustgram {
    /// Looks at what is being written.
    pub fn update_hints(&mut self, cx: &mut Context<Self>) {
        let field = self.composer.read(cx);
        let asked = field.cursor_alone().and_then(|cursor| {
            asked(field.text(), cursor)
                .map(|(start, sign, word)| (start..cursor, sign, word.to_string()))
        });
        let chat = self.selected.and_then(|id| self.chat(id));
        let (Some((part, sign, query)), Some(chat)) = (asked, chat) else {
            return self.close_hints();
        };
        let (id, kind) = (chat.id, chat.kind);
        if sign == '/' {
            let mut found = Vec::new();
            if self.editing.is_none() {
                let fitting = chat.commands.iter().filter(|(name, _)| name.starts_with(&query));
                found.extend(fitting.map(|(name, about)| Hint::Command {
                    name: name.clone(),
                    about: about.clone(),
                }));
            }
            return self.set_hints(part, query, found);
        }
        if sign == ':' || sign == '#' {
            return self.look_up(part, sign, query, cx);
        }
        if part.start == 0 {
            self.load_inline_bots(cx);
        }
        let bots: Vec<Hint> =
            self.inline_names(kind, part.start).into_iter().map(Hint::Person).collect();
        let bots = self.fitting(bots, &query);
        if kind != ChatKind::Group {
            return self.set_hints(part, query, bots);
        }
        let client = self.td.as_ref().map(|td| td.client);
        let Some(client) = client else {
            let mut ids: Vec<i64> = self
                .chat(id)
                .map(|chat| chat.messages.iter().filter(|m| !m.out).map(|m| m.sender_id).collect())
                .unwrap_or_default();
            ids.sort();
            ids.dedup();
            let found = ids.into_iter().map(Hint::Person).collect();
            let found = self.fitting(found, &query);
            return self.set_hints(part, query, found);
        };
        // Until the answer comes, only those stay who still fit.
        let kept = self.fitting(self.hints.found.clone(), &query);
        self.set_hints(part, query.clone(), kept);
        self.hints.number += 1;
        let number = self.hints.number;
        cx.spawn(async move |this, cx| {
            let filter = ChatMembersFilter::Mention(types::ChatMembersFilterMention {
                topic_id: None,
            });
            let found =
                functions::search_chat_members(id, query.clone(), 50, Some(filter), client).await;
            let _ = this.update(cx, |this, cx| {
                if this.hints.number != number || this.selected != Some(id) {
                    return;
                }
                let Ok(ChatMembers::ChatMembers(list)) = found else { return };
                let found = list
                    .members
                    .iter()
                    .filter_map(|member| match &member.member_id {
                        MessageSender::User(user) if user.user_id != this.me => {
                            Some(Hint::Person(user.user_id))
                        }
                        _ => None,
                    })
                    .filter(|hint| matches!(hint, Hint::Person(id) if this.people.contains_key(id)))
                    .filter(|hint| !bots.contains(hint));
                let found = bots.iter().cloned().chain(found).collect();
                let part = this.hints.part.clone();
                this.set_hints(part, query, found);
                cx.notify();
            });
        })
        .detach();
    }

    /// Asks for emoji by a word or for hashtags.
    fn look_up(&mut self, part: Range<usize>, sign: char, query: String, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let word = query.to_lowercase();
            let found = if sign == '#' {
                let tags = ["настолки", "новости", "rust"].into_iter();
                tags.filter(|tag| tag.starts_with(&word) && *tag != word)
                    .map(|tag| Hint::Tag(tag.into()))
                    .collect()
            } else {
                let words = crate::stickers::panel_find::WORDS.iter().filter(|(name, _)| name.starts_with(&word));
                words
                    .flat_map(|(name, all)| {
                        let hint = |symbol| Hint::Emoji { symbol, word: name.to_string() };
                        emoji::all(all).into_iter().map(hint)
                    })
                    .collect()
            };
            return self.set_hints(part, query, found);
        };
        // What was found for a shorter word does not fit any more.
        let same = self.hints.query == query && self.hints.part == part;
        let kept = if same { self.hints.found.clone() } else { Vec::new() };
        self.set_hints(part.clone(), query.clone(), kept);
        self.hints.number += 1;
        let number = self.hints.number;
        cx.spawn(async move |this, cx| {
            let found: Vec<Hint> = if sign == '#' {
                match functions::search_hashtags(query.clone(), 20, client).await {
                    Ok(Hashtags::Hashtags(found)) => {
                        let tags = found.hashtags.into_iter();
                        tags.map(|tag| tag.trim_start_matches('#').to_string())
                            .filter(|tag| *tag != query)
                            .map(Hint::Tag)
                            .collect()
                    }
                    Err(_) => return,
                }
            } else {
                let langs = vec!["ru".to_string(), "en".to_string()];
                let Ok(EmojiKeywords::EmojiKeywords(all)) =
                    functions::search_emojis(query.clone(), langs, client).await
                else {
                    return;
                };
                let mut found: Vec<Hint> = Vec::new();
                for types::EmojiKeyword { emoji: symbol, keyword: word } in all.emoji_keywords {
                    let known = |hint: &Hint| matches!(hint, Hint::Emoji { symbol: s, .. } if *s == symbol);
                    if found.len() < 30 && !found.iter().any(known) {
                        found.push(Hint::Emoji { symbol, word });
                    }
                }
                found
            };
            let _ = this.update(cx, |this, cx| {
                if this.hints.number == number {
                    this.set_hints(part, query, found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn fitting(&self, mut found: Vec<Hint>, query: &str) -> Vec<Hint> {
        found.retain(|hint| match hint {
            Hint::Person(id) => self
                .people
                .get(id)
                .is_some_and(|person| fits(&person.name, &person.username, query)),
            _ => false,
        });
        found
    }

    fn set_hints(&mut self, part: Range<usize>, query: String, found: Vec<Hint>) {
        let picked = self.hints.found.get(self.hints.pick).cloned();
        let same = self.hints.query == query;
        self.hints.pick = picked
            .filter(|_| same)
            .and_then(|picked| found.iter().position(|hint| *hint == picked))
            .unwrap_or(0);
        self.hints.scroll.scroll_to_item(self.hints.pick);
        (self.hints.part, self.hints.query, self.hints.found) = (part, query, found);
    }

    pub fn hints_closed(&self) -> bool {
        self.hints.found.is_empty()
    }

    pub fn close_hints(&mut self) {
        // An answer that is on its way is not wanted any more.
        let left = std::mem::take(&mut self.hints.left);
        self.hints = Hints { number: self.hints.number + 1, left, ..Hints::default() };
    }

    /// Returns whether there was something to close.
    pub fn take_hints(&mut self) -> bool {
        let open = !self.hints.found.is_empty();
        self.close_hints();
        open
    }

    /// Returns whether the key was meant for the suggestions.
    pub fn move_hint(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let count = self.hints.found.len() as isize;
        if count == 0 {
            return false;
        }
        self.hints.pick = (self.hints.pick as isize + step).rem_euclid(count) as usize;
        self.hints.scroll.scroll_to_item(self.hints.pick);
        cx.notify();
        true
    }

    /// Takes the chosen suggestion. With `write` a command is only written down.
    pub fn take_hint(&mut self, write: bool, cx: &mut Context<Self>) -> bool {
        let Some(hint) = self.hints.found.get(self.hints.pick).cloned() else { return false };
        // The cursor may have been moved since.
        let field = self.composer.read(cx);
        let there = field.cursor_alone().and_then(|cursor| {
            let (start, ..) = asked(field.text(), cursor)?;
            Some(start..cursor)
        });
        let part = self.hints.part.clone();
        self.close_hints();
        if there != Some(part.clone()) {
            cx.notify();
            return false;
        }
        let (text, user) = match hint {
            Hint::Command { name, .. } if !write => {
                self.composer.update(cx, |field, cx| field.take(cx));
                self.send_plain(format!("/{name}"), cx);
                cx.notify();
                return true;
            }
            Hint::Command { name, .. } => (format!("/{name}"), None),
            Hint::Emoji { symbol, .. } => (symbol, None),
            Hint::Tag(tag) => (format!("#{tag}"), None),
            Hint::Person(id) => {
                let Some(person) = self.people.get(&id) else { return false };
                if person.username.is_empty() {
                    let first = if person.first.is_empty() { &person.name } else { &person.first };
                    (first.clone(), Some(id))
                } else {
                    (format!("@{}", person.username), None)
                }
            }
        };
        self.composer.update(cx, |field, cx| field.complete(part, &text, user, cx));
        cx.notify();
        true
    }

    /// The list above the field.
    pub fn render_hints(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let hints = &self.hints;
        let current = (!hints.found.is_empty()).then(|| (hints.found.clone(), hints.pick));
        let last = hints.left.borrow_mut().step_for(current.as_ref(), Instant::now(), anim::FADE_WRAP_DURATION);
        let seen = last.as_ref().map(|(_, seen)| *seen);
        if seen.is_some() {
            window.request_animation_frame();
        }
        let (found, pick) = current.or(last.map(|(last, _)| last))?;
        let rows = found.iter().enumerate().map(|(at, hint)| {
            let (face, name, about) = match hint {
                Hint::Command { name, about } => (None, format!("/{name}"), about.clone()),
                Hint::Emoji { symbol, word } => (None, symbol.clone(), word.clone()),
                Hint::Tag(tag) => (None, format!("#{tag}"), String::new()),
                Hint::Person(id) => {
                    let person = self.people.get(id).cloned().unwrap_or_default();
                    let photo = self.files.get(&person.photo);
                    let face = avatar(*id, &person.name, photo, 33.); // mentionPhotoSize
                    let about = match person.username.as_str() {
                        "" => String::new(),
                        username => format!("@{username}"),
                    };
                    (Some(face), person.name, about)
                }
            };
            div()
                .id(("hint", at))
                .flex_none()
                .h(px(ROW))
                .px(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .cursor_pointer()
                .when(at == pick, |el| el.bg(c("windowBgOver")))
                .hover(|s| s.bg(c("windowBgOver")))
                .children(face.map(|face| face.flex_none()))
                .child(
                    div()
                        .flex_none()
                        .max_w(px(260.))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(emoji::text(&name)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(c("windowSubTextFg"))
                        .child(emoji::text(&about)),
                )
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.hints.pick = at;
                    this.take_hint(false, cx);
                    window.focus(&this.composer.focus_handle(cx), cx);
                }))
        });
        let list = div()
            .id("hints")
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .max_h(px(4.5 * ROW))
            .overflow_y_scroll()
            .track_scroll(&self.hints.scroll)
            .occlude()
            .flex()
            .flex_col()
            .bg(c("windowBg"))
            .text_color(c("windowFg"))
            .border_t_1()
            .border_color(c("shadowFg"))
            .children(rows)
            .child(crate::kit::scroll::bar(&self.hints.scroll))
            .children(seen.and_then(|_| anim::with_seen(seen, anim::shield)));
        // showAnimated and hideAnimated: emojiPanDuration
        let ms = anim::FADE_WRAP_DURATION;
        let shown = || anim::show_as("hints-in", ms, anim::linear, list, |el, t| el.opacity(t)).into_any_element();
        Some(anim::with_seen(seen, shown))
    }
}

#[cfg(test)]
mod tests {
    use super::{asked, fits};

    fn end(text: &str) -> Option<(usize, char, &str)> {
        asked(text, text.len())
    }

    #[test]
    fn only_a_word_with_a_sign_asks() {
        assert_eq!(end("@"), Some((0, '@', "")));
        assert_eq!(end("Привет, @ки"), Some(("Привет, ".len(), '@', "ки")));
        assert_eq!(end("(@anna"), Some((1, '@', "anna")));
        assert_eq!(end("mail@example"), None);
        assert_eq!(end("@anna "), None);
        assert_eq!(end("просто текст"), None);
        // The cursor may stand inside of the text.
        assert_eq!(asked("@anna, привет", 3), Some((0, '@', "an")));
    }

    #[test]
    fn emoji_are_asked_for_by_words_only() {
        assert_eq!(end("Ура :пра"), Some(("Ура ".len(), ':', "пра")));
        assert_eq!(end(":D"), None);
        assert_eq!(end("в 12:30"), None);
        assert_eq!(end("итог:да"), None);
        assert_eq!(end("std::vec"), None);
        assert_eq!(end("#rust"), Some((0, '#', "rust")));
        assert_eq!(end("#"), None);
        assert_eq!(end("C#sharp"), None);
    }

    #[test]
    fn commands_stand_at_the_beginning() {
        assert_eq!(end("/we"), Some((0, '/', "we")));
        assert_eq!(end("и/или"), None);
        assert_eq!(end(" /we"), None);
    }

    #[test]
    fn people_are_found_by_any_of_their_names() {
        assert!(fits("Лена Соколова", "", "сок"));
        assert!(fits("Кирилл", "kirill_r", "KIR"));
        assert!(!fits("Кирилл", "kirill_r", "илл"));
        assert!(fits("Тимур", "", ""));
    }
}
