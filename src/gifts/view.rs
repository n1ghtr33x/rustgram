//! A gift looked at: what it is, who gave it, and what can be done with it.
//! GenericCreditsEntryBox of settings_credits_graphics.cpp, AddUniqueGiftCover
//! of star_gift_cover_box.cpp and AddStarGiftTable of gift_premium_box.cpp.

use super::{
    Page, Step, card::attributes, deal::{self, Act, Ask, Own, Sum},
    look, name,
    words::worth,
};
use crate::{
    kit::{
        emoji,
        icons::icon,
        lang::{t, tf, tn},
        theme::c,
    },
    messages::reactions::pixels,
    stars::{
        STAR, amount::grouped, ledger::Cell, sender_id,
        sheet::{Bill, Paying, WIDE, centered, title},
    },
    stickers::custom::thing_picture,
    telegram::{model::{day_label, exact}, td},
    ui::{Rustgram, menu_item, popup},
};
use gpui::{ClickEvent, ClipboardItem, Context, Div, FontWeight, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{
        EmojiStatusType, GiftResalePrice, MessageContent, OptionValue, ReceivedGifts, SentGift, UpgradedGift as Unique, UpgradedGiftAttributeRarity as Rarity,
    },
    functions, types,
};

/// uniqueGiftModelTop and the sizes under it
const COVER: f32 = 210.;
const STICKER: f32 = 120.;

#[derive(Clone, Debug, PartialEq)]
pub struct View {
    pub gift: types::ReceivedGift,
    /// Who has it, or zero where nobody tells
    pub owner: i64,
    /// The user decides over it.
    pub mine: bool,
    /// The user has given it to `owner`.
    pub sent: bool,
    /// Whom it is bought for, or zero for the user
    pub to: i64,
}

/// What stands over the box of a collectible gift, or of one that may become one
pub struct Cover<'a> {
    pub model: &'a types::Sticker,
    pub symbol: &'a types::Sticker,
    pub colors: &'a types::UpgradedGiftBackdropColors,
    pub title: String,
    pub about: String,
}

impl<'a> Cover<'a> {
    fn of(gift: &'a types::UpgradedGift) -> Self {
        Self {
            model: &gift.model.sticker,
            symbol: &gift.symbol.sticker,
            colors: &gift.backdrop.colors,
            title: gift.title.clone(),
            about: tf("own_gift_number", &[("index", &grouped(gift.number.max(0) as u128))]),
        }
    }
}

/// A gift that is known by nothing but itself, such as one behind a link
pub fn bare(gift: SentGift) -> types::ReceivedGift {
    types::ReceivedGift {
        received_gift_id: String::new(),
        sender_id: None,
        text: types::FormattedText::default(),
        unique_gift_number: 0,
        is_private: false,
        is_saved: false,
        is_pinned: false,
        can_be_upgraded: false,
        can_be_transferred: false,
        was_refunded: false,
        date: 0,
        gift,
        collection_ids: Vec::new(),
        sell_star_count: 0,
        prepaid_upgrade_star_count: 0,
        is_upgrade_separate: false,
        transfer_star_count: 0,
        drop_original_details_star_count: 0,
        next_transfer_date: 0,
        next_resale_date: 0,
        export_date: 0,
        prepaid_upgrade_hash: String::new(),
        craft_date: 0,
    }
}

/// What a message tells about a gift, as the shelf would
pub fn of_message(content: &MessageContent, date: i64) -> Option<types::ReceivedGift> {
    Some(match content {
        MessageContent::MessageGift(m) => types::ReceivedGift {
            received_gift_id: m.received_gift_id.clone(),
            sender_id: m.sender_id.clone(),
            text: m.text.clone(),
            unique_gift_number: m.unique_gift_number,
            is_private: m.is_private,
            is_saved: m.is_saved,
            can_be_upgraded: m.can_be_upgraded && !m.was_upgraded && !m.was_converted,
            was_refunded: m.was_refunded,
            date: date as i32,
            sell_star_count: if m.was_converted || m.was_upgraded { 0 } else { m.sell_star_count },
            prepaid_upgrade_star_count: m.prepaid_upgrade_star_count,
            is_upgrade_separate: m.is_upgrade_separate,
            prepaid_upgrade_hash: m.prepaid_upgrade_hash.clone(),
            ..bare(SentGift::Regular(types::SentGiftRegular { gift: m.gift.clone() }))
        },
        MessageContent::MessageUpgradedGift(m) => types::ReceivedGift {
            received_gift_id: m.received_gift_id.clone(),
            sender_id: m.sender_id.clone(),
            is_saved: m.is_saved,
            can_be_transferred: m.can_be_transferred && !m.was_transferred,
            date: date as i32,
            transfer_star_count: m.transfer_star_count,
            drop_original_details_star_count: m.drop_original_details_star_count,
            next_transfer_date: m.next_transfer_date,
            next_resale_date: m.next_resale_date,
            export_date: m.export_date,
            craft_date: m.craft_date,
            ..bare(SentGift::Upgraded(types::SentGiftUpgraded { gift: m.gift.clone() }))
        },
        _ => return None,
    })
}

