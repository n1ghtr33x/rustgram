//! What the user, a bot or a channel has got: the sums, the history, and the
//! way out through Fragment. info_channel_earn_list.cpp,
//! info_bot_earn_list.cpp, AddWithdrawalWidget

use super::{
    Amount, GEM, STAR,
    amount::{self, grouped, typed},
    graph::Graph,
    ledger::{Book, Way},
    sender,
    sheet::{Bill, Page, centered},
};
use crate::{
    kit::{
        anim, emoji,
        field::field,
        input::TextInput,
        lang::{t, tf, tn},
        scroll,
        theme::c,
    },
    settings::{
        account::explain,
        window::{gap, head, note, note_link, toggle},
    },
    telegram::{model, td::CHANNELS},
    ui::Rustgram,
};
use gpui::{AnyElement, ClickEvent, Context, Div, Entity, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{self, OptionValue},
    functions, types,
};

/// Money that has been earned, in one of the two currencies
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sums {
    /// What can be taken out, what there is, and all that there ever was
    available: Amount,
    current: Amount,
    total: Amount,
    /// Whether it can be taken out here at all
    open: bool,
    /// Since when it can be
    from: Option<i64>,
}

impl Sums {
    pub fn of_stars(status: &types::StarRevenueStatus) -> Self {
        let wait = i64::from(status.next_withdrawal_in);
        Self {
            available: Amount::from(&status.available_amount),
            current: Amount::from(&status.current_amount),
            total: Amount::from(&status.total_amount),
            open: status.withdrawal_enabled,
            from: (wait > 0).then(|| model::now() + wait),
        }
    }

    pub fn of_ton(status: &types::TonRevenueStatus) -> Self {
        Self {
            available: Amount::nanos(status.available_amount),
            current: Amount::nanos(status.balance_amount),
            total: Amount::nanos(status.total_amount),
            open: status.withdrawal_enabled,
            from: None,
        }
    }

    pub fn of_chat(amount: &types::ChatRevenueAmount) -> Self {
        Self {
            available: Amount::nanos(amount.available_amount),
            current: Amount::nanos(amount.balance_amount),
            total: Amount::nanos(amount.total_amount),
            open: amount.withdrawal_enabled,
            from: None,
        }
    }

    fn has_any(&self) -> bool {
        [self.available, self.current, self.total].iter().any(|amount| !amount.is_zero())
    }

    /// Stars are taken out whole, and only when their time has come.
    fn may_leave(&self, ton: bool, now: i64) -> bool {
        let enough = if ton { !self.available.is_zero() } else { self.available.floor() > 0 };
        self.open && enough && self.from.is_none_or(|from| from <= now)
    }
}

#[derive(Clone)]
pub struct Earn {
    /// The user, a bot of the user, or a channel
    pub owner: i64,
    pub stars: Option<Sums>,
    pub ton: Option<Sums>,
    /// What one star and one toncoin is worth, in billionths of a dollar
    rates: [i64; 2],
    pub graphs: Vec<Graph>,
    ready: bool,
    failed: Option<String>,
}

impl Earn {
    /// The sums of the made-up chats
    fn make_up(&mut self) {
        let sums = |available, current, total| Sums { available, current, total, open: true, from: None };
        let stars = |count| Amount::whole(count);
        self.stars = Some(sums(stars(1250), stars(2480), stars(18_930)));
        if self.owner < 0 {
            let ton = |count| Amount::nanos(count);
            self.ton = Some(sums(ton(12_340_000_000), ton(15_900_500_000), ton(240_000_000_000)));
        }
        (self.rates, self.ready) = ([13_000_000, 3_210_000_000], true);
        let days = |i: i64| (1_760_000_000_000 + i * 86_400_000).to_string();
        let column = |name: &str, value: &dyn Fn(i64) -> String| {
            let values: Vec<_> = (0..40).map(value).collect();
            format!("[\"{name}\",{}]", values.join(","))
        };
        let made = |line: &str, color: &str, high: i64| {
            let values = column("y0", &|i| ((i * 7919 % 13 + 3) * high).to_string());
            let kind = r#""types":{"y0":"bar","x":"x"}"#;
            format!(
                r#"{{"columns":[{},{values}],{kind},"names":{{"y0":"{line}"}},"colors":{{"y0":"{color}"}}}}"#,
                column("x", &days),
            )
        };
        let graph = |title, sign, json_data| {
            let data = types::StatisticalGraphData { json_data, zoom_token: String::new() };
            Graph::new(title, sign, &enums::StatisticalGraph::Data(data))
        };
        if self.owner < 0 {
            self.graphs.extend(graph("lng_channel_earn_chart_revenue", GEM, made("TON", "BLUE#4c86d9", 90_000_000)));
        }
        self.graphs.extend(graph("lng_bot_earn_chart_revenue", STAR, made("Stars", "GOLDEN#dfb332", 6)));
    }
}

