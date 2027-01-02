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
        sender,
        sheet::{Bill, Paying, centered, title, verdict, Verdict},
        topup::Why,
    },
    telegram::model::{exact, now},
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{AvailableGifts, CraftGiftResult, GiftResalePrice, GiftResaleResult, SentGift},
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

    pub fn stars(self) -> i64 {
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
    /// So many stars in all are put on a gift of an auction. `letter` is whom it
    /// is for, the words and whether the name is hidden; without it the bid
    /// that is there is raised.
    Bid { auction: String, gift: i64, total: i64, letter: Option<(i64, types::FormattedText, bool)> },
    /// All of them are burned, and a rarer one may come of it.
    Craft { ids: Vec<String> },
    /// A chat looks like it.
    Theme { gift: Box<types::UpgradedGift>, chat: i64 },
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
            Self::Bid { gift, .. } => format!("gift bid {gift}"),
            // The first one is what it began with.
            Self::Craft { ids } => format!("gift own {}", ids.first().map_or("", String::as_str)),
            Self::Theme { gift, .. } => format!("gift theme {}", gift.name),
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

impl Ask {
    /// The same question with the sum that Telegram wants now
    fn at(mut self, now: Sum) -> Self {
        let text = |sum: Sum| sum.text().unwrap_or_default();
        let (old, new) = (text(self.price), text(now));
        if !old.is_empty() {
            self.button = self.button.replace(&old, &new);
            self.words = self.words.replace(&old, &new);
        }
        self.price = now;
        self
    }
}

/// How it went
#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done,
    /// The gift has become this one.
    Now(Box<types::ReceivedGift>),
    /// The gifts are gone, and nothing came of it.
    Lost,
    /// It was not done, for a reason that is no error.
    Not(String),
    /// It costs something else now. Nothing was paid.
    Repriced(Sum),
}

/// An error, and whether anything had been sent for the money by then
#[derive(Debug)]
pub struct Fault {
    pub error: Error,
    pub paying: bool,
}

/// What follows an error
#[derive(Debug, PartialEq)]
enum After {
    /// The gift is not what it was: what is shown is read anew.
    Gone(String),
    /// It broke off before anything was asked to be paid.
    NotSent(String),
    /// Nobody knows whether it was paid, so that is read anew.
    Unknown,
    /// So many stars are wanted.
    Poor(i64),
    Refused,
}

impl Fault {
    fn after(&self, price: Sum) -> After {
        let message = self.error.message.as_str();
        if let Some(words) = words_of(message) {
            return After::Gone(words);
        }
        match (verdict(&self.error, true), price) {
            (Verdict::Unknown, _) if !self.paying => After::NotSent(tf("own_did_not_work", &[("reason", message)])),
            (Verdict::Unknown, _) => After::Unknown,
            (Verdict::Poor, Sum::Stars(price)) => After::Poor(price),
            (Verdict::Poor, _) => After::NotSent(t("own_gift_no_ton").into()),
            _ => After::Refused,
        }
    }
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
        Act::Bid { auction, gift, total, letter } => {
            // What is in already may have been raised on another device.
            match super::auction::still_due(auction, total, client).await.map_err(fault(false))? {
                Some(now) if now == stars => {}
                Some(now) => return Ok(Outcome::Repriced(Sum::Stars(now))),
                None => {
                    let error = Error { code: 400, message: "STARGIFT_AUCTION_CHANGED".into() };
                    return Err(Fault { error, paying: false });
                }
            }
            // PLACE OF PAYMENT: the stars of a bid, or what it is raised by
            match letter {
                Some((to, text, hidden)) => {
                    functions::place_gift_auction_bid(gift, total, to, text, hidden, client).await.map_err(fault(true))?
                }
                None => functions::increase_gift_auction_bid(gift, total, client).await.map_err(fault(true))?,
            }
        }
        Act::Craft { ids } => {
            // PLACE OF NO RETURN: all these gifts are burned, whatever comes of it
            let found = match functions::craft_gift(ids, client).await.map_err(fault(true))? {
                CraftGiftResult::Success(found) => found,
                CraftGiftResult::Fail => return Ok(Outcome::Lost),
                CraftGiftResult::TooEarly(later) => {
                    let when = exact(now().saturating_add(later.retry_after.into()));
                    let (date, time) = when.split_once(' ').unwrap_or((&when, ""));
                    return Ok(Outcome::Not(tf("lng_gift_craft_when", &[("date", date), ("time", time)])));
                }
                CraftGiftResult::InvalidGift => return Ok(Outcome::Not(t("lng_gift_craft_unavailable").into())),
            };
            let gift = match functions::get_received_gift(found.received_gift_id.clone(), client).await {
                Ok(tdlib_rs::enums::ReceivedGift::ReceivedGift(gift)) => gift,
                Err(_) => types::ReceivedGift {
                    received_gift_id: found.received_gift_id,
                    ..super::view::bare(SentGift::Upgraded(types::SentGiftUpgraded { gift: found.gift }))
                },
            };
            return Ok(Outcome::Now(Box::new(gift)));
        }
        Act::Theme { gift, chat } => {
            if chat > 0 {
                functions::create_private_chat(chat, false, client).await.map_err(fault(false))?;
            }
            let theme = tdlib_rs::enums::InputChatTheme::Gift(types::InputChatThemeGift { name: gift.name });
            functions::set_chat_theme(chat, Some(theme), client).await.map_err(fault(false))?
        }
    }
    Ok(Outcome::Done)
}

