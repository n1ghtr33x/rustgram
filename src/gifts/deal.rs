//! Everything that costs something or cannot be taken back: what is asked,
//! what is sent, and how it ends. All of it is one box with one button, so
//! the sum, the gift and whoever gets it are those that the box shows at the
//! moment of the press.

use super::{Page, auction, rise, shop, trade, view::View, words::{cents, worth}};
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
    enums::{AvailableGifts, CraftGiftResult, GiftAuctionState, GiftResalePrice, GiftResaleResult, SentGift},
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

/// A collectible gift of the user. `id` tells it among the received ones, and
/// an offer for it knows only its `name`.
#[derive(Clone, Debug, PartialEq)]
pub struct Own {
    pub id: String,
    name: String,
}

impl Own {
    pub fn of(gift: &types::ReceivedGift) -> Self {
        let name = super::view::unique(gift).map(|gift| gift.name.clone()).unwrap_or_default();
        Self { id: gift.received_gift_id.clone(), name }
    }

    pub fn named(id: String, gift: &types::UpgradedGift) -> Self {
        Self { id, name: gift.name.clone() }
    }
}

/// What is done with a gift
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// A gift of the shop goes to somebody, with its upgrade if `rises`.
    Send { gift: i64, to: i64, text: types::FormattedText, hidden: bool, rises: bool },
    /// It is given back for stars.
    Sell { id: String },
    /// `gift` is what it is before.
    Upgrade { gift: i64, owner: i64, id: String, keep: bool },
    /// The upgrade of a gift that somebody else has
    Prepay { gift: i64, owner: i64, hash: String },
    Transfer { gift: Own, to: i64 },
    /// One from the market
    Buy { gift: Box<types::UpgradedGift>, to: i64 },
    /// `fee` is what the owner wants for a message, always in stars.
    Offer { name: String, owner: i64, lasts: i32, fee: i64 },
    /// The answer to the offer in a message, which has to be there still
    Answer { chat: i64, message: i64, offer: Box<types::MessageUpgradedGiftPurchaseOffer>, accept: bool },
    /// The names and the words of who gave it first
    Forget { gift: Own },
    /// It is put on sale, or taken from there.
    Price { gift: Own, price: Sum },
    /// So many stars in all are put on a gift of an auction that `to` gets.
    /// `mine` is the bid that the box has shown: its stars and whoever it is
    /// for. `letter` is the words and whether the name is hidden; without it
    /// that bid is raised.
    Bid { auction: String, gift: i64, total: i64, to: i64, mine: Option<(i64, i64)>, letter: Option<(types::FormattedText, bool)> },
    /// All of them are burned, and a rarer one may come of it.
    Craft { gifts: Vec<Own> },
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
    /// text is no reason to do it once more meanwhile. Of several gifts that
    /// are burned together none may be sold or given away, and neither may one
    /// that goes to whoever has made an offer.
    fn keys(&self) -> Vec<String> {
        let id = |id: &String| format!("gift own {id}");
        let name = |name: &String| format!("gift name {name}");
        let own = |gift: &Own| [id(&gift.id), name(&gift.name)];
        vec![match self {
            Self::Send { gift, to, .. } => format!("gift send {gift} {to}"),
            // These have no name yet.
            Self::Sell { id: gift } | Self::Upgrade { id: gift, .. } => id(gift),
            Self::Transfer { gift, .. } | Self::Forget { gift } | Self::Price { gift, .. } => return own(gift).into(),
            Self::Prepay { owner, hash, .. } => format!("gift prepay {owner} {hash}"),
            Self::Offer { name: gift, .. } => name(gift),
            Self::Buy { gift, .. } => name(&gift.name),
            Self::Answer { chat, message, offer, accept } => {
                let answer = format!("gift offer {chat} {message}");
                return if *accept { vec![answer, name(&offer.gift.name)] } else { vec![answer] };
            }
            Self::Bid { gift, .. } => format!("gift bid {gift}"),
            Self::Craft { gifts } => return gifts.iter().flat_map(own).collect(),
            Self::Theme { gift, .. } => format!("gift theme {}", gift.name),
        }]
    }

    /// All of that is taken at once, or none of it.
    fn hold(&self, client: i32) -> Option<Vec<Paying>> {
        self.keys().into_iter().map(|key| Paying::of(client, key)).collect()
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
    /// What is worth a thought before that, and whether it is a bad sign
    pub note: Option<(String, bool)>,
}

