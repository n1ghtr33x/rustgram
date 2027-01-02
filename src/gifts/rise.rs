//! A gift becomes a collectible one. What it may look like goes by while the
//! price is asked: UpgradeBox of star_gift_box.cpp, and all the variants:
//! star_gift_preview_box.cpp.

use super::{
    Page,
    deal::{Act, Ask, Sum},
    look,
    tile::grid,
    view::{Cover, View, rarity},
};
use crate::{
    kit::{
        boxes::checkbox,
        emoji,
        icons::icon,
        lang::{t, tf, tn},
        scroll,
        theme::c,
    },
    messages::reactions::pixels,
    stars::{sender_id, sheet::{Bill, WIDE, centered}},
    telegram::model::now,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use std::{sync::Arc, time::Duration};
use tdlib_rs::{
    enums::{GiftUpgradePreview, GiftUpgradeVariants, SentGift, UpgradedGiftAttributeRarity},
    functions, types,
};

/// For how many seconds one of the examples is shown: kSwitchTimeout
const PERIOD: usize = 3;

#[derive(Clone)]
pub struct Rise {
    /// What it is before
    kind: types::Gift,
    /// Which of the own gifts it is; empty where somebody else has it
    id: String,
    owner: i64,
    /// What tells Telegram which gift of somebody is meant
    hash: String,
    /// The upgrade was paid for with the gift.
    paid: bool,
    /// Whether the names stay on it, and nothing where there are none to keep
    keep: Option<bool>,
    /// Whether words go with the names
    words: bool,
    own: bool,
    looks: Option<Arc<types::GiftUpgradePreview>>,
    failed: Option<String>,
    /// The seconds since the box is open
    turn: usize,
    /// The moment whose price is on the button: that price is paid.
    at: i64,
}

/// Every model, backdrop and symbol a gift can get
#[derive(Clone)]
pub struct Variants {
    found: Option<Arc<types::GiftUpgradeVariants>>,
    failed: Option<String>,
    tab: usize,
}

/// What an upgrade costs at this moment, and when it gets cheaper. `first` is
/// what the gift itself has told.
fn cost(changes: &[types::GiftUpgradePrice], first: i64, now: i64) -> (i64, Option<i64>) {
    let past = changes.iter().filter(|change| i64::from(change.date) <= now).max_by_key(|change| change.date);
    let next = changes.iter().filter(|change| i64::from(change.date) > now).min_by_key(|change| change.date);
    (past.map_or(first, |change| change.star_count), next.map(|change| i64::from(change.date) - now))
}

/// Minutes and seconds, as on a clock
pub(super) fn clock(seconds: i64) -> String {
    let seconds = seconds.max(0);
    match seconds / 3600 {
        0 => format!("{}:{:02}", seconds / 60, seconds % 60),
        hours => format!("{hours}:{:02}:{:02}", seconds % 3600 / 60, seconds % 60),
    }
}

impl Rise {
    /// The price that the box shows, and when it goes down
    fn price(&self) -> (Sum, Option<i64>) {
        if self.paid {
            return (Sum::Free, None);
        }
        let changes = self.looks.as_ref().map_or(&[][..], |looks| &looks.next_prices);
        let (stars, next) = cost(changes, self.kind.upgrade_star_count, self.at);
        (Sum::Stars(stars), next)
    }
}

impl Rustgram {
    /// ShowStarGiftUpgradeBox: of an own gift, or of one that somebody has got
    /// from the user
    pub(super) fn gift_rise(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) {
        let SentGift::Regular(types::SentGiftRegular { gift: kind }) = &view.gift.gift else { return };
        let gift = &view.gift;
        let rise = Rise {
            kind: kind.clone(),
            id: if view.mine { gift.received_gift_id.clone() } else { String::new() },
            owner: view.owner,
            hash: gift.prepaid_upgrade_hash.clone(),
            paid: view.mine && gift.prepaid_upgrade_star_count > 0,
            keep: view.mine.then_some(false),
            words: !gift.text.text.is_empty(),
            own: gift.sender_id.as_ref().is_none_or(|from| sender_id(from) == self.me),
            looks: None,
            failed: None,
            turn: 0,
            at: now(),
        };
        let id = kind.id;
        let serial = self.gift_open(Page::Rise(rise), window, cx);
        cx.spawn(async move |this, cx| {
            // The clock goes and the examples come until the box is closed.
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                let goes = this.update(cx, |this, cx| {
                    let Some(Page::Rise(rise)) = this.gift_page(serial) else { return false };
                    (rise.turn, rise.at) = (rise.turn + 1, now());
                    cx.notify();
                    true
                });
                if !matches!(goes, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        let Some(client) = self.client() else { return self.gift_looks(serial, Ok(super::demo::looks()), cx) };
        cx.spawn(async move |this, cx| {
            let found = functions::get_gift_upgrade_preview(id, client).await;
            let found = found.map(|GiftUpgradePreview::GiftUpgradePreview(looks)| looks);
            let _ = this.update(cx, |this, cx| this.gift_looks(serial, found, cx));
        })
        .detach();
    }

    fn gift_looks(&mut self, serial: u64, found: Result<types::GiftUpgradePreview, types::Error>, cx: &mut Context<Self>) {
        let pictures: Vec<types::Sticker> = found.as_ref().map_or(Vec::new(), |looks| {
            let symbols = looks.symbols.iter().map(|one| one.sticker.clone());
            looks.models.iter().map(|one| one.sticker.clone()).chain(symbols).collect()
        });
        let Some(Page::Rise(rise)) = self.gift_page(serial) else { return };
        match found {
            Ok(looks) => rise.looks = Some(Arc::new(looks)),
            Err(error) => rise.failed = Some(tf("own_did_not_work", &[("reason", &error.message)])),
        }
        for sticker in &pictures {
            self.gift_fetch(sticker, cx);
        }
        cx.notify();
    }

    /// The button of that box. The price is that on it.
    pub(super) fn gift_risen(&mut self, serial: u64, rise: Rise, window: &mut Window, cx: &mut Context<Self>) {
        // Without the answer about the prices nothing says what it costs.
        if rise.looks.is_none() {
            return;
        }
        let (price, _) = rise.price();
        let (act, done) = match rise.id.is_empty() {
            false => (Act::Upgrade { id: rise.id, keep: rise.keep == Some(true) }, String::new()),
            true => {
                let name = self.gift_peer_name(rise.owner);
                let about = if rise.owner < 0 { "lng_gift_upgrade_gifted_about_channel" } else { "lng_gift_upgrade_gifted_about" };
                let done = format!("{}\n{}", t("lng_gift_upgrade_gifted_title"), tf(about, &[("name", &name)]));
                (Act::Prepay { owner: rise.owner, hash: rise.hash }, done)
            }
        };
        let ask = Ask { face: 0, title: String::new(), words: String::new(), button: String::new(), price, act, done };
        self.gift_do(serial, ask, window, cx);
    }

    /// Everything a gift can become: StarGiftPreviewBox
    pub(super) fn gift_variants(&mut self, gift: i64, window: &mut Window, cx: &mut Context<Self>) {
        let serial = self.gift_open(Page::Variants(Variants { found: None, failed: None, tab: 0 }), window, cx);
        let put = move |this: &mut Self, found: Result<types::GiftUpgradeVariants, types::Error>, cx: &mut Context<Self>| {
            let pictures: Vec<types::Sticker> = found.as_ref().map_or(Vec::new(), |all| {
                all.models.iter().map(|one| one.sticker.clone()).chain(all.symbols.iter().map(|one| one.sticker.clone())).collect()
            });
            let Some(Page::Variants(page)) = this.gift_page(serial) else { return };
            match found {
                Ok(found) => page.found = Some(Arc::new(found)),
                Err(error) => page.failed = Some(tf("own_did_not_work", &[("reason", &error.message)])),
            }
            for sticker in &pictures {
                this.gift_fetch(sticker, cx);
            }
            cx.notify();
        };
        let Some(client) = self.client() else { return put(self, Ok(super::demo::variants()), cx) };
        cx.spawn(async move |this, cx| {
            let found = functions::get_upgraded_gift_variants(gift, true, false, client).await;
            let found = found.map(|GiftUpgradeVariants::GiftUpgradeVariants(found)| found);
            let _ = this.update(cx, |this, cx| put(this, found, cx));
        })
        .detach();
    }

    pub(super) fn gift_rise_box(&self, bill: &Bill, rise: &Rise, cx: &mut Context<Self>) -> Div {
        let serial = bill.serial;
        let (own, name) = (!rise.id.is_empty(), self.gift_peer_name(rise.owner));
        let channel = rise.owner < 0;
        let head = t(if own { "lng_gift_upgrade_title" } else { "lng_gift_upgrade_preview_title" });
        let about = match (own, channel) {
            (true, _) => t("lng_gift_upgrade_about").to_string(),
            (_, true) => tf("lng_gift_upgrade_preview_about_channel", &[("name", &name)]),
            _ => tf("lng_gift_upgrade_preview_about", &[("name", &name)]),
        };
        let example = rise.looks.as_ref().and_then(|looks| {
            let at = rise.turn / PERIOD;
            let one = |count: usize| at % count.max(1);
            let model = looks.models.get(one(looks.models.len()))?;
            let symbol = looks.symbols.get(one(looks.symbols.len()))?;
            let backdrop = looks.backdrops.get(one(looks.backdrops.len()))?;
            Some(Cover { model: &model.sticker, symbol: &symbol.sticker, colors: &backdrop.colors, title: head.into(), about: about.clone() })
        });
        let sheet = match &example {
            Some(example) => div().relative().flex().flex_col().pb(px(12.)).child(self.gift_cover(serial, example, 250., None, false, cx)),
            None => self.star_plain(bill, head, cx).child(centered(emoji::text(&about))),
        };
        let parts: [(&str, &str, [&str; 3]); 3] = [
            ("menu_unique", "lng_gift_upgrade_unique_title", ["lng_gift_upgrade_unique_about", "lng_gift_upgrade_unique_about_user", "lng_gift_upgrade_unique_about_channel"]),
            ("chat_input_replace", "lng_gift_upgrade_transferable_title", ["lng_gift_upgrade_transferable_about", "lng_gift_upgrade_transferable_about_user", "lng_gift_upgrade_transferable_about_channel"]),
            ("menu_tag_sell", "lng_gift_upgrade_tradable_title", ["lng_gift_upgrade_tradable_about", "lng_gift_upgrade_tradable_about_user", "lng_gift_upgrade_tradable_about_channel"]),
        ];
        let which = match (own, channel) {
            (true, _) => 0,
            (_, false) => 1,
            _ => 2,
        };
        let lines = parts.map(|(sign, head, about)| {
            div().flex().gap(px(14.)).child(icon(sign, c("windowBoldFg"), pixels())).child(
                div().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(t(head))).child(
                    div().text_color(c("windowSubTextFg")).child(emoji::text(&tf(about[which], &[("name", &name)]))),
                ),
            )
        });
        let gift = rise.kind.id;
        let all = div()
            .id("gift-variants")
            .mt(px(12.))
            .flex()
            .justify_center()
            .cursor_pointer()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(c("windowActiveTextFg"))
            .child(emoji::text(tf("lng_gift_upgrade_view_all", &[("emoji", "🎁"), ("arrow", "\u{203a}")]).trim()))
            .on_click(cx.listener(move |this, _, window, cx| this.gift_variants(gift, window, cx)));
        let keep = rise.keep.map(|on| {
            let words = match (rise.own, rise.words) {
                (true, true) => "lng_gift_upgrade_add_my_comment",
                (true, false) => "lng_gift_upgrade_add_my",
                (false, true) => "lng_gift_upgrade_add_comment",
                (false, false) => "lng_gift_upgrade_add_sender",
            };
            div().px(px(24.)).pt(px(14.)).child(checkbox("gift-keep", t(words).into(), on, pixels()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.gift_turn(serial, cx, |page| {
                        if let Page::Rise(rise) = page {
                            rise.keep = Some(!on);
                        }
                    })
                },
            )))
        });
        let (price, next) = rise.price();
        let button = match price.text() {
            None => t("lng_gift_upgrade_free").to_string(),
            Some(price) => tf("lng_gift_upgrade_button", &[("price", &price)]),
        };
        let note = match (&rise.failed, next) {
            (Some(failed), _) => Some(failed.clone()),
            (_, Some(left)) => Some(tf("lng_gift_upgrade_decreases", &[("time", &clock(left))])),
            _ => None,
        };
        // The button waits for the price.
        let button = match rise.looks.is_some() {
            true => self.star_button(bill, button, cx),
            false if rise.failed.is_some() => div(),
            false => div().py(px(16.)).text_center().text_color(c("windowSubTextFg")).child(t("lng_contacts_loading")),
        };
        sheet
            .child(all)
            .child(div().mt(px(12.)).px(px(28.)).flex().flex_col().gap(px(12.)).children(lines))
            .children(keep)
            .child(button)
            .children(note.map(|note| div().pt(px(2.)).px(px(24.)).text_center().text_size(px(12.)).text_color(c("windowSubTextFg")).child(note)))
    }

    pub(super) fn gift_variants_box(&self, bill: &Bill, page: &Variants, cx: &mut Context<Self>) -> Div {
        let serial = bill.serial;
        let sheet = self.star_plain(bill, t("lng_gift_upgrade_title"), cx);
        let Some(found) = &page.found else {
            let words = page.failed.clone().unwrap_or_else(|| t("lng_contacts_loading").into());
            return sheet.child(centered(emoji::text(&words)).pb(px(20.)));
        };
        let counts = [
            tn("lng_gift_resale_models", found.models.len() as i64, &[]),
            tn("lng_gift_resale_backdrops", found.backdrops.len() as i64, &[]),
            tn("lng_gift_resale_symbols", found.symbols.len() as i64, &[]),
        ];
        let tabs = counts.into_iter().enumerate().map(|(at, words)| {
            let on = page.tab == at;
            div()
                .id(("gift-variants-tab", at))
                .px(px(8.))
                .py(px(2.))
                .rounded_full()
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if on { "windowBoldFg" } else { "windowSubTextFg" }))
                .when(on, |el| el.bg(c("windowBgRipple")))
                .child(words)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Page::Variants(page)) = this.gift_page(serial) {
                        page.tab = at;
                    }
                    cx.notify();
                }))
        });
        let (_, side) = grid(WIDE, 100.);
        let tile = |picture: Div, name: &str, rare: &UpgradedGiftAttributeRarity| {
            div()
                .relative()
                .w(px(side))
                .h(px(116.))
                .rounded(px(12.))
                .overflow_hidden()
                .bg(c("windowBgOver"))
                .flex()
                .flex_col()
                .items_center()
                .child(picture)
                .child(div().absolute().bottom(px(22.)).w_full().px(px(4.)).text_center().text_size(px(12.)).truncate().child(name.to_string()))
                .child(div().absolute().bottom(px(6.)).text_size(px(11.)).text_color(c("windowSubTextFg")).child(rarity(rare)))
        };
        // ponytail: all of them are drawn at once; there are a few hundred at
        // the most, and none of them moves while it is out of sight.
        let picture = |sticker: &types::Sticker| div().pt(px(6.)).child(self.gift_picture(sticker, 68.));
        let tiles: Vec<Div> = match page.tab {
            0 => found.models.iter().map(|one| tile(picture(&one.sticker), &one.name, &one.rarity)).collect(),
            1 => found
                .backdrops
                .iter()
                .map(|one| {
                    let colors = [one.colors.center_color, one.colors.edge_color].map(look::color);
                    let ball = div().mt(px(10.)).size(px(56.)).rounded_full().bg(gpui::linear_gradient(
                        180.,
                        gpui::linear_color_stop(colors[0], 0.),
                        gpui::linear_color_stop(colors[1], 1.),
                    ));
                    tile(ball, &one.name, &one.rarity)
                })
                .collect(),
            _ => found.symbols.iter().map(|one| tile(picture(&one.sticker), &one.name, &one.rarity)).collect(),
        };
        let list = div()
            .id("gift-variants")
            .max_h(px(480.))
            .overflow_y_scroll()
            .px(px(11.))
            .pb(px(12.))
            .child(div().flex().flex_wrap().gap(px(10.)).children(tiles));
        sheet
            .child(div().pb(px(10.)).flex().justify_center().gap(px(2.)).children(tabs))
            .child(scroll::scrolled("gift-variants-scroll", list, |bar| bar.solid()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_price_falls_by_the_clock() {
        let change = |date, star_count| types::GiftUpgradePrice { date, star_count };
        let all = [change(300, 80), change(100, 100), change(200, 90)];
        assert_eq!(cost(&all, 120, 50), (120, Some(50)));
        assert_eq!(cost(&all, 120, 100), (100, Some(100)));
        assert_eq!(cost(&all, 120, 250), (90, Some(50)));
        assert_eq!(cost(&all, 120, 900), (80, None));
        assert_eq!(cost(&[], 25, 900), (25, None));
    }

    #[test]
    fn a_clock_shows_what_is_left() {
        assert_eq!([clock(5), clock(65), clock(3_605)], ["0:05", "1:05", "1:00:05"]);
    }
}
