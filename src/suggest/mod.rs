//! Posts that somebody suggests to a channel in its messages, for stars, for
//! Toncoins or for nothing: api_suggest_post.cpp.
//!
//! Nothing is paid by sending an offer. Telegram takes the sum from whoever
//! suggests the post when the other side accepts it, so the terms stand over
//! the field until it is sent, and a post is accepted only from a box that
//! names the sum and the one who pays.

pub mod demo;
mod said;
mod sheet;
mod view;

pub use said::{is_decision, said};
pub use sheet::Sheet;
use sheet::Goal;
pub use view::{decision, plate};

use crate::{
    kit::{
        boxes::Dialog,
        icons::icon,
        lang::{t, tf, tn, tn_as},
        theme::c,
    },
    messages::later::How,
    stars::{
        Amount, GEM, STAR,
        sheet::{Paying, Verdict, verdict},
    },
    telegram::{
        model::{Button, ButtonLook, Chat, Media, Message, Press},
        written::{Written, markdown},
    },
    ui::Rustgram,
};
use gpui::{Context, Div, Focusable, Pixels, Point, Stateful, Window, div, prelude::*, px};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{InputMessageContent, InputMessageReplyTo, OptionValue, SuggestedPostPrice, SuggestedPostState},
    functions, types,
};

/// What is paid for a post
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Price {
    #[default]
    Free,
    Stars(i64),
    /// In hundredths, as TDLib counts
    Ton(i64),
}

impl Price {
    pub fn read(price: &SuggestedPostPrice) -> Self {
        match price {
            SuggestedPostPrice::Star(price) => Self::Stars(price.star_count),
            SuggestedPostPrice::Ton(price) => Self::Ton(price.toncoin_cent_count),
        }
    }

    fn write(self) -> Option<SuggestedPostPrice> {
        match self {
            Self::Free => None,
            Self::Stars(star_count) => Some(SuggestedPostPrice::Star(types::SuggestedPostPriceStar { star_count })),
            Self::Ton(toncoin_cent_count) => {
                Some(SuggestedPostPrice::Ton(types::SuggestedPostPriceTon { toncoin_cent_count }))
            }
        }
    }

    fn amount(self) -> Amount {
        match self {
            Self::Free => Amount::default(),
            Self::Stars(count) => Amount::whole(count),
            Self::Ton(cents) => Amount::nanos(cents.saturating_mul(10_000_000)),
        }
    }

    /// The sum with the sign of what it is in
    pub fn signed(self) -> String {
        match self {
            Self::Free => t("lng_suggest_action_price_free").into(),
            Self::Stars(_) => format!("{STAR} {}", self.amount().text()),
            Self::Ton(_) => format!("{GEM} {}", self.amount().text()),
        }
    }

    /// One of two phrases, which differ by the kind of money, with the number
    /// in it. The parts of a Toncoin go with the word for several.
    fn say(self, stars: &str, ton: &str, parts: &[(&str, &str)]) -> String {
        let key = if matches!(self, Self::Ton(_)) { ton } else { stars };
        let (sum, floor) = (self.amount(), self.amount().floor());
        tn_as(key, if sum == Amount::whole(floor) { floor } else { 5 }, &sum.text(), parts)
    }

    /// What is left of it for the channel, and how much that is in percents:
    /// PriceAfterCommission and FormatAfterCommissionPercent
    fn earned(self, limits: &Limits) -> (Self, String) {
        let (sum, part) = match self {
            Self::Free => (Self::Free, 1000),
            Self::Stars(count) => (Self::Stars(count.saturating_mul(limits.star_part) / 1000), limits.star_part),
            Self::Ton(cents) => (Self::Ton(cents.saturating_mul(limits.ton_part) / 1000), limits.ton_part),
        };
        let rest = if part % 10 == 0 { String::new() } else { format!(",{}", part % 10) };
        (sum, format!("{}{rest}%", part / 10))
    }
}

/// What is offered for a post, and when it is to be published
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Terms {
    pub price: Price,
    /// Unix time, or zero for any
    pub at: i64,
}

impl Terms {
    pub fn read(info: &types::InputSuggestedPostInfo) -> Self {
        Self { price: info.price.as_ref().map_or(Price::Free, Price::read), at: info.send_date as i64 }
    }

    pub fn write(self) -> types::InputSuggestedPostInfo {
        types::InputSuggestedPostInfo { price: self.price.write(), send_date: self.at as i32 }
    }

