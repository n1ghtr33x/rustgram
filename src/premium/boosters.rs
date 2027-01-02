//! The boosts of a chat for those who run it: how far it is, who has boosted
//! it and for how long, and the link. Nothing here changes anything; a
//! giveaway is made in a box of its own.
//! info/channel_statistics/boosts/info_boosts_inner_widget.cpp

use super::{Sheet, create::prepaid_row, link_field};
use crate::{
    kit::{
        boxes::Dialog,
        emoji,
        icons::icon,
        lang::{t, tf, tn},
        scroll,
        theme::c,
    },
    messages::reactions::pixels,
    settings::{
        account::explain,
        window::{gap, head, head_named, note, plain_row},
    },
    stars::sheet::{Bill, Page, WIDE, big_button},
    telegram::{model, written::Written},
    ui::{Rustgram, strip_tab},
};
use gpui::{AnyElement, Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{self, ChatBoostSource as Source},
    functions, types,
};

/// How many are asked for at once
const PART: i32 = 20;

#[derive(Clone, Default)]
pub struct Boosters {
    chat: i64,
    status: Option<types::ChatBoostStatus>,
    link: String,
    /// All of them, and those of gift codes and giveaways
    books: [Book; 2],
    /// Which reading of all that this is: an answer to an older one is late.
    turn: u32,
    gifts: bool,
    failed: Option<String>,
}

#[derive(Clone, Default)]
struct Book {
    rows: Vec<types::ChatBoost>,
    total: i32,
    /// Where the next part begins, if there is one
    next: String,
    busy: bool,
}

/// Whom or what a boost is from: BoostRow
#[derive(Clone, Debug, PartialEq)]
struct Giver {
    user: i64,
    stars: i64,
    unclaimed: bool,
    /// Whether it came with a gift, and with one of a giveaway
    gift: Option<bool>,
    code: String,
}

impl Giver {
    fn of(source: &Source) -> Self {
        let none = Self { user: 0, stars: 0, unclaimed: false, gift: None, code: String::new() };
        match source {
            Source::Premium(one) => Self { user: one.user_id, ..none },
            Source::GiftCode(one) => Self { user: one.user_id, gift: Some(false), code: one.gift_code.clone(), ..none },
            Source::Giveaway(one) => Self {
                user: one.user_id,
                stars: one.star_count,
                unclaimed: one.is_unclaimed,
                gift: Some(true),
                code: one.gift_code.clone(),
            },
        }
    }

    /// The name of one that is not about a person
    fn words(&self) -> Option<String> {
        match () {
            _ if self.user != 0 => None,
            _ if self.stars > 0 => Some(tn("lng_giveaway_prizes_additional_credits_amount", self.stars, &[])),
            _ if self.unclaimed => Some(t("lng_boosts_list_unclaimed").into()),
            _ => Some(t("lng_boosts_list_pending").into()),
        }
    }
}

