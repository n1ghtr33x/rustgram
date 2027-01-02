//! Gifts: the cards about them in chats, the shop, what somebody has been
//! given, and everything that is done with a gift. Every payment and every
//! step that cannot be taken back is a box of `stars::sheet`, which keeps it
//! busy until the answer and closes it with the account.

pub mod card;
mod craft;
mod deal;
pub mod demo;
pub mod look;
mod auction;
mod market;
mod note;
mod rise;
mod shelf;
pub mod shop;
mod tile;
pub mod trade;
mod view;
pub mod words;

pub use demo::unique as demo_unique;

use crate::{
    kit::boxes::Dialog,
    stars::{
        sender_id,
        sheet::{self, Bill},
    },
    telegram::td,
    ui::Rustgram,
};
use gpui::{Context, Div, Pixels, Point, Window};
use std::{collections::HashMap, sync::Arc};
use tdlib_rs::{
    enums::{MessageContent, UpgradedGiftOrigin},
    types,
};

/// What belongs to one account
#[derive(Default)]
pub struct State {
    /// The menu over the card of a gift: the box and the place
    pub menu: Option<(u64, Point<Pixels>)>,
    /// The collectible gift that somebody has put beside the name
    worn: HashMap<i64, i64>,
    /// Who wants the button of a gift beside the field, and who takes any
    wanted: HashMap<i64, (bool, bool)>,
    /// The gifts of the open profile
    pub shelf: Option<shelf::Shelf>,
    /// What the made-up people have
    demo: demo::Made,
}

/// What a box of `stars::sheet` shows about gifts
#[derive(Clone)]
pub enum Page {
    View(view::View),
    Ask(deal::Ask),
    /// What it gives to wear a gift
    Wear(view::View),
    /// Premium, stars or Toncoins that were given
    Note(note::Note),
    /// How a collection is called
    Name(shelf::Naming),
    /// Whether a collection goes away
    Drop(i32),
    /// Whom something is for
    To(shop::To),
    Shop(shop::Shop),
    /// The words that go with a gift
    Write(shop::Letter),
    /// What a gift becomes, and what that costs
    Rise(rise::Rise),
    Variants(rise::Variants),
    /// What an own gift costs, or what is offered for another's
    Price(trade::Price),
    /// What others sell
    Market(market::Market),
    /// Gifts that go to the highest bids
    Auction(auction::Auction),
    /// What the user has won there
    Won(Vec<types::GiftAuctionAcquiredGift>),
    /// Several that are burned for a rarer one
    Craft(craft::Craft),
}

impl Page {
    /// Where the keys go when it opens
    pub fn field(&self) -> Option<gpui::Entity<crate::kit::input::TextInput>> {
        match self {
            Self::Name(naming) => Some(naming.field.clone()),
            Self::To(to) => Some(to.query.clone()),
            Self::Write(letter) => Some(letter.field.clone()),
            Self::Price(price) => Some(price.field.clone()),
            Self::Auction(auction) => auction.field(),
            _ => None,
        }
    }
}

/// What can be done with a gift from its card
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// Show it in the profile, or hide it
    Show(bool),
    Pin(bool),
    Sell,
    Link,
    Wear(bool),
    /// Who gave it first is forgotten.
    Forget,
    /// Somebody else gets it.
    Transfer,
    /// It is put on sale, or, with true, its price changes.
    Price(bool),
    Unlist,
    Buy,
    Offer,
    /// It becomes a collectible one, or somebody else's does.
    Upgrade,
    /// It is how a chat looks.
    Theme,
    /// It is burned for a rarer one, with others.
    Craft,
}

/// What a message about a gift tells
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub content: Arc<MessageContent>,
    /// The other side: who gave it, or who got it
    pub with: String,
    /// The user has given it to themself.
    pub own: bool,
}