/// The question about the password before the money goes
#[derive(Clone)]
pub struct Withdraw {
    owner: i64,
    ton: bool,
    /// All that can be taken out
    most: Amount,
    /// How many stars. Toncoins only go all at once.
    count: Option<Entity<TextInput>>,
    password: Entity<TextInput>,
}

impl Withdraw {
    pub fn first(&self) -> Entity<TextInput> {
        self.count.clone().unwrap_or_else(|| self.password.clone())
    }
}

/// How many stars to take out of `most`, or nothing if it cannot be so many
fn wanted(text: &str, most: Amount) -> Option<i64> {
    typed(text).filter(|count| (1..=most.floor()).contains(count))
}

/// `≈12,50 $`
fn dollars(amount: Amount, rate: i64) -> String {
    match amount.cents(rate) {
        0 => String::new(),
        cents => format!("\u{2248}{}", crate::bots::pay::price(cents, "USD")),
    }
}

impl Rustgram {
    /// Opens what a bot, a channel or the user has earned.
    pub fn star_open_earn(&mut self, owner: i64, window: &mut Window, cx: &mut Context<Self>) {
        let earn = Earn {
            owner,
            stars: None,
            ton: None,
            rates: [0; 2],
            graphs: Vec::new(),
            ready: false,
            failed: None,
        };
        let serial = self.star_open(Page::Earn(Box::new(earn)), window, cx);
        for (ton, way) in [(false, Way::All), (false, Way::In), (false, Way::Out), (true, Way::All)] {
            self.star_load(Book { owner, ton, way }, false, cx);
        }
        // The colours of the charts are those of the theme anyway.
        let (me, dark) = (self.me, false);
        let Some(client) = self.client() else {
            if let Some(earn) = self.star_earning(serial) {
                earn.make_up();
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let stars = functions::get_star_revenue_statistics(sender(owner, owner > 0), dark, client).await;
            let own = if owner == me { functions::get_ton_revenue_statistics(dark, client).await.ok() } else { None };
            let chat = if owner == me { None } else { functions::get_chat_revenue_statistics(owner, dark, client).await.ok() };
            let _ = this.update(cx, |this, cx| {
                let Some(earn) = this.star_earning(serial) else { return };
                earn.ready = true;
                if let Some(enums::ChatRevenueStatistics::ChatRevenueStatistics(chat)) = &chat {
                    earn.ton = Some(Sums::of_chat(&chat.revenue_amount));
                    earn.rates[1] = amount::rate(chat.usd_rate);
                    earn.graphs.extend(Graph::new("lng_channel_earn_chart_top_hours", "", &chat.revenue_by_hour_graph));
                    earn.graphs.extend(Graph::new("lng_channel_earn_chart_revenue", GEM, &chat.revenue_graph));
                }
                if let Some(enums::TonRevenueStatistics::TonRevenueStatistics(own)) = &own {
                    earn.ton = Some(Sums::of_ton(&own.status));
                    earn.rates[1] = amount::rate(own.usd_rate);
                    earn.graphs.extend(Graph::new("lng_channel_earn_chart_revenue", GEM, &own.revenue_by_day_graph));
                }
                match &stars {
                    Ok(enums::StarRevenueStatistics::StarRevenueStatistics(stars)) => {
                        earn.stars = Some(Sums::of_stars(&stars.status));
                        earn.rates[0] = amount::rate(stars.usd_rate);
                        earn.graphs.extend(Graph::new("lng_bot_earn_chart_revenue", STAR, &stars.revenue_by_day_graph));
                    }
                    Err(error) if earn.ton.is_none() => earn.failed = Some(error.message.clone()),
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn star_earning(&mut self, serial: u64) -> Option<&mut Earn> {
        match &mut self.star_bill(serial)?.page {
            Page::Earn(earn) => Some(earn),
            _ => None,
        }
    }

    /// Changes the sums of somebody where they are shown.
    pub fn star_earned(&mut self, owner: i64, change: impl FnOnce(&mut Earn)) {
        let found = self.star_page_of(|page| match page {
            Page::Earn(earn) if earn.owner == owner => Some(&mut **earn),
            _ => None,
        });
        if let Some(earn) = found {
            change(earn);
        }
    }

    /// Whether a chat has a page about money. `chats/chat_menu.rs` asks.
    pub fn star_earns(&self, chat: i64) -> bool {
        self.stars.earns.contains(&chat)
    }

    pub fn earn_box(&self, bill: &Bill, earn: &Earn, cx: &mut Context<Self>) -> Div {
        let (serial, owner) = (bill.serial, earn.owner);
        let channel = owner < 0;
        let name = if channel { "lng_channel_earn_title" } else { "lng_bot_earn_title" };
        let sheet = self.star_plain(bill, t(name), cx);
        if let Some(failed) = &earn.failed {
            return sheet.child(centered(failed.clone()).py(px(30.)).text_color(c("attentionButtonFg")));
        }
        if !earn.ready {
            let wait = anim::infinite_radial("star-earn-wait", 40., 3., c("windowSubTextFg"));
            return sheet.child(div().h(px(200.)).flex().items_center().justify_center().child(wait));
        }
        let mut page: Vec<AnyElement> = self.earn_charts(serial, earn, cx);
        let words: [&'static str; 4] = match channel {
            true => [
                "lng_channel_earn_overview_title",
                "lng_channel_earn_available",
                "lng_channel_earn_reward",
                "lng_channel_earn_total",
            ],
            false => ["lng_bot_earn_overview_title", "lng_bot_earn_available", "lng_bot_earn_reward", "lng_bot_earn_total"],
        };
        let shown = |sums: &Option<Sums>| sums.clone().filter(|sums| sums.has_any());
        // Something is shown even while nothing was earned.
        let (stars, ton) = (shown(&earn.stars), shown(&earn.ton));
        let stars = if stars.is_none() && ton.is_none() { Some(Sums::default()) } else { stars };
        page.push(head(t(words[0])).into_any_element());
        let parts: [fn(&Sums) -> Amount; 3] = [|sums| sums.available, |sums| sums.current, |sums| sums.total];
        for (label, part) in words[1..].iter().zip(parts) {
            let one = |sums: &Option<Sums>, sign: &str, rate: i64| {
                let amount = part(sums.as_ref()?);
                Some(
                    div()
                        .flex_1()
                        .flex()
                        .items_baseline()
                        .gap(px(5.))
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&format!("{sign} {}", amount.text()))))
                        .child(div().text_size(px(12.)).text_color(c("windowSubTextFg")).child(dollars(amount, rate))),
                )
            };
            let line = div().flex().children(one(&ton, GEM, earn.rates[1])).children(one(&stars, STAR, earn.rates[0]));
            let line = div().px(px(24.)).py(px(6.)).child(line);
            page.push(line.child(div().text_color(c("windowSubTextFg")).child(t(label))).into_any_element());
        }
        // Only the owner takes money out.
        if !channel || self.star_owns(owner) {
            for (sums, ton) in [(&earn.ton, true), (&earn.stars, false)] {
                if let Some(sums) = sums.as_ref().filter(|sums| !sums.available.is_zero()) {
                    page.extend(self.earn_way_out(serial, earn, sums, ton, cx));
                }
            }
        }
        if owner != self.me {
            page.extend(self.star_history(owner, true, cx));
        }
        page.extend(self.star_history(owner, false, cx));
        if let Some(on) = self.stars.ads.get(&owner).copied().filter(|_| self.star_owns(owner)) {
            page.push(gap().into_any_element());
            let row = toggle("star-ads", t("lng_channel_earn_off"), !on);
            page.push(row.on_click(cx.listener(move |this, _, _, cx| this.star_turn_ads(owner, !on, cx))).into_any_element());
            page.push(note(t("lng_channel_earn_off_about")).into_any_element());
        }
        let list = div().id("star-earn").max_h(px(crate::ui::list_room(100., 520.))).overflow_y_scroll().children(page);
        sheet.child(scroll::scrolled("star-earn-scroll", list, |bar| bar.solid()))
    }

    /// AddWithdrawalWidget: how much can be taken out, and the button
    fn earn_way_out(&self, serial: u64, earn: &Earn, sums: &Sums, ton: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let sign = if ton { GEM } else { STAR };
        let rate = earn.rates[usize::from(ton)];
        let title = if ton { "lng_channel_earn_balance_title" } else { "lng_bot_earn_balance_title" };
        let may = sums.may_leave(ton, model::now());
        let label = match sums.from.filter(|from| *from > model::now()) {
            Some(from) => format!("{} \u{2022} {}", t("lng_bot_earn_balance_button_locked"), model::exact(from)),
            None if ton => t("lng_channel_earn_balance_button").into(),
            None => t("lng_bot_earn_balance_button_locked").to_string(),
        };
        let button = super::sheet::big_button(if ton { "ton-out" } else { "star-out" }, &label, false);
        let button = match may {
            true => button.on_click(cx.listener(move |this, _, window, cx| {
                this.star_ask_withdraw(serial, ton, window, cx);
            })),
            false => button.opacity(0.5).cursor_default(),
        };
        let link = t("lng_channel_earn_about_link").replace("{emoji}", "").trim_end().to_string();
        let about = match ton {
            true if sums.open => tf("lng_channel_earn_balance_about", &[("link", &link)]),
            true => tf("lng_channel_earn_balance_about_temp", &[("link", &link)]),
            false => format!("{} {link}", t("lng_bot_earn_balance_about")),
        };
        let press = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.open_address(t("lng_bot_earn_balance_about_url"), cx)
        });
        vec![
            gap().into_any_element(),
            head(t(title)).into_any_element(),
            centered(emoji::text(&format!("{sign} {}", sums.available.text())))
                .text_size(px(22.))
                .line_height(px(30.))
                .font_weight(FontWeight::SEMIBOLD)
                .into_any_element(),
            centered(dollars(sums.available, rate)).text_color(c("windowSubTextFg")).into_any_element(),
            div().px(px(22.)).py(px(12.)).child(button).into_any_element(),
            note_link(if ton { "ton-out-about" } else { "star-out-about" }, about, &link, press).into_any_element(),
        ]
    }

    fn star_owns(&self, chat: i64) -> bool {
        self.client().is_none() || self.chat(chat).is_some_and(|chat| chat.power.owner)
    }

    fn star_ask_withdraw(&mut self, serial: u64, ton: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(earn) = self.star_earning(serial) else { return };
        let (owner, sums) = (earn.owner, if ton { earn.ton.clone() } else { earn.stars.clone() });
        let Some(most) = sums.map(|sums| sums.available) else { return };
        let count = (!ton).then(|| {
            let hint = t("lng_bot_earn_balance_title");
            self.box_field(hint, &most.floor().to_string(), window, cx)
        });
        let password = cx.new(|cx| TextInput::new(t("lng_signin_password"), cx).masked());
        self.star_open(Page::Withdraw(Withdraw { owner, ton, most, count, password }), window, cx);
    }

    pub fn withdraw_box(&self, bill: &Bill, withdraw: &Withdraw, cx: &mut Context<Self>) -> Div {
        let count = withdraw.count.as_ref();
        let label = match count.map(|field| wanted(field.read(cx).text(), withdraw.most)) {
            None => format!("{} {GEM} {}", t("lng_channel_earn_balance_button"), withdraw.most.text()),
            Some(Some(count)) if count < withdraw.most.floor() => {
                tn("lng_bot_earn_balance_button", count, &[("emoji", STAR)])
            }
            Some(Some(_)) => t("lng_bot_earn_balance_button_all").into(),
            Some(None) => t("lng_bot_earn_balance_button_locked").into(),
        };
        let most = format!("{STAR} {}", grouped(withdraw.most.floor().unsigned_abs().into()));
        self.star_plain(bill, t("lng_bot_earn_balance_password_title"), cx)
            .child(
                div()
                    .px(px(24.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(t("own_star_to_fragment"))
                    .when_some(count, |el, count| {
                        el.child(tf("lng_bot_earn_out_ph_max", &[("amount", &most)])).child(field(count))
                    })
                    .child(t("lng_bot_earn_balance_password_description"))
                    .child(field(&withdraw.password)),
            )
            .child(self.star_button(bill, label, cx))
    }

    /// Asks for the page of Fragment. The money leaves only when the user
    /// chooses a wallet there.
    pub fn star_withdraw(&mut self, serial: u64, withdraw: Withdraw, window: &mut Window, cx: &mut Context<Self>) {
        let count = match &withdraw.count {
            None => 0,
            Some(field) => match wanted(field.read(cx).text(), withdraw.most) {
                Some(count) => count,
                None => return self.star_tell(serial, t("own_star_bad_amount").into(), cx),
            },
        };
        let password = withdraw.password.update(cx, |field, cx| field.take(cx));
        let Some(client) = self.client() else {
            self.star_close(serial, window, cx);
            return self.notify_user(t("own_this_is_an_example").into(), cx);
        };
        if password.is_empty() {
            return self.star_tell(serial, super::sheet::password_words("PASSWORD_EMPTY"), cx);
        }
        let (owner, ton, me) = (withdraw.owner, withdraw.ton, self.me);
        let request = async move {
            if !ton && let Some(least) = least_out(client).await.filter(|least| count < *least) {
                let link = tn("lng_bot_earn_credits_out_minimal_link", least, &[]);
                return Err(tf("lng_bot_earn_credits_out_minimal", &[("link", &link)]));
            }
            // PLACE OF PAYMENT: earned stars and toncoins begin their way out
            let found = match (ton, owner == me) {
                (true, true) => functions::get_ton_withdrawal_url(password, client).await,
                (true, false) => functions::get_chat_revenue_withdrawal_url(owner, password, client).await,
                (false, _) => functions::get_star_withdrawal_url(sender(owner, owner > 0), count, password, client).await,
            };
            found.map(|enums::HttpUrl::HttpUrl(found)| found.url).map_err(|error| explain(&error.message))
        };
        self.star_wait(serial, request, window, cx, move |this, answer: Result<String, String>, window, cx| {
            match answer {
                Ok(url) => {
                    // Whoever has closed the box does not want it any more, and
                    // nothing opens from behind the passcode.
                    if this.star_bill(serial).is_none() {
                        return;
                    }
                    this.star_close(serial, window, cx);
                    this.open_address(&url, cx);
                }
                Err(text) => this.star_tell(serial, text, cx),
            }
        });
    }

    /// Api::RestrictSponsored. Telegram says no when the channel has too few votes.
    fn star_turn_ads(&mut self, chat: i64, on: bool, cx: &mut Context<Self>) {
        self.stars.ads.insert(chat, on);
        cx.notify();
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let done = functions::toggle_supergroup_can_have_sponsored_messages(CHANNELS - chat, on, client).await;
            let Err(error) = done else { return };
            let _ = this.update(cx, |this, cx| {
                this.stars.ads.insert(chat, !on);
                // Nothing opens over another box.
                if error.message == "BOOSTS_REQUIRED" && this.dialog.is_none() {
                    let need = crate::premium::boost::Need::Ads;
                    return this.star_with_window(cx, move |this, window, cx| this.boost_need(chat, need, window, cx));
                }
                let text = match error.message.as_str() {
                    "BOOSTS_REQUIRED" => t("own_star_needs_votes").into(),
                    message => explain(message),
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }
}

async fn least_out(client: i32) -> Option<i64> {
    match functions::get_option("star_withdrawal_count_min".into(), client).await {
        Ok(OptionValue::Integer(least)) => Some(least.value),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_stars_leave_and_not_before_their_time() {
        let stars = |count, nanos| types::StarAmount { star_count: count, nanostar_count: nanos };
        let status = |available, next| types::StarRevenueStatus {
            total_amount: stars(900, 0),
            current_amount: stars(500, 0),
            available_amount: available,
            withdrawal_enabled: true,
            next_withdrawal_in: next,
        };
        let now = model::now();
        assert!(Sums::of_stars(&status(stars(120, 500_000_000), 0)).may_leave(false, now));
        assert!(!Sums::of_stars(&status(stars(0, 900_000_000), 0)).may_leave(false, now));
        assert!(!Sums::of_stars(&status(stars(120, 0), 600)).may_leave(false, now));
        assert!(!Sums { open: false, ..Sums::of_stars(&status(stars(120, 0), 0)) }.may_leave(false, now));
        assert!(Sums { available: Amount::nanos(1), open: true, ..Sums::default() }.may_leave(true, now));
    }

    #[test]
    fn as_many_are_taken_out_as_there_are() {
        let most = Amount::whole(1500);
        assert_eq!((wanted("1500", most), wanted("1 000", most)), (Some(1500), Some(1000)));
        for text in ["", "0", "-5", "1501", "10,5", "1e3"] {
            assert_eq!(wanted(text, most), None, "{text}");
        }
    }

    #[test]
    fn dollars_are_counted_in_cents() {
        let words = |amount, usd| dollars(amount, amount::rate(usd)).replace('\u{a0}', " ");
        assert_eq!(words(Amount::whole(1000), 0.013), "\u{2248}13 $");
        assert_eq!(words(Amount::nanos(1_500_000_000), 3.21), "\u{2248}4,82 $");
        assert_eq!(words(Amount::whole(0), 3.21), "");
    }
}
