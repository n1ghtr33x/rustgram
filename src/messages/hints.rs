//! Suggestions while writing: people after `@`, commands of bots after `/`,
//! emoji after `:`, hashtags that were used before after `#`, and stickers for
//! an emoji that stands alone.

use crate::{
    business::Area,
    kit::{anim, emoji, lang::{t, tn}},
    settings::window::Page,
    telegram::{model::{ChatKind, StickerItem, fit}, td::CHANNELS},
    kit::theme::c,
    stickers::options::{Offer, options},
    ui::{Rustgram, avatar},
};
use gpui::{
    Anchor, AnyElement, Context, Div, Focusable, FontWeight, ScrollHandle, Stateful, Window, anchored, deferred, div,
    img, point, prelude::*, px,
};
use std::{cell::RefCell, collections::HashMap, ops::Range, time::Instant};
use tdlib_rs::{
    enums::{
        BasicGroupFullInfo, ChatMembers, ChatMembersFilter, EmojiKeywords, Hashtags, MessageSender, StickerType,
        StickerSets, Stickers, SupergroupFullInfo,
    },
    functions, types,
};

const ROW: f32 = 40.; // mentionHeight
/// stickerPanSize and stickerPanPadding
const STICKER: f32 = 64.;
const PADDING: f32 = 11.;
/// What `Hints::pick` is while nothing is picked. Enter sends the emoji then.
const NONE: usize = usize::MAX;

/// Inner::moveSel for stickers: past an end nothing is picked.
fn moved(pick: usize, step: isize, count: usize, row: usize) -> usize {
    match (pick < count, step) {
        (true, _) => pick.checked_add_signed(step).filter(|next| *next < count).unwrap_or(NONE),
        (false, step) if step < -1 => (count - 1) / row * row,
        (false, -1) => count - 1,
        _ => 0,
    }
}

/// SuggestionsWidget::handleKeyEvent: the arrows go round through the emoji,
/// and a step before the first one picks none. Nothing for a key that is left
/// to the field.
fn turned(pick: usize, step: isize, count: usize) -> Option<usize> {
    match (pick < count, step > 0) {
        (false, false) => None,
        (false, true) => Some(0),
        (true, true) => Some((pick + 1) % count),
        (true, false) => Some(pick.checked_sub(1).unwrap_or(NONE)),
    }
}

#[derive(Default)]
pub struct Hints {
    /// The part of the text that a choice replaces
    part: Range<usize>,
    query: String,
    found: Vec<Hint>,
    pick: usize,
    scroll: ScrollHandle,
    /// Changes with whatever is offered: an older answer is not wanted then.
    number: u64,
    /// What was offered a moment ago and still fades, and what was picked of it
    left: RefCell<anim::Ghost<(Vec<Hint>, usize)>>,
    /// The commands of the bots of groups: whose, the name and what it does.
    /// ponytail: asked for once; a bot that comes later is seen after a new start.
    bots: HashMap<i64, Vec<(i64, String, String)>>,
}

#[derive(Clone)]
enum Hint {
    Person(i64),
    /// In a group it has a bot, whose name goes along.
    Command { bot: Option<i64>, name: String, about: String },
    /// One of the user's own to send, and how many messages it has. Without
    /// one it leads to the page where they are made.
    Reply(Option<(i32, String, i32)>),
    Emoji { symbol: String, word: String },
    Tag(String),
    Sticker(StickerItem),
}

