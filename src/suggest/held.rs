//! What did not go to a channel as a suggested post. The words, what they
//! answer and the terms come back only together and only to where they were
//! written: into the field when it is free, and otherwise they wait over it.

use super::{Change, Price, Terms, bar_words};
use crate::{
    kit::{emoji, lang::{say, t}},
    messages::quotes::Replied,
    stars::sheet::{Verdict, verdict},
    telegram::{
        model::{self, Message},
        td::editable,
        written::{Written, markdown},
    },
    ui::Rustgram,
};
use gpui::{ClickEvent, Context, Window, prelude::*};
use tdlib_rs::{
    enums::{InputMessageContent, InputMessageReplyTo, MessageReplyTo, MessageSendingState, Messages},
    functions, types,
};

/// Why it waits over the field
#[derive(Clone, Copy, Debug, PartialEq)]
enum Fate {
    /// Telegram has not taken it.
    Refused,
    /// The connection was lost, and Telegram is being asked whether it has it.
    Asked,
    /// That could not be learnt either.
    Unknown,
    /// Something else was taken into the field instead of it.
    Aside,
}

/// ponytail: what waits is kept until the program is closed, and only what
/// stands in the field is a draft.
pub struct Held {
    number: u64,
    /// The chat and the topic or the comments in it
    place: (i64, i64),
    pub text: Written,
    pub replied: Option<Replied>,
    pub terms: Option<Terms>,
    /// The suggested message that was written anew
    change: Option<Message>,
    /// What is not words: it is sent once more, and not put into the field.
    files: Vec<InputMessageContent>,
    /// The last message of the chat before it was sent
    after: i64,
    fate: Fate,
}

impl Held {
    pub(super) fn place(&self) -> (i64, i64) {
        self.place
    }

    /// The message that it answers, or zero
    pub fn answered(&self) -> i64 {
        self.replied.as_ref().and_then(Replied::here).unwrap_or(0)
    }

    fn is_empty(&self) -> bool {
        self.text.text.trim().is_empty() && self.replied.is_none() && self.terms.is_none()
    }

    fn title(&self) -> &'static str {
        match (self.fate, self.files.is_empty()) {
            (Fate::Asked, _) => t("own_suggest_asked"),
            (Fate::Unknown, true) => t("own_suggest_lost"),
            (Fate::Unknown, false) => t("own_suggest_lost_again"),
            (Fate::Aside, _) => t("own_suggest_aside"),
            (Fate::Refused, true) => t("own_suggest_back"),
            (Fate::Refused, false) => t("own_suggest_again"),
        }
    }

    fn line(&self) -> String {
        let words = match self.files.is_empty() {
            true => self.text.text.replace('\n', " "),
            false => t("own_suggest_file").into(),
        };
        match self.terms {
            Some(terms) => format!("{} · {words}", bar_words(terms).trim_end_matches('.')),
            None => words,
        }
    }
}

/// What a message is known by when nobody has told whether it was sent
pub(super) struct Trace {
    pub chat: i64,
    /// It is newer than this one.
    pub after: i64,
    /// What it answers, or zero if that says nothing
    pub answers: i64,
    pub terms: Terms,
    /// Its words, if they are known
    pub words: Option<Written>,
}

impl Trace {
    fn is(&self, message: &types::Message, words: &[String]) -> bool {
        let answers = match &message.reply_to {
            Some(MessageReplyTo::Message(reply)) => reply.message_id,
            _ => 0,
        };
        let said = || editable(&message.content).unwrap_or_default().text;
        message.is_outgoing
            && !matches!(message.sending_state, Some(MessageSendingState::Failed(_)))
            && message.id > self.after
            && message.suggested_post_info.as_ref().map(Terms::of) == Some(self.terms)
            && (self.answers == 0 || self.answers == answers)
            && (words.is_empty() || words.iter().any(|words| words.trim() == said().trim()))
    }

