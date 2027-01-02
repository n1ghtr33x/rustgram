//! A new giveaway: what is given to how many, who may take part and until
//! when. It is paid in the box of any other invoice, or was paid before and
//! only begins here. info/channel_statistics/boosts/create_giveaway_box.cpp

use super::{Sheet, boosters::badge, draw, giveaway::flag, lasting};
use crate::{
    bots::{
        pay::{Checkout, price},
        webapp::theme,
    },
    kit::{
        boxes::{Dialog, heading},
        emoji,
        field::{field, search},
        icons::icon,
        input::TextInput,
        lang::{t, tf, tn},
        scroll,
        theme::{self, c},
        toggles::{check, radio},
    },
    messages::reactions::pixels,
    settings::{
        account::explain,
        window::{gap, head, head_named, note, note_link, plain_row, row, slider_of, toggle},
    },
    stars::{
        STAR,
        sheet::{Bill, Page, Verdict, WIDE, big_button, cross, cross_sign, verdict},
    },
    telegram::model::{self, ChatKind},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, Div, Entity, Focusable, FontWeight, Stateful, Window, div, prelude::*, px};
use std::time::Instant;
use tdlib_rs::{
    enums::{self, GiveawayPrize, InputInvoice, TelegramPaymentPurpose},
    functions, types,
};

const DAY: i64 = 86_400;

/// How the bill of a giveaway has ended
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ended {
    Paid,
    /// The bank asks for something first.
    Pending,
    /// Nobody knows.
    Lost,
    Refused,
}

impl Ended {
    /// Whether the box goes that has asked for the bill. It is known by its
    /// number: by now there may be another one for the same chat.
    fn closes(self, draft: u64, bill: &Bill) -> bool {
        bill.serial == draft && matches!(self, Self::Paid | Self::Pending)
    }
}
/// kAdditionalPrizeLengthMax, and what Telegram takes
const PRIZE: usize = 128;

/// All that is chosen, apart from the words
#[derive(Clone, Debug, Default)]
struct Choice {
    plans: Vec<types::PremiumGiveawayPaymentOption>,
    packs: Vec<types::StarGiveawayPaymentOption>,
    /// Stars are given and not Premium
    stars: bool,
    pack: usize,
    winners: i32,
    months: i32,
    /// Where else one has to be a member
    chats: Vec<i64>,
    /// Only those who join from now on
    fresh: bool,
    lands: Vec<String>,
    /// Prizes of one's own are added
    extra: bool,
    until: i64,
    /// Everybody sees who has won
    shown: bool,
}

/// What the box shows: the page itself, or a list to choose from
#[derive(Clone, Copy, Debug, PartialEq)]
enum Place {
    Main,
    Chats,
    Lands,
}

#[derive(Clone)]
pub struct Making {
    pub chat: i64,
    prepaid: Option<types::PrepaidGiveaway>,
    ready: bool,
    choice: Choice,
    place: Place,
    prize: Entity<TextInput>,
    find: Entity<TextInput>,
    /// It is asked whether what was paid before should begin, with this prize
    sure: Option<String>,
    /// All packs of stars are shown
    more: bool,
}

impl Choice {
    fn pack(&self) -> Option<&types::StarGiveawayPaymentOption> {
        self.packs.get(self.pack)
    }

    /// How many winners there can be
    fn counts(&self) -> Vec<i32> {
        let mut counts: Vec<i32> = match self.stars {
            true => self.pack().into_iter().flat_map(|pack| &pack.winner_options).map(|one| one.winner_count).collect(),
            false => self.plans.iter().map(|plan| plan.winner_count).collect(),
        };
        counts.sort_unstable();
        counts.dedup();
        counts
    }

    /// The plans for as many winners
    fn plans(&self) -> impl Iterator<Item = &types::PremiumGiveawayPaymentOption> {
        self.plans.iter().filter(|plan| plan.winner_count == self.winners)
    }

    fn plan(&self) -> Option<&types::PremiumGiveawayPaymentOption> {
        self.plans().find(|plan| plan.month_count == self.months)
    }

    /// After a choice the others keep to what Telegram offers with it.
    fn settle(&mut self) {
        let counts = self.counts();
        if !counts.contains(&self.winners) {
            let usual = self.pack().filter(|_| self.stars).and_then(|pack| pack.winner_options.iter().find(|one| one.is_default));
            self.winners = usual.map(|one| one.winner_count).or(counts.first().copied()).unwrap_or(0);
        }
        if self.plan().is_none() {
            let first = self.plans().map(|plan| plan.month_count).next();
            self.months = first.unwrap_or(0);
        }
    }

    /// How many boosts it brings, if a year of Premium… brings so many each
    fn boosts(&self, each: i64) -> i64 {
        match self.stars {
            true => self.pack().map_or(0, |pack| pack.yearly_boost_count.into()),
            false => i64::from(self.winners) * each,
        }
    }

    fn parameters(&self, chat: i64, prize: &str) -> types::GiveawayParameters {
        types::GiveawayParameters {
            boosted_chat_id: chat,
            additional_chat_ids: self.chats.clone(),
            winners_selection_date: self.until as i32,
            only_new_members: self.fresh,
            has_public_winners: self.shown,
            country_codes: self.lands.clone(),
            prize_description: if self.extra { prize.trim().into() } else { String::new() },
        }
    }

