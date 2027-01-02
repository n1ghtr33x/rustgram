//! Packages of stars: for oneself, because something costs more than there
//! is, or as a gift. A package is an invoice of Telegram in money, so it goes
//! on in `bots/pay.rs`. FillCreditOptions and SmallBalanceBox of
//! settings_credits_graphics.cpp, gift_credits_box.cpp

use super::{
    STAR,
    react::big_star,
    sheet::{Bill, Page, Spend, Then, What, centered, terms, title},
};
use crate::{
    bots::pay::price,
    kit::{
        anim,
        boxes::Dialog,
        emoji,
        field::search,
        input::TextInput,
        lang::{t, tf, tn},
        scroll,
        theme::c,
    },
    settings::window::{head, person_row, plain_row},
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, Entity, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{self, InputInvoice, TelegramPaymentPurpose},
    functions, types,
};

/// What the stars are missing for
#[derive(Clone, Debug, PartialEq)]
pub enum Why {
    /// Nothing: the user just wants more of them.
    Own,
    /// A post of a channel
    Reaction(String),
    Subscribe(String),
    /// Something of a bot
    Bot(String),
    Message(String),
    Messages,
    Media,
    /// A gift, or something that is done with one
    Gift,
    /// A post that is suggested to this channel
    Suggest(String),
}

impl Why {
    fn words(&self) -> String {
        let named = |key: &str, value: &str, name: &str| tf(key, &[(value, name)]);
        match self {
            Self::Reaction(name) => named("lng_credits_small_balance_reaction", "channel", name),
            Self::Subscribe(name) => named("lng_credits_small_balance_subscribe", "channel", name),
            Self::Bot(name) => named("lng_credits_small_balance_about", "bot", name),
            Self::Message(name) => named("lng_credits_small_balance_for_message", "user", name),
            Self::Suggest(name) => named("lng_credits_small_balance_for_suggest", "channel", name),
            Self::Messages => t("lng_credits_small_balance_for_messages").into(),
            Self::Own | Self::Media | Self::Gift => t("lng_credits_small_balance_fallback").into(),
        }
    }
}

pub fn why(spend: &Spend) -> Why {
    let name = spend.to.1.clone();
    match &spend.what {
        What::Form { then: Then::Paid, .. } => Why::Bot(name),
        What::Form { then: Then::Joined, .. } => Why::Subscribe(name),
        What::Form { then: Then::Media, .. } => Why::Media,
        What::Messages(asked) if asked.chats.len() == 1 => Why::Message(name),
        What::Messages(_) => Why::Messages,
    }
}

/// One package: what TDLib calls a `starPaymentOption`
#[derive(Clone, Debug, PartialEq)]
pub struct Pack {
    pub stars: i64,
    pub currency: String,
    pub amount: i64,
    /// Shown only after «More Options»
    pub extra: bool,
}

#[derive(Clone)]
pub struct TopUp {
    /// The price that there are not enough stars for, or zero
    price: i64,
    why: Why,
    /// Who gets them, unless the user does
    friend: Option<(i64, String)>,
    /// Nothing while they are loaded
    packs: Option<Vec<Pack>>,
    all: bool,
    failed: Option<String>,
}

/// Which packages are shown when `need` stars are missing, and whether there
/// are more. Too small ones would not help, unless no package is large enough.
fn offered(packs: &[Pack], need: i64, all: bool) -> (Vec<&Pack>, bool) {
    let largest = packs.iter().map(|pack| pack.stars).max().unwrap_or_default();
    let least = if need > largest { 0 } else { need };
    let fits: Vec<_> = packs.iter().filter(|pack| pack.stars >= least && pack.amount > 0).collect();
    let usual: Vec<_> = fits.iter().filter(|pack| !pack.extra).copied().collect();
    match all || usual.is_empty() || usual.len() == fits.len() {
        true => (fits, false),
        false => (usual, true),
    }
}

impl Rustgram {
    /// Offers packages: after a price that is too high, or just so.
    pub fn star_top_up(&mut self, price: i64, why: Why, window: &mut Window, cx: &mut Context<Self>) {
        let topup = TopUp { price, why, friend: None, packs: None, all: false, failed: None };
        let serial = self.star_open(Page::TopUp(topup), window, cx);
        self.star_reread(cx);
        self.star_load_packs(serial, 0, cx);
    }

    /// `tg://stars_topup`: so many are needed to come back with
    pub fn star_top_up_link(&mut self, count: i64, window: &mut Window, cx: &mut Context<Self>) {
        let count = count.clamp(1, 1_000_000);
        if self.stars.lacks(count) == 0 {
            let link = t("lng_credits_enough_link");
            return self.notify_user(tf("lng_credits_enough", &[("link", link)]), cx);
        }
        // ponytail: `purpose` names words that only the servers' language packs have
        self.star_top_up(count, Why::Own, window, cx);
    }

