//! The box behind a card about Premium, stars or Toncoins that were given: a
//! receipt with nothing to pay or to use.

use super::{Page, Told, words};
use crate::{
    kit::{
        emoji,
        lang::{t, tf},
    },
    stars::{
        ledger::Cell,
        sender_id,
        sheet::{Bill, centered, title},
    },
    telegram::model::exact,
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{enums::MessageContent, types};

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
        // A link that gives Premium has the box of Premium, which asks about it.
        if let (MessagePremiumGiftCode(m), false) = (&*told.content, out) {
            return self.premium_code(m.code.clone(), window, cx);
        }
        let Some(card) = words::card(told, out) else { return };
        let (sticker, from, to, what) = match &*told.content {
            MessageGiftedPremium(m) => (&m.sticker, m.gifter_user_id, m.receiver_user_id, words::term(m.month_count, m.day_count)),
            MessagePremiumGiftCode(m) => {
                (&m.sticker, m.creator_id.as_ref().map_or(0, sender_id), 0, words::term(m.month_count, m.day_count))
            }
            MessageGiftedStars(m) => (&m.sticker, m.gifter_user_id, m.receiver_user_id, String::new()),
            MessageGiftedTon(m) => (&m.sticker, m.gifter_user_id, m.receiver_user_id, String::new()),
            _ => return,
        };
        let what = match what.is_empty() {
            true => card.title.clone(),
            false => tf("lng_gift_link_gift_premium", &[("duration", &what)]),
        };
        // Whoever has given a link with Premium sees what it was.
        let (title, words) = match &*told.content {
            MessagePremiumGiftCode(_) => (what.clone(), t("lng_action_gift_premium_about").into()),
            _ => (card.title, card.about),
        };
        let note = Note { sticker: sticker.clone(), title, words, from, to, what, date };
        if let Some(sticker) = sticker {
            self.gift_fetch(sticker, cx);
        }
        self.gift_open(Page::Note(note), window, cx);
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
        let picture = note.sticker.as_ref().map(|sticker| self.gift_picture(sticker, 120.));
        self.star_sheet(bill, cx)
            .child(div().mt(px(24.)).flex().justify_center().children(picture))
            .child(title(&note.title))
            .child(centered(emoji::rich(&note.words)))
            .child(self.star_table(bill.serial, rows, cx))
            .child(self.star_button(bill, t("lng_box_ok"), cx))
    }
}