    /// Whether Telegram has the message, or nothing if that cannot be learnt
    async fn found(self, client: i32) -> Option<bool> {
        let mut words = Vec::new();
        if let Some(written) = &self.words {
            // With the marks in it turned into what they mean, and without
            let mut text = written.write();
            words.push(text.text.clone());
            markdown(&mut text, client).await;
            words.push(text.text);
        }
        let mut from = 0;
        for _ in 0..5 {
            let page = functions::get_chat_history(self.chat, from, 0, 50, false, client).await.ok()?;
            let Messages::Messages(page) = page;
            if page.messages.iter().flatten().any(|message| self.is(message, &words)) {
                return Some(true);
            }
            let oldest = page.messages.iter().flatten().map(|message| message.id).min();
            match oldest.filter(|oldest| *oldest > self.after) {
                Some(oldest) => from = oldest,
                None => return Some(false),
            }
        }
        None
    }
}

impl Rustgram {
    fn suggest_place(&self) -> Option<(i64, i64)> {
        Some((self.selected?, self.thread.as_ref().map_or(0, |thread| thread.root)))
    }

    /// The last message that is known of a chat
    pub(super) fn suggest_last(&self, chat: i64) -> i64 {
        let last = self.chat(chat).and_then(|chat| chat.messages.last().or(chat.last.as_ref()));
        last.map_or(0, |message| message.id)
    }

    fn suggest_hold(&mut self, place: (i64, i64), text: Written, terms: Option<Terms>) -> Held {
        self.suggest.held += 1;
        let after = self.suggest_last(place.0);
        let (number, fate) = (self.suggest.held, Fate::Refused);
        Held { number, place, text, replied: None, terms, change: None, files: Vec::new(), after, fate }
    }

    /// What is sent with an offer, to have it if it does not go
    pub fn suggest_hold_sent(
        &mut self,
        place: (i64, i64),
        contents: Vec<InputMessageContent>,
        replied: Option<Replied>,
        terms: Terms,
    ) -> Held {
        let (text, files) = match &contents[..] {
            [InputMessageContent::InputMessageText(text)] => (Written::read(&text.text), Vec::new()),
            _ => (Written::default(), contents),
        };
        Held { files, replied, ..self.suggest_hold(place, text, Some(terms)) }
    }

    /// The same for a suggested message that was written anew
    pub(super) fn suggest_hold_change(&mut self, place: (i64, i64), message: Message, text: Written, terms: Terms) -> Held {
        Held { change: Some(message), ..self.suggest_hold(place, text, Some(terms)) }
    }

    /// Everything that is in the field, which is empty after it
    fn suggest_from_field(&mut self, cx: &mut Context<Self>) -> Held {
        let text = self.composer.read(cx).written();
        self.composer.update(cx, |input, cx| input.take(cx));
        let terms = self.suggest.draft.take().map(|(_, terms)| terms);
        let waits = std::mem::take(&mut self.drafts.reply);
        let reply = self.reply_to.take().map(|message| message.id).or((waits != 0).then_some(waits));
        let replied = match reply {
            Some(id) => Some(Replied::Here(id, self.take_quoted(id))),
            None => self.passing_away_take().map(Box::new).map(Replied::Away),
        };
        let held = self.suggest_hold(self.suggest_place().unwrap_or_default(), text, terms);
        Held { replied, fate: Fate::Aside, ..held }
    }

    /// Puts it into the field. What was there is given up, unless a suggested
    /// message is written anew: then it comes back after that.
    pub(super) fn suggest_into_field(&mut self, held: Held, cx: &mut Context<Self>) {
        let (before, (chat, root)) = (self.suggest_from_field(cx), held.place);
        self.suggest.change = held.change.map(|message| Change { chat, message, before });
        self.suggest.draft = held.terms.map(|terms| (chat, terms));
        match held.replied {
            Some(Replied::Here(id, quoted)) => {
                self.restore_reply(id, cx);
                self.quoted = quoted;
            }
            away => self.answer_back(chat, root, away, cx),
        }
        self.composer.update(cx, |input, cx| input.put(&held.text, cx));
        self.save_draft_later(cx);
        cx.notify();
    }

    /// Telegram has not taken it: the field has it again, or it waits there.
    pub(super) fn suggest_return(&mut self, held: Held, cx: &mut Context<Self>) {
        let free = self.suggest_place() == Some(held.place)
            && self.editing.is_none()
            && self.suggest.change.is_none()
            && !self.passing_waits()
            && self.passing_away().is_none()
            && self.unfinished(cx).is_none();
        match free && held.files.is_empty() {
            true => self.suggest_into_field(held, cx),
            false => self.suggest.waiting.push(held),
        }
        cx.notify();
    }