/// The four numbers of FillOverview with their names. The share of those with
/// Premium comes as a broken number and is only shown.
fn overview(status: &types::ChatBoostStatus, group: bool) -> [(String, String, &'static str); 4] {
    let left = (status.next_level_boost_count - status.boost_count).max(0);
    let about = if status.premium_member_count > 0 { "\u{2248}" } else { "" };
    let share = (status.premium_member_percentage * 10.).round() / 10.;
    let share = if share > 0. { format!("{share}%").replace('.', ",") } else { String::new() };
    [
        (status.level.to_string(), String::new(), "lng_boosts_level"),
        (
            format!("{about}{}", status.premium_member_count),
            share,
            if group { "lng_boosts_premium_members" } else { "lng_boosts_premium_audience" },
        ),
        (status.boost_count.to_string(), String::new(), "lng_boosts_existing"),
        (left.to_string(), String::new(), "lng_boosts_next_level"),
    ]
}

impl Rustgram {
    fn boosters(&mut self, serial: u64) -> Option<&mut Boosters> {
        match &mut self.star_bill(serial)?.page {
            Page::Premium(sheet) => match &mut **sheet {
                Sheet::Boosters(boosters) => Some(boosters),
                _ => None,
            },
            _ => None,
        }
    }

    /// Opens the page about the boosts of a chat that the user runs.
    pub fn boost_overview(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        let mut page = Boosters { chat, ..Boosters::default() };
        let Some(client) = self.client() else {
            page.make_up();
            let prize = |prize, winner_count, boost_count| types::PrepaidGiveaway { id: 1, winner_count, prize, boost_count, payment_date: 0 };
            let premium = enums::GiveawayPrize::Premium(types::GiveawayPrizePremium { month_count: 6 });
            let stars = enums::GiveawayPrize::Stars(types::GiveawayPrizeStars { star_count: 10_000 });
            let prepaid_giveaways = vec![prize(premium, 10, 40), prize(stars, 5, 50)];
            page.status = Some(types::ChatBoostStatus { prepaid_giveaways, ..self.boost_example(chat) });
            return self.premium_open(Sheet::Boosters(page), window, cx);
        };
        let serial = self.star_open(Page::Premium(Box::new(Sheet::Boosters(page))), window, cx);
        self.boosters_read(serial, chat, client, cx);
    }

    fn boosters_read(&mut self, serial: u64, chat: i64, client: i32, cx: &mut Context<Self>) {
        let Some(page) = self.boosters(serial) else { return };
        let turn = page.begin();
        cx.spawn(async move |this, cx| {
            let status = functions::get_chat_boost_status(chat, client).await;
            let link = functions::get_chat_boost_link(chat, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(page) = this.boosters(serial).filter(|page| page.turn == turn) else { return };
                match status {
                    Ok(enums::ChatBoostStatus::ChatBoostStatus(status)) => page.status = Some(status),
                    Err(error) => {
                        page.failed = Some(explain(&error.message));
                        this.star_unread(serial, &error, cx);
                    }
                }
                if let (Some(page), Ok(enums::ChatBoostLink::ChatBoostLink(found))) = (this.boosters(serial), link) {
                    page.link = found.link;
                }
                cx.notify();
            });
        })
        .detach();
        self.boosters_more(serial, false, cx);
        self.boosters_more(serial, true, cx);
    }

    /// Asks for the next part of one of the lists.
    fn boosters_more(&mut self, serial: u64, gifts: bool, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(page) = self.boosters(serial) else { return };
        let (chat, turn, book) = (page.chat, page.turn, &mut page.books[usize::from(gifts)]);
        let (Some(client), false) = (client, book.busy) else { return };
        book.busy = true;
        let from = book.next.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = functions::get_chat_boosts(chat, gifts, from, PART, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(page) = this.boosters(serial) else { return };
                let found = found.map(|enums::FoundChatBoosts::FoundChatBoosts(found)| found);
                if let Err(error) = page.add(turn, gifts, found) {
                    this.star_unread(serial, &error, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn boosters_box(&self, bill: &Bill, page: &Boosters, cx: &mut Context<Self>) -> Div {
        let sheet = self.star_plain(bill, t("lng_boosts_title"), cx);
        let Some(status) = &page.status else {
            let wait = crate::kit::anim::infinite_radial("boosters-wait", 32., 3., c("windowActiveTextFg"));
            let body = match &page.failed {
                Some(failed) => div().text_color(c("attentionButtonFg")).child(failed.clone()),
                None => div().child(wait),
            };
            return sheet.child(div().h(px(200.)).px(px(24.)).flex().items_center().justify_center().child(body));
        };
        let (serial, group) = (bill.serial, !self.is_channel(page.chat));
        let room = WIDE - 2. * 22.; // statisticsLimitsDividerPadding
        let limits = div().bg(c("boxDividerBg")).px(px(22.)).pt(px(14.)).pb(px(22.)).child(super::boost::graph(status, room));
        let numbers = overview(status, group).map(|(number, share, name)| {
            let line = div().flex().items_baseline().gap(px(5.)).text_size(px(14.)).child(number);
            let share = div().text_size(px(11.)).text_color(c("windowSubTextFg")).child(share);
            div()
                .w_1_2()
                .h(px(50.)) // statisticsOverviewMidSkip
                .child(line.child(share))
                .child(div().text_size(px(11.)).text_color(c("windowSubTextFg")).child(t(name)))
        });
        let mut body: Vec<AnyElement> = vec![
            limits.into_any_element(),
            head(t("lng_stats_overview_title")).into_any_element(),
            div().px(px(22.)).flex().flex_wrap().children(numbers).into_any_element(),
            gap().into_any_element(),
        ];
        body.extend(self.boosters_prepaid(page.chat, status, cx));
        body.extend(self.boosters_lists(serial, page, group, cx));
        if !page.link.is_empty() {
            let (copied, shared) = (page.link.clone(), page.link.clone());
            let copy = big_button("boost-copy", t("lng_group_invite_context_copy"), false)
                .on_click(cx.listener(move |this, _, _, cx| this.premium_copy(copied.clone(), cx)));
            let share = big_button("boost-share", t("lng_group_invite_context_share"), false).on_click(cx.listener(
                move |this, _, window, cx| this.ask(Dialog::SendText(Written::from(shared.clone())), window, cx),
            ));
            let about = if group { "lng_boosts_link_subtext_group" } else { "lng_boosts_link_subtext" };
            body.extend([
                head(t("lng_boosts_link_title")).into_any_element(),
                link_field("boosters-link", page.link.clone(), cx).mt(px(7.)).mb(px(8.)).into_any_element(),
                // inviteLinkButtonsSkip
                div().px(px(22.)).pb(px(12.)).flex().gap(px(8.)).children([copy, share].map(|one| div().flex_1().child(one))).into_any_element(),
                note(t(about)).into_any_element(),
            ]);
        }
        // FillGetBoostsButton
        let runs = self.chat(page.chat).is_some_and(|chat| chat.power.owner || chat.power.post || group);
        if runs || self.client().is_none() {
            let chat = page.chat;
            let about = if group { "lng_boosts_get_boosts_subtext_group" } else { "lng_boosts_get_boosts_subtext" };
            let sign = icon("settings_gift", c("lightButtonFg"), pixels());
            let get = plain_row("boosters-get").justify_start().gap(px(18.)).text_color(c("lightButtonFg"));
            let get = get.child(sign).child(t("lng_boosts_get_boosts"));
            body.extend([
                gap().into_any_element(),
                get.on_click(cx.listener(move |this, _, window, cx| this.giveaway_make(chat, None, window, cx))).into_any_element(),
                note(t(about)).into_any_element(),
            ]);
        }
        let told = self.star_told(bill).map(|told| told.pt(px(10.)));
        let list = div().id("boosters").max_h(px(crate::ui::list_room(100., 560.))).overflow_y_scroll().children(body);
        sheet.child(scroll::scrolled("boosters-scroll", list, |bar| bar.solid())).children(told)
    }

    /// The giveaways that are paid for and have not begun
    fn boosters_prepaid(&self, chat: i64, status: &types::ChatBoostStatus, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if status.prepaid_giveaways.is_empty() {
            return Vec::new();
        }
        let rows = status.prepaid_giveaways.iter().enumerate().map(|(at, one)| {
            let made = one.clone();
            prepaid_row(one, at).on_click(cx.listener(move |this, _, window, cx| {
                this.giveaway_make(chat, Some(made.clone()), window, cx)
            }))
        });
        vec![
            head(t("lng_boosts_prepaid_giveaway_title")).into_any_element(),
            div().children(rows).into_any_element(),
            note(t("lng_boosts_prepaid_giveaway_title_subtext")).into_any_element(),
            gap().into_any_element(),
        ]
    }

    /// Reads the page of a chat anew, if it is open: something has changed.
    pub fn boosters_again(&mut self, chat: i64, cx: &mut Context<Self>) {
        let serial = self.open_box(|dialog| match dialog {
            Dialog::Pay(bill) => match &bill.page {
                Page::Premium(sheet) if matches!(&**sheet, Sheet::Boosters(page) if page.chat == chat) => Some(&mut bill.serial),
                _ => None,
            },
            _ => None,
        });
        let (Some(serial), Some(client)) = (serial.copied(), self.client()) else { return };
        self.boosters_read(serial, chat, client, cx);
    }

    /// The page of a bank is closed, and only Telegram knows whether what was
    /// paid there has begun. The page of boosts may be open in any window.
    pub fn boosters_verified(&mut self, cx: &mut Context<Self>) {
        for view in self.windows.beside(self.number) {
            cx.defer(move |cx| _ = view.update(cx, |this, cx| this.boosters_fresh(cx)));
        }
        self.boosters_fresh(cx);
    }

    fn boosters_fresh(&mut self, cx: &mut Context<Self>) {
        let chat = self.star_page_of(|page| match page {
            Page::Premium(sheet) => match &mut **sheet {
                Sheet::Boosters(page) => Some(page),
                _ => None,
            },
            _ => None,
        });
        if let Some(chat) = chat.map(|page| page.chat) {
            self.boosters_again(chat, cx);
        }
    }

    /// AddBoostsList, with tabs if there are gifts among them
    fn boosters_lists(&self, serial: u64, page: &Boosters, group: bool, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let [all, gifts] = &page.books;
        if all.total == 0 && gifts.total == 0 {
            return Vec::new();
        }
        let words = [tn("lng_giveaway_quantity", all.total.into(), &[]), tn("lng_boosts_list_tab_gifts", gifts.total.into(), &[])];
        let by_gift = all.total == 0 || page.gifts && gifts.total > 0;
        let book = if by_gift { gifts } else { all };
        let top = if all.total > 0 && gifts.total > 0 {
            let tabs = words.into_iter().enumerate().map(|(at, words)| {
                strip_tab("booster-tabs", at as u64, by_gift == (at == 1), 9.).child(words).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(page) = this.boosters(serial) {
                            page.gifts = at == 1;
                        }
                        cx.notify();
                    },
                ))
            });
            div().flex().px(px(13.)).border_b_1().border_color(c("shadowFg")).children(tabs).into_any_element()
        } else {
            let [boosts, gifts] = words;
            head_named(if by_gift { gifts } else { boosts }).into_any_element()
        };
        let mut rows = vec![top, div().h(px(7.)).into_any_element()];
        rows.extend(book.rows.iter().enumerate().map(|(at, one)| self.booster_row(serial, at, one, cx)));
        let left = i64::from(book.total) - book.rows.iter().map(|one| i64::from(one.count.max(1))).sum::<i64>();
        if !book.next.is_empty() && left > 0 {
            let words = tn("lng_boosts_show_more_boosts", left, &[]);
            let more = plain_row("boosters-more").text_color(c("lightButtonFg")).child(words);
            rows.push(more.on_click(cx.listener(move |this, _, _, cx| this.boosters_more(serial, by_gift, cx))).into_any_element());
        }
        let about = if group { "lng_boosts_list_subtext_group" } else { "lng_boosts_list_subtext" };
        rows.extend([div().h(px(7.)).into_any_element(), note(t(about)).into_any_element()]);
        rows
    }

    fn booster_row(&self, serial: u64, at: usize, boost: &types::ChatBoost, cx: &mut Context<Self>) -> AnyElement {
        let giver = Giver::of(&boost.source);
        let words = giver.words();
        let name = words.clone().unwrap_or_else(|| self.name_seen(giver.user));
        let face = match words {
            None => self.speaker_face(giver.user, 42.),
            Some(_) => {
                let (color, sign) = match () {
                    _ if giver.stars > 0 => ("historyPeer8UserpicBg2", "stories_boost_mini"),
                    _ if giver.unclaimed => ("historyPeer6UserpicBg2", "stories_boost_unclaimed"),
                    _ => ("premiumButtonBg1", "stories_boost_unknown"),
                };
                let round = div().flex_none().size(px(42.)).rounded_full().bg(c(color));
                round.flex().items_center().justify_center().child(icon(sign, c("premiumButtonFg"), pixels()))
            }
        };
        let many = (boost.count > 1).then(|| badge(boost.count));
        let came = giver.gift.filter(|_| giver.stars == 0).map(|giveaway| {
            let (color, sign, word) = match giveaway {
                true => ("premiumButtonBg1", "stories_mini_giveaway", "lng_gift_link_reason_giveaway"),
                false => ("historyPeer8UserpicBg2", "stories_mini_gift", "lng_gift_link_label_gift"),
            };
            // boostsListRightBadge…: the colour itself and a fifth of it below
            div()
                .flex_none()
                .h(px(20.))
                .pl(px(4.))
                .pr(px(8.))
                .flex()
                .items_center()
                .gap(px(4.))
                .rounded_full()
                .bg(gpui::Hsla { a: 0.2, ..c(color) })
                .text_color(c(color))
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(icon(sign, c(color), pixels()))
                .child(t(word))
        });
        let date = model::date_time(boost.expiration_date.into());
        plain_row(format!("booster-{at}"))
            .h(px(52.))
            .py_0()
            .pl(px(18.))
            .pr(px(12.))
            .justify_start()
            .gap(px(10.))
            .child(face)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().min_w_0().truncate().child(emoji::text(&name)))
                            .children(many),
                    )
                    .child(div().text_color(c("windowSubTextFg")).truncate().child(tf("lng_boosts_list_status", &[("date", &date)]))),
            )
            .children(came)
            .on_click(cx.listener(move |this, _, window, cx| match () {
                _ if !giver.code.is_empty() => this.premium_code(giver.code.clone(), window, cx),
                _ if giver.user != 0 => {
                    this.star_close(serial, window, cx);
                    this.open_profile(giver.user, cx);
                }
                _ if giver.unclaimed || giver.stars > 0 => {}
                _ => this.notify_user(t("lng_boosts_list_pending_about").into(), cx),
            }))
            .into_any_element()
    }
}