    fn of(info: &types::SuggestedPostInfo) -> Self {
        Self { price: info.price.as_ref().map_or(Price::Free, Price::read), at: info.send_date as i64 }
    }
}

/// What a message suggests
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Offer {
    pub terms: Terms,
    pub accept: bool,
    pub decline: bool,
    /// What is another here than in the message that it answers
    pub news: Option<News>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct News {
    price: bool,
    time: bool,
    words: bool,
}

/// What the user does with an offer
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Accept,
    Decline,
    Change,
}

impl Offer {
    pub fn read(info: &types::SuggestedPostInfo) -> Self {
        let waits = info.state == SuggestedPostState::Pending;
        Self {
            terms: Terms::of(info),
            accept: waits && info.can_be_approved,
            decline: waits && info.can_be_declined,
            news: None,
        }
    }

    /// updateSuggestControls
    pub fn buttons(&self) -> Vec<Vec<Button>> {
        let button = |sign: &str, key, choice| {
            let text = format!("{sign} {}", t(key));
            Button { text, look: ButtonLook::Usual, press: Press::Suggest(choice) }
        };
        let decline = self.decline.then(|| button("\u{2716}\u{fe0e}", "lng_suggest_action_decline", Choice::Decline));
        let accept = self.accept.then(|| button("\u{2714}\u{fe0e}", "lng_suggest_action_accept", Choice::Accept));
        let change = self.accept.then(|| button("\u{270e}", "lng_suggest_action_change", Choice::Change));
        let rows = [decline.into_iter().chain(accept).collect(), change.into_iter().collect::<Vec<_>>()];
        rows.into_iter().filter(|row| !row.is_empty()).collect()
    }
}

/// ResolveChanges: what `now` changes in `before`, which it answers
fn news(now: &Message, before: &Message) -> Option<News> {
    let (new, old) = (now.offer?, before.offer?);
    let file = |message: &Message| {
        let media = message.media.as_ref().map(|media: &Media| media.file);
        (media, message.card.as_ref().map(|card| card.file))
    };
    let (price, time) = (new.terms.price != old.terms.price, new.terms.at != old.terms.at);
    let same = now.text == before.text && now.entities == before.entities && file(now) == file(before);
    Some(News { price, time, words: !same || !price && !time })
}

/// A message that suggests something, with what it changes in the one it answers
pub fn compared(chat: &Chat, mut message: Message) -> Message {
    let before = message.reply.as_ref().map(|reply| reply.message_id);
    let before = before.and_then(|id| chat.messages.iter().find(|message| message.id == id));
    if let Some(news) = before.filter(|_| message.offer.is_some()).map(|before| news(&message, before)) {
        message.offer = message.offer.map(|offer| Offer { news, ..offer });
    }
    message
}

/// What Telegram lets be offered
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Limits {
    stars: (i64, i64),
    ton: (i64, i64),
    /// So many seconds ahead
    delay: (i64, i64),
    /// How much of it the channel gets, in thousandths
    star_part: i64,
    ton_part: i64,
}

/// How long a paid post has to stay
const AGE: &str = "suggested_post_lifetime_min";

pub const OPTIONS: [&str; 9] = [
    "suggested_post_star_count_min",
    "suggested_post_star_count_max",
    "suggested_post_toncoin_cent_count_min",
    "suggested_post_toncoin_cent_count_max",
    "suggested_post_send_delay_min",
    "suggested_post_send_delay_max",
    "suggested_post_star_earnings_per_mille",
    "suggested_post_toncoin_earnings_per_mille",
    AGE,
];

impl Limits {
    /// Why such a price cannot be offered
    fn refuses(&self, price: Price) -> Option<String> {
        match price {
            Price::Free => None,
            Price::Stars(count) if count < self.stars.0 => Some(tn("lng_gift_sell_min_price", self.stars.0, &[])),
            Price::Ton(cents) if cents < self.ton.0 => {
                let least = Price::Ton(self.ton.0);
                Some(least.say("lng_gift_sell_min_price", "lng_gift_sell_min_price_ton", &[]))
            }
            Price::Stars(count) if count > self.stars.1 => Some(t("own_star_bad_amount").into()),
            Price::Ton(cents) if cents > self.ton.1 => Some(t("own_star_bad_amount").into()),
            _ => None,
        }
    }

