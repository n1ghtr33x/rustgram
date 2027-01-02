//! Gifts that are sold by auction: whoever bids most in a round gets one.
//! AuctionInfoBox, AuctionBidBox and AuctionGotGiftsBox of
//! star_gift_auction_box.cpp.

use super::{
    Page,
    deal::{Act, Ask, Sum},
    rise::clock,
    shop::Thing,
    trade::typed,
};
use crate::{
    kit::{
        emoji,
        field::field,
        input::TextInput,
        lang::{t, tf, tn},
        scroll,
        theme::c,
    },
    stars::{STAR, amount::grouped, ledger::Cell, sender_id, sheet::{Bill, centered, title}},
    telegram::model::{exact, now},
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Entity, FontWeight, Stateful, Window, div, prelude::*, px};
use std::{cell::RefCell, collections::HashMap, time::Duration};
use tdlib_rs::{
    enums::{AuctionState, GiftAuctionAcquiredGifts, GiftAuctionState},
    functions, types,
};

/// kShowTopPlaces
const TOP: usize = 3;

#[derive(Clone)]
pub struct Auction {
    pub state: Box<types::GiftAuctionState>,
    /// Whom the gift is for
    pub to: i64,
    /// Whether words may go with it
    pub words: bool,
    /// The moment that is shown
    at: i64,
    bid: Option<Bid>,
}

/// What is about to be put in
#[derive(Clone)]
pub struct Bid {
    pub field: Entity<TextInput>,
    /// The words and whether the name is hidden: for a first bid, or for one
    /// that changes who gets the gift. A raise leaves them as they are.
    letter: Option<(types::FormattedText, bool)>,
}

fn active(state: &types::GiftAuctionState) -> Option<&types::AuctionStateActive> {
    if let AuctionState::Active(active) = &state.state { Some(active) } else { None }
}

/// The stars that are in it now. Those that came back are not.
fn own(active: &types::AuctionStateActive) -> Option<&types::UserAuctionBid> {
    active.user_bid.as_ref().filter(|bid| !bid.was_returned)
}

/// The smallest bid that Telegram takes
fn least(active: &types::AuctionStateActive) -> i64 {
    let next = active.user_bid.as_ref().map_or(0, |bid| bid.next_bid_star_count);
    (if next > 0 { next } else { active.min_bid }).max(1)
}

/// What a bid of `total` costs on top of the one that is in already. Nothing
/// where it is no higher.
fn due(active: &types::AuctionStateActive, total: i64) -> Option<i64> {
    total.checked_sub(own(active).map_or(0, |bid| bid.star_count)).filter(|more| *more > 0)
}

/// Who gets the gift by the bid that is in, when a bid with a letter to `to`
/// gives it to another. Such a bid has to be higher: the same one changes
/// nothing, and the box must not look as if it did.
fn moved(active: &types::AuctionStateActive, letter: bool, to: i64) -> Option<i64> {
    own(active).map(|bid| sender_id(&bid.owner_id)).filter(|was| letter && *was != to)
}

/// Which place a bid of `total` takes: AddBidPlaces
fn place(active: &types::AuctionStateActive, total: i64) -> i32 {
    let mine = own(active).filter(|bid| bid.star_count == total);
    let below = |level: &&types::AuctionBid| {
        level.star_count < total || level.star_count == total && mine.is_some_and(|bid| level.bid_date >= bid.bid_date)
    };
    match active.bid_levels.iter().find(below) {
        Some(level) => level.position,
        None => active.bid_levels.last().map_or(1, |level| level.position.saturating_add(1)),
    }
}

/// What the button says: a new bid, or what one is raised by
fn put(raised: bool, stars: i64) -> String {
    let key = if raised { "lng_auction_bid_increase" } else { "lng_auction_bid_place" };
    tf(key, &[("stars", &Sum::Stars(stars).text().unwrap_or_default())])
}

/// How long rounds are, with the words for one or for each of several
fn span(seconds: i32, one: bool) -> String {
    let key = |alone, each| if one { alone } else { each };
    match () {
        _ if seconds % 3600 == 0 => tn(key("lng_hours", "lng_auction_rounds_hours"), (seconds / 3600).into(), &[]),
        _ if seconds % 60 == 0 => tn(key("lng_minutes", "lng_auction_rounds_minutes"), (seconds / 60).into(), &[]),
        _ => tn(key("lng_seconds", "lng_auction_rounds_seconds"), seconds.into(), &[]),
    }
}

