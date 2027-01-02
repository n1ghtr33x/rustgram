//! A photo that is made of an emoji or a sticker over colours:
//! info_userpic_emoji_builder_widget.cpp of Telegram Desktop. Telegram is told
//! the sticker and the colours, and it plays there.

use super::{
    custom::{custom_cell, thing_picture},
    panel::{EMOJI_COLUMNS, STICKER_COLUMNS, StickerRow, header},
    panel_find::{made_up_custom, want},
};
use crate::{
    chats::wall::filled,
    kit::{
        backdrop::{Paper, gradient},
        boxes::Dialog,
        icons::icon,
        lang::t,
        theme::c,
    },
    media::{
        attach::{self, outgoing},
        motion::opaque_bgra,
        power::EMOJI_PANEL,
    },
    people::face::{Photo, SIDE, Whose},
    telegram::{model::StickerItem, td::sticker_items},
    ui::{Rustgram, key_stop},
};
use anyhow::Result;
use gpui::{Context, Div, ListAlignment, ListState, RenderImage, Stateful, Window, div, img, list, prelude::*, px};
use image::{DynamicImage, RgbaImage, imageops};
use std::{path::PathBuf, sync::Arc};
use tdlib_rs::{
    enums::{ChatPhotoStickerType, StickerSet, Stickers},
    functions, types,
};

/// PaletteGradients, each turned by 180 degrees as there
const PALETTE: [[u32; 4]; 7] = [
    [0x4d8dff, 0x2bbfff, 0x20e2cd, 0x0ee1f1],
    [0x5eb6fb, 0x1fceeb, 0x45f7b7, 0x1ff1d9],
    [0x09d260, 0x5edc40, 0xc1e526, 0x80df2b],
    [0xf5694e, 0xf5772c, 0xffd412, 0xffa743],
    [0xf64884, 0xef5b41, 0xf6a730, 0xff7742],
    [0xf94ba0, 0xfb5c80, 0xffb23a, 0xfe7e62],
    [0x837cff, 0xb063ff, 0xff72a9, 0xe269ff],
];
/// The circle after them has the colours of the user
const OWN: usize = PALETTE.len();
/// kMaxColors
pub const MOST: usize = 4;
/// infoDesiredWidth, which is the width of the layer
pub const WIDTH: f32 = 392.;
/// userpicBuilderEmojiBubblePaletteWidth without userpicBuilderEmojiBubblePadding
const BUBBLE: f32 = 346.;
/// userpicBuilderEmojiSelectorMinHeight, settingsInfoPhotoSize and userpicBuilderEmojiAccentColorSize
const LIST: f32 = 216.;
const PHOTO: f32 = 100.;
const CIRCLE: f32 = 30.;

/// The box where such a photo is made
pub struct Maker {
    whose: Whose,
    chosen: Option<StickerItem>,
    /// Which of the circles is chosen
    color: usize,
    own: Vec<u32>,
    /// The colours of each circle as a picture, the own ones at the end
    pictures: Vec<Arc<RenderImage>>,
    /// Stickers are to be chosen from, and not emoji.
    stickers: bool,
    list: ListState,
    busy: bool,
}

impl Maker {
    fn colors(&self) -> &[u32] {
        PALETTE.get(self.color).map_or(&self.own, |colors| colors)
    }
}

/// Colours as the window shows them
pub fn swatch(colors: &[u32]) -> Arc<RenderImage> {
    let small = gradient(colors, 128);
    opaque_bgra(RgbaImage::from_fn(small.width(), small.height(), |x, y| {
        let [r, g, b] = small.get_pixel(x, y).0;
        image::Rgba([b, g, r, 255])
    }))
}

/// The same photo as a picture, for where Telegram does not draw it: the
/// sticker takes as much of it as in PreviewPainter.
fn bake(colors: &[u32], sticker: Option<PathBuf>) -> Result<PathBuf> {
    let mut photo = DynamicImage::from(gradient(colors, SIDE)).into_rgba8();
    if let Some(path) = sticker {
        let inner = (SIDE as f32 / std::f32::consts::SQRT_2).round() as u32;
        let sticker = image::open(path)?.resize(inner, inner, imageops::FilterType::Triangle).into_rgba8();
        let middle = |side: u32| i64::from((SIDE - side) / 2);
        let (left, top) = (middle(sticker.width()), middle(sticker.height()));
        imageops::overlay(&mut photo, &sticker, left, top);
    }
    attach::store(&DynamicImage::from(photo).into_rgb8(), &outgoing())
}