    /// An error is the answer to something that was sent with an offer.
    pub fn suggest_back(&mut self, mut held: Held, error: &types::Error, cx: &mut Context<Self>) {
        let (chat, terms) = (held.place.0, held.terms.unwrap_or_default());
        self.suggest_refused(chat, terms, error, cx);
        if verdict(error, true) != Verdict::Unknown {
            return self.suggest_return(held, cx);
        }
        // It may have gone, so nobody can send it again before that is known.
        held.fate = Fate::Asked;
        let answers = held.change.as_ref().map_or(0, |message| message.id);
        let words = held.files.is_empty().then(|| held.text.clone());
        let (number, trace) = (held.number, Trace { chat, after: held.after, answers, terms, words });
        self.suggest.waiting.push(held);
        self.suggest_search(trace, cx, move |this, found, cx| {
            // The user may have given it up since.
            let Some(at) = this.suggest.waiting.iter().position(|held| held.number == number) else { return };
            let held = this.suggest.waiting.remove(at);
            match found {
                Some(true) => {}
                Some(false) => this.suggest_return(Held { fate: Fate::Refused, ..held }, cx),
                None => this.suggest.waiting.insert(at, Held { fate: Fate::Unknown, ..held }),
            }
        });
    }

    /// What is told of an offer that was not taken. Who offers more than
    /// there is hears what is missing.
    pub(super) fn suggest_refused(&mut self, chat: i64, terms: Terms, error: &types::Error, cx: &mut Context<Self>) {
        let text = match (verdict(error, true), terms.price) {
            (Verdict::Unknown, _) => "own_suggest_unknown",
            (Verdict::Poor, Price::Stars(_)) => "own_not_enough_stars_on",
            (Verdict::Poor, Price::Ton(_)) => "lng_suggest_low_ton_text",
            _ => return self.tell_not_sent(chat, error, cx),
        };
        self.star_reread(cx);
        self.notify_user(t(text).into(), cx);
    }

