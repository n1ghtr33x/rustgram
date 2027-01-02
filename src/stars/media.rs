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
    media::attach::Attachment,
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

/// PreparedList::canChangePrice: whether a price may stand on what is in the
/// box. A GIF is sold only alone, and what goes as a file is never sold.
pub fn sellable(photos: &[Attachment], as_files: bool) -> bool {
    let fits = |photo: &Attachment| !photo.plain && photo.spoken.is_none() && (photos.len() == 1 || !photo.gif());
    !photos.is_empty() && !as_files && photos.iter().all(fits)
}

/// The photos and videos of an album as one post with a price. There is none
/// if something among them cannot be sold: it must not go for nothing.
pub fn pack(contents: Vec<InputMessageContent>, price: i64) -> Option<InputMessageContent> {
    if price <= 0 || contents.is_empty() {
        return None;
    }
    let (mut words, alone) = (None, contents.len() == 1);
    let parts = contents.into_iter().map(|content| match content {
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
        InputMessageContent::InputMessageAnimation(gif) if alone => {
            words = gif.caption;
            Some(types::InputPaidMedia {
                r#type: InputPaidMediaType::Video(types::InputPaidMediaTypeVideo {
                    cover: None,
                    start_timestamp: 0,
                    duration: gif.duration,
                    // The editor of films makes every GIF, with its index first.
                    supports_streaming: true,
                }),
                media: gif.animation,
                thumbnail: gif.thumbnail,
                added_sticker_file_ids: gif.added_sticker_file_ids,
                width: gif.width,
                height: gif.height,
            })
        }
        _ => None,
    });
    let paid_media = parts.collect::<Option<Vec<_>>>()?;
    Some(InputMessageContent::InputMessagePaidMedia(types::InputMessagePaidMedia {
        star_count: price,
        paid_media,
        caption: words,
        show_caption_above_media: false,
        payload: String::new(),
    }))
}

impl Rustgram {
    /// SendFilesBox::canChangePrice: whether what is in the box may be sold here
    fn star_sells_these(&self) -> bool {
        let here = self.selected.is_some_and(|chat| self.stars.sells.contains(&chat) && !self.letters.holds(chat));
        here && self.story.is_none() && self.editing.is_none() && sellable(&self.photos, self.as_files)
    }

    /// Takes the price away as soon as something in the box cannot be sold, and
    /// says so: nothing that had a price goes for nothing unseen. It is called
    /// for every frame, whatever has changed the box, and before the sending.
    /// Returns whether there was a price.
    pub fn star_price_falls(&mut self, cx: &mut Context<Self>) -> bool {
        if self.stars.price == 0 || self.star_sells_these() {
            return false;
        }
        self.stars.price = 0;
        // With the last file the box is gone, and there is nothing to tell.
        if !self.photos.is_empty() {
            self.notify_user(t("own_star_price_off").into(), cx);
        }
        true
    }

    /// In the box with what is about to be sent: how much it costs to see it
    pub fn star_price_row(&self, cx: &mut Context<Self>) -> Option<impl IntoElement + use<>> {
        self.star_sells_these().then_some(())?;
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
    use crate::media::recode::Cut;
    use std::sync::Arc;

    #[test]
    fn an_album_becomes_one_post_with_a_price() {
        let words = |text: &str| Some(types::FormattedText { text: text.into(), entities: Vec::new() });
        let photo = |text| {
            InputMessageContent::InputMessagePhoto(types::InputMessagePhoto { caption: words(text), ..photo_of() })
        };
        let sold = |contents| match pack(contents, 25) {
            Some(InputMessageContent::InputMessagePaidMedia(post)) => Some(post),
            other => {
                assert_eq!(other, None);
                None
            }
        };
        let post = sold(vec![photo("first"), photo("")]).unwrap();
        assert_eq!((post.star_count, post.paid_media.len()), (25, 2));
        assert_eq!(post.caption, words("first"));
        // A GIF is sold as a film, and only alone.
        let gif = || InputMessageContent::InputMessageAnimation(gif_of(words("moves")));
        let post = sold(vec![gif()]).unwrap();
        assert!(matches!(&post.paid_media[0].r#type, InputPaidMediaType::Video(film) if film.duration == 3));
        assert_eq!((post.paid_media.len(), post.caption), (1, words("moves")));
        assert_eq!(sold(vec![photo(""), gif()]), None);
        // What cannot be sold stops the whole post: nothing goes for nothing.
        let file = InputMessageContent::InputMessageDocument(types::InputMessageDocument {
            document: file_of(),
            thumbnail: None,
            disable_content_type_detection: true,
            caption: None,
        });
        assert_eq!(sold(vec![photo(""), file.clone()]), None);
        assert_eq!(sold(vec![file]), None);
        assert_eq!(sold(Vec::new()), None);
        assert_eq!(pack(vec![photo("")], 0), None);
    }

    #[test]
    fn a_price_stands_only_on_what_can_be_sold() {
        let photo = || Attachment { plain: false, ..Attachment::plain("photo.jpg".into()) };
        let gif = || {
            let cut = Cut { gif: true, ..Cut::default() };
            Attachment { cut: Some(Arc::new(("film.mp4".into(), cut))), ..photo() }
        };
        let (file, voice) = (Attachment::plain("list.txt".into()), Attachment { spoken: Some((3, Vec::new())), ..photo() });
        assert!(sellable(&[photo()], false) && sellable(&[photo(), photo()], false) && sellable(&[gif()], false));
        assert!(!sellable(&[], false) && !sellable(&[photo()], true) && !sellable(&[photo(), gif()], false));
        assert!(!sellable(&[photo(), file], false) && !sellable(&[voice], false));
    }

    fn file_of() -> tdlib_rs::enums::InputFile {
        tdlib_rs::enums::InputFile::Id(types::InputFileId { id: 1 })
    }

    fn gif_of(caption: Option<types::FormattedText>) -> types::InputMessageAnimation {
        types::InputMessageAnimation {
            animation: file_of(),
            thumbnail: None,
            added_sticker_file_ids: Vec::new(),
            duration: 3,
            width: 1,
            height: 1,
            caption,
            show_caption_above_media: false,
            has_spoiler: false,
        }
    }

    fn photo_of() -> types::InputMessagePhoto {
        types::InputMessagePhoto {
            photo: file_of(),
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
