//! Everything that costs something or cannot be taken back: what is asked,
//! what is sent, and how it ends. All of it is one box with one button, so
//! the sum, the gift and whoever gets it are those that the box shows at the
//! moment of the press.

use super::{Page, words::{cents, worth}};
use crate::{
    kit::{
        emoji,
        lang::{t, tf, tn},
        theme::c,
    },
    stars::{
        STAR, amount::grouped, sender,
        sheet::{Bill, Paying, centered, title, verdict, Verdict},
        topup::Why,
    },
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{AvailableGifts, GiftResalePrice, GiftResaleResult},
    functions,
    types::{self, Error},
};

/// What is paid, in whole stars or in hundredths of a Toncoin
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sum {
    Free,
    Stars(i64),
    Ton(i64),
}

impl Sum {
    pub fn of(price: &GiftResalePrice) -> Self {
        match price {
            GiftResalePrice::Star(price) => Self::Stars(price.star_count),
            GiftResalePrice::Ton(price) => Self::Ton(price.toncoin_cent_count),
        }
    }

    pub fn price(self) -> Option<GiftResalePrice> {
        match self {
            Self::Free => None,
            Self::Stars(star_count) => Some(GiftResalePrice::Star(types::GiftResalePriceStar { star_count })),
            Self::Ton(toncoin_cent_count) => {
                Some(GiftResalePrice::Ton(types::GiftResalePriceTon { toncoin_cent_count }))
            }
        }
    }

    /// Nothing for what costs nothing
    pub fn text(self) -> Option<String> {
        self.price().map(|price| worth(&price))
    }

    fn stars(self) -> i64 {
        if let Self::Stars(count) = self { count } else { 0 }
    }
}

/// What is done with a gift
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// A gift of the shop goes to somebody, with its upgrade if `rises`.
    Send { gift: i64, to: i64, text: types::FormattedText, hidden: bool, rises: bool },
    /// It is given back for stars.
    Sell { id: String },
    Upgrade { id: String, keep: bool },
    /// The upgrade of a gift that somebody else has
    Prepay { owner: i64, hash: String },
    Transfer { id: String, to: i64 },
    /// One from the market
    Buy { name: String, to: i64 },
    Offer { name: String, owner: i64, lasts: i32, fee: i64 },
    /// The answer to somebody's offer
    Answer { message: i64, accept: bool },
    /// The names and the words of who gave it first
    Forget { id: String },
    /// It is put on sale, or taken from there.
    Price { id: String, price: Sum },
}

/// What somebody wants for a gift. In Toncoins only where the seller takes
/// no stars.
pub fn resale(gift: &types::UpgradedGift) -> Option<Sum> {
    let price = gift.resale_parameters.as_ref()?;
    Some(if price.toncoin_only { Sum::Ton(price.toncoin_cent_count) } else { Sum::Stars(price.star_count) })
}

impl Act {
    /// What must not be done twice at the same time. Another sum or another
    /// text is no reason to do it once more meanwhile.
    fn key(&self) -> String {
        match self {
            Self::Send { gift, to, .. } => format!("gift send {gift} {to}"),
            Self::Sell { id }
            | Self::Upgrade { id, .. }
            | Self::Transfer { id, .. }
            | Self::Forget { id }
            | Self::Price { id, .. } => format!("gift own {id}"),
            Self::Prepay { owner, hash } => format!("gift prepay {owner} {hash}"),
            Self::Buy { name, .. } | Self::Offer { name, .. } => format!("gift name {name}"),
            Self::Answer { message, .. } => format!("gift offer {message}"),
        }
    }
}

/// A question before something is done with a gift
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// Whose picture is over it, or zero
    pub face: i64,
    pub title: String,
    /// With `**bold**` words
    pub words: String,
    pub button: String,
    pub price: Sum,
    pub act: Act,
    /// What is told when it is done
    pub done: String,
}

/// How it went
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done,
    /// The gift has become this one.
    Now(Box<types::ReceivedGift>),
    /// It costs something else now. Nothing was paid.
    Repriced(Sum),
}

/// An error, and whether anything had been sent for the money by then
#[derive(Debug)]
pub struct Fault {
    pub error: Error,
    pub paying: bool,
}

/// What a gift of the shop costs now, when that is not what was shown.
/// Nothing when the gift is not sold any more.
fn repriced(shop: &[types::AvailableGift], gift: i64, rises: bool, shown: Sum) -> Option<Option<Sum>> {
    let now = &shop.iter().find(|one| one.gift.id == gift)?.gift;
    let price = now.star_count.checked_add(if rises { now.upgrade_star_count } else { 0 })?;
    Some((Sum::Stars(price) != shown).then_some(Sum::Stars(price)))
}

