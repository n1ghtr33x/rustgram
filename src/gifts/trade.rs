//! A collectible gift gets another owner: it is transferred, put on sale,
//! bought, or somebody offers a price for it. transfer_gift_box.cpp and
//! UniqueGiftSellBox of star_gift_box.cpp.

use super::{
    Page,
    deal::{Act, Ask, Own, Sum, resale},
    name,
    shop::For,
    view::{View, unique},
    words::{cents, worth},
};
use crate::{
    kit::{
        boxes::checkbox,
        emoji,
        field::field,
        input::TextInput,
        lang::{t, tf, tn},
        theme::c,
    },
    messages::reactions::pixels,
    stars::{Amount, GEM, STAR, amount::grouped, sheet::Bill},
    telegram::model::now,
    ui::Rustgram,
};
use gpui::{Context, Div, Entity, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{GiftPurchaseOfferState, MessageContent, OptionValue, UserFullInfo},
    functions, types,
};

/// What Telegram lets a gift be sold for, and how much of every thousand the
/// seller gets
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Terms {
    stars: (i64, i64),
    cents: (i64, i64),
    shares: (i64, i64),
    /// Cents for a thousand stars, and dollars for a million Toncoins
    rates: (i64, i64),
}

/// Where Telegram does not tell: the defaults of main_app_config.cpp
/// and, for the rates, of OptionManager of TDLib
const USUAL: Terms = Terms { stars: (125, 35_000), cents: (25, 100_000_000), shares: (800, 800), rates: (1_410, 3_000_000) };

/// For how long an offer can last, in hours
const SPANS: [i32; 6] = [6, 12, 24, 36, 48, 72];

/// A price is written: for an own gift, or for that of somebody else
#[derive(Clone)]
pub struct Price {
    /// Which of the own gifts it is; empty where another's is wanted
    id: String,
    gift: types::UpgradedGift,
    /// Whoever has it
    owner: i64,
    pub field: Entity<TextInput>,
    ton: bool,
    /// In hours
    lasts: i32,
    /// What the owner wants for a message
    fee: i64,
    terms: Terms,
}

impl Terms {
    async fn read(client: i32) -> Self {
        let number = async |name: &str, usual: i64| match functions::get_option(name.into(), client).await {
            Ok(OptionValue::Integer(number)) => number.value,
            _ => usual,
        };
        Self {
            stars: (
                number("gift_resale_star_count_min", USUAL.stars.0).await,
                number("gift_resale_star_count_max", USUAL.stars.1).await,
            ),
            cents: (
                number("gift_resale_toncoin_cent_count_min", USUAL.cents.0).await,
                number("gift_resale_toncoin_cent_count_max", USUAL.cents.1).await,
            ),
            shares: (
                number("gift_resale_star_earnings_per_mille", USUAL.shares.0).await,
                number("gift_resale_toncoin_earnings_per_mille", USUAL.shares.1).await,
            ),
            // starsSellRate and currencySellRate
            rates: (
                number("usd_to_thousand_star_rate", USUAL.rates.0).await,
                number("million_toncoin_to_usd_rate", USUAL.rates.1).await,
            ),
        }
    }

    /// What is left of a sum when Telegram has taken its part: whole stars, or
    /// billionths of a Toncoin
    fn left(&self, sum: Sum) -> i64 {
        let left = match sum {
            Sum::Free => 0,
            Sum::Stars(count) => i128::from(count.max(0)) * i128::from(self.shares.0.max(0)) / 1000,
            // A hundredth of a Toncoin is ten millions of its billionths.
            Sum::Ton(count) => i128::from(count.max(0)) * 10_000 * i128::from(self.shares.1.max(0)),
        };
        i64::try_from(left).unwrap_or(i64::MAX)
    }

    pub fn kept(&self, sum: Sum) -> String {
        match sum {
            Sum::Free => String::new(),
            Sum::Stars(_) => format!("{} {STAR}", grouped(self.left(sum) as u128)),
            Sum::Ton(_) => format!("{} {GEM}", Amount::nanos(self.left(sum)).text()),
        }
    }