    /// Asks Telegram whether it has what nobody has heard of, and tells it.
    pub(super) fn suggest_search(
        &mut self,
        trace: Trace,
        cx: &mut Context<Self>,
        done: impl FnOnce(&mut Self, Option<bool>, &mut Context<Self>) + 'static,
    ) {
        let client = self.client();
        cx.spawn(async move |this, cx| {
            let found = match client {
                Some(client) => trace.found(client).await,
                None => None,
            };
            let _ = this.update(cx, |this, cx| {
                match found {
                    Some(true) => this.notify_user(t("own_suggest_went").into(), cx),
                    Some(false) => this.notify_user(t("own_suggest_absent").into(), cx),
                    None => {}
                }
                done(this, found, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// The time of an offer has gone by while something was made for it, like
    /// a voice message. It waits, and another time is asked for.
    pub fn suggest_overdue(&mut self, held: Held, cx: &mut Context<Self>) {
        if held.files.is_empty() {
            self.notify_user(t("own_suggest_late").into(), cx);
            return self.suggest_return(held, cx);
        }
        let number = held.number;
        self.suggest.waiting.push(held);
        self.star_with_window(cx, move |this, window, cx| this.suggest_recall(number, window, cx));
    }

    /// What waits over the field was pressed: words come into it, and what was
    /// there waits in their place. The rest is sent once more.
    fn suggest_recall(&mut self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.suggest_place().filter(|_| self.editing.is_none() && self.suggest.change.is_none());
        let waits = |held: &Held| held.number == number && held.fate != Fate::Asked && Some(held.place) == here;
        let Some(at) = self.suggest.waiting.iter().position(waits) else { return };
        if self.suggest.waiting[at].files.is_empty() {
            let held = self.suggest.waiting.remove(at);
            if held.change.is_none() {
                let before = self.suggest_from_field(cx);
                if !before.is_empty() {
                    self.suggest.waiting.push(before);
                }
            }
            return self.suggest_into_field(held, cx);
        }
        let (chat, terms) = (self.suggest.waiting[at].place.0, self.suggest.waiting[at].terms.unwrap_or_default());
        if !self.suggest_limits().keeps(terms.at, model::now()) {
            let then = move |this: &mut Self, at: i64, _: &mut Window, cx: &mut Context<Self>| {
                let held = this.suggest.waiting.iter_mut().find(|held| held.number == number);
                if let Some(terms) = held.and_then(|held| held.terms.as_mut()) {
                    terms.at = at;
                }
                cx.notify();
            };
            self.suggest_ask_when(t("lng_suggest_options_date"), terms.at, std::rc::Rc::new(then), window, cx);
            return self.when_about(t("own_suggest_late").into(), cx);
        }
        if !self.star_may_send(&[chat], 1, cx, move |this, window, cx| this.suggest_recall(number, window, cx)) {
            return;
        }
        let Held { files, replied, terms, .. } = self.suggest.waiting.remove(at);
        // PLACE OF PAYMENT: the sum stands in the bar that was pressed, and is
        // paid once the offer is accepted.
        let before = std::mem::replace(&mut self.how.offer, terms);
        self.post_to(chat, self.topic(chat), files, replied, true, cx);
        self.how.offer = before;
        cx.notify();
    }

    /// The bar over the field with what waits for it here
    pub fn suggest_waits(&self, scale: f32, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let place = self.suggest_place().filter(|_| self.editing.is_none() && self.suggest.change.is_none());
        let held = self.suggest.waiting.iter().find(|held| Some(held.place) == place)?;
        let (number, words) = (held.number, emoji::text(&held.line()));
        let bar = crate::ui::field_bar("chat_input_reply_settings", held.title(), words, None, scale, cx, move |this, cx| {
            this.suggest.waiting.retain(|held| held.number != number);
            cx.notify();
        });
        let press = cx.listener(move |this, _: &ClickEvent, window, cx| this.suggest_recall(number, window, cx));
        Some(bar.id("suggest-waits").cursor_pointer().on_click(press).into_any_element())
    }

    /// `--unsent` shows what it is like when something has not gone.
    pub(super) fn suggest_demo_unsent(&mut self, chat: i64) {
        let now = model::now();
        let text = "Открываем летнюю веранду: чай со льдом и живая музыка по пятницам.".to_string();
        // Its time has gone by since.
        let terms = Terms { price: Price::Stars(75), at: now - 600 };
        let words = self.suggest_hold((chat, 0), text.into(), Some(terms));
        self.suggest.waiting.push(words);
        if let Some(message) = self.message(chat, 6).cloned() {
            let text = "Мастер-класс по завариванию улуна, вход по записи.".to_string();
            let terms = Terms { price: Price::Stars(90), at: 0 };
            let held = self.suggest_hold_change((chat, 0), message, text.into(), terms);
            self.suggest.waiting.push(held);
        }
    }
}

/// What a message that is suggested anew answers
pub(super) fn answer(message: i64) -> InputMessageReplyTo {
    InputMessageReplyTo::Message(types::InputMessageReplyToMessage { message_id: message, quote: None, checklist_task_id: 0 })
}

/// The words over a box or a toast when a time was not to be had
pub(super) fn moved(at: i64) -> String {
    say("own_suggest_moved", &[("time", &super::time_words(at))])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_went_is_known_by_its_terms_and_words() {
        let terms = Terms { price: Price::Ton(150), at: 2000 };
        let trace = Trace { chat: -1, after: 10, answers: 0, terms, words: None };
        let sent = |id: i64, text: &str, terms: Terms| {
            let price = terms.write().price;
            let info = types::SuggestedPostInfo {
                price,
                send_date: terms.at as i32,
                state: tdlib_rs::enums::SuggestedPostState::Pending,
                can_be_approved: false,
                can_be_declined: false,
            };
            let message = crate::groups::journal::demo::message(id, -1, 1, 1000, text);
            types::Message { is_outgoing: true, suggested_post_info: Some(info), ..message }
        };
        let words = ["**Чай**".to_string(), "Чай".to_string()];
        assert!(trace.is(&sent(11, "Чай", terms), &words) && trace.is(&sent(11, "", terms), &[]));
        // Older, with other words, or for another price
        assert!(!trace.is(&sent(10, "Чай", terms), &words) && !trace.is(&sent(11, "Кофе", terms), &words));
        assert!(!trace.is(&sent(11, "Чай", Terms { price: Price::Stars(150), ..terms }), &words));
        assert!(!trace.is(&types::Message { is_outgoing: false, ..sent(11, "Чай", terms) }, &words));
        assert!(!Trace { answers: 5, ..trace }.is(&sent(11, "Чай", terms), &words));
    }
}