/// What an upgrade has made, by its answer alone
pub fn risen(found: types::UpgradeGiftResult) -> types::ReceivedGift {
    types::ReceivedGift {
        received_gift_id: found.received_gift_id,
        is_saved: found.is_saved,
        can_be_transferred: found.can_be_transferred,
        transfer_star_count: found.transfer_star_count,
        drop_original_details_star_count: found.drop_original_details_star_count,
        next_transfer_date: found.next_transfer_date,
        next_resale_date: found.next_resale_date,
        export_date: found.export_date,
        ..bare(SentGift::Upgraded(types::SentGiftUpgraded { gift: found.gift }))
    }
}

/// Who has the gift of a message: whoever has got it, or whoever that one has
/// given it to since then. `me` has it no more in that case, whatever the
/// gift itself says of its owner.
fn holder(content: &MessageContent, me: i64) -> i64 {
    match content {
        MessageContent::MessageGift(m) => sender_id(&m.receiver_id),
        MessageContent::MessageUpgradedGift(m) if m.was_transferred => {
            m.gift.owner_id.as_ref().map(sender_id).filter(|owner| *owner != me).unwrap_or(0)
        }
        MessageContent::MessageUpgradedGift(m) => sender_id(&m.receiver_id),
        _ => 0,
    }
}

pub fn unique(gift: &types::ReceivedGift) -> Option<&types::UpgradedGift> {
    match &gift.gift {
        SentGift::Upgraded(gift) => Some(&gift.gift),
        SentGift::Regular(_) => None,
    }
}

/// The sticker that stands for a gift, and those that are drawn with it
pub fn stickers(gift: &SentGift) -> Vec<&types::Sticker> {
    match gift {
        SentGift::Regular(gift) => vec![&gift.gift.sticker],
        SentGift::Upgraded(gift) => vec![&gift.gift.model.sticker, &gift.gift.symbol.sticker],
    }
}

/// How rare a part of a gift is: FormatGiftAttributeRarity
pub fn rarity(rarity: &Rarity) -> String {
    match rarity {
        Rarity::PerMille(part) if part.per_mille <= 0 => "<0.1%".into(),
        Rarity::PerMille(part) if part.per_mille % 10 == 0 => format!("{}%", part.per_mille / 10),
        Rarity::PerMille(part) => format!("{}.{}%", part.per_mille / 10, part.per_mille % 10),
        Rarity::Uncommon => t("lng_gift_uncommon_tag").into(),
        Rarity::Rare => t("lng_gift_rare_tag").into(),
        Rarity::Epic => t("lng_gift_epic_tag").into(),
        Rarity::Legendary => t("lng_gift_legendary_tag").into(),
    }
}

/// What the menu and the buttons offer: FillUniqueGiftMenu. `worn` is the
/// gift that the owner wears.
pub fn steps(view: &View, worn: i64) -> Vec<Step> {
    let gift = &view.gift;
    let saved = !gift.received_gift_id.is_empty() && view.mine;
    let Some(unique) = unique(gift) else {
        let mut steps = Vec::new();
        if saved && !gift.was_refunded {
            steps.push(Step::Show(!gift.is_saved));
        }
        return steps;
    };
    let mut steps = Vec::new();
    if saved && !unique.is_burned {
        if gift.is_saved || gift.is_pinned {
            steps.push(Step::Pin(!gift.is_pinned));
        }
        steps.push(Step::Link);
        steps.push(Step::Show(!gift.is_saved));
        if unique.is_theme_available && view.owner > 0 {
            steps.push(Step::Theme);
        }
        if super::craft::can(view) {
            steps.push(Step::Craft);
        }
        if gift.can_be_transferred {
            steps.push(Step::Transfer);
        }
        steps.push(Step::Wear(worn != unique.id));
        // Only its owner sells it, and no channel does.
        if view.owner > 0 {
            steps.push(Step::Price(unique.resale_parameters.is_some()));
            if unique.resale_parameters.is_some() {
                steps.push(Step::Unlist);
            }
        }
        if gift.drop_original_details_star_count > 0 && unique.original_details.is_some() {
            steps.push(Step::Forget);
        }
    } else {
        steps.push(Step::Link);
        if unique.can_send_purchase_offer && !view.mine && view.owner != 0 && !unique.is_burned {
            steps.push(Step::Offer);
        }
    }
    steps
}

/// The status that a gift makes
pub fn worn_status(gift: &types::UpgradedGift) -> types::EmojiStatusTypeUpgradedGift {
    let emoji = |sticker: &types::Sticker| match &sticker.full_type {
        tdlib_rs::enums::StickerFullType::CustomEmoji(kind) => kind.custom_emoji_id,
        _ => 0,
    };
    types::EmojiStatusTypeUpgradedGift {
        upgraded_gift_id: gift.id,
        gift_title: gift.title.clone(),
        gift_name: gift.name.clone(),
        model_custom_emoji_id: emoji(&gift.model.sticker),
        symbol_custom_emoji_id: emoji(&gift.symbol.sticker),
        backdrop_colors: gift.backdrop.colors.clone(),
    }
}

/// What the main button does, where it is not just «OK»
pub fn main_step(view: &View) -> Option<Step> {
    match unique(&view.gift) {
        Some(gift) => (!view.mine && !gift.is_burned && deal::resale(gift).is_some()).then_some(Step::Buy),
        // The upgrade is paid for already, or can be given to whoever has it.
        None if view.mine => (view.gift.can_be_upgraded && view.gift.prepaid_upgrade_star_count > 0).then_some(Step::Upgrade),
        None => (view.sent && !view.gift.prepaid_upgrade_hash.is_empty()).then_some(Step::Upgrade),
    }
}

