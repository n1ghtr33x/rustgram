//! A gift becomes a collectible one. What it may look like goes by while the
//! price is asked: UpgradeBox of star_gift_box.cpp, and all the variants:
//! star_gift_preview_box.cpp.

use super::{
    Page,
    deal::{Act, Ask, Fresh, Sum},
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
    enums::{AvailableGifts, GiftUpgradePreview, GiftUpgradeVariants, ReceivedGift, SentGift, UpgradedGiftAttributeRarity},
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
    /// Whether the names stay on it, and nothing where that is not the user's
    /// to decide
    keep: Option<bool>,
    /// How that is called
    label: &'static str,
    /// What the gift itself says of the price, until Telegram says otherwise
    first: Option<i64>,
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

/// What an upgrade costs at this moment, and when that changes: the lowest of
/// what the gift itself has told and of both lists, as UpgradePriceValue has
/// it. One list goes from the highest price down in large steps, the other
/// has the small steps that come next. A price whose time has not come is no
/// price, unless nothing else is known.
fn cost(looks: &types::GiftUpgradePreview, first: Option<i64>, now: i64) -> (Option<i64>, Option<i64>) {
    let lists = [&looks.prices, &looks.next_prices];
    let past = |list: &Vec<types::GiftUpgradePrice>| {
        list.iter().filter(|one| i64::from(one.date) <= now).max_by_key(|one| one.date).map(|one| one.star_count)
    };
    let least = lists.iter().filter_map(|list| past(list)).chain(first).min();
    let most = || looks.prices.iter().map(|one| one.star_count).max();
    let next = lists.into_iter().flatten().map(|one| i64::from(one.date) - now).filter(|left| *left > 0).min();
    (least.or_else(most), next)
}

/// Whether the names stay on a gift by themselves, and how that is called:
/// addDetailsDefault of ShowUpgradeGiftBox. They do on an own one, and where whoever gave it has
/// paid for the upgrade together with the gift and is no secret.
fn keeps(gift: &types::ReceivedGift, me: i64) -> (bool, &'static str) {
    let own = gift.sender_id.as_ref().is_some_and(|from| sender_id(from) == me);
    let said = !gift.text.text.is_empty();
    let label = match (own, said) {
        (true, true) => "lng_gift_upgrade_add_my_comment",
        (false, true) if !gift.is_private => "lng_gift_upgrade_add_comment",
        (false, false) if !gift.is_private => "lng_gift_upgrade_add_sender",
        _ => "lng_gift_upgrade_add_my",
    };
    let paid = gift.prepaid_upgrade_star_count > 0 && !gift.is_upgrade_separate;
    (own || paid && !gift.is_private, label)
}

/// What an upgrade costs when Telegram does not take the price that was
/// shown. `id` is the own gift, which says what it costs now.
pub async fn fresh(gift: i64, id: Option<String>, client: i32) -> Option<Fresh> {
    let GiftUpgradePreview::GiftUpgradePreview(looks) = functions::get_gift_upgrade_preview(gift, client).await.ok()?;
    let first = match id {
        Some(id) => match functions::get_received_gift(id, client).await.ok()? {
            ReceivedGift::ReceivedGift(types::ReceivedGift { gift: SentGift::Regular(one), .. }) => Some(one.gift.upgrade_star_count),
            // It is upgraded already.
            _ => return None,
        },
        None => match functions::get_available_gifts(client).await {
            Ok(AvailableGifts::AvailableGifts(shop)) => {
                shop.gifts.iter().find(|one| one.gift.id == gift).map(|one| one.gift.upgrade_star_count)
            }
            Err(_) => None,
        },
    };
    Some(Fresh::Looks(Box::new(looks), first))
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
    /// The price that the box shows, and when it goes down. Nothing before
    /// Telegram has told it.
    fn price(&self) -> Option<(Sum, Option<i64>)> {
        let looks = self.looks.as_ref()?;
        if self.paid {
            return Some((Sum::Free, None));
        }
        let (stars, next) = cost(looks, self.first, self.at);
        Some((Sum::Stars(stars?), next))
    }

    /// Telegram has told what an upgrade looks like, and what it costs as far
    /// as it knows. Without a price there is nothing more to wait for.
    fn learn(&mut self, looks: types::GiftUpgradePreview, first: Option<i64>, at: i64) {
        (self.looks, self.first, self.at) = (Some(Arc::new(looks)), first, at);
        self.failed = self.price().is_none().then(|| t("own_gift_no_price").into());
    }

    /// The words of the button. Nothing while the price is on its way.
    fn button(&self) -> Option<String> {
        match self.price() {
            Some((price, _)) => Some(match price.text() {
                None => t("lng_gift_upgrade_free").into(),
                Some(price) => tf("lng_gift_upgrade_button", &[("price", &price)]),
            }),
            None => self.failed.is_some().then(|| t("lng_bot_download_retry").into()),
        }
    }
}

impl Rustgram {
    /// ShowStarGiftUpgradeBox: of an own gift, or of one that somebody has got
    /// from the user
    pub(super) fn gift_rise(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) {
        let SentGift::Regular(types::SentGiftRegular { gift: kind }) = &view.gift.gift else { return };
        let gift = &view.gift;
        let (keep, label) = keeps(gift, self.me);
        let rise = Rise {
            kind: kind.clone(),
            id: if view.mine { gift.received_gift_id.clone() } else { String::new() },
            owner: view.owner,
            hash: gift.prepaid_upgrade_hash.clone(),
            paid: view.mine && gift.prepaid_upgrade_star_count > 0,
            keep: view.mine.then_some(keep),
            label,
            first: Some(kind.upgrade_star_count),
            looks: None,
            failed: None,
            turn: 0,
            at: now(),
        };
        let (id, first) = (kind.id, rise.first);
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
        let Some(client) = self.client() else { return self.gift_looks(serial, Ok((super::demo::looks(), first)), cx) };
        cx.spawn(async move |this, cx| {
            let found = functions::get_gift_upgrade_preview(id, client).await;
            let found = found.map(|GiftUpgradePreview::GiftUpgradePreview(looks)| (looks, first));
            let _ = this.update(cx, |this, cx| this.gift_looks(serial, found, cx));
        })
        .detach();
    }

    fn gift_looks(
        &mut self,
        serial: u64,
        found: Result<(types::GiftUpgradePreview, Option<i64>), types::Error>,
        cx: &mut Context<Self>,
    ) {
        let pictures: Vec<types::Sticker> = found.as_ref().map_or(Vec::new(), |(looks, _)| {
            let symbols = looks.symbols.iter().map(|one| one.sticker.clone());
            looks.models.iter().map(|one| one.sticker.clone()).chain(symbols).collect()
        });
        let Some(Page::Rise(rise)) = self.gift_page(serial) else { return };
        match found {
            Ok((looks, first)) => rise.learn(looks, first, now()),
            Err(error) => rise.failed = Some(tf("own_did_not_work", &[("reason", &error.message)])),
        }
        for sticker in &pictures {
            self.gift_fetch(sticker, cx);
        }
        cx.notify();
    }

    /// Telegram wants another price: the box shows that. Returns it.
    pub(super) fn gift_rise_anew(
        &mut self,
        serial: u64,
        looks: types::GiftUpgradePreview,
        first: Option<i64>,
        cx: &mut Context<Self>,
    ) -> Option<Sum> {
        self.gift_looks(serial, Ok((looks, first)), cx);
        let Some(Page::Rise(rise)) = self.gift_page(serial) else { return None };
        rise.price().map(|(price, _)| price)
    }

    /// The price could not be read, and the button asks for it once more.
    fn gift_rise_again(&mut self, serial: u64, rise: Rise, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let id = (!rise.id.is_empty()).then_some(rise.id);
        self.star_wait(serial, fresh(rise.kind.id, id, client), window, cx, move |this, found, _, cx| {
            if let Some(Fresh::Looks(looks, first)) = found {
                this.gift_rise_anew(serial, *looks, first, cx);
            }
            // The button may say now what it costs, and that is read first.
            if let Some(bill) = this.star_bill(serial) {
                bill.found(true);
            }
        });
    }

    /// The button of that box. The price is that on it.
    pub(super) fn gift_risen(&mut self, serial: u64, rise: Rise, window: &mut Window, cx: &mut Context<Self>) {
        // Without the answer about the prices nothing says what it costs.
        let Some((price, _)) = rise.price() else {
            return if rise.failed.is_some() { self.gift_rise_again(serial, rise, window, cx) };
        };
        let (gift, owner) = (rise.kind.id, rise.owner);
        let (act, done) = match rise.id.is_empty() {
            false => (Act::Upgrade { gift, owner, id: rise.id, keep: rise.keep == Some(true) }, String::new()),
            true => {
                let name = self.gift_peer_name(rise.owner);
                let about = if rise.owner < 0 { "lng_gift_upgrade_gifted_about_channel" } else { "lng_gift_upgrade_gifted_about" };
                let done = format!("{}\n{}", t("lng_gift_upgrade_gifted_title"), tf(about, &[("name", &name)]));
                (Act::Prepay { gift, owner, hash: rise.hash }, done)
            }
        };
        self.gift_do(serial, Ask::shown(price, act, done), window, cx);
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
            div().px(px(24.)).pt(px(14.)).child(checkbox("gift-keep", t(rise.label).into(), on, pixels()).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.gift_turn(serial, cx, |page| {
                        if let Page::Rise(rise) = page {
                            rise.keep = Some(!on);
                        }
                    })
                },
            )))
        });
        let note = match (&rise.failed, rise.price().and_then(|(_, next)| next)) {
            (Some(failed), _) => Some(failed.clone()),
            (_, Some(left)) => Some(tf("lng_gift_upgrade_decreases", &[("time", &clock(left))])),
            _ => None,
        };
        // The button waits for the price.
        let button = match rise.button() {
            Some(words) => self.star_button(bill, words, cx),
            None => div().py(px(16.)).text_center().text_color(c("windowSubTextFg")).child(t("lng_contacts_loading")),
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
            .max_h(px(crate::ui::list_room(170., 480.)))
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

    fn looks(prices: &[(i32, i64)], next_prices: &[(i32, i64)]) -> types::GiftUpgradePreview {
        let list = |all: &[(i32, i64)]| all.iter().map(|&(date, star_count)| types::GiftUpgradePrice { date, star_count }).collect();
        types::GiftUpgradePreview { prices: list(prices), next_prices: list(next_prices), ..super::super::demo::looks() }
    }

    #[test]
    fn the_price_falls_by_the_clock() {
        let all = looks(&[(0, 120), (900, 25)], &[(300, 80), (100, 100), (200, 90)]);
        assert_eq!(cost(&all, Some(120), 50), (Some(120), Some(50)));
        assert_eq!(cost(&all, Some(120), 100), (Some(100), Some(100)));
        assert_eq!(cost(&all, Some(120), 250), (Some(90), Some(50)));
        // The large steps go on where the small ones end.
        assert_eq!(cost(&all, Some(120), 900), (Some(25), None));
        assert_eq!(cost(&looks(&[], &[]), Some(25), 900), (Some(25), None));
        assert_eq!(cost(&looks(&[], &[]), None, 900), (None, None));
    }

    #[test]
    fn an_old_price_gives_way_to_what_telegram_has_now() {
        // A message of last week has said 500, and both lists know better.
        let all = looks(&[(0, 500), (700, 400)], &[(800, 390), (900, 380)]);
        assert_eq!(cost(&all, Some(500), 850).0, Some(390));
        assert_eq!(cost(&all, Some(500), 750).0, Some(400));
        // What is read anew after a refusal counts for itself, also when the
        // old price was lower.
        let old = looks(&[(0, 500)], &[]);
        assert_eq!((cost(&old, Some(25), 50).0, cost(&old, Some(450), 50).0, cost(&old, None, 50).0), (Some(25), Some(450), Some(500)));
    }

    #[test]
    fn what_could_not_be_read_can_be_asked_for_again() {
        let mut rise = Rise {
            kind: super::super::demo::gift(1, 2, 1, None),
            id: String::new(),
            owner: 2,
            hash: "hash".into(),
            paid: false,
            keep: None,
            label: "",
            first: Some(50),
            looks: None,
            failed: None,
            turn: 0,
            at: 0,
        };
        let retry = Some(t("lng_bot_download_retry").to_string());
        // It is on its way, and the price of the gift itself is not enough.
        assert_eq!((rise.button(), rise.price()), (None, None));
        rise.failed = Some("offline".into());
        assert_eq!(rise.button(), retry);
        // The price was refused, and then neither the lists nor the shop have one.
        rise.learn(looks(&[], &[]), None, 50);
        assert!(rise.failed.is_some() && rise.button() == retry);
        rise.learn(looks(&[(0, 80)], &[]), None, 50);
        assert!(rise.failed.is_none() && rise.button() != retry);
        assert_eq!(rise.price(), Some((Sum::Stars(80), None)));
    }

    #[test]
    fn the_names_stay_where_they_would_be_lost() {
        let gift = |from: i64, text: &str, change: fn(&mut types::ReceivedGift)| {
            let gift = SentGift::Regular(types::SentGiftRegular { gift: super::super::demo::gift(1, 2, 1, None) });
            let mut gift = types::ReceivedGift {
                sender_id: Some(crate::stars::sender(from, true)),
                text: types::FormattedText { text: text.into(), entities: Vec::new() },
                ..super::super::view::bare(gift)
            };
            change(&mut gift);
            keeps(&gift, 1)
        };
        let paid = |gift: &mut types::ReceivedGift| gift.prepaid_upgrade_star_count = 25;
        // One's own
        assert_eq!(gift(1, "", |_| ()), (true, "lng_gift_upgrade_add_my"));
        assert_eq!(gift(1, "!", |_| ()), (true, "lng_gift_upgrade_add_my_comment"));
        // Paid for with the gift
        assert_eq!(gift(2, "!", paid), (true, "lng_gift_upgrade_add_comment"));
        assert_eq!(gift(2, "", |_| ()), (false, "lng_gift_upgrade_add_sender"));
        // Paid for later, or by somebody who is hidden
        assert!(!gift(2, "", |gift| (gift.prepaid_upgrade_star_count, gift.is_upgrade_separate) = (25, true)).0);
        assert_eq!(gift(2, "!", |gift| (gift.prepaid_upgrade_star_count, gift.is_private) = (25, true)), (false, "lng_gift_upgrade_add_my"));
    }

    #[test]
    fn a_clock_shows_what_is_left() {
        assert_eq!([clock(5), clock(65), clock(3_605)], ["0:05", "1:05", "1:00:05"]);
    }
}