/// What an error about a gift says, where Telegram Desktop has words for it
fn words_of(message: &str) -> Option<String> {
    Some(match message {
        "STARGIFT_USAGE_LIMITED" => t("lng_gift_sold_out_title").into(),
        "STARGIFT_AUCTION_CHANGED" => t("own_gift_bid_stale").into(),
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
            if let Act::Craft { ids } = &ask.act {
                let outcome = self.gift_demo_craft(ids).map_or(Outcome::Lost, |gift| Outcome::Now(Box::new(gift)));
                return self.gift_done(serial, ask, outcome, window, cx);
            }
            let risen = match &ask.act {
                Act::Upgrade { id, keep } => self.gift_demo_rise(id, *keep),
                _ => None,
            };
            let outcome = risen.map_or(Outcome::Done, |gift| Outcome::Now(Box::new(gift)));
            return self.gift_done(serial, ask, outcome, window, cx);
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
            let asked = ask.at(now);
            if let Some(Page::Ask(ask)) = self.gift_page(serial) {
                // The new sum is on the button, and it takes another press.
                *ask = asked;
                return self.star_tell(serial, format!("{}\n{told}", t("lng_gift_buy_price_change_title")), cx);
            }
            // The box with the letter keeps the old sum, so a new one asks.
            let title = t("lng_gift_buy_price_change_title").into();
            self.gift_ask(Ask { title, words: told, ..asked }, window, cx);
            return;
        }
        if let Outcome::Not(words) = outcome {
            return self.star_tell(serial, words, cx);
        }
        self.star_close(serial, window, cx);
        self.star_reread(cx);
        if self.client().is_none() {
            self.gift_demo_did(&ask);
        }
        if !ask.done.is_empty() {
            self.notify_user(ask.done.replace("**", ""), cx);
        }
        let burned = if let Act::Craft { ids } = &ask.act { ids.len() } else { 0 };
        if outcome == Outcome::Lost {
            self.notify_user(super::craft::lost(burned), cx);
        }
        self.gift_changed(&ask.act, window, cx);
        if let Outcome::Now(gift) = outcome {
            if let Some(unique) = super::view::unique(&gift).filter(|_| burned == 0) {
                let about = tf("lng_gift_upgraded_about", &[("name", &super::name(unique))]);
                self.notify_user(format!("{}\n{about}", t("lng_gift_upgraded_title")), cx);
            }
            self.gift_show_own(*gift, window, cx);
        }
    }

    fn gift_reread_bid(&mut self, act: &Act, cx: &mut Context<Self>) {
        if let Act::Bid { auction, .. } = act {
            self.gift_auction_reread(auction.clone(), cx);
        }
    }

    fn gift_failed(&mut self, serial: u64, ask: &Ask, fault: &Fault, window: &mut Window, cx: &mut Context<Self>) {
        match fault.after(ask.price) {
            After::Gone(words) => {
                self.gift_reread_bid(&ask.act, cx);
                self.gift_reread(cx);
                self.star_tell(serial, words, cx)
            }
            After::NotSent(words) => self.star_tell(serial, words, cx),
            After::Unknown => {
                self.gift_reread_bid(&ask.act, cx);
                self.gift_reread(cx);
                self.star_wrong(serial, &fault.error, window, cx);
            }
            After::Poor(price) => {
                self.star_reread(cx);
                self.star_top_up(price, Why::Gift, window, cx);
            }
            After::Refused => self.star_wrong(serial, &fault.error, window, cx),
        }
    }

    pub(super) fn gift_ask_box(&self, bill: &Bill, ask: &Ask, cx: &mut Context<Self>) -> Div {
        let face = (ask.face != 0).then(|| {
            let name = self.gift_peer_name(ask.face);
            div().mt(px(22.)).flex().justify_center().child(avatar(ask.face, &name, self.star_photo(ask.face).as_ref(), 80.))
        });
        let top = if face.is_some() { 0. } else { 28. };
        let price = ask.price.text().filter(|price| !ask.button.contains(price.as_str()) && !ask.words.contains(price.as_str()));
        // What costs nothing does not need the balance.
        let sheet = match ask.face == 0 && ask.price == Sum::Free {
            true => self.star_plain(bill, "", cx),
            false => self.star_sheet(bill, cx),
        };
        let top = if ask.face == 0 && ask.price == Sum::Free { -20. } else { top };
        sheet
            .children(face)
            .child(title(&ask.title).pt(px(0.)).mt(px(top)))
            .child(centered(emoji::rich(&ask.words)))
            .children(price.map(|price| centered(emoji::text(&price)).text_color(c("windowBoldFg"))))
            .child(self.star_button(bill, ask.button.clone(), cx))
    }
}