    /// The time as Telegram takes it: never sooner than it may be
    fn soonest(&self, at: i64, now: i64) -> i64 {
        // A minute is to spare, for the clock shows no seconds.
        if at == 0 { 0 } else { at.clamp(now + self.delay.0 + 60, now + self.delay.1) }
    }
}

/// What the user has typed as a number of Toncoins, in hundredths
fn typed_ton(text: &str) -> Option<i64> {
    let text: String = text.chars().filter(|ch| !ch.is_whitespace()).collect();
    let text = text.replace(',', ".");
    let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
    let digits = |text: &str| text.chars().all(|ch| ch.is_ascii_digit());
    if whole.len() + part.len() == 0 || part.len() > 2 || !digits(whole) || !digits(part) {
        return None;
    }
    let whole: i64 = if whole.is_empty() { 0 } else { whole.parse().ok()? };
    whole.checked_mul(100)?.checked_add(format!("{part:0<2}").parse().ok()?)
}

/// A suggested message that is written anew in the field
struct Change {
    chat: i64,
    message: Message,
    /// What was in the field before
    before: Written,
}

#[derive(Default)]
pub struct State {
    /// What is offered for the next message of this chat
    draft: Option<(i64, Terms)>,
    change: Option<Change>,
    /// The menu of «Suggest Changes», for a message of a chat
    pub menu: Option<(Point<Pixels>, i64, i64)>,
    /// What Telegram has told about `OPTIONS`
    told: HashMap<String, i64>,
}

impl State {
    pub fn note_option(&mut self, name: String, value: &OptionValue) {
        if let OptionValue::Integer(value) = value {
            self.told.insert(name, value.value);
        }
    }

    /// Another chat is opened. What was offered here is kept by its draft.
    pub fn leave(&mut self) {
        (self.draft, self.change, self.menu) = (None, None, None);
    }

    pub fn terms(&self, chat: i64) -> Option<Terms> {
        self.draft.filter(|(of, _)| *of == chat && self.change.is_none()).map(|(_, terms)| terms)
    }

    pub fn put(&mut self, chat: i64, terms: Option<Terms>) {
        if self.change.is_none() {
            self.draft = terms.map(|terms| (chat, terms));
        }
    }

    /// What was in the field before a suggested message came into it
    pub fn before(&self) -> Option<&Written> {
        self.change.as_ref().map(|change| &change.before)
    }
}

impl Rustgram {
    fn suggest_limits(&self) -> Limits {
        let number = |name, usual| self.suggest.told.get(name).copied().unwrap_or(usual);
        let [star_min, star_max, ton_min, ton_max, soon, late, star_part, ton_part, _] = OPTIONS;
        Limits {
            stars: (number(star_min, 5), number(star_max, 100_000)),
            ton: (number(ton_min, 1), number(ton_max, 1_000_000)),
            delay: (number(soon, 300), number(late, 2_678_400)),
            star_part: number(star_part, 850),
            ton_part: number(ton_part, 850),
        }
    }

    /// Whether posts are suggested in this chat: the messages of a channel
    /// that the user does not run
    pub fn suggest_open(&self, chat: i64) -> bool {
        self.letters.holds(chat) && !self.letters.is_ours(chat)
    }

    /// Whether there is an offer that cannot go with so many messages:
    /// Telegram takes one post at a time, and the user hears of it.
    pub fn suggest_refuses(&mut self, chat: i64, count: usize, cx: &mut Context<Self>) -> bool {
        let refused = count > 1 && self.suggest.terms(chat).is_some();
        if refused {
            self.notify_user(t("own_suggest_one").into(), cx);
        }
        refused
    }

    /// The offer that goes with the message which is sent now
    pub fn suggest_take(&mut self, chat: i64, cx: &mut Context<Self>) -> Option<Terms> {
        let terms = self.suggest.terms(chat)?;
        self.suggest.draft = None;
        self.save_draft_later(cx);
        Some(terms)
    }

    /// Telegram has not taken the message, so the offer stands there again.
    pub fn suggest_back(&mut self, chat: i64, terms: Option<Terms>, error: &types::Error, cx: &mut Context<Self>) {
        if let Some(terms) = terms.filter(|_| self.selected == Some(chat) && self.suggest.draft.is_none()) {
            self.suggest.put(chat, Some(terms));
        }
        self.suggest_refused(chat, terms, error, cx);
    }