    /// By how many percent what is left of a sum is worth more than `cents`,
    /// and whether that is far too little: ShowGiftSaleAcceptBox. Nothing for
    /// less than one percent, and where Telegram does not know what the gift
    /// is worth.
    fn against(&self, sum: Sum, cents: i64) -> Option<(i128, bool)> {
        // Both are multiplied by `unit`, so nothing is rounded here.
        let (rate, unit) = match sum {
            Sum::Free => return None,
            Sum::Stars(_) => (self.rates.0, 1_000),
            Sum::Ton(_) => (self.rates.1, 10_000_000_000_000),
        };
        let worth = i128::from(cents) * unit;
        let offered = i128::from(self.left(sum)) * i128::from(rate.min(1_000_000_000));
        let more = (offered - worth) * 100;
        if worth <= 0 || rate <= 0 || more.abs() < worth {
            return None;
        }
        let percent = (more.abs() * 2 + worth) / (worth * 2);
        Some((if more < 0 { -percent } else { percent }, more <= -10 * worth))
    }

    /// What is wrong with a sum
    fn fault(&self, sum: Option<Sum>, ton: bool) -> Option<String> {
        let least = || match ton {
            true => {
                let whole = (self.cents.0.max(0) + 99) / 100;
                let text = tn("lng_gift_sell_min_price_ton", whole, &[]);
                text.replacen(&whole.to_string(), &cents(self.cents.0).text(), 1)
            }
            false => tn("lng_gift_sell_min_price", self.stars.0, &[]),
        };
        let (count, (min, max)) = match sum {
            Some(Sum::Stars(count)) => (count, self.stars),
            Some(Sum::Ton(count)) => (count, self.cents),
            _ => return Some(least()),
        };
        if count > max {
            let most = if ton { Sum::Ton(max) } else { Sum::Stars(max) };
            return Some(tf("lng_gift_sell_max_price", &[("amount", &most.text().unwrap_or_default())]));
        }
        (count < min).then(least)
    }
}

/// The sum that was written. Toncoins have two digits after the point at the
/// most; anything else is no sum rather than another one.
pub(super) fn typed(text: &str, ton: bool) -> Option<Sum> {
    let text: String = text.chars().filter(|letter| !letter.is_whitespace()).collect();
    let digits = |part: &str| part.chars().all(|letter| letter.is_ascii_digit());
    let (whole, rest) = match text.split_once(['.', ',']) {
        Some((whole, rest)) => (whole, rest),
        None => (text.as_str(), ""),
    };
    if whole.is_empty() || !digits(whole) || !digits(rest) {
        return None;
    }
    let whole: i64 = whole.parse().ok()?;
    if !ton {
        return (!text.contains(['.', ','])).then_some(Sum::Stars(whole));
    }
    if rest.len() > 2 {
        return None;
    }
    let rest: i64 = format!("{rest:0<2}").parse().ok()?;
    Some(Sum::Ton(whole.checked_mul(100)?.checked_add(rest)?))
}

/// How long it is until something is allowed
fn wait(seconds: i64) -> String {
    match seconds.max(0) {
        long @ 86_400.. => tn("lng_days", (long + 86_399) / 86_400, &[]),
        short => tn("lng_hours", ((short + 3_599) / 3_600).max(1), &[]),
    }
}

/// What a message with an offer says about it, and whether the user may answer
pub fn offer(told: &types::MessageUpgradedGiftPurchaseOffer, out: bool, now: i64) -> (String, bool) {
    let left = i64::from(told.expiration_date) - now;
    match told.state {
        GiftPurchaseOfferState::Accepted => (t("lng_action_gift_offer_state_accepted").into(), false),
        GiftPurchaseOfferState::Rejected => (t("lng_action_gift_offer_state_rejected").into(), false),
        GiftPurchaseOfferState::Pending if left <= 0 => (t("lng_action_gift_offer_state_expired").into(), false),
        GiftPurchaseOfferState::Pending => {
            let (hours, minutes) = (left / 3600, left % 3600 / 60);
            let parts = [("hours", hours.to_string()), ("minutes", minutes.max(1).to_string())];
            let parts = parts.each_ref().map(|(name, value)| (*name, value.as_str()));
            let time = match (hours, minutes) {
                (0, _) => tf("lng_action_gift_offer_time_small", &parts),
                (_, 0) | (10.., _) => tf("lng_action_gift_offer_time_large", &parts),
                _ => tf("lng_action_gift_offer_time_medium", &parts),
            };
            (tf("lng_action_gift_offer_state_expires", &[("time", &time)]), !out)
        }
    }
}

