//! Stickers, emoji and pictures from the clipboard on a photo.
//! stickers_panel_controller.cpp, scene_item_sticker.cpp and
//! scene_item_image.cpp of Telegram Desktop.

use super::{Editor, draw, scene::Body};
use crate::{
    kit::{anim, emoji, lang::t, theme::c},
    media::motion,
    stickers::{
        panel::{EMOJI_COLUMNS, EmojiRow, INNER, StickerRow, add_rows},
        panel_find::{all_emoji, want},
    },
    telegram::{
        model::{StickerItem, demo_stickers, fit},
        td::sticker_items,
    },
};
use anyhow::{Result, anyhow, ensure};
use gpui::{
    ClipboardEntry, Context, Div, FontWeight, ListAlignment, ListState, RenderImage, Stateful, div, img, list, prelude::*, px,
};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbaImage};
use std::{io::Cursor, path::PathBuf, rc::Rc, sync::Arc, time::Duration};
use tdlib_rs::{
    enums::{StickerSet, StickerSets, StickerType, Stickers},
    functions,
};

pub const WIDTH: f32 = 345.; // emojiPanWidth
const HEIGHT: f32 = 278.; // emojiPanMinHeight
const TABS: f32 = 43.; // defaultTabsSlider
const COLUMNS: f32 = 5.; // stickerPanWidthMin 64
/// kStickerSideSize
const SIDE: f32 = 512.;
/// ponytail: a pasted picture is written into the drawing anew with every
/// change of the scene, so it is kept no larger than this.
const LARGEST: u32 = 1280;

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Stickers,
    Masks,
    Emoji,
}

/// What can be put on the photo
pub struct Picker {
    asked: bool,
    tab: Tab,
    /// The stickers and the masks
    stickers: [(Rc<Vec<StickerRow>>, ListState); 2],
    faces: Rc<Vec<EmojiRow>>,
    face_list: ListState,
}

impl Default for Picker {
    fn default() -> Self {
        let list = || ListState::new(0, ListAlignment::Top, px(200.));
        Self {
            asked: false,
            tab: Tab::Stickers,
            stickers: [(Rc::default(), list()), (Rc::default(), list())],
            faces: Rc::default(),
            face_list: list(),
        }
    }
}

impl Picker {
    fn add(&mut self, tab: Tab, title: String, stickers: &[StickerItem]) {
        let (rows, list) = &mut self.stickers[tab as usize];
        let before = rows.len();
        add_rows(Rc::make_mut(rows), title, stickers);
        list.splice(before..before, rows.len() - before);
    }
}

/// A picture as it is to be seen, with its transparency
fn read_picture(bytes: Vec<u8>) -> Result<RgbaImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    if picture.width().max(picture.height()) > LARGEST {
        picture = picture.thumbnail(LARGEST, LARGEST);
    }
    Ok(picture.to_rgba8())
}

/// A frame of a moving sticker, or an emoji
fn read_frame(frame: &RenderImage) -> Result<RgbaImage> {
    motion::rgba(frame).ok_or_else(|| anyhow!("no pixels"))
}

/// A sticker that has been downloaded
enum Found {
    File(PathBuf),
    Frame(Arc<RenderImage>),
}

impl Editor {
    /// Asks for the stickers when they are looked at for the first time.
    pub(super) fn stickers_ask(&mut self, cx: &mut Context<Self>) {
        let Some(owner) = self.owner.upgrade().filter(|_| !self.picker.asked) else { return };
        self.picker.asked = true;
        let names = [
            ("", t("lng_recent_stickers")),
            ("", t("lng_emoji_category1")),
            ("", t("lng_emoji_category2")),
            ("", t("lng_emoji_category3")),
            ("", t("lng_emoji_category4")),
            ("", t("lng_emoji_category5")),
            ("", t("lng_emoji_category6")),
            ("", t("lng_emoji_category7")),
        ];
        let (faces, _) = all_emoji(&owner.read(cx).recent_emoji(), &names);
        self.picker.face_list.reset(faces.len());
        self.picker.faces = Rc::new(faces);
        let Some(client) = owner.read(cx).client() else {
            self.picker.add(Tab::Masks, "Котики".into(), &demo_stickers()[..2]);
            return self.picker.add(Tab::Stickers, t("lng_recent_stickers").into(), &demo_stickers());
        };
        // ponytail: the same as `Rustgram::panel_load`, because the rows of
        // the panel in the chat are closed to other modules.
        cx.spawn(async move |this, cx| {
            let mut add = |tab: Tab, title: String, stickers: &[_]| {
                let items = sticker_items(stickers);
                this.update(cx, |this, cx| {
                    this.picker.add(tab, title, &items);
                    cx.notify();
                })
            };
            if let Ok(Stickers::Stickers(kept)) = functions::get_favorite_stickers(client).await {
                add(Tab::Stickers, t("lng_mac_touchbar_favorite_stickers").into(), &kept.stickers)?;
            }
            for (tab, kind) in [(Tab::Stickers, StickerType::Regular), (Tab::Masks, StickerType::Mask)] {
                let recent = functions::get_recent_stickers(tab == Tab::Masks, client).await;
                if let Ok(Stickers::Stickers(recent)) = recent {
                    add(tab, t("lng_recent_stickers").into(), &recent.stickers)?;
                }
                let sets = functions::get_installed_sticker_sets(kind, client).await;
                let Ok(StickerSets::StickerSets(sets)) = sets else {
                    return this.update(cx, |this, _| this.picker = Picker::default());
                };
                for info in sets.sets {
                    if let Ok(StickerSet::StickerSet(set)) = functions::get_sticker_set(info.id, client).await {
                        add(tab, set.title.clone(), &set.stickers)?;
                    }
                }
            }
            Ok(())
        })
        .detach_and_log_err(cx);
    }

