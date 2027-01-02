//! The collectible gifts that others sell: star_gift_resale_box.cpp.

use super::{
    Page,
    deal::{Sum, resale},
    look,
    tile::{Tile, grid},
    view::{View, bare},
};
use crate::{
    kit::{
        emoji,
        lang::{t, tf, tn},
        scroll,
        theme::c,
    },
    stars::{sender_id, sheet::{Bill, WIDE}},
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{GiftForResaleOrder, GiftsForResale, SentGift, UpgradedGiftAttributeId as Id},
    functions, types,
};

/// How many come at once
const PART: i32 = 30;

#[derive(Clone)]
pub struct Market {
    /// What they were before
    kind: types::Gift,
    title: String,
    /// Whom one is bought for
    to: i64,
    order: usize,
    /// Of what kind they have to be
    chosen: Vec<Id>,
    /// Which of the three filters is open
    filter: Option<usize>,
    found: Option<Vec<types::GiftForResale>>,
    total: i32,
    next: String,
    models: Vec<types::UpgradedGiftModelCount>,
    backdrops: Vec<types::UpgradedGiftBackdropCount>,
    symbols: Vec<types::UpgradedGiftSymbolCount>,
    failed: Option<String>,
    /// Another number for every question, so that a late answer to an older
    /// one does not fill the list
    asked: u64,
    waits: bool,
}

/// How they are sorted: by price, by date, by number
const ORDERS: [&str; 3] = [
    "lng_gift_resale_sort_price",
    "lng_gift_resale_sort_date",
    "lng_gift_resale_sort_number",
];

fn model(one: &types::UpgradedGiftModelCount) -> Id {
    Id::Model(types::UpgradedGiftAttributeIdModel { sticker_id: one.model.sticker.id })
}

fn backdrop(one: &types::UpgradedGiftBackdropCount) -> Id {
    Id::Backdrop(types::UpgradedGiftAttributeIdBackdrop { backdrop_id: one.backdrop.id })
}

fn symbol(one: &types::UpgradedGiftSymbolCount) -> Id {
    Id::Symbol(types::UpgradedGiftAttributeIdSymbol { sticker_id: one.symbol.sticker.id })
}

/// Which of the three filters it belongs to
fn kind(id: &Id) -> usize {
    match id {
        Id::Model(_) => 0,
        Id::Backdrop(_) => 1,
        Id::Symbol(_) => 2,
    }
}

impl Market {
    /// What is asked: the order and the filters as they are now
    fn question(&self) -> (i64, GiftForResaleOrder, Vec<Id>, String) {
        let order = [GiftForResaleOrder::Price, GiftForResaleOrder::PriceChangeDate, GiftForResaleOrder::Number];
        (self.kind.id, order[self.order % 3].clone(), self.chosen.clone(), self.next.clone())
    }

    /// An answer. Those that belong to another question are dropped.
    fn take(&mut self, asked: u64, found: types::GiftsForResale) -> bool {
        if asked != self.asked {
            return false;
        }
        self.waits = false;
        (self.total, self.next) = (found.total_count, found.next_offset);
        // They come with the first part only, and for all the gifts.
        if !found.models.is_empty() {
            (self.models, self.backdrops, self.symbols) = (found.models, found.backdrops, found.symbols);
        }
        let all = self.found.get_or_insert_default();
        for one in found.gifts {
            if !all.iter().any(|old| old.gift.id == one.gift.id) {
                all.push(one);
            }
        }
        true
    }

    fn turn(&mut self, id: Id) {
        match self.chosen.iter().position(|one| *one == id) {
            Some(at) => _ = self.chosen.remove(at),
            None => self.chosen.push(id),
        }
    }
}

impl Rustgram {
    pub(super) fn gift_market(&mut self, kind: types::Gift, title: String, to: i64, window: &mut Window, cx: &mut Context<Self>) {
        let market = Market {
            kind,
            title,
            to,
            order: 0,
            chosen: Vec::new(),
            filter: None,
            found: None,
            total: 0,
            next: String::new(),
            models: Vec::new(),
            backdrops: Vec::new(),
            symbols: Vec::new(),
            failed: None,
            asked: 0,
            waits: false,
        };
        let serial = self.gift_open(Page::Market(market), window, cx);
        self.gift_market_load(serial, true, cx);
    }

    /// The order or a filter is changed, and with `anew` the list is asked for
    /// once more.
    fn gift_market_turn(&mut self, serial: u64, anew: bool, cx: &mut Context<Self>, turn: impl FnOnce(&mut Market)) {
        if let Some(Page::Market(market)) = self.gift_page(serial) {
            turn(market);
        }
        if anew {
            self.gift_market_load(serial, true, cx);
        }
        cx.notify();
    }

