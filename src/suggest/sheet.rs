//! The boxes about a suggested post: ChooseSuggestPriceBox, ConfirmApproval
//! and RequestDeclineComment.

use super::{Price, Terms, held::moved, say_sum, time_words, typed_ton};
use crate::{
    kit::{emoji, field::field, input::TextInput, lang::{t, tf}, theme::c},
    messages::later::Then,
    settings::window::{head, note},
    stars::{
        GEM, STAR,
        amount::typed,
        sheet::{Bill, Page, Paying, Verdict, centered, title, verdict},
        topup::Why,
    },
    telegram::model::{self, Message},
    ui::{Rustgram, avatar, strip_tab},
};
use gpui::{ClickEvent, Context, Div, Entity, Window, div, prelude::*, px};
use std::rc::Rc;
use tdlib_rs::{enums, functions, types};

/// Where the terms of a box go
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    /// Over the field, for the message that is written there
    Field,
    /// To a message that suggests nothing yet
    Add(i64),
    /// To one that was suggested with others
    Change(i64),
}

/// How much is offered, and for when
#[derive(Clone)]
pub struct Offering {
    chat: i64,
    goal: Goal,
    /// Whether Toncoins are offered and not stars
    ton: bool,
    stars: Entity<TextInput>,
    tons: Entity<TextInput>,
    at: i64,
}

/// Whether a post is to be published on these terms
#[derive(Clone)]
pub struct Accepting {
    chat: i64,
    message: i64,
    terms: Terms,
    /// When it is published, if the terms leave that open. Zero for now.
    at: i64,
    /// The user runs the channel, and the other side pays.
    ours: bool,
    /// Who suggests it, or the channel when that is not the user
    who: (i64, String),
    channel: String,
}

impl Accepting {
    /// What the chat of the example says about it, with who has paid if not the user
    pub fn told(&self) -> (i64, i64, Price, i64, Option<String>) {
        let at = if self.terms.at == 0 { self.at } else { self.terms.at };
        (self.chat, self.message, self.terms.price, at, self.ours.then(|| self.who.1.clone()))
    }
}

#[derive(Clone)]
pub struct Declining {
    chat: i64,
    message: i64,
    ours: bool,
    who: String,
    reason: Entity<TextInput>,
}

#[derive(Clone)]
pub enum Sheet {
    Offer(Offering),
    Accept(Accepting),
    Decline(Declining),
}

/// The most letters that Telegram takes for the reason
const REASON: usize = 128;

impl Sheet {
    pub fn first_field(&self) -> Option<Entity<TextInput>> {
        match self {
            Self::Offer(offer) => Some(if offer.ton { &offer.tons } else { &offer.stars }.clone()),
            Self::Decline(decline) => Some(decline.reason.clone()),
            Self::Accept(_) => None,
        }
    }
}

impl Offering {
    /// The price in the field, or nothing when it is no number
    fn price(&self, cx: &gpui::App) -> Option<Price> {
        let text = if self.ton { &self.tons } else { &self.stars }.read(cx).text().trim();
        let price = match (text.is_empty(), self.ton) {
            (true, _) => Price::Free,
            (_, true) => Price::Ton(typed_ton(text)?),
            (_, false) => Price::Stars(typed(text)?),
        };
        Some(if matches!(price, Price::Ton(0) | Price::Stars(0)) { Price::Free } else { price })
    }
}

/// What is asked before a post is published: the text of ConfirmApproval
fn question(accept: &Accepting, limits: &super::Limits) -> String {
    let at = if accept.terms.at == 0 { accept.at } else { accept.terms.at };
    let bold = |text: &str| format!("**{text}**");
    let (channel, date) = (bold(&accept.channel), bold(&time_words(at)));
    let first = match accept.ours {
        true => tf("lng_suggest_accept_text", &[("from", &bold(&accept.who.1))]),
        false => tf("lng_suggest_accept_text_to", &[("channel", &channel)]),
    };
    let price = accept.terms.price;
    if price == Price::Free {
        return first;
    }
    let sum = match (accept.ours, at) {
        (true, at) => {
            let (sum, percent) = price.earned(limits);
            let parts = [("channel", channel.as_str()), ("percent", &percent), ("date", &date)];
            let key = match (at, price) {
                (0, Price::Ton(_)) => "lng_suggest_accept_receive_now_ton",
                (0, _) => "lng_suggest_accept_receive_now_stars",
                (_, Price::Ton(_)) => "lng_suggest_accept_receive_ton",
                _ => "lng_suggest_accept_receive_stars",
            };
            format!("{} {}", say_sum(key, sum, &parts), t("lng_suggest_accept_receive_if"))
        }
        (false, 0) => price.say("lng_suggest_accept_pay_now_stars", "lng_suggest_accept_pay_now_ton", &[]),
        (false, _) => price.say("lng_suggest_accept_pay_stars", "lng_suggest_accept_pay_ton", &[("date", &date)]),
    };
    match (accept.ours, price) {
        (true, Price::Stars(_)) => format!("{first}\n\n{sum}\n\n{}", t("lng_suggest_options_stars_warning")),
        _ => format!("{first}\n\n{sum}"),
    }
}