/// Why an offer cannot be answered any more, if it cannot. `found` is what the
/// message has now, and `shown` is what the box has asked about.
pub fn over(found: Option<&MessageContent>, shown: &types::MessageUpgradedGiftPurchaseOffer, now: i64) -> Option<String> {
    match found {
        Some(MessageContent::MessageUpgradedGiftPurchaseOffer(told))
            if (told.gift.id, &told.price, told.expiration_date) == (shown.gift.id, &shown.price, shown.expiration_date) =>
        {
            let (words, may) = offer(told, false, now);
            (!may).then_some(words)
        }
        _ => Some(t("own_star_stale").into()),
    }
}

/// ShowBuyResaleGiftBox: before a gift of the market is bought, for `user` or,
/// without a name, for oneself
pub fn ask_buy(gift: &types::UpgradedGift, price: Sum, to: i64, user: Option<&str>) -> Ask {
    let (called, cost) = (name(gift), price.text().unwrap_or_default());
    let parts = [("name", format!("**{called}**")), ("user", format!("**{}**", user.unwrap_or_default())), ("price", cost.clone())];
    let parts = parts.each_ref().map(|(key, value)| (*key, value.as_str()));
    let done = match user {
        None => tf("lng_gift_sent_resale_done_self", &[("gift", &called)]),
        Some(user) => tf("lng_gift_sent_resale_done", &[("user", user)]),
    };
    Ask {
        face: if user.is_some() { to } else { 0 },
        title: tf("lng_gift_buy_resale_button", &[("cost", &cost)]),
        words: tf(if user.is_some() { "lng_gift_buy_resale_confirm" } else { "lng_gift_buy_resale_confirm_self" }, &parts),
        button: tf("lng_gift_buy_resale_button", &[("cost", &cost)]),
        price,
        act: Act::Buy { gift: Box::new(gift.clone()), to },
        done: format!("{}\n{done}", t("lng_gift_sent_title")),
        note: None,
    }
}

/// What the button of an offer says: the stars for the message go with it
fn offered(sum: Sum, fee: i64) -> String {
    let all = if let Sum::Stars(count) = sum { Sum::Stars(count.saturating_add(fee)) } else { sum };
    tf("lng_payments_pay_amount", &[("amount", &all.text().unwrap_or_default())])
}