    /// Who offers more than there is hears what is missing.
    fn suggest_refused(&mut self, chat: i64, terms: Option<Terms>, error: &types::Error, cx: &mut Context<Self>) {
        let text = match terms.map(|terms| terms.price) {
            Some(Price::Stars(_)) => "own_not_enough_stars_on",
            Some(Price::Ton(_)) => "lng_suggest_low_ton_text",
            _ => return self.tell_not_sent(chat, error, cx),
        };
        match verdict(error, true) {
            Verdict::Poor => self.notify_user(t(text).into(), cx),
            _ => self.tell_not_sent(chat, error, cx),
        }
    }

    /// The button beside the field: an offer for nothing at first
    pub fn suggest_button(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let chat = self.selected.filter(|chat| self.suggest_open(*chat) && self.suggest.draft.is_none())?;
        let sign = icon("chat_input_paid", c("historyComposeIconFg"), scale);
        let button = div().id("suggest-button").flex_none().w(px(40.)).h(px(46.)).flex().items_center().justify_center();
        Some(button.cursor_pointer().child(sign).on_click(cx.listener(move |this, _, _, cx| {
            this.suggest.put(chat, Some(Terms::default()));
            this.star_reread(cx);
            this.save_draft_later(cx);
            cx.notify();
        })))
    }

    /// «Add Offer» in the menu of a message that was sent without one
    pub fn suggest_add(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(chat) = self.selected {
            self.suggest_ask(chat, Goal::Add(message), Terms::default(), window, cx);
        }
    }

