//! The box behind a card about Premium, stars or Toncoins that were given:
//! GiftCodeBox of gift_premium_box.cpp and the receipt of a gift of stars.

use super::{Page, Told, words};
use crate::{
    kit::{
        emoji,
        lang::{t, tf},
        theme::c,
    },
    stars::{
        ledger::Cell,
        sender_id,
        sheet::{Bill, Paying, centered, title, verdict, Verdict},
    },
    telegram::model::exact,
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{MessageContent, PremiumGiftCodeInfo},
    functions, types,
};

#[derive(Clone)]
pub struct Note {
    pub sticker: Option<types::Sticker>,
    pub title: String,
    pub words: String,
    /// Who has given it to whom
    pub from: i64,
    pub to: i64,
    /// What was given
    pub what: String,
    pub date: i64,
    /// A link that gives Premium to whoever uses it
    pub code: String,
    /// When that was done
    pub used: i64,
    pub link: Link,
}

/// What Telegram has said about the link. It is used only after that, as the
/// message alone tells neither whom it is for nor whether it was used.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Link {
    /// Not yet
    Asked,
    Known,
    /// It did not answer, and may be asked once more.
    Lost,
    /// The user has given it: it is for somebody else.
    Given,
}

/// Whether Telegram does not know such a link, or its time is over. Anything
/// else says nothing about the link itself.
fn expired(error: &types::Error) -> bool {
    matches!(error.message.as_str(), "GIFT_SLUG_EXPIRED" | "GIFT_SLUG_INVALID" | "Invalid gift code specified")
}

impl Rustgram {
    /// «View» under a card that is not about a gift of the shop
    pub(super) fn gift_open_other(
        &mut self,
        told: &Told,
        (date, out): (i64, bool),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use MessageContent::*;
        let Some(card) = words::card(told, out) else { return };
        let (sticker, from, to, what) = match &*told.content {
            MessageGiftedPremium(m) => (&m.sticker, m.gifter_user_id, m.receiver_user_id, words::term(m.month_count, m.day_count)),
            MessagePremiumGiftCode(m) => {
                let from = m.creator_id.as_ref().map_or(0, sender_id);
                (&m.sticker, from, if out { 0 } else { self.me }, words::term(m.month_count, m.day_count))
            }
            MessageGiftedStars(m) => (&m.sticker, m.gifter_user_id, m.receiver_user_id, String::new()),
            MessageGiftedTon(m) => (&m.sticker, m.gifter_user_id, m.receiver_user_id, String::new()),
            _ => return,
        };
        let what = match what.is_empty() {
            true => card.title.clone(),
            false => tf("lng_gift_link_gift_premium", &[("duration", &what)]),
        };
        let code = if let MessagePremiumGiftCode(m) = &*told.content { m.code.clone() } else { String::new() };
        let note = Note {
            sticker: sticker.clone(),
            title: if code.is_empty() { card.title } else { t("lng_gift_link_title").into() },
            words: if code.is_empty() { card.about } else { t("lng_gift_link_about").into() },
            from,
            to,
            what,
            date,
            code,
            used: 0,
            link: if out { Link::Given } else { Link::Asked },
        };
        if let Some(sticker) = sticker {
            self.gift_fetch(sticker, cx);
        }
        self.gift_note_open(note, window, cx);
    }

    /// A link that gives Premium was pressed.
    pub fn gift_open_code(&mut self, code: String, window: &mut Window, cx: &mut Context<Self>) {
        let note = Note {
            sticker: None,
            title: t("lng_gift_link_title").into(),
            words: t("lng_gift_link_about").into(),
            from: 0,
            to: 0,
            what: "Telegram Premium".into(),
            date: 0,
            code,
            used: 0,
            link: Link::Asked,
        };
        self.gift_note_open(note, window, cx);
    }

    /// Opens the box, and asks Telegram about the link in it.
    fn gift_note_open(&mut self, note: Note, window: &mut Window, cx: &mut Context<Self>) {
        let code = note.code.clone();
        let serial = self.gift_open(Page::Note(note), window, cx);
        if !code.is_empty() {
            self.gift_note_ask(serial, code, window, cx);
        }
    }

