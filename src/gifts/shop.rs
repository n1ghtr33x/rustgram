//! The shop: whom a gift is for, what there is, and the words that go with
//! it. ChooseStarGiftRecipient, GiftBox and SendGiftBox of star_gift_box.cpp.

use super::{
    Page,
    deal::{Act, Ask, Sum},
    tile::{Tile, grid},
};
use crate::{
    bots::pay::price,
    kit::{
        boxes::checkbox,
        emoji,
        icons::icon,
        input::TextInput,
        lang::{t, tf, tn},
        scroll,
        theme::c,
    },
    messages::reactions::pixels,
    stars::{STAR, amount::grouped, sheet::{Bill, WIDE, centered, title}},
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Entity, FontWeight, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{AvailableGifts, InputInvoice, PremiumGiftPaymentOptions, SentGift, TelegramPaymentPurpose, UserFullInfo},
    functions, types,
};

/// Somebody is chosen for something.
#[derive(Clone)]
pub struct To {
    pub query: Entity<TextInput>,
    pub what: For,
}

#[derive(Clone)]
pub enum For {
    /// For a gift of the shop
    Shop,
    /// For an own gift, which goes there
    Transfer(Box<types::ReceivedGift>),
    /// For the chat that will look like a gift
    Theme(Box<types::UpgradedGift>),
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    All,
    Collectibles,
}

/// What there is for somebody
#[derive(Clone)]
pub struct Shop {
    pub to: i64,
    /// Nothing while they are on their way
    gifts: Option<Vec<types::AvailableGift>>,
    premium: Vec<types::PremiumGiftPaymentOption>,
    accepts: types::AcceptedGiftTypes,
    /// Whoever wants stars for messages gets no words with a gift.
    words: bool,
    tab: Tab,
    failed: Option<String>,
}

/// What goes with a gift: SendGiftBox
#[derive(Clone)]
pub struct Letter {
    pub to: i64,
    pub thing: Thing,
    pub field: Entity<TextInput>,
    /// Words may go with it.
    pub words: bool,
    /// Who gives it is hidden from others.
    pub hidden: bool,
    /// The upgrade is paid for too.
    pub rises: bool,
    /// The longest text
    pub most: usize,
}

#[derive(Clone)]
pub enum Thing {
    Gift(Box<types::Gift>),
    Premium(Box<types::PremiumGiftPaymentOption>),
    /// The words for a gift that may be won
    Bid(Box<super::auction::Auction>),
}

const EVERYTHING: types::AcceptedGiftTypes = types::AcceptedGiftTypes {
    unlimited_gifts: true,
    limited_gifts: true,
    upgraded_gifts: true,
    gifts_from_channels: true,
    premium_subscription: true,
};

/// Whether none of a limited gift is left
pub fn sold_out(gift: &types::Gift) -> bool {
    gift.overall_limits.as_ref().is_some_and(|limits| limits.remaining_count <= 0)
}

/// What is offered to somebody who takes only some kinds of gifts. Limited
/// ones cannot go to a channel.
fn offered<'a>(all: &'a [types::AvailableGift], tab: Tab, accepts: &types::AcceptedGiftTypes, to: i64) -> Vec<&'a types::AvailableGift> {
    let fits = |one: &&types::AvailableGift| {
        let limited = one.gift.overall_limits.is_some();
        let taken = if limited { accepts.limited_gifts && to > 0 } else { accepts.unlimited_gifts };
        // On the market they are collectible.
        let resold = one.resale_count > 0 && accepts.upgraded_gifts;
        let shown = match tab {
            Tab::All => true,
            Tab::Collectibles => resold || limited && one.gift.upgrade_star_count > 0,
        };
        shown && (taken || resold)
    };
    all.iter().filter(fits).collect()
}

/// What is paid for a gift in stars, with the upgrade if `rises`
pub fn cost(gift: &types::Gift, rises: bool) -> Sum {
    Sum::Stars(gift.star_count.saturating_add(if rises { gift.upgrade_star_count } else { 0 }))
}

