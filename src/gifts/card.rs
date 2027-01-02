//! The card of a gift in a chat, under the line that tells of it:
//! history_view_service_box.cpp and history_view_unique_gift.cpp.

use super::{look, words};
use crate::{
    kit::{anim, backdrop::service_bg, emoji, lang::t, theme::c},
    telegram::model::Message,
    ui::{RowContext, measure, picture},
};
use gpui::{AnyElement, Div, FontWeight, Hsla, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{enums::MessageContent, types};

/// msgServiceStarGiftBoxWidth and chatUniqueGiftMaxWidth, the second without
/// the empty room around the frame
const WIDE: f32 = 224.;
const UNIQUE: f32 = 252.;

/// What is shown of a message about a gift besides its words
pub fn card(message: &Message, context: &RowContext, window: &Window) -> Option<AnyElement> {
    let told = message.gift.as_ref()?;
    let texts = words::card(told, message.out)?;
    let wide = |text: &str| measure(text, 4000., FontWeight::SEMIBOLD, window).0;
    let card = match &*told.content {
        MessageContent::MessageUpgradedGift(m) => unique(message, &m.gift, texts, context, wide),
        _ => usual(message, texts, context, wide),
    };
    let (view, id) = (context.view.clone(), message.id);
    Some(
        card.id(("gift-card", id as u64))
            .when(context.chosen.is_none(), |el| {
                el.cursor_pointer().on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| this.gift_open_message(id, window, cx));
                })
            })
            .into_any_element(),
    )
}

