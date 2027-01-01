//! Chats where a message costs stars: the question before it goes, and the
//! other way round, letting somebody write to the user for free. Nothing is
//! sent for stars that the user has not agreed to.
//! history_item_helpers.cpp ShowSendPaidConfirm, window_peer_menu.cpp
//! PeerMenuConfirmToggleFee, history_view_contact_status.cpp PaysStatus

use super::{
    Amount, GEM, STAR,
    sheet::{Bill, Page, Spend, What, big_button, centered},
};
use crate::{
    kit::{
        boxes::checkbox,
        emoji,
        lang::{say, t, tf, tn},
        theme::c,
    },
    messages::reactions::pixels,
    telegram::{events::Scene, model::exact, td::CHANNELS},
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use std::{collections::HashMap, rc::Rc};
use tdlib_rs::{
    enums::{
        self, CanSendMessageToUserResult, GiftResalePrice, MessageContent as Content, MessageSendingState,
        SuggestedPostPrice, SuggestedPostRefundReason,
    },
    functions, types,
};

type Again = Rc<dyn Fn(&mut Rustgram, &mut Window, &mut Context<Rustgram>)>;

/// Messages that wait for the answer whether they may cost something
#[derive(Clone)]
pub struct Asked {
    /// The chats that want stars, and how many for every message
    pub chats: Vec<(i64, i64)>,
    /// As many as go to each of them
    count: usize,
    /// Not to ask in this chat again, unless the price grows
    always: bool,
    /// Sends them
    again: Again,
}

/// Somebody who pays for every message to the user, or to a channel of the user
#[derive(Clone)]
pub struct Fee {
    pub who: Payer,
    name: String,
    /// How much has been got already, and whether it is given back
    got: i64,
    back: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Payer {
    Person(i64),
    /// A reader in the direct messages of a channel: the chat and the topic
    Talk(i64, i64),
}

/// Everything together: `None` when it cannot be counted
fn sum(chats: &[(i64, i64)], count: usize) -> Option<i64> {
    chats.iter().try_fold(0i64, |sum, (_, price)| sum.checked_add(super::amount::total(*price, count)?))
}

/// The chats whose price the user has not agreed to yet
fn unasked(chats: &[(i64, i64)], agreed: impl Fn(i64) -> i64) -> Vec<(i64, i64)> {
    chats.iter().copied().filter(|(chat, price)| *price > agreed(*chat)).collect()
}

impl super::State {
    /// What TDLib tells about everybody: whether messages to a chat may cost
    /// something. How much this user pays is asked for when it matters.
    pub fn note_price(&mut self, chat: i64, price: i64) {
        if self.prices.insert(chat, price) != Some(price) {
            self.fees.remove(&chat);
        }
    }

    /// What one message costs in a chat. Nothing if it is not known.
    pub fn fee(&self, chat: i64) -> Option<i64> {
        let free = self.prices.get(&chat).is_none_or(|price| *price == 0);
        self.fees.get(&chat).copied().or(free.then_some(0))
    }

    /// How much the user has agreed to pay for a message in a chat
    pub fn agreed(&self, chat: i64) -> i64 {
        let ever = |all: &HashMap<i64, i64>| all.get(&chat).copied().unwrap_or(0);
        let price = self.fee(chat).unwrap_or(0);
        // An agreement is about the price that was shown, not about a higher one.
        if price <= ever(&self.once).max(ever(&self.always)) { price } else { 0 }
    }
}

impl Rustgram {
    /// Whether messages may go to these chats now. When they cost stars that
    /// the user has not agreed to pay, the question opens instead, and `again`
    /// sends them after its button is pressed.
    pub fn star_may_send(
        &mut self,
        chats: &[i64],
        count: usize,
        cx: &mut Context<Self>,
        again: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) -> bool {
        // Whatever was chosen for this one message is still so when it goes.
        let how = self.how;
        let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            let now = std::mem::replace(&mut this.how, how);
            again(this, window, cx);
            this.how = now;
        };
        let unknown: Vec<_> = chats.iter().copied().filter(|chat| self.stars.fee(*chat).is_none()).collect();
        if !unknown.is_empty() {
            self.star_learn_fees(unknown, cx, again);
            return false;
        }
        let paid: Vec<_> = chats.iter().map(|chat| (*chat, self.stars.fee(*chat).unwrap_or(0))).collect();
        let paid: Vec<_> = paid.into_iter().filter(|(_, price)| *price > 0).collect();
        // The balance may be below zero, and that is nothing to these chats.
        if paid.is_empty() {
            return true;
        }
        let stars = &self.stars;
        if unasked(&paid, |chat| stars.agreed(chat)).is_empty() {
            let once = count <= stars.once_of && paid.iter().all(|(chat, _)| stars.once.contains_key(chat));
            // An old agreement does not help when there is nothing to pay with.
            if once || sum(&paid, count).is_some_and(|price| stars.lacks(price) == 0) {
                return true;
            }
        }
        let asked = Asked { chats: paid, count, always: false, again: Rc::new(again) };
        self.star_with_window(cx, move |this, window, cx| this.star_ask_messages(asked, window, cx));
        false
    }

    /// Asks Telegram how much this user pays, and then tries once more.
    fn star_learn_fees(
        &mut self,
        chats: Vec<i64>,
        cx: &mut Context<Self>,
        again: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let client = self.client();
        cx.spawn(async move |this, cx| {
            let mut found = Vec::new();
            for chat in chats {
                let fee = match client {
                    None => None,
                    Some(client) if chat > 0 => {
                        match functions::can_send_message_to_user(chat, false, client).await {
                            Ok(CanSendMessageToUserResult::UserHasPaidMessages(paid)) => {
                                Some(paid.outgoing_paid_message_star_count)
                            }
                            // Whatever else is wrong, sending will say it.
                            Ok(_) => Some(0),
                            Err(_) => None,
                        }
                    }
                    Some(client) => functions::get_supergroup_full_info(CHANNELS - chat, client).await.ok().map(
                        |enums::SupergroupFullInfo::SupergroupFullInfo(full)| full.outgoing_paid_message_star_count,
                    ),
                };
                found.push((chat, fee));
            }
            let _ = this.update(cx, |this, cx| {
                for (chat, fee) in found {
                    // If nobody has answered, the price for everybody is asked about.
                    let fee = fee.or_else(|| this.stars.prices.get(&chat).copied()).unwrap_or(0);
                    this.stars.fees.insert(chat, fee);
                }
                this.star_with_window(cx, move |this, window, cx| again(this, window, cx));
            });
        })
        .detach();
    }

    fn star_ask_messages(&mut self, asked: Asked, window: &mut Window, cx: &mut Context<Self>) {
        let Some(price) = sum(&asked.chats, asked.count) else {
            return self.notify_user(t("own_star_bad_amount").into(), cx);
        };
        let first = asked.chats[0];
        let name = self.chat_name(first.0);
        let bold = format!("**{name}**");
        let many = asked.chats.len() as i64;
        let who = match asked.chats[..] {
            [(_, price)] => tn("lng_payment_confirm_text", price, &[("name", &bold)]),
            _ if asked.chats.iter().all(|(chat, _)| *chat > 0) => tn("lng_payment_confirm_users", many, &[]),
            _ => tn("lng_payment_confirm_chats", many, &[]),
        };
        let messages = asked.count as i64 * many;
        let amount = tn("lng_payment_confirm_amount", price, &[]);
        let sure = tn("lng_payment_confirm_sure", messages, &[("amount", &amount)]);
        let spend = Spend {
            to: (first.0, name),
            title: t("lng_payment_confirm_title").into(),
            words: format!("{who} {sure}"),
            price,
            action: Some(tn("lng_payment_confirm_button", messages, &[])),
            what: What::Messages(asked),
        };
        self.star_open(Page::Spend(spend), window, cx);
        self.star_reread(cx);
    }

    /// The box with the price was agreed to. Only what is sent right here goes
    /// for it, and only for the price that was shown.
    pub fn star_messages_agreed(&mut self, asked: Asked, window: &mut Window, cx: &mut Context<Self>) {
        if asked.always {
            self.stars.always.extend(asked.chats.iter().copied());
        }
        if self.client().is_none() {
            let price = sum(&asked.chats, asked.count).unwrap_or(0);
            self.stars.own = Some(self.stars.balance() - Amount::whole(price));
        }
        (self.stars.once, self.stars.once_of) = (asked.chats.iter().copied().collect(), asked.count);
        // PLACE OF PAYMENT: the messages go with `paid_message_star_count`
        (asked.again)(self, window, cx);
        self.stars.once.clear();
    }

    /// The mark not to ask again, for one chat only
    pub fn star_always(&self, bill: &Bill, asked: &Asked, cx: &mut Context<Self>) -> Option<Div> {
        let serial = bill.serial;
        let mark = checkbox("star-always", t("lng_payment_confirm_dont_ask").into(), asked.always, pixels());
        let mark = mark.on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Bill { page: Page::Spend(Spend { what: What::Messages(asked), .. }), .. }) =
                this.star_bill(serial)
            {
                asked.always = !asked.always;
                cx.notify();
            }
        }));
        (asked.chats.len() == 1).then(|| div().flex().justify_center().child(mark))
    }

    /// Sends a message that Telegram has not taken once more. If it wants
    /// stars for it now, that is asked first.
    pub fn star_resend(&mut self, client: i32, chat: i64, message: i64, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let wants = match functions::get_message(chat, message, client).await {
                Ok(enums::Message::Message(found)) => match found.sending_state {
                    Some(MessageSendingState::Failed(failed)) => failed.required_paid_message_star_count,
                    _ => 0,
                },
                Err(_) => 0,
            };
            let _ = this.update(cx, |this, cx| {
                if wants > 0 {
                    this.stars.prices.insert(chat, wants);
                    this.stars.fees.insert(chat, wants);
                }
                this.star_resend_for(chat, message, wants > 0, cx);
            });
        })
        .detach();
    }

    fn star_resend_for(&mut self, chat: i64, message: i64, paid: bool, cx: &mut Context<Self>) {
        let again = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            this.star_resend_for(chat, message, paid, cx)
        };
        if paid && !self.star_may_send(&[chat], 1, cx, again) {
            return;
        }
        let Some(client) = self.client() else { return };
        let price = if paid { self.stars.agreed(chat) } else { 0 };
        cx.spawn(async move |this, cx| {
            // PLACE OF PAYMENT: a message that was not sent, for the agreed price
            let done = functions::resend_messages(chat, vec![message], None, price, client).await;
            if let Err(error) = done {
                let _ = this.update(cx, |this, cx| this.tell_not_sent(chat, &error, cx));
            }
        })
        .detach();
    }

    /// What the empty field says in a chat where a message costs something
    pub fn star_field_hint(&self, chat: i64) -> Option<gpui::SharedString> {
        let price = self.stars.fee(chat).or(self.stars.prices.get(&chat).copied()).filter(|price| *price > 0)?;
        Some(tn("lng_message_stars_ph", price, &[]).into())
    }

    // Those who pay the user

    fn star_payer(&self) -> Option<(Payer, String, i64)> {
        let chat = self.selected?;
        match &self.thread {
            None => {
                let peer = self.chat(chat)?.peer;
                let price = self.stars.payers.get(&peer).copied().filter(|price| *price > 0)?;
                Some((Payer::Person(peer), self.chat_name(peer), price))
            }
            Some(thread) if thread.direct && self.letters.is_ours(chat) => {
                let price = self.stars.prices.get(&chat).copied().filter(|price| *price > 0)?;
                let free = self.stars.free_talks.contains(&(chat, thread.root));
                (!free).then_some((Payer::Talk(chat, thread.root), self.open_talk()?, price))
            }
            Some(_) => None,
        }
    }

    /// PaysStatus: over the chat with somebody who pays for every message
    pub fn star_fee_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let (who, name, price) = self.star_payer()?;
        let cost = format!("{STAR} {price}");
        let words = tf("lng_payment_bar_text", &[("name", &name), ("cost", &cost)]);
        let button = div()
            .id("star-fee")
            .px(px(14.))
            .h(px(28.))
            .rounded(px(6.))
            .flex()
            .flex_none()
            .items_center()
            .cursor_pointer()
            .text_color(c("windowActiveTextFg"))
            .hover(|s| s.bg(c("windowBgOver")))
            .child(t("lng_payment_bar_button"))
            .on_click(cx.listener(move |this, _, window, cx| this.star_ask_fee(who, name.clone(), window, cx)));
        Some(
            div()
                .flex_none()
                .h(px(crate::messages::pinned::HEIGHT))
                .px(px(14.))
                .flex()
                .items_center()
                .gap(px(8.))
                .bg(c("topBarBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(div().flex_1().min_w_0().line_clamp(2).line_height(px(17.)).child(emoji::text(&words)))
                .child(button),
        )
    }

    fn star_ask_fee(&mut self, who: Payer, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let serial = self.star_open(Page::Fee(Fee { who, name, got: 0, back: false }), window, cx);
        let Some(client) = self.client() else {
            if let Some(Bill { page: Page::Fee(fee), .. }) = self.star_bill(serial) {
                fee.got = 120;
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let got = match who {
                Payer::Person(user) => functions::get_paid_message_revenue(user, client).await,
                Payer::Talk(chat, topic) => {
                    functions::get_direct_messages_chat_topic_revenue(chat, topic, client).await
                }
            };
            let Ok(enums::StarCount::StarCount(got)) = got else { return };
            let _ = this.update(cx, |this, cx| {
                if let Some(Bill { page: Page::Fee(fee), .. }) = this.star_bill(serial) {
                    fee.got = got.star_count;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn fee_box(&self, bill: &Bill, fee: &Fee, cx: &mut Context<Self>) -> Div {
        let (serial, busy) = (bill.serial, bill.busy.is_some());
        let words = tf("lng_payment_refund_text", &[("name", &format!("**{}**", fee.name))]);
        let also = tn("lng_payment_refund_also", fee.got, &[]);
        let also = checkbox("star-refund", also, fee.back, pixels()).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(Bill { page: Page::Fee(fee), busy: None, .. }) = this.star_bill(serial) {
                fee.back = !fee.back;
                cx.notify();
            }
        }));
        self.star_plain(bill, t("lng_payment_refund_title"), cx)
            .child(centered(emoji::rich(&words)))
            .when(fee.got > 0, |el| el.child(div().mt(px(8.)).flex().justify_center().child(also)))
            .child(
                div().px(px(22.)).pt(px(16.)).pb(px(10.)).children(self.star_told(bill)).child(
                    big_button("star-ok", t("lng_payment_refund_confirm"), busy)
                        .on_click(cx.listener(move |this, _, window, cx| this.star_press(serial, window, cx))),
                ),
            )
    }

    /// Lets somebody write for free, and may give back what was got.
    pub fn star_drop_fee(&mut self, serial: u64, fee: Fee, window: &mut Window, cx: &mut Context<Self>) {
        let back = fee.back && fee.got > 0;
        let done = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            match fee.who {
                Payer::Person(user) => drop(this.stars.payers.remove(&user)),
                Payer::Talk(chat, topic) => drop(this.stars.free_talks.insert((chat, topic))),
            }
            this.star_close(serial, window, cx);
        };
        let Some(client) = self.client() else { return done(self, window, cx) };
        let request = async move {
            // PLACE OF PAYMENT: with `back` the stars that were got go back
            match fee.who {
                Payer::Person(user) => functions::allow_unpaid_messages_from_user(user, back, client).await,
                Payer::Talk(chat, topic) => {
                    functions::toggle_direct_messages_chat_topic_can_send_unpaid_messages(chat, topic, true, back, client)
                        .await
                }
            }
        };
        self.star_wait(serial, request, window, cx, move |this, answer: Result<(), types::Error>, window, cx| {
            match answer {
                Ok(()) => done(this, window, cx),
                Err(error) => this.star_wrong(serial, &error, window, cx),
            }
        });
    }
}

fn worth(price: &GiftResalePrice) -> String {
    match price {
        GiftResalePrice::Star(price) => format!("{} {STAR}", price.star_count),
        GiftResalePrice::Ton(price) => format!("{} {GEM}", Amount::nanos(price.toncoin_cent_count.saturating_mul(10_000_000)).text()),
    }
}

/// What Telegram tells in the middle of a chat about stars and Toncoins
pub fn line(content: &Content, scene: &Scene) -> Option<String> {
    let (out, from) = (scene.out, scene.name);
    let plain = |text: String| text.replace("**", "");
    Some(match content {
        Content::MessagePaidMessagesRefunded(m) if out => {
            say("own_star_messages_refunded", &[("total", &format!("{} {STAR}", m.star_count))])
        }
        Content::MessagePaidMessagesRefunded(m) => {
            tn("lng_action_paid_message_refund", m.star_count, &[("from", from)])
        }
        Content::MessagePaidMessagePriceChanged(m) => match m.paid_message_star_count {
            0 => t("lng_action_message_price_free").into(),
            price => tn("lng_action_message_price_paid", price, &[]),
        },
        Content::MessageDirectMessagePriceChanged(m) => match (m.is_enabled, m.paid_message_star_count) {
            (false, _) => t("lng_action_direct_messages_disabled").into(),
            (true, 0) => t("lng_action_direct_messages_enabled").into(),
            (true, price) => tn("lng_action_direct_messages_paid", price, &[]),
        },
        Content::MessageSuggestedPostApproved(m) => {
            let when = exact(m.send_date.into());
            let agreed = tf("lng_suggest_action_agree_date", &[("channel", from), ("date", &when)]);
            plain(format!("{}\n{agreed}", t("lng_suggest_action_agreement")))
        }
        Content::MessageSuggestedPostApprovalFailed(m) => plain(
            t(match (&m.price, out) {
                (SuggestedPostPrice::Star(_), true) => "lng_suggest_action_his_not_enough_stars",
                (SuggestedPostPrice::Star(_), false) => "lng_suggest_action_your_not_enough_stars",
                (SuggestedPostPrice::Ton(_), true) => "lng_suggest_action_his_not_enough_ton",
                (SuggestedPostPrice::Ton(_), false) => "lng_suggest_action_your_not_enough_ton",
            })
            .into(),
        ),
        Content::MessageSuggestedPostDeclined(m) if m.comment.is_empty() => {
            tf("lng_suggest_action_declined", &[("from", from)])
        }
        Content::MessageSuggestedPostDeclined(m) => {
            format!("{}\n«{}»", tf("lng_suggest_action_declined_reason", &[("from", from)]), m.comment)
        }
        Content::MessageSuggestedPostPaid(m) if m.ton_amount != 0 => {
            format!("{from}: +{} {GEM}", Amount::nanos(m.ton_amount).text())
        }
        Content::MessageSuggestedPostPaid(m) => {
            tn("lng_action_suggest_success_stars", m.star_amount.star_count, &[("from", from)])
        }
        Content::MessageSuggestedPostRefunded(m) => match m.reason {
            SuggestedPostRefundReason::PostDeleted => t("lng_action_suggest_refund_admin").into(),
            SuggestedPostRefundReason::PaymentRefunded => t("lng_action_suggest_refund_user").into(),
        },
        Content::MessageGiftedTon(m) => {
            let amount = format!("{} {GEM}", Amount::nanos(m.ton_amount).text());
            say("own_a_gift_for", &[("value", &from), ("value2", &amount)])
        }
        Content::MessageGiveawayPrizeStars(m) => {
            let amount = tn("lng_prize_credits_amount", m.star_count, &[]);
            tf("lng_prize_credits", &[("amount", &amount)])
        }
        Content::MessageRefundedUpgradedGift(_) => t("lng_action_gift_refunded").into(),
        Content::MessageUpgradedGiftPurchaseOffer(m) => {
            let gift = format!("{} #{}", m.gift.title, m.gift.number);
            let cost = worth(&m.price);
            match out {
                true => tf("lng_action_gift_offer_you", &[("cost", &cost), ("name", &gift)]),
                false => format!("{gift}\n{}", tf("lng_action_gift_offer_incoming", &[("amount", &cost)])),
            }
        }
        Content::MessageUpgradedGiftPurchaseOfferRejected(m) => {
            let gift = format!("{} #{}", m.gift.title, m.gift.number);
            let cost = worth(&m.price);
            match (m.was_expired, out) {
                (true, true) => t("lng_action_gift_offer_state_expired").into(),
                (false, true) => t("lng_action_gift_offer_state_rejected").into(),
                (true, false) => tf("lng_action_gift_offer_expired_your", &[("name", &gift), ("cost", &cost)]),
                (false, false) => {
                    tf("lng_action_gift_offer_declined", &[("user", from), ("name", &gift), ("cost", &cost)])
                }
            }
        }
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stars::State;

    #[test]
    fn a_price_is_agreed_to_only_as_it_was_shown() {
        let mut stars = State::default();
        assert_eq!(stars.fee(-7), Some(0));
        stars.note_price(-7, 5);
        assert_eq!((stars.fee(-7), stars.agreed(-7)), (None, 0));
        stars.fees.insert(-7, 5);
        stars.once.insert(-7, 5);
        assert_eq!((stars.fee(-7), stars.agreed(-7)), (Some(5), 5));
        stars.once.clear();
        assert_eq!(stars.agreed(-7), 0);
        // What was agreed to for good is not a higher price.
        stars.always.insert(-7, 5);
        assert_eq!(stars.agreed(-7), 5);
        stars.note_price(-7, 5);
        assert_eq!(stars.agreed(-7), 5);
        stars.note_price(-7, 6);
        stars.fees.insert(-7, 6);
        assert_eq!(stars.agreed(-7), 0);
        // An administrator pays nothing.
        stars.fees.insert(-7, 0);
        assert_eq!((stars.fee(-7), stars.agreed(-7)), (Some(0), 0));
    }

    #[test]
    fn the_sum_counts_every_chat_and_message() {
        assert_eq!(sum(&[(1, 5), (2, 100)], 3), Some(315));
        assert_eq!(sum(&[(1, i64::MAX)], 2), None);
        assert_eq!(sum(&[(1, i64::MAX), (2, 1)], 1), None);
        assert_eq!(unasked(&[(1, 5), (2, 100)], |chat| if chat == 1 { 5 } else { 99 }), [(2, 100)]);
    }
}
