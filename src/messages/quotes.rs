//! Answering only a part of a message.

use crate::{
    telegram::model::Message,
    messages::rich::{Entity, Kind},
    ui::Rustgram,
    telegram::written::Written,
};
use gpui::{Context, Window};
use std::ops::Range;
use tdlib_rs::types;

/// message_reply_quote_length_max
const LONGEST: usize = 1024;

/// The part of a message that is answered
#[derive(Clone, Debug, PartialEq)]
pub struct Quoted {
    message: i64,
    part: Written,
    /// Where it begins, in UTF-16 units
    position: i32,
}

impl Quoted {
    pub fn write(&self) -> types::InputTextQuote {
        types::InputTextQuote { text: self.part.write(), position: self.position }
    }

    pub fn new(message: &Message, range: Range<usize>) -> Option<Self> {
        if message.service.is_some() || message.poll.is_some() || message.tasks.is_some() {
            return None;
        }
        let picked = message.text.get(range.clone())?;
        let start = range.start + picked.len() - picked.trim_start().len();
        let picked = picked.trim();
        if picked.is_empty() || picked.encode_utf16().count() > LONGEST {
            return None;
        }
        // Telegram compares the quote with the message and allows only these.
        let kept = |entity: &&Entity| {
            matches!(
                entity.kind,
                Kind::Bold
                    | Kind::Italic
                    | Kind::Underline
                    | Kind::Strike
                    | Kind::Spoiler
                    | Kind::Custom(_)
            )
        };
        let entities = message.entities.iter().filter(kept).cloned().collect();
        let whole = Written { text: message.text.clone(), entities };
        Some(Self {
            message: message.id,
            part: whole.cut(start, picked),
            position: message.text[..start].encode_utf16().count() as i32,
        })
    }
}

impl Rustgram {
    pub fn start_quote(
        &mut self,
        message: Message,
        quoted: Quoted,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.start_reply(message, window, cx);
        self.quoted = Some(quoted);
    }

    /// The chosen part, if it belongs to the message that is answered
    pub fn take_quoted(&mut self, message: i64) -> Option<Quoted> {
        self.quoted.take_if(|quoted| quoted.message == message)
    }

    pub fn take_quote(&mut self, message: i64) -> Option<types::InputTextQuote> {
        self.take_quoted(message).as_ref().map(Quoted::write)
    }

    /// An answer that was refused is still an answer to that message, unless
    /// the user has begun something else.
    pub fn answer_back(&mut self, chat: i64, root: i64, answered: Option<i64>, quoted: Option<Quoted>, cx: &Context<Self>) {
        let place = self.thread.as_ref().map_or(0, |thread| thread.root);
        let open = self.selected == Some(chat) && place == root;
        let text = self.composer.read(cx).text();
        let begun = !text.trim().is_empty() && !self.is_restored(text);
        let other = begun || self.reply_to.as_ref().is_some_and(|message| Some(message.id) != answered);
        if !open || other || self.editing.is_some() {
            return;
        }
        self.reply_to = answered.and_then(|id| self.message_mut(chat, id).cloned());
        self.quoted = quoted;
    }

    /// What an answer to a message shows of it in the made-up chats
    pub fn quote_in_demo(&mut self, message: &Message) -> crate::telegram::model::Reply {
        let mut reply = message.as_reply();
        if let Some(quoted) = self.take_quoted(message.id) {
            let line = quoted.part.text.replace('\n', " ");
            (reply.text, reply.custom) = crate::telegram::model::covered(&line, &quoted.part.entities);
            reply.quote = Some(quoted.position);
        }
        reply
    }

    /// The answered message as the bar above the field shows it
    pub fn answered_part(&self) -> Option<Message> {
        let message = self.reply_to.as_ref()?;
        let quoted = self.quoted.as_ref().filter(|quoted| quoted.message == message.id)?;
        Some(Message {
            id: message.id,
            sender: message.sender.clone(),
            sender_id: message.sender_id,
            text: quoted.part.text.clone(),
            entities: quoted.part.entities.clone(),
            ..Message::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_keeps_its_place_and_look() {
        let bold = Entity { range: 0..14, kind: Kind::Bold };
        let code = Entity { range: 0..4, kind: Kind::Code };
        let message = Message {
            id: 7,
            text: "😀 привет, мир".into(),
            entities: vec![bold, code],
            ..Message::default()
        };
        // The space before the word is left out.
        let quoted = Quoted::new(&message, 4..17).unwrap();
        assert_eq!((quoted.part.text.as_str(), quoted.position), ("привет", 3));
        assert_eq!(quoted.part.entities, [Entity { range: 0..9, kind: Kind::Bold }]);
        assert!(Quoted::new(&message, 4..5).is_none());
        assert!(Quoted::new(&message, 6..7).is_none());
        let long = Message { text: "a".repeat(2000), ..message };
        assert!(Quoted::new(&long, 0..2000).is_none());
    }
}