/// How Telegram is told about the photo
async fn markup(item: &StickerItem, colors: &[u32], client: i32) -> Result<types::ChatPhotoSticker, types::Error> {
    let kind = if item.custom != 0 {
        ChatPhotoStickerType::CustomEmoji(types::ChatPhotoStickerTypeCustomEmoji { custom_emoji_id: item.custom })
    } else {
        let StickerSet::StickerSet(set) = functions::get_sticker_set(item.set, client).await?;
        let found = set.stickers.iter().find(|sticker| sticker.sticker.id == item.file);
        let lost = || types::Error { code: 404, message: t("own_the_file_was_not").into() };
        ChatPhotoStickerType::RegularOrMask(types::ChatPhotoStickerTypeRegularOrMask {
            sticker_set_id: item.set,
            sticker_id: found.ok_or_else(lost)?.id,
        })
    };
    // The angle of two colours is not taken here.
    let fill = filled(&Paper { colors: colors.to_vec(), ..Paper::default() });
    Ok(types::ChatPhotoSticker { r#type: kind, background_fill: fill })
}

impl Rustgram {
    /// Loads what Telegram offers for the photos of people or of groups.
    pub fn face_offers(&mut self, group: bool, cx: &mut Context<Self>) {
        let at = usize::from(group);
        if self.faces.offered[at].is_some() {
            return;
        }
        let Some(client) = self.client() else {
            self.faces.offered[at] = Some(made_up_custom().into_iter().cycle().take(12).collect());
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = match group {
                true => functions::get_default_chat_photo_custom_emoji_stickers(client).await,
                false => functions::get_default_profile_photo_custom_emoji_stickers(client).await,
            };
            // Without an answer it is asked for the next time.
            let Ok(Stickers::Stickers(found)) = found else { return };
            let items = sticker_items(&found.stickers);
            let _ = this.update(cx, |this, cx| {
                // The first of them is there from the start.
                if let Some(maker) = this.faces.maker.as_mut().filter(|maker| maker.chosen.is_none()) {
                    maker.chosen = items.first().cloned();
                }
                this.faces.offered[at] = Some(items);
                cx.notify();
            });
        })
        .detach();
    }

    /// ShowLayer: the box opens with one of the emoji that are offered.
    pub fn face_make(&mut self, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        let group = whose.group || whose.making;
        self.face_offers(group, cx);
        self.panel_load(cx);
        let chosen = self.faces.offered[usize::from(group)].as_ref().and_then(|items| items.first().cloned());
        // The last one stays until now: its box fades away with what is in it.
        for picture in self.faces.maker.take().into_iter().flat_map(|maker| maker.pictures) {
            cx.drop_image(picture, None);
        }
        self.faces.maker = Some(Maker {
            whose,
            chosen,
            // Another one every time, as there
            color: crate::telegram::model::now() as usize % PALETTE.len(),
            own: Vec::new(),
            pictures: PALETTE.iter().map(|colors| swatch(colors)).collect(),
            stickers: false,
            list: ListState::new(0, ListAlignment::Top, px(200.)),
            busy: false,
        });
        self.ask(Dialog::FaceMaker, window, cx);
    }

    /// The colours of the user are mixed, and chosen with that.
    pub fn face_mixed(&mut self, colors: Vec<u32>, cx: &mut Context<Self>) {
        let Some(maker) = &mut self.faces.maker else { return };
        let old = maker.pictures.get(OWN).cloned();
        maker.pictures.truncate(OWN);
        maker.pictures.push(swatch(&colors));
        (maker.own, maker.color) = (colors, OWN);
        if let Some(old) = old {
            cx.drop_image(old, None);
        }
        cx.notify();
    }

    /// The button of the box: the photo is set, or the person is asked to.
    pub fn face_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(maker) = self.faces.maker.as_mut().filter(|maker| !maker.busy) else { return };
        maker.busy = true;
        let (whose, item, colors) = (maker.whose, maker.chosen.clone(), maker.colors().to_vec());
        let still = item.as_ref().and_then(|item| self.files.get(&item.thumbnail)).cloned();
        let work = cx.background_executor().spawn({
            let colors = colors.clone();
            // A sticker that the decoder does not know leaves the colours.
            async move { bake(&colors, still).or_else(|_| bake(&colors, None)) }
        });
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let path = work.await.map_err(|error| format!("{error:#}"));
            let sticker = match (&item, client) {
                (Some(item), Some(client)) => markup(item, &colors, client).await.map(|found| Some(Box::new(found))),
                _ => Ok(None),
            };
            let ready = path.and_then(|path| {
                let sticker = sticker.map_err(|error| error.message)?;
                Ok(Photo { path, film: None, sticker })
            });
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(maker) = &mut this.faces.maker {
                    maker.busy = false;
                }
                // It may have been closed meanwhile.
                if !matches!(this.dialog, Some(Dialog::FaceMaker)) {
                    return;
                }
                match ready {
                    Ok(photo) => {
                        this.close_box(|dialog| matches!(dialog, Dialog::FaceMaker), window, cx);
                        this.face_ready(photo, whose, window, cx)
                    }
                    Err(error) => this.notify_user(crate::settings::account::explain(&error), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// One of the circles. The last one has the colours of the user, which a
    /// press mixes the first time and when it is chosen already.
    fn face_color(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(maker) = &mut self.faces.maker else { return };
        if at == OWN && (maker.own.is_empty() || maker.color == OWN) {
            let colors = maker.colors().to_vec();
            return self.accent_ask_many(colors, window, cx);
        }
        maker.color = at;
        cx.notify();
    }

    /// The sticker over the colours, `side` large
    pub fn face_look(&self, back: Arc<RenderImage>, side: f32, scale: f32) -> Div {
        let Some(maker) = &self.faces.maker else { return div() };
        let forum = maker.whose.group && self.chat(maker.whose.chat).is_some_and(|chat| chat.forum);
        // ForumUserpicRadiusMultiplier
        let round = px(side * if forum { 0.3 } else { 0.5 });
        let inner = side / std::f32::consts::SQRT_2;
        let motions = self.motions.of(EMOJI_PANEL);
        let sticker = maker.chosen.as_ref().and_then(|item| thing_picture(item, inner, scale, &self.files, &motions));
        div()
            .relative()
            .flex_none()
            .size(px(side))
            .child(img(back).absolute().size_full().rounded(round))
            .child(div().absolute().size_full().flex().items_center().justify_center().children(sticker))
    }

    /// What the circles show: PaintRoundColorButton
    fn face_circles(&self, maker: &Maker, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let circle = |at: usize| {
            let on = at == maker.color;
            let button = div().id(("face-color", at)).relative().size(px(CIRCLE)).rounded_full().cursor_pointer();
            let ring = div().absolute().rounded_full().border(px(3.));
            let ring = crate::kit::anim::follow(("face-ring", at), [f32::from(on)], 240, ring, |el, [t]| {
                let edge = px(5.5 * t - 3.);
                el.left(edge).top(edge).right(edge).bottom(edge).border_color(c("boxBg").opacity(t))
            });
            let dots = || {
                let dot = || div().size(px(2.)).rounded_full().bg(c("boxBg"));
                div().absolute().inset_0().flex().items_center().justify_center().gap(px(2.)).children([dot(), dot(), dot()])
            };
            let look = match maker.pictures.get(at) {
                Some(picture) => button
                    .child(img(picture.clone()).absolute().size_full().rounded_full())
                    .child(ring)
                    .when(at == OWN, |el| el.child(dots())),
                // userpicBuilderEmojiColorPlus
                None => button.flex().items_center().justify_center().child(icon("info_colors_add", c("menuIconFg"), scale)),
            };
            key_stop(look, "windowBgOver").on_click(cx.listener(move |this, _, window, cx| this.face_color(at, window, cx)))
        };
        (0..=OWN).map(circle).collect()
    }

    /// What can be chosen: first what is offered, then the sets of the user
    fn face_rows(&self, maker: &Maker) -> Vec<StickerRow> {
        if maker.stickers {
            // One without a set has no number of its own.
            let known = |row: &StickerRow| match row {
                StickerRow::Header(title) => StickerRow::Header(title.clone()),
                StickerRow::Cells(items) => StickerRow::Cells(items.iter().filter(|item| item.set != 0).cloned().collect()),
            };
            return self.panel.sticker_rows.iter().map(known).collect();
        }
        let group = maker.whose.group || maker.whose.making;
        let offered = self.faces.offered[usize::from(group)].as_deref().unwrap_or_default();
        let cells = |items: &[StickerItem]| items.chunks(EMOJI_COLUMNS).map(|row| StickerRow::Cells(row.to_vec())).collect::<Vec<_>>();
        let mut rows = cells(offered);
        for (part, items) in self.panel.packs.iter().filter(|(part, _)| part.mine) {
            rows.push(StickerRow::Header(part.title.clone()));
            rows.extend(cells(items));
        }
        rows
    }

    pub fn face_maker_box(&self, scale: f32, cx: &mut Context<Self>) -> (&'static str, Div, &'static str, &'static str) {
        let title = t("lng_attach_profile_emoji");
        let Some(maker) = &self.faces.maker else { return (title, div(), "", "lightButtonFg") };
        let subtitle = |words: &'static str| {
            div().w_full().pt(px(9.)).pb(px(2.)).text_center().text_color(c("windowSubTextFg")).child(t(words))
        };
        let bubble = || {
            div().w(px(BUBBLE)).m(px(5.)).rounded(px(6.)).bg(c("boxBg")).shadow(crate::kit::shadow::menu()).overflow_hidden()
        };
        // ponytail: the rows are made anew for every frame while the box is open, as in the box of the status.
        let rows = self.face_rows(maker);
        let known = maker.list.item_count();
        if rows.len() < known {
            maker.list.reset(rows.len());
        } else {
            maker.list.splice(known..known, rows.len() - known);
        }
        let nothing = rows.is_empty().then(|| div().pt(px(40.)).text_center().text_color(c("windowSubTextFg")).child(t("own_loading")));
        let (files, view, stickers) = (self.files.clone(), cx.weak_entity(), maker.stickers);
        let motions = self.motions.of(EMOJI_PANEL);
        let chosen = maker.chosen.as_ref().map(|item| item.file);
        let bar = crate::kit::scroll::list_bar(&maker.list).solid().edges();
        let rows = list(maker.list.clone(), move |ix, _, cx| {
            want(rows.get(ix), &files, &view, cx);
            let (items, columns) = match &rows[ix] {
                StickerRow::Header(title) => return header(title).into_any_element(),
                StickerRow::Cells(items) => (items, if stickers { STICKER_COLUMNS } else { EMOJI_COLUMNS }),
            };
            let wide = (BUBBLE - 12.) / columns as f32;
            let cells = items.iter().enumerate().map(|(column, item)| {
                let (id, item) = (("face-item", ix * columns + column), item.clone());
                let cell = match stickers {
                    false => custom_cell(id, &item, (wide, wide.min(40.)), scale, (&files, &motions), &view),
                    true => key_stop(div().id(id).flex_none().size(px(wide)), "windowBgOver")
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .cursor_pointer()
                        .hover(|s| s.bg(c("windowBgOver")))
                        .children(thing_picture(&item, wide - 8., scale, &files, &motions)),
                };
                let view = view.clone();
                cell.when(chosen == Some(item.file), |el| el.bg(c("windowBgOver"))).on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| {
                        if this.panel_looked() {
                            return;
                        }
                        if let Some(maker) = &mut this.faces.maker {
                            maker.chosen = Some(item.clone());
                        }
                        cx.notify();
                    });
                })
            });
            div().pl(px(6.)).flex().children(cells).into_any_element()
        })
        .size_full();
        // The button of EmojiSelector: from the emoji to the stickers and back
        let tab = |id: &'static str, name: &'static str, on: bool, words: &'static str| {
            let color = c(if on { "emojiSubIconFgActive" } else { "emojiIconFg" });
            let button = div().id(id).size(px(36.)).flex().items_center().justify_center().cursor_pointer();
            crate::kit::tooltip::tip(key_stop(button.child(icon(name, color, scale)), "windowBgOver"), t(words))
        };
        let turn = |stickers: bool| {
            cx.listener(move |this, _, _, cx| {
                if let Some(maker) = this.faces.maker.as_mut().filter(|maker| maker.stickers != stickers) {
                    maker.stickers = stickers;
                    maker.list.reset(0);
                }
                cx.notify();
            })
        };
        let tabs = div()
            .h(px(40.))
            .px(px(5.))
            .flex()
            .items_center()
            .border_b_1()
            .border_color(c("shadowFg"))
            .child(tab("face-emoji-tab", "menu_emoji", !stickers, "lng_switch_emoji").on_click(turn(false)))
            .child(tab("face-sticker-tab", "menu_stickers", stickers, "lng_switch_stickers").on_click(turn(true)));
        let about = self.face_about(maker.whose);
        let about = (!about.is_empty()).then(|| {
            div().px(px(24.)).pt(px(6.)).text_center().text_color(c("windowSubTextFg")).child(crate::kit::emoji::rich(&about))
        });
        let back = maker.pictures.get(maker.color).cloned();
        let body = div()
            .mx(px(-24.))
            .pt(px(8.))
            .pb(px(8.))
            .bg(c("boxDividerBg"))
            .flex()
            .flex_col()
            .items_center()
            .children(back.map(|back| self.face_look(back, PHOTO, scale)))
            .children(about)
            .child(subtitle("lng_userpic_builder_color_subtitle"))
            .child(
                bubble()
                    .px(px(12.))
                    .py(px(8.))
                    .flex()
                    .justify_between()
                    .children(self.face_circles(maker, scale, cx)),
            )
            .child(subtitle("lng_userpic_builder_emoji_subtitle"))
            // In a low window the list is lower, and the buttons are there.
            .child(bubble().h(px(crate::ui::list_room(362., LIST))).flex().flex_col().child(tabs).child(match nothing {
                Some(words) => words.into_any_element(),
                None => div().relative().flex_1().min_h_0().child(rows).child(bar).into_any_element(),
            }));
        let button = if maker.busy { t("own_intro_wait") } else { Self::face_button(maker.whose) };
        (title, body, button, "lightButtonFg")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_photo_has_the_colours_and_the_sticker() {
        let folder = std::env::temp_dir().join(format!("rustgram-face-maker-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let sticker = folder.join("a.png");
        RgbaImage::from_fn(4, 2, |x, _| image::Rgba([0, 0, 0, if x < 2 { 255 } else { 0 }])).save(&sticker).unwrap();
        let path = bake(&PALETTE[3], Some(sticker)).unwrap();
        let photo = image::open(&path).unwrap().into_rgb8();
        assert_eq!(photo.dimensions(), (SIDE, SIDE));
        // Black is where the sticker is, and the colours are around it and where it is clear.
        let light = |x, y| photo.get_pixel(x, y).0.iter().map(|part| u32::from(*part)).sum::<u32>();
        assert!(light(SIDE / 4, SIDE / 2) < 60 && light(SIDE * 3 / 4, SIDE / 2) > 200 && light(SIDE / 4, 20) > 200);
        std::fs::remove_file(path).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn telegram_is_told_as_many_colours_as_there_are() {
        use tdlib_rs::enums::BackgroundFill;
        let of = |colors: &[u32]| filled(&Paper { colors: colors.to_vec(), ..Paper::default() });
        assert!(matches!(of(&[1]), BackgroundFill::Solid(_)));
        assert!(matches!(of(&[1, 2]), BackgroundFill::Gradient(fill) if fill.rotation_angle == 0));
        assert!(matches!(of(&PALETTE[0]), BackgroundFill::FreeformGradient(fill) if fill.colors.len() == MOST));
    }
}