impl Ask {
    /// For a box that has shown all of it itself
    pub fn shown(price: Sum, act: Act, done: String) -> Self {
        Self { face: 0, title: String::new(), words: String::new(), button: String::new(), price, act, done, note: None }
    }

    /// All the stars that go: a message with an offer may cost some too, also
    /// where the offer itself is in Toncoins.
    pub fn stars(&self) -> i64 {
        let fee = if let Act::Offer { fee, .. } = self.act { fee } else { 0 };
        self.price.stars().saturating_add(fee)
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
    /// Telegram has something else than the box has shown. Nothing was paid.
    Stale(Fresh),
}

/// What Telegram has instead. The box shows that, and it takes another press.
#[derive(Debug, PartialEq)]
pub enum Fresh {
    /// The price of a gift of the market
    Price(Sum),
    /// A gift of the shop
    Gift(Box<types::Gift>),
    /// An auction, where somebody has changed the bid
    Bid(Box<types::GiftAuctionState>),
    /// What an upgrade costs from now on, and what it has cost at that
    /// moment if that is known
    Looks(Box<types::GiftUpgradePreview>, Option<i64>),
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
    /// `stars` is all of them that were to go, with the price or besides it.
    fn after(&self, price: Sum, stars: i64) -> After {
        let message = self.error.message.as_str();
        if let Some(words) = words_of(message) {
            return After::Gone(words);
        }
        // An offer in Toncoins may have failed for the stars of the message.
        let of_stars = message.starts_with("Have not enough Telegram Stars");
        if of_stars || matches!(message, "BALANCE_TOO_LOW" | "Have not enough funds") {
            return match price {
                Sum::Ton(_) if !of_stars => After::NotSent(t("own_gift_no_ton").into()),
                _ if stars > 0 => After::Poor(stars),
                _ => After::Refused,
            };
        }
        match verdict(&self.error, true) {
            Verdict::Unknown if !self.paying => After::NotSent(tf("own_did_not_work", &[("reason", message)])),
            Verdict::Unknown => After::Unknown,
            _ => After::Refused,
        }
    }
}

/// A gift of the shop as it is now, when it costs something else than was
/// shown. Nothing when it is not sold any more.
fn repriced(shop: &[types::AvailableGift], gift: i64, rises: bool, shown: Sum) -> Option<Option<types::Gift>> {
    let now = &shop.iter().find(|one| one.gift.id == gift)?.gift;
    now.star_count.checked_add(now.upgrade_star_count)?;
    Some((shop::cost(now, rises) != shown).then(|| now.clone()))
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
                Some(Some(now)) => return Ok(Outcome::Stale(Fresh::Gift(Box::new(now)))),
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
        Act::Upgrade { gift, id, keep, .. } => {
            // PLACE OF PAYMENT and of no return: stars for an upgrade
            let found = match functions::upgrade_gift(id.clone(), keep, stars, client).await {
                Ok(tdlib_rs::enums::UpgradeGiftResult::UpgradeGiftResult(found)) => found,
                Err(error) => return cheaper(error, gift, Some(id), client).await,
            };
            // What it has become is read anew: it has its own number now. It
            // is paid for, so without that the answer itself has to do.
            let gift = match functions::get_received_gift(found.received_gift_id.clone(), client).await {
                Ok(tdlib_rs::enums::ReceivedGift::ReceivedGift(gift)) => gift,
                Err(_) => super::view::risen(found),
            };
            return Ok(Outcome::Now(Box::new(gift)));
        }
        Act::Prepay { gift, owner, hash } => {
            // PLACE OF PAYMENT: stars for the upgrade of somebody's gift
            if let Err(error) = functions::buy_gift_upgrade(sender(owner, owner > 0), hash, stars, client).await {
                return cheaper(error, gift, None, client).await;
            }
        }
        Act::Transfer { gift, to } => {
            // PLACE OF PAYMENT and of no return: the gift gets another owner
            functions::transfer_gift(gift.id, sender(to, to > 0), stars, client).await.map_err(fault(true))?
        }
        Act::Buy { gift, to } => {
            let Some(shown) = price.price() else { return Ok(Outcome::Done) };
            // PLACE OF PAYMENT: stars or Toncoins for a gift of the market
            let found = functions::send_resold_gift(gift.name, sender(to, to > 0), shown, client).await.map_err(fault(true))?;
            if let GiftResaleResult::PriceIncreased(now) = found {
                return Ok(Outcome::Stale(Fresh::Price(Sum::of(&now.price))));
            }
        }
        Act::Offer { name, owner, lasts, fee } => {
            let Some(shown) = price.price() else { return Ok(Outcome::Done) };
            // PLACE OF PAYMENT: the sum of an offer is held until it is answered
            functions::send_gift_purchase_offer(sender(owner, owner > 0), name, shown, lasts, fee, client)
                .await
                .map_err(fault(true))?
        }
        Act::Answer { chat, message, offer, accept } => {
            // Somebody may have answered it on another device, or it is too late.
            let found = match functions::get_message(chat, message, client).await {
                Ok(tdlib_rs::enums::Message::Message(found)) => Some(found.content),
                Err(error) if verdict(&error, true) == Verdict::Unknown => return Err(Fault { error, paying: false }),
                Err(_) => None,
            };
            if let Some(words) = trade::over(found.as_ref(), &offer, now()) {
                return Ok(Outcome::Not(words));
            }
            // PLACE OF NO RETURN: with `accept` the gift is sold
            functions::process_gift_purchase_offer(message, accept, client).await.map_err(fault(true))?
        }
        // PLACE OF PAYMENT and of no return: who gave it is forgotten
        Act::Forget { gift } => functions::drop_gift_original_details(gift.id, stars, client).await.map_err(fault(true))?,
        Act::Price { gift, price } => {
            functions::set_gift_resale_price(gift.id, price.price(), client).await.map_err(fault(false))?
        }
        Act::Bid { auction, gift, total, to, mine, letter } => {
            // The bid may have been raised on another device, or be for
            // somebody else since then, or have won.
            let GiftAuctionState::GiftAuctionState(state) =
                functions::get_gift_auction_state(auction, client).await.map_err(fault(false))?;
            if !auction::agreed(&state, mine, letter.is_none(), total, stars) {
                return Ok(Outcome::Stale(Fresh::Bid(Box::new(state))));
            }
            // PLACE OF PAYMENT: the stars of a bid, or what it is raised by
            match letter {
                Some((text, hidden)) => {
                    functions::place_gift_auction_bid(gift, total, to, text, hidden, client).await.map_err(fault(true))?
                }
                None => functions::increase_gift_auction_bid(gift, total, client).await.map_err(fault(true))?,
            }
        }
        Act::Craft { gifts } => {
            let ids = gifts.into_iter().map(|gift| gift.id).collect();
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

/// An upgrade was not paid for. When that is because of its price, it is asked
/// for anew, also what comes next.
async fn cheaper(error: Error, gift: i64, id: Option<String>, client: i32) -> Result<Outcome, Fault> {
    if error.message == "Wrong upgrade price specified"
        && let Some(fresh) = rise::fresh(gift, id, client).await
    {
        return Ok(Outcome::Stale(fresh));
    }
    Err(Fault { error, paying: true })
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
        let stars = ask.stars();
        if stars > 0 && self.stars.lacks(stars) > 0 {
            return self.star_top_up(stars, Why::Gift, window, cx);
        }
        if let Sum::Ton(price) = ask.price
            && self.stars.ton.is_some_and(|own| (own - cents(price)).is_out())
        {
            return self.star_tell(serial, t("own_gift_no_ton").into(), cx);
        }
        // Whatever is open by the time of the answer, only these are about it.
        let from = self.gift_chain(serial);
        let Some(client) = self.client() else {
            let outcome = match &ask.act {
                Act::Craft { gifts } => self.gift_demo_craft(gifts).map_or(Outcome::Lost, |gift| Outcome::Now(Box::new(gift))),
                Act::Upgrade { id, keep, .. } => {
                    self.gift_demo_rise(id, *keep).map_or(Outcome::Done, |gift| Outcome::Now(Box::new(gift)))
                }
                _ => Outcome::Done,
            };
            return self.gift_done(serial, &from, ask, outcome, window, cx);
        };
        let Some(paying) = ask.act.hold(client) else {
            return self.star_tell(serial, t("own_star_no_answer").into(), cx);
        };
        let (act, price) = (ask.act.clone(), ask.price);
        let request = async move {
            let _paying = paying;
            carry(act, price, client).await
        };
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(outcome) => this.gift_done(serial, &from, ask, outcome, window, cx),
            Err(fault) => this.gift_failed(serial, &ask, &fault, window, cx),
        });
    }

