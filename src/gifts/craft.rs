//! Up to four collectible gifts are burned for a rarer one, which may fail:
//! star_gift_craft_box.cpp. The forge of Telegram Desktop that turns while it
//! waits is the ring on the button here.

use super::{
    Page,
    deal::{Act, Ask, Sum},
    name,
    tile::{Tile, grid},
    view::{View, rarity, unique},
};
use crate::{
    kit::{
        emoji,
        lang::{t, tf, tn},
        scroll,
    },
    stars::sheet::{Bill, WIDE, centered},
    telegram::model::{exact, now},
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{enums::{GiftsForCrafting, UpgradedGiftAttributeRarity}, functions, types};

/// How many go into one
const MOST: usize = 4;
const PART: i32 = 100;

#[derive(Clone)]
pub struct Craft {
    /// Those of the same kind that can be used; the first is what it began
    /// with, and it stays.
    all: Vec<types::ReceivedGift>,
    /// Which of them go into it
    used: Vec<usize>,
    /// How likely a background or a symbol stays, by how many go into it and
    /// how many of them have it
    odds: Vec<types::AttributeCraftPersistenceProbability>,
    loading: bool,
    failed: Option<String>,
}

impl Craft {
    fn new(first: types::ReceivedGift) -> Self {
        Self { all: vec![first], used: vec![0], odds: Vec::new(), loading: true, failed: None }
    }

    fn gifts(&self) -> impl Iterator<Item = &types::ReceivedGift> {
        self.used.iter().filter_map(|at| self.all.get(*at))
    }

    /// In thousandths
    fn chance(&self) -> i32 {
        self.gifts().filter_map(unique).map(|gift| gift.craft_probability_per_mille.max(0)).sum::<i32>().min(1_000)
    }

    /// Puts a gift in, or takes it out. The first one stays.
    fn turn(&mut self, at: usize) -> bool {
        match self.used.iter().position(|one| *one == at) {
            Some(0) => false,
            Some(place) => {
                self.used.remove(place);
                true
            }
            None if self.used.len() < MOST && at < self.all.len() => {
                self.used.push(at);
                true
            }
            None => false,
        }
    }

    /// How likely something that `count` of them have is there afterwards
    fn stays(&self, count: usize) -> Option<i32> {
        let row = self.odds.get(self.used.len().checked_sub(1)?)?;
        row.persistence_chance_per_mille.get(count.checked_sub(1)?).copied()
    }
}

/// Whether the gift can go into another one: CanCraftGift
pub fn can(view: &View) -> bool {
    let chance = unique(&view.gift).is_some_and(|gift| gift.craft_probability_per_mille > 0 && !gift.is_burned);
    chance && view.mine && view.owner > 0 && !view.gift.received_gift_id.is_empty()
}

fn percent(per_mille: i32) -> String {
    rarity(&UpgradedGiftAttributeRarity::PerMille(types::UpgradedGiftAttributeRarityPerMille { per_mille }))
}

impl Rustgram {
    /// ShowGiftCraftBox
    pub(super) fn gift_craft(&mut self, view: &View, window: &mut Window, cx: &mut Context<Self>) {
        let first = view.gift.clone();
        if i64::from(first.craft_date) > now() {
            return self.gift_craft_later(first.craft_date, cx);
        }
        let Some(kind) = unique(&first).map(|gift| gift.regular_gift_id) else { return };
        let id = first.received_gift_id.clone();
        let serial = self.gift_open(Page::Craft(Craft::new(first)), window, cx);
        let Some(client) = self.client() else {
            let found = self.gifts.demo.of(self.me);
            return self.gift_craft_came(serial, Ok((found, super::demo::odds())), &id, cx);
        };
        cx.spawn(async move |this, cx| {
            let (mut all, mut offset, mut odds) = (Vec::new(), String::new(), Vec::new());
            // ponytail: a thousand of one kind at the most are offered
            for _ in 0..10 {
                match functions::get_gifts_for_crafting(kind, offset, PART, client).await {
                    Ok(GiftsForCrafting::GiftsForCrafting(found)) => {
                        all.extend(found.gifts);
                        (offset, odds) = (found.next_offset, found.attribute_persistence_probabilities);
                    }
                    Err(error) => {
                        let _ = this.update(cx, |this, cx| this.gift_craft_came(serial, Err(error), &id, cx));
                        return;
                    }
                }
                if offset.is_empty() {
                    break;
                }
            }
            let _ = this.update(cx, |this, cx| this.gift_craft_came(serial, Ok((all, odds)), &id, cx));
        })
        .detach();
    }

    fn gift_craft_later(&mut self, when: i32, cx: &mut Context<Self>) {
        let when = exact(when.into());
        let (date, time) = when.split_once(' ').unwrap_or((&when, ""));
        let words = tf("lng_gift_craft_when", &[("date", date), ("time", time)]);
        self.notify_user(format!("{}\n{words}", t("lng_gift_craft_unavailable")), cx);
    }

    #[allow(clippy::type_complexity)]
    fn gift_craft_came(
        &mut self,
        serial: u64,
        found: Result<(Vec<types::ReceivedGift>, Vec<types::AttributeCraftPersistenceProbability>), types::Error>,
        first: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(Page::Craft(craft)) = self.gift_page(serial) else { return };
        craft.loading = false;
        let mut pictures = Vec::new();
        match found {
            Ok((all, odds)) => {
                craft.odds = odds;
                craft.all.extend(all.into_iter().filter(|gift| {
                    gift.received_gift_id != first && unique(gift).is_some_and(|gift| gift.craft_probability_per_mille > 0)
                }));
                pictures.extend(craft.all.iter().flat_map(|gift| super::view::stickers(&gift.gift)).cloned());
            }
            Err(error) => craft.failed = Some(tf("own_did_not_work", &[("reason", &error.message)])),
        }
        for sticker in &pictures {
            self.gift_fetch(sticker, cx);
        }
        cx.notify();
    }

    fn gift_craft_turn(&mut self, serial: u64, at: usize, cx: &mut Context<Self>) {
        let later = match self.gift_page(serial) {
            Some(Page::Craft(craft)) => craft.all.get(at).map_or(0, |gift| gift.craft_date),
            _ => return,
        };
        if i64::from(later) > now() {
            return self.gift_craft_later(later, cx);
        }
        self.gift_turn(serial, cx, |page| {
            if let Page::Craft(craft) = page {
                craft.turn(at);
            }
        });
    }

    /// The button. Those that the box shows as chosen are burned.
    pub(super) fn gift_crafted(&mut self, serial: u64, craft: Craft, window: &mut Window, cx: &mut Context<Self>) {
        let ids: Vec<String> = craft.gifts().map(|gift| gift.received_gift_id.clone()).collect();
        let ask = Ask {
            face: 0,
            title: String::new(),
            words: String::new(),
            button: String::new(),
            price: Sum::Free,
            act: Act::Craft { ids },
            done: String::new(),
        };
        self.gift_do(serial, ask, window, cx);
    }

    pub(super) fn gift_craft_box(&self, bill: &Bill, craft: &Craft, cx: &mut Context<Self>) -> Div {
        let serial = bill.serial;
        let called = craft.gifts().next().and_then(unique).map(name).unwrap_or_default();
        // What is likely to stay of their looks
        let mut traits: Vec<(&str, &str, usize)> = Vec::new();
        for gift in craft.gifts().filter_map(unique) {
            let both = [
                ("lng_gift_craft_chance_backdrop", gift.backdrop.name.as_str()),
                ("lng_gift_craft_chance_symbol", gift.symbol.name.as_str()),
            ];
            for (key, name) in both {
                match traits.iter_mut().find(|(one, known, _)| (*one, *known) == (key, name)) {
                    Some((.., count)) => *count += 1,
                    None => traits.push((key, name, 1)),
                }
            }
        }
        let traits = traits.into_iter().filter_map(|(key, name, count)| {
            let words = tf(key, &[("percent", &percent(craft.stays(count)?)), ("name", name)]);
            Some(centered(emoji::rich(&words)).pt(px(2.)).text_size(px(12.)))
        });
        let (columns, side) = grid(WIDE, 100.);
        let mut tiles = craft.all.iter().enumerate().map(|(at, gift)| {
            let tile = Tile {
                words: unique(gift).map(|gift| percent(gift.craft_probability_per_mille)).unwrap_or_default(),
                ribbon: None,
                face: 0,
                hidden: false,
                pinned: false,
                chosen: Some(craft.used.contains(&at)),
            };
            self.gift_tile(("gift-craft", at), &gift.gift, &tile, (side, 108.))
                .on_click(cx.listener(move |this, _, _, cx| this.gift_craft_turn(serial, at, cx)))
        });
        let mut rows = Vec::new();
        loop {
            let row: Vec<_> = tiles.by_ref().take(columns).collect();
            if row.is_empty() {
                break;
            }
            rows.push(div().flex().gap(px(10.)).children(row));
        }
        let note = match () {
            _ if craft.loading => Some(t("lng_contacts_loading").to_string()),
            _ if craft.failed.is_some() => craft.failed.clone(),
            _ if craft.all.len() == 1 => Some(t("lng_gift_craft_select_none").into()),
            _ => None,
        };
        let list = div().id("gift-craft").max_h(px(250.)).overflow_y_scroll().px(px(11.)).flex().flex_col().gap(px(10.)).children(rows);
        let about = tf("lng_gift_craft_about1", &[("gift", &format!("**{called}**"))]).replace('\n', " ");
        let warning = t("lng_gift_craft_about2").replace('\n', " ");
        let chance = tf("lng_gift_craft_button_chance", &[("percent", &percent(craft.chance()))]);
        self.star_plain(bill, t("lng_gift_craft_title"), cx)
            .child(centered(emoji::rich(&about)))
            .child(centered(emoji::text(&warning)).pt(px(6.)))
            .child(div().px(px(24.)).pt(px(14.)).pb(px(8.)).font_weight(FontWeight::SEMIBOLD).child(t("lng_gift_craft_select_your")))
            .child(scroll::scrolled("gift-craft-scroll", list, |bar| bar.solid()))
            .children(note.map(|note| centered(emoji::text(&note)).pt(px(10.))))
            .child(div().pt(px(12.)).text_center().font_weight(FontWeight::SEMIBOLD).child(chance))
            .children(traits.collect::<Vec<_>>())
            .child(self.star_button(bill, tf("lng_gift_craft_button", &[("gift", &called)]), cx))
    }
}

/// What is told when nothing came of it; a notice has no bold words
pub fn lost(count: usize) -> String {
    let about = tn("lng_gift_craft_failed_about", count as i64, &[]).replace('\n', " ").replace("**", "");
    format!("{}\n{about}", t("lng_gift_craft_failed_title"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn craft() -> Craft {
        let gift = |number, chance| {
            let mut gift = super::super::demo::unique(number);
            gift.craft_probability_per_mille = chance;
            super::super::view::bare(tdlib_rs::enums::SentGift::Upgraded(types::SentGiftUpgraded { gift }))
        };
        let all = [(1, 120), (2, 300), (3, 400), (4, 500), (5, 10)].map(|(number, chance)| gift(number, chance)).into();
        Craft { all, odds: super::super::demo::odds(), ..Craft::new(gift(1, 120)) }
    }

    #[test]
    fn no_more_than_four_go_in_and_the_first_stays() {
        let mut craft = craft();
        assert!(!craft.turn(0), "it began with that one");
        assert!(!craft.turn(9), "there is no such one");
        assert!(craft.turn(1) && craft.turn(2) && craft.turn(3));
        assert!(!craft.turn(4));
        assert_eq!(craft.used, [0, 1, 2, 3]);
        assert!(craft.turn(2));
        assert_eq!(craft.used, [0, 1, 3]);
    }

    #[test]
    fn a_notice_has_no_marks_of_bold_words() {
        assert!(!lost(3).contains("**") && lost(3).contains('3'));
    }

    #[test]
    fn chances_add_up_to_no_more_than_all() {
        let mut craft = craft();
        assert_eq!(craft.chance(), 120);
        craft.turn(1);
        assert_eq!(craft.chance(), 420);
        (craft.turn(2), craft.turn(3));
        assert_eq!(craft.chance(), 1_000);
        // Four go in, two of them have it.
        assert_eq!(craft.stays(2), Some(450));
        assert_eq!(craft.stays(0), None);
        assert_eq!(craft.stays(5), None);
    }
}