impl Rustgram {
    /// SuggestOptionsBar::edit
    pub fn suggest_ask(&mut self, chat: i64, goal: Goal, terms: Terms, window: &mut Window, cx: &mut Context<Self>) {
        self.suggest.menu = None;
        self.star_reread(cx);
        let (stars, tons) = match terms.price {
            Price::Free => (String::new(), String::new()),
            Price::Stars(count) => (count.to_string(), String::new()),
            Price::Ton(_) => (String::new(), terms.price.amount().text()),
        };
        let stars = self.box_field(t("lng_suggest_action_price_free"), &stars, window, cx);
        let tons = self.box_field(t("lng_suggest_action_price_free"), &tons, window, cx);
        let ton = matches!(terms.price, Price::Ton(_));
        let page = Page::Suggest(Box::new(Sheet::Offer(Offering { chat, goal, ton, stars, tons, at: terms.at })));
        self.star_open(page, window, cx);
    }

    /// The name of the channel whose messages these are
    fn suggest_channel(&self, chat: i64) -> String {
        self.chat_name(chat)
    }

    pub fn suggest_ask_accept(&mut self, chat: i64, message: &Message, terms: Terms, window: &mut Window, cx: &mut Context<Self>) {
        let ours = self.letters.is_ours(chat);
        let channel = self.suggest_channel(chat);
        let who = if ours { (message.sender_id, message.sender.clone()) } else { (chat, channel.clone()) };
        let accept = Accepting { chat, message: message.id, terms, at: 0, ours, who, channel };
        self.star_open(Page::Suggest(Box::new(Sheet::Accept(accept))), window, cx);
    }

    pub fn suggest_ask_decline(&mut self, chat: i64, message: &Message, window: &mut Window, cx: &mut Context<Self>) {
        let ours = self.letters.is_ours(chat);
        let who = if ours { message.sender.clone() } else { self.suggest_channel(chat) };
        let reason = self.box_field(t("lng_suggest_decline_reason"), "", window, cx);
        let decline = Declining { chat, message: message.id, ours, who, reason };
        self.star_open(Page::Suggest(Box::new(Sheet::Decline(decline))), window, cx);
    }

    /// The box whose time is chosen in the one over it
    fn suggest_time(&mut self, serial: u64, at: i64) {
        if let Some(Bill { page: Page::Suggest(sheet), .. }) = self.star_bill(serial) {
            match &mut **sheet {
                Sheet::Offer(offer) => offer.at = at,
                Sheet::Accept(accept) => accept.at = at,
                Sheet::Decline(_) => {}
            }
        }
    }

    /// Whether the time in a box cannot be had any more. The nearest one
    /// stands there now, and it takes another press to send that.
    fn suggest_moved(&mut self, serial: u64, at: i64, cx: &mut Context<Self>) -> bool {
        let (limits, now) = (self.suggest_limits(), model::now());
        if limits.keeps(at, now) {
            return false;
        }
        let near = limits.nearest(at, now);
        self.suggest_time(serial, near);
        self.star_tell(serial, moved(near), cx);
        true
    }

    /// ChooseSuggestTimeBox. `then` only gets a time that Telegram takes: in
    /// place of another one the box shows the nearest, and waits once more.
    pub(super) fn suggest_ask_when(&mut self, title: &'static str, at: i64, then: Then, window: &mut Window, cx: &mut Context<Self>) {
        let (limits, now) = (self.suggest_limits(), model::now());
        let first = if at == 0 { now + 86400 } else { limits.nearest(at, now) };
        let chosen = move |this: &mut Self, at: i64, window: &mut Window, cx: &mut Context<Self>| {
            let now = model::now();
            if limits.keeps(at, now) {
                return then(this, at, window, cx);
            }
            this.suggest_ask_when(title, at, then.clone(), window, cx);
            this.when_about(moved(limits.nearest(at, now)), cx);
        };
        self.ask_when_near(title, (first, limits.delay.1), chosen, window, cx);
    }