    /// Telegram has answered. The box may be closed by now, and the user may
    /// do something else: then it is only told how it went.
    fn gift_done(&mut self, serial: u64, from: &[u64], ask: Ask, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        let here = self.star_bill(serial).is_some();
        let outcome = match outcome {
            Outcome::Stale(fresh) => return self.gift_stale(serial, &ask, fresh, window, cx),
            Outcome::Not(words) => return self.star_tell(serial, words, cx),
            outcome => outcome,
        };
        self.star_close(serial, window, cx);
        self.star_reread(cx);
        if self.client().is_none() {
            self.gift_demo_did(&ask);
        }
        if !ask.done.is_empty() {
            self.notify_user(ask.done.replace("**", ""), cx);
        }
        let burned = if let Act::Craft { gifts } = &ask.act { gifts.len() } else { 0 };
        if outcome == Outcome::Lost {
            self.notify_user(super::craft::lost(burned), cx);
        }
        self.gift_changed(&ask.act, from, here, window, cx);
        if let Outcome::Now(gift) = outcome {
            let called = super::view::unique(&gift).map(super::name).unwrap_or_default();
            if burned == 0 {
                let about = tf("lng_gift_upgraded_about", &[("name", &called)]);
                self.notify_user(format!("{}\n{about}", t("lng_gift_upgraded_title")), cx);
            } else if !here {
                self.notify_user(format!("{}\n{called}", t("lng_gift_craft_title")), cx);
            }
            if here {
                let owner = if let Act::Upgrade { owner, .. } = ask.act { owner } else { self.me };
                let mine = self.gift_mine(owner);
                self.gift_show(View { gift: *gift, owner, mine, sent: false, to: 0 }, window, cx);
            }
        }
    }