    /// Puts a picture in the middle of the photo once it has been read. Its
    /// width is a part of the shorter side: itemBaseData.
    fn picture_put(&mut self, part: f32, read: impl FnOnce() -> Result<RgbaImage> + Send + 'static, cx: &mut Context<Self>) {
        let work = cx.background_executor().spawn(async move {
            let picture = read()?;
            let (w, h) = picture.dimensions();
            ensure!(w > 0 && h > 0, "an empty picture");
            Ok((h as f32 / w as f32, draw::png(&picture)))
        });
        let ticket = self.coming.clone();
        cx.spawn(async move |this, cx| {
            let ready = work.await;
            let _ = this.update(cx, |this, cx| {
                // The painting has been cancelled.
                if !Rc::ptr_eq(&this.coming, &ticket) {
                    return;
                }
                drop(ticket);
                cx.notify();
                match ready {
                    Ok((ratio, png)) if this.paints => {
                        this.words_done(true, cx);
                        let width = this.size.0.min(this.size.1) * part;
                        this.put((width, width * ratio), Body::Picture(png.into()));
                    }
                    Ok(_) => {}
                    Err(error) => {
                        eprintln!("photo editor: {error:#}");
                        let _ = this.owner.update(cx, |app, cx| app.notify_user(t("own_editor_failed").into(), cx));
                    }
                }
            });
        })
        .detach();
    }

    fn emoji_put(&mut self, index: u16, cx: &mut Context<Self>) {
        self.menu = None;
        self.picture_put(0.25, move || read_frame(&emoji::sprite(index, 72., 1.)), cx);
        cx.notify();
    }