    fn suggest_ask_time(&mut self, serial: u64, at: i64, title: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let then = move |this: &mut Self, at: i64, _: &mut Window, cx: &mut Context<Self>| {
            this.suggest_time(serial, at);
            cx.notify();
        };
        self.suggest_ask_when(title, at, Rc::new(then), window, cx);
    }

    /// «Edit Time» of a suggested message: other terms, and only the time of them
    pub fn suggest_ask_moment(&mut self, chat: i64, message: i64, terms: Terms, window: &mut Window, cx: &mut Context<Self>) {
        self.suggest.menu = None;
        let then = move |this: &mut Self, at: i64, _: &mut Window, cx: &mut Context<Self>| {
            this.suggest_offer(chat, message, Terms { at, ..terms }, cx);
        };
        self.suggest_ask_when(t("lng_suggest_menu_edit_time"), terms.at, Rc::new(then), window, cx);
    }

    /// Whether the user has what would be paid. If not, it is told or offered
    /// to buy, and nothing is sent.
    fn suggest_afford(&mut self, serial: u64, chat: i64, price: Price, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match price {
            // Stars for the message itself are asked for when it is sent.
            Price::Stars(count) if self.stars.lacks(count) > 0 => {
                let channel = self.suggest_channel(chat);
                self.star_top_up(count, Why::Suggest(channel), window, cx);
                false
            }
            Price::Ton(_) if self.stars.ton.is_some_and(|own| own < price.amount()) => {
                let least = tf("lng_suggest_low_ton_title", &[("amount", &price.amount().text())]);
                self.star_tell(serial, format!("{least}. {}", t("lng_suggest_low_ton_text")), cx);
                false
            }
            _ => true,
        }
    }

    /// The main button of these boxes
    pub fn suggest_press_sheet(&mut self, serial: u64, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        match sheet {
            Sheet::Offer(offer) => self.suggest_offered(serial, offer, window, cx),
            Sheet::Accept(accept) => self.suggest_accept(serial, accept, window, cx),
            Sheet::Decline(decline) => self.suggest_decline(serial, decline, window, cx),
        }
    }

    fn suggest_offered(&mut self, serial: u64, offer: Offering, window: &mut Window, cx: &mut Context<Self>) {
        let limits = self.suggest_limits();
        let Some(price) = offer.price(cx) else {
            return self.star_tell(serial, t("own_star_bad_amount").into(), cx);
        };
        if let Some(text) = limits.refuses(price) {
            return self.star_tell(serial, text, cx);
        }
        if self.suggest_moved(serial, offer.at, cx) {
            return;
        }
        let chat = offer.chat;
        // Whoever runs the channel asks for the sum and does not pay it.
        if !self.letters.is_ours(chat) && !self.suggest_afford(serial, chat, price, window, cx) {
            return;
        }
        let terms = Terms { price, at: offer.at };
        self.star_close(serial, window, cx);
        match offer.goal {
            Goal::Field => {
                self.suggest.draft = Some((chat, terms));
                self.save_draft_later(cx);
                cx.notify();
            }
            Goal::Add(message) | Goal::Change(message) => self.suggest_offer(chat, message, terms, cx),
        }
    }

