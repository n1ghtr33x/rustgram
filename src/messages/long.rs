//! A text that is longer than a message may be goes as several messages, cut
//! where the reader minds it least: CutPart of lib_ui and ApiWrap::sendMessage.

use crate::{
    messages::{
        quotes::Replied,
        rich::{Entity, Kind},
    },
    telegram::{
        requests::thread_of,
        written::{Written, markdown},
    },
    ui::Rustgram,
};
use gpui::Context;
use std::ops::Range;
use tdlib_rs::{
    enums::{InputMessageContent, MessageTopic},
    functions, types,
};
use unicode_segmentation::UnicodeSegmentation;

pub fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The parts of a text that become messages of no more than `limit` units,
/// without the spaces around them
fn ranges(text: &Written, limit: usize) -> Vec<Range<usize>> {
    let (mut found, mut from) = (Vec::new(), 0);
    while from < text.text.len() {
        let end = cut(text, from, limit);
        let part = &text.text[from..end];
        let words = part.trim();
        if !words.is_empty() {
            let start = from + part.len() - part.trim_start().len();
            found.push(start..start + words.len());
        }
        from = end;
    }
    found
}

/// How much of a text its first units take, whole signs only
fn within(text: &str, limit: usize) -> usize {
    let mut count = 0;
    let fits = |sign: &char| {
        count += sign.len_utf16();
        count <= limit
    };
    text.chars().take_while(fits).map(char::len_utf8).sum::<usize>().max(1)
}

/// Where the message that begins at `from` ends: the last of the best places
/// in the second half of what it could hold
fn cut(text: &Written, from: usize, limit: usize) -> usize {
    let (mut count, mut best, mut before) = (0, (0, from), ' ');
    for (at, letter) in text.text[from..].grapheme_indices(true) {
        let at = from + at;
        if count > limit / 2 {
            best = best.max((level(text, at, before), at));
        }
        count += units(letter);
        if count > limit {
            return match (best.1 > from, at > from) {
                (true, _) => best.1,
                (_, true) => at,
                // A letter with so many signs on it is a text by itself.
                _ => from + within(letter, limit),
            };
        }
        before = letter.chars().next_back().unwrap_or(before);
    }
    text.text.len()
}

/// How good it is to end a message before `at`
fn level(text: &Written, at: usize, before: char) -> u8 {
    let block = |entity: &Entity| matches!(entity.kind, Kind::Pre(_) | Kind::Quote(_));
    let mut inside = text.entities.iter().filter(|entity| entity.range.start < at && at < entity.range.end).peekable();
    let free = inside.peek().is_none();
    if !inside.all(|entity| block(entity) || entity.kind == Kind::Code) {
        return 0;
    }
    let mut next = text.text[at..].chars();
    match next.next() {
        Some('\n' | '\r') => match (free, next.next()) {
            (true, Some('\n')) => 15,
            (false, Some('\n')) => 12,
            (false, _) => 11,
            _ if text.entities.iter().any(|one| block(one) && (one.range.end == at || one.range.start == at + 1)) => 14,
            _ => 13,
        },
        Some(letter) if letter.is_whitespace() => match before {
            '.' | '?' | '!' => 9 + free as u8,
            ',' | ':' | ';' => 7 + free as u8,
            _ => 5 + free as u8,
        },
        _ if !before.is_alphanumeric() => 3 + free as u8,
        _ => 1 + free as u8,
    }
}

/// A text on its way: the messages that it makes, and what they answer
#[derive(Clone)]
pub struct Letter {
    text: Written,
    /// Those that have not gone yet, with how their links are shown
    parts: Vec<(Range<usize>, Option<types::LinkPreviewOptions>)>,
    replied: Option<Replied>,
}

impl Letter {
    pub fn words(&self) -> impl Iterator<Item = Written> + '_ {
        self.parts.iter().map(|(part, _)| self.text.part(part))
    }

    /// Sends one message after the other.
    pub async fn send(
        &mut self,
        chat: i64,
        topic: &Option<MessageTopic>,
        options: &Option<types::MessageSendOptions>,
        client: i32,
    ) -> Result<(), types::Error> {
        while let Some((part, link_preview_options)) = self.parts.first().cloned() {
            let mut text = self.text.part(&part).write();
            markdown(&mut text, client).await;
            let content = types::InputMessageText { text, link_preview_options, clear_draft: false };
            let answer = self.replied.as_ref().map(Replied::write);
            let content = InputMessageContent::InputMessageText(content);
            functions::send_message(chat, topic.clone(), answer, options.clone(), content, client).await?;
            self.parts.remove(0);
        }
        Ok(())
    }
}