impl Told {
    /// The gifts among all the messages
    pub fn read(content: &MessageContent) -> Option<Self> {
        use MessageContent::*;
        let gift = matches!(
            content,
            MessageGift(_)
                | MessageUpgradedGift(_)
                | MessageGiftedPremium(_)
                | MessagePremiumGiftCode(_)
                | MessageGiftedStars(_)
                | MessageGiftedTon(_)
                | MessageUpgradedGiftPurchaseOffer(_)
        );
        let own = match content {
            MessageGift(m) => m.sender_id.as_ref().is_some_and(|from| sender_id(from) == sender_id(&m.receiver_id)),
            MessageUpgradedGift(m) => m.sender_id.as_ref().is_some_and(|from| sender_id(from) == sender_id(&m.receiver_id)),
            _ => false,
        };
        gift.then(|| Self { content: Arc::new(content.clone()), with: String::new(), own })
    }

    /// Whom its words name, or zero when Telegram does not tell
    pub fn other(&self, out: bool) -> i64 {
        use MessageContent::*;
        let side = |from: Option<i64>, to: i64| if out { to } else { from.unwrap_or(0) };
        match &*self.content {
            MessageGift(m) => side(m.sender_id.as_ref().map(sender_id), sender_id(&m.receiver_id)),
            MessageUpgradedGift(m) => {
                let (from, to) = (m.sender_id.as_ref().map(sender_id), sender_id(&m.receiver_id));
                // Whoever has upgraded it writes, and that is the one who got it.
                match (matches!(m.origin, UpgradedGiftOrigin::Upgrade(_)), out) {
                    (true, true) | (false, false) => from.unwrap_or(0),
                    _ => to,
                }
            }
            MessageGiftedPremium(m) => side(Some(m.gifter_user_id), m.receiver_user_id),
            MessagePremiumGiftCode(m) => m.creator_id.as_ref().map_or(0, sender_id),
            MessageGiftedStars(m) => side(Some(m.gifter_user_id), m.receiver_user_id),
            MessageGiftedTon(m) => side(Some(m.gifter_user_id), m.receiver_user_id),
            // Its words name the gift alone.
            _ => 0,
        }
    }
}

/// How a collectible gift is called: Data::UniqueGiftName
pub fn name(gift: &types::UpgradedGift) -> String {
    format!("{} #{}", gift.title, crate::stars::amount::grouped(gift.number.max(0) as u128))
}

/// The number of a box with something about gifts, if it was there before the
/// box `serial`, or is that box
fn under(dialog: &Dialog, serial: u64) -> Option<u64> {
    let Dialog::Pay(bill) = dialog else { return None };
    (matches!(bill.page, sheet::Page::Gift(_)) && bill.serial <= serial).then_some(bill.serial)
}

/// Whether a box goes away when something that has begun in `from` is done
fn ends(dialog: &Dialog, from: &[u64], cards: bool) -> bool {
    let Dialog::Pay(bill) = dialog else { return false };
    let sheet::Page::Gift(page) = &bill.page else { return false };
    from.contains(&bill.serial)
        && match **page {
            Page::View(_) => cards,
            Page::Write(_) | Page::Shop(_) | Page::To(_) | Page::Price(_) | Page::Market(_) | Page::Auction(_) => true,
            _ => false,
        }
}

impl Rustgram {
    /// A person or a channel; the user is not “Saved Messages” here.
    fn gift_peer_name(&self, id: i64) -> String {
        match self.people.get(&id).filter(|person| id == self.me && !person.name.is_empty()) {
            Some(me) => me.name.clone(),
            None => self.chat_name(id),
        }
    }

    /// What the box with this number shows, if it is about gifts
    fn gift_page(&mut self, serial: u64) -> Option<&mut Page> {
        match &mut self.star_bill(serial)?.page {
            sheet::Page::Gift(page) => Some(page),
            _ => None,
        }
    }

    /// Something in a box is chosen; not while it waits for an answer.
    fn gift_turn(&mut self, serial: u64, cx: &mut Context<Self>, turn: impl FnOnce(&mut Page)) {
        if self.star_bill(serial).is_some_and(|bill| bill.busy.is_none())
            && let Some(page) = self.gift_page(serial)
        {
            turn(page);
        }
        cx.notify();
    }