    /// What is asked to be paid for: the sum is the one in the box.
    fn purpose(&self, chat: i64, prize: &str) -> Option<TelegramPaymentPurpose> {
        let parameters = self.parameters(chat, prize);
        Some(match self.stars {
            true => {
                let pack = self.pack()?;
                // As many winners as Telegram allows for it, and no other number
                pack.winner_options.iter().find(|one| one.winner_count == self.winners)?;
                TelegramPaymentPurpose::StarGiveaway(types::TelegramPaymentPurposeStarGiveaway {
                    parameters,
                    currency: pack.currency.clone(),
                    amount: pack.amount,
                    winner_count: self.winners,
                    star_count: pack.star_count,
                })
            }
            false => {
                let plan = self.plan()?;
                TelegramPaymentPurpose::PremiumGiveaway(types::TelegramPaymentPurposePremiumGiveaway {
                    parameters,
                    currency: plan.currency.clone(),
                    amount: plan.amount,
                    winner_count: plan.winner_count,
                    month_count: plan.month_count,
                })
            }
        })
    }

    /// Takes one into a list or out of it, if there is room for it.
    fn turn<T: PartialEq>(list: &mut Vec<T>, one: T, most: i64) -> bool {
        match list.iter().position(|other| *other == one) {
            Some(at) => drop(list.remove(at)),
            None if list.len() as i64 >= most => return false,
            None => list.push(one),
        }
        true
    }
}

/// ThreeDaysAfterToday, at a whole number of five minutes
fn usual_end(now: i64) -> i64 {
    (now + 3 * DAY) / 300 * 300 + 300
}

/// The sum for each winner, if it is a whole one
fn each(plan: &types::PremiumGiveawayPaymentOption) -> Option<String> {
    let winners = i64::from(plan.winner_count);
    (winners > 1 && plan.amount % winners == 0)
        .then(|| format!("{winners} \u{d7} {}", price(plan.amount / winners, &plan.currency)))
}

impl Rustgram {
    fn raffle_new(&mut self, serial: u64) -> Option<&mut Making> {
        match &mut self.star_bill(serial)?.page {
            Page::Premium(sheet) => match &mut **sheet {
                Sheet::Create(making) => Some(making),
                _ => None,
            },
            _ => None,
        }
    }

    fn raffle_new_most(&self, name: &str, usual: i64) -> i64 {
        self.premium.most.get(name).copied().unwrap_or(usual)
    }

