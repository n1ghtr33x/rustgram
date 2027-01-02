//! What a suggested message says over itself: GenerateSuggestRequestMedia.

use super::{Offer, Price, time_words};
use crate::{
    kit::{emoji, lang::{t, tf}, theme::c},
    telegram::model::Message,
    ui::RowContext,
};
use gpui::{Div, FontWeight, div, prelude::*, px};

/// kFadedOpacity
const FADED: f32 = 0.85;

fn heading(message: &Message, offer: &Offer) -> String {
    let key = match offer.news {
        None if message.out => return t("lng_suggest_action_your").into(),
        None => "lng_suggest_action_his",
        Some(news) if news.words => "lng_suggest_change_content",
        Some(news) if news.price && news.time => "lng_suggest_change_price_time",
        Some(news) if news.price => "lng_suggest_change_price",
        Some(_) => "lng_suggest_change_time",
    };
    tf(key, &[("from", &message.sender)])
}

pub fn plate(message: &Message, offer: &Offer, context: &RowContext) -> Div {
    let news = offer.news.unwrap_or_default();
    let price = match offer.terms.price {
        Price::Free => t("lng_suggest_action_price_free").into(),
        price => price.say("lng_suggest_stars_amount", "lng_suggest_ton_amount", &[]),
    };
    let rows = [
        (if news.price { "lng_suggest_change_price_label" } else { "lng_suggest_action_price_label" }, price),
        (if news.time { "lng_suggest_change_time_label" } else { "lng_suggest_action_time_label" }, time_words(offer.terms.at)),
    ];
    let names = rows.iter().map(|(name, _)| div().text_color(c("msgServiceFg").opacity(FADED)).child(t(name)));
    let values = rows.iter().map(|(_, value)| div().font_weight(FontWeight::SEMIBOLD).child(value.clone()));
    let plate = div()
        .w(px(236.)) // chatSuggestWidth
        .px(px(16.))
        .py(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .rounded(px(16.))
        .bg(crate::kit::backdrop::service_bg())
        .text_color(c("msgServiceFg"))
        .child(div().text_center().child(emoji::text(&heading(message, offer))))
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(div().flex().flex_col().gap(px(4.)).items_end().children(names))
                .child(div().flex_1().min_w_0().flex().flex_col().gap(px(4.)).children(values)),
        )
        .when(news.words, |el| {
            el.child(div().text_center().text_color(c("msgServiceFg").opacity(FADED)).child(t("lng_suggest_change_text_label")))
        });
    let side = if context.wide { context.width - crate::ui::WIDE_LINE } else { 0. };
    div().w_full().pr(px(side.max(0.))).pt(px(6.)).pb(px(2.)).flex().justify_center().child(plate)
}