    /// Nothing was paid, as something is not as the box has shown it. It shows
    /// now what there is, and waits for another press.
    fn gift_stale(&mut self, serial: u64, ask: &Ask, fresh: Fresh, window: &mut Window, cx: &mut Context<Self>) {
        let changed = |price: Sum| {
            let text = tf("lng_gift_buy_price_change_text", &[("price", &price.text().unwrap_or_default())]);
            format!("{}\n{text}", t("lng_gift_buy_price_change_title"))
        };
        let stale = || t("own_star_stale").to_string();
        let words = match fresh {
            Fresh::Price(now) => {
                let again = if let Act::Buy { gift, to } = &ask.act {
                    let user = (*to != self.me).then(|| self.gift_peer_name(*to));
                    Some(trade::ask_buy(gift, now, *to, user.as_deref()))
                } else {
                    None
                };
                match (self.gift_page(serial), again) {
                    (Some(Page::Ask(ask)), Some(again)) => {
                        *ask = again;
                        changed(now)
                    }
                    _ => stale(),
                }
            }
            Fresh::Gift(gift) => match self.gift_page(serial) {
                Some(Page::Write(letter)) => changed(letter.renew(*gift)),
                _ => stale(),
            },
            Fresh::Looks(looks, first) => match self.gift_rise_anew(serial, *looks, first, cx) {
                Some(now) if now != ask.price => {
                    let button = tf("lng_gift_upgrade_button", &[("price", &now.text().unwrap_or_default())]);
                    format!("{}\n{button}", t("lng_gift_buy_price_change_title"))
                }
                _ => stale(),
            },
            Fresh::Bid(state) => return self.gift_bid_anew(serial, *state, window, cx),
        };
        self.star_tell(serial, words, cx)
    }

