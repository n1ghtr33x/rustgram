//! A gift as one of many: GiftButton of info_peer_gifts_common.cpp. The shelf
//! of a profile, the shop, the market and every choice among gifts show these.

use super::{look, view::stickers};
use crate::{
    kit::{emoji, icons::icon, theme::c},
    messages::reactions::pixels,
    stars::amount::grouped,
    ui::{Rustgram, avatar},
};
use gpui::{FontWeight, Hsla, Stateful, div, prelude::*, px};
use tdlib_rs::enums::SentGift;

/// What is shown over and under the picture
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tile {
    /// On the button below, such as a price
    pub words: String,
    /// The ribbon in the corner, and its colour
    pub ribbon: Option<(String, &'static str)>,
    /// Whose picture is in the other corner
    pub face: i64,
    pub hidden: bool,
    pub pinned: bool,
    /// Where one or some of them are chosen
    pub chosen: Option<bool>,
}

/// How many stand in a row, and how wide each is: giftBoxPadding at the sides
/// and giftBoxGiftSkip between them
pub fn grid(width: f32, least: f32) -> (usize, f32) {
    let room = width - 22. + 10.;
    let columns = (room / (least + 10.)).floor().max(1.);
    (columns as usize, (room / columns - 10.).floor())
}

impl Rustgram {
    /// `size` is the whole tile; 108 high ones are small and show no more than
    /// the gift itself and its price.
    pub fn gift_tile(&self, id: impl Into<gpui::ElementId>, gift: &SentGift, tile: &Tile, size: (f32, f32)) -> Stateful<gpui::Div> {
        let unique = match gift {
            SentGift::Upgraded(gift) => Some(&gift.gift),
            SentGift::Regular(_) => None,
        };
        let small = size.1 < 140.;
        let white = gpui::white();
        let side = if small { 76. } else { 88. };
        // giftBoxSmallStickerTop, giftBoxStickerStarTop and StickerUniqueTop;
        // without a button the picture is in the middle.
        let top = match (tile.words.is_empty(), small) {
            (true, _) => (size.1 - side) / 2.,
            (_, true) => 4.,
            (_, false) => 20.,
        };
        let motions = self.motions.of(crate::media::power::STICKERS_CHAT);
        let picture = self.gift_picture(stickers(gift)[0], side);
        let back = unique.map(|gift| {
            look::backdrop(size, 12., &gift.backdrop.colors, &gift.symbol.sticker, (&self.files, &motions), if small { 0.6 } else { 0.8 })
        });
        let (ink, ground): (Hsla, Hsla) = match unique {
            Some(_) => (white, white.opacity(0.2)),
            None => (c("creditsFg"), c("creditsBg3").opacity(0.12)),
        };
        let button = (!tile.words.is_empty()).then(|| {
            div().absolute().left_0().right_0().bottom(px(if small { 6. } else { 12. })).flex().justify_center().child(
                div()
                    .h(px(24.))
                    .px(px(10.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .bg(ground)
                    .text_color(ink)
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(emoji::text(&tile.words)),
            )
        });
        let words = tile.ribbon.clone().or_else(|| unique.map(|gift| (format!("#{}", grouped(gift.number.max(0) as u128)), "")));
        let ribbon = words.map(|(words, color)| {
            let (bands, ink) = match unique {
                Some(gift) if color.is_empty() => {
                    ([gift.backdrop.colors.edge_color, gift.backdrop.colors.symbol_color].map(look::color), white)
                }
                _ => ([c(color); 2], c("windowBg")),
            };
            // ponytail: an average letter is 7.4 wide at the size of messages;
            // the ribbon centres its words, so a little off is not seen.
            let wide = words.chars().count() as f32 * 7.4;
            look::ribbon(&words, wide, bands, ink, true)
        });
        let corner = || div().absolute().left(px(2.)).top(px(2.)).size(px(24.)).rounded_full().flex().items_center().justify_center();
        let mark = match tile.chosen {
            Some(true) => Some(corner().child(crate::groups::manage::mark())),
            Some(false) => Some(corner().border_2().border_color(c("overviewCheckBorder")).bg(c("overviewCheckBg"))),
            None if tile.pinned => {
                let ground = unique.map_or(c("windowActiveTextFg"), |gift| look::color(gift.backdrop.colors.symbol_color));
                Some(corner().bg(ground).child(icon("dialogs_dialogs_pinned", white, pixels())))
            }
            None if tile.face != 0 => {
                let name = self.gift_peer_name(tile.face);
                Some(corner().child(avatar(tile.face, &name, self.star_photo(tile.face).as_ref(), 24.)))
            }
            None => None,
        };
        let hidden = tile.hidden.then(|| {
            let round = div().size(px(32.)).rounded_full().bg(gpui::black().opacity(0.35)).flex().items_center().justify_center();
            div().absolute().left_0().right_0().top(px(top)).h(px(side)).flex().items_center().justify_center().child(
                round.child(icon("chat_mini_gift_hidden", white, pixels())),
            )
        });
        div()
            .id(id)
            .relative()
            .flex_none()
            .w(px(size.0))
            .h(px(size.1))
            .rounded(px(12.)) // giftBoxGiftRadius
            .overflow_hidden()
            .cursor_pointer()
            .bg(c("windowBgOver"))
            .children(back)
            .child(
                div().absolute().left_0().right_0().top(px(top)).flex().justify_center().when(tile.hidden, |el| el.opacity(0.6)).child(picture),
            )
            .children(hidden)
            .children(button)
            .children(ribbon)
            .children(mark)
    }
}

#[cfg(test)]
mod tests {
    use super::grid;

    #[test]
    fn three_of_them_fill_a_row() {
        // boxWideWidth of 364 with 11 at each side and 10 between them
        assert_eq!(grid(364., 100.), (3, 107.));
        assert_eq!(grid(80., 100.), (1, 58.));
    }
}