impl Rustgram {
    /// Reads what Telegram takes from a sale, and then does something with it.
    fn gift_with_terms(
        &mut self,
        owner: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, Terms, i64, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let person = owner > 0 && owner != self.me;
        let Some(client) = self.client() else { return then(self, USUAL, if person { 10 } else { 0 }, window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let terms = Terms::read(client).await;
            let fee = match person {
                true => functions::get_user_full_info(owner, client)
                    .await
                    .map(|UserFullInfo::UserFullInfo(full)| full.outgoing_paid_message_star_count),
                false => Ok(0),
            };
            let _ = this.update_in(cx, |this, window, cx| match fee {
                Ok(fee) => then(this, terms, fee, window, cx),
                // Without it nobody would know what an offer costs.
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    /// Whether something is still locked for some time, which is told
    fn gift_early(&mut self, until: i32, words: &str, cx: &mut Context<Self>) -> bool {
        let left = i64::from(until) - now();
        if left > 0 {
            let words = tf(words, &[("duration", &wait(left))]);
            self.notify_user(format!("{}\n{words}", t("lng_gift_resale_transfer_early_title")), cx);
        }
        left > 0
    }

    // Transferring

    pub(super) fn gift_transfer(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) {
        if !self.gift_early(view.gift.next_transfer_date, "lng_gift_transfer_early", cx) {
            self.gift_choose(For::Transfer(Box::new(view.gift.clone())), window, cx);
        }
    }

    /// ShowTransferToBox: the last question, with the price
    pub(super) fn gift_transfer_to(&mut self, gift: &types::ReceivedGift, to: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(unique) = unique(gift) else { return };
        let (called, recipient) = (name(unique), self.gift_peer_name(to));
        let price = match gift.transfer_star_count {
            0 => Sum::Free,
            count => Sum::Stars(count),
        };
        let bold = |text: &str| format!("**{text}**");
        let parts = [("name", bold(&called)), ("recipient", bold(&recipient)), ("price", price.text().unwrap_or_default())];
        let parts = parts.each_ref().map(|(key, value)| (*key, value.as_str()));
        let (words, button) = match price {
            Sum::Free => (tf("lng_gift_transfer_sure", &parts), t("lng_gift_transfer_button").to_string()),
            _ => (tf("lng_gift_transfer_sure_for", &parts), tf("lng_gift_transfer_button_for", &parts)),
        };
        let about = tf("lng_gift_transferred_about", &[("name", &called), ("recipient", &recipient)]);
        let ask = Ask {
            face: to,
            title: tf("lng_gift_transfer_title", &[("name", &called)]),
            words,
            button,
            price,
            act: Act::Transfer { gift: Own::of(gift), to },
            done: format!("{}\n{about}", t("lng_gift_transferred_title")),
            note: None,
        };
        self.gift_ask(ask, window, cx);
    }

    // Buying

    /// Asks before a gift of the market is bought, for the user or for a friend.
    pub(super) fn gift_buy(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) {
        let Some((gift, price)) = unique(&view.gift).and_then(|gift| Some((gift, resale(gift)?))) else { return };
        let to = if view.to == 0 { self.me } else { view.to };
        let user = (to != self.me).then(|| self.gift_peer_name(to));
        let ask = ask_buy(gift, price, to, user.as_deref());
        self.gift_ask(ask, window, cx);
    }

    // The look of a chat

    /// SetThemeFromUniqueGift: a gift is the theme of one chat at a time.
    pub fn gift_theme_to(&mut self, serial: u64, gift: types::UpgradedGift, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let used = gift.used_theme_chat_id;
        let ask = Ask {
            face: 0,
            title: t("lng_gift_transfer_set_theme").trim_end_matches(['.', '\u{2026}']).into(),
            words: tf("lng_chat_theme_gift_replace", &[("name", &format!("**{}**", self.gift_peer_name(used)))]),
            button: t("lng_box_yes").into(),
            price: Sum::Free,
            act: Act::Theme { gift: Box::new(gift), chat },
            done: String::new(),
            note: None,
        };
        match used == 0 || used == chat {
            true => self.gift_do(serial, ask, window, cx),
            false => _ = self.gift_ask(ask, window, cx),
        }
    }

    // Selling and offering

    /// The box with the price of an own gift, or of an offer for another's
    pub(super) fn gift_price(&mut self, view: &View, own: bool, window: &mut Window, cx: &mut Context<Self>) {
        if own && self.gift_early(view.gift.next_resale_date, "lng_gift_resale_early", cx) {
            return;
        }
        let Some(gift) = unique(&view.gift).cloned() else { return };
        let (id, owner) = (if own { view.gift.received_gift_id.clone() } else { String::new() }, view.owner);
        self.gift_with_terms(owner, window, cx, move |this, terms, fee, window, cx| {
            let now = resale(&gift).filter(|_| own);
            let ton = matches!(now, Some(Sum::Ton(_)));
            let text = match now {
                Some(Sum::Stars(count)) => count.to_string(),
                Some(Sum::Ton(count)) => format!("{}.{:02}", count / 100, count % 100),
                _ if own => terms.stars.0.to_string(),
                _ => String::new(),
            };
            let field = this.box_field(t("lng_gift_resale_price"), &text, window, cx);
            this.gift_open(Page::Price(Price { id, gift, owner, field, ton, lasts: 24, fee, terms }), window, cx);
        });
    }

    /// The button of that box
    pub(super) fn gift_priced(&mut self, serial: u64, page: Price, window: &mut Window, cx: &mut Context<Self>) {
        let sum = typed(page.field.read(cx).text(), page.ton);
        if let Some(fault) = page.terms.fault(sum, page.ton) {
            return self.star_tell(serial, fault, cx);
        }
        let Some(sum) = sum else { return };
        let (called, cost) = (name(&page.gift), sum.text().unwrap_or_default());
        if !page.id.is_empty() {
            let again = page.gift.resale_parameters.is_some();
            let done = tf(if again { "lng_gift_sell_updated" } else { "lng_gift_sell_toast" }, &[("name", &called)]);
            let act = Act::Price { gift: Own::named(page.id, &page.gift), price: sum };
            return self.gift_do(serial, Ask::shown(Sum::Free, act, done), window, cx);
        }
        // ShowOfferConfirmBox: what goes, and for how long
        let user = self.gift_peer_name(page.owner);
        let parts = [("name", format!("**{called}**")), ("user", format!("**{user}**")), ("cost", format!("**{cost}**"))];
        let parts = parts.each_ref().map(|(key, value)| (*key, value.as_str()));
        let mut words = tf("lng_gift_offer_confirm_text", &parts);
        words += &format!("\n\n{}: {}", t("lng_gift_offer_table_duration"), tn("lng_hours", page.lasts.into(), &[]));
        if page.fee > 0 {
            words += &format!("\n{}: {} {STAR}", t("lng_gift_offer_table_fee"), grouped(page.fee as u128));
        }
        let ask = Ask {
            face: page.owner,
            title: t("lng_gift_offer_confirm_title").into(),
            words,
            button: offered(sum, page.fee),
            price: sum,
            act: Act::Offer { name: page.gift.name.clone(), owner: page.owner, lasts: page.lasts * 3600, fee: page.fee },
            done: t("lng_gift_offer_onchain_sent_title").into(),
            note: None,
        };
        self.gift_ask(ask, window, cx);
    }

    pub(super) fn gift_unlist(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) {
        let Some(gift) = unique(&view.gift) else { return };
        let called = name(gift);
        let ask = Ask {
            face: 0,
            title: tf("lng_gift_sell_unlist_title", &[("name", &called)]),
            words: t("lng_gift_sell_unlist_sure").into(),
            button: t("lng_gift_transfer_unlist").into(),
            price: Sum::Free,
            act: Act::Price { gift: Own::of(&view.gift), price: Sum::Free },
            done: tf("lng_gift_sell_removed", &[("name", &called)]),
            note: None,
        };
        self.gift_ask(ask, window, cx);
    }

    /// An offer in the chat is taken or refused: ShowGiftSaleAcceptBox
    pub fn gift_answer(&mut self, message: i64, accept: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(found) = self.chat(chat).and_then(|chat| chat.messages.iter().find(|m| m.id == message)) else { return };
        let Some(told) = found.gift.clone() else { return };
        let MessageContent::MessageUpgradedGiftPurchaseOffer(told) = &*told.content else { return };
        if !offer(told, false, now()).1 {
            return self.notify_user(t("lng_action_gift_offer_state_expired").into(), cx);
        }
        let from = self.chat(chat).map_or(chat, |chat| chat.peer);
        let (called, user) = (name(&told.gift), self.gift_peer_name(from));
        let (price, cost) = (Sum::of(&told.price), worth(&told.price));
        let (title, cents) = (told.gift.title.clone(), told.gift.value_usd_amount);
        let act = Act::Answer { chat, message, offer: Box::new(told.clone()), accept };
        if !accept {
            let ask = Ask {
                face: 0,
                title: t("lng_gift_offer_reject_title").into(),
                words: tf("lng_gift_offer_confirm_reject", &[("user", &format!("**{user}**"))]),
                button: t("lng_action_gift_offer_decline").into(),
                price: Sum::Free,
                act,
                done: String::new(),
                note: None,
            };
            _ = self.gift_ask(ask, window, cx);
            return;
        }
        self.gift_with_terms(0, window, cx, move |this, terms, _, window, cx| {
            let kept = terms.kept(price);
            let parts = [("name", format!("**{called}**")), ("user", format!("**{user}**")), ("cost", format!("**{cost}**"))];
            let parts = parts.each_ref().map(|(key, value)| (*key, value.as_str()));
            let words = tf("lng_gift_offer_confirm_accept", &parts);
            let get = tf("lng_gift_offer_you_get", &[("cost", &format!("**{kept}**"))]);
            let ask = Ask {
                face: from,
                title: t("lng_gift_link_label_gift").into(),
                words: format!("{words}\n\n{get}"),
                button: tf("lng_gift_offer_sell_for", &[("price", &kept)]),
                price: Sum::Free,
                act,
                done: t("lng_action_gift_offer_state_accepted").into(),
                note: terms.against(price, cents).map(|(percent, bad)| {
                    let key = if percent < 0 { "lng_gift_offer_lower" } else { "lng_gift_offer_higher" };
                    (tf(key, &[("percent", &format!("**{}%**", percent.abs())), ("name", &title)]), bad)
                }),
            };
            this.gift_ask(ask, window, cx);
        });
    }

    /// The digits that stand there were written for the other currency: as many
    /// Toncoins are far more than as many stars. So the sum is written anew.
    fn gift_price_in(&mut self, serial: u64, ton: bool, cx: &mut Context<Self>) {
        let Some(Page::Price(page)) = self.gift_page(serial) else { return };
        if page.ton == ton {
            return;
        }
        page.ton = ton;
        page.field.clone().update(cx, |field, cx| field.set("", cx));
        cx.notify();
    }

    pub(super) fn gift_price_box(&self, bill: &Bill, page: &Price, cx: &mut Context<Self>) -> Div {
        let (serial, own) = (bill.serial, !page.id.is_empty());
        let sum = typed(page.field.read(cx).text(), page.ton);
        let good = page.terms.fault(sum, page.ton).is_none();
        let called = name(&page.gift);
        let note = |words: String| {
            div().px(px(24.)).pt(px(6.)).text_size(px(12.)).text_color(c("windowSubTextFg")).child(emoji::rich(&words))
        };
        let about = match (own, sum) {
            (true, Some(sum)) if good => {
                // The number of stars that come is that of the button below.
                let (key, count) = match sum {
                    Sum::Ton(_) => ("lng_gift_sell_amount_ton", 5),
                    _ => ("lng_gift_sell_amount", 5),
                };
                let kept = page.terms.kept(sum);
                let kept = kept.trim_end_matches([' ', '⭐', '💎']);
                tn(key, count, &[]).replacen('5', kept, 1)
            }
            (true, _) => {
                let share = if page.ton { page.terms.shares.1 } else { page.terms.shares.0 };
                let percent = if share % 10 == 0 { format!("{}%", share / 10) } else { format!("{}.{}%", share / 10, share % 10) };
                tf("lng_gift_sell_about", &[("percent", &percent)])
            }
            _ => tf(if page.ton { "lng_gift_offer_ton_about" } else { "lng_gift_offer_stars_about" }, &[("name", &called)]),
        };
        let head = match (own, page.ton) {
            (true, true) => "lng_gift_sell_title_ton",
            (true, false) => "lng_gift_sell_title",
            _ => "lng_gift_offer_title",
        };
        let pill = |id: (&'static str, usize), on: bool, words: String| {
            div()
                .id(id)
                .px(px(10.))
                .py(px(4.))
                .rounded_full()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(px(12.))
                .text_color(c(if on { "activeButtonFg" } else { "windowSubTextFg" }))
                .bg(c(if on { "activeButtonBg" } else { "windowBgOver" }))
                .child(words)
        };
        // One who sells can refuse stars; one who offers chooses in what.
        let ton = div().px(px(24.)).pt(px(14.));
        let ton = match own {
            true => ton.child(
                checkbox("gift-only-ton", t("lng_gift_sell_only_ton").into(), page.ton, pixels()).on_click({
                    let ton = !page.ton;
                    cx.listener(move |this, _, _, cx| this.gift_price_in(serial, ton, cx))
                }),
            ),
            false => ton.flex().gap(px(6.)).children([false, true].map(|ton| {
                let words = t(if ton { "lng_suggest_options_ton_offer" } else { "lng_suggest_options_stars_offer" });
                pill(("gift-offer-in", ton.into()), page.ton == ton, words.into())
                    .on_click(cx.listener(move |this, _, _, cx| this.gift_price_in(serial, ton, cx)))
            })),
        };
        let spans = (!own).then(|| {
            let user = self.gift_peer_name(page.owner);
            let all = SPANS.map(|hours| {
                let on = page.lasts == hours;
                pill(("gift-lasts", hours as usize), on, tn("lng_hours", hours.into(), &[]))
                    .on_click(cx.listener(move |this, _, _, cx| this.gift_turn(serial, cx, |page| {
                        if let Page::Price(page) = page {
                            page.lasts = hours;
                        }
                    })))
            });
            div()
                .child(div().px(px(24.)).pt(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(c("windowActiveTextFg")).child(t("lng_gift_offer_duration")))
                .child(div().px(px(24.)).pt(px(8.)).flex().flex_wrap().gap(px(6.)).children(all))
                .child(note(tf("lng_gift_offer_duration_about", &[("user", &user)])))
        });
        let cost = sum.and_then(Sum::text).unwrap_or_default();
        let button = match (own, page.gift.resale_parameters.is_some()) {
            (true, true) => t("lng_gift_sell_update").to_string(),
            (true, false) => t("lng_gift_sell_put").into(),
            _ if cost.is_empty() => t("lng_gift_offer_button").into(),
            _ => tf("lng_suggest_options_offer", &[("amount", &cost)]),
        };
        self.star_plain(bill, t(head), cx)
            .child(div().px(px(24.)).child(field(&page.field)))
            .child(note(about))
            .child(ton)
            .when(own, |el| el.child(note(t("lng_gift_sell_only_ton_about").into())))
            .children(spans)
            .child(self.star_button(bill, button, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sum_is_what_was_written_or_nothing() {
        assert_eq!(typed(" 1 500 ", false), Some(Sum::Stars(1_500)));
        assert_eq!(typed("12.5", true), Some(Sum::Ton(1_250)));
        assert_eq!(typed("12,05", true), Some(Sum::Ton(1_205)));
        assert_eq!(typed("12", true), Some(Sum::Ton(1_200)));
        for (text, ton) in [("", false), ("", true), ("12.5", false), ("-5", false), ("+5", false), ("1e3", true), ("1.234", true), (".5", true), ("1.2.3", true)] {
            assert_eq!(typed(text, ton), None, "{text}");
        }
        // Nothing that does not fit becomes another number.
        assert_eq!(typed("99999999999999999999", false), None);
        assert_eq!(typed("92233720368547758.08", true), None);
    }

    #[test]
    fn only_a_sum_within_the_bounds_goes() {
        let fault = |sum, ton| USUAL.fault(sum, ton).is_some();
        assert!(!fault(Some(Sum::Stars(125)), false) && !fault(Some(Sum::Stars(35_000)), false));
        assert!(fault(Some(Sum::Stars(124)), false) && fault(Some(Sum::Stars(35_001)), false));
        assert!(!fault(Some(Sum::Ton(25)), true) && fault(Some(Sum::Ton(24)), true));
        assert!(fault(None, false) && fault(Some(Sum::Free), false));
    }

    #[test]
    fn telegram_takes_its_part_in_whole_numbers() {
        assert_eq!(USUAL.kept(Sum::Stars(1_501)), format!("{} {STAR}", grouped(1_200)));
        // 0.33 of a Toncoin: no part of it is lost
        assert!(USUAL.kept(Sum::Ton(33)).starts_with("0,264") || USUAL.kept(Sum::Ton(33)).starts_with("0.264"));
        assert!(!USUAL.kept(Sum::Ton(i64::MAX)).starts_with('\u{2212}'));
    }

    fn made(state: GiftPurchaseOfferState, expiration_date: i32) -> types::MessageUpgradedGiftPurchaseOffer {
        let price = Sum::Stars(500).price().unwrap();
        types::MessageUpgradedGiftPurchaseOffer { gift: super::super::demo::unique(7), state, price, expiration_date }
    }

    #[test]
    fn an_offer_is_answered_only_while_it_lasts() {
        use GiftPurchaseOfferState::*;
        assert!(offer(&made(Pending, 2_000), false, 1_000).1);
        // Who has made it has nothing to answer.
        assert!(!offer(&made(Pending, 2_000), true, 1_000).1);
        assert!(!offer(&made(Pending, 1_000), false, 1_000).1);
        assert!(!offer(&made(Accepted, 2_000), false, 1_000).1);
        assert!(!offer(&made(Rejected, 2_000), false, 1_000).1);
    }

    #[test]
    fn an_answer_goes_only_to_the_offer_that_was_shown() {
        use GiftPurchaseOfferState::*;
        let shown = made(Pending, 2_000);
        let now = |told, now| over(Some(&MessageContent::MessageUpgradedGiftPurchaseOffer(told)), &shown, now);
        assert_eq!(now(shown.clone(), 1_000), None);
        // The time was up while the box was open, or another device was quicker.
        assert_eq!(now(shown.clone(), 2_000).as_deref(), Some(t("lng_action_gift_offer_state_expired")));
        assert_eq!(now(made(Accepted, 2_000), 1_000).as_deref(), Some(t("lng_action_gift_offer_state_accepted")));
        assert_eq!(now(made(Rejected, 2_000), 1_000).as_deref(), Some(t("lng_action_gift_offer_state_rejected")));
        // It is about another sum or another gift, or is not there at all.
        let less = Sum::Stars(400).price().unwrap();
        assert!(now(types::MessageUpgradedGiftPurchaseOffer { price: less, ..shown.clone() }, 1_000).is_some());
        assert!(now(types::MessageUpgradedGiftPurchaseOffer { gift: super::super::demo::unique(8), ..shown.clone() }, 1_000).is_some());
        assert!(over(None, &shown, 1_000).is_some());
    }

    #[test]
    fn a_new_price_is_everywhere_and_nothing_else_changes() {
        // The number of the gift and the name have the old price in them.
        let gift = super::super::demo::unique(1_500);
        let (old, new) = (Sum::Stars(1_500), Sum::Ton(250));
        let [before, after] = [old, new].map(|price| ask_buy(&gift, price, 5, Some("Аня 1 500")));
        let (was, now) = (old.text().unwrap(), new.text().unwrap());
        for words in [&before.title, &before.words, &before.button] {
            assert!(words.contains(&was), "{words}");
        }
        for words in [&after.title, &after.words, &after.button] {
            assert!(words.contains(&now) && !words.contains(&was), "{words}");
        }
        assert!(after.words.contains(&name(&gift)) && after.words.contains("Аня 1 500"));
        assert_eq!((after.price, &after.act), (new, &before.act));
    }

    #[test]
    fn the_message_with_an_offer_is_paid_for_too() {
        let ask = |price, fee| Ask::shown(price, Act::Offer { name: "SpaceCat-7".into(), owner: 5, lasts: 3_600, fee }, String::new());
        assert_eq!(ask(Sum::Stars(500), 10).stars(), 510);
        assert!(offered(Sum::Stars(500), 10).contains(&Sum::Stars(510).text().unwrap()));
        // Toncoins for the gift, stars for the message
        assert_eq!(ask(Sum::Ton(500), 10).stars(), 10);
        assert!(offered(Sum::Ton(500), 10).contains(&Sum::Ton(500).text().unwrap()));
        assert_eq!(ask(Sum::Stars(i64::MAX), 10).stars(), i64::MAX);
    }

    #[test]
    fn a_price_far_below_the_usual_one_is_told() {
        // 800 of 1000 stars are left, and they are worth 1128 cents.
        let than = |cents| USUAL.against(Sum::Stars(1_000), cents);
        assert_eq!(than(2_256), Some((-50, true)));
        assert_eq!(than(1_200), Some((-6, false)));
        assert_eq!(than(564), Some((100, false)));
        // Less than one percent is nothing, and zero means that nobody knows.
        assert_eq!((than(1_130), than(0), than(-5)), (None, None, None));
        // Ten Toncoins at three dollars, of which eight are left
        assert_eq!(USUAL.against(Sum::Ton(1_000), 2_400), None);
        assert_eq!(USUAL.against(Sum::Ton(1_000), 3_200), Some((-25, true)));
        // Nothing is left of one star, and no number is too large.
        assert_eq!(USUAL.against(Sum::Stars(1), 500), Some((-100, true)));
        assert!(USUAL.against(Sum::Ton(i64::MAX), i64::MAX).is_some());
    }
}