    fn gift_failed(&mut self, serial: u64, ask: &Ask, fault: &Fault, window: &mut Window, cx: &mut Context<Self>) {
        let after = fault.after(ask.price, ask.stars());
        // Nothing has changed in its box since the press.
        if let Act::Bid { auction, .. } = &ask.act
            && after != After::Unknown
        {
            self.gift_auction_reread(serial, auction.clone(), cx);
        }
        match after {
            After::Gone(words) => {
                self.gift_reread(cx);
                self.star_tell(serial, words, cx)
            }
            After::NotSent(words) => self.star_tell(serial, words, cx),
            After::Unknown => {
                self.gift_reread(cx);
                self.star_wrong(serial, &fault.error, window, cx);
                if let Act::Bid { auction, .. } = &ask.act {
                    self.gift_bid_lost(serial, auction.clone(), cx);
                }
            }
            // A box that is closed does not open another one.
            After::Poor(stars) if self.star_bill(serial).is_some() => {
                self.star_reread(cx);
                self.star_top_up(stars, Why::Gift, window, cx);
            }
            After::Poor(_) | After::Refused => self.star_wrong(serial, &fault.error, window, cx),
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
            // offerValueGood and offerValueBad
            .children(ask.note.as_ref().map(|(words, bad)| {
                let color = if *bad { "attentionButtonFg" } else { "windowSubTextFg" };
                centered(emoji::rich(words)).pt(px(8.)).text_size(px(12.)).text_color(c(color))
            }))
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
        note: None,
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
        let costs = |gift, rises, shown| repriced(&shop, gift, rises, Sum::Stars(shown)).map(|now| now.map(|now| shop::cost(&now, rises)));
        assert_eq!(costs(1, false, 50), Some(None));
        assert_eq!(costs(1, false, 49), Some(Some(Sum::Stars(50))));
        // A lower one is not paid without a word either.
        assert_eq!(costs(1, false, 51), Some(Some(Sum::Stars(50))));
        assert_eq!(costs(2, true, 300), Some(None));
        assert_eq!(costs(2, true, 200), Some(Some(Sum::Stars(300))));
        // It is not sold any more, or its price is no number of stars.
        assert_eq!(costs(3, false, 50), None);
        assert_eq!(repriced(&[sold(1, i64::MAX, 1)], 1, true, Sum::Stars(1)), None);
    }

    #[test]
    fn a_lost_answer_is_not_a_refusal() {
        let price = Sum::Stars(50);
        for lost in [fault(500, "Request aborted", true), fault(-1, "", true), fault(400, "Timeout", true)] {
            assert_eq!(lost.after(price, 50), After::Unknown, "{lost:?}");
        }
        // The list of gifts did not come: nothing was asked to be paid.
        assert!(matches!(fault(500, "Request aborted", false).after(price, 50), After::NotSent(_)));
        assert!(matches!(fault(400, "STARGIFT_USAGE_LIMITED", true).after(price, 50), After::Gone(_)));
        assert!(matches!(fault(400, "Wrong transfer price specified", true).after(price, 50), After::Gone(_)));
        assert_eq!(fault(400, "SOMETHING_ELSE", true).after(price, 50), After::Refused);
    }

    #[test]
    fn what_is_missing_is_named_by_its_currency() {
        let (low, no_stars) = (fault(400, "BALANCE_TOO_LOW", true), fault(400, "Have not enough Telegram Stars", true));
        // The message with the offer costs ten stars.
        assert_eq!(low.after(Sum::Stars(50), 60), After::Poor(60));
        let no_ton = After::NotSent(t("own_gift_no_ton").into());
        assert_eq!(low.after(Sum::Ton(5), 10), no_ton);
        assert_eq!(no_stars.after(Sum::Ton(5), 10), After::Poor(10));
        // What is free needs no stars.
        assert_eq!(low.after(Sum::Free, 0), After::Refused);
    }

    #[test]
    fn nothing_is_done_twice_at_once() {
        let send = |gift, to, rises| Act::Send { gift, to, text: Default::default(), hidden: rises, rises };
        // Another text or another sum is no reason to pay meanwhile.
        assert_eq!(send(1, 2, false).keys(), send(1, 2, true).keys());
        assert_ne!(send(1, 2, false).keys(), send(1, 3, false).keys());
        let id = || "7_1".to_string();
        let gift = || Own { id: id(), name: "Cat-1".into() };
        let own = [
            Act::Sell { id: id() },
            Act::Upgrade { gift: 1, owner: 1, id: id(), keep: true },
            Act::Transfer { gift: gift(), to: 4 },
            Act::Forget { gift: gift() },
        ];
        let first = own[0].hold(-5);
        assert!(first.is_some());
        assert!(own.iter().all(|act| act.hold(-5).is_none()));
        // The other account pays for itself.
        assert!(own[2].hold(-6).is_some());
        drop(first);
        assert!(own[2].hold(-5).is_some());
    }

    #[test]
    fn a_gift_goes_one_way_at_a_time_also_by_an_offer() {
        let answer = |message, accept| {
            let offer = types::MessageUpgradedGiftPurchaseOffer {
                gift: demo::unique(42),
                state: tdlib_rs::enums::GiftPurchaseOfferState::Pending,
                price: Sum::Stars(4_000).price().unwrap(),
                expiration_date: 0,
            };
            Act::Answer { chat: 3, message, offer: Box::new(offer), accept }
        };
        let received = |number| types::ReceivedGift {
            received_gift_id: format!("7_{number}"),
            ..super::super::view::bare(SentGift::Upgraded(types::SentGiftUpgraded { gift: demo::unique(number) }))
        };
        let gift = Own::of(&received(42));
        assert!(gift.id == "7_42" && gift == Own::named("7_42".into(), &demo::unique(42)));
        let others = [
            Act::Transfer { gift: gift.clone(), to: 4 },
            Act::Price { gift: gift.clone(), price: Sum::Stars(5) },
            Act::Forget { gift: gift.clone() },
            Act::Craft { gifts: vec![Own::of(&received(7)), gift] },
            // It is offered for in another chat too.
            answer(2, true),
        ];
        let sold = answer(1, true).hold(-9);
        assert!(sold.is_some() && others.iter().all(|act| act.hold(-9).is_none()));
        assert!(Act::Transfer { gift: Own::of(&received(7)), to: 4 }.hold(-9).is_some());
        drop(sold);
        for act in &others {
            let held = act.hold(-9);
            assert!(held.is_some() && answer(1, true).hold(-9).is_none(), "{act:?}");
            // To say no changes nothing about the gift.
            assert!(act == &others[4] || answer(1, false).hold(-9).is_some());
        }
    }

    #[test]
    fn a_gift_that_is_burned_is_held_wherever_it_lies_among_the_others() {
        let craft = |ids: [&str; 3]| Act::Craft { gifts: ids.map(|id| Own { id: id.into(), name: format!("Cat-{id}") }).into() };
        let sell = |id: &str| Act::Sell { id: id.into() };
        let burning = craft(["a", "b", "c"]).hold(-8);
        assert!(burning.is_some());
        for id in ["a", "b", "c"] {
            assert!(sell(id).hold(-8).is_none(), "{id}");
        }
        drop(burning);
        // The last one is being sold: none of the others is kept busy either.
        let sold = sell("c").hold(-8);
        assert!(craft(["a", "b", "c"]).hold(-8).is_none());
        assert!(sell("a").hold(-8).is_some() && sell("b").hold(-8).is_some());
        drop(sold);
        assert!(craft(["a", "b", "c"]).hold(-8).is_some());
    }
}