/// What is told when it is sent, to somebody else if there is a name
fn sent(cost: Sum, user: Option<&str>) -> String {
    let title = t("lng_gift_sent_title");
    match user {
        Some(user) => format!("{title}\n{}", tn("lng_gift_sent_about", cost.stars(), &[("user", user)])),
        None => title.into(),
    }
}

impl Letter {
    pub fn cost(&self) -> Sum {
        match &self.thing {
            Thing::Gift(gift) => cost(gift, self.rises),
            Thing::Premium(_) | Thing::Bid(_) => Sum::Free,
        }
    }

    /// The gift is as the shop has it now. Returns what it costs.
    pub fn renew(&mut self, gift: types::Gift) -> Sum {
        self.rises &= gift.upgrade_star_count > 0;
        self.thing = Thing::Gift(Box::new(gift));
        self.cost()
    }
}

/// Whether the button is asked for, and whether anything can be given
fn wants(settings: &types::GiftSettings) -> (bool, bool) {
    let takes = &settings.accepted_gift_types;
    let any = takes.premium_subscription || takes.unlimited_gifts || takes.limited_gifts || takes.upgraded_gifts;
    (settings.show_gift_button, any)
}

/// Either of the two has asked for the button, or it is a birthday; and
/// whoever takes nothing is not offered anything.
fn has_button(theirs: Option<(bool, bool)>, own: Option<(bool, bool)>, birthday: bool) -> bool {
    let shows = |known: Option<(bool, bool)>| known.is_some_and(|(shows, _)| shows);
    (shows(theirs) || shows(own) || birthday) && theirs.is_none_or(|(_, takes)| takes)
}

impl Rustgram {
    /// Whether somebody can be given something: Ui::CanSendStarGiftTo
    pub fn gift_takes(&self, profile: &crate::people::profile::Profile) -> bool {
        let user = profile.user;
        if !self.is_person(profile.peer) {
            let channel = self.chat(profile.peer).is_some_and(|chat| chat.kind == crate::telegram::model::ChatKind::Channel);
            return channel && profile.giftable;
        }
        let bot = self.people.get(&user).is_some_and(|person| person.bot);
        user != self.me && !bot && !crate::kit::theme::is_gone(user) && !crate::calls::link_call::SERVICES.contains(&user)
    }

    /// What the full information about a person says about gifts
    pub fn gift_note_full(&mut self, user: i64, full: &types::UserFullInfo) {
        self.gifts.wanted.insert(user, wants(&full.gift_settings));
    }