    fn sticker_put(&mut self, item: StickerItem, cx: &mut Context<Self>) {
        self.menu = None;
        let ticket = self.coming.clone();
        cx.notify();
        let owner = self.owner.clone();
        cx.spawn(async move |this, cx| {
            // It may still be on its way: about ten seconds for that.
            for _ in 0..200 {
                let found = owner.update(cx, |app, cx| {
                    app.want_files(&[item.file], cx);
                    let path = app.files.get(&item.file)?;
                    match item.animated {
                        // The first frame that comes: a photo does not move.
                        true => app.motions.show(item.file, path, fit(item.width, item.height, SIDE, SIDE)).map(Found::Frame),
                        false => Some(Found::File(path.clone())),
                    }
                });
                match found {
                    Err(_) => return,
                    Ok(None) => cx.background_executor().timer(Duration::from_millis(50)).await,
                    Ok(Some(found)) => {
                        let read = move || match found {
                            Found::File(path) => read_picture(std::fs::read(path)?),
                            Found::Frame(frame) => read_frame(&frame),
                        };
                        let _ = this.update(cx, |this, cx| {
                            if Rc::ptr_eq(&this.coming, &ticket) {
                                this.picture_put(0.5, read, cx);
                            }
                        });
                        return;
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                if Rc::ptr_eq(&this.coming, &ticket) {
                    drop(ticket);
                    let _ = this.owner.update(cx, |app, cx| app.notify_user(t("own_could_not_download_the").into(), cx));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// handleMimeData: a picture, or one file with a picture
    pub(super) fn paste(&mut self, cx: &mut Context<Self>) {
        let entries = cx.read_from_clipboard().map(|item| item.into_entries().collect::<Vec<_>>()).unwrap_or_default();
        for entry in entries {
            match entry {
                ClipboardEntry::Image(image) => return self.picture_put(0.5, move || read_picture(image.bytes), cx),
                ClipboardEntry::ExternalPaths(paths) => {
                    if let [path] = paths.paths() {
                        let path = path.clone();
                        return self.picture_put(0.5, move || read_picture(std::fs::read(path)?), cx);
                    }
                }
                ClipboardEntry::String(_) => {}
            }
        }
    }

    /// The panel with stickers and emoji: mediaviewEmojiPan
    pub(super) fn picker_rows(&self, scale: f32, room: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let picker = &self.picker;
        let tab = |tab: Tab, id: &'static str, label: &'static str, cx: &mut Context<Self>| {
            let (own, active) = (tab, picker.tab == tab);
            let line = anim::tab_line("editor-picker", own as u64, active, "mediaviewTextLinkFg");
            let line = line.absolute().left_0().right_0().bottom_0().h(px(3.));
            let tab = div().id(id).flex_1().h(px(TABS)).flex().justify_center().pt(px(12.)).cursor_pointer();
            let tab = tab.font_weight(FontWeight::SEMIBOLD);
            let tab = tab.text_color(c(if active { "mediaviewTextLinkFg" } else { "groupCallMemberNotJoinedStatus" }));
            tab.child(div().relative().h_full().child(label).child(line)).on_click(cx.listener(move |this, _, _, cx| {
                this.picker.tab = own;
                cx.notify();
            }))
        };
        let this = cx.weak_entity();
        let (state, rows) = if picker.tab == Tab::Emoji {
            let faces = picker.faces.clone();
            let rows = list(picker.face_list.clone(), move |at, _, _| match faces.get(at) {
                None | Some(EmojiRow::Set(_) | EmojiRow::Custom(_)) => div().into_any_element(),
                Some(EmojiRow::Header(name)) => header(name).into_any_element(),
                Some(EmojiRow::Cells(cells)) => {
                    let cells = cells.iter().map(|&index| {
                        let this = this.clone();
                        let cell = cell(("editor-emoji", index as u64), INNER / EMOJI_COLUMNS as f32, 36.);
                        cell.child(emoji::picture(index, 24., scale)).on_click(move |_, _, cx| {
                            let _ = this.update(cx, |this, cx| this.emoji_put(index, cx));
                        })
                    });
                    div().flex().children(cells).into_any_element()
                }
            });
            (&picker.face_list, rows)
        } else {
            let (stickers, state) = &picker.stickers[picker.tab as usize];
            let stickers = stickers.clone();
            let owner = self.owner.clone();
            let rows = list(state.clone(), move |at, _, cx| {
                let Some(app) = owner.upgrade() else { return div().into_any_element() };
                let (files, motions) = (app.read(cx).files.clone(), app.read(cx).motions.clone());
                want(stickers.get(at), &files, &owner, cx);
                match stickers.get(at) {
                    None => div().into_any_element(),
                    Some(StickerRow::Header(name)) => header(name).into_any_element(),
                    Some(StickerRow::Cells(cells)) => {
                        let cells = cells.iter().map(|item| {
                            let side = INNER / COLUMNS;
                            let (w, h) = fit(item.width, item.height, side - 8., side - 8.);
                            let moving = files.get(&item.file).filter(|_| item.animated);
                            let frame = moving.and_then(|path| motions.show(item.file, path, (w * scale, h * scale)));
                            let picture = match frame {
                                Some(frame) => Some(img(frame)),
                                None => files.get(&item.thumbnail).map(|path| img(path.clone())),
                            };
                            let (this, item) = (this.clone(), item.clone());
                            let cell = cell(("editor-sticker", item.file as u64), side, side);
                            cell.children(picture.map(|picture| picture.w(px(w)).h(px(h)))).on_click(move |_, _, cx| {
                                let _ = this.update(cx, |this, cx| this.sticker_put(item.clone(), cx));
                            })
                        });
                        div().flex().children(cells).into_any_element()
                    }
                }
            });
            (state, rows)
        };
        let bar = crate::kit::scroll::list_bar(state).emoji().outside(11.);
        let rows = div().size_full().child(rows.size_full()).child(bar);
        let tabs = div().flex_none().flex().border_b_1().border_color(c("groupCallMenuBgOver"));
        let tabs = tabs.child(tab(Tab::Stickers, "editor-tab-stickers", t("lng_switch_stickers"), cx));
        let tabs = tabs.child(tab(Tab::Masks, "editor-tab-masks", t("lng_switch_masks"), cx));
        let tabs = tabs.child(tab(Tab::Emoji, "editor-tab-emoji", t("lng_switch_emoji"), cx));
        let body = div().id("editor-picker").w(px(WIDTH)).h(px(room.clamp(HEIGHT / 2., HEIGHT))).flex().flex_col();
        let body = body.on_scroll(|_, _, cx| cx.stop_propagation());
        vec![body.child(tabs).child(div().flex_1().min_h_0().pl(px(14.)).pr(px(11.)).child(rows))]
    }
}

fn header(name: &str) -> Div {
    let header = div().h(px(33.)).pl(px(7.)).pt(px(10.)).truncate().font_weight(FontWeight::SEMIBOLD);
    header.text_color(c("groupCallMemberNotJoinedStatus")).child(emoji::text(name))
}

fn cell(id: (&'static str, u64), w: f32, h: f32) -> Stateful<Div> {
    let cell = div().id(id).w(px(w)).h(px(h)).flex().items_center().justify_center().rounded(px(8.));
    cell.cursor_pointer().hover(|s| s.bg(c("groupCallMenuBgOver")))
}
