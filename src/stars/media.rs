//! Photos and videos that cost stars: how a question names them, and the price
//! of those that the user sends. boxes/send_files_box.cpp EditPriceBox

use super::{
    STAR,
    amount::typed,
    sheet::{Bill, Page},
};
use crate::{
    kit::{
        emoji,
        field::field,
        input::TextInput,
        lang::{t, tf, tn},
        theme::c,
    },
    settings::window::{head, note_link, plain_row},
    ui::Rustgram,
};
use gpui::{ClickEvent, Context, Div, Entity, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{InputMessageContent, InputPaidMediaType, PaidMedia},
    types,
};

/// stars_paid_post_amount_max; TDLib says no to what is over its own limit.
const MOST: i64 = 10_000;

/// «2 photos and a video»
pub fn media_words(media: &[PaidMedia]) -> String {
    let films = media.iter().filter(|media| match media {
        PaidMedia::Video(_) => true,
        PaidMedia::Preview(hidden) => hidden.duration > 0,
        _ => false,
    });
    let films = films.count();
    counted(media.len() - films, films)
}

fn counted(photos: usize, films: usize) -> String {
    let words = |count: usize, one: &'static str, many: &str| match count {
        1 => t(one).to_string(),
        count => tn(many, count as i64, &[]),
    };
    let photo = words(photos, "lng_credits_box_out_photo", "lng_credits_box_out_photos");
    let video = words(films, "lng_credits_box_out_video", "lng_credits_box_out_videos");
    match (photos, films) {
        (_, 0) => photo,
        (0, _) => video,
        _ => tf("lng_credits_box_out_both", &[("photo", &photo), ("video", &video)]),
    }
}

/// The photos and videos of an album as one post with a price
pub fn pack(contents: Vec<InputMessageContent>, price: i64) -> Vec<InputMessageContent> {
    let fits = |content: &InputMessageContent| {
        matches!(content, InputMessageContent::InputMessagePhoto(_) | InputMessageContent::InputMessageVideo(_))
    };
    if price <= 0 || contents.is_empty() || !contents.iter().all(fits) {
        return contents;
    }
    let mut words = None;
    let parts = contents.into_iter().filter_map(|content| match content {
        InputMessageContent::InputMessagePhoto(photo) => {
            words = words.take().or(photo.caption);
            Some(types::InputPaidMedia {
                r#type: InputPaidMediaType::Photo,
                media: photo.photo,
                thumbnail: photo.thumbnail,
                added_sticker_file_ids: photo.added_sticker_file_ids,
                width: photo.width,
                height: photo.height,
            })
        }
        InputMessageContent::InputMessageVideo(video) => {
            words = words.take().or(video.caption);
            Some(types::InputPaidMedia {
                r#type: InputPaidMediaType::Video(types::InputPaidMediaTypeVideo {
                    cover: video.cover,
                    start_timestamp: video.start_timestamp,
                    duration: video.duration,
                    supports_streaming: video.supports_streaming,
                }),
                media: video.video,
                thumbnail: video.thumbnail,
                added_sticker_file_ids: video.added_sticker_file_ids,
                width: video.width,
                height: video.height,
            })
        }
        _ => None,
    });
    let paid_media = parts.collect();
    vec![InputMessageContent::InputMessagePaidMedia(types::InputMessagePaidMedia {
        star_count: price,
        paid_media,
        caption: words,
        show_caption_above_media: false,
        payload: String::new(),
    })]
}

impl Rustgram {
    /// In the box with what is about to be sent: how much it costs to see it
    pub fn star_price_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        let chat = self.selected.filter(|chat| self.stars.sells.contains(chat))?;
        let fits = |photo: &crate::media::attach::Attachment| !photo.plain && photo.spoken.is_none();
        let other = self.story.is_some() || self.editing.is_some();
        if self.as_files || other || !self.photos.iter().all(fits) || self.letters.holds(chat) {
            return None;
        }
        let price = self.stars.price;
        let (words, value) = match price {
            0 => ("lng_context_make_paid", String::new()),
            price => ("lng_context_change_price", tf("lng_paid_price", &[("price", &format!("{STAR} {price}"))])),
        };
        let row = plain_row("star-price").mt(px(8.)).px(px(28.)).text_color(c("lightButtonFg"));
        Some(row.child(t(words)).child(emoji::text(&value)).on_click(cx.listener(move |this, _, window, cx| {
            let text = if price > 0 { price.to_string() } else { String::new() };
            let field = this.box_field(t("lng_paid_cost_placeholder"), &text, window, cx);
            this.star_open(Page::Price(field), window, cx);
        })))
    }

    /// Puts the price that was typed on what is about to be sent. An empty
    /// field takes it away.
    pub fn star_set_price(
        &mut self,
        serial: u64,
        field: Entity<TextInput>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = field.read(cx).text().trim().to_string();
        match typed(&text).or(text.is_empty().then_some(0)).filter(|price| *price <= MOST) {
            Some(price) => {
                self.stars.price = price;
                self.star_close(serial, window, cx);
            }
            None => self.star_tell(serial, t("own_star_bad_amount").into(), cx),
        }
    }

    /// EditPriceBox
    pub fn price_box(&self, bill: &Bill, input: &Entity<TextInput>, cx: &mut Context<Self>) -> Div {
        let link = t("lng_paid_about_link");
        let press = cx.listener(|this, _: &ClickEvent, _, cx| this.open_address(t("lng_paid_about_link_url"), cx));
        self.star_plain(bill, t("lng_paid_title"), cx)
            .child(head(t("lng_paid_enter_cost")))
            .child(div().px(px(24.)).child(field(input)))
            .child(note_link("star-price-about", tf("lng_paid_about", &[("link", link)]), link, press))
            .child(self.star_button(bill, t("lng_settings_save"), cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_album_becomes_one_post_with_a_price() {
        let words = |text: &str| Some(types::FormattedText { text: text.into(), entities: Vec::new() });
        let photo = |text| {
            InputMessageContent::InputMessagePhoto(types::InputMessagePhoto { caption: words(text), ..photo_of() })
        };
        let made = pack(vec![photo("first"), photo("")], 25);
        let [InputMessageContent::InputMessagePaidMedia(post)] = &made[..] else { panic!("{made:?}") };
        assert_eq!((post.star_count, post.paid_media.len()), (25, 2));
        assert_eq!(post.caption, words("first"));
        // Without a price nothing changes.
        assert_eq!(pack(vec![photo("first"), photo("")], 0).len(), 2);
    }

    fn photo_of() -> types::InputMessagePhoto {
        types::InputMessagePhoto {
            photo: tdlib_rs::enums::InputFile::Id(types::InputFileId { id: 1 }),
            thumbnail: None,
            added_sticker_file_ids: Vec::new(),
            width: 1,
            height: 1,
            caption: None,
            show_caption_above_media: false,
            self_destruct_type: None,
            has_spoiler: false,
        }
    }
}