/// The stars of the bid that is in, and whoever gets the gift by it
fn mine(state: &types::GiftAuctionState) -> Option<(i64, i64)> {
    active(state).and_then(own).map(|bid| (bid.star_count, sender_id(&bid.owner_id)))
}

/// Who gets the gift by a raise, or by a bid with a letter to `to`
fn gets(state: &types::GiftAuctionState, raises: bool, to: i64) -> i64 {
    mine(state).filter(|_| raises).map_or(to, |(_, owner)| owner)
}

/// Whether Telegram has what the box has shown: the same bid for the same
/// person, or none as before, and a bid of `total` costs `price` on top of it.
/// Nothing is raised where no bid is left.
pub fn agreed(state: &types::GiftAuctionState, shown: Option<(i64, i64)>, raises: bool, total: i64, price: i64) -> bool {
    let due = active(state).and_then(|active| due(active, total));
    mine(state) == shown && !(raises && shown.is_none()) && due == Some(price)
}

impl Auction {
    fn per_round(&self) -> i32 {
        self.state.gift.auction_info.as_ref().map_or(1, |info| info.gifts_per_round.max(1))
    }

    /// The bid in the field, if it is a number
    fn total(&self, bid: &Bid, cx: &gpui::App) -> Option<i64> {
        typed(bid.field.read(cx).text(), false).map(Sum::stars).filter(|stars| *stars > 0)
    }

    pub fn field(&self) -> Option<Entity<TextInput>> {
        self.bid.as_ref().map(|bid| bid.field.clone())
    }

    /// Who gets the gift by a bid that is made now. Only a letter says so: a
    /// raise leaves it to whomever the bid is for, which another device may
    /// have changed.
    fn recipient(&self) -> i64 {
        gets(&self.state, self.raises(), self.to)
    }

    fn raises(&self) -> bool {
        self.bid.as_ref().is_some_and(|bid| bid.letter.is_none())
    }

    /// There is a box with a bid, but nothing to raise: it has won or is back.
    /// A new one needs its words first.
    fn unwritten(&self) -> bool {
        self.raises() && mine(&self.state).is_none()
    }

    /// It has ended, or the time for it has passed.
    fn over(&self) -> bool {
        active(&self.state).is_none_or(|active| i64::from(active.end_date) <= self.at)
    }
}

/// A box gets the auction as it is now. While its own bid is on the way, and
/// until it is known how that has ended, it stays as it was: what Telegram has
/// then is compared with what was shown at the press.
fn renew(bill: &mut Bill, state: &types::GiftAuctionState) {
    if bill.busy.is_none()
        && !bill.lost
        && let crate::stars::sheet::Page::Gift(page) = &mut bill.page
        && let Page::Auction(auction) = &mut **page
        && auction.state.gift.id == state.gift.id
    {
        let other = auction.bid.is_some() && mine(&auction.state) != mine(state);
        *auction.state = state.clone();
        // Another device has changed the bid, or it has won. That is read
        // before the button can be pressed.
        if other {
            (bill.told, bill.since) = (Some(t("own_gift_bid_stale").into()), std::time::Instant::now());
        }
    }
}

thread_local! {
    /// How many boxes show an auction, in all the windows of an account
    static WATCHED: RefCell<HashMap<(i32, i64), usize>> = RefCell::default();
}

/// Telegram tells what changes in an auction while at least one box shows it.
struct Watch((i32, i64));

impl Watch {
    fn begin(client: i32, gift: i64) -> Self {
        WATCHED.with_borrow_mut(|all| *all.entry((client, gift)).or_default() += 1);
        Self((client, gift))
    }

    /// The box is closed. Returns whether it was the last one.
    fn end(self) -> bool {
        WATCHED.with_borrow_mut(|all| {
            let left = all.get(&self.0).map_or(0, |count| count.saturating_sub(1));
            match left {
                0 => _ = all.remove(&self.0),
                _ => _ = all.insert(self.0, left),
            }
            left == 0
        })
    }
}

