//! Telegram Premium: the page about it with its prices, and the boxes of the
//! limits that it raises. All the boxes are `Dialog::Pay`, like those about
//! stars: one press is one request, the box is busy until the answer, and it
//! closes with the passcode and with the account (stars/sheet.rs).
//! settings/sections/settings_premium.cpp, boxes/premium_limits_box.cpp

pub mod boost;
mod boosters;
pub mod code;
pub mod colors;
pub mod create;
pub mod demo;
pub mod draw;
pub mod giveaway;
pub mod limits;
pub mod page;

pub use page::{cover, feature_line, premium_button};

use crate::{
    kit::{
        icons::icon,
        lang::{t, tn},
        theme::c,
    },
    messages::reactions::pixels,
    settings::account::explain,
    stars::sheet::{Bill, Page, Verdict, verdict},
    ui::{Rustgram, key_stop},
};
use gpui::{ClipboardItem, Context, Div, Stateful, Window, div, prelude::*, px};
use std::collections::HashMap;
use tdlib_rs::{
    enums::OptionValue,
    types::{ChatBoostSlot, Error},
};

/// What one of the boxes shows
#[derive(Clone)]
pub enum Sheet {
    Limit(limits::Limit),
    Feature(page::Hint),
    Code(code::Gift),
    Raffle(giveaway::About),
    Boost(boost::Boosts),
    Boosters(boosters::Boosters),
    Colors(colors::Colors),
    Create(create::Making),
    /// The page of the settings about Premium, over another box
    Page,
}

/// GiftDuration: for how long Premium is given, by its months or its days
pub fn lasting(months: i64, days: i64) -> String {
    let days = if months > 0 { months * 30 } else { days };
    match days {
        ..30 => tn("lng_premium_gift_duration_days", days, &[]),
        30..360 => tn("lng_premium_gift_duration_months", days / 30, &[]),
        _ => tn("lng_premium_gift_duration_years", days / 360, &[]),
    }
}

/// All of it belongs to one account and goes with it.
#[derive(Default)]
pub struct State {
    /// Telegram does not sell Premium here: is_premium_available
    pub closed: bool,
    /// How many of something this user may have, by the options of TDLib
    pub most: HashMap<String, i64>,
    /// Nothing until Telegram has told
    pub offer: Option<page::Offer>,
    /// The user of the example has no Premium: `--free`
    pub free: bool,
    /// The boosts of the user of the example
    pub slots: Vec<ChatBoostSlot>,
    /// The colours and icons that were chosen in the example
    pub looks: HashMap<i64, colors::Look>,
}