    /// Asks that about the person of a chat that has just been opened
    pub fn gift_want(&mut self, chat: i64, cx: &mut Context<Self>) {
        let (Some(client), Some(user)) = (self.client(), self.chat(chat).map(|chat| chat.peer)) else { return };
        for user in [user, self.me] {
            if user <= 0 || !self.is_person(user) || self.gifts.wanted.contains_key(&user) {
                continue;
            }
            cx.spawn(async move |this, cx| {
                let found = functions::get_user_full_info(user, client).await;
                let _ = this.update(cx, |this, cx| {
                    if let Ok(UserFullInfo::UserFullInfo(full)) = found {
                        this.gift_note_full(user, &full);
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// HistoryWidget::refreshSendGiftToggle: a gift beside the text field
    pub fn gift_button(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let user = self.chat(self.selected.filter(|_| self.thread.is_none())?)?.peer;
        let known = |user: i64| self.gifts.wanted.get(&user).copied();
        let asked = has_button(known(user), known(self.me), self.birthdays.contains(&user));
        let person = user > 0 && self.is_person(user) && user != self.me;
        let bot = self.people.get(&user).is_some_and(|person| person.bot);
        let gone = crate::kit::theme::is_gone(user) || crate::calls::link_call::SERVICES.contains(&user);
        (asked && person && !bot && !gone).then(|| {
            div()
                .id("gift-button")
                .flex_none()
                .w(px(40.))
                .h(px(46.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon("chat_input_gift", c("historyComposeIconFg"), scale))
                .on_click(cx.listener(move |this, _, window, cx| this.gift_shop(user, window, cx)))
        })
    }

    /// Asks whom a gift is for
    pub fn gift_choose(&mut self, what: For, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.box_field(t("lng_gift_recipient_search"), "", window, cx);
        self.gift_open(Page::To(To { query, what }), window, cx);
    }

    /// Somebody was chosen.
    fn gift_chosen(&mut self, serial: u64, to: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Page::To(chosen)) = self.gift_page(serial).map(|page| page.clone()) else { return };
        match chosen.what {
            For::Shop => self.gift_shop(to, window, cx),
            For::Transfer(gift) => self.gift_transfer_to(&gift, to, window, cx),
            For::Theme(gift) => self.gift_theme_to(serial, *gift, to, window, cx),
        }
    }

    /// Opens the shop: ShowStarGiftBox
    pub fn gift_shop(&mut self, to: i64, window: &mut Window, cx: &mut Context<Self>) {
        let shop = Shop { to, gifts: None, premium: Vec::new(), accepts: EVERYTHING, words: true, tab: Tab::All, failed: None };
        let serial = self.gift_open(Page::Shop(shop), window, cx);
        self.gift_shop_load(serial, to, cx);
    }

    fn gift_shop_load(&mut self, serial: u64, to: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            if let Some(Page::Shop(shop)) = self.gift_page(serial) {
                (shop.gifts, shop.premium) = (Some(super::demo::shop()), super::demo::premium());
            }
            return cx.notify();
        };
        let person = to > 0;
        cx.spawn(async move |this, cx| {
            let full = match person {
                true => functions::get_user_full_info(to, client).await.ok(),
                false => None,
            };
            let (accepts, words) = full.map_or((None, true), |UserFullInfo::UserFullInfo(full)| {
                let accepts = Some(full.gift_settings.accepted_gift_types);
                (accepts, full.outgoing_paid_message_star_count == 0)
            });
            let gifts = functions::get_available_gifts(client).await;
            let premium = match person && accepts.as_ref().is_none_or(|accepts| accepts.premium_subscription) {
                true => functions::get_premium_gift_payment_options(client).await.ok(),
                false => None,
            };
            let _ = this.update(cx, |this, cx| {
                let Some(Page::Shop(shop)) = this.gift_page(serial) else { return };
                shop.words = words;
                if let Some(accepts) = accepts {
                    shop.accepts = accepts;
                }
                // ponytail: giftPremiumWithStars is for bots alone, so what is
                // sold for money is all that can be offered.
                if let Some(PremiumGiftPaymentOptions::PremiumGiftPaymentOptions(found)) = premium {
                    shop.premium = found.options.into_iter().filter(|option| option.amount > 0 && option.currency != "XTR").collect();
                }
                let mut pictures: Vec<types::Sticker> = shop.premium.iter().filter_map(|option| option.sticker.clone()).collect();
                match gifts {
                    Ok(AvailableGifts::AvailableGifts(found)) => {
                        pictures.extend(found.gifts.iter().map(|one| one.gift.sticker.clone()));
                        shop.gifts = Some(found.gifts);
                    }
                    Err(error) => shop.failed = Some(tf("own_did_not_work", &[("reason", &error.message)])),
                }
                for sticker in &pictures {
                    this.gift_fetch(sticker, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// One of the gifts was pressed.
    fn gift_shop_pick(&mut self, serial: u64, to: i64, one: types::AvailableGift, window: &mut Window, cx: &mut Context<Self>) {
        let gift = &one.gift;
        if let Some(info) = &gift.auction_info {
            let words = matches!(self.gift_page(serial), Some(Page::Shop(shop)) if shop.words);
            return self.gift_auction(info.id.clone(), to, words, window, cx);
        }
        if one.resale_count > 0 && sold_out(gift) {
            return self.gift_market(one.gift, one.title, to, window, cx);
        }
        if sold_out(gift) {
            let count = gift.overall_limits.as_ref().map_or(0, |limits| limits.total_count);
            let words = tn("lng_gift_sold_out_text", count.into(), &[]);
            return self.notify_user(format!("{}\n{words}", t("lng_gift_sold_out_title")), cx);
        }
        if gift.is_premium && !self.may_have_status() {
            let count = gift.user_limits.as_ref().map_or(1, |limits| limits.total_count);
            return self.notify_user(tn("lng_gift_premium_text", count.into(), &[]).replace("**", ""), cx);
        }
        if let Some(limits) = gift.user_limits.as_ref().filter(|limits| limits.remaining_count <= 0) {
            let words = tn("lng_gift_sent_finished", limits.total_count.into(), &[]).replace("**", "");
            return self.notify_user(words, cx);
        }
        self.gift_write(serial, to, Thing::Gift(Box::new(one.gift)), window, cx);
    }

    /// Opens the page with the words that go with a gift.
    pub(super) fn gift_write(&mut self, shop: u64, to: i64, thing: Thing, window: &mut Window, cx: &mut Context<Self>) {
        let words = match &thing {
            Thing::Bid(auction) => auction.words,
            _ => matches!(self.gift_page(shop), Some(Page::Shop(shop)) if shop.words),
        };
        let field = self.box_field(t("lng_gift_send_message"), "", window, cx);
        let locked = match &thing {
            Thing::Gift(gift) if i64::from(gift.next_send_date) > crate::telegram::model::now() => Some(gift.id),
            _ => None,
        };
        let letter = Letter { to, thing, field, words, hidden: false, rises: false, most: 255 };
        let serial = self.gift_open(Page::Write(letter), window, cx);
        let Some(client) = self.client() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let most = functions::get_option("gift_text_length_max".into(), client).await;
            let may = match locked {
                Some(id) => functions::can_send_gift(id, client).await.ok(),
                None => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if let (Some(Page::Write(letter)), Ok(tdlib_rs::enums::OptionValue::Integer(most))) = (this.gift_page(serial), most) {
                    letter.most = most.value.max(0) as usize;
                }
                if let Some(tdlib_rs::enums::CanSendGiftResult::Fail(no)) = may {
                    this.star_close(serial, window, cx);
                    this.notify_user(format!("{}\n{}", t("lng_gift_locked_title"), no.reason.text), cx);
                }
            });
        })
        .detach();
    }

    /// The button under the letter. The gift, the sum and whoever gets it are
    /// those of the letter.
    pub(super) fn gift_send(&mut self, serial: u64, letter: Letter, window: &mut Window, cx: &mut Context<Self>) {
        let text = match letter.words {
            true => letter.field.read(cx).written().write(),
            false => types::FormattedText::default(),
        };
        if text.text.encode_utf16().count() > letter.most {
            return self.star_tell(serial, tf("own_gift_long_text", &[("count", &letter.most.to_string())]), cx);
        }
        let name = self.gift_peer_name(letter.to);
        match letter.thing.clone() {
            Thing::Gift(gift) => {
                let done = sent(letter.cost(), (letter.to != self.me).then_some(&*name));
                let act = Act::Send { gift: gift.id, to: letter.to, text, hidden: letter.hidden, rises: letter.rises };
                self.gift_do(serial, Ask::shown(letter.cost(), act, done), window, cx);
            }
            Thing::Premium(option) => {
                let purpose = TelegramPaymentPurpose::PremiumGift(types::TelegramPaymentPurposePremiumGift {
                    currency: option.currency,
                    amount: option.amount,
                    user_id: letter.to,
                    month_count: option.month_count,
                    text,
                });
                // This asks for the form; its sum is on the button of the next
                // box. The letter waits for it, and the bill knows its letter.
                self.raffle_new_bill(serial, InputInvoice::Telegram(types::InputInvoiceTelegram { purpose }), window, cx);
            }
            Thing::Bid(auction) => {
                self.star_close(serial, window, cx);
                self.gift_bid(*auction, Some((text, letter.hidden)), window, cx);
            }
        }
    }

    // What the boxes look like

    pub(super) fn gift_to_box(&self, bill: &Bill, to: &To, cx: &mut Context<Self>) -> Div {
        let own = matches!(to.what, For::Shop).then(|| t("lng_gift_self_status"));
        let name = if matches!(to.what, For::Shop) { t("lng_gift_premium_or_stars") } else { t("lng_gift_transfer_choose") };
        self.star_people(bill, name, &to.query, own, Self::gift_chosen, cx)
    }

    pub(super) fn gift_shop_box(&self, bill: &Bill, shop: &Shop, cx: &mut Context<Self>) -> Div {
        let (serial, to, own) = (bill.serial, shop.to, shop.to == self.me);
        let name = self.gift_peer_name(to);
        let bold = format!("**{name}**");
        let face = div().flex().justify_center().child(avatar(to, &name, self.star_photo(to).as_ref(), 80.));
        let premium = (!shop.premium.is_empty() && to > 0 && !own).then(|| {
            let (columns, side) = grid(WIDE, 100.);
            let most = shop.premium.iter().map(|option| option.discount_percentage).max().unwrap_or(0);
            let tiles = shop.premium.iter().take(columns).enumerate().map(|(at, option)| {
                let option = option.clone();
                self.gift_premium_tile(at, &option, (side, 164.), most)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.gift_write(serial, to, Thing::Premium(Box::new(option.clone())), window, cx)
                    }))
            });
            let about = tf("lng_gift_premium_about", &[("name", &bold), ("features", "")]);
            div()
                .child(title(t("lng_gift_premium_subtitle")).pt(px(0.)))
                .child(centered(emoji::rich(about.trim_end())))
                .child(div().px(px(11.)).pt(px(12.)).flex().gap(px(10.)).children(tiles))
        });
        let (head, about) = match () {
            _ if own => ("lng_gift_self_title", t("lng_gift_self_about").to_string()),
            _ if to < 0 => ("lng_gift_channel_title", tf("lng_gift_channel_about", &[("name", &bold)])),
            _ => ("lng_gift_stars_subtitle", tf("lng_gift_stars_about", &[("name", &bold), ("link", "")])),
        };
        let all = shop.gifts.as_deref().unwrap_or_default();
        let has = |tab| !offered(all, tab, &shop.accepts, to).is_empty();
        let tabs = [
            (Tab::All, "lng_gift_stars_tabs_all"),
            (Tab::Collectibles, "lng_gift_stars_tabs_collectibles"),
        ];
        let tabs = tabs.into_iter().filter(|(tab, _)| has(*tab)).enumerate().map(|(at, (tab, words))| {
            // giftBoxTabPadding 8 and 2, giftBoxTabSkip 2
            let on = shop.tab == tab;
            div()
                .id(("gift-shop-tab", at))
                .px(px(8.))
                .py(px(2.))
                .rounded_full()
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if on { "windowBoldFg" } else { "windowSubTextFg" }))
                .when(on, |el| el.bg(c("windowBgRipple")))
                .child(t(words))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Page::Shop(shop)) = this.gift_page(serial) {
                        shop.tab = tab;
                    }
                    cx.notify();
                }))
        });
        let (columns, side) = grid(WIDE, 100.);
        let shown = offered(all, shop.tab, &shop.accepts, to);
        let rows = shown.chunks(columns).enumerate().map(|(row, gifts)| {
            div().flex().gap(px(10.)).children(gifts.iter().enumerate().map(|(at, one)| {
                let one = (*one).clone();
                let gift = SentGift::Regular(types::SentGiftRegular { gift: one.gift.clone() });
                self.gift_tile(("gift-sold", row * columns + at), &gift, &shop_tile(&one), (side, 140.))
                    .on_click(cx.listener(move |this, _, window, cx| this.gift_shop_pick(serial, to, one.clone(), window, cx)))
            }).collect::<Vec<_>>())
        });
        let quiet = |words: &str| div().py(px(24.)).text_center().text_color(c("windowSubTextFg")).child(words.to_string());
        let note = match (&shop.failed, &shop.gifts) {
            (Some(failed), _) => Some(quiet(failed)),
            (_, None) => Some(quiet(t("lng_contacts_loading"))),
            _ if shown.is_empty() => Some(quiet(t("lng_edit_privacy_gifts_restricted"))),
            _ => None,
        };
        let list = div()
            .id("gift-shop")
            .max_h(px(crate::ui::list_room(80., 520.)))
            .overflow_y_scroll()
            .pb(px(8.))
            .child(face)
            .children(premium)
            .child(title(t(head)))
            .child(centered(emoji::rich(about.trim_end())))
            .child(div().pt(px(12.)).pb(px(8.)).px(px(11.)).flex().flex_wrap().justify_center().gap(px(2.)).children(tabs))
            .child(div().px(px(11.)).flex().flex_col().gap(px(8.)).children(rows))
            .children(note);
        // The balance and the cross stay over what is scrolled.
        self.star_sheet(bill, cx).child(div().mt(px(46.)).child(scroll::scrolled("gift-shop-scroll", list, |bar| bar.solid())))
    }

    /// A term of Premium: the gift box of 164 in height with its price
    fn gift_premium_tile(&self, at: usize, option: &types::PremiumGiftPaymentOption, size: (f32, f32), most: i32) -> Stateful<Div> {
        let months = tn("lng_premium_gift_duration_months", option.month_count.into(), &[]);
        let less = option.discount_percentage;
        let badge = (less > 0).then(|| {
            div()
                .absolute()
                .right(px(4.))
                .top(px(4.))
                .px(px(5.))
                .rounded_full()
                .bg(c(if less == most { "attentionButtonFg" } else { "windowActiveTextFg" }))
                .text_color(c("windowBg"))
                .text_size(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(format!("\u{2212}{less}%"))
        });
        div()
            .id(("gift-premium", at))
            .relative()
            .w(px(size.0))
            .h(px(size.1))
            .rounded(px(12.))
            .bg(c("windowBgOver"))
            .cursor_pointer()
            .flex()
            .flex_col()
            .items_center()
            .child(div().h(px(84.)).pt(px(4.)).children(option.sticker.as_ref().map(|sticker| self.gift_picture(sticker, 76.))))
            .child(div().font_weight(FontWeight::SEMIBOLD).line_height(px(18.)).child(t("lng_gift_premium_label")))
            .child(div().line_height(px(18.)).child(months))
            .child(
                div()
                    .absolute()
                    .bottom(px(12.))
                    .h(px(24.))
                    .px(px(10.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .bg(c("lightButtonBgOver"))
                    .text_color(c("windowActiveTextFg"))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(price(option.amount, &option.currency)),
            )
            .children(badge)
    }

    pub(super) fn gift_write_box(&self, bill: &Bill, letter: &Letter, cx: &mut Context<Self>) -> Div {
        let (serial, to, own) = (bill.serial, letter.to, letter.to == self.me);
        let name = self.gift_peer_name(to);
        let words = letter.words;
        let typed = letter.field.read(cx).text().trim().to_string();
        let gift = match &letter.thing {
            Thing::Gift(gift) => Some(&**gift),
            Thing::Bid(auction) => Some(&auction.state.gift),
            Thing::Premium(_) => None,
        };
        let (sticker, head, about) = match (&letter.thing, gift) {
            (_, Some(gift)) => {
                let head = match own {
                    true => t("lng_action_gift_self_subtitle").to_string(),
                    false => tf("lng_action_gift_got_subtitle", &[("user", &self.gift_peer_name(self.me))]),
                };
                let sells = gift.default_sell_star_count;
                let about = match () {
                    _ if letter.rises => t("lng_action_gift_got_upgradable_text").to_string(),
                    _ if sells == 0 => String::new(),
                    _ => tn(if to < 0 { "lng_action_gift_channel_about" } else { "lng_action_gift_got_stars_text" }, sells, &[]),
                };
                (Some(gift.sticker.clone()), head, about)
            }
            (Thing::Premium(option), _) => (
                option.sticker.clone(),
                tn("lng_action_gift_premium_months", option.month_count.into(), &[]),
                t("lng_action_gift_premium_about").to_string(),
            ),
            _ => (None, String::new(), String::new()),
        };
        let about = if typed.is_empty() { about } else { typed };
        // The card as it will stand in the chat
        let card = div()
            .w(px(224.))
            .pb(px(14.))
            .rounded(px(20.))
            .bg(crate::kit::backdrop::service_bg())
            .text_color(c("msgServiceFg"))
            .flex()
            .flex_col()
            .items_center()
            .child(div().mt(px(14.)).children(sticker.as_ref().map(|sticker| self.gift_picture(sticker, 90.))))
            .child(div().mt(px(10.)).px(px(11.)).text_center().font_weight(FontWeight::SEMIBOLD).text_size(px(15.)).child(emoji::text(&head)))
            .when(!about.is_empty(), |el| {
                el.child(div().w_full().mt(px(6.)).px(px(11.)).text_center().line_height(px(19.)).child(emoji::rich(&about)))
            });
        let chat = div().mt(px(8.)).mx(px(22.)).py(px(16.)).rounded(px(10.)).bg(c("windowBgOver")).flex().justify_center().child(card);
        let note = |words: String| div().px(px(24.)).pt(px(6.)).text_size(px(12.)).text_color(c("windowSubTextFg")).child(emoji::rich(&words));
        let tick = |id, words: String, on: bool, turn: fn(&mut Letter)| {
            div().px(px(24.)).child(checkbox(id, words, on, pixels()).on_click(cx.listener(move |this, _, _, cx| {
                if this.star_bill(serial).is_some_and(|bill| bill.busy.is_none())
                    && let Some(Page::Write(letter)) = this.gift_page(serial)
                {
                    turn(letter);
                }
                cx.notify();
            })))
        };
        let mut body = div();
        if words {
            body = body.child(div().px(px(24.)).pt(px(12.)).child(letter.field.clone()));
        }
        if let Some(gift) = gift {
            if gift.upgrade_star_count > 0 && !own && matches!(letter.thing, Thing::Gift(_)) {
                let cost = format!("{} {STAR}", grouped(gift.upgrade_star_count as u128));
                let about = match to < 0 {
                    true => tf("lng_gift_send_unique_about_channel", &[("name", &name), ("link", "")]),
                    false => tf("lng_gift_send_unique_about", &[("user", &name), ("link", "")]),
                };
                body = body
                    .child(tick("gift-rises", tf("lng_gift_send_unique", &[("price", &cost)]), letter.rises, |letter| letter.rises = !letter.rises))
                    .child(note(about.trim_end().into()));
            }
            let about = match () {
                _ if own => t("lng_gift_send_anonymous_self").to_string(),
                _ if to < 0 => t("lng_gift_send_anonymous_about_channel").into(),
                _ if !words => tf("lng_gift_send_anonymous_about_paid", &[("user", &name), ("recipient", &name)]),
                _ => tf("lng_gift_send_anonymous_about", &[("user", &name), ("recipient", &name)]),
            };
            body = body
                .child(tick("gift-hidden", t("lng_gift_send_anonymous").into(), letter.hidden, |letter| letter.hidden = !letter.hidden))
                .child(note(about));
        } else {
            body = body.child(note(tf("lng_gift_send_premium_about", &[("user", &name)])));
        }
        self.star_plain(bill, t("lng_gift_send_title"), cx).child(chat).child(body).child(self.star_button(bill, letter.button(own), cx))
    }
}

impl Letter {
    fn button(&self, own: bool) -> String {
        let cost = match &self.thing {
            Thing::Gift(_) => self.cost().text().unwrap_or_default(),
            Thing::Premium(option) => price(option.amount, &option.currency),
            Thing::Bid(_) => return t("lng_auction_join_bid").into(),
        };
        tf(if own { "lng_gift_send_button_self" } else { "lng_gift_send_button" }, &[("cost", &cost)])
    }
}

/// The price and the ribbon of a gift of the shop
fn shop_tile(one: &types::AvailableGift) -> Tile {
    let gift = &one.gift;
    let gone = sold_out(gift);
    let words = match gone && one.resale_count > 0 {
        true => format!("{}+ {STAR}", grouped(one.min_resale_star_count.max(0) as u128)),
        false => format!("{} {STAR}", grouped(gift.star_count.max(0) as u128)),
    };
    let left = gift.user_limits.as_ref().map(|limits| match limits.remaining_count {
        0 => t("lng_gift_stars_your_finished").to_string(),
        left => tn("lng_gift_stars_your_left", left.into(), &[]),
    });
    let ribbon = match () {
        _ if gone && one.resale_count > 0 => Some((t("lng_gift_stars_resale").to_string(), "boxTextFgGood")),
        _ if gone => Some((t("lng_gift_stars_sold_out").into(), "attentionButtonFg")),
        _ if gift.auction_info.is_some() => Some((t("lng_gift_stars_auction").into(), "creditsFg")),
        _ if gift.is_premium => Some((left.unwrap_or_else(|| t("lng_gift_stars_premium").into()), "creditsFg")),
        _ if gift.overall_limits.is_some() => Some((left.unwrap_or_else(|| t("lng_gift_stars_limited").into()), "windowActiveTextFg")),
        _ => None,
    };
    Tile { words, ribbon, ..Tile::default() }
}

#[cfg(test)]
mod tests {
    use super::{super::demo, *};

    fn sold(id: i64, left: Option<(i32, i32)>, resold: i32) -> types::AvailableGift {
        let gift = demo::gift(id, 2, 100, left);
        types::AvailableGift { gift, resale_count: resold, min_resale_star_count: 700, title: String::new() }
    }

    #[test]
    fn the_button_is_there_for_who_has_asked() {
        assert!(!has_button(None, None, false));
        assert!(!has_button(Some((false, true)), Some((false, true)), false));
        assert!(has_button(Some((true, true)), None, false));
        assert!(has_button(Some((false, true)), Some((true, false)), false));
        assert!(has_button(None, None, true));
        assert!(!has_button(Some((true, false)), Some((true, true)), true));
    }

    #[test]
    fn nobody_is_offered_what_they_do_not_take() {
        let all = [sold(1, None, 0), sold(2, Some((5, 10)), 0), sold(3, Some((0, 10)), 4), sold(4, Some((0, 10)), 0)];
        let ids = |tab, accepts: &types::AcceptedGiftTypes, to| -> Vec<i64> {
            offered(&all, tab, accepts, to).iter().map(|one| one.gift.id).collect()
        };
        assert_eq!(ids(Tab::All, &EVERYTHING, 7), [1, 2, 3, 4]);
        // Those from the market, and those that can be upgraded.
        assert_eq!(ids(Tab::Collectibles, &EVERYTHING, 7), [2, 3, 4]);
        // No limited gift goes to a channel, unless it is a collectible one.
        assert_eq!(ids(Tab::All, &EVERYTHING, -7), [1, 3]);
        let plain = types::AcceptedGiftTypes { limited_gifts: false, upgraded_gifts: false, ..EVERYTHING };
        assert_eq!(ids(Tab::All, &plain, 7), [1]);
    }

    #[test]
    fn what_is_told_has_the_sum_that_is_paid() {
        let old = types::Gift { star_count: 1_500, upgrade_star_count: 200, ..demo::gift(1, 2, 1, None) };
        let now = types::Gift { star_count: 2_000, ..old.clone() };
        assert_eq!((cost(&old, false), cost(&old, true), cost(&now, true)), (Sum::Stars(1_500), Sum::Stars(1_700), Sum::Stars(2_200)));
        let told = sent(cost(&now, true), Some("Аня"));
        assert!(told.contains(&tn("lng_gift_sent_about", 2_200, &[("user", "Аня")])) && told != sent(cost(&old, true), Some("Аня")));
        assert_eq!(sent(cost(&now, true), None), t("lng_gift_sent_title"));
    }

    #[test]
    fn a_tile_says_what_is_wrong_with_a_gift() {
        let told = |one: &types::AvailableGift| {
            let tile = shop_tile(one);
            (tile.words, tile.ribbon.map(|(words, _)| words))
        };
        assert_eq!(told(&sold(1, None, 0)), ("100 ⭐".into(), None));
        assert_eq!(told(&sold(2, Some((5, 10)), 0)), ("100 ⭐".into(), Some("редкий".into())));
        assert_eq!(told(&sold(3, Some((0, 10)), 4)), ("700+ ⭐".into(), Some("маркет".into())));
        assert_eq!(told(&sold(4, Some((0, 10)), 0)), ("100 ⭐".into(), Some("распродан".into())));
    }
}