    /// `anew` after the order or the filters have changed; else the next part.
    fn gift_market_load(&mut self, serial: u64, anew: bool, cx: &mut Context<Self>) {
        let Some(Page::Market(market)) = self.gift_page(serial) else { return };
        if anew {
            (market.found, market.next, market.failed) = (None, String::new(), None);
        } else if market.waits || market.next.is_empty() {
            return;
        }
        (market.asked, market.waits) = (market.asked + 1, true);
        let (asked, (gift, order, chosen, offset)) = (market.asked, market.question());
        cx.notify();
        let Some(client) = self.client() else {
            return self.gift_market_came(serial, asked, Ok(super::demo::market(&order, &chosen)), cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::search_gifts_for_resale(gift, order, false, chosen, offset, PART, client).await;
            let found = found.map(|GiftsForResale::GiftsForResale(found)| found);
            let _ = this.update(cx, |this, cx| this.gift_market_came(serial, asked, found, cx));
        })
        .detach();
    }

    fn gift_market_came(&mut self, serial: u64, asked: u64, found: Result<types::GiftsForResale, types::Error>, cx: &mut Context<Self>) {
        let pictures: Vec<types::Sticker> = found.as_ref().map_or(Vec::new(), |found| {
            let gifts = found.gifts.iter().flat_map(|one| [one.gift.model.sticker.clone(), one.gift.symbol.sticker.clone()]);
            let models = found.models.iter().map(|one| one.model.sticker.clone());
            gifts.chain(models).chain(found.symbols.iter().map(|one| one.symbol.sticker.clone())).collect()
        });
        let Some(Page::Market(market)) = self.gift_page(serial) else { return };
        match found {
            Ok(found) => {
                if !market.take(asked, found) {
                    return;
                }
            }
            Err(error) if asked == market.asked => {
                market.waits = false;
                market.failed = Some(tf("own_did_not_work", &[("reason", &error.message)]));
            }
            Err(_) => return,
        }
        for sticker in &pictures {
            self.gift_fetch(sticker, cx);
        }
        cx.notify();
    }