    /// Esc takes the offer off the field, and asks first if the words of a
    /// suggested post were already changed.
    pub fn suggest_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.suggest.draft.is_some_and(|(chat, _)| self.selected == Some(chat)) {
            return false;
        }
        let written = self.composer.read(cx).text();
        match self.suggest.change.as_ref().is_some_and(|change| change.message.text != written) {
            true => self.ask(Dialog::CancelEdit, window, cx),
            false => self.suggest_cancel(cx),
        }
        true
    }

    /// The cross of the bar
    pub fn suggest_cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(change) = self.suggest.change.take() {
            self.composer.update(cx, |input, cx| input.put(&change.before, cx));
        }
        self.suggest.draft = None;
        self.save_draft_later(cx);
        cx.notify();
    }

    /// The first two entries of a menu or buttons under a message that was suggested
    pub fn suggest_press(&mut self, chat: i64, message: i64, choice: Choice, window: &mut Window, cx: &mut Context<Self>) {
        self.star_reread(cx);
        let Some(found) = self.message(chat, message).cloned() else { return };
        let Some(offer) = found.offer else { return };
        match choice {
            Choice::Accept if offer.accept => self.suggest_ask_accept(chat, &found, offer.terms, window, cx),
            Choice::Decline if offer.decline => self.suggest_ask_decline(chat, &found, window, cx),
            Choice::Change if offer.accept => {
                self.suggest.menu = Some((window.mouse_position(), chat, message));
                cx.notify();
            }
            _ => {}
        }
    }

    /// A suggested message comes into the field to be written anew.
    fn suggest_rewrite(&mut self, chat: i64, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.suggest.menu = None;
        let Some(found) = self.message(chat, message).cloned().filter(|_| self.selected == Some(chat)) else { return };
        let Some(offer) = found.offer else { return };
        self.cancel_edit(cx);
        self.suggest_cancel(cx);
        self.reply_to = None;
        let text = Written { text: found.text.clone(), entities: found.entities.clone() };
        let before = self.composer.read(cx).written();
        self.composer.update(cx, |input, cx| input.put(&text, cx));
        self.suggest.draft = Some((chat, offer.terms));
        self.suggest.change = Some(Change { chat, message: found, before });
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Sends what was written anew, if something is. The message that it is
    /// about is answered by it.
    pub fn suggest_send_change(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(change) = self.suggest.change.as_ref().filter(|change| self.selected == Some(change.chat)) else {
            return false;
        };
        let (chat, old) = (change.chat, change.message.clone());
        let media = old.media.is_some() || old.card.is_some();
        let text = self.composer.read(cx).written().trim();
        if text.text.is_empty() && !media {
            self.notify_user(t("own_a_message_cant_be").into(), cx);
            return true;
        }
        let terms = self.suggest.draft.map_or_else(Terms::default, |(_, terms)| terms);
        let same = text.text == old.text && text.entities == old.entities;
        if same && old.offer.is_some_and(|offer| offer.terms == terms) {
            self.suggest_cancel(cx);
            return true;
        }
        let over = crate::messages::long::units(&text.text).saturating_sub(self.text_limit(media));
        if over > 0 {
            self.notify_user(tn("lng_edit_limit_reached", over as i64, &[]), cx);
            return true;
        }
        let again = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.suggest_send_change(cx);
        };
        if !self.star_may_send(&[chat], 1, cx, again) {
            return true;
        }
        let options = self.suggest_options(chat, terms);
        self.suggest_cancel(cx);
        let Some(client) = self.client() else {
            let made = Message { text: text.text, entities: text.entities, ..old };
            self.suggest_made_up(chat, made, terms, cx);
            return true;
        };
        let topic = self.topic(chat);
        let reply = InputMessageReplyTo::Message(types::InputMessageReplyToMessage {
            message_id: old.id,
            quote: None,
            checklist_task_id: 0,
        });
        cx.spawn(async move |this, cx| {
            let mut words = text.write();
            markdown(&mut words, client).await;
            let content = match media {
                false => InputMessageContent::InputMessageText(types::InputMessageText {
                    text: words,
                    link_preview_options: None,
                    clear_draft: false,
                }),
                true => InputMessageContent::InputMessageForwarded(types::InputMessageForwarded {
                    from_chat_id: chat,
                    message_id: old.id,
                    in_game_share: false,
                    replace_video_start_timestamp: false,
                    new_video_start_timestamp: 0,
                    copy_options: Some(types::MessageCopyOptions {
                        send_copy: true,
                        replace_caption: true,
                        new_caption: Some(words),
                        new_show_caption_above_media: false,
                    }),
                }),
            };
            // PLACE OF PAYMENT: as with `add_offer` below
            let sent = functions::send_message(chat, topic, Some(reply), Some(options), content, client).await;
            let Err(error) = sent else { return };
            let _ = this.update(cx, |this, cx| {
                this.give_back(chat, 0, &text, 0, cx);
                this.suggest_refused(chat, Some(terms), &error, cx);
            });
        })
        .detach();
        true
    }

    /// How a message with an offer is sent
    fn suggest_options(&self, chat: i64, terms: Terms) -> types::MessageSendOptions {
        How { offer: Some(terms), at: None, effect: 0, ..self.how_for(chat) }.options().unwrap_or_default()
    }

    /// SendSuggest: other terms for a message, or the first ones for one that
    /// has none. Telegram sends it once more with them.
    fn suggest_offer(&mut self, chat: i64, message: i64, terms: Terms, cx: &mut Context<Self>) {
        let again = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.suggest_offer(chat, message, terms, cx)
        };
        if !self.star_may_send(&[chat], 1, cx, again) {
            return;
        }
        let Some(client) = self.client() else {
            if let Some(old) = self.message(chat, message).cloned() {
                self.suggest_made_up(chat, old, terms, cx);
            }
            return;
        };
        let options = self.suggest_options(chat, terms);
        // The same message is not suggested twice at once.
        let Some(paying) = Paying::of(client, format!("suggested {chat} {message}")) else {
            return self.notify_user(t("own_star_no_answer").into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let _paying = paying;
            // PLACE OF PAYMENT: nothing is paid now, but the one who suggests
            // the post pays this sum as soon as it is accepted.
            if let Err(error) = functions::add_offer(chat, message, options, client).await {
                let _ = this.update(cx, |this, cx| this.suggest_refused(chat, Some(terms), &error, cx));
            }
        })
        .detach();
    }

    /// The title and the words of a warning before such posts are deleted
    pub fn suggest_loses(&self, chat: i64, messages: &[i64]) -> Option<(&'static str, &'static str)> {
        let age = self.suggest.told.get(AGE).copied().unwrap_or(86400);
        let posts = messages.iter().filter_map(|id| self.message(chat, *id));
        Some(match loses(posts, crate::telegram::model::now(), age)? {
            true => (t("lng_suggest_warn_title_ton"), t("lng_suggest_warn_text_ton")),
            false => (t("lng_suggest_warn_title_stars"), t("lng_suggest_warn_text_stars")),
        })
    }

    /// What is known about an offer now: updateMessageSuggestedPostInfo
    pub fn on_offer(&mut self, chat: i64, message: i64, offer: Offer) {
        if let Some(found) = self.message_mut(chat, message) {
            found.offer = Some(offer);
            found.buttons = offer.buttons();
        }
        if self.selected == Some(chat) {
            self.refresh();
        }
    }
}