/// The name and the picture of a step
pub fn look_of(step: &Step) -> (&'static str, &'static str) {
    match step {
        Step::Pin(true) => ("menu_pin", t("lng_context_pin_to_top")),
        Step::Pin(false) => ("menu_unpin", t("lng_context_unpin_from_top")),
        Step::Link => ("menu_link", t("lng_context_copy_link")),
        Step::Show(true) => ("menu_show_in_chat", t("lng_gift_menu_show")),
        Step::Show(false) => ("menu_stealth", t("lng_gift_menu_hide")),
        Step::Wear(true) => ("menu_nft_wear", t("lng_gift_transfer_wear")),
        Step::Wear(false) => ("menu_nft_takeoff", t("lng_gift_transfer_take_off")),
        Step::Forget => ("menu_delete", t("lng_gift_unique_info_remove_title")),
        Step::Craft => ("menu_unique", t("lng_gift_craft_menu_button")),
        Step::Theme => ("menu_colors", t("lng_gift_transfer_set_theme")),
        Step::Transfer => ("chat_input_replace", t("lng_gift_transfer_button")),
        Step::Price(listed) => {
            let words = if *listed { "lng_gift_transfer_update" } else { "lng_gift_transfer_sell" };
            ("menu_tag_sell", t(words))
        }
        Step::Unlist => ("menu_tag_remove", t("lng_gift_transfer_unlist")),
        Step::Offer => ("menu_earn", t("lng_gift_offer_button")),
        // They are never in a menu.
        Step::Sell | Step::Buy | Step::Upgrade => ("menu_earn", ""),
    }
}

impl Rustgram {
    /// Opens the box of a gift. What was asked for by a box that is gone does
    /// not open anything.
    pub fn gift_show(&mut self, view: View, window: &mut Window, cx: &mut Context<Self>) -> u64 {
        for sticker in stickers(&view.gift.gift) {
            self.gift_fetch(sticker, cx);
        }
        self.gifts.menu = None;
        self.gift_open(Page::View(view), window, cx)
    }

    /// «View» under the words about a gift
    pub fn gift_open_message(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(found) = self.chat(chat).and_then(|chat| chat.messages.iter().find(|m| m.id == message)) else { return };
        let (Some(told), date, out) = (found.gift.clone(), found.date, found.out) else { return };
        if let MessageContent::MessageUpgradedGiftPurchaseOffer(m) = &*told.content {
            return self.gift_show_unique(m.gift.clone(), window, cx);
        }
        let Some(gift) = of_message(&told.content, date) else {
            return self.gift_open_other(&told, (date, out), window, cx);
        };
        let owner = holder(&told.content, self.me);
        let away = matches!(&*told.content, MessageContent::MessageUpgradedGift(m) if m.was_transferred);
        let mine = !away && self.gift_mine(owner) && !gift.received_gift_id.is_empty();
        self.gift_show(View { gift, owner, mine, sent: out && owner != self.me, to: 0 }, window, cx);
    }

    /// Whether the user decides over the gifts of somebody
    pub fn gift_mine(&self, owner: i64) -> bool {
        owner == self.me || owner < 0 && self.chat(owner).is_some_and(|chat| chat.power.owner || chat.power.post)
    }