    /// A channel that is entered for stars. Its form asks with the price.
    pub fn star_join(&mut self, invite_link: String, window: &mut Window, cx: &mut Context<Self>) {
        let purpose = TelegramPaymentPurpose::JoinChat(types::TelegramPaymentPurposeJoinChat { invite_link });
        self.load_bill(InputInvoice::Telegram(types::InputInvoiceTelegram { purpose }), None, window, cx);
    }

    /// Asks whom to give stars: ShowGiftCreditsBox
    pub fn star_choose_friend(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let query = self.box_field(t("lng_participant_filter"), "", window, cx);
        self.star_open(Page::Friends(query), window, cx);
    }

    pub fn star_gift(&mut self, friend: i64, window: &mut Window, cx: &mut Context<Self>) {
        let friend_named = Some((friend, self.chat_name(friend)));
        let topup = TopUp { price: 0, why: Why::Own, friend: friend_named, packs: None, all: false, failed: None };
        let serial = self.star_open(Page::TopUp(topup), window, cx);
        self.star_load_packs(serial, friend, cx);
    }

    fn star_load_packs(&mut self, serial: u64, friend: i64, cx: &mut Context<Self>) {
        let put = move |this: &mut Self, packs: Result<Vec<Pack>, String>, cx: &mut Context<Self>| {
            if let Some(Bill { page: Page::TopUp(topup), .. }) = this.star_bill(serial) {
                match packs {
                    Ok(packs) => topup.packs = Some(packs),
                    Err(message) => topup.failed = Some(message),
                }
                cx.notify();
            }
        };
        let Some(client) = self.client() else { return put(self, Ok(super::demo::packs()), cx) };
        cx.spawn(async move |this, cx| {
            let found = match friend {
                0 => functions::get_star_payment_options(client).await,
                friend => functions::get_star_gift_payment_options(friend, client).await,
            };
            let packs = found.map_err(|error| error.message).map(|found| {
                let enums::StarPaymentOptions::StarPaymentOptions(found) = found;
                let made = found.options.into_iter().map(|option| Pack {
                    stars: option.star_count,
                    currency: option.currency,
                    amount: option.amount,
                    extra: option.is_additional,
                });
                made.collect()
            });
            let _ = this.update(cx, |this, cx| put(this, packs, cx));
        })
        .detach();
    }

    /// Asks Telegram for the invoice of a package. This pays nothing yet: the
    /// form comes with the sum on its button. A box that is closed meanwhile,
    /// maybe to choose another friend, does not get it.
    fn star_buy(&mut self, serial: u64, pack: Pack, friend: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        if self.star_bill(serial).is_none_or(|bill| bill.busy.is_some()) {
            return;
        }
        let Pack { stars, currency, amount, .. } = pack;
        let purpose = match friend {
            None => TelegramPaymentPurpose::Stars(types::TelegramPaymentPurposeStars {
                currency,
                amount,
                star_count: stars,
                chat_id: 0,
            }),
            Some(user_id) => TelegramPaymentPurpose::GiftedStars(types::TelegramPaymentPurposeGiftedStars {
                user_id,
                currency,
                amount,
                star_count: stars,
            }),
        };
        self.raffle_new_bill(serial, InputInvoice::Telegram(types::InputInvoiceTelegram { purpose }), window, cx);
    }

    /// A package was paid for. The box with the packages has done its work,
    /// and what the stars were bought for waits under it for another press.
    /// `from` is that box: another one may have been opened since then.
    pub fn star_packed(&mut self, from: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.star_reread(cx);
        if self.star_bill(from).is_none() {
            return;
        }
        let done = |dialog: &Dialog| matches!(dialog, Dialog::Pay(bill) if match bill.page {
            Page::TopUp(_) => bill.serial == from,
            // Where the friend was chosen
            Page::Friends(_) => bill.serial < from,
            _ => false,
        });
        while self.open_box(|dialog| done(dialog).then_some(dialog)).is_some() {
            self.close_box(done, window, cx);
        }
    }

