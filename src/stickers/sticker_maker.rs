//! Making sticker sets out of pictures.

use crate::kit::lang::{say, t};
use crate::{media::attach, kit::boxes::Dialog, kit::emoji, kit::field::field, kit::input::TextInput, groups::manage::Sure, kit::theme::c, ui::Rustgram};
use anyhow::{Result, bail};
use gpui::{Context, Div, Entity, ObjectFit, PathPromptOptions, Window, div, img, prelude::*, px};
use image::{
    DynamicImage, ExtendedColorType, ImageDecoder, ImageReader, RgbaImage, codecs::webp::WebPEncoder,
    imageops::FilterType,
};
use std::{
    fs,
    io::Cursor,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use tdlib_rs::{
    enums::{InputFile, StickerFormat, StickerType},
    functions, types,
};

/// One side of a sticker is always this long.
const SIDE: u32 = 512;
/// The largest file Telegram takes
const LARGEST: usize = 512 * 1024;
/// How many pictures are taken at once
const MOST: usize = 50;
const TITLE: usize = 64;

/// Stickers that are about to be put into a set
#[derive(Clone)]
pub struct Maker {
    /// The short name and the title of a set that is there already
    set: Option<(String, String)>,
    pub title: Entity<TextInput>,
    emoji: Entity<TextInput>,
    pictures: Vec<PathBuf>,
}

/// The size of a picture that touches the square from inside
fn fit(width: u32, height: u32) -> (u32, u32) {
    let longest = width.max(height).max(1) as f32;
    let side = |side: u32| ((side as f32 * SIDE as f32 / longest).round() as u32).clamp(1, SIDE);
    (side(width), side(height))
}

/// Packs a picture; one with too many colours loses the finest of them.
fn pack(picture: &RgbaImage) -> Result<Vec<u8>> {
    for bits in [0, 2, 3, 4, 5] {
        let mut picture = picture.clone();
        for pixel in picture.pixels_mut() {
            if pixel[3] == 0 {
                *pixel = image::Rgba([0; 4]);
            }
            for value in &mut pixel.0[..3] {
                *value = (*value >> bits) << bits;
            }
        }
        let mut packed = Vec::new();
        let (width, height) = picture.dimensions();
        WebPEncoder::new_lossless(&mut packed).encode(
            &picture,
            width,
            height,
            ExtendedColorType::Rgba8,
        )?;
        if packed.len() <= LARGEST {
            return Ok(packed);
        }
    }
    bail!("the picture is too large")
}

/// Makes a file for a sticker and keeps what is transparent.
fn prepare(path: &Path) -> Result<PathBuf> {
    let bytes = fs::read(path)?;
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(orientation);
    keep(picture)
}

fn keep(picture: DynamicImage) -> Result<PathBuf> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let (width, height) = fit(picture.width(), picture.height());
    let packed = pack(&picture.resize_exact(width, height, FilterType::Triangle).to_rgba8())?;
    let time = SystemTime::now().duration_since(UNIX_EPOCH)?.as_millis();
    let folder = attach::outgoing();
    fs::create_dir_all(&folder)?;
    let made = folder.join(format!("{time}-{}.webp", NEXT.fetch_add(1, Ordering::Relaxed)));
    fs::write(&made, packed)?;
    Ok(made)
}

/// An emoji for each sticker; the last one goes on for the rest.
fn share_out(emoji: &[String], count: usize) -> Vec<String> {
    (0..count).filter_map(|at| emoji.get(at).or(emoji.last()).cloned()).collect()
}