/// The button of a card: 30 high, as wide as its words
fn button(key: (&'static str, i64), words: &str, back: Hsla, ink: Hsla) -> Stateful<Div> {
    div()
        .id((key.0, key.1 as u64))
        .relative()
        .flex_none()
        .h(px(30.))
        .px(px(16.))
        .rounded(px(15.))
        .overflow_hidden()
        .bg(back)
        .text_color(ink)
        .font_weight(FontWeight::SEMIBOLD)
        .line_height(px(30.))
        .child(anim::ripple_of("ripple", anim::Shape::Rounded(15.), "msgServiceFg"))
        .child(words.to_string())
}

fn usual(message: &Message, texts: words::Card, context: &RowContext, wide: impl Fn(&str) -> f32) -> Div {
    let big = matches!(
        message.gift.as_ref().map(|told| &*told.content),
        Some(
            MessageContent::MessageGift(_)
                | MessageContent::MessageGiftedTon(_)
                | MessageContent::MessageUpgradedGiftPurchaseOffer(_)
        )
    );
    // msgServiceStarGiftStickerTop and Size, msgServiceGiftBoxStickerTop and Size
    let (top, side) = if big { (24., 100.) } else { (-19., 140.) };
    let fg = c("msgServiceFg");
    let back = service_bg();
    div()
        .relative()
        .w(px(WIDE))
        .rounded(px(20.))
        .bg(back)
        .text_color(fg)
        .flex()
        .flex_col()
        .items_center()
        .pb(px(20.))
        .child(div().mt(px(top)).size(px(side)).children(
            message.media.as_ref().map(|media| picture(message.id, media, context, (side, side), [0.; 4])),
        ))
        .child(
            div()
                .mt(px(24.)) // msgServiceGiftBoxTitlePadding
                .px(px(11.))
                .text_center()
                .text_size(px(15.))
                .line_height(px(20.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(emoji::text(&texts.title)),
        )
        .when(!texts.about.is_empty(), |el| {
            el.child(
                div().w_full().mt(px(7.)).px(px(11.)).text_center().line_height(px(19.)).child(emoji::rich(&texts.about)),
            )
        })
        .child(div().mt(px(10.)).flex().gap(px(8.)).children(match texts.asks && context.chosen.is_none() {
            false => vec![button(("gift-view", message.id), texts.button, back, fg)],
            true => [(false, "lng_action_gift_offer_decline"), (true, "lng_action_gift_offer_accept")]
                .map(|(accept, words)| {
                    let (view, id) = (context.view.clone(), message.id);
                    // Two of them on one card need names of their own.
                    button((if accept { "gift-accept" } else { "gift-decline" }, id), t(words), back, fg).on_click(
                        move |_, window, cx| {
                            cx.stop_propagation();
                            let _ = view.update(cx, |this, cx| this.gift_answer(id, accept, window, cx));
                        },
                    )
                })
                .into(),
        }))
        // Only the ribbon is cut by the corner: a sticker may stand out.
        .children(texts.ribbon.map(|words| {
            let corner = div().absolute().right_0().top_0().size_full().rounded(px(20.)).overflow_hidden();
            corner.child(look::ribbon(&words, wide(&words), [back; 2], fg, false))
        }))
}

fn unique(
    message: &Message,
    gift: &types::UpgradedGift,
    texts: words::Card,
    context: &RowContext,
    wide: impl Fn(&str) -> f32,
) -> Div {
    let colors = &gift.backdrop.colors;
    let (ink, white) = (look::color(colors.text_color), gpui::white());
    let small = |el: Div| el.text_size(px(12.)).line_height(px(16.));
    let rows = attributes(gift).map(|(label, name, _)| {
        small(div())
            .w_full()
            .flex()
            .gap(px(9.)) // chatUniqueTableSkip
            .child(div().w(px(94.)).text_right().truncate().text_color(ink).child(label))
            .child(div().flex_1().truncate().text_color(white).font_weight(FontWeight::SEMIBOLD).child(name.to_string()))
    });
    // The frame, the margins of the stickers, the words and the button: its
    // height is needed for the gradient, which is drawn as a picture.
    let height = 30. + 96. + 9. + 8. + 20. + 2. + 16. + 7. + 2. + 3. * 18. + 7. + 5. + 30. + 16.;
    let signs = (&context.files, &context.motions);
    let burnt = gpui::rgb(0xd03a3b).into(); // BurnedBadgeBg
    let bands = match gift.is_burned {
        true => [burnt; 2],
        false => [colors.edge_color, colors.symbol_color].map(look::color),
    };
    let body = div()
        .relative()
        .w(px(UNIQUE))
        .h(px(height))
        .flex()
        .flex_col()
        .items_center()
        .child(look::backdrop((UNIQUE, height), 14., colors, &gift.symbol.sticker, signs, 1.))
        .child(div().relative().mt(px(30.)).size(px(96.)).children(
            message.media.as_ref().map(|media| picture(message.id, media, context, (96., 96.), [0.; 4])),
        ))
        .child(
            div()
                .relative()
                .mt(px(17.))
                .text_size(px(15.))
                .line_height(px(20.))
                .text_color(white)
                .font_weight(FontWeight::SEMIBOLD)
                .child(emoji::text(&texts.title)),
        )
        .child(
            small(div()).relative().mt(px(2.)).text_color(ink).font_weight(FontWeight::SEMIBOLD).child(texts.about.clone()),
        )
        .child(div().relative().w_full().mt(px(9.)).flex().flex_col().gap(px(2.)).children(rows))
        .child(div().relative().mt(px(12.)).child(button(
            ("gift-view", message.id),
            texts.button,
            look::color(colors.symbol_color).opacity(0.75),
            white,
        )))
        .children(texts.ribbon.map(|words| {
            let ink = if gift.is_burned { white } else { ink };
            div()
                .absolute()
                .right_0()
                .top_0()
                .size_full()
                .rounded(px(14.))
                .overflow_hidden()
                .child(look::ribbon(&words, wide(&words), bands, ink, false))
        }));
    // chatUniqueGiftBorder
    div().p(px(4.)).rounded(px(18.)).bg(service_bg()).child(body)
}

/// The model, the symbol and the backdrop: their names, and how rare they are
pub fn attributes(gift: &types::UpgradedGift) -> [(&'static str, &str, &tdlib_rs::enums::UpgradedGiftAttributeRarity); 3] {
    [
        (t("lng_gift_unique_model"), &gift.model.name, &gift.model.rarity),
        (t("lng_gift_unique_backdrop"), &gift.backdrop.name, &gift.backdrop.rarity),
        (t("lng_gift_unique_symbol"), &gift.symbol.name, &gift.symbol.rarity),
    ]
}
