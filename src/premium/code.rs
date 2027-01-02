//! Gift codes: what a link with Premium in it gives, and turning that on.
//! Opening the box only asks about the code. It is used up by the button in
//! it, once: a lost answer is told as unknown, and the code is read again.
//! boxes/gift_premium_box.cpp, GiftCodeBox

use super::{Sheet, draw, lasting, link_field};
use crate::{
    kit::{
        emoji,
        lang::{say, t},
        theme::c,
    },
    settings::{account::explain, window::note_link},
    stars::{
        ledger::Cell,
        sheet::{Bill, Verdict, cross, verdict},
    },
    telegram::{
        model::{self, Message, Press},
        written::Written,
    },
    ui::{RowContext, Rustgram, key_stop},
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{enums, functions, types};

/// What a code is for
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Gift {
    pub slug: String,
    /// Zero when Telegram does not tell
    from: i64,
    /// Zero when nobody has got it
    to: i64,
    /// It is a prize, of the giveaway in this message if that is known
    prize: bool,
    post: i64,
    months: i64,
    days: i64,
    made: i64,
    /// When it was turned on, or zero
    used: i64,
}

impl Gift {
    fn read(slug: &str, info: types::PremiumGiftCodeInfo) -> Self {
        Self {
            slug: slug.into(),
            from: info.creator_id.as_ref().map_or(0, crate::messages::about::who),
            to: info.user_id,
            prize: info.is_from_giveaway,
            post: info.giveaway_message_id,
            months: info.month_count.into(),
            days: info.day_count.into(),
            made: info.creation_date.into(),
            used: info.use_date.into(),
        }
    }

    fn link(&self) -> String {
        format!("https://t.me/giftcode/{}", self.slug)
    }

    /// AddTable: the lines under the link
    fn rows(&self) -> Vec<(&'static str, Cell)> {
        let mut rows = Vec::new();
        if self.from != 0 {
            rows.push(("lng_gift_link_label_from", Cell::Peer(self.from)));
            rows.push(("lng_gift_link_label_to", match self.to {
                0 => Cell::Text(t("lng_gift_link_label_to_unclaimed").into()),
                to => Cell::Peer(to),
            }));
        }
        let what = say("lng_gift_link_gift_premium", &[("duration", &lasting(self.months, self.days))]);
        rows.push(("lng_gift_link_label_gift", Cell::Text(what)));
        if self.from != 0 {
            let why = t(match (self.prize, self.to) {
                (false, _) => "lng_gift_link_reason_chosen",
                (true, 0) => "lng_gift_link_reason_unclaimed",
                (true, _) => "lng_gift_link_reason_giveaway",
            });
            rows.push(("lng_gift_link_label_reason", match self.post {
                0 => Cell::Text(why.into()),
                post => Cell::Said(why, self.from, post),
            }));
        }
        if self.made != 0 {
            rows.push(("lng_gift_link_label_date", Cell::Text(model::exact(self.made))));
        }
        rows
    }
}

/// PremiumGift::title and subtitle: what a message with a code says. `from`
/// tells whether it is from a giveaway, and whether nobody has got it.
pub fn words(channel: &str, from: (bool, bool), months: i64, days: i64) -> String {
    let (title, about, lasts) = match from {
        (_, true) => ("lng_prize_unclaimed_title", "lng_prize_unclaimed_about", "lng_prize_unclaimed_duration"),
        (true, _) => ("lng_prize_title", "lng_prize_about", "lng_prize_duration"),
        _ => ("lng_prize_title", "lng_prize_gift_about", "lng_prize_gift_duration"),
    };
    let lasts = say(lasts, &[("duration", &lasting(months, days))]);
    let about = if channel.is_empty() { String::new() } else { say(about, &[("channel", &channel)]) + "\n\n" };
    format!("{}\n{about}{lasts}", t(title)).replace("**", "")
}

/// The button on the plate of such a message
pub fn open_button(message: &Message, context: &RowContext) -> Option<impl IntoElement + use<>> {
    let button = message.buttons.iter().flatten().find(|button| matches!(button.press, Press::Code(_)))?;
    let (view, chat, id, press) = (context.view.clone(), context.chat, message.id, button.press.clone());
    Some(
        // msgServiceGiftBoxButtonHeight
        div().flex().justify_center().child(
            key_stop(div().id(("code-open", id as u64)).cursor_pointer(), "msgServiceBgSelected")
                .my(px(8.))
                .h(px(32.))
                .px(px(18.))
                .flex()
                .items_center()
                .rounded_full()
                .bg(c("msgServiceBgSelected"))
                .child(button.text.clone())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    let press = press.clone();
                    let _ = view.update(cx, |this, cx| this.press_button(chat, id, press, window, cx));
                }),
        ),
    )
}