impl Rustgram {
    /// messageLengthCurrent, or captionLengthCurrent for a `caption`
    pub fn text_limit(&self, caption: bool) -> usize {
        let told = self.attaching.limits[usize::from(caption)];
        if told > 0 {
            return told;
        }
        let premium = self.badges.get(&self.me).is_some_and(|badge| badge.premium);
        match (caption, premium) {
            (false, false) => 4096,
            (false, true) => 8192,
            (true, false) => 1024,
            (true, true) => 2048,
        }
    }

    /// How many messages a text makes
    pub fn pieces(&self, text: &Written) -> usize {
        ranges(text, self.text_limit(false)).len()
    }

    /// A text without links that the composer knows something of
    pub fn letter(&self, text: Written) -> Letter {
        let parts = ranges(&text, self.text_limit(false)).into_iter().map(|part| (part, None)).collect();
        Letter { text, parts, replied: None }
    }

    /// What was in the composer, with the choices that were made for it
    pub fn composed(&mut self, text: Written, answered: Option<i64>) -> Letter {
        let mut letter = self.letter(text);
        for (part, options) in &mut letter.parts {
            *options = self.link_options(&letter.text.text[part.clone()]);
        }
        letter.replied = match answered {
            Some(id) => Some(Replied::Here(id, self.take_quoted(id))),
            None => self.passing_away_take().map(Box::new).map(Replied::Away),
        };
        letter
    }

    pub fn send_letter(&mut self, chat: i64, mut letter: Letter, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let offer = self.suggest_take(chat, cx);
        let how = crate::messages::later::How { offer, ..self.how_for(chat) };
        let (topic, options) = (self.topic(chat), how.options());
        let held = offer.map(|terms| {
            // An offer goes with one message, so that is all of the text.
            let words = types::InputMessageText { text: letter.text.write(), ..Default::default() };
            let contents = vec![InputMessageContent::InputMessageText(words)];
            self.suggest_hold_sent((chat, thread_of(&topic)), contents, letter.replied.clone(), terms)
        });
        cx.spawn(async move |this, cx| {
            if let Err(error) = letter.send(chat, &topic, &options, client).await {
                let _ = this.update(cx, |this, cx| {
                    if let Some(held) = held {
                        return this.suggest_back(held, &error, cx);
                    }
                    this.letter_back(chat, thread_of(&topic), letter, cx);
                    this.tell_not_sent(chat, &error, cx)
                });
            }
        })
        .detach();
    }

    /// What has not gone is in the field again, with what it answers.
    pub fn letter_back(&mut self, chat: i64, root: i64, letter: Letter, cx: &mut Context<Self>) {
        if let Some((first, _)) = letter.parts.first() {
            let left = letter.text.part(&(first.start..letter.text.text.len()));
            let answered = letter.replied.as_ref().and_then(Replied::here);
            self.give_back(chat, root, &left, answered.unwrap_or(0), cx);
        } else if !letter.text.text.is_empty() {
            return;
        }
        self.answer_back(chat, root, letter.replied, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parts(text: &Written, limit: usize) -> Vec<&str> {
        ranges(text, limit).into_iter().map(|part| &text.text[part]).collect()
    }

    #[test]
    fn long_texts_are_cut_where_a_thought_ends() {
        let plain = |text: &str| Written::from(text.to_string());
        assert_eq!(parts(&plain("коротко"), 10), ["коротко"]);
        assert!(parts(&plain(" \n "), 10).is_empty());
        // A line, a sentence, a word: the last of the best ones.
        assert_eq!(parts(&plain("один два.\nтри четыре"), 14), ["один два.", "три четыре"]);
        assert_eq!(parts(&plain("раз. Два, три четыре пять"), 12), ["раз. Два,", "три четыре", "пять"]);
        assert_eq!(parts(&plain("аааааааааа"), 4), ["аааа", "аааа", "аа"]);
        let signs = format!("a{}", "\u{301}".repeat(9));
        assert_eq!(parts(&plain(&signs), 4).iter().map(|part| units(part)).collect::<Vec<_>>(), [4, 4, 2]);
        assert_eq!(parts(&plain(&format!("bc{signs}")), 4)[0], "bc");
        // Two units each, and never cut in two
        assert_eq!(parts(&plain("😀😀😀"), 5), ["😀😀", "😀"]);
        let link = |range| Entity { range, kind: Kind::Bold };
        let bold = Written { text: "ab cd ef gh".into(), entities: vec![link(3..8)] };
        assert_eq!(parts(&bold, 8), ["ab cd ef", "gh"]);
        let code = Written { text: "ab cd\nef gh".into(), entities: vec![Entity { range: 0..11, kind: Kind::Pre(String::new()) }] };
        assert_eq!(parts(&code, 8), ["ab cd", "ef gh"]);
    }
}