/// The question of ConfirmConvertStarGift
pub fn ask_sell(id: String, stars: i64, from: &str, channel: Option<&str>) -> Ask {
    let from = if from.is_empty() { t("lng_credits_box_history_entry_anonymous") } else { from };
    let sure = match channel {
        Some(name) => tn("lng_gift_convert_sure_confirm_channel", stars, &[("channel", &format!("**{name}**"))]),
        None => tn("lng_gift_convert_sure_confirm", stars, &[("user", &format!("**{from}**"))]),
    };
    let words = format!("{sure}\n\n{}", t("lng_gift_convert_sure_caution"));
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

#[cfg(test)]
mod tests {
    use super::{super::demo, *};

    fn sold(id: i64, stars: i64, rise: i64) -> types::AvailableGift {
        let gift = types::Gift { star_count: stars, upgrade_star_count: rise, ..demo::gift(id, 2, 1, None) };
        types::AvailableGift { gift, resale_count: 0, min_resale_star_count: 0, title: String::new() }
    }

    fn fault(code: i32, message: &str, paying: bool) -> Fault {
        Fault { error: Error { code, message: message.into() }, paying }
    }

    #[test]
    fn another_price_is_asked_about_again() {
        let shop = [sold(1, 50, 0), sold(2, 200, 100)];
        assert_eq!(repriced(&shop, 1, false, Sum::Stars(50)), Some(None));
        assert_eq!(repriced(&shop, 1, false, Sum::Stars(49)), Some(Some(Sum::Stars(50))));
        // A lower one is not paid without a word either.
        assert_eq!(repriced(&shop, 1, false, Sum::Stars(51)), Some(Some(Sum::Stars(50))));
        assert_eq!(repriced(&shop, 2, true, Sum::Stars(300)), Some(None));
        assert_eq!(repriced(&shop, 2, true, Sum::Stars(200)), Some(Some(Sum::Stars(300))));
        // It is not sold any more, or its price is no number of stars.
        assert_eq!(repriced(&shop, 3, false, Sum::Stars(50)), None);
        assert_eq!(repriced(&[sold(1, i64::MAX, 1)], 1, true, Sum::Stars(1)), None);
    }

    #[test]
    fn the_new_sum_is_on_the_button() {
        let price = Sum::Stars(1_500);
        let ask = Ask {
            face: 0,
            title: String::new(),
            words: format!("Купить за {}?", price.text().unwrap()),
            button: format!("Заплатить {}", price.text().unwrap()),
            price,
            act: Act::Buy { name: "SpaceCat-7".into(), to: 5 },
            done: String::new(),
        };
        let now = ask.clone().at(Sum::Ton(250));
        let text = Sum::Ton(250).text().unwrap();
        assert_eq!((now.price, now.button, now.words), (Sum::Ton(250), format!("Заплатить {text}"), format!("Купить за {text}?")));
        // What is bought, and for whom, stays.
        assert_eq!(now.act, ask.act);
    }

    #[test]
    fn a_lost_answer_is_not_a_refusal() {
        let price = Sum::Stars(50);
        for lost in [fault(500, "Request aborted", true), fault(-1, "", true), fault(400, "Timeout", true)] {
            assert_eq!(lost.after(price), After::Unknown, "{lost:?}");
        }
        // The list of gifts did not come: nothing was asked to be paid.
        assert!(matches!(fault(500, "Request aborted", false).after(price), After::NotSent(_)));
        assert_eq!(fault(400, "BALANCE_TOO_LOW", true).after(price), After::Poor(50));
        assert!(matches!(fault(400, "BALANCE_TOO_LOW", true).after(Sum::Ton(5)), After::NotSent(_)));
        assert!(matches!(fault(400, "STARGIFT_USAGE_LIMITED", true).after(price), After::Gone(_)));
        assert!(matches!(fault(400, "Wrong upgrade price specified", true).after(price), After::Gone(_)));
        assert_eq!(fault(400, "SOMETHING_ELSE", true).after(price), After::Refused);
    }

    #[test]
    fn nothing_is_done_twice_at_once() {
        let send = |gift, to, rises| Act::Send { gift, to, text: Default::default(), hidden: rises, rises };
        // Another text or another sum is no reason to pay meanwhile.
        assert_eq!(send(1, 2, false).key(), send(1, 2, true).key());
        assert_ne!(send(1, 2, false).key(), send(1, 3, false).key());
        let id = || "7_1".to_string();
        let own = [
            Act::Sell { id: id() },
            Act::Upgrade { id: id(), keep: true },
            Act::Transfer { id: id(), to: 4 },
            Act::Forget { id: id() },
        ];
        assert!(own.iter().all(|act| act.key() == own[0].key()));
        let first = Paying::of(-5, own[0].key());
        assert!(first.is_some());
        assert!(Paying::of(-5, own[2].key()).is_none());
        // The other account pays for itself.
        assert!(Paying::of(-6, own[2].key()).is_some());
        drop(first);
        assert!(Paying::of(-5, own[2].key()).is_some());
    }
}