    fn gift_note_ask(&mut self, serial: u64, code: String, window: &mut Window, cx: &mut Context<Self>) {
        let (client, me) = (self.client(), self.me);
        let Some(Page::Note(note)) = self.gift_page(serial) else { return };
        note.hear(Link::Asked);
        let Some(client) = client else {
            if note.link == Link::Asked {
                (note.link, note.to) = (Link::Known, me);
            }
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::check_premium_gift_code(code, client).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(Page::Note(note)) = this.gift_page(serial) else { return };
                let info = match found {
                    Ok(PremiumGiftCodeInfo::PremiumGiftCodeInfo(info)) => info,
                    Err(error) if expired(&error) => {
                        this.star_close(serial, window, cx);
                        return this.notify_user(t("lng_gift_link_expired").into(), cx);
                    }
                    Err(error) => {
                        note.hear(Link::Lost);
                        return this.star_tell(serial, tf("own_did_not_work", &[("reason", &error.message)]), cx);
                    }
                };
                note.hear(Link::Known);
                note.from = info.creator_id.as_ref().map_or(note.from, sender_id);
                note.to = info.user_id;
                note.date = info.creation_date.into();
                let lasts = words::term(info.month_count, info.day_count);
                note.what = tf("lng_gift_link_gift_premium", &[("duration", &lasts)]);
                if info.use_date > 0 {
                    note.used = info.use_date.into();
                    note.title = t("lng_gift_link_used_title").into();
                    note.words = t("lng_gift_link_used_about").into();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The link is used for the user: applyPremiumGiftCode. It costs nothing,
    /// but nobody else can use it afterwards.
    pub(super) fn gift_note_press(&mut self, serial: u64, note: Note, window: &mut Window, cx: &mut Context<Self>) {
        match note.link {
            Link::Lost => return self.gift_note_ask(serial, note.code, window, cx),
            _ if !note.usable(self.me) => return self.star_close(serial, window, cx),
            _ => {}
        }
        let done = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.star_close(serial, window, cx);
            this.notify_user(t("lng_premium_success").into(), cx);
        };
        let Some(client) = self.client() else { return done(self, window, cx) };
        let Some(paying) = Paying::of(client, format!("gift code {}", note.code)) else {
            return self.star_tell(serial, t("own_star_no_answer").into(), cx);
        };
        let code = note.code.clone();
        let request = async move {
            let _paying = paying;
            // PLACE OF NO RETURN: a gift code is used up
            functions::apply_premium_gift_code(code, client).await
        };
        self.star_wait(serial, request, window, cx, move |this, answer: Result<(), types::Error>, window, cx| match answer {
            Ok(()) => done(this, window, cx),
            Err(error) if verdict(&error, true) == Verdict::Unknown => {
                // Telegram says whether the link was used after all. Until
                // then it cannot be pressed.
                this.star_tell(serial, t("own_gift_unknown").into(), cx);
                this.gift_note_ask(serial, note.code, window, cx);
            }
            Err(error) if expired(&error) => this.star_tell(serial, t("lng_gift_link_expired").into(), cx),
            Err(error) => this.star_tell(serial, tf("own_did_not_work", &[("reason", &error.message)]), cx),
        });
    }

    pub(super) fn gift_note_box(&self, bill: &Bill, note: &Note, cx: &mut Context<Self>) -> Div {
        let mut rows = Vec::new();
        if note.from != 0 {
            rows.push(("lng_gift_link_label_from", Cell::Peer(note.from)));
        }
        if note.to != 0 {
            rows.push(("lng_gift_link_label_to", Cell::Peer(note.to)));
        }
        rows.push(("lng_gift_link_label_gift", Cell::Text(note.what.clone())));
        if note.date > 0 {
            rows.push(("lng_gift_link_label_date", Cell::Text(exact(note.date))));
        }
        let used = (note.used > 0).then(|| {
            let words = tf("lng_gift_link_used_footer", &[("date", &exact(note.used))]);
            centered(words).text_color(c("windowSubTextFg"))
        });
        let picture = note.sticker.as_ref().map(|sticker| self.gift_picture(sticker, 120.));
        self.star_sheet(bill, cx)
            .child(div().mt(px(24.)).flex().justify_center().children(picture))
            .child(title(&note.title))
            .child(centered(emoji::rich(&note.words)))
            .child(self.star_table(bill.serial, rows, cx))
            .children(used)
            .child(match note.link {
                // The button waits for what Telegram says.
                Link::Asked if !note.code.is_empty() => {
                    let waits = div().text_center().text_color(c("windowSubTextFg")).child(t("lng_contacts_loading"));
                    div().px(px(22.)).py(px(16.)).children(self.star_told(bill)).child(waits)
                }
                Link::Lost => self.star_button(bill, t("lng_bot_download_retry"), cx),
                _ => self.star_button(bill, t(if note.usable(self.me) { "lng_gift_link_use" } else { "lng_box_ok" }), cx),
            })
    }
}

impl Note {
    /// A link that the user has given stays one.
    fn hear(&mut self, link: Link) {
        if self.link != Link::Given {
            self.link = link;
        }
    }

    /// Whether the user may still use the link. One that nobody has won is
    /// for everybody.
    fn usable(&self, me: i64) -> bool {
        self.link == Link::Known && !self.code.is_empty() && self.used == 0 && (self.to == me || self.to == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_is_used_only_when_telegram_has_told_about_it() {
        let note = |link, to, used| Note {
            sticker: None,
            title: String::new(),
            words: String::new(),
            from: 2,
            to,
            what: String::new(),
            date: 1_000,
            code: "abc".into(),
            used,
            link,
        };
        assert!(note(Link::Known, 1, 0).usable(1));
        // Nobody has won it.
        assert!(note(Link::Known, 0, 0).usable(1));
        // It is used, or for somebody else.
        assert!(!note(Link::Known, 1, 1_500).usable(1) && !note(Link::Known, 3, 0).usable(1));
        for link in [Link::Asked, Link::Lost, Link::Given] {
            assert!(!note(link, 1, 0).usable(1) && !note(link, 0, 0).usable(1), "{link:?}");
        }
        assert!(!Note { code: String::new(), ..note(Link::Known, 1, 0) }.usable(1));
    }

    #[test]
    fn only_telegram_says_that_a_link_has_expired() {
        let error = |code, message: &str| types::Error { code, message: message.into() };
        assert!(expired(&error(400, "GIFT_SLUG_EXPIRED")) && expired(&error(400, "Invalid gift code specified")));
        assert!(!expired(&error(500, "Request aborted")) && !expired(&error(429, "Too Many Requests: retry after 5")));
    }
}