    fn gift_open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        self.star_open(sheet::Page::Gift(Box::new(page)), window, cx)
    }

    /// The main button. `page` is what the box shows at this moment.
    pub fn gift_press(&mut self, serial: u64, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        match page {
            Page::View(view) => match view::main_step(&view) {
                Some(step) => self.gift_act(serial, view, step, window, cx),
                None => self.star_close(serial, window, cx),
            },
            Page::Note(note) => self.gift_note_press(serial, note, window, cx),
            Page::Name(naming) => self.gift_named(serial, naming, window, cx),
            Page::Drop(collection) => {
                self.star_close(serial, window, cx);
                self.gift_collection_change(shelf::Change::Delete(collection), cx);
            }
            Page::Ask(ask) => self.gift_do(serial, ask, window, cx),
            Page::Write(letter) => self.gift_send(serial, letter, window, cx),
            // A row or a tile is pressed there, and no button.
            Page::To(_) | Page::Shop(_) | Page::Market(_) | Page::Variants(_) | Page::Won(_) => {}
            Page::Auction(auction) => self.gift_auction_press(serial, auction, window, cx),
            Page::Craft(craft) => self.gift_crafted(serial, craft, window, cx),
            Page::Rise(rise) => self.gift_risen(serial, rise, window, cx),
            Page::Price(price) => self.gift_priced(serial, price, window, cx),
            Page::Wear(view) => {
                self.star_close(serial, window, cx);
                if let Some(gift) = view::unique(&view.gift) {
                    self.gift_put_on(view.owner, gift, true, cx);
                }
            }
        }
    }

    pub fn gift_box(&self, bill: &Bill, page: &Page, cx: &mut Context<Self>) -> Div {
        match page {
            Page::View(view) => self.gift_view_box(bill, view, cx),
            Page::Ask(ask) => self.gift_ask_box(bill, ask, cx),
            Page::Wear(view) => self.gift_wear_box(bill, view, cx),
            Page::Note(note) => self.gift_note_box(bill, note, cx),
            Page::Name(naming) => self.gift_name_box(bill, naming, cx),
            Page::Drop(_) => self.gift_drop_box(bill, cx),
            Page::To(to) => self.gift_to_box(bill, to, cx),
            Page::Shop(shop) => self.gift_shop_box(bill, shop, cx),
            Page::Write(letter) => self.gift_write_box(bill, letter, cx),
            Page::Rise(rise) => self.gift_rise_box(bill, rise, cx),
            Page::Variants(page) => self.gift_variants_box(bill, page, cx),
            Page::Price(price) => self.gift_price_box(bill, price, cx),
            Page::Market(market) => self.gift_market_box(bill, market, cx),
            Page::Auction(auction) => self.gift_auction_box(bill, auction, cx),
            Page::Won(won) => self.gift_won_box(bill, won, cx),
            Page::Craft(craft) => self.gift_craft_box(bill, craft, cx),
        }
    }

    /// The pictures of a sticker are fetched.
    pub fn gift_fetch(&mut self, sticker: &types::Sticker, cx: &mut Context<Self>) {
        let item = td::sticker_items(std::slice::from_ref(sticker)).remove(0);
        self.want_files(&[item.thumbnail, item.file], cx);
    }

    /// Changes a gift of the user wherever it is shown.
    fn gift_each(&mut self, id: &str, change: impl Fn(&mut types::ReceivedGift)) {
        let open = self.star_page_of(|page| match page {
            sheet::Page::Gift(page) => match &mut **page {
                Page::View(view) if view.gift.received_gift_id == id => Some(&mut view.gift),
                _ => None,
            },
            _ => None,
        });
        if let Some(gift) = open {
            change(gift);
        }
        let shown = self.gifts.shelf.iter_mut().flat_map(|shelf| &mut shelf.gifts);
        let made = self.gifts.demo.gifts.values_mut().flatten();
        shown.chain(made).filter(|gift| gift.received_gift_id == id).for_each(change);
    }

    /// The boxes of gifts that something in the box `serial` has begun in: it
    /// lies over them, or is one of them. Nothing when that box is closed.
    pub fn gift_chain(&mut self, serial: u64) -> Vec<u64> {
        let found = std::cell::RefCell::new(Vec::new());
        self.open_box(|dialog| {
            found.borrow_mut().extend(under(dialog, serial));
            None::<&mut ()>
        });
        let here = self.star_bill(serial).is_some();
        if here { found.into_inner() } else { Vec::new() }
    }

    /// What a gift was chosen and paid for in has done its work. `cards` tells
    /// whether the cards of gifts have too. Boxes that were opened since then
    /// stay.
    pub fn gift_close(&mut self, from: &[u64], cards: bool, window: &mut Window, cx: &mut Context<Self>) {
        while self.open_box(|dialog| ends(dialog, from, cards).then_some(dialog)).is_some() {
            self.close_box(|dialog| ends(dialog, from, cards), window, cx);
        }
    }

    /// Something was done with a gift: what is shown of it is not true any
    /// more. `from` are the boxes that it has begun in, and `here` tells
    /// whether the last of them was open still.
    fn gift_changed(&mut self, act: &deal::Act, from: &[u64], here: bool, window: &mut Window, cx: &mut Context<Self>) {
        use deal::Act;
        match act {
            Act::Forget { id } => self.gift_each(id, |gift| {
                gift.drop_original_details_star_count = 0;
                if let tdlib_rs::enums::SentGift::Upgraded(gift) = &mut gift.gift {
                    gift.gift.original_details = None;
                }
            }),
            Act::Price { id, price } => {
                let price = match *price {
                    deal::Sum::Free => None,
                    deal::Sum::Stars(star_count) => Some((star_count, 0, false)),
                    deal::Sum::Ton(cents) => Some((0, cents, true)),
                };
                self.gift_each(id, |gift| {
                    if let tdlib_rs::enums::SentGift::Upgraded(gift) = &mut gift.gift {
                        gift.gift.resale_parameters = price.map(|(star_count, toncoin_cent_count, toncoin_only)| {
                            types::GiftResaleParameters { star_count, toncoin_cent_count, toncoin_only }
                        });
                    }
                })
            }
            // The chat shows it itself.
            Act::Theme { chat, .. } if here => {
                self.gift_close(from, true, window, cx);
                self.section_forward();
                self.open_peer(*chat, window, cx);
            }
            Act::Theme { .. } => {}
            Act::Send { .. } | Act::Offer { .. } | Act::Bid { .. } => self.gift_close(from, false, window, cx),
            // The card of a gift that was given away, or has become another
            // one, says what is not so any more.
            _ => self.gift_close(from, true, window, cx),
        }
        self.gift_reread(cx);
    }

    /// The balance is asked for anew: after a payment whose end is unknown.
    fn gift_reread(&mut self, cx: &mut Context<Self>) {
        self.star_reread(cx);
        if self.gifts.shelf.is_some() {
            self.gift_shelf_again(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn open(serial: u64, page: Page) -> Dialog {
        let page = sheet::Page::Gift(Box::new(page));
        Dialog::Pay(Box::new(Bill { serial, page, since: Instant::now(), busy: None, told: None, slug: None }))
    }

    fn card() -> Page {
        let gift = tdlib_rs::enums::SentGift::Upgraded(types::SentGiftUpgraded { gift: demo::unique(7) });
        Page::View(view::View { gift: view::bare(gift), owner: 1, mine: true, sent: false, to: 0 })
    }

    #[test]
    fn a_late_answer_closes_only_what_it_has_begun_in() {
        let ask = || Page::Ask(deal::ask_sell("7_1".into(), 5, "", None));
        // A card (3) with a question over it (5); later a card of another gift.
        let before = [open(3, card()), open(5, ask()), Dialog::LogOut];
        let from: Vec<u64> = before.iter().filter_map(|dialog| under(dialog, 5)).collect();
        assert_eq!(from, [3, 5]);
        assert!(ends(&before[0], &from, true));
        // The card stays where the gift is still the same.
        assert!(!ends(&before[0], &from, false));
        for later in [open(8, card()), open(9, ask()), Dialog::LogOut] {
            assert!(!ends(&later, &from, true));
        }
        // It did not lie over what came after it.
        assert_eq!(under(&open(8, card()), 5), None);
    }
}