    pub fn gift_open_link(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let number = name.rsplit('-').next().and_then(|number| number.parse().ok()).unwrap_or(7);
            let gift = super::demo::unique(number);
            return self.gift_show_unique(gift, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_upgraded_gift(name, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(Unique::UpgradedGift(gift)) => this.gift_show_unique(gift, window, cx),
                Err(error) if error.code == 400 => this.notify_user(t("own_gift_is_gone").into(), cx),
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    pub fn gift_show_unique(&mut self, gift: types::UpgradedGift, window: &mut Window, cx: &mut Context<Self>) {
        let owner = gift.owner_id.as_ref().map_or(0, sender_id);
        let gift = bare(SentGift::Upgraded(types::SentGiftUpgraded { gift }));
        self.gift_show(View { gift, owner, mine: false, sent: false, to: 0 }, window, cx);
    }

    /// What stands beside the name of somebody has changed.
    pub fn gift_learn_worn(&mut self, owner: i64, status: Option<&types::EmojiStatus>) {
        match status.map(|status| &status.r#type) {
            Some(EmojiStatusType::UpgradedGift(gift)) => _ = self.gifts.worn.insert(owner, gift.upgraded_gift_id),
            _ => _ = self.gifts.worn.remove(&owner),
        }
    }

    /// The gift that somebody wears beside the name
    pub(super) fn gift_worn(&self, owner: i64) -> i64 {
        self.gifts.worn.get(&owner).copied().unwrap_or(0)
    }

    /// Something of the menu, of the buttons or of the table was chosen. What
    /// it is done to is what the box shows now.
    pub fn gift_step(&mut self, serial: u64, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        self.gifts.menu = None;
        cx.notify();
        // Something is done with it already.
        if self.star_bill(serial).is_none_or(|bill| bill.busy.is_some()) {
            return;
        }
        if let Some(Page::View(view)) = self.gift_page(serial).map(|page| page.clone()) {
            self.gift_act(serial, view, step, window, cx);
        }
    }

    /// The same from the menu of a gift among others, where no box is open
    pub(super) fn gift_act(&mut self, serial: u64, view: View, step: Step, window: &mut Window, cx: &mut Context<Self>) {
        let (gift, id) = (&view.gift, view.gift.received_gift_id.clone());
        let unique = unique(gift).cloned();
        let called = unique.as_ref().map(name).unwrap_or_default();
        match step {
            Step::Sell => {
                let from = gift.sender_id.as_ref().map_or(String::new(), |from| self.gift_peer_name(sender_id(from)));
                let channel = (view.owner < 0).then(|| self.gift_peer_name(view.owner));
                self.gift_ask(deal::ask_sell(id, gift.sell_star_count, &from, channel.as_deref()), window, cx);
            }
            Step::Show(on) => self.gift_keep(serial, &view, on, window, cx),
            Step::Pin(on) => self.gift_pin(&view, on, cx),
            Step::Link => {
                let Some(unique) = unique else { return };
                let link = format!("https://t.me/nft/{}", unique.name);
                crate::app::hidden::copy(cx, ClipboardItem::new_string(link));
                self.notify_user(t("lng_channel_public_link_copied").into(), cx);
            }
            Step::Wear(on) => self.gift_wear(&view, on, window, cx),
            Step::Transfer => self.gift_transfer(&view, window, cx),
            Step::Price(_) => self.gift_price(&view, true, window, cx),
            Step::Offer => self.gift_price(&view, false, window, cx),
            Step::Unlist => self.gift_unlist(&view, window, cx),
            Step::Buy => self.gift_buy(&view, window, cx),
            Step::Upgrade => self.gift_rise(&view, window, cx),
            Step::Craft => self.gift_craft(&view, window, cx),
            Step::Theme => {
                let Some(unique) = unique else { return };
                self.gift_choose(super::shop::For::Theme(Box::new(unique)), window, cx);
            }
            Step::Forget => {
                let price = Sum::Stars(gift.drop_original_details_star_count);
                let ask = Ask {
                    face: 0,
                    title: t("lng_gift_unique_info_remove_title").into(),
                    words: t("lng_gift_unique_info_remove_text").into(),
                    button: tf("lng_gift_unique_info_remove_confirm", &[("cost", &price.text().unwrap_or_default())]),
                    price,
                    act: Act::Forget { gift: Own::of(gift) },
                    done: tf("lng_gift_unique_info_removed", &[("name", &called)]),
                    note: None,
                };
                self.gift_ask(ask, window, cx);
            }
        }
    }

    /// Shows it in the profile or hides it: toggleGiftIsSaved
    fn gift_keep(&mut self, serial: u64, view: &View, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (id, channel) = (view.gift.received_gift_id.clone(), view.owner < 0);
        let words = t(match (on, channel) {
            (true, false) => "lng_gift_display_done",
            (true, true) => "lng_gift_display_done_channel",
            (false, false) => "lng_gift_display_done_hide",
            (false, true) => "lng_gift_display_done_hide_channel",
        });
        let done = move |this: &mut Self, id: &str, cx: &mut Context<Self>| {
            this.gift_each(id, |gift| {
                gift.is_saved = on;
                gift.is_pinned &= on;
            });
            this.notify_user(words.into(), cx);
        };
        let Some(client) = self.client() else { return done(self, &id, cx) };
        // A menu without a box asks for it too, and is not busy itself.
        let Some(once) = Paying::of(client, format!("gift shown {id}")) else { return };
        let sent = id.clone();
        let request = async move {
            let _once = once;
            functions::toggle_gift_is_saved(sent, on, client).await
        };
        self.star_wait(serial, request, window, cx, move |this, answer: Result<(), types::Error>, window, cx| match answer {
            Ok(()) => done(this, &id, cx),
            Err(error) => {
                let _ = window;
                this.star_tell(serial, tf("own_did_not_work", &[("reason", &error.message)]), cx)
            }
        });
    }

    /// Puts it over the others of a profile: setPinnedGifts wants all of
    /// them at once, so those that are there already are asked for first.
    fn gift_pin(&mut self, view: &View, on: bool, cx: &mut Context<Self>) {
        let (id, owner) = (view.gift.received_gift_id.clone(), view.owner);
        let called = unique(&view.gift).map(name).unwrap_or_default();
        let done = move |this: &mut Self, id: &str, cx: &mut Context<Self>| {
            this.gift_each(id, |gift| gift.is_pinned = on);
            if on {
                let title = tf("lng_gift_pinned_done_title", &[("gift", &called)]);
                this.notify_user(format!("{title}\n{}", t("lng_gift_pinned_done")), cx);
            }
            this.gift_reread(cx);
        };
        let Some(client) = self.client() else { return done(self, &id, cx) };
        cx.spawn(async move |this, cx| {
            // Each one sends the whole list, so the next one waits until the
            // last one is in it.
            // ponytail: looks ten times a second, a queue if the order of many matters
            let _turn = loop {
                match Paying::of(client, format!("gift pins {owner}")) {
                    Some(turn) => break turn,
                    None => cx.background_executor().timer(std::time::Duration::from_millis(100)).await,
                }
            };
            let answer = set_pinned(owner, &id, on, client).await;
            let _ = this.update(cx, |this, cx| match answer {
                Ok(true) => done(this, &id, cx),
                Ok(false) => this.notify_user(t("lng_gift_many_pinned_title").into(), cx),
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    /// The collectible gift beside the name: setEmojiStatus
    fn gift_wear(&mut self, view: &View, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(unique) = unique(&view.gift).cloned() else { return };
        if on && view.owner > 0 && self.premium_missing("lng_gift_wear_subscribe", cx) {
            return;
        }
        if on {
            self.gift_open(Page::Wear(view.clone()), window, cx);
            return;
        }
        self.gift_put_on(view.owner, &unique, false, cx);
    }

    pub(super) fn gift_put_on(&mut self, owner: i64, gift: &types::UpgradedGift, on: bool, cx: &mut Context<Self>) {
        let words = tf(if on { "lng_gift_wear_start_toast" } else { "lng_gift_wear_end_toast" }, &[("name", &name(gift))]);
        self.gift_put_status(owner, on.then(|| worn_status(gift)), words, cx);
    }

    /// A gift after the name, as the list of one's statuses has it
    pub fn gift_put_status(
        &mut self,
        owner: i64,
        gift: Option<types::EmojiStatusTypeUpgradedGift>,
        words: String,
        cx: &mut Context<Self>,
    ) {
        let status = gift.map(|gift| types::EmojiStatus { r#type: EmojiStatusType::UpgradedGift(gift), expiration_date: 0 });
        let Some(client) = self.client() else {
            self.set_status_emoji(owner, status.as_ref(), cx);
            return self.notify_user(words, cx);
        };
        cx.spawn(async move |this, cx| {
            let done = match owner > 0 {
                true => functions::set_emoji_status(status, client).await,
                false => functions::set_chat_emoji_status(owner, status, client).await,
            };
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.notify_user(words, cx),
                Err(error) => this.notify_user(format!("{}: {}", t("own_could_not_set_the"), error.message), cx),
            });
        })
        .detach();
    }

    // What the box looks like

    /// The picture of a gift, moving if it can
    pub fn gift_picture(&self, sticker: &types::Sticker, side: f32) -> Div {
        let item = td::sticker_items(std::slice::from_ref(sticker)).remove(0);
        let motions = self.motions.of(crate::media::power::STICKERS_CHAT);
        div().relative().flex_none().size(px(side)).flex().items_center().justify_center().children(thing_picture(
            &item,
            side,
            pixels(),
            &self.files,
            &motions,
        ))
    }

    /// The top of a box about a collectible gift. `menu` adds the three dots.
    pub(super) fn gift_cover(&self, serial: u64, cover: &Cover, height: f32, under: Option<Div>, menu: bool, cx: &mut Context<Self>) -> Div {
        let colors = cover.colors;
        let (white, signs) = (gpui::white(), self.motions.of(crate::media::power::STICKERS_CHAT));
        let top = |id, name, right: f32| {
            div()
                .id(id)
                .absolute()
                .right(px(right))
                .top(px(6.))
                .size(px(36.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(move |s| s.bg(white.opacity(0.12)))
                .child(icon(name, white, pixels()))
        };
        div()
            .relative()
            .h(px(height))
            .child(look::backdrop((WIDE, height), 6., colors, cover.symbol, (&self.files, &signs), 1.))
            .child(div().absolute().left_0().right_0().top(px(20.)).flex().justify_center().child(self.gift_picture(cover.model, STICKER)))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(140.))
                    .text_center()
                    .text_size(px(17.))
                    .line_height(px(24.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(white)
                    .child(cover.title.clone()),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(px(170.))
                    .px(px(24.))
                    .text_center()
                    .line_height(px(19.))
                    .text_color(look::color(colors.text_color))
                    .child(cover.about.clone()),
            )
            .children(under)
            .child(top("gift-cross", "box_button_close", 6.).on_click(
                cx.listener(move |this, _, window, cx| this.star_close(serial, window, cx)),
            ))
            .when(menu, |el| {
                el.child(top("gift-more", "title_menu_dots", 46.).on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                    this.gifts.menu = Some((serial, event.position()));
                    cx.notify();
                })))
            })
    }

    /// The three buttons over the lower edge of the cover
    fn gift_actions(&self, serial: u64, steps: &[Step], cx: &mut Context<Self>) -> Option<Div> {
        let shown: Vec<Step> = steps
            .iter()
            .filter(|step| matches!(step, Step::Transfer | Step::Wear(_) | Step::Price(_)))
            .cloned()
            .collect();
        if shown.is_empty() {
            return None;
        }
        let white = gpui::white();
        Some(div().absolute().left(px(11.)).right(px(11.)).bottom(px(14.)).flex().gap(px(10.)).children(
            shown.into_iter().enumerate().map(|(at, step)| {
                let (sign, words) = look_of(&step);
                div()
                    .id(("gift-act", at))
                    .flex_1()
                    .h(px(56.))
                    .rounded(px(18.))
                    .bg(white.opacity(0.14))
                    .hover(move |s| s.bg(white.opacity(0.22)))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .items_center()
                    .pt(px(7.))
                    .child(icon(sign, white, pixels()))
                    .child(div().text_size(px(12.)).line_height(px(18.)).font_weight(FontWeight::SEMIBOLD).text_color(white).child(words))
                    .on_click(cx.listener(move |this, _, window, cx| this.gift_step(serial, step.clone(), window, cx)))
            }),
        ))
    }

    pub(super) fn gift_view_box(&self, bill: &Bill, view: &View, cx: &mut Context<Self>) -> Div {
        let steps = steps(view, self.gift_worn(view.owner));
        let menu = self.gifts.menu.filter(|(serial, _)| *serial == bill.serial).map(|(serial, at)| {
            let items = steps.iter().enumerate().map(|(at, step)| {
                let step = step.clone();
                let (sign, words) = look_of(&step);
                let item = menu_item(("gift-menu", at), sign, words, pixels());
                item.on_click(cx.listener(move |this, _, window, cx| this.gift_step(serial, step.clone(), window, cx)))
            });
            popup(
                at,
                items.collect::<Vec<Stateful<Div>>>(),
                cx.listener(|this, _, _, cx| {
                    this.gifts.menu = None;
                    cx.notify();
                }),
            )
        });
        let body = match unique(&view.gift) {
            Some(gift) => self.gift_unique_box(bill, view, gift, &steps, cx),
            None => self.gift_usual_box(bill, view, cx),
        };
        body.children(menu)
    }

    fn gift_unique_box(&self, bill: &Bill, view: &View, gift: &types::UpgradedGift, steps: &[Step], cx: &mut Context<Self>) -> Div {
        let actions = self.gift_actions(bill.serial, steps, cx);
        let height = if actions.is_some() { COVER + 66. } else { COVER };
        let mut rows = Vec::new();
        if view.owner != 0 {
            rows.push(("lng_gift_unique_owner", Cell::Peer(view.owner)));
        } else if !gift.owner_name.is_empty() {
            rows.push(("lng_gift_unique_owner", Cell::Text(gift.owner_name.clone())));
        } else if !gift.owner_address.is_empty() {
            rows.push(("lng_gift_unique_owner", Cell::Text(gift.owner_address.clone())));
        }
        if let Some(host) = gift.host_id.as_ref().map(sender_id).filter(|host| *host != view.owner) {
            rows.push(("lng_gift_unique_telegram", Cell::Peer(host)));
        }
        for (key, (_, name, rare)) in ["lng_gift_unique_model", "lng_gift_unique_backdrop", "lng_gift_unique_symbol"].into_iter().zip(attributes(gift)) {
            rows.push((key, Cell::Tagged(name.to_string(), rarity(rare))));
        }
        let amount = grouped(gift.max_upgraded_count.max(0) as u128);
        let count = i64::from(gift.total_upgraded_count.max(0));
        let count = tn("lng_gift_unique_availability", count, &[("amount", &amount)])
            .replacen(&count.to_string(), &grouped(count as u128), 1);
        rows.push(("lng_gift_unique_availability_label", Cell::Text(count)));
        if gift.value_amount > 0 {
            let worth = format!("~{}", crate::bots::pay::price(gift.value_amount, &gift.value_currency));
            rows.push(("lng_gift_unique_value", Cell::Text(worth)));
        }
        if let Some(price) = gift.resale_parameters.as_ref() {
            let price = match price.toncoin_only {
                true => GiftResalePrice::Ton(types::GiftResalePriceTon { toncoin_cent_count: price.toncoin_cent_count }),
                false => GiftResalePrice::Star(types::GiftResalePriceStar { star_count: price.star_count }),
            };
            rows.push(("lng_gift_link_label_value", Cell::Text(worth(&price))));
        }
        if let Some(first) = &gift.original_details {
            rows.push(("", Cell::Text(self.gift_first(first))));
        }
        let button = match deal::resale(gift).filter(|_| main_step(view).is_some()).and_then(Sum::text) {
            Some(cost) => tf("lng_gift_buy_resale_button", &[("cost", &cost)]),
            None => t("lng_box_ok").into(),
        };
        div()
            .relative()
            .flex()
            .flex_col()
            .pb(px(12.))
            .child(self.gift_cover(bill.serial, &Cover::of(gift), height, actions, true, cx))
            .child(self.star_table(bill.serial, rows, cx))
            .children(self.gift_seen(bill.serial, view, cx))
            .child(self.star_button(bill, button, cx))
    }

    /// Who gave it to whom before it became what it is
    fn gift_first(&self, first: &types::UpgradedGiftOriginalDetails) -> String {
        let (to, date) = (self.gift_peer_name(sender_id(&first.receiver_id)), day_label(first.date.into()));
        let from = first.sender_id.as_ref().map(|from| self.gift_peer_name(sender_id(from)));
        let said = first.text.text.as_str();
        match (&from, said.is_empty()) {
            (Some(from), true) => tf("lng_gift_unique_info_sender", &[("from", from), ("recipient", &to), ("date", &date)]),
            (Some(from), false) => tf(
                "lng_gift_unique_info_sender_comment",
                &[("from", from), ("recipient", &to), ("date", &date), ("text", said)],
            ),
            (None, true) => tf("lng_gift_unique_info_reciever", &[("recipient", &to), ("date", &date)]),
            (None, false) => {
                tf("lng_gift_unique_info_reciever_comment", &[("recipient", &to), ("date", &date), ("text", said)])
            }
        }
    }

    fn gift_usual_box(&self, bill: &Bill, view: &View, cx: &mut Context<Self>) -> Div {
        let gift = &view.gift;
        let SentGift::Regular(types::SentGiftRegular { gift: kind }) = &gift.gift else { return div() };
        let head = match (view.sent, view.owner == self.me) {
            (true, _) => "lng_credits_box_history_entry_gift_sent",
            (_, true) => "lng_credits_box_history_entry_gift_name",
            _ => "lng_gift_link_label_gift",
        };
        let about = match () {
            _ if gift.was_refunded => t("lng_action_gift_refunded").to_string(),
            _ if view.mine && gift.sell_star_count > 0 => {
                tn(if view.owner < 0 { "lng_action_gift_channel_about" } else { "lng_action_gift_got_stars_text" }, gift.sell_star_count, &[])
            }
            _ if view.sent && gift.sell_star_count > 0 => tn(
                "lng_action_gift_sent_text",
                gift.sell_star_count,
                &[("user", &format!("**{}**", self.gift_peer_name(view.owner)))],
            ),
            _ => String::new(),
        };
        let mut rows = Vec::new();
        if view.sent {
            rows.push(("lng_credits_box_history_entry_peer", Cell::Peer(view.owner)));
        } else {
            rows.push(match gift.sender_id.as_ref().map(sender_id) {
                Some(from) => ("lng_credits_box_history_entry_peer_in", Cell::Peer(from)),
                None => ("lng_credits_box_history_entry_peer_in", Cell::Text(t("lng_credits_box_history_entry_anonymous").into())),
            });
        }
        if gift.date != 0 {
            rows.push(("lng_gift_link_label_date", Cell::Text(exact(gift.date.into()))));
        }
        let cost = format!("{} {STAR}", grouped(kind.star_count.max(0) as u128));
        rows.push(("lng_gift_link_label_value", match view.mine && gift.sell_star_count > 0 {
            true => Cell::Step(cost, tn("lng_gift_sell_small", gift.sell_star_count, &[]), Step::Sell),
            false => Cell::Text(cost),
        }));
        if let Some(limits) = &kind.overall_limits {
            let all = grouped(limits.total_count.max(0) as u128);
            rows.push(("lng_gift_availability", Cell::Text(match limits.remaining_count {
                0 => tf("lng_gift_availability_none", &[("amount", &all)]),
                left => tn("lng_gift_availability_left", left.into(), &[("amount", &all)]).replacen(
                    &left.to_string(),
                    &grouped(left.max(0) as u128),
                    1,
                ),
            })));
        }
        if gift.can_be_upgraded {
            let now = t("lng_gift_unique_status_non").to_string();
            rows.push(("lng_gift_unique_status", match view.mine {
                true => Cell::Step(now, t("lng_gift_unique_upgrade").into(), Step::Upgrade),
                false => Cell::Text(now),
            }));
        }
        if !gift.text.text.is_empty() {
            rows.push(("", Cell::Text(gift.text.text.clone())));
        }
        let button = t(match main_step(view) {
            Some(_) if view.mine => "lng_gift_upgrade_free",
            Some(_) => "lng_gift_unique_gift_upgrade",
            None => "lng_box_ok",
        });
        self.star_sheet(bill, cx)
            .child(div().mt(px(24.)).flex().justify_center().child(self.gift_picture(&kind.sticker, STICKER)))
            .child(title(t(head)))
            .when(!about.is_empty(), |el| el.child(centered(emoji::rich(&about))))
            .child(self.star_table(bill.serial, rows, cx))
            .children(self.gift_seen(bill.serial, view, cx))
            .child(self.star_button(bill, button, cx))
    }

    /// Whether an own gift is on the page, with a link that changes it
    fn gift_seen(&self, serial: u64, view: &View, cx: &mut Context<Self>) -> Option<Div> {
        let (gift, channel) = (&view.gift, view.owner < 0);
        if !view.mine || gift.received_gift_id.is_empty() || unique(gift).is_some_and(|gift| gift.is_burned) {
            return None;
        }
        let (hint, link) = match (gift.is_saved, channel) {
            (true, false) => ("lng_gift_visible_hint", "lng_gift_visible_hide_arrow"),
            (true, true) => ("lng_gift_visible_hint_channel", "lng_gift_visible_hide_arrow"),
            (false, true) => ("lng_gift_hidden_hint_channel", "lng_gift_visible_show_arrow"),
            _ if unique(gift).is_some() => ("lng_gift_hidden_unique", "lng_gift_visible_show_arrow"),
            _ => ("lng_gift_hidden_hint", "lng_gift_visible_show_arrow"),
        };
        let on = !gift.is_saved;
        let link = div()
            .id("gift-seen")
            .cursor_pointer()
            .text_color(c("windowActiveTextFg"))
            .hover(|s| s.underline())
            .child(tf(link, &[("arrow", "\u{203a}")]))
            .on_click(cx.listener(move |this, _, window, cx| this.gift_step(serial, Step::Show(on), window, cx)));
        let unseen = (gift.is_private && gift.sender_id.is_some() && unique(gift).is_none()).then(|| {
            let hint = if channel { "lng_gift_anonymous_hint_channel" } else { "lng_gift_anonymous_hint" };
            div().w_full().pt(px(8.)).text_center().child(t(hint))
        });
        let line = div().px(px(24.)).pt(px(12.)).flex().flex_wrap().justify_center().gap_x(px(4.));
        Some(line.text_size(px(12.)).text_color(c("windowSubTextFg")).child(t(hint)).child(link).children(unseen))
    }

    /// The question before a gift is worn: what it gives
    pub(super) fn gift_wear_box(&self, bill: &Bill, view: &View, cx: &mut Context<Self>) -> Div {
        let Some(gift) = unique(&view.gift) else { return div() };
        let channel = view.owner < 0;
        let lines = [
            ("menu_nft_wear", "lng_gift_wear_badge_title", if channel { "lng_gift_wear_badge_about_channel" } else { "lng_gift_wear_badge_about" }),
            ("menu_colors", "lng_gift_wear_design_title", if channel { "lng_gift_wear_design_about_channel" } else { "lng_gift_wear_design_about" }),
            ("menu_stealth", "lng_gift_wear_proof_title", if channel { "lng_gift_wear_proof_about_channel" } else { "lng_gift_wear_proof_about" }),
        ];
        div()
            .relative()
            .flex()
            .flex_col()
            .pb(px(12.))
            .child(self.gift_cover(bill.serial, &Cover::of(gift), COVER, None, false, cx))
            .child(title(&tf("lng_gift_wear_title", &[("name", &name(gift))])))
            .child(centered(t("lng_gift_wear_about")))
            .child(div().mt(px(10.)).px(px(28.)).flex().flex_col().gap(px(12.)).children(lines.map(|(sign, head, about)| {
                div().flex().gap(px(14.)).child(icon(sign, c("windowBoldFg"), pixels())).child(
                    div().flex_1().min_w_0().child(div().font_weight(FontWeight::SEMIBOLD).child(t(head))).child(
                        div().text_color(c("windowSubTextFg")).child(t(about)),
                    ),
                )
            })))
            .child(self.star_button(bill, t("lng_gift_wear_start"), cx))
    }
}


/// Which gifts are over the others when one more is, or one of them is not.
/// Nothing when there is no room.
fn pinned(now: &[types::ReceivedGift], id: &str, on: bool, most: usize) -> Option<Vec<String>> {
    let others = now.iter().filter(|gift| gift.is_pinned && gift.received_gift_id != id);
    let others = others.map(|gift| gift.received_gift_id.clone());
    let all: Vec<String> = on.then(|| id.to_string()).into_iter().chain(others).collect();
    (!on || all.len() <= most).then_some(all)
}

async fn set_pinned(owner: i64, id: &str, on: bool, client: i32) -> Result<bool, types::Error> {
    let owner = crate::stars::sender(owner, owner > 0);
    let most = match functions::get_option("pinned_gift_count_max".into(), client).await {
        Ok(OptionValue::Integer(most)) => most.value.max(0) as usize,
        _ => 6,
    };
    // Those on top come first.
    let ReceivedGifts::ReceivedGifts(now) = functions::get_received_gifts(
        owner.clone(), 0, true, false, false, false, false, false, false, false, false, String::new(), 50, client,
    )
    .await?;
    let Some(all) = pinned(&now.gifts, id, on, most) else { return Ok(false) };
    functions::set_pinned_gifts(owner, all, client).await.map(|()| true)
}

#[cfg(test)]
mod tests {
    use super::{super::demo, *};

    fn view(mut change: impl FnMut(&mut types::ReceivedGift)) -> View {
        let mut gift = bare(SentGift::Upgraded(types::SentGiftUpgraded { gift: demo::unique(7) }));
        (gift.received_gift_id, gift.is_saved) = ("7_1".into(), true);
        change(&mut gift);
        View { gift, owner: 1, mine: true, sent: false, to: 0 }
    }

    #[test]
    fn only_the_owner_does_something_with_a_gift() {
        let own = [Step::Pin(true), Step::Link, Step::Show(false), Step::Theme, Step::Wear(true), Step::Price(false)];
        assert_eq!(steps(&view(|_| ()), 0), own);
        assert!(steps(&view(|gift| gift.can_be_transferred = true), 0).contains(&Step::Transfer));
        assert_eq!(steps(&view(|gift| gift.is_pinned = true), 7)[..2], [Step::Pin(false), Step::Link]);
        assert!(steps(&view(|_| ()), 7).contains(&Step::Wear(false)));
        // A hidden gift cannot be pinned.
        assert_eq!(steps(&view(|gift| gift.is_saved = false), 0)[0], Step::Link);
        let other = View { mine: false, ..view(|_| ()) };
        assert_eq!(steps(&other, 0), [Step::Link, Step::Offer]);
        // Telegram has not told which gift of the account it is.
        assert_eq!(steps(&view(|gift| gift.received_gift_id.clear()), 0), [Step::Link]);
    }

    #[test]
    fn a_gift_that_went_on_is_nobodys_own() {
        let told = |was_transferred, owner: i64| {
            let owner_id = Some(crate::stars::sender(owner, true));
            let mut content = demo::of_unique(types::UpgradedGift { owner_id, ..demo::unique(7) }, 1);
            if let MessageContent::MessageUpgradedGift(m) = &mut content {
                m.was_transferred = was_transferred;
            }
            holder(&content, 1)
        };
        assert_eq!(told(false, 1), 1);
        assert_eq!(told(true, 5), 5);
        // The message is older than the new owner, who is not known then.
        assert_eq!(told(true, 1), 0);
    }

    #[test]
    fn a_pin_keeps_the_others_and_their_order() {
        let gift = |id: &str, is_pinned| types::ReceivedGift { received_gift_id: id.into(), is_pinned, ..view(|_| ()).gift };
        let now = [gift("a", true), gift("b", true), gift("c", false)];
        let after = |id, on, most| pinned(&now, id, on, most).map(|all| all.join(" "));
        assert_eq!(after("c", true, 3).as_deref(), Some("c a b"));
        assert_eq!(after("a", true, 3).as_deref(), Some("a b"));
        assert_eq!(after("a", false, 3).as_deref(), Some("b"));
        assert_eq!(after("c", true, 2), None);
    }

    #[test]
    fn how_rare_a_part_is() {
        let of = |per_mille| rarity(&Rarity::PerMille(types::UpgradedGiftAttributeRarityPerMille { per_mille }));
        assert_eq!([of(0), of(4), of(12), of(20)], ["<0.1%", "0.4%", "1.2%", "2%"]);
    }
}