    /// Opens the box for a chat, or for a giveaway there that is paid already.
    pub fn giveaway_make(
        &mut self,
        chat: i64,
        prepaid: Option<types::PrepaidGiveaway>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let prize = self.box_field(t("lng_giveaway_additional_prizes_ph"), "", window, cx);
        let find = self.box_field(t("lng_participant_filter"), "", window, cx);
        for field in [&prize, &find] {
            cx.observe(field, |_, _, cx| cx.notify()).detach();
        }
        let mut choice = Choice { until: usual_end(model::now()), ..Choice::default() };
        if let Some(prepaid) = &prepaid {
            choice.winners = prepaid.winner_count;
            match &prepaid.prize {
                GiveawayPrize::Premium(prize) => choice.months = prize.month_count,
                GiveawayPrize::Stars(_) => choice.stars = true,
            }
        }
        let client = self.client();
        if client.is_none() && prepaid.is_none() {
            (choice.plans, choice.packs) = made_up();
            choice.settle();
        }
        let ready = client.is_none() || prepaid.is_some();
        let asks = !ready;
        let making = Making { chat, prepaid, ready, choice, place: Place::Main, prize, find, sure: None, more: false };
        let serial = self.star_open(Page::Premium(Box::new(Sheet::Create(making))), window, cx);
        self.star_learn_countries(cx);
        let (Some(client), true) = (client, asks) else { return };
        cx.spawn(async move |this, cx| {
            let plans = functions::get_premium_giveaway_payment_options(chat, client).await;
            let packs = functions::get_star_giveaway_payment_options(client).await;
            let _ = this.update(cx, |this, cx| {
                let plans = match plans {
                    Ok(enums::PremiumGiveawayPaymentOptions::PremiumGiveawayPaymentOptions(found)) => found.options,
                    Err(error) => return this.star_tell(serial, explain(&error.message), cx),
                };
                let packs = packs.map_or(Vec::new(), |enums::StarGiveawayPaymentOptions::StarGiveawayPaymentOptions(found)| {
                    found.options
                });
                if let Some(making) = this.raffle_new(serial) {
                    making.choice.pack = packs.iter().position(|pack| pack.is_default).unwrap_or(0);
                    (making.choice.plans, making.choice.packs, making.ready) = (plans, packs, true);
                    making.choice.stars = making.choice.plans.is_empty() && !making.choice.packs.is_empty();
                    making.choice.settle();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Changes what is chosen, but not while Telegram is asked about it.
    fn raffle_new_change(&mut self, serial: u64, cx: &mut Context<Self>, change: impl FnOnce(&mut Making)) {
        if self.star_bill(serial).is_some_and(|bill| bill.busy.is_some()) {
            return;
        }
        if let Some(making) = self.raffle_new(serial) {
            change(making);
            making.sure = None;
            making.choice.settle_unless(making.prepaid.is_some());
        }
        cx.notify();
    }

    /// The main button: it opens the bill with the sum, which another press
    /// pays there. What is paid already begins after a question.
    pub fn premium_make(&mut self, serial: u64, making: Making, window: &mut Window, cx: &mut Context<Self>) {
        if making.place != Place::Main {
            return self.raffle_new_change(serial, cx, |making| making.place = Place::Main);
        }
        let prize = making.prize.read(cx).text().to_string();
        let most = self.raffle_new_most("giveaway_duration_max", 7 * DAY);
        let ahead = making.choice.until - model::now();
        // The box may have been open for days, and Telegram takes no other time.
        if !(60..=most).contains(&ahead) {
            return self.star_tell(serial, t("lng_giveaway_date_select").into(), cx);
        }
        if making.choice.extra && prize.trim().chars().count() > PRIZE {
            return self.star_tell(serial, format!("{} ({PRIZE})", t("lng_giveaway_additional_prizes_ph")), cx);
        }
        let (chat, choice) = (making.chat, making.choice);
        let Some(prepaid) = making.prepaid else {
            let Some(purpose) = choice.purpose(chat, &prize).filter(|_| making.ready) else { return };
            let invoice = InputInvoice::Telegram(types::InputInvoiceTelegram { purpose });
            return self.raffle_new_bill(serial, invoice, window, cx);
        };
        // Other words than those that were asked about are asked about anew.
        if making.sure.as_ref() != Some(&prize) {
            if let Some(bill) = self.star_bill(serial) {
                // The question came under the mouse: it is read before it is answered.
                bill.since = Instant::now();
            }
            if let Some(making) = self.raffle_new(serial) {
                making.sure = Some(prize);
            }
            return cx.notify();
        }
        let Some(client) = self.client() else { return self.giveaway_ended(serial, chat, Ended::Paid, window, cx) };
        let stars = if let GiveawayPrize::Stars(prize) = &prepaid.prize { prize.star_count } else { 0 };
        let parameters = choice.parameters(chat, &prize);
        // PLACE OF PAYMENT: a giveaway that is paid already begins, and cannot be taken back.
        let request = functions::launch_prepaid_giveaway(prepaid.id, parameters, prepaid.winner_count, stars, client);
        self.star_wait(serial, request, window, cx, move |this, answer, window, cx| match answer {
            Ok(_) => this.giveaway_ended(serial, chat, Ended::Paid, window, cx),
            Err(error) if verdict(&error, true) == Verdict::Unknown => {
                this.giveaway_ended(serial, chat, Ended::Lost, window, cx)
            }
            Err(error) => {
                if let Some(making) = this.raffle_new(serial) {
                    making.sure = None;
                }
                this.premium_failed(serial, &error, cx);
            }
        });
    }

    /// Asks for the form of the payment. Nothing is paid by this, and nothing
    /// in the box changes until the bill lies over it.
    pub fn raffle_new_bill(&mut self, serial: u64, invoice: InputInvoice, window: &mut Window, cx: &mut Context<Self>) {
        let of_this = move |page| match page {
            Page::Invoice(check) => Page::Invoice(Box::new(check.asked_by(serial))),
            page => page,
        };
        let Some(client) = self.client() else {
            let page = crate::stars::demo::bill(self, invoice, cx);
            self.star_open(of_this(page), window, cx);
            return;
        };
        if let Some(bill) = self.star_bill(serial) {
            bill.busy = Some(Instant::now());
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let form = functions::get_payment_form(invoice.clone(), Some(theme()), client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(bill) = this.star_bill(serial) else { return };
                bill.busy = None;
                let page = match form {
                    Ok(enums::PaymentForm::PaymentForm(form)) => this.bill_page(form, invoice, None, cx),
                    Err(error) => Err(explain(&error.message)),
                };
                match page {
                    Ok(page) => _ = this.star_open(of_this(page), window, cx),
                    Err(text) => this.star_tell(serial, text, cx),
                }
            });
        })
        .detach();
    }

    /// The bill is being paid. The box that has asked for it waits too: the
    /// bill can be closed before the answer comes.
    pub fn giveaway_sent(&mut self, check: &Checkout, cx: &mut Context<Self>) {
        if let Some(bill) = check.giveaway().and_then(|(draft, _)| self.star_bill(draft)) {
            (bill.busy, bill.told) = (Some(Instant::now()), Some(t("own_star_no_answer").into()));
            cx.notify();
        }
    }

    /// A bill was answered. If it was for a giveaway, its box hears of that.
    pub fn giveaway_answered(&mut self, check: &Checkout, end: Ended, window: &mut Window, cx: &mut Context<Self>) {
        if let Some((draft, chat)) = check.giveaway() {
            self.giveaway_ended(draft, chat, end, window, cx);
        }
    }

    fn giveaway_ended(&mut self, draft: u64, chat: i64, end: Ended, window: &mut Window, cx: &mut Context<Self>) {
        self.close_box(|dialog| matches!(dialog, Dialog::Pay(bill) if end.closes(draft, bill)), window, cx);
        match end {
            Ended::Paid => {
                let body = if self.is_channel(chat) { "lng_giveaway_created_body" } else { "lng_giveaway_created_body_group" };
                let body = tf(body, &[("link", t("lng_giveaway_created_link"))]);
                self.notify_user(format!("{}\n{body}", t("lng_giveaway_created_title")), cx);
                self.boosters_again(chat, cx);
            }
            // The boosts are read anew when the page of the bank is closed.
            Ended::Pending => {}
            Ended::Lost => {
                self.boosters_again(chat, cx);
                match self.star_bill(draft) {
                    Some(_) => self.raffle_new_reread(draft, chat, window, cx),
                    None => self.notify_user(t("own_premium_unknown").into(), cx),
                }
            }
            Ended::Refused => {
                if let Some(bill) = self.star_bill(draft) {
                    bill.told = None;
                    bill.found(true);
                }
            }
        }
        cx.notify();
    }

    /// The answer to a payment was lost. Until Telegram has told how things
    /// stand, nothing is paid from the box. What was paid before is in the
    /// list for as long as it has not begun.
    pub fn raffle_new_reread(&mut self, serial: u64, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        if let Some(bill) = self.star_bill(serial) {
            bill.lose(t("own_premium_unknown").into());
        }
        if let Some(making) = self.raffle_new(serial) {
            making.sure = None;
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let status = functions::get_chat_boost_status(chat, client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let id = this.raffle_new(serial).and_then(|making| making.prepaid.as_ref()).map(|prepaid| prepaid.id);
                let known = status.map(|enums::ChatBoostStatus::ChatBoostStatus(status)| {
                    id.is_some_and(|id| status.prepaid_giveaways.iter().all(|one| one.id != id))
                });
                if known == Ok(true) {
                    return this.giveaway_ended(serial, chat, Ended::Paid, window, cx);
                }
                if let Some(bill) = this.star_bill(serial) {
                    bill.found(known.is_ok());
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn raffle_new_box(&self, bill: &Bill, making: &Making, cx: &mut Context<Self>) -> Div {
        match making.place {
            Place::Main => self.raffle_new_main(bill, making, cx),
            Place::Chats => self.raffle_new_chats(bill, making, cx),
            Place::Lands => self.raffle_new_lands(bill, making, cx),
        }
    }

    fn raffle_new_main(&self, bill: &Bill, making: &Making, cx: &mut Context<Self>) -> Div {
        let (serial, choice, group) = (bill.serial, &making.choice, !self.is_channel(making.chat));
        let about = match (choice.stars, group) {
            (false, false) => "lng_giveaway_new_about",
            (false, true) => "lng_giveaway_new_about_group",
            (true, false) => "lng_giveaway_credits_new_about",
            (true, true) => "lng_giveaway_credits_new_about_group",
        };
        // startGiveawayCover: 195 high
        let cover = div()
            .h(px(195.))
            .pt(px(20.))
            .px(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .bg(c("boxDividerBg"))
            .text_color(c("windowBoldFg"))
            .child(draw::star(false))
            .child(div().mt(px(13.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t("lng_giveaway_new_title")))
            .child(div().mt(px(10.)).text_center().text_size(px(12.)).line_height(px(17.)).child(emoji::rich(t(about))));
        if !making.ready {
            let words = bill.told.clone().unwrap_or_else(|| t("lng_contacts_loading").into());
            let words = div().py(px(28.)).px(px(22.)).text_center().text_color(c("windowSubTextFg")).child(words);
            return div().relative().flex().flex_col().child(cover).child(words).child(cross(serial, cx));
        }
        let mut body: Vec<AnyElement> = Vec::new();
        let boosts = match &making.prepaid {
            Some(prepaid) => prepaid.boost_count.into(),
            None => choice.boosts(self.raffle_new_most("giveaway_boost_count_per_premium", 4)),
        };
        let boosted = || div().flex_none().text_color(c("windowActiveTextFg")).child(tn("lng_giveaway_quantity", boosts, &[]));
        // A head with the number of boosts on its right side
        let counted = |words: &'static str| head(t(words)).flex().justify_between().child(boosted());
        match &making.prepaid {
            Some(prepaid) => body.push(prepaid_row(prepaid, 0).into_any_element()),
            None => body.extend(self.raffle_new_kinds(serial, choice, cx)),
        }
        body.push(gap().into_any_element());
        if choice.stars && making.prepaid.is_none() {
            body.push(counted("lng_giveaway_credits_options_title").into_any_element());
            body.extend(self.raffle_new_packs(serial, making, cx));
        }
        let counts = choice.counts();
        if making.prepaid.is_none() && counts.len() > 1 {
            let (title, about) = match choice.stars {
                true => (head(t("lng_giveaway_credits_quantity_title")), "lng_giveaway_credits_quantity_about"),
                false => (counted("lng_giveaway_quantity_title"), "lng_giveaway_quantity_about"),
            };
            let last = counts.len() - 1;
            let at = counts.iter().position(|count| *count == choice.winners).unwrap_or(0);
            let line = slider_of(
                "giveaway-winners",
                at as f32 / last as f32,
                last,
                cx.listener(move |this, (part, _): &(f32, bool), _, cx| {
                    let winners = counts[(part * last as f32).round() as usize];
                    this.raffle_new_change(serial, cx, |making| making.choice.winners = winners)
                }),
            );
            let count = div().w(px(40.)).flex_none().text_center().font_weight(FontWeight::SEMIBOLD);
            let count = count.text_color(c("windowActiveTextFg")).child(choice.winners.to_string());
            body.extend([
                title.into_any_element(),
                div().px(px(22.)).pt(px(6.)).pb(px(8.)).flex().items_center().gap(px(8.)).child(line).child(count).into_any_element(),
                note(t(about)).into_any_element(),
                gap().into_any_element(),
            ]);
        }
        body.extend(self.raffle_new_members(serial, making, group, boosts, cx));
        if !choice.stars && making.prepaid.is_none() {
            body.extend(self.raffle_new_months(serial, choice, cx));
        }
        body.extend(self.raffle_new_rest(serial, making, group, cx));
        let list = div().id("giveaway-new").max_h(px(crate::ui::list_room(310., 400.))).overflow_y_scroll().children(body);
        let asked = making.sure.as_deref() == Some(making.prize.read(cx).text());
        let words = if asked { t("lng_giveaway_start_sure") } else { "" };
        let button = big_button("star-ok", t("lng_giveaway_start"), bill.busy.is_some())
            .gap(px(8.))
            .when(bill.busy.is_none() && boosts > 0, |el| el.child(badge(boosts as i32)))
            .on_click(cx.listener(move |this, _, window, cx| this.star_press(serial, window, cx)));
        let foot = div().px(px(22.)).pt(px(11.)).pb(px(22.)).children(self.star_told(bill));
        div()
            .relative()
            .flex()
            .flex_col()
            .child(cover)
            .child(scroll::scrolled("giveaway-new-scroll", list, |bar| bar.solid()))
            .child(foot.when(!words.is_empty(), |el| el.child(div().pb(px(10.)).text_center().child(words))).child(button))
            .child(cross(serial, cx))
    }

    /// Premium or stars
    fn raffle_new_kinds(&self, serial: u64, choice: &Choice, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let kinds = [
            (false, "lng_premium_summary_title", !choice.plans.is_empty()),
            (true, "lng_credits_summary_title", !choice.packs.is_empty()),
        ];
        let rows = kinds.into_iter().filter(|(.., offered)| *offered).map(|(stars, title, _)| {
            let (id, about) = (format!("giveaway-kind-{stars}"), t("lng_giveaway_create_subtitle").into());
            let row = tall_row(id, prize_face(stars), t(title).into(), about, Some(choice.stars == stars));
            row.on_click(cx.listener(move |this, _, _, cx| {
                this.raffle_new_change(serial, cx, |making| making.choice.stars = stars)
            }))
            .into_any_element()
        });
        rows.collect()
    }

    fn raffle_new_packs(&self, serial: u64, making: &Making, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let choice = &making.choice;
        let shown = |(at, pack): &(usize, &types::StarGiveawayPaymentOption)| {
            making.more || !pack.is_additional || pack.is_default || *at == choice.pack
        };
        let mut rows: Vec<AnyElement> = Vec::new();
        for (at, pack) in choice.packs.iter().enumerate().filter(shown) {
            let won = pack.winner_options.iter().find(|one| one.winner_count == choice.winners).map(|one| one.won_star_count);
            let about = won.map(|won| tn("lng_giveaway_credits_option_status", won, &[])).unwrap_or_default();
            let name = format!("{STAR} {}", tn("lng_credits_summary_options_credits", pack.star_count, &[]));
            let row = plain_row(format!("giveaway-pack-{at}"))
                .h(px(52.))
                .py_0()
                .justify_start()
                .gap(px(15.))
                .child(radio(("giveaway-pack", at), at == choice.pack))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&name)))
                        .when(!about.is_empty(), |el| el.child(div().text_color(c("windowSubTextFg")).child(about))),
                )
                .child(div().flex_none().text_color(c("windowSubTextFg")).child(price(pack.amount, &pack.currency)));
            rows.push(
                row.on_click(cx.listener(move |this, _, _, cx| this.raffle_new_change(serial, cx, |making| making.choice.pack = at)))
                    .into_any_element(),
            );
        }
        if !making.more && choice.packs.iter().any(|pack| pack.is_additional) {
            let more = plain_row("giveaway-packs").text_color(c("lightButtonFg")).child(t("lng_stories_show_more"));
            let press = cx.listener(move |this, _, _, cx| this.raffle_new_change(serial, cx, |making| making.more = true));
            rows.push(more.on_click(press).into_any_element());
        }
        rows.extend([note(t("lng_giveaway_credits_options_about")).into_any_element(), gap().into_any_element()]);
        rows
    }

    /// Where one has to be a member, and who of them takes part
    fn raffle_new_members(
        &self,
        serial: u64,
        making: &Making,
        group: bool,
        boosts: i64,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let choice = &making.choice;
        let key = if group { "lng_giveaway_channels_this_group" } else { "lng_giveaway_channels_this" };
        let member = |id: i64, about: String| {
            let row = div().h(px(52.)).pl(px(18.)).pr(px(22.)).flex().items_center().gap(px(10.)).child(self.speaker_face(id, 42.));
            let name = div().font_weight(FontWeight::SEMIBOLD).truncate().child(emoji::text(&self.name_seen(id)));
            row.child(div().flex_1().min_w_0().child(name).when(!about.is_empty(), |el| {
                el.child(div().text_color(c("windowSubTextFg")).truncate().child(about))
            }))
        };
        let mut rows = vec![
            head(t("lng_giveaway_channels_title")).into_any_element(),
            member(making.chat, tn(key, boosts, &[])).into_any_element(),
        ];
        rows.extend(choice.chats.iter().map(|&id| {
            let about = self.chat(id).map(|chat| chat.status.clone()).unwrap_or_default();
            let out = div().id(("giveaway-out", id.unsigned_abs())).p(px(6.)).cursor_pointer();
            let out = out.child(icon("dialogs_cancel_search", c("dialogsMenuIconFg"), pixels())).on_click(cx.listener(
                move |this, _, _, cx| this.raffle_new_change(serial, cx, |making| making.choice.chats.retain(|other| *other != id)),
            ));
            member(id, about).child(out).into_any_element()
        }));
        let add = plain_row("giveaway-chats").text_color(c("lightButtonFg")).pl(px(70.)).child(t("lng_giveaway_channels_add"));
        rows.extend([
            add.on_click(cx.listener(move |this, _, window, cx| this.raffle_new_list(serial, Place::Chats, window, cx))).into_any_element(),
            note(t("lng_giveaway_channels_about")).into_any_element(),
            gap().into_any_element(),
            head(t("lng_giveaway_users_title")).into_any_element(),
        ]);
        let from = match choice.lands.as_slice() {
            [] => t("lng_giveaway_users_from_all_countries").to_string(),
            [one] => tf("lng_giveaway_users_from_one_country", &[("country", &self.land_name(one))]),
            all => tn("lng_giveaway_users_from_countries", all.len() as i64, &[]),
        };
        let kinds = [(false, "lng_giveaway_users_all", "lng_giveaway_users_all_group"), (true, "lng_giveaway_users_new", "lng_giveaway_users_new_group")];
        for (fresh, all, members) in kinds {
            let chosen = choice.fresh == fresh;
            let words = t(if group { members } else { all });
            let row = plain_row(format!("giveaway-users-{fresh}"))
                .h(px(50.))
                .py_0()
                .justify_start()
                .gap(px(19.))
                .child(radio(("giveaway-users", fresh as usize), chosen))
                .child(
                    div()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(words))
                        .child(div().text_color(c("windowActiveTextFg")).truncate().child(from.clone())),
                );
            // The one that is chosen leads to the countries.
            rows.push(
                row.on_click(cx.listener(move |this, _, window, cx| match chosen {
                    true => this.raffle_new_list(serial, Place::Lands, window, cx),
                    false => this.raffle_new_change(serial, cx, |making| making.choice.fresh = fresh),
                }))
                .into_any_element(),
            );
        }
        let about = if group { "lng_giveaway_users_about_group" } else { "lng_giveaway_users_about" };
        rows.extend([note(t(about)).pt(px(8.)).into_any_element(), gap().into_any_element()]);
        rows
    }

    fn raffle_new_months(&self, serial: u64, choice: &Choice, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![head_named(tn("lng_giveaway_duration_title", choice.winners.into(), &[])).into_any_element()];
        rows.extend(choice.plans().map(|plan| {
            let months = plan.month_count;
            plain_row(format!("giveaway-months-{months}"))
                .h(px(50.))
                .py_0()
                .justify_start()
                .gap(px(15.))
                .child(radio(("giveaway-months", months as usize), months == choice.months))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(lasting(months.into(), 0)))
                        .children(each(plan).map(|each| div().text_color(c("windowSubTextFg")).child(each))),
                )
                .child(div().flex_none().text_color(c("windowSubTextFg")).child(price(plan.amount, &plan.currency)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.raffle_new_change(serial, cx, |making| making.choice.months = months)
                }))
                .into_any_element()
        }));
        let link = t("lng_premium_gift_terms_link");
        let terms = note_link("giveaway-terms", tf("lng_premium_gift_terms", &[("link", link)]), link, cx.listener(
            // Over this box, where the choice stays as it is
            |this, _: &gpui::ClickEvent, window, cx| this.premium_over(window, cx),
        ));
        rows.extend([terms.into_any_element(), gap().into_any_element()]);
        rows
    }

    /// Prizes of one's own, the time and whether the winners are shown
    fn raffle_new_rest(&self, serial: u64, making: &Making, group: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let choice = &making.choice;
        let prize = making.prize.read(cx).text().trim().to_string();
        let winners = i64::from(choice.winners);
        let stars = match &making.prepaid {
            Some(types::PrepaidGiveaway { prize: GiveawayPrize::Stars(prize), .. }) => prize.star_count,
            _ => choice.pack().map_or(0, |pack| pack.star_count),
        };
        let about = match (choice.extra, choice.stars, prize.is_empty()) {
            (false, false, _) => t("lng_giveaway_additional_about").to_string(),
            (false, true, _) => t("lng_giveaway_additional_credits_about").to_string(),
            (true, false, true) => {
                tn("lng_giveaway_prizes_just_premium", winners, &[("duration", &lasting(choice.months.into(), 0))])
            }
            (true, false, false) => {
                let values = [("prize", prize.as_str()), ("duration", &lasting(choice.months.into(), 0))];
                tn("lng_giveaway_prizes_additional", winners, &values)
            }
            (true, true, true) => tn("lng_giveaway_prizes_just_credits", stars, &[]),
            (true, true, false) => {
                let amount = tn("lng_giveaway_prizes_additional_credits_amount", stars, &[]);
                tn("lng_giveaway_prizes_additional_credits", winners, &[("prize", &prize), ("amount", &amount)])
            }
        };
        let extra = toggle("giveaway-extra", t("lng_giveaway_additional_prizes"), choice.extra);
        let extra = extra.on_click(cx.listener(move |this, _, window, cx| {
            this.raffle_new_change(serial, cx, |making| making.choice.extra = !making.choice.extra);
            if let Some(field) = this.raffle_new(serial).filter(|making| making.choice.extra).map(|making| making.prize.clone()) {
                window.focus(&field.focus_handle(cx), cx);
            }
        }));
        let typed = choice.extra.then(|| {
            let count = div().flex_none().font_weight(FontWeight::SEMIBOLD).child(choice.winners.to_string());
            div().px(px(22.)).flex().items_center().gap(px(12.)).child(count).child(div().flex_1().min_w_0().child(field(&making.prize)))
        });
        let date = row("giveaway-date", t("lng_giveaway_date"), model::exact(choice.until)).on_click(cx.listener(
            move |this, _, window, cx| {
                let Some(until) = this.raffle_new(serial).map(|making| making.choice.until) else { return };
                let most = this.raffle_new_most("giveaway_duration_max", 7 * DAY);
                let then = move |this: &mut Self, until: i64, _: &mut Window, cx: &mut Context<Self>| {
                    this.raffle_new_change(serial, cx, |making| making.choice.until = until);
                };
                this.ask_when_near(t("lng_giveaway_date_select"), (until, most), then, window, cx)
            },
        ));
        let when = if group { "lng_giveaway_date_about_group" } else { "lng_giveaway_date_about" };
        let shown = toggle("giveaway-shown", t("lng_giveaway_show_winners"), choice.shown).on_click(cx.listener(
            move |this, _, _, cx| this.raffle_new_change(serial, cx, |making| making.choice.shown = !making.choice.shown),
        ));
        vec![
            extra.into_any_element(),
            div().children(typed).into_any_element(),
            note(emoji::rich(&about)).into_any_element(),
            gap().into_any_element(),
            head(t("lng_giveaway_date_title")).into_any_element(),
            date.into_any_element(),
            note(tn(when, winners, &[])).into_any_element(),
            gap().into_any_element(),
            shown.into_any_element(),
            note(t("lng_giveaway_show_winners_about")).into_any_element(),
        ]
    }

    fn land_name(&self, code: &str) -> String {
        let found = self.stars.countries.iter().find(|(iso, _)| iso == code);
        found.map_or(code, |(_, name)| name).into()
    }

    /// Opens one of the two lists, with an empty field over it.
    fn raffle_new_list(&mut self, serial: u64, place: Place, window: &mut Window, cx: &mut Context<Self>) {
        self.raffle_new_change(serial, cx, |making| making.place = place);
        if let Some(find) = self.raffle_new(serial).map(|making| making.find.clone()) {
            find.update(cx, |field, cx| field.set("", cx));
            window.focus(&find.focus_handle(cx), cx);
        }
    }

    fn raffle_new_pick(&self, bill: &Bill, title: &'static str, making: &Making, rows: Vec<AnyElement>, cx: &mut Context<Self>) -> Div {
        let list = div().id("giveaway-pick").h(px(crate::ui::list_room(200., 420.))).overflow_y_scroll().children(rows);
        let serial = bill.serial;
        // The cross leads back: what is chosen already stays.
        let back = cross_sign("boxTitleCloseFg").on_click(cx.listener(move |this, _, _, cx| {
            this.raffle_new_change(serial, cx, |making| making.place = Place::Main)
        }));
        div()
            .relative()
            .flex()
            .flex_col()
            .pb(px(12.))
            .w(px(WIDE))
            .child(heading(title))
            .child(back)
            .child(search(&making.find))
            .child(scroll::scrolled("giveaway-pick-scroll", list, |bar| bar.solid()))
            .child(self.star_button(bill, t("lng_settings_save"), cx))
    }

    /// MyChannelsListController
    fn raffle_new_chats(&self, bill: &Bill, making: &Making, cx: &mut Context<Self>) -> Div {
        let (serial, query) = (bill.serial, making.find.read(cx).text().trim().to_lowercase());
        let most = self.raffle_new_most("giveaway_additional_chat_count_max", 10);
        let fits = |chat: &&model::Chat| {
            let large = self.client().is_none() || chat.id < crate::telegram::td::CHANNELS;
            let runs = chat.power.owner || chat.power.post || chat.kind == ChatKind::Group && self.may_manage(chat.id);
            large && runs && chat.joined && chat.kind != ChatKind::Private && chat.id != making.chat
                && chat.title.to_lowercase().contains(&query)
        };
        let rows = self.chats.iter().filter(fits).map(|chat| {
            let (id, on) = (chat.id, making.choice.chats.contains(&chat.id));
            // A private one cannot be joined without a link.
            let about = match self.client().is_some() && self.public_link(id).is_empty() {
                true => t("lng_giveaway_channels_confirm_title").into(),
                false => chat.status.clone(),
            };
            let face = self.speaker_face(id, 42.);
            let row = tall_row(format!("giveaway-chat-{id}"), face, chat.title.clone(), about, None).child(check(on, pixels()));
            row.on_click(cx.listener(move |this, _, _, cx| {
                let mut room = true;
                this.raffle_new_change(serial, cx, |making| room = Choice::turn(&mut making.choice.chats, id, most));
                if !room {
                    this.notify_user(tn("lng_giveaway_maximum_channels_error", most, &[]), cx);
                }
            }))
            .into_any_element()
        });
        let rows = rows.collect();
        self.raffle_new_pick(bill, t("lng_giveaway_channels_add"), making, rows, cx)
    }

    /// SelectCountriesBox
    fn raffle_new_lands(&self, bill: &Bill, making: &Making, cx: &mut Context<Self>) -> Div {
        let (serial, query) = (bill.serial, making.find.read(cx).text().trim().to_lowercase());
        let most = self.raffle_new_most("giveaway_country_count_max", 10);
        // Numbers of Fragment take part anywhere and have no country.
        let fits = |(code, name): &&(String, String)| code != "FT" && name.to_lowercase().contains(&query);
        let rows = self.stars.countries.iter().filter(fits).map(|(code, name)| {
            let (on, land) = (making.choice.lands.contains(code), code.clone());
            let words = div().flex_1().min_w_0().truncate().child(emoji::text(&format!("{} {name}", flag(code))));
            let row = plain_row(format!("giveaway-land-{code}")).justify_start().gap(px(15.)).child(check(on, pixels())).child(words);
            row.on_click(cx.listener(move |this, _, _, cx| {
                let (mut room, land) = (true, land.clone());
                this.raffle_new_change(serial, cx, |making| room = Choice::turn(&mut making.choice.lands, land, most));
                if !room {
                    this.notify_user(tn("lng_giveaway_maximum_countries_error", most, &[]), cx);
                }
            }))
            .into_any_element()
        });
        let rows = rows.collect();
        self.raffle_new_pick(bill, t("lng_giveaway_users_title"), making, rows, cx)
    }
}

impl Choice {
    /// What is paid already does not change.
    fn settle_unless(&mut self, paid: bool) {
        if !paid {
            self.settle();
        }
    }
}

/// GiveawayTypeRow: a gift on green, and stars on orange
fn prize_face(stars: bool) -> Div {
    let (accent, sign) = if stars { (1, "settings_premium_star") } else { (3, "settings_gift") };
    let round = div().flex_none().size(px(42.)).rounded_full().flex().items_center().justify_center();
    round.bg(theme::accent_name(accent)).child(icon(sign, c("premiumButtonFg"), pixels()))
}

/// giveawayTypeListItem: 52 high, with a face of 42
fn tall_row(id: String, face: Div, name: String, about: String, chosen: Option<bool>) -> Stateful<Div> {
    plain_row(id.clone())
        .h(px(52.))
        .py_0()
        .pl(px(21.))
        .justify_start()
        .gap(px(12.))
        .children(chosen.map(|on| radio(gpui::SharedString::from(format!("{id}-radio")), on)))
        .child(face)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).truncate().child(emoji::text(&name)))
                .child(div().text_color(c("windowSubTextFg")).truncate().child(about)),
        )
}