/// The only place where anything is sent to Telegram that costs something.
async fn carry(act: Act, price: Sum, client: i32) -> Result<Outcome, Fault> {
    let fault = |paying| move |error| Fault { error, paying };
    let stars = price.stars();
    match act {
        Act::Send { gift, to, text, hidden, rises } => {
            // sendGift takes no price, so what was shown is compared with what
            // the shop wants at this moment.
            let AvailableGifts::AvailableGifts(shop) =
                functions::get_available_gifts(client).await.map_err(fault(false))?;
            match repriced(&shop.gifts, gift, rises, price) {
                Some(None) => {}
                Some(Some(now)) => return Ok(Outcome::Repriced(now)),
                None => {
                    let error = Error { code: 400, message: "STARGIFT_USAGE_LIMITED".into() };
                    return Err(Fault { error, paying: false });
                }
            }
            // PLACE OF PAYMENT: stars for a gift of the shop
            functions::send_gift(gift, sender(to, to > 0), text, hidden, rises, client).await.map_err(fault(true))?;
        }
        // PLACE OF NO RETURN: the gift is gone, the stars come
        Act::Sell { id } => functions::sell_gift(id, client).await.map_err(fault(true))?,
        Act::Upgrade { id, keep } => {
            // PLACE OF PAYMENT and of no return: stars for an upgrade
            let found = functions::upgrade_gift(id.clone(), keep, stars, client).await.map_err(fault(true))?;
            let tdlib_rs::enums::UpgradeGiftResult::UpgradeGiftResult(found) = found;
            // What it has become is read anew: it has its own number now.
            if let Ok(tdlib_rs::enums::ReceivedGift::ReceivedGift(gift)) =
                functions::get_received_gift(found.received_gift_id, client).await
            {
                return Ok(Outcome::Now(Box::new(gift)));
            }
        }
        Act::Prepay { owner, hash } => {
            // PLACE OF PAYMENT: stars for the upgrade of somebody's gift
            functions::buy_gift_upgrade(sender(owner, owner > 0), hash, stars, client).await.map_err(fault(true))?
        }
        Act::Transfer { id, to } => {
            // PLACE OF PAYMENT and of no return: the gift gets another owner
            functions::transfer_gift(id, sender(to, to > 0), stars, client).await.map_err(fault(true))?
        }
        Act::Buy { name, to } => {
            let Some(shown) = price.price() else { return Ok(Outcome::Done) };
            // PLACE OF PAYMENT: stars or Toncoins for a gift of the market
            let found = functions::send_resold_gift(name, sender(to, to > 0), shown, client).await.map_err(fault(true))?;
            if let GiftResaleResult::PriceIncreased(now) = found {
                return Ok(Outcome::Repriced(Sum::of(&now.price)));
            }
        }
        Act::Offer { name, owner, lasts, fee } => {
            let Some(shown) = price.price() else { return Ok(Outcome::Done) };
            // PLACE OF PAYMENT: the sum of an offer is held until it is answered
            functions::send_gift_purchase_offer(sender(owner, owner > 0), name, shown, lasts, fee, client)
                .await
                .map_err(fault(true))?
        }
        // PLACE OF NO RETURN: with `accept` the gift is sold
        Act::Answer { message, accept } => {
            functions::process_gift_purchase_offer(message, accept, client).await.map_err(fault(true))?
        }
        // PLACE OF PAYMENT and of no return: who gave it is forgotten
        Act::Forget { id } => functions::drop_gift_original_details(id, stars, client).await.map_err(fault(true))?,
        Act::Price { id, price } => {
            functions::set_gift_resale_price(id, price.price(), client).await.map_err(fault(false))?
        }
    }
    Ok(Outcome::Done)
}

/// What an error about a gift says, where Telegram Desktop has words for it
fn words_of(message: &str) -> Option<String> {
    Some(match message {
        "STARGIFT_USAGE_LIMITED" => t("lng_gift_sold_out_title").into(),
        "STARGIFT_NOT_FOUND" | "STARGIFT_SLUG_INVALID" => t("own_gift_is_gone").into(),
        // TDLib has compared the price with the form.
        message if message.starts_with("Wrong ") && message.ends_with(" price specified") => {
            t("own_star_stale").into()
        }
        _ => return None,
    })
}

impl Rustgram {
    /// Asks before something is done with a gift.
    pub fn gift_ask(&mut self, ask: Ask, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        self.gift_open(Page::Ask(ask), window, cx)
    }