    pub(super) fn gift_market_box(&self, bill: &Bill, market: &Market, cx: &mut Context<Self>) -> Div {
        let serial = bill.serial;
        // giftBoxResaleTabs: 24 high, 8 between them
        let tab = |id: usize, words: String, on: bool| {
            div()
                .id(("gift-market-tab", id))
                .h(px(24.))
                .px(px(10.))
                .rounded_full()
                .flex()
                .items_center()
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if on { "windowActiveTextFg" } else { "windowSubTextFg" }))
                .bg(c(if on { "lightButtonBgOver" } else { "windowBgOver" }))
                .child(words)
        };
        let count = |at: usize| market.chosen.iter().filter(|id| kind(id) == at).count() as i64;
        let names = [
            ("lng_gift_resale_model", "lng_gift_resale_models"),
            ("lng_gift_resale_backdrop", "lng_gift_resale_backdrops"),
            ("lng_gift_resale_symbol", "lng_gift_resale_symbols"),
        ];
        let filters = names.into_iter().enumerate().map(|(at, (one, many))| {
            let words = match count(at) {
                0 => t(one).to_string(),
                count => tn(many, count, &[]),
            };
            let open = market.filter == Some(at);
            let next = if open { None } else { Some(at) };
            tab(at + 1, words, open || count(at) > 0)
                .on_click(cx.listener(move |this, _, _, cx| this.gift_market_turn(serial, false, cx, |market| market.filter = next)))
        });
        let filters: Vec<_> = filters.collect();
        let sorted = tab(0, t(ORDERS[market.order % 3]).into(), false)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.gift_market_turn(serial, true, cx, |market| market.order = (market.order + 1) % ORDERS.len())
            }));
        let bar = div().px(px(11.)).pt(px(10.)).pb(px(8.)).flex().flex_wrap().gap(px(8.)).child(sorted).children(filters);

        let (columns, side) = grid(WIDE, 100.);
        let quiet = |words: String| div().py(px(30.)).text_center().text_color(c("windowSubTextFg")).child(words);
        let body: Div = match (market.filter, &market.found, &market.failed) {
            (Some(at), _, _) => self.gift_market_filter(serial, market, at, cx),
            (_, _, Some(failed)) => quiet(failed.clone()),
            (_, None, _) => quiet(t("lng_contacts_loading").into()),
            (_, Some(found), _) if found.is_empty() => quiet(t("lng_gift_resale_search_none").into()),
            (_, Some(found), _) => {
                let rows = found.chunks(columns).enumerate().map(|(row, gifts)| {
                    let tiles: Vec<_> = gifts
                        .iter()
                        .enumerate()
                        .map(|(at, one)| {
                            let gift = SentGift::Upgraded(types::SentGiftUpgraded { gift: one.gift.clone() });
                            let words = resale(&one.gift).and_then(Sum::text).unwrap_or_default();
                            let tile = Tile { words, ..Tile::default() };
                            let (one, to) = (one.clone(), market.to);
                            self.gift_tile(("gift-resold", row * columns + at), &gift, &tile, (side, 140.)).on_click(cx.listener(
                                move |this, _, window, cx| {
                                    let owner = one.gift.owner_id.as_ref().map_or(0, sender_id);
                                    let mut gift = bare(SentGift::Upgraded(types::SentGiftUpgraded { gift: one.gift.clone() }));
                                    gift.received_gift_id = one.received_gift_id.clone();
                                    let mine = owner == this.me && !gift.received_gift_id.is_empty();
                                    this.gift_show(View { gift, owner, mine, sent: false, to }, window, cx);
                                },
                            ))
                        })
                        .collect();
                    div().flex().gap(px(10.)).children(tiles)
                });
                let more = (!market.next.is_empty()).then(|| {
                    div()
                        .id("gift-market-more")
                        .py(px(8.))
                        .text_center()
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowActiveTextFg"))
                        .child(t(if market.waits { "lng_contacts_loading" } else { "lng_stories_show_more" }))
                        .on_click(cx.listener(move |this, _, _, cx| this.gift_market_load(serial, false, cx)))
                });
                div().px(px(11.)).flex().flex_col().gap(px(8.)).children(rows).children(more)
            }
        };
        let list = div().id("gift-market").h(px(460.)).overflow_y_scroll().pb(px(12.)).child(body);
        let told = match market.total {
            0 => t("lng_gift_resale_count_none").to_string(),
            total => tn("lng_gift_resale_count", total.into(), &[]),
        };
        let name = if market.title.is_empty() { t("lng_gift_stars_resale").to_string() } else { market.title.clone() };
        self.star_sheet(bill, cx)
            .child(
                div()
                    .h(px(56.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .child(div().text_size(px(15.)).line_height(px(20.)).font_weight(FontWeight::SEMIBOLD).child(name))
                    .when(market.found.is_some(), |el| {
                        el.child(div().text_size(px(12.)).text_color(c("windowSubTextFg")).child(told))
                    }),
            )
            .child(bar)
            .child(scroll::scrolled("gift-market-scroll", list, |bar| bar.solid()))
    }

    /// The values of one filter: one or several can be chosen
    fn gift_market_filter(&self, serial: u64, market: &Market, at: usize, cx: &mut Context<Self>) -> Div {
        let picture = |sticker: &types::Sticker| self.gift_picture(sticker, 28.);
        let rows: Vec<(Id, Div, String, i32)> = match at {
            0 => market.models.iter().map(|one| (model(one), picture(&one.model.sticker), one.model.name.clone(), one.total_count)).collect(),
            1 => market
                .backdrops
                .iter()
                .map(|one| {
                    let ball = div().size(px(28.)).rounded_full().bg(look::color(one.backdrop.colors.center_color));
                    (backdrop(one), ball, one.backdrop.name.clone(), one.total_count)
                })
                .collect(),
            _ => market.symbols.iter().map(|one| (symbol(one), picture(&one.symbol.sticker), one.symbol.name.clone(), one.total_count)).collect(),
        };
        let row = |id: usize| {
            div().id(("gift-market-row", id)).h(px(40.)).px(px(22.)).flex().items_center().gap(px(12.)).cursor_pointer().hover(|s| s.bg(c("windowBgOver")))
        };
        let all = row(0)
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("windowActiveTextFg"))
            .child(t("lng_gift_resale_filter_all"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.gift_market_turn(serial, true, cx, |market| market.chosen.retain(|id| kind(id) != at))
            }));
        let none = !market.chosen.iter().any(|id| kind(id) == at);
        div().child(all).children(rows.into_iter().enumerate().map(|(index, (id, picture, name, count))| {
            let on = none || market.chosen.contains(&id);
            row(index + 1)
                .child(picture)
                .child(div().flex_1().truncate().child(emoji::text(&name)))
                .child(div().text_color(c("windowSubTextFg")).child(count.to_string()))
                .child(div().w(px(18.)).children(on.then(crate::groups::manage::mark)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    let id = id.clone();
                    this.gift_market_turn(serial, true, cx, |market| market.turn(id))
                }))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::{super::demo, *};

    fn market() -> Market {
        Market {
            kind: demo::gift(3, 2, 500, None),
            title: String::new(),
            to: 0,
            order: 0,
            chosen: Vec::new(),
            filter: None,
            found: None,
            total: 0,
            next: String::new(),
            models: Vec::new(),
            backdrops: Vec::new(),
            symbols: Vec::new(),
            failed: None,
            asked: 2,
            waits: true,
        }
    }

    #[test]
    fn a_late_answer_does_not_fill_another_list() {
        let found = || demo::market(&GiftForResaleOrder::Price, &[]);
        let mut market = market();
        assert!(!market.take(1, found()));
        assert!(market.found.is_none() && market.waits);
        assert!(market.take(2, found()));
        let count = market.found.as_ref().unwrap().len();
        assert!(count > 0 && !market.waits);
        // The same gift again is not another one.
        market.take(2, found());
        assert_eq!(market.found.unwrap().len(), count);
    }

    #[test]
    fn a_filter_is_turned_on_and_off() {
        let mut market = market();
        let of = |backdrop_id| Id::Backdrop(types::UpgradedGiftAttributeIdBackdrop { backdrop_id });
        market.turn(of(1));
        market.turn(of(2));
        market.turn(of(1));
        assert_eq!(market.chosen, [of(2)]);
        assert_eq!(market.question().2, [of(2)]);
    }
}