    pub fn topup_box(&self, bill: &Bill, topup: &TopUp, cx: &mut Context<Self>) -> Div {
        let need = self.stars.own.map_or(topup.price, |own| own.lacks(topup.price));
        let sheet = self.star_sheet(bill, cx);
        let sheet = match &topup.friend {
            Some((id, name)) => {
                let about = tf("lng_credits_box_history_entry_gift_out_about", &[("user", name), ("link", "")]);
                let face = avatar(*id, name, self.star_photo(*id).as_ref(), 92.);
                sheet
                    .child(div().mt(px(26.)).flex().justify_center().child(face))
                    .child(title(t("lng_credits_gift_title")))
                    .child(centered(emoji::rich(about.trim_end())))
            }
            None => {
                let name = match need {
                    0 => t("lng_credits_summary_title").into(),
                    need => tn("lng_credits_small_balance_title", need, &[]),
                };
                sheet
                    .child(div().mt(px(26.)).flex().justify_center().child(big_star(STAR, 80.)))
                    .child(title(&name))
                    .child(centered(emoji::rich(&topup.why.words())))
            }
        };
        let list = div().id("star-packs").max_h(px(crate::ui::list_room(300., 330.))).overflow_y_scroll();
        let list = match (&topup.packs, &topup.failed) {
            (_, Some(failed)) => list.child(centered(failed.clone()).text_color(c("attentionButtonFg")).py(px(20.))),
            (None, _) => {
                let wait = anim::infinite_radial("star-packs-wait", 30., 3., c("windowSubTextFg"));
                list.h(px(120.)).flex().items_center().justify_center().child(wait)
            }
            (Some(packs), _) => {
                let (shown, more) = offered(packs, need, topup.all);
                let friend = topup.friend.as_ref().map(|(id, _)| *id);
                let serial = bill.serial;
                list.children(shown.into_iter().enumerate().map(|(at, pack)| {
                    let label = tn("lng_credits_summary_options_credits", pack.stars, &[]);
                    let pack = pack.clone();
                    plain_row(("star-pack-".to_string() + &at.to_string()).to_string())
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(10.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(emoji::text(STAR))
                                .child(label),
                        )
                        .child(div().text_color(c("windowSubTextFg")).child(price(pack.amount, &pack.currency)))
                        .on_click(cx.listener(move |this, _, window, cx| this.star_buy(serial, pack.clone(), friend, window, cx)))
                }))
                .when(more, |el| {
                    let more = plain_row("star-packs-more").text_color(c("lightButtonFg"));
                    el.child(more.child(t("lng_credits_more_options")).on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Bill { page: Page::TopUp(topup), .. }) = this.star_bill(serial) {
                            topup.all = true;
                        }
                        cx.notify();
                    })))
                })
            }
        };
        sheet
            .child(div().mt(px(8.)).child(head(t("lng_credits_summary_options_subtitle"))))
            .child(scroll::scrolled("star-packs-scroll", list, |bar| bar.solid()))
            .children(self.star_told(bill))
            .child(terms(
                "star-terms",
                "lng_credits_summary_options_about",
                "lng_credits_summary_options_about_link",
                cx,
            ))
    }

    /// Contacts, of which one gets the stars
    pub fn friends_box(&self, bill: &Bill, query: &Entity<TextInput>, cx: &mut Context<Self>) -> Div {
        self.star_people(bill, t("lng_credits_gift_title"), query, None, |this, _, id, window, cx| this.star_gift(id, window, cx), cx)
    }

    /// The same for everything else that is meant for somebody. With `own`
    /// the user is at the top, and that is said of them.
    pub fn star_people(
        &self,
        bill: &Bill,
        name: &'static str,
        query: &Entity<TextInput>,
        own: Option<&str>,
        pick: fn(&mut Self, u64, i64, &mut Window, &mut Context<Self>),
        cx: &mut Context<Self>,
    ) -> Div {
        let serial = bill.serial;
        let typed = query.read(cx).text().trim().to_lowercase();
        let mut found: Vec<_> = self
            .people
            .iter()
            .filter(|(id, person)| person.contact && !person.bot && **id != self.me)
            .filter(|(_, person)| person.name.to_lowercase().contains(&typed))
            .collect();
        found.sort_by_key(|(_, person)| person.name.to_lowercase());
        // ponytail: the first two hundred; the field above narrows them
        let row = |id: i64, person: &crate::people::profile::Person, status: String| {
            let face = avatar(id, &person.name, self.files.get(&person.photo), 42.);
            person_row(format!("star-friend-{id}"), face, &person.name, status)
                .on_click(cx.listener(move |this, _, window, cx| pick(this, serial, id, window, cx)))
        };
        let own = own.filter(|_| typed.is_empty()).zip(self.people.get(&self.me)).map(|(words, me)| row(self.me, me, words.into()));
        let rows: Vec<_> = found.into_iter().take(200).map(|(id, person)| row(*id, person, person.status.clone())).collect();
        let list = div().id("star-friends").h(px(380.)).overflow_y_scroll().children(own).children(rows);
        self.star_plain(bill, name, cx)
            .child(search(query))
            .child(scroll::scrolled("star-friends-scroll", list, |bar| bar.solid()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn packages_that_do_not_help_are_not_offered() {
        let pack = |stars, extra| Pack { stars, currency: "USD".into(), amount: stars * 2, extra };
        let packs = [pack(50, false), pack(75, true), pack(100, false), pack(150, true), pack(500, true)];
        let counts = |need, all| {
            let (shown, more) = offered(&packs, need, all);
            (shown.iter().map(|pack| pack.stars).collect::<Vec<_>>(), more)
        };
        assert_eq!(counts(0, false), (vec![50, 100], true));
        assert_eq!(counts(0, true), (vec![50, 75, 100, 150, 500], false));
        assert_eq!(counts(60, false), (vec![100], true));
        // Only additional ones are large enough.
        assert_eq!(counts(120, false), (vec![150, 500], false));
        // No single one is: several have to be bought.
        assert_eq!(counts(900, false), (vec![50, 100], true));
    }
}