    /// The button of that question. `ask` is what the box has shown.
    pub(super) fn gift_do(&mut self, serial: u64, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        match ask.price {
            Sum::Stars(price) if self.stars.lacks(price) > 0 => {
                return self.star_top_up(price, Why::Gift, window, cx);
            }
            Sum::Ton(price) if self.stars.ton.is_some_and(|own| (own - cents(price)).is_out()) => {
                return self.star_tell(serial, t("own_gift_no_ton").into(), cx);
            }
            _ => {}
        }
        let Some(client) = self.client() else {
            return self.gift_done(serial, ask, Outcome::Done, window, cx);
        };
        let Some(paying) = Paying::of(client, ask.act.key()) else {
            return self.star_tell(serial, t("own_star_no_answer").into(), cx);
        };
        let (act, price) = (ask.act.clone(), ask.price);
        let request = async move {
            let _paying = paying;
            carry(act, price, client).await
        };
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(outcome) => this.gift_done(serial, ask, outcome, window, cx),
            Err(fault) => this.gift_failed(serial, &ask, &fault, window, cx),
        });
    }

    /// Telegram has answered. The box may be closed by now.
    fn gift_done(&mut self, serial: u64, ask: Ask, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        if let Outcome::Repriced(now) = outcome {
            let told = tf("lng_gift_buy_price_change_text", &[("price", &now.text().unwrap_or_default())]);
            if let Some(Page::Ask(ask)) = self.gift_page(serial) {
                // The new sum is on the button, and it takes another press.
                ask.button = ask.button.replace(&ask.price.text().unwrap_or_default(), &now.text().unwrap_or_default());
                ask.price = now;
            }
            return self.star_tell(serial, format!("{}\n{told}", t("lng_gift_buy_price_change_title")), cx);
        }
        self.star_close(serial, window, cx);
        self.star_reread(cx);
        if self.client().is_none() {
            self.gift_demo_did(&ask);
        }
        if !ask.done.is_empty() {
            self.notify_user(ask.done.replace("**", ""), cx);
        }
        self.gift_changed(&ask.act, window, cx);
        if let Outcome::Now(gift) = outcome {
            self.gift_show_own(*gift, window, cx);
        }
    }

    fn gift_failed(&mut self, serial: u64, ask: &Ask, fault: &Fault, window: &mut Window, cx: &mut Context<Self>) {
        let Fault { error, paying } = fault;
        let verdict = verdict(error, true);
        if let Some(words) = words_of(&error.message) {
            self.gift_reread(cx);
            return self.star_tell(serial, words, cx);
        }
        match (verdict, ask.price) {
            // Nothing had been asked to be paid when it broke off.
            (Verdict::Unknown, _) if !paying => {
                self.star_tell(serial, tf("own_did_not_work", &[("reason", &error.message)]), cx)
            }
            (Verdict::Unknown, _) => {
                self.gift_reread(cx);
                self.star_wrong(serial, error, window, cx);
            }
            (Verdict::Poor, Sum::Stars(price)) => {
                self.star_reread(cx);
                self.star_top_up(price, Why::Gift, window, cx);
            }
            (Verdict::Poor, _) => self.star_tell(serial, t("own_gift_no_ton").into(), cx),
            _ => self.star_wrong(serial, error, window, cx),
        }
    }

    pub(super) fn gift_ask_box(&self, bill: &Bill, ask: &Ask, cx: &mut Context<Self>) -> Div {
        let face = (ask.face != 0).then(|| {
            let name = self.chat_name(ask.face);
            div().mt(px(22.)).flex().justify_center().child(avatar(ask.face, &name, self.star_photo(ask.face).as_ref(), 80.))
        });
        let top = if face.is_some() { 0. } else { 28. };
        let price = ask.price.text().filter(|price| !ask.button.contains(price.as_str()) && !ask.words.contains(price.as_str()));
        self.star_sheet(bill, cx)
            .children(face)
            .child(title(&ask.title).pt(px(top)))
            .child(centered(emoji::rich(&ask.words)))
            .children(price.map(|price| centered(emoji::text(&price)).text_color(c("windowBoldFg"))))
            .child(self.star_button(bill, ask.button.clone(), cx))
    }
}

/// A number of stars with its sign, as it stands on a button
pub fn star_sum(count: i64) -> String {
    format!("{STAR} {}", grouped(count.max(0) as u128))
}

/// The question of ConfirmConvertStarGift
pub fn ask_sell(id: String, stars: i64, from: &str) -> Ask {
    let words = match from.is_empty() {
        true => format!("{}\n\n{}", tn("lng_gift_convert_to_stars", stars, &[]), t("lng_gift_convert_sure_caution")),
        false => tn("lng_gift_convert_sure_text", stars, &[("user", &format!("**{from}**"))]),
    };
    Ask {
        face: 0,
        title: t("lng_gift_convert_sure_title").into(),
        words,
        button: t("lng_gift_convert_sure").into(),
        price: Sum::Free,
        act: Act::Sell { id },
        done: tn("lng_gift_got_stars", stars, &[]),
    }
}