/// Whether the channel loses what was paid for one of these posts if they are
/// deleted now, and whether that is Toncoins: paidPostType
fn loses<'a>(posts: impl Iterator<Item = &'a Message>, now: i64, age: i64) -> Option<bool> {
    posts.filter(|post| now - post.date <= age).filter_map(|post| post.sold).max()
}

/// The time as it stands in the rows: FormatDateTime
fn time_words(at: i64) -> String {
    if at == 0 { t("lng_suggest_action_time_any").into() } else { crate::telegram::model::exact(at) }
}

/// SuggestOptionsBar::composeText
fn bar_words(terms: Terms) -> String {
    match (terms.price, terms.at) {
        (Price::Free, 0) => t("lng_suggest_bar_text").into(),
        (price, 0) => tf("lng_suggest_bar_priced", &[("amount", &price.signed())]),
        (Price::Free, at) => tf("lng_suggest_bar_dated", &[("date", &time_words(at))]),
        (price, at) => format!("{}   \u{1f4c6} {}", price.signed(), time_words(at)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIMITS: Limits =
        Limits { stars: (5, 100_000), ton: (1, 1_000_000), delay: (300, 2_678_400), star_part: 850, ton_part: 855 };

    #[test]
    fn a_sum_in_toncoins_is_read_to_the_hundredth() {
        let read = ["1", "1,5", "0.07", ".3", "12 000,25"].map(typed_ton);
        assert_eq!(read, [Some(100), Some(150), Some(7), Some(30), Some(1_200_025)]);
        // More than can be paid is never cut to what can.
        for wrong in ["", ".", "1.234", "1,2,3", "-1", "1e3", "99999999999999999999"] {
            assert_eq!(typed_ton(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_price_keeps_to_what_telegram_takes() {
        let refused = |price| LIMITS.refuses(price).is_some();
        assert!(!refused(Price::Free) && !refused(Price::Stars(5)) && !refused(Price::Ton(1)));
        assert!(refused(Price::Stars(4)) && refused(Price::Stars(100_001)) && refused(Price::Ton(1_000_001)));
        assert_eq!(Price::Stars(101).earned(&LIMITS), (Price::Stars(85), "85%".into()));
        assert_eq!(Price::Ton(150).earned(&LIMITS), (Price::Ton(128), "85,5%".into()));
        assert_eq!((LIMITS.soonest(0, 1000), LIMITS.soonest(1001, 1000)), (0, 1360));
    }

    #[test]
    fn terms_come_back_from_telegram_as_they_were_sent() {
        for price in [Price::Free, Price::Stars(250), Price::Ton(7)] {
            let terms = Terms { price, at: 1_800_000_000 };
            assert_eq!(Terms::read(&terms.write()), terms);
        }
    }

    #[test]
    fn a_change_is_told_by_what_is_another() {
        let with = |price, at, text: &str| Message {
            offer: Some(Offer { terms: Terms { price, at }, ..Offer::default() }),
            text: text.into(),
            ..Message::default()
        };
        let old = with(Price::Stars(10), 0, "a");
        let told = |new: &Message| news(new, &old).map(|news| (news.price, news.time, news.words));
        assert_eq!(told(&with(Price::Stars(20), 0, "a")), Some((true, false, false)));
        assert_eq!(told(&with(Price::Stars(10), 9, "b")), Some((false, true, true)));
        assert_eq!(told(&with(Price::Stars(10), 0, "a")), Some((false, false, true)));
        assert_eq!(told(&Message::default()), None);
    }

    #[test]
    fn a_paid_post_is_lost_only_while_it_is_young() {
        let post = |sold, date| Message { sold, date, ..Message::default() };
        let all = [post(None, 1000), post(Some(false), 900), post(Some(true), 100)];
        assert_eq!(loses(all.iter(), 1000, 200), Some(false));
        assert_eq!(loses(all.iter(), 1000, 900), Some(true));
        assert_eq!(loses(all.iter(), 2000, 200), None);
    }

    #[test]
    fn only_what_waits_has_buttons() {
        let info = |state| types::SuggestedPostInfo {
            price: None,
            send_date: 0,
            state,
            can_be_approved: true,
            can_be_declined: true,
        };
        let rows = |state| Offer::read(&info(state)).buttons().iter().map(Vec::len).collect::<Vec<_>>();
        assert_eq!(rows(SuggestedPostState::Pending), [2, 1]);
        assert!(rows(SuggestedPostState::Approved).is_empty());
    }
}