impl Rustgram {
    /// ShowStarGiftAuction: of a gift of the shop, or from a link, which does
    /// not say whom it is for (0)
    pub fn gift_auction(&mut self, id: String, to: i64, words: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let state = self.gift_demo_auction();
            return self.gift_auction_found(state, to, words, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_gift_auction_state(id, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(GiftAuctionState::GiftAuctionState(state)) => this.gift_auction_found(state, to, words, window, cx),
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    fn gift_auction_found(&mut self, state: types::GiftAuctionState, to: i64, words: bool, window: &mut Window, cx: &mut Context<Self>) {
        let owner = active(&state).and_then(own).map(|bid| sender_id(&bid.owner_id));
        let to = if to == 0 { owner.unwrap_or(self.me) } else { to };
        let auction = Auction { state: Box::new(state), to, words, at: now(), bid: None };
        // One's own bid for the same person is raised at once.
        match owner == Some(to) && !auction.over() {
            true => self.gift_bid(auction, None, window, cx),
            false => self.gift_auction_open(auction, window, cx),
        }
    }

    /// The box itself. While it is open Telegram tells what changes.
    fn gift_auction_open(&mut self, auction: Auction, window: &mut Window, cx: &mut Context<Self>) {
        let (gift, sticker) = (auction.state.gift.id, auction.state.gift.sticker.clone());
        let serial = self.gift_open(Page::Auction(auction), window, cx);
        self.gift_fetch(&sticker, cx);
        let watch = self.client().map(|client| (Watch::begin(client, gift), client));
        cx.spawn(async move |this, cx| {
            if let Some((_, client)) = watch {
                let _ = functions::open_gift_auction(gift, client).await;
            }
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let goes = this.update(cx, |this, cx| {
                    let Some(Page::Auction(auction)) = this.gift_page(serial) else { return false };
                    auction.at = now();
                    cx.notify();
                    true
                });
                if !matches!(goes, Ok(true)) {
                    break;
                }
            }
            // Another box may show it by now.
            if let Some((watch, client)) = watch
                && watch.end()
            {
                let _ = functions::close_gift_auction(gift, client).await;
            }
        })
        .detach();
    }

    /// MakeAuctionBidBox. `letter` is what goes with a new bid.
    pub(super) fn gift_bid(
        &mut self,
        auction: Auction,
        letter: Option<(types::FormattedText, bool)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let first = active(&auction.state).map_or(0, |active| match own(active) {
            Some(bid) if moved(active, letter.is_some(), auction.to).is_none() => bid.star_count,
            _ => least(active),
        });
        let field = self.box_field(t("lng_auction_bid_custom_title"), &first.to_string(), window, cx);
        self.gift_auction_open(Auction { bid: Some(Bid { field, letter }), at: now(), ..auction }, window, cx);
    }

    /// updateGiftAuctionState: whatever box shows that auction shows it now.
    pub fn gift_auction_changed(&mut self, state: types::GiftAuctionState, cx: &mut Context<Self>) {
        let _ = self.open_box(|dialog| {
            if let crate::kit::boxes::Dialog::Pay(bill) = dialog {
                renew(bill, &state);
            }
            // The next one may show it too.
            None::<&mut ()>
        });
        cx.notify();
    }

    /// The bid was not put in, as Telegram has another one or none. Nothing
    /// was paid.
    pub(super) fn gift_bid_anew(&mut self, serial: u64, state: types::GiftAuctionState, window: &mut Window, cx: &mut Context<Self>) {
        self.gift_auction_changed(state, cx);
        let found = self.gift_page(serial).and_then(|page| if let Page::Auction(auction) = page { Some(auction.clone()) } else { None });
        match found {
            Some(auction) if auction.unwritten() && !auction.over() => self.gift_bid_write(serial, auction, window, cx),
            // The box says itself that the auction has ended.
            Some(auction) if auction.over() => self.star_tell(serial, t("own_star_stale").into(), cx),
            _ => self.star_tell(serial, t("own_gift_bid_stale").into(), cx),
        }
    }

    /// The words of a new bid come first, in a box of their own.
    fn gift_bid_write(&mut self, serial: u64, auction: Auction, window: &mut Window, cx: &mut Context<Self>) {
        self.star_close(serial, window, cx);
        self.gift_write(0, auction.to, Thing::Bid(Box::new(auction)), window, cx);
    }

    /// The answer to a bid was lost. Until it is known what has become of it,
    /// the box says so, and its button only asks for that again.
    pub(super) fn gift_bid_lost(&mut self, serial: u64, id: String, cx: &mut Context<Self>) {
        if let Some(bill) = self.star_bill(serial) {
            bill.lose(t("own_star_unknown").into());
            cx.notify();
        }
        self.gift_auction_reread(serial, id, cx);
    }

    /// After a payment that has failed: what has become of the bid
    pub(super) fn gift_auction_reread(&mut self, serial: u64, id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_gift_auction_state(id, client).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(bill) = this.star_bill(serial).filter(|bill| bill.lost) {
                    bill.found(found.is_ok());
                }
                if let Ok(GiftAuctionState::GiftAuctionState(state)) = found {
                    this.gift_auction_changed(state, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The button of both boxes. What is paid is what stands on it.
    pub(super) fn gift_auction_press(&mut self, serial: u64, auction: Auction, window: &mut Window, cx: &mut Context<Self>) {
        if auction.over() {
            return self.star_close(serial, window, cx);
        }
        let id = auction.state.gift.auction_info.as_ref().map(|info| info.id.clone()).unwrap_or_default();
        if self.star_bill(serial).is_some_and(|bill| bill.lost) {
            return self.gift_bid_lost(serial, id, cx);
        }
        let Some(active) = active(&auction.state) else { return };
        let Some(bid) = &auction.bid else {
            return self.gift_write(0, auction.to, Thing::Bid(Box::new(auction)), window, cx);
        };
        if auction.unwritten() {
            return self.gift_bid_write(serial, auction, window, cx);
        }
        let same = moved(active, bid.letter.is_some(), auction.to).is_none();
        let enough = |total: &i64| *total >= least(active) || same && due(active, *total).is_none();
        let Some(total) = auction.total(bid, cx).filter(enough) else {
            let least = least(active);
            let words = tn("lng_auction_bid_minimal", least, &[]);
            return self.star_tell(serial, format!("{words}: {} {STAR}", grouped(least.max(0) as u128)), cx);
        };
        let Some(more) = due(active, total) else { return self.star_close(serial, window, cx) };
        let raised = own(active).is_some();
        let done = tn("lng_auction_bid_done_text", auction.per_round().into(), &[]);
        let head = t(if raised { "lng_auction_bid_increased_title" } else { "lng_auction_bid_placed_title" });
        let act = Act::Bid {
            auction: id,
            gift: auction.state.gift.id,
            total,
            to: auction.recipient(),
            mine: mine(&auction.state),
            letter: bid.letter.clone(),
        };
        self.gift_do(serial, Ask::shown(Sum::Stars(more), act, format!("{head}\n{done}")), window, cx);
    }

    /// AuctionGotGiftsBox: what the user has won there
    fn gift_won(&mut self, gift: types::Gift, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            self.gift_open(Page::Won(super::demo::won()), window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_gift_auction_acquired_gifts(gift.id, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(GiftAuctionAcquiredGifts::GiftAuctionAcquiredGifts(found)) => {
                    this.gift_open(Page::Won(found.gifts), window, cx);
                }
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    // What the boxes look like

    pub(super) fn gift_won_box(&self, bill: &Bill, won: &[types::GiftAuctionAcquiredGift], cx: &mut Context<Self>) -> Div {
        let count = tn("lng_auction_bought_title", won.len() as i64, &[]);
        let parts = won.iter().map(|one| {
            let to = sender_id(&one.receiver_id);
            let mut rows = vec![
                ("lng_credits_box_history_entry_peer", Cell::Text(self.gift_peer_name(to))),
                ("lng_auction_bought_date", Cell::Text(exact(one.date.into()))),
                ("lng_auction_bought_bid", Cell::Text(format!("{} {STAR}", grouped(one.star_count.max(0) as u128)))),
            ];
            if !one.text.text.is_empty() {
                rows.push(("", Cell::Text(one.text.text.clone())));
            }
            let round = one.auction_round_number.to_string();
            let name = t("lng_gift_link_label_gift").to_string();
            let name = match one.unique_gift_number {
                0 => name,
                number => format!("{name} #{number}"),
            };
            let round = tf("lng_auction_bought_in_round", &[("name", &name), ("n", &round)]);
            div()
                .child(div().px(px(24.)).pt(px(12.)).font_weight(FontWeight::SEMIBOLD).child(round))
                .child(self.star_table(bill.serial, rows, cx))
        });
        let list = div().id("gift-won").max_h(px(crate::ui::list_room(120., 460.))).overflow_y_scroll().pb(px(12.)).children(parts.collect::<Vec<_>>());
        self.star_plain(bill, "", cx)
            .child(title(&count).mt(px(-34.)).mb(px(10.)))
            .child(scroll::scrolled("gift-won-scroll", list, |bar| bar.solid()))
    }

    pub(super) fn gift_auction_box(&self, bill: &Bill, auction: &Auction, cx: &mut Context<Self>) -> Div {
        match (active(&auction.state), &auction.bid) {
            (Some(active), Some(bid)) if !auction.over() => self.gift_bid_box(bill, auction, active, bid, cx),
            _ => self.gift_auction_info(bill, auction, cx),
        }
    }

    fn gift_auction_info(&self, bill: &Bill, auction: &Auction, cx: &mut Context<Self>) -> Div {
        let gift = &auction.state.gift;
        let (at, over) = (auction.at, auction.over());
        let number = |count: i32| Cell::Text(grouped(count.max(0) as u128));
        let of = |key, part: i32, all: i32| {
            let [part, all] = [part, all].map(|count| grouped(count.max(0) as u128));
            Cell::Text(tf(key, &[("n", &part), ("amount", &all)]))
        };
        let whole = gift.overall_limits.as_ref().map_or(0, |limits| limits.total_count);
        let (start, end, won) = match &auction.state.state {
            AuctionState::Active(a) => (a.start_date, a.end_date, a.acquired_item_count),
            AuctionState::Finished(a) => (a.start_date, a.end_date, a.acquired_item_count),
        };
        let early = i64::from(start) > at;
        let (starts, ends) = match (over, early) {
            (true, _) => ("lng_gift_link_label_first_sale", "lng_gift_link_label_last_sale"),
            (_, true) => ("lng_auction_starts_label", "lng_auction_end_label"),
            _ => ("lng_auction_start_label", "lng_auction_end_label"),
        };
        let mut rows = vec![(starts, Cell::Text(exact(start.into()))), (ends, Cell::Text(exact(end.into())))];
        match &auction.state.state {
            AuctionState::Finished(a) => {
                if a.average_price > 0 {
                    rows.push(("lng_auction_average_label", Cell::Text(format!("{} {STAR}", grouped(a.average_price as u128)))));
                }
                rows.push(("lng_auction_availability_label", of("lng_auction_availability_value", 0, whole)));
            }
            AuctionState::Active(a) if early => {
                rows.push(("lng_gift_unique_availability_label", number(whole)));
                rows.push(("lng_auction_rounds_label", number(a.total_round_count)));
            }
            AuctionState::Active(a) => {
                rows.push(("lng_auction_round_label", of("lng_auction_round_value", a.current_round_number, a.total_round_count)));
                rows.push(("lng_auction_availability_label", of("lng_auction_availability_value", a.left_item_count, whole)));
            }
        }
        let small = |words: String| {
            div().px(px(24.)).pt(px(8.)).text_center().text_size(px(12.)).text_color(c("windowSubTextFg")).child(emoji::text(&words))
        };
        // The lengths of the rounds are told before the first of them.
        let rounds = active(&auction.state).filter(|_| early).map(|a| {
            let lines = a.rounds.iter().enumerate().map(|(at, round)| {
                let next = a.rounds.get(at + 1).map_or(a.total_round_count.saturating_add(1), |next| next.number);
                let one = next == round.number + 1;
                let n = round.number.to_string();
                let head = match one {
                    true => tf("lng_auction_rounds_exact", &[("n", &n)]),
                    false => tf("lng_auction_rounds_range", &[("n", &n), ("last", &(next - 1).to_string())]),
                };
                let long = span(round.duration, one);
                let long = match round.extend_time > 0 && round.top_winner_count > 0 {
                    true => tf("lng_auction_rounds_extended", &[
                        ("duration", &long),
                        ("increase", &span(round.extend_time, true)),
                        ("n", &round.top_winner_count.to_string()),
                    ]),
                    false => long,
                };
                small(format!("{head}: {long}"))
            });
            div().children(lines.collect::<Vec<_>>())
        });
        let prize = gift.clone();
        let won = (won > 0).then(|| {
            let words = tn("lng_auction_bought", won.into(), &[("emoji", ""), ("arrow", "\u{203a}")]).replace("  ", " ");
            div()
                .id("gift-won-link")
                .pt(px(10.))
                .text_center()
                .cursor_pointer()
                .text_color(c("windowActiveTextFg"))
                .child(words)
                .on_click(cx.listener(move |this, _, window, cx| this.gift_won(prize.clone(), window, cx)))
        });
        let (button, left) = match () {
            _ if over => (t("lng_box_ok"), None),
            _ if early => {
                let time = clock(i64::from(start) - at);
                (t("lng_auction_join_early_bid"), Some(tf("lng_auction_join_starts_in", &[("time", &time)])))
            }
            _ => {
                let minutes = (i64::from(end) - at + 59) / 60;
                let (hours, rest) = ((minutes / 60).to_string(), (minutes % 60).to_string());
                let time = match minutes / 60 {
                    0 => tf("lng_auction_join_time_small", &[("minutes", &rest)]),
                    _ => tf("lng_auction_join_time_medium", &[("hours", &hours), ("minutes", &rest)]),
                };
                (t("lng_auction_join_button"), Some(tf("lng_auction_join_time_left", &[("time", &time)])))
            }
        };
        self.star_sheet(bill, cx)
            .child(div().mt(px(24.)).flex().justify_center().child(self.gift_picture(&gift.sticker, 120.)))
            .child(title(t(if early { "lng_auction_preview_name" } else { "lng_auction_about_title" })))
            .when(!over, |el| el.child(centered(t("lng_auction_about_subtitle"))))
            .child(self.star_table(bill.serial, rows, cx))
            .children(rounds)
            .children(won)
            .child(self.star_button(bill, button, cx))
            .children(left.map(|left| small(left).pt(px(0.))))
    }

    /// One bid: the place, whose it is, and the stars
    fn gift_bid_row(&self, place: String, user: i64, stars: i64) -> Div {
        let name = self.gift_peer_name(user);
        div()
            .h(px(40.))
            .px(px(24.))
            .flex()
            .items_center()
            .gap(px(10.))
            .child(div().w(px(28.)).text_center().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&place)))
            .child(avatar(user, &name, self.star_photo(user).as_ref(), 30.))
            .child(div().flex_1().min_w_0().truncate().child(emoji::text(&name)))
            .child(div().child(emoji::text(&format!("{STAR} {}", grouped(stars.max(0) as u128)))))
    }

    fn gift_bid_box(&self, bill: &Bill, auction: &Auction, active: &types::AuctionStateActive, bid: &Bid, cx: &mut Context<Self>) -> Div {
        let (serial, per_round) = (bill.serial, auction.per_round());
        let early = i64::from(active.start_date) > auction.at;
        let (least, mine) = (least(active), own(active));
        let total = auction.total(bid, cx).unwrap_or(0);
        // MakeStarSelectInfoBlocks: three of them in a row
        let block = |id: &'static str, big: String, small: String| -> Stateful<Div> {
            div()
                .id(id)
                .flex_1()
                .py(px(8.))
                .rounded(px(10.))
                .bg(c("windowBgOver"))
                .flex()
                .flex_col()
                .items_center()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&big)))
                .child(div().text_size(px(12.)).text_color(c("windowSubTextFg")).child(small))
        };
        let typed_in = bid.field.clone();
        let smallest = block("gift-bid-least", format!("{STAR} {}", grouped(least as u128)), tn("lng_auction_bid_minimal", least, &[]))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _, _, cx| {
                if this.star_bill(serial).is_some_and(|bill| bill.busy.is_none()) {
                    typed_in.update(cx, |field, cx| field.set(&least.to_string(), cx));
                }
            }));
        let (until, words) = match early {
            true => (active.start_date, "lng_auction_bid_before_start"),
            false => (active.current_round_end_date, "lng_auction_bid_until"),
        };
        let blocks = div()
            .px(px(22.))
            .pt(px(14.))
            .flex()
            .gap(px(10.))
            .child(smallest)
            .child(block("gift-bid-until", clock(i64::from(until) - auction.at), t(words).into()))
            .child(block("gift-bid-left", grouped(active.left_item_count.max(0) as u128), tn("lng_auction_bid_left", active.left_item_count.into(), &[])));
        let head = |words: &str| {
            div().px(px(24.)).pt(px(14.)).pb(px(2.)).font_weight(FontWeight::SEMIBOLD).text_color(c("windowActiveTextFg")).child(words.to_string())
        };
        let place = place(active, total);
        let sets = due(active, total).is_some();
        let state = match () {
            _ if early || sets => "lng_auction_bid_your_title",
            _ if place <= per_round => "lng_auction_bid_your_winning",
            _ => "lng_auction_bid_your_outbid",
        };
        // The highest bids, with one's own among them
        let mut top: Vec<(i64, i64)> = active.top_bidder_user_ids.iter().copied().zip(active.bid_levels.iter().map(|level| level.star_count)).collect();
        top.retain(|(user, _)| *user != self.me);
        if total > 0 {
            let at = top.iter().position(|(_, stars)| *stars < total).unwrap_or(top.len());
            if at == (place.max(1) - 1) as usize {
                top.insert(at, (self.me, total));
            }
        }
        let medals = ["\u{1f947}", "\u{1f948}", "\u{1f949}"];
        let winners = top.into_iter().take(TOP).zip(medals).map(|((user, stars), medal)| self.gift_bid_row(medal.into(), user, stars));
        // Another person would get the gift from now on.
        let was = moved(active, bid.letter.is_some(), auction.to);
        let changes = was.map(|was| {
            let already = match was == self.me {
                true => t("lng_auction_change_already_me").to_string(),
                false => tf("lng_auction_change_already", &[("name", &format!("**{}**", self.gift_peer_name(was)))]),
            };
            let now = match auction.to == self.me {
                true => t("lng_auction_change_to_me").to_string(),
                false => tf("lng_auction_change_to", &[("name", &format!("**{}**", self.gift_peer_name(auction.to)))]),
            };
            centered(emoji::rich(&format!("{already} {now}"))).pt(px(8.))
        });
        let button = match (mine, due(active, total)) {
            _ if auction.unwritten() => t("lng_auction_join_bid").into(),
            (_, Some(stars)) => put(mine.is_some(), stars),
            (Some(_), None) if was.is_none() => t("lng_box_ok").into(),
            _ => t("lng_auction_join_bid").into(),
        };
        let note = format!("{} {}", tn("lng_auction_about_bid_about", per_round.into(), &[]), t("lng_auction_about_missed_about"));
        self.star_sheet(bill, cx)
            .child(title(t(if early { "lng_auction_bid_title_early" } else { "lng_auction_bid_title" })).mt(px(46.)))
            .child(centered(tn("lng_auction_bid_subtitle", per_round.into(), &[])).text_color(c("windowSubTextFg")))
            .child(blocks)
            .child(div().px(px(24.)).pt(px(14.)).child(field(&bid.field)))
            .child(head(t(state)))
            .child(self.gift_bid_row(place.to_string(), self.me, total))
            .child(head(t("lng_auction_bid_winners_title")))
            .children(winners.collect::<Vec<_>>())
            .child(div().px(px(24.)).pt(px(8.)).text_size(px(12.)).text_color(c("windowSubTextFg")).child(note))
            .child(centered(emoji::rich(&format!("{}: **{}**", t("lng_credits_box_history_entry_peer"), self.gift_peer_name(auction.recipient())))).pt(px(8.)))
            .children(changes)
            .child(self.star_button(bill, button, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bids(own: Option<(i64, bool)>) -> types::AuctionStateActive {
        let types::GiftAuctionState { state, .. } = super::super::demo::auction(own.map(|(stars, _)| (stars, 1)));
        let AuctionState::Active(mut active) = state else { panic!("it goes on") };
        if let (Some(bid), Some((_, back))) = (&mut active.user_bid, own) {
            bid.was_returned = back;
        }
        active.bid_levels = [(900, 1), (700, 2), (400, 10)]
            .map(|(star_count, position)| types::AuctionBid { star_count, bid_date: 50, position })
            .into();
        active
    }

    #[test]
    fn only_the_difference_is_paid() {
        assert_eq!(due(&bids(None), 500), Some(500));
        assert_eq!(due(&bids(Some((300, false))), 500), Some(200));
        // No higher bid, nothing to pay.
        assert_eq!(due(&bids(Some((500, false))), 500), None);
        assert_eq!(due(&bids(Some((500, false))), 400), None);
        // Those stars are back on the balance, so all of it is paid.
        assert_eq!(due(&bids(Some((300, true))), 500), Some(500));
        assert_eq!(due(&bids(Some((i64::MIN, false))), i64::MAX), None);
    }

    #[test]
    fn another_person_is_told_about() {
        let mine = bids(Some((300, false)));
        let was = sender_id(&own(&mine).unwrap().owner_id);
        assert_eq!(moved(&mine, true, was + 1), Some(was));
        assert_eq!(moved(&mine, true, was), None);
        // A raise keeps whoever it was for, and what came back is no bid.
        assert_eq!(moved(&mine, false, was + 1), None);
        assert_eq!(moved(&bids(Some((300, true))), true, was + 1), None);
        assert_eq!(moved(&bids(None), true, was + 1), None);
    }

    #[test]
    fn a_bid_is_paid_only_while_it_is_the_one_that_was_shown() {
        // 300 stars for 1 (Alice), raised to 500.
        let state = |own: Option<(i64, i64)>| super::super::demo::auction(own);
        let shown = Some((300, 1));
        assert!(agreed(&state(Some((300, 1))), shown, true, 500, 200));
        // The same sum is for 2 (Bob) by now, or another sum is in.
        assert!(!agreed(&state(Some((300, 2))), shown, true, 500, 200));
        assert!(!agreed(&state(Some((400, 1))), shown, true, 500, 200));
        assert!(!agreed(&state(Some((500, 1))), shown, true, 500, 200));
        // It has won or is back: that is no raise, and costs all of it.
        assert!(!agreed(&state(None), shown, true, 500, 200));
        assert!(!agreed(&state(None), None, true, 500, 500));
        // The box for a raise names whoever it is for by now.
        assert_eq!([gets(&state(shown), true, 1), gets(&state(Some((300, 2))), true, 1)], [1, 2]);
        assert_eq!([gets(&state(shown), false, 2), gets(&state(None), true, 1)], [2, 1]);
        // A first bid, where nothing was in and nothing is now
        assert!(agreed(&state(None), None, false, 500, 500));
        assert!(!agreed(&state(Some((300, 1))), None, false, 500, 500));
        assert!(!agreed(&state(None), None, false, 500, 200));
    }

    #[test]
    fn a_lost_bid_stays_lost_until_it_is_read() {
        let state = |own| super::super::demo::auction(own);
        let auction = Auction { state: Box::new(state(Some((300, 1)))), to: 1, words: true, at: 0, bid: None };
        let page = crate::stars::sheet::Page::Gift(Box::new(Page::Auction(auction)));
        let mut bill = Bill::new(1, page);
        let shown = |bill: &Bill| match &bill.page {
            crate::stars::sheet::Page::Gift(page) => match &**page {
                Page::Auction(auction) => mine(&auction.state),
                _ => None,
            },
            _ => None,
        };
        let (old, new) = (Some((300, 1)), Some((500, 1)));
        bill.lose("unknown".into());
        renew(&mut bill, &state(new));
        assert_eq!((shown(&bill), bill.told.as_deref()), (old, Some("unknown")));
        // It could not be read. An update that comes now says nothing of it either.
        bill.found(false);
        renew(&mut bill, &state(new));
        assert!(bill.lost && shown(&bill) == old && bill.told.as_deref() == Some("unknown"));
        bill.found(true);
        renew(&mut bill, &state(new));
        // The button can be pressed again after a moment only.
        assert!(!bill.lost && shown(&bill) == new && !bill.may_press());
    }

    #[test]
    fn an_auction_is_left_with_the_last_box_that_shows_it() {
        let old = Watch::begin(-7, 1);
        let new = Watch::begin(-7, 1);
        let other = Watch::begin(-7, 2);
        // The old one notices a second later that it is closed.
        assert!(!old.end());
        assert!(other.end());
        assert!(new.end());
        assert!(Watch::begin(-7, 1).end());
    }

    #[test]
    fn a_bid_finds_its_place() {
        let free = bids(None);
        assert_eq!(place(&free, 1_000), 1);
        assert_eq!(place(&free, 800), 2);
        // An equal one that was there before stays over it.
        assert_eq!(place(&free, 700), 10);
        assert_eq!(place(&free, 10), 11);
    }
}