/// PREMIUM_SUB_ACTIVE_UNTIL_: the user has Premium until this moment, and may
/// turn on another one only after it.
fn active_until(message: &str) -> Option<i64> {
    message.strip_prefix("PREMIUM_SUB_ACTIVE_UNTIL_")?.parse().ok()
}

impl Rustgram {
    /// ResolveGiftCode: asks what is behind a code and shows it. Nothing is
    /// used up by it.
    pub fn premium_code(&mut self, slug: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let gift = example(slug, self.me, model::now());
            return self.premium_open(Sheet::Code(gift), window, cx);
        };
        let was = self.box_on_top();
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::check_premium_gift_code(slug.clone(), client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                // Something else was opened meanwhile, and stays.
                Ok(_) if this.box_on_top() != was => {}
                Ok(enums::PremiumGiftCodeInfo::PremiumGiftCodeInfo(info)) => {
                    this.premium_open(Sheet::Code(Gift::read(&slug, info)), window, cx)
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    let text = match verdict(&error, true) {
                        Verdict::Unknown => explain(&error.message),
                        _ => t("lng_gift_link_expired").into(),
                    };
                    this.notify_user(text, cx)
                }
            });
        })
        .detach();
    }

    /// The button of the box. It cannot be taken back.
    pub fn premium_use_code(&mut self, serial: u64, gift: Gift, window: &mut Window, cx: &mut Context<Self>) {
        if gift.used != 0 {
            return self.star_close(serial, window, cx);
        }
        let Some(client) = self.client() else {
            return match active_until(&gift.slug) {
                Some(until) => self.premium_already(serial, until, cx),
                None => self.premium_code_used(serial, model::now(), cx),
            };
        };
        let slug = gift.slug;
        // PLACE OF PAYMENT: the code is spent on this account.
        let request = functions::apply_premium_gift_code(slug.clone(), client);
        self.star_wait(serial, request, window, cx, move |this, answer, _, cx| match answer {
            Ok(_) => this.premium_code_used(serial, model::now(), cx),
            Err(error) => {
                if let Some(until) = active_until(&error.message) {
                    return this.premium_already(serial, until, cx);
                }
                if this.premium_failed(serial, &error, cx) {
                    this.premium_read_code(serial, slug, cx);
                }
            }
        });
    }

    fn premium_already(&mut self, serial: u64, until: i64, cx: &mut Context<Self>) {
        let values: [(&str, &dyn std::fmt::Display); 2] =
            [("date", &model::exact(until)), ("link", &t("lng_gift_link_already_link"))];
        let text = format!("{}. {}", t("lng_gift_link_already_title"), say("lng_gift_link_already_about", &values));
        self.star_tell(serial, text, cx);
    }

    fn premium_code_used(&mut self, serial: u64, at: i64, cx: &mut Context<Self>) {
        match self.star_bill(serial).map(|bill| &mut bill.page) {
            Some(crate::stars::sheet::Page::Premium(sheet)) => {
                if let Sheet::Code(gift) = &mut **sheet {
                    gift.used = at;
                }
            }
            _ => self.notify_user(t("lng_gift_link_used_title").into(), cx),
        }
        cx.notify();
    }

    /// After a lost answer: whether the code was used all the same.
    pub fn premium_read_code(&mut self, serial: u64, slug: String, cx: &mut Context<Self>) {
        let (Some(client), Some(bill)) = (self.client(), self.star_bill(serial)) else { return };
        bill.lose(t("own_premium_unknown").into());
        cx.notify();
        cx.spawn(async move |this, cx| {
            let found = functions::check_premium_gift_code(slug, client).await;
            let _ = this.update(cx, |this, cx| {
                let Some(bill) = this.star_bill(serial) else { return };
                bill.found(found.is_ok());
                if let Ok(enums::PremiumGiftCodeInfo::PremiumGiftCodeInfo(info)) = found
                    && info.use_date != 0
                {
                    bill.told = None;
                    this.premium_code_used(serial, info.use_date.into(), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn code_box(&self, bill: &Bill, gift: &Gift, cx: &mut Context<Self>) -> Div {
        let used = gift.used != 0;
        let (title, about) = match used {
            true => ("lng_gift_link_used_title", "lng_gift_link_used_about"),
            false => ("lng_gift_link_title", "lng_gift_link_about"),
        };
        // giveawayGiftCodeCover: 195 high, and a star of 92 by 90
        let cover = div()
            .h(px(195.))
            .pt(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .text_color(c("windowBoldFg"))
            .child(draw::star(false))
            .child(div().mt(px(15.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(t(title)))
            .child(div().mt(px(10.)).text_center().text_size(px(12.)).line_height(px(17.)).child(emoji::rich(t(about))));
        let shared = gift.link();
        let foot = match used {
            true => div().text_center().child(say("lng_gift_link_used_footer", &[("date", &model::exact(gift.used))])),
            false => {
                let words = t("lng_gift_link_also_send_link");
                let press = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                    let text = Written::new(shared.clone(), &[]);
                    this.ask(crate::kit::boxes::Dialog::SendText(text), window, cx);
                });
                note_link("code-share", say("lng_gift_link_also_send", &[("link", &words)]), words, press)
                    .text_center()
                    .text_color(c("windowBoldFg"))
            }
        };
        let label = t(if used { "lng_box_ok" } else { "lng_gift_link_use" });
        div()
            .relative()
            .flex()
            .flex_col()
            .pb(px(12.))
            .child(cover)
            .child(link_field("code-link", gift.link(), cx))
            .child(self.star_table(bill.serial, gift.rows(), cx))
            .child(foot.pt(px(9.)))
            .child(self.star_button(bill, label, cx))
            .child(cross(bill.serial, cx))
    }
}

/// What the example finds behind any code
pub fn example(slug: String, me: i64, now: i64) -> Gift {
    let used = if slug.starts_with("used") { now - 7_200 } else { 0 };
    Gift { slug, from: 9300, to: me, prize: true, post: 1, months: 6, days: 0, made: now - 86_400, used }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_code_tells_whose_it_is_and_what_for() {
        let info = types::PremiumGiftCodeInfo {
            creator_id: Some(enums::MessageSender::Chat(types::MessageSenderChat { chat_id: -5 })),
            creation_date: 1_700_000_000,
            is_from_giveaway: true,
            giveaway_message_id: 9,
            month_count: 3,
            user_id: 7,
            ..Default::default()
        };
        let gift = Gift::read("abc", info.clone());
        let rows = gift.rows();
        assert_eq!((rows.len(), gift.link().as_str()), (5, "https://t.me/giftcode/abc"));
        assert_eq!((&rows[0].1, &rows[1].1), (&Cell::Peer(-5), &Cell::Peer(7)));
        assert!(matches!(rows[3].1, Cell::Said(_, -5, 9)));
        // Nobody knows who made it: only what it is and since when.
        assert_eq!(Gift::read("abc", types::PremiumGiftCodeInfo { creator_id: None, ..info.clone() }).rows().len(), 2);
        // A prize that nobody has got
        let rows = Gift::read("abc", types::PremiumGiftCodeInfo { user_id: 0, ..info }).rows();
        assert_eq!(rows[1].1, Cell::Text(t("lng_gift_link_label_to_unclaimed").into()));
    }

    #[test]
    fn a_message_tells_where_its_code_is_from() {
        let all = [(true, false), (true, true), (false, false)].map(|from| words("News", from, 6, 0));
        for text in &all {
            assert!(text.contains("News") && text.contains(&lasting(6, 0)) && !text.contains(['{', '*']), "{text}");
        }
        assert!(all[0] != all[1] && all[0] != all[2]);
    }

    #[test]
    fn premium_that_goes_on_is_known_by_its_error() {
        assert_eq!(active_until("PREMIUM_SUB_ACTIVE_UNTIL_1700000000"), Some(1_700_000_000));
        assert_eq!(active_until("PREMIUM_SUB_ACTIVE_UNTIL_"), None);
        assert_eq!(active_until("GIFT_SLUG_EXPIRED"), None);
    }
}
