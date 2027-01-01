//! Posts whose photos and videos cost stars, before and after they are bought.
//! history_view_media.cpp, history_view_media_grouped.cpp

use super::{STAR, amount::grouped};
use crate::{
    kit::{
        emoji,
        lang::{t, tf},
        theme::c,
    },
    media::viewer::Shot,
    telegram::{
        model::{Button, ButtonLook, Media, MediaKind, Message, Press},
        td::{blurred, photo_media, video_media},
    },
    ui::{RowContext, Rustgram},
};
use gpui::{App, ClickEvent, Context, Div, MouseButton, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{enums::PaidMedia, types};

/// What a post with a price has in it
#[derive(Clone, Debug)]
pub struct Paid {
    pub price: i64,
    pub parts: Vec<Media>,
    /// Everything can be seen: it was bought, or the user sells it.
    pub open: bool,
}

fn part(media: &PaidMedia) -> Option<(Media, Vec<&types::File>)> {
    match media {
        PaidMedia::Photo(photo) => {
            let (media, file) = photo_media(&photo.photo.sizes, &photo.photo.minithumbnail)?;
            Some((media, vec![file]))
        }
        PaidMedia::Video(video) => {
            let (media, files) = video_media(&video.video);
            let cover = video.cover.as_ref().and_then(|cover| photo_media(&cover.sizes, &cover.minithumbnail));
            Some(match cover {
                Some((cover, file)) => (Media { kind: media.kind, label: media.label, clip: media.clip, ..cover }, vec![file]),
                None => (media, files),
            })
        }
        // Until it is paid for there is only a blurred picture.
        PaidMedia::Preview(hidden) => {
            let media = Media {
                kind: MediaKind::Photo,
                label: t("own_paid_post").into(),
                file: 0,
                full: 0,
                thumb: 0,
                motion: None,
                clip: None,
                width: hidden.width.max(1) as f32,
                height: hidden.height.max(1) as f32,
                preview: blurred(&hidden.minithumbnail),
                veiled: true,
            };
            Some((media, Vec::new()))
        }
        PaidMedia::Unsupported => None,
    }
}

impl Paid {
    pub fn read(post: &types::MessagePaidMedia) -> Self {
        let open = !post.media.iter().any(|media| matches!(media, PaidMedia::Preview(_)));
        let parts = post.media.iter().filter_map(part).map(|(media, _)| media).collect();
        Self { price: post.star_count, parts, open }
    }

    /// The parts as pictures of an album, unless there is only one. Their
    /// numbers belong to no message.
    pub fn album(&self, whole: &Message) -> Vec<Message> {
        if self.parts.len() < 2 {
            return Vec::new();
        }
        let made = |(at, media): (usize, &Media)| Message {
            id: number(whole.id, at),
            media: Some(media.clone()),
            kept: whole.kept,
            ..Message::default()
        };
        self.parts.iter().enumerate().map(made).collect()
    }
}

/// The first one is known to the viewer as the message itself. An album has
/// ten at most.
fn number(message: i64, at: usize) -> i64 {
    if at == 0 { message } else { -(message.abs().wrapping_mul(16) + at as i64) }
}

/// All the files that can be shown at once
pub fn first(post: &types::MessagePaidMedia) -> Option<(Media, Vec<&types::File>)> {
    let parts: Vec<_> = post.media.iter().filter_map(part).collect();
    let media = parts.first()?.0.clone();
    Some((media, parts.into_iter().flat_map(|(_, files)| files).collect()))
}

/// What lies over one picture of a post and hears the clicks: before it is
/// paid for they ask the price, and then they open the picture.
pub fn cover(whole: &Message, part: i64, context: &RowContext) -> Option<Stateful<Div>> {
    let paid = whole.paid.as_ref()?;
    // One that is open is an ordinary photo or video.
    if paid.open && paid.parts.len() < 2 {
        return None;
    }
    let (chat, message) = (context.chat, whole.id);
    let (view, menu, whole) = (context.view.clone(), context.view.clone(), whole.clone());
    let open = paid.open;
    Some(
        div()
            .id(("star-part", part as u64))
            .absolute()
            .inset_0()
            .block_mouse_except_scroll()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Right, move |event, _, cx: &mut App| {
                cx.stop_propagation();
                let _ = menu.update(cx, |this, cx| this.open_menu(event.position, whole.clone(), None, cx));
            })
            .on_click(move |_: &ClickEvent, window, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |this, cx| match open {
                    true => this.star_view(chat, message, part, window, cx),
                    false => this.open_bill(chat, message, window, cx),
                });
            }),
    )
}