/// A giveaway that is paid for and has not begun
pub fn prepaid_row(one: &types::PrepaidGiveaway, at: usize) -> Stateful<Div> {
    let winners = i64::from(one.winner_count);
    let (name, about) = match &one.prize {
        GiveawayPrize::Premium(prize) => (
            tn("lng_boosts_prepaid_giveaway_quantity", winners, &[]),
            tn("lng_boosts_prepaid_giveaway_moths", prize.month_count.into(), &[]),
        ),
        GiveawayPrize::Stars(prize) => {
            let amount = tn("lng_prize_credits_amount", prize.star_count, &[]);
            let about = tn("lng_boosts_prepaid_giveaway_credits_status", winners, &[("amount", &amount)]);
            (t("lng_boosts_prepaid_giveaway_single").to_string(), about)
        }
    };
    let face = prize_face(matches!(one.prize, GiveawayPrize::Stars(_)));
    let row = tall_row(format!("prepaid-{at}"), face, name, about, None).pl(px(18.)).pr(px(22.));
    row.when(one.boost_count > 0, |el| el.child(badge(one.boost_count)))
}

/// What the example offers
fn made_up() -> (Vec<types::PremiumGiveawayPaymentOption>, Vec<types::StarGiveawayPaymentOption>) {
    let plans = [1, 3, 5, 10, 25, 50, 100].into_iter().flat_map(|winner_count| {
        [(3, 1_199), (6, 1_599), (12, 2_899)].map(|(month_count, each)| types::PremiumGiveawayPaymentOption {
            currency: "EUR".into(),
            amount: each * i64::from(winner_count),
            winner_count,
            month_count,
            store_product_id: String::new(),
            store_product_quantity: 0,
        })
    });
    let packs = [(750, 1_499, 4), (10_000, 19_999, 50), (50_000, 99_999, 200)].map(|(star_count, amount, yearly_boost_count)| {
        let winners = [1, 3, 5, 10].into_iter().filter(|count| star_count % i64::from(*count) == 0);
        types::StarGiveawayPaymentOption {
            currency: "EUR".into(),
            amount,
            star_count,
            store_product_id: String::new(),
            yearly_boost_count,
            winner_options: winners
                .map(|winner_count| types::StarGiveawayWinnerOption {
                    winner_count,
                    won_star_count: star_count / i64::from(winner_count),
                    is_default: winner_count == 5,
                })
                .collect(),
            is_default: star_count == 10_000,
            is_additional: star_count == 50_000,
        }
    });
    (plans.collect(), packs.into())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choice() -> Choice {
        let (plans, packs) = made_up();
        let mut choice = Choice { plans, packs, until: 1_800_000_000, ..Choice::default() };
        choice.settle();
        choice
    }

    #[test]
    fn what_is_paid_is_what_the_box_shows() {
        let mut choice = choice();
        (choice.winners, choice.months) = (10, 6);
        (choice.chats, choice.lands, choice.fresh) = (vec![-7], vec!["UA".into()], true);
        let Some(TelegramPaymentPurpose::PremiumGiveaway(bill)) = choice.purpose(-5, "кружка") else { panic!() };
        assert_eq!((bill.amount, bill.currency.as_str(), bill.winner_count, bill.month_count), (15_990, "EUR", 10, 6));
        let told = bill.parameters;
        assert_eq!((told.boosted_chat_id, told.additional_chat_ids, told.country_codes), (-5, vec![-7], vec!["UA".to_string()]));
        assert_eq!((told.winners_selection_date, told.only_new_members, told.has_public_winners), (1_800_000_000, true, false));
        // A prize that is typed but turned off goes nowhere.
        assert_eq!(told.prize_description, "");
        choice.extra = true;
        assert_eq!(choice.parameters(-5, " кружка ").prize_description, "кружка");
        // Nothing is asked for a number that Telegram does not offer.
        choice.winners = 7;
        assert!(choice.purpose(-5, "").is_none());
    }

    #[test]
    fn a_pack_of_stars_keeps_to_its_winners() {
        let mut choice = choice();
        (choice.stars, choice.pack, choice.winners) = (true, 1, 25);
        choice.settle();
        assert_eq!((choice.winners, choice.boosts(4)), (5, 50));
        let Some(TelegramPaymentPurpose::StarGiveaway(bill)) = choice.purpose(-5, "") else { panic!() };
        assert_eq!((bill.star_count, bill.amount, bill.winner_count), (10_000, 19_999, 5));
        choice.stars = false;
        choice.settle();
        assert_eq!((choice.winners, choice.boosts(4)), (5, 20));
    }

    #[test]
    fn an_old_bill_closes_only_its_own_box() {
        let bill = |serial| Bill::new(serial, Page::Premium(Box::new(Sheet::Boost(Default::default()))));
        let (old, new) = (bill(7), bill(9));
        for end in [Ended::Paid, Ended::Pending] {
            assert!(end.closes(7, &old) && !end.closes(7, &new));
        }
        // What was refused or lost is told in the box.
        assert!(!Ended::Lost.closes(7, &old) && !Ended::Refused.closes(7, &old));
    }

    #[test]
    fn a_list_has_only_so_much_room() {
        let mut list = vec![1];
        assert!(Choice::turn(&mut list, 2, 2));
        assert!(!Choice::turn(&mut list, 3, 2));
        assert!(Choice::turn(&mut list, 1, 2));
        assert_eq!(list, [2]);
    }

    #[test]
    fn the_sum_of_one_winner_is_whole() {
        let plan = |amount, winner_count| types::PremiumGiveawayPaymentOption {
            currency: "EUR".into(),
            amount,
            winner_count,
            month_count: 3,
            store_product_id: String::new(),
            store_product_quantity: 0,
        };
        assert_eq!(each(&plan(3_597, 3)).unwrap().replace('\u{a0}', " "), "3 × 11,99 €");
        assert_eq!(each(&plan(1_000, 3)), None);
        assert_eq!(each(&plan(1_199, 1)), None);
    }
}