    /// SendApproval. What was shown in the box is compared with what the
    /// message says now, and only then is it accepted.
    fn suggest_accept(&mut self, serial: u64, accept: Accepting, window: &mut Window, cx: &mut Context<Self>) {
        let Accepting { chat, message, terms, at, .. } = accept;
        if terms.at == 0 && self.suggest_moved(serial, at, cx) {
            return;
        }
        if !accept.ours && !self.suggest_afford(serial, chat, terms.price, window, cx) {
            return;
        }
        // A time that the terms name is chosen already.
        let at = if terms.at == 0 { at } else { 0 };
        let done = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.star_close(serial, window, cx);
            this.star_reread(cx);
        };
        let Some(client) = self.client() else {
            self.suggest_made_decision(&accept, cx);
            return done(self, window, cx);
        };
        let Some(paying) = Paying::of(client, format!("suggested {chat} {message}")) else {
            return self.star_tell(serial, t("own_star_no_answer").into(), cx);
        };
        let request = async move {
            let _paying = paying;
            let enums::Message::Message(now) = functions::get_message(chat, message, client).await.map_err(Some)?;
            let offer = now.suggested_post_info.as_ref().map(super::Offer::read);
            if offer.is_none_or(|offer| !offer.accept || offer.terms != terms) {
                return Err(None);
            }
            // PLACE OF PAYMENT: the post is accepted, and the one who has
            // suggested it, or the user for a change of the channel, pays.
            functions::approve_suggested_post(chat, message, at as i32, client).await.map_err(Some)
        };
        self.star_wait(serial, request, window, cx, move |this, answer: Result<(), Option<types::Error>>, window, cx| {
            let ton = matches!(terms.price, Price::Ton(_));
            match answer {
                Ok(()) => done(this, window, cx),
                Err(None) => {
                    this.star_close(serial, window, cx);
                    this.notify_user(t("own_suggest_changed").into(), cx);
                }
                Err(Some(error)) if ton && verdict(&error, true) == Verdict::Poor => {
                    this.star_tell(serial, t("lng_suggest_low_ton_text").into(), cx)
                }
                Err(Some(error)) => this.star_wrong(serial, &error, window, cx),
            }
        });
    }

    /// SendDecline
    fn suggest_decline(&mut self, serial: u64, decline: Declining, window: &mut Window, cx: &mut Context<Self>) {
        let Declining { chat, message, .. } = decline;
        let comment: String = decline.reason.read(cx).text().trim().chars().take(REASON).collect();
        let Some(client) = self.client() else {
            self.suggest_made_refusal(chat, message, &comment, cx);
            return self.star_close(serial, window, cx);
        };
        // Nor is it declined while the answer about accepting it is on its way.
        let Some(paying) = Paying::of(client, format!("suggested {chat} {message}")) else {
            return self.star_tell(serial, t("own_star_no_answer").into(), cx);
        };
        let request = async move {
            let _paying = paying;
            functions::decline_suggested_post(chat, message, comment, client).await
        };
        self.star_wait(serial, request, window, cx, move |this, answer: Result<(), types::Error>, window, cx| {
            match answer {
                Ok(()) => this.star_close(serial, window, cx),
                Err(error) => this.star_wrong(serial, &error, window, cx),
            }
        });
    }

    // What the boxes look like

    pub fn suggest_box(&self, bill: &Bill, sheet: &Sheet, cx: &mut Context<Self>) -> Div {
        match sheet {
            Sheet::Offer(offer) => self.suggest_offer_box(bill, offer, cx),
            Sheet::Accept(accept) => self.suggest_accept_box(bill, accept, cx),
            Sheet::Decline(decline) => self.suggest_decline_box(bill, decline, cx),
        }
    }

    /// A row with the time and, when one is chosen, the way back to none
    fn suggest_time_row(&self, serial: u64, at: i64, none: &'static str, title: &'static str, cx: &mut Context<Self>) -> Div {
        let value = if at == 0 { none.to_string() } else { time_words(at) };
        let row = div()
            .id("suggest-time")
            .flex_1()
            .min_w_0()
            .h(px(40.))
            .pl(px(24.))
            .pr(px(if at == 0 { 24. } else { 8. }))
            .flex()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(t("lng_suggest_options_date"))
            .child(div().text_color(c("windowActiveTextFg")).child(value))
            .on_click(cx.listener(move |this, _, window, cx| this.suggest_ask_time(serial, at, title, window, cx)));
        let clear = crate::messages::later::small("suggest-any", none, "windowActiveTextFg").pr(px(24.)).on_click(
            cx.listener(move |this, _, _, cx| {
                this.suggest_time(serial, 0);
                cx.notify();
            }),
        );
        div().flex().items_center().child(row).when(at != 0, |el| el.child(clear))
    }

    fn suggest_offer_box(&self, bill: &Bill, offer: &Offering, cx: &mut Context<Self>) -> Div {
        let (serial, limits) = (bill.serial, self.suggest_limits());
        let (ours, change) = (self.letters.is_ours(offer.chat), matches!(offer.goal, Goal::Change(_)));
        let name = t(if change || self.suggest.change.is_some() { "lng_suggest_options_change" } else { "lng_suggest_options_title" });
        let price = offer.price(cx);
        let tab = |ton: bool, key: &'static str| {
            let tab = strip_tab("suggest-kind", ton as u64, offer.ton == ton, 9.).child(t(key));
            tab.on_click(cx.listener(move |this, _: &ClickEvent, window, cx| {
                let Some(Bill { page: Page::Suggest(sheet), told, .. }) = this.star_bill(serial) else { return };
                if let Sheet::Offer(offer) = &mut **sheet {
                    (offer.ton, *told) = (ton, None);
                    let field = if ton { &offer.tons } else { &offer.stars };
                    window.focus(&gpui::Focusable::focus_handle(field, cx), cx);
                }
                cx.notify();
            }))
        };
        let tabs = match ours {
            true => [tab(false, "lng_suggest_options_stars_request"), tab(true, "lng_suggest_options_ton_request")],
            false => [tab(false, "lng_suggest_options_stars_offer"), tab(true, "lng_suggest_options_ton_offer")],
        };
        let (label, input) = match offer.ton {
            true => ("lng_suggest_options_ton_price", &offer.tons),
            false => ("lng_suggest_options_stars_price", &offer.stars),
        };
        let about = match (ours, offer.ton) {
            (true, _) => {
                let none = if offer.ton { Price::Ton(0) } else { Price::Stars(0) };
                let asked = price.filter(|price| *price != Price::Free).unwrap_or(none);
                let (sum, percent) = asked.earned(&limits);
                let key = if offer.ton { "lng_suggest_options_you_get_ton" } else { "lng_suggest_options_you_get_stars" };
                let told = say_sum(key, sum, &[("percent", percent.as_str())]);
                let warning = if offer.ton { String::new() } else { format!("\n\n{}", t("lng_suggest_options_stars_warning")) };
                format!("{told}{warning}")
            }
            (false, true) => t("lng_suggest_options_ton_price_about").into(),
            (false, false) => t("lng_suggest_options_stars_price_about").into(),
        };
        let button = match price {
            _ if change => match price {
                Some(price) if price != Price::Free => format!("{} · {}", t("lng_suggest_options_update"), price.signed()),
                _ => t("lng_suggest_options_update").into(),
            },
            None | Some(Price::Free) => t("lng_suggest_options_offer_free").into(),
            Some(price) => tf("lng_suggest_options_offer", &[("amount", &price.signed())]),
        };
        let sheet = match ours {
            true => self.star_plain(bill, name, cx),
            false => {
                let own = self.stars.ton.filter(|_| offer.ton).map(|own| format!("{GEM} {}", own.text()));
                let own = own.or_else(|| self.stars.own.filter(|_| !offer.ton).map(|own| format!("{STAR} {}", own.text())));
                let own = own.map(|own| format!("{} {own}", t("lng_credits_summary_balance")));
                self.star_plain(bill, name, cx).children(own.map(|own| {
                    div().px(px(24.)).pb(px(6.)).text_size(px(12.)).text_color(c("windowSubTextFg")).child(emoji::text(&own))
                }))
            }
        };
        sheet
            .child(div().px(px(15.)).flex().children(tabs))
            .child(head(t(label)))
            .child(div().px(px(24.)).child(field(input)))
            .child(note(emoji_free(&about)))
            .child(self.suggest_time_row(serial, offer.at, t("lng_suggest_options_date_any"), t("lng_suggest_options_date"), cx))
            .child(note(t("lng_suggest_options_date_about")))
            .child(self.star_button(bill, button, cx))
    }

    fn suggest_accept_box(&self, bill: &Bill, accept: &Accepting, cx: &mut Context<Self>) -> Div {
        let (id, name) = (accept.who.0, accept.who.1.as_str());
        let words = question(accept, &self.suggest_limits());
        let price = accept.terms.price;
        // The sum that the user pays stands on the button.
        let label = match (accept.ours, price) {
            (false, Price::Stars(_) | Price::Ton(_)) => format!("{} · {}", t("lng_suggest_accept_send"), price.signed()),
            _ => t("lng_suggest_accept_send").into(),
        };
        let (now, when) = (t("lng_suggest_options_date_now"), t("lng_suggest_options_date"));
        self.star_sheet(bill, cx)
            .child(div().mt(px(22.)).flex().justify_center().child(avatar(id, name, self.star_photo(id).as_ref(), 80.)))
            .child(title(t("lng_suggest_accept_title")))
            .children(words.split("\n\n").map(|part| centered(emoji::rich(part)).pb(px(8.))))
            .when(accept.terms.at == 0, |el| {
                el.child(self.suggest_time_row(bill.serial, accept.at, now, when, cx))
            })
            .child(self.star_button(bill, label, cx))
    }

    fn suggest_decline_box(&self, bill: &Bill, decline: &Declining, cx: &mut Context<Self>) -> Div {
        let name = format!("**{}**", decline.who);
        let words = match decline.ours {
            true => tf("lng_suggest_decline_text", &[("from", &name)]),
            false => tf("lng_suggest_decline_text_to", &[("channel", &name)]),
        };
        self.star_plain(bill, t("lng_suggest_decline_title"), cx)
            .child(div().px(px(24.)).pb(px(12.)).child(emoji::rich(&words)))
            .child(div().px(px(24.)).child(field(&decline.reason)))
            .child(self.star_button(bill, t("lng_suggest_action_decline"), cx))
    }

    /// What is offered for the message in the field, over it: SuggestOptionsBar
    pub fn suggest_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let chat = self.selected?;
        let (_, terms) = self.suggest.draft.filter(|(of, _)| *of == chat)?;
        let change = self.suggest.change.is_some();
        let name = t(if change { "lng_suggest_options_change" } else { "lng_suggest_bar_title" });
        let words = emoji::text(&super::bar_words(terms));
        let bar = crate::ui::field_bar("chat_input_paid", name, words, None, scale, cx, |this, cx| this.suggest_cancel(cx));
        let open = cx.listener(move |this, _: &ClickEvent, window, cx| this.suggest_ask(chat, Goal::Field, terms, window, cx));
        Some(bar.id("suggest-bar").cursor_pointer().on_click(open).into_any_element())
    }

    /// The menu of «Suggest Changes»
    pub fn suggest_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        use crate::ui::{menu_item, popup};
        let (at, chat, message) = self.suggest.menu?;
        let found = self.message(chat, message)?;
        let terms = found.offer?.terms;
        // CanEditSuggestedMessage
        let words = found.card.is_none() && found.poll.is_none() && found.tasks.is_none() && found.raffle.is_none()
            && found.media.as_ref().is_none_or(|media| {
                !matches!(media.kind, model::MediaKind::Sticker | model::MediaKind::Circle)
            });
        let label = t("lng_suggest_menu_edit_message");
        let text = menu_item("suggest-text", "menu_edit", label, scale);
        let label = t("lng_suggest_menu_edit_price");
        let price = menu_item("suggest-price", "menu_earn", label, scale);
        let label = t("lng_suggest_menu_edit_time");
        let time = menu_item("suggest-moment", "menu_reschedule", label, scale);
        let mut items = Vec::new();
        if words {
            items.push(text.on_click(cx.listener(move |this, _, window, cx| this.suggest_rewrite(chat, message, window, cx))));
        }
        items.push(price.on_click(cx.listener(move |this, _, window, cx| {
            this.suggest_ask(chat, Goal::Change(message), terms, window, cx)
        })));
        items.push(time.on_click(cx.listener(move |this, _, window, cx| {
            this.suggest_ask_moment(chat, message, terms, window, cx)
        })));
        let close = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
            this.suggest.menu = None;
            cx.notify();
        });
        Some(popup(at, items, close))
    }
}

/// The words of a note, which shows nothing bold
fn emoji_free(text: &str) -> String {
    text.replace("**", "")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::suggest::Limits;

    #[test]
    fn the_question_names_the_sum_and_who_pays_it() {
        let limits = Limits { stars: (5, 9), ton: (1, 9), delay: (300, 9), star_part: 850, ton_part: 850 };
        let accept = |ours, price| Accepting {
            chat: -1,
            message: 1,
            terms: Terms { price, at: 0 },
            at: 0,
            ours,
            who: (5, "Лена".into()),
            channel: "Радио 5".into(),
        };
        // The user pays what was offered, and the channel gets it without the commission.
        assert!(question(&accept(false, Price::Stars(100)), &limits).contains("**100 "));
        assert!(question(&accept(true, Price::Stars(100)), &limits).contains("**85 "));
        let ton = question(&accept(true, Price::Ton(150)), &limits);
        assert!(ton.contains("**1,275 ") && ton.contains("**Радио 5**"), "{ton}");
        assert!(!question(&accept(false, Price::Free), &limits).contains("\n\n"));
    }
}