/// The price: in the middle while it is asked, and in the corner afterwards
/// (drawPurchasedTag)
pub fn price_tag(message: &Message) -> Option<Div> {
    let paid = message.paid.as_ref()?;
    let price = format!("{STAR} {}", grouped(paid.price.unsigned_abs().into()));
    let tag = |text: String| {
        div().rounded_full().bg(c("msgDateImgBg")).text_color(c("msgDateImgFg")).child(emoji::text(&text))
    };
    Some(match paid.open {
        true => div().absolute().right(px(6.)).top(px(6.)).child(tag(price).px(px(7.)).text_size(px(12.))),
        false => div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .child(tag(tf("lng_paid_price", &[("price", &price)])).px(px(14.)).py(px(6.)).text_size(px(14.))),
    })
}

/// The last line of an invoice: Invoice::fillFromData
pub fn invoice_state(invoice: &types::MessageInvoice) -> String {
    let (paid, test) = (invoice.receipt_message_id != 0, invoice.is_test);
    let price = crate::bots::pay::price(invoice.total_amount, &invoice.currency);
    let label = match (paid, test) {
        // The price in stars is on the button.
        (false, false) if invoice.currency == "XTR" => return String::new(),
        (false, false) => "lng_payments_invoice_label",
        (false, true) => "lng_payments_invoice_label_test",
        (true, false) => "lng_payments_receipt_label",
        (true, true) => "lng_payments_receipt_label_test",
    };
    format!("{price} {}", t(label).to_uppercase())
}

/// What was paid for has a button to look at the receipt.
pub fn name_receipt(invoice: &types::MessageInvoice, buttons: &mut Vec<Vec<Button>>) {
    if invoice.receipt_message_id == 0 {
        return;
    }
    let text = t("lng_payments_receipt_button");
    match buttons.iter_mut().flatten().find(|button| button.press == Press::Buy) {
        Some(button) => button.text = text.into(),
        None => buttons.push(vec![Button { text: text.into(), look: ButtonLook::Usual, press: Press::Buy }]),
    }
}

impl Rustgram {
    /// Shows a part of a post that was bought.
    fn star_view(&mut self, chat: i64, message: i64, part: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(found) = self.message_mut(chat, message).map(|found| found.clone()) else { return };
        let Some(paid) = &found.paid else { return };
        let shot = |(at, media): (usize, &Media)| Shot {
            chat,
            message: number(message, at),
            title: found.sender.clone(),
            date: found.date,
            caption: found.text.clone(),
            media: media.clone(),
            // What may not be copied may not be saved here either.
            vanishes: found.kept,
        };
        let shots = paid.parts.iter().enumerate().map(shot).collect();
        self.view(shots, part, window, cx);
    }

    /// What was just sent in a made-up chat becomes one post with its price.
    pub fn star_demo_sold(&mut self, chat: i64, from: usize) {
        let price = std::mem::take(&mut self.stars.price);
        let Some(chat) = self.chat_mut(chat).filter(|chat| price > 0 && chat.messages.len() > from) else { return };
        let mut sent = chat.messages.split_off(from).into_iter();
        let Some(mut post) = sent.next() else { return };
        let parts = post.media.iter().cloned().chain(sent.filter_map(|message| message.media)).collect();
        (post.paid, post.album) = (Some(Paid { price, parts, open: true }), 0);
        chat.messages.push(post);
        chat.last = chat.messages.last().cloned();
    }

    /// The made-up post was paid for.
    pub fn star_demo_opened(&mut self, chat: i64, message: i64) {
        let Some(found) = self.message_mut(chat, message) else { return };
        if let Some(paid) = &mut found.paid {
            paid.open = true;
            for media in &mut paid.parts {
                (media.file, media.full, media.thumb) = (media.thumb, media.thumb, media.thumb);
                media.veiled = false;
            }
            found.media = paid.parts.first().cloned();
        }
        self.refresh();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invoice_says_what_it_is() {
        let mut invoice = types::MessageInvoice { currency: "USD".into(), total_amount: 500, ..Default::default() };
        let mut buttons = Vec::new();
        name_receipt(&invoice, &mut buttons);
        assert!(invoice_state(&invoice).ends_with(&t("lng_payments_invoice_label").to_uppercase()) && buttons.is_empty());
        invoice.receipt_message_id = 5;
        name_receipt(&invoice, &mut buttons);
        assert_eq!((buttons.len(), &buttons[0][0].press), (1, &Press::Buy));
        assert!(invoice_state(&invoice).contains(&t("lng_payments_receipt_label").to_uppercase()));
        (invoice.receipt_message_id, invoice.currency) = (0, "XTR".into());
        assert_eq!(invoice_state(&invoice), "");
    }

    #[test]
    fn parts_have_numbers_of_their_own() {
        let all: Vec<_> = (0..10).map(|at| number(5 << 20, at)).chain((1..10).map(|at| number(6 << 20, at))).collect();
        let mut apart = all.clone();
        apart.sort_unstable();
        apart.dedup();
        assert_eq!((apart.len(), all[0]), (all.len(), 5 << 20));
        assert!(all[1..].iter().all(|id| *id < 0));
    }
}