/// MakeLinkLabel with giveawayGiftCodeLink: a link, 42 high, that is copied
/// by a click
pub fn link_field(id: &'static str, link: String, cx: &mut Context<Rustgram>) -> Stateful<Div> {
    let shown = link.trim_start_matches("https://").to_string();
    key_stop(div().id(id).cursor_pointer(), "windowBgOver")
        .mx(px(22.))
        .h(px(42.))
        .px(px(13.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(6.))
        .bg(c("windowBgOver"))
        .text_color(c("menuIconFg"))
        .child(div().flex_1().min_w_0().truncate().text_center().child(shown))
        .child(icon("menu_copy", c("menuIconFg"), pixels()))
        .on_click(cx.listener(move |this, _, _, cx| this.premium_copy(link.clone(), cx)))
}

/// Which options of TDLib are kept: the limits, and how many boosts come with
/// what is given
pub fn knows(option: &str) -> bool {
    let boosts = ["premium_gift_boost_count", "giveaway_boost_count_per_premium"];
    option == "is_premium_available" || option.ends_with("_max") || boosts.contains(&option)
}

impl State {
    pub fn note_option(&mut self, name: String, value: &OptionValue) {
        match value {
            OptionValue::Boolean(value) if name == "is_premium_available" => self.closed = !value.value,
            OptionValue::Integer(value) => drop(self.most.insert(name, value.value)),
            _ => {}
        }
    }
}

impl Rustgram {
    fn premium_copy(&mut self, link: String, cx: &mut Context<Self>) {
        crate::app::hidden::copy(cx, ClipboardItem::new_string(link));
        self.notify_user(t("lng_username_copied").into(), cx);
    }

    pub fn has_premium(&self) -> bool {
        self.badges.get(&self.me).is_some_and(|badge| badge.premium)
    }

    /// Whether it may be offered: premiumPossible without Premium
    pub fn premium_offered(&self) -> bool {
        !self.has_premium() && !self.premium.closed
    }

    /// What only people with Premium have, such as an emoji after the name.
    /// So has the user of the example.
    pub fn may_have_status(&self) -> bool {
        self.td.is_none() && !self.premium.free || self.has_premium()
    }

    pub fn premium_open(&mut self, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        self.star_open(Page::Premium(Box::new(sheet)), window, cx);
    }

    pub fn premium_box(&self, bill: &Bill, sheet: &Sheet, cx: &mut Context<Self>) -> Div {
        match sheet {
            Sheet::Limit(limit) => self.limit_box(bill, limit, cx),
            Sheet::Feature(hint) => self.feature_box(bill, hint, cx),
            Sheet::Code(gift) => self.code_box(bill, gift, cx),
            Sheet::Raffle(about) => self.raffle_box(bill, about, cx),
            Sheet::Boost(boosts) => self.boost_box(bill, boosts, cx),
            Sheet::Boosters(page) => self.boosters_box(bill, page, cx),
            Sheet::Colors(colors) => self.colors_box(bill, colors, cx),
            Sheet::Create(making) => self.raffle_new_box(bill, making, cx),
            Sheet::Page => self.premium_page_box(bill, cx),
        }
    }

    /// The main button of a box, when it may be pressed
    pub fn premium_press(&mut self, serial: u64, sheet: Sheet, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing is paid again before it is known how things stand.
        let lost = self.star_bill(serial).is_some_and(|bill| bill.lost);
        match sheet {
            Sheet::Boost(boosts) if lost => self.boost_reread(serial, &boosts, window, cx),
            Sheet::Code(gift) if lost => self.premium_read_code(serial, gift.slug, cx),
            Sheet::Create(making) if lost => self.raffle_new_reread(serial, making.chat, window, cx),
            Sheet::Limit(_) | Sheet::Feature(_) if self.premium_offered() => self.premium_page(window, cx),
            Sheet::Limit(_) | Sheet::Feature(_) => self.star_close(serial, window, cx),
            Sheet::Code(gift) => self.premium_use_code(serial, gift, window, cx),
            Sheet::Raffle(about) => self.premium_view_prize(serial, about, window, cx),
            // Its buttons stand on the page.
            Sheet::Boosters(_) | Sheet::Page => {}
            Sheet::Boost(boosts) => self.premium_boost(serial, boosts, window, cx),
            Sheet::Colors(colors) => self.premium_color(serial, colors, window, cx),
            Sheet::Create(making) => self.premium_make(serial, making, window, cx),
        }
    }

    /// Tells in a box why its button did nothing. Comes with whether the
    /// answer was lost, so that what has become of it has to be read anew.
    pub fn premium_failed(&mut self, serial: u64, error: &Error, cx: &mut Context<Self>) -> bool {
        eprintln!("TDLib: {} {}", error.code, error.message);
        let unknown = verdict(error, true) == Verdict::Unknown;
        let text = if unknown { t("own_premium_unknown").into() } else { explain(&error.message) };
        self.star_tell(serial, text, cx);
        unknown
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    #[test]
    fn a_second_press_pays_nothing_in_any_box() {
        let sheets = [
            Sheet::Code(code::example("a".into(), 1, 0)),
            Sheet::Boost(Default::default()),
            Sheet::Boosters(Default::default()),
        ];
        for sheet in sheets {
            let mut bill = Bill::new(1, Page::Premium(Box::new(sheet)));
            let long_ago = Instant::now().checked_sub(Duration::from_secs(5)).unwrap();
            // The second of two quick presses finds a box that was not read yet.
            assert!(!bill.may_press());
            bill.since = long_ago;
            assert!(bill.may_press());
            (bill.busy, bill.since) = (Some(Instant::now()), long_ago);
            assert!(!bill.may_press());
        }
        // All that is paid in these boxes, each in one place, and there the
        // box is busy from the press to the answer.
        let sources = [
            include_str!("boost.rs"),
            include_str!("boosters.rs"),
            include_str!("code.rs"),
            include_str!("colors.rs"),
            include_str!("create.rs"),
            include_str!("giveaway.rs"),
            include_str!("limits.rs"),
            include_str!("page.rs"),
            include_str!("../bots/pay.rs"),
        ];
        let names = ["boost_chat", "apply_premium_gift_code", "launch_prepaid_giveaway", "send_payment_form"];
        for name in names {
            let call = format!("functions::{name}(");
            let places: Vec<_> = sources.iter().flat_map(|source| source.split(&call).collect::<Vec<_>>().windows(2).map(|two| [two[0], two[1]]).collect::<Vec<_>>()).collect();
            let [[before, after]] = places[..] else { panic!("{name}: {} places", places.len()) };
            let last = before.rsplit_once("PLACE OF PAYMENT").unwrap().1;
            assert!(!last.contains("\n    }"), "{name}");
            let (wait, end) = (after.find("self.star_wait(serial, request"), after.replace('\r', "").find("\n    }\n"));
            assert!(wait.is_some() && wait < end, "{name}");
        }
    }

    #[test]
    fn a_time_is_told_in_its_largest_units() {
        let words = |count, key: &str| tn(key, count, &[]);
        assert_eq!(lasting(0, 7), words(7, "lng_premium_gift_duration_days"));
        assert_eq!(lasting(3, 90), words(3, "lng_premium_gift_duration_months"));
        assert_eq!(lasting(12, 0), words(1, "lng_premium_gift_duration_years"));
        assert_eq!(lasting(24, 0), words(2, "lng_premium_gift_duration_years"));
    }
}