/// How many boosts, on a pill with the sign: boostsListBadge…
pub fn badge(count: i32) -> Div {
    div()
        .flex_none()
        .h(px(16.))
        .pl(px(2.))
        .pr(px(6.))
        .flex()
        .items_center()
        .rounded_full()
        .bg(c("premiumButtonBg2"))
        .text_color(c("premiumButtonFg"))
        .text_size(px(11.))
        .child(icon("stories_boost_mini", c("premiumButtonFg"), pixels()))
        .child(count.to_string())
}

impl Boosters {
    /// All of it is read from the start.
    fn begin(&mut self) -> u32 {
        (self.turn, self.books) = (self.turn + 1, Default::default());
        self.turn
    }

    /// A part of a list has come. One that an older reading has asked for
    /// would stand there twice.
    fn add(&mut self, turn: u32, gifts: bool, found: Result<types::FoundChatBoosts, types::Error>) -> Result<(), types::Error> {
        if self.turn != turn {
            return Ok(());
        }
        let book = &mut self.books[usize::from(gifts)];
        book.busy = false;
        let found = found?;
        (book.total, book.next) = (found.total_count, found.next_offset);
        book.rows.extend(found.boosts);
        Ok(())
    }

    fn make_up(&mut self) {
        let boost = |count, days: i64, source| types::ChatBoost {
            id: String::new(),
            count,
            source,
            start_date: 0,
            expiration_date: (model::now() + days * 86_400) as i32,
        };
        let person = |user_id| Source::Premium(types::ChatBoostSourcePremium { user_id });
        let prize = |user_id, star_count, is_unclaimed| {
            Source::Giveaway(types::ChatBoostSourceGiveaway {
                user_id,
                gift_code: String::new(),
                star_count,
                giveaway_message_id: 1,
                is_unclaimed,
            })
        };
        let gift = Source::GiftCode(types::ChatBoostSourceGiftCode { user_id: 33, gift_code: "primer".into() });
        let gifts = vec![boost(1, 80, gift), boost(1, 170, prize(47, 0, false)), boost(4, 20, prize(0, 1_000, false)), boost(1, 350, prize(0, 0, true))];
        let mut all = vec![boost(4, 12, person(21)), boost(1, 29, person(33))];
        all.extend(gifts.clone());
        self.books = [Book { total: 12, rows: all, ..Book::default() }, Book { total: 7, rows: gifts, ..Book::default() }];
        self.link = "https://t.me/example?boost".into();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_boost_tells_whom_it_is_from() {
        let mut page = Boosters::default();
        page.make_up();
        let givers: Vec<Giver> = page.books[0].rows.iter().map(|one| Giver::of(&one.source)).collect();
        assert!(givers[0].user == 21 && givers[0].gift.is_none() && givers[0].words().is_none());
        assert_eq!((givers[2].gift, givers[2].code.as_str()), (Some(false), "primer"));
        assert_eq!(givers[3].gift, Some(true));
        assert!(givers[4].words().is_some_and(|words| words.contains("000")));
        assert_eq!(givers[5].words().as_deref(), Some(t("lng_boosts_list_unclaimed")));
    }

    #[test]
    fn a_late_part_of_an_older_reading_does_not_double_the_list() {
        let mut page = Boosters::default();
        let part = || {
            let boosts = vec![types::ChatBoost { id: "a".into(), count: 1, source: Source::Premium(Default::default()), start_date: 0, expiration_date: 0 }];
            Ok(types::FoundChatBoosts { total_count: 1, boosts, next_offset: String::new() })
        };
        let old = page.begin();
        let new = page.begin();
        for turn in [new, old] {
            page.add(turn, false, part()).unwrap();
        }
        assert_eq!((page.books[0].rows.len(), page.books[1].rows.len()), (1, 0));
    }

    #[test]
    fn the_numbers_over_the_list() {
        let status = types::ChatBoostStatus {
            level: 2,
            boost_count: 7,
            next_level_boost_count: 10,
            premium_member_count: 12,
            premium_member_percentage: 24.04,
            ..Default::default()
        };
        let [level, people, boosts, left] = overview(&status, false);
        assert_eq!((level.0.as_str(), boosts.0.as_str(), left.0.as_str()), ("2", "7", "3"));
        assert_eq!((people.0.as_str(), people.1.as_str()), ("\u{2248}12", "24%"));
        // At the last level there is nowhere to go.
        assert_eq!(overview(&types::ChatBoostStatus { next_level_boost_count: 0, ..status }, true)[3].0, "0");
    }
}