impl PartialEq for Hint {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Person(a), Self::Person(b)) => a == b,
            (Self::Command { bot: a, name: b, .. }, Self::Command { bot: c, name: d, .. }) => (a, b) == (c, d),
            (Self::Reply(a), Self::Reply(b)) => a == b,
            (Self::Emoji { symbol: a, .. }, Self::Emoji { symbol: b, .. }) => a == b,
            (Self::Tag(a), Self::Tag(b)) => a == b,
            (Self::Sticker(a), Self::Sticker(b)) => a.file == b.file,
            _ => false,
        }
    }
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
        let asked = asked.filter(|(_, sign, _)| *sign != ':' || options().suggest);
        let chat = self.selected.and_then(|id| self.chat(id));
        let (Some((part, sign, query)), Some(chat)) = (asked, chat) else {
            return self.look_stickers(cx);
        };
        let (id, kind) = (chat.id, chat.kind);
        if sign == '/' && kind == ChatKind::Group && self.editing.is_none() {
            return self.look_commands(id, part, query, cx);
        }
        if sign == '/' {
            let mut found = Vec::new();
            if self.editing.is_none() {
                let fitting = chat.commands.iter().filter(|(name, _)| name.starts_with(&query));
                found.extend(fitting.map(|(name, about)| Hint::Command {
                    bot: None,
                    name: name.clone(),
                    about: about.clone(),
                }));
            }
            if found.is_empty() && self.editing.is_none() && self.has_replies(id) {
                self.business_want_replies(cx);
                let own = self.business.replies.fitting(&query);
                found.extend(own.into_iter().map(|reply| Hint::Reply(Some((reply.id, reply.name, reply.count)))));
                if !found.is_empty() {
                    found.insert(0, Hint::Reply(None));
                }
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

    /// Whether quick replies are for this chat: they are for people only, and
    /// not for those who take stars for a message.
    fn has_replies(&self, chat: i64) -> bool {
        let chat = self.chat(chat).filter(|chat| chat.kind == ChatKind::Private && chat.secret.is_none());
        let chat = chat.filter(|chat| self.stars.fee(chat.id) == Some(0));
        chat.is_some_and(|chat| chat.peer != self.me && self.people.get(&chat.peer).is_some_and(|person| !person.bot))
    }

    /// The quick replies have come, or have changed, while a name is written after `/`.
    pub fn hints_of_replies(&mut self, cx: &mut Context<Self>) {
        let field = self.composer.read(cx);
        let asked = field.cursor_alone().and_then(|cursor| asked(field.text(), cursor));
        if asked.is_some_and(|(_, sign, _)| sign == '/') {
            self.update_hints(cx);
        }
    }

    /// The commands of all the bots of a group.
    fn look_commands(&mut self, chat: i64, part: Range<usize>, query: String, cx: &mut Context<Self>) {
        if let Some(known) = self.hints.bots.get(&chat) {
            let word = query.to_lowercase();
            let fitting = known.iter().filter(|(_, name, _)| name.starts_with(&word));
            let found = fitting.map(|(bot, name, about)| Hint::Command {
                bot: Some(*bot),
                name: name.clone(),
                about: about.clone(),
            });
            let found = found.collect();
            return self.set_hints(part, query, found);
        }
        self.set_hints(part, query, Vec::new());
        self.want_group_commands(chat, cx);
    }

    /// Whether the bots of a group have told what they can do
    pub fn group_commands(&self, chat: i64) -> bool {
        self.hints.bots.get(&chat).is_some_and(|known| !known.is_empty())
    }

    /// Asks for the commands of the bots of a group.
    pub fn want_group_commands(&mut self, chat: i64, cx: &mut Context<Self>) {
        let group = self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Group);
        if !group || self.hints.bots.contains_key(&chat) {
            return;
        }
        let Some(client) = self.client() else {
            // Two of those who write there are bots.
            let mut bots: Vec<i64> =
                self.chat(chat).iter().flat_map(|chat| &chat.messages).filter(|m| !m.out).map(|m| m.sender_id).collect();
            bots.sort();
            bots.dedup();
            let known = std::iter::zip(bots, [("weather", "Погода сейчас"), ("dice", "Бросить кубик")]);
            let known = known.map(|(bot, (name, about))| (bot, name.into(), about.into())).collect();
            self.hints.bots.insert(chat, known);
            return self.update_hints(cx);
        };
        // The next letters do not ask again.
        self.hints.bots.insert(chat, Vec::new());
        cx.spawn(async move |this, cx| {
            let found = if chat < CHANNELS {
                let found = functions::get_supergroup_full_info(CHANNELS - chat, client).await;
                found.map(|SupergroupFullInfo::SupergroupFullInfo(info)| info.bot_commands)
            } else {
                let found = functions::get_basic_group_full_info(-chat, client).await;
                found.map(|BasicGroupFullInfo::BasicGroupFullInfo(info)| info.bot_commands)
            };
            let Ok(found) = found else {
                let _ = this.update(cx, |this, _| this.hints.bots.remove(&chat));
                return;
            };
            let _ = this.update(cx, |this, cx| this.put_group_commands(chat, found, cx));
        })
        .detach();
    }

    pub fn put_group_commands(&mut self, chat: i64, found: Vec<types::BotCommands>, cx: &mut Context<Self>) {
        let known = found.into_iter().flat_map(|types::BotCommands { bot_user_id, commands }| {
            commands.into_iter().map(move |known| (bot_user_id, known.command, known.description))
        });
        self.hints.bots.insert(chat, known.collect());
        if self.selected == Some(chat) {
            self.update_hints(cx);
            cx.notify();
        }
    }

    /// Stickers for an emoji that is all there is in the field:
    /// updateStickersByEmoji.
    fn look_stickers(&mut self, cx: &mut Context<Self>) {
        let text = self.composer.read(cx).text().to_string();
        let one = emoji::isolated(&text).is_some_and(|found| found.len() == 1);
        let offer = options().offer;
        let wanted = one && self.editing.is_none() && offer != Offer::Nobodys;
        let Some(chat) = self.selected.filter(|_| wanted) else {
            return self.close_hints();
        };
        if self.hints.query == text {
            return;
        }
        self.set_hints(0..text.len(), text.clone(), Vec::new());
        let number = self.hints.number;
        let Some(client) = self.client() else {
            let found = crate::telegram::model::demo_stickers().into_iter().map(Hint::Sticker).collect();
            return self.set_hints(0..text.len(), text, found);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_stickers(StickerType::Regular, text.clone(), 50, chat, client).await;
            let Ok(Stickers::Stickers(mut found)) = found else { return };
            if offer == Offer::Mine {
                let sets = functions::get_installed_sticker_sets(StickerType::Regular, client).await;
                let Ok(StickerSets::StickerSets(sets)) = sets else { return };
                found.stickers.retain(|sticker| sets.sets.iter().any(|set| set.id == sticker.set_id));
            }
            let found = crate::telegram::td::sticker_items(&found.stickers);
            let _ = this.update(cx, |this, cx| {
                if this.hints.number == number {
                    let files: Vec<i32> = found.iter().flat_map(|item| [item.thumbnail, item.file]).collect();
                    this.want_files(&files, cx);
                    this.set_hints(0..text.len(), text, found.into_iter().map(Hint::Sticker).collect());
                    cx.notify();
                }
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
                let langs = crate::stickers::panel_find::langs();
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
        self.hints.number += 1;
        let picked = self.hints.found.get(self.hints.pick).cloned();
        let same = self.hints.query == query;
        self.hints.pick = picked
            .filter(|_| same)
            .and_then(|picked| found.iter().position(|hint| *hint == picked))
            .unwrap_or(match found.first() {
                Some(Hint::Sticker(_)) => NONE,
                // Inner::clearSel: Enter is for what can be sent.
                Some(Hint::Reply(None)) => 1,
                _ => 0,
            });
        self.hints.scroll.scroll_to_item(self.hints.pick);
        (self.hints.part, self.hints.query, self.hints.found) = (part, query, found);
    }

    pub fn hints_closed(&self) -> bool {
        self.hints.found.is_empty()
    }

    pub fn close_hints(&mut self) {
        // An answer that is on its way is not wanted any more.
        let left = std::mem::take(&mut self.hints.left);
        let bots = std::mem::take(&mut self.hints.bots);
        self.hints = Hints { number: self.hints.number + 1, left, bots, ..Hints::default() };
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
        if self.hints_emoji() && step != 0 {
            return self.move_hint_emoji(step, cx);
        }
        if self.hints_stickers() {
            let row = self.hints_row();
            let step = step * row as isize;
            // `edit_last_message` only wants to know whether they are there.
            if step != 0 {
                self.hints.pick = moved(self.hints.pick, step, count as usize, row);
            }
            cx.notify();
            return true;
        }
        self.hints.pick = (self.hints.pick as isize + step).rem_euclid(count) as usize;
        self.hints.scroll.scroll_to_item(self.hints.pick);
        cx.notify();
        true
    }

    fn hints_stickers(&self) -> bool {
        matches!(self.hints.found.first(), Some(Hint::Sticker(_)))
    }

    fn hints_emoji(&self) -> bool {
        matches!(self.hints.found.first(), Some(Hint::Emoji { .. }))
    }

    fn move_hint_emoji(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let Some(pick) = turned(self.hints.pick, step, self.hints.found.len()) else { return false };
        self.hints.pick = pick;
        self.hints.scroll.scroll_to_item(pick);
        cx.notify();
        true
    }

    /// How many stickers stand in a row
    fn hints_row(&self) -> usize {
        let width = self.list.viewport_bounds().size.width.as_f32();
        (((width - 2. * PADDING) / STICKER) as usize).max(1)
    }

    /// The left and the right arrow, which only stickers and emoji want
    pub fn move_hint_beside(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        if self.hints_emoji() {
            return self.move_hint_emoji(step, cx);
        }
        if !self.hints_stickers() {
            return false;
        }
        self.hints.pick = moved(self.hints.pick, step, self.hints.found.len(), self.hints_row());
        cx.notify();
        true
    }

    /// Takes the chosen suggestion. With `write` a command is only written down.
    pub fn take_hint(&mut self, write: bool, cx: &mut Context<Self>) -> bool {
        self.take_hint_as(write, false, cx)
    }

    /// With `named` somebody is called by the name and not by the username.
    fn take_hint_as(&mut self, write: bool, named: bool, cx: &mut Context<Self>) -> bool {
        let Some(hint) = self.hints.found.get(self.hints.pick).cloned() else { return false };
        if let Hint::Sticker(sticker) = hint {
            self.close_hints();
            self.composer.update(cx, |field, cx| field.take(cx));
            self.send_sticker(&sticker, cx);
            return true;
        }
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
            Hint::Command { bot, name, .. } if !write => {
                // What follows the command stays: FieldAutocomplete::botCommandChosen.
                self.composer.update(cx, |field, cx| field.erase(part, cx));
                self.send_plain(self.command_of(bot, &name), cx);
                cx.notify();
                return true;
            }
            Hint::Command { bot, name, .. } => (self.command_of(bot, &name), None),
            Hint::Reply(Some((_, name, _))) if write => (format!("/{name}"), None),
            Hint::Reply(reply) => {
                self.take_reply_hint(reply, part, cx);
                cx.notify();
                return true;
            }
            Hint::Sticker(_) => return false,
            Hint::Emoji { symbol, .. } => (symbol, None),
            Hint::Tag(tag) => (format!("#{tag}"), None),
            Hint::Person(id) => {
                let Some(person) = self.people.get(&id) else { return false };
                if person.username.is_empty() || named {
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

    /// processShortcut: the messages go to the open chat at once. Only the name
    /// leaves the field, and the rest of what is written there stays.
    fn take_reply_hint(&mut self, reply: Option<(i32, String, i32)>, part: Range<usize>, cx: &mut Context<Self>) {
        let Some((id, ..)) = reply else {
            return self.star_with_window(cx, |this, window, cx| {
                this.open_settings(window, cx);
                this.turn_to(Page::Business(Area::Replies), window, cx)
            });
        };
        if !self.may_have_status() {
            return self.premium_needed("business", t("lng_business_about_quick_replies").into(), cx);
        }
        let Some(chat) = self.selected else { return };
        self.composer.update(cx, |field, cx| field.erase(part, cx));
        self.business_reply_to(chat, id, cx);
    }

    /// A command as it is sent: several bots may have the same one.
    fn command_of(&self, bot: Option<i64>, name: &str) -> String {
        let person = bot.and_then(|bot| self.people.get(&bot)).filter(|person| !person.username.is_empty());
        person.map_or_else(|| format!("/{name}"), |person| format!("/{name}@{}", person.username))
    }

    fn sticker_hint(&self, at: usize, picked: bool, item: &StickerItem, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let (w, h) = fit(item.width, item.height, STICKER - 8., STICKER - 8.);
        let whole = self.files.get(&item.file);
        let motions = self.motions.of(crate::media::power::STICKERS_PANEL);
        let frame = whole.filter(|_| item.animated).and_then(|path| motions.show(item.file, path, (w * scale, h * scale)));
        let picture = match frame {
            Some(frame) => Some(img(frame)),
            None => self.files.get(&item.thumbnail).or(whole.filter(|_| !item.animated)).map(|path| img(path.clone())),
        };
        div()
            .id(("hint", at))
            .size(px(STICKER))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.)) // emojiPanRadius
            .cursor_pointer()
            .when(picked, |el| el.bg(c("windowBgOver")))
            .hover(|s| s.bg(c("windowBgOver")))
            .children(picture.map(|picture| picture.w(px(w)).h(px(h))))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.hints.pick = at;
                this.take_hint(false, cx);
                window.focus(&this.composer.focus_handle(cx), cx);
            }))
    }

    /// The emoji beside one another over the word: SuggestionsWidget and
    /// SuggestionsController::updateGeometry.
    fn hints_strip(
        &self,
        found: &[Hint],
        pick: usize,
        seen: Option<f32>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // emojiSuggestionSize, emojiColorsPadding at both ends,
        // emojiSuggestionsScrolledWidth and kMaxNonScrolledEmoji
        const SIDE: f32 = 40.;
        const ENDS: f32 = 8.;
        const SCROLLED: f32 = 240.;
        const MOST: usize = 7;
        // Emoji::GetSizeLarge, and `padding` of defaultInnerDropdown
        const LARGE: f32 = 24.;
        const ABOVE: f32 = 10.;
        let spot = self.composer.read(cx).spot(self.hints.part.start)?;
        let cells = found.iter().enumerate().filter_map(|(at, hint)| {
            let Hint::Emoji { symbol, word } = hint else { return None };
            let picture = match emoji::isolated(symbol).as_deref() {
                Some([index]) => emoji::picture(*index, LARGE, scale).into_any_element(),
                _ => emoji::text(symbol),
            };
            let cell = div()
                .id(("hint", at))
                .flex_none()
                .size(px(SIDE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.)) // emojiPanRadius
                .cursor_pointer()
                .when(at == pick, |el| el.bg(c("windowBgOver")))
                .child(picture)
                .on_mouse_move(cx.listener(move |this, _, _, cx| {
                    if this.hints.pick != at && this.hints.found.len() > at {
                        this.hints.pick = at;
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.hints.pick = at;
                    this.take_hint(false, cx);
                    window.focus(&this.composer.focus_handle(cx), cx);
                }));
            Some(crate::kit::tooltip::tip(cell, word.clone()))
        });
        let wide = if found.len() > MOST { SCROLLED } else { found.len() as f32 * SIDE };
        let strip = div()
            .id("hints")
            .h(px(SIDE))
            .w(px(wide + 2. * ENDS))
            .px(px(ENDS))
            .flex()
            .overflow_x_scroll()
            .track_scroll(&self.hints.scroll)
            .children(cells);
        let plate = div()
            .occlude()
            .rounded(px(8.))
            .overflow_hidden()
            .bg(c("menuBg"))
            .shadow(crate::kit::shadow::menu())
            .child(strip)
            .children(seen.and_then(|_| anim::with_seen(seen, anim::shield)));
        let shown = || {
            anim::show_as("hints-in", anim::FADE_WRAP_DURATION, anim::linear, plate, |el, t| el.opacity(t))
                .into_any_element()
        };
        let plate = anim::with_seen(seen, shown);
        let at = spot - point(px(SIDE / 2.), px(ABOVE));
        Some(deferred(anchored().anchor(Anchor::BottomLeft).position(at).snap_to_window().child(plate)).into_any_element())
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
        if let Some(Hint::Emoji { .. }) = found.first() {
            return self.hints_strip(&found, pick, seen, window.scale_factor(), cx);
        }
        let mut rows = Vec::new();
        for (at, hint) in found.iter().enumerate() {
            let face_of = |id: i64| {
                let person = self.people.get(&id).cloned().unwrap_or_default();
                avatar(id, &person.name, self.files.get(&person.photo), 33.) // mentionPhotoSize
            };
            let (face, name, about) = match hint {
                Hint::Sticker(item) => {
                    rows.push(self.sticker_hint(at, at == pick, item, window.scale_factor(), cx));
                    continue;
                }
                Hint::Command { bot, name, about } => {
                    (bot.map(face_of), self.command_of(*bot, name), about.clone())
                }
                Hint::Reply(reply) => {
                    let (name, about) = match reply {
                        Some((_, name, count)) => (format!("/{name}"), tn("lng_forum_messages", *count as i64, &[])),
                        None => (t("lng_replies_edit_button").into(), String::new()),
                    };
                    (reply.is_some().then(|| face_of(self.me)), name, about)
                }
                // They have a strip of their own.
                Hint::Emoji { .. } => continue,
                Hint::Tag(tag) => (None, format!("#{tag}"), String::new()),
                Hint::Person(id) => {
                    let person = self.people.get(id).cloned().unwrap_or_default();
                    let about = match person.username.as_str() {
                        "" => String::new(),
                        username => format!("@{username}"),
                    };
                    (Some(face_of(*id)), person.name, about)
                }
            };
            let row = div()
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
                    this.take_hint_as(false, window.modifiers().control, cx);
                    window.focus(&this.composer.focus_handle(cx), cx);
                }));
            rows.push(row);
        }
        let grid = matches!(found.first(), Some(Hint::Sticker(_)));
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
            .map(|el| if grid { el.flex_wrap().p(px(PADDING)) } else { el.flex_col() })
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
    use super::{NONE, asked, fits, moved, turned};

    #[test]
    fn the_arrows_go_round_through_the_emoji() {
        assert_eq!([turned(0, 1, 3), turned(2, 1, 3), turned(NONE, 1, 3)], [Some(1), Some(0), Some(0)]);
        // Before the first one there is none, and then the arrow is the field's.
        assert_eq!([turned(1, -1, 3), turned(0, -1, 3), turned(NONE, -1, 3)], [Some(0), Some(NONE), None]);
    }

    #[test]
    fn the_arrows_go_through_the_stickers_in_rows() {
        // Seven of them, three in a row
        assert_eq!([moved(NONE, 1, 7, 3), moved(NONE, 3, 7, 3)], [0, 0]);
        assert_eq!([moved(NONE, -1, 7, 3), moved(NONE, -3, 7, 3)], [6, 6]);
        assert_eq!([moved(0, 3, 7, 3), moved(4, -3, 7, 3), moved(2, 1, 7, 3)], [3, 1, 3]);
        assert_eq!([moved(0, -1, 7, 3), moved(6, 1, 7, 3), moved(5, 3, 7, 3)], [NONE; 3]);
    }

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