impl Rustgram {
    /// Lets the user pick pictures for a new set, or for one of their own.
    pub fn pick_stickers(
        &mut self,
        set: Option<(String, String)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.client().is_none() {
            let demo: Vec<PathBuf> =
                self.files.get(&2).map(|path| path.to_path_buf()).into_iter().collect();
            return self.make_stickers(set, demo, window, cx);
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("own_choose_pictures").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = picked.await else { return };
            let _ = this.update_in(cx, |this, window, cx| this.make_stickers(set, paths, window, cx));
        })
        .detach();
    }

    /// A new sticker of a picture that is shown, turned and mirrored as it is
    /// (Api::CreateStickerFromImage).
    pub fn sticker_of_picture(
        &mut self,
        path: PathBuf,
        (turns, flip): (u8, (bool, bool)),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if turns == 0 && flip == (false, false) {
            return self.make_stickers(None, vec![path], window, cx);
        }
        let work = cx.background_executor().spawn(async move {
            let picture = crate::media::viewer::looked(&path, turns, flip)?;
            keep(picture.into()).inspect_err(|error| eprintln!("sticker: {error:#}")).ok()
        });
        cx.spawn_in(window, async move |this, cx| {
            let made = work.await.into_iter().collect();
            let _ = this.update_in(cx, |this, window, cx| this.make_stickers(None, made, window, cx));
        })
        .detach();
    }

    fn make_stickers(
        &mut self,
        set: Option<(String, String)>,
        mut paths: Vec<PathBuf>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if paths.len() > MOST {
            paths.truncate(MOST);
            self.notify_user(say("own_you_can_take_pictures", &[("MOST", &MOST)]), cx);
        }
        let count = paths.len();
        let work = cx.background_executor().spawn(async move {
            let made = paths.iter().filter_map(|path| {
                prepare(path).inspect_err(|error| eprintln!("sticker: {error:#}")).ok()
            });
            made.collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let pictures = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if pictures.len() < count || pictures.is_empty() {
                    this.notify_user(t("own_some_of_the_pictures").into(), cx);
                }
                if pictures.is_empty() {
                    return;
                }
                let title = this.box_field(t("lng_sticker_pack_name"), "", window, cx);
                let emoji = this.box_field(t("lng_article_insert_emoji"), "🙂", window, cx);
                this.ask(Dialog::NewStickers(Maker { set, title, emoji, pictures }), window, cx);
            });
        })
        .detach();
    }

    pub fn submit_stickers(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::NewStickers(maker)) = self.dialog.clone() else { return };
        let title = maker.title.read(cx).text().trim().to_string();
        if maker.set.is_none() && title.is_empty() {
            return self.notify_user(t("own_name_the_set").into(), cx);
        }
        if title.chars().count() > TITLE {
            return self.notify_user(t("own_the_name_is_too").into(), cx);
        }
        let emoji = emoji::all(maker.emoji.read(cx).text());
        if emoji.is_empty() {
            return self.notify_user(t("own_choose_at_least_one").into(), cx);
        }
        self.close_dialog(window, cx);
        let emoji = share_out(&emoji, maker.pictures.len());
        let stickers = maker.pictures.iter().zip(emoji).map(|(path, emojis)| types::InputSticker {
            sticker: InputFile::Local(types::InputFileLocal {
                path: path.to_string_lossy().into_owned(),
            }),
            format: StickerFormat::Webp,
            emojis,
            mask_position: None,
            keywords: Vec::new(),
        });
        let stickers: Vec<_> = stickers.collect();
        let done = if maker.set.is_some() { t("own_the_stickers_are_added") } else { t("own_the_set_is_created") };
        let Some(client) = self.client() else {
            self.sets.add_demo(maker.set, title, stickers.len() as i32);
            return self.notify_user(done.into(), cx);
        };
        self.notify_user(t("own_uploading_the_stickers").into(), cx);
        cx.spawn(async move |this, cx| {
            let result = match maker.set {
                None => {
                    let kind = StickerType::Regular;
                    let name = String::new();
                    let source = String::new();
                    functions::create_new_sticker_set(
                        0, title, name, kind, false, stickers, source, client,
                    )
                    .await
                    .map(|_| ())
                }
                Some((name, _)) => {
                    let mut result = Ok(());
                    for sticker in stickers {
                        result =
                            functions::add_sticker_to_set(0, name.clone(), sticker, client).await;
                        if result.is_err() {
                            break;
                        }
                    }
                    result
                }
            };
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(()) => this.notify_user(done.into(), cx),
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                    }
                }
                this.reload_stickers(cx);
                this.refresh_sets(cx);
            });
        })
        .detach();
    }

    pub fn ask_drop_set(&mut self, name: String, window: &mut Window, cx: &mut Context<Self>) {
        self.sets.menu = None;
        self.ask(Dialog::Sure(Sure::DropSet { name }), window, cx);
    }

    pub fn drop_set(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            self.sets.drop_demo(&name);
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            let done = functions::delete_sticker_set(name, client).await;
            let _ = this.update(cx, |this, cx| {
                match done {
                    Ok(()) => this.notify_user(t("own_sets_removed").into(), cx),
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                    }
                }
                this.reload_stickers(cx);
                this.refresh_sets(cx);
            });
        })
        .detach();
    }

    pub fn maker_box(&self, maker: &Maker) -> Div {
        let hint = |text: &'static str| {
            div().mt(px(10.)).text_color(c("windowSubTextFg")).child(text)
        };
        let cells = maker.pictures.iter().map(|path| {
            div()
                .flex_none()
                .size(px(66.))
                .p(px(3.))
                .child(img(path.clone()).size_full().object_fit(ObjectFit::Contain))
        });
        let cells: Vec<_> = cells.collect();
        let list = div().id("new-stickers").max_h(px(210.)).overflow_y_scroll().flex().flex_wrap();
        div()
            .child(crate::kit::scroll::scrolled("new-stickers-scroll", list.children(cells), |bar| bar.solid().edges()))
            .map(|el| match &maker.set {
                Some((_, title)) => {
                    el.child(div().mt(px(10.)).child(emoji::text(&say("own_to_the_set", &[("title", &title)]))))
                }
                None => el.child(field(&maker.title)),
            })
            .child(field(&maker.emoji))
            .child(hint(t("own_the_first_emoji_goes")))
            .when(maker.set.is_none(), |el| {
                el.child(hint(t("own_everyone_who_has_a")))
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sticker_touches_the_square() {
        assert_eq!(fit(100, 50), (512, 256));
        assert_eq!(fit(3000, 4000), (384, 512));
        assert_eq!(fit(5000, 1), (512, 1));
    }

    #[test]
    fn a_noisy_picture_still_gets_small_enough() {
        let mut seed = 1u32;
        let noise = RgbaImage::from_fn(SIDE, SIDE, |x, _| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let [r, g, b, _] = seed.to_be_bytes();
            image::Rgba([r, g, b, if x < 100 { 0 } else { 255 }])
        });
        let packed = pack(&noise).unwrap();
        assert!(packed.len() <= LARGEST);
        let back = image::load_from_memory(&packed).unwrap().to_rgba8();
        assert_eq!(back.dimensions(), (SIDE, SIDE));
        assert_eq!((back.get_pixel(5, 5)[3], back.get_pixel(200, 5)[3]), (0, 255));
    }

    #[test]
    fn every_sticker_gets_an_emoji() {
        let two = ["a".to_string(), "b".to_string()];
        assert_eq!(share_out(&two, 3), ["a", "b", "b"]);
        assert_eq!(share_out(&two, 1), ["a"]);
        assert!(share_out(&[], 2).is_empty());
        assert_eq!(emoji::all("кот 😺, 👍🏽!"), ["😺", "👍🏽"]);
    }
}
