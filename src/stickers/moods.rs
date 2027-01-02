//! The search field of the panel with a strip of moods in it, each of which
//! looks for a few emoji at once: SearchWithGroups of tabbed_search.cpp.

use super::panel::Tab;
use crate::{
    kit::{anim, icons::icon, lang::t, theme::c},
    telegram::td,
    ui::{Rustgram, measure},
};
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels,
    RenderImage, Rgba, ScrollEvent, Window, div, img, linear_color_stop, linear_gradient, prelude::*, px,
};
use image::{Frame, imageops::FilterType};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::Path,
    sync::Arc,
    time::Instant,
};
use tdlib_rs::{
    enums::{EmojiCategories, EmojiCategorySource, EmojiCategoryType},
    functions, types,
};

const HEIGHT: f32 = 33.;
const STEP: f32 = 30.; // groupWidth
const SKIP: f32 = 2.; // groupSkip
const SIDE: f32 = 22.; // kCategoryIconSizeOverride
/// Where the sign of the search ends: FadeLeftStart
const FADE: f32 = 7. + 24.;
/// How wide the shade next to it is
const SHADE: f32 = 16.;
const FIELD: f32 = 103.; // defaultFieldWidth
/// QApplication::startDragDistance
const PULLED: f32 = 10.;
/// PremiumGroupFakeEmoticon
pub const PREMIUM: &str = "*premium";

#[derive(Clone, Copy, PartialEq)]
enum Sign {
    /// One of our own icons, for the made-up chats
    Named(&'static str),
    /// The still picture of a custom emoji, which takes our colour
    File(i32),
}

pub struct Mood {
    sign: Sign,
    /// The emoji that it stands for, or `PREMIUM`
    pub query: String,
}

impl Mood {
    fn new(category: types::EmojiCategory) -> Self {
        let icon = td::sticker_items(&[category.icon]).remove(0);
        let query = match category.source {
            EmojiCategorySource::Search(found) => found.emojis.join(" "),
            EmojiCategorySource::Premium => PREMIUM.into(),
        };
        Self { sign: Sign::File(icon.thumbnail), query }
    }
}

type Tint = (i32, [u8; 4], u32);

#[derive(Default)]
pub struct Moods {
    asked: bool,
    /// Those for emoji and GIFs, and those for stickers
    kinds: [Vec<Mood>; 2],
    chosen: Option<usize>,
    /// How wide the field is, and where the strip begins in it
    wide: Cell<f32>,
    left: Cell<f32>,
    glide: Cell<Option<(f32, f32, Instant)>>,
    /// Where the mouse has pressed the strip, where it was then, and whether
    /// it was pulled
    pull: Option<(Pixels, f32, bool)>,
    tints: RefCell<HashMap<Tint, Arc<RenderImage>>>,
}

/// Where the strip may stand: clampGroupsLeft
fn placed(left: f32, wide: f32, count: usize) -> f32 {
    let least = wide - count as f32 * STEP;
    left.clamp(least, least.max(FADE + FIELD))
}

/// Where it goes for a mood to be seen whole with its neighbour:
/// scrollGroupsToIcon
fn shown(at: usize, left: f32, wide: f32, count: usize) -> f32 {
    let (from, to) = (at as f32 * STEP, (at + 1) as f32 * STEP);
    let (first, last) = (FADE + SHADE + STEP - from, wide - STEP - to);
    placed(if left < first { first } else { left.min(last) }, wide, count)
}

/// The place of the field and its width while it is empty: it leaves to the
/// left when the strip comes over it.
fn field_at(left: f32, words: f32) -> (f32, f32) {
    let width = (left - HEIGHT).max(words.min(FIELD));
    (left - width, width)
}

/// The picture of a mood in a colour
pub fn tint(path: &Path, color: [u8; 4], side: u32) -> Option<Arc<RenderImage>> {
    let read = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.decode().ok()?;
    Some(dyed(read.resize(side, side, FilterType::Triangle).to_rgba8(), color))
}

/// Everything that is seen of a picture, in one colour
pub fn dyed(mut picture: image::RgbaImage, color: [u8; 4]) -> Arc<RenderImage> {
    for pixel in picture.pixels_mut() {
        // GPUI expects BGRA.
        pixel.0 = [color[2], color[1], color[0], (pixel[3] as u32 * color[3] as u32 / 255) as u8];
    }
    Arc::new(RenderImage::new(vec![Frame::new(picture)]))
}

/// The moods of the made-up chats
fn made_up() -> [Vec<Mood>; 2] {
    let moods = || {
        [
            ("emoji_emoji_smile", "😀 😃 😄 😁 😆 😊 🙂"),
            ("emoji_emoji_love", "😍 🥰 😘 ❤ 💕 💖"),
            ("emoji_emoji_nature", "😺 🐱 🐶 🐻 🌸 🌳"),
            ("emoji_emoji_food", "🍕 🍔 🍎 🎂"),
            ("emoji_emoji_activities", "⚽ 🏀 🎮 🏆"),
            ("emoji_emoji_travel", "🚗 ✈ 🚀 🏖"),
            ("emoji_emoji_objects", "💡 💻 📷 🎁"),
            ("menu_star", PREMIUM),
        ]
        .map(|(name, query)| Mood { sign: Sign::Named(name), query: query.into() })
    };
    // Only stickers may need Premium.
    [moods().into_iter().take(7).collect(), moods().into()]
}

impl Moods {
    fn of(&self, tab: Tab) -> &[Mood] {
        &self.kinds[usize::from(tab == Tab::Stickers)]
    }

    pub fn chosen(&self, tab: Tab) -> Option<&Mood> {
        self.of(tab).get(self.chosen?)
    }

    /// Nothing is chosen any more, and the strip is where it began.
    pub fn forget(&mut self) {
        self.chosen = None;
        self.glide_to(f32::MAX, usize::MAX);
    }

    fn glide_to(&self, to: f32, count: usize) {
        let count = count.min(self.kinds[0].len().max(self.kinds[1].len()));
        let to = placed(to, self.wide.get(), count);
        self.glide.set((to != self.left.get()).then(|| (self.left.get(), to, Instant::now())));
    }

    /// Where the strip is in this frame
    fn step(&self, wide: f32, count: usize, window: &mut Window) -> f32 {
        // For the first time, or in another place, it begins at its start.
        if self.wide.replace(wide) != wide {
            self.left.set(f32::MAX);
            self.glide.set(None);
        }
        if let Some((from, to, start)) = self.glide.get() {
            let t = anim::progress(start, anim::SLIDE_WRAP_DURATION);
            self.left.set(from + (to - from) * anim::sine_in_out(t));
            if t >= 1. {
                self.glide.set(None);
            } else {
                window.request_animation_frame();
            }
        }
        let left = placed(self.left.get(), wide, count);
        self.left.set(left);
        left
    }
}

impl Rustgram {
    pub fn load_moods(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.panel.moods.asked, true) {
            return;
        }
        let Some(client) = self.client() else {
            self.panel.moods.kinds = made_up();
            return;
        };
        cx.spawn(async move |this, cx| {
            for (at, kind) in [EmojiCategoryType::Default, EmojiCategoryType::RegularStickers].into_iter().enumerate() {
                let found = functions::get_emoji_categories(Some(kind), client).await;
                let _ = this.update(cx, |this, cx| {
                    match found {
                        Ok(EmojiCategories::EmojiCategories(found)) => {
                            let moods: Vec<Mood> = found.categories.into_iter().map(Mood::new).collect();
                            let files: Vec<i32> = moods
                                .iter()
                                .map(|mood| if let Sign::File(file) = mood.sign { file } else { 0 })
                                .collect();
                            this.want_files(&files, cx);
                            this.panel.moods.kinds[at] = moods;
                        }
                        Err(error) => {
                            eprintln!("TDLib: {} {}", error.code, error.message);
                            // Asked again the next time the panel opens.
                            this.panel.moods.asked = false;
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn mood_choose(&mut self, at: usize, cx: &mut Context<Self>) {
        let count = self.panel.moods.of(self.panel.tab).len();
        let moods = &mut self.panel.moods;
        if moods.pull.take().is_some_and(|(.., pulled)| pulled) {
            return;
        }
        moods.chosen = Some(at);
        moods.glide_to(shown(at, moods.left.get(), moods.wide.get(), count), count);
        self.panel.find.clone().update(cx, |field, cx| field.set("", cx));
        self.find_in_panel(cx);
    }

    fn mood_leave(&mut self, cx: &mut Context<Self>) {
        self.panel.moods.forget();
        self.find_in_panel(cx);
    }

    /// The field of the panel, as wide as told
    pub fn mood_field(&self, wide: f32, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let (panel, moods) = (&self.panel, &self.panel.moods);
        let all = moods.of(panel.tab);
        let left = moods.step(wide, all.len(), window);
        let empty = panel.find.read(cx).text().is_empty();
        let words = measure(t("lng_dlg_filter"), 4000., FontWeight::NORMAL, window).0 + 4.;
        let (at, width) = match empty {
            true => field_at(left, words),
            false => (FADE, wide - FADE - HEIGHT),
        };
        let bg = c("filterInputInactiveBg");
        let chosen = moods.chosen.filter(|_| empty);
        let signs = all.iter().enumerate().map(|(at, mood)| {
            let on = chosen == Some(at);
            let color = c(if on { "emojiSubIconFgActive" } else { "emojiIconFg" });
            div()
                .id(("mood", at))
                .relative()
                .flex_none()
                .w(px(STEP))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(on, |el| {
                    let round = div().absolute().left(px(SKIP)).top(px((HEIGHT - STEP) / 2. + SKIP));
                    el.child(round.size(px(STEP - 2. * SKIP)).rounded_full().bg(c("windowBgRipple")))
                })
                .children(self.mood_sign(mood, color, scale))
                .on_click(cx.listener(move |this, _, _, cx| this.mood_choose(at, cx)))
        });
        let strip = div()
            .id("moods")
            .absolute()
            .top_0()
            .left(px(left))
            .h_full()
            .flex()
            .children(signs)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let by = event.delta.pixel_delta(px(20.));
                let by = if by.x == px(0.) { by.y } else { by.x };
                let moods = &this.panel.moods;
                moods.glide.set(None);
                moods.left.set(moods.left.get() + by.as_f32());
                cx.stop_propagation();
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, _| {
                let moods = &mut this.panel.moods;
                moods.glide.set(None);
                moods.pull = Some((event.position.x, moods.left.get(), false));
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let moods = &mut this.panel.moods;
                let Some((mouse, from, pulled)) = &mut moods.pull else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    moods.pull = None;
                    return;
                }
                let by = event.position.x - *mouse;
                *pulled |= by.abs() >= px(PULLED);
                if *pulled {
                    moods.left.set(*from + by.as_f32());
                    cx.notify();
                }
            }));
        // What leaves to the left does not come under the sign.
        let shade = match at {
            at if at >= FADE => 0.,
            at if at < FADE / 2. => 1.,
            at => (FADE - at) / (FADE / 2.),
        };
        let cover = (shade > 0.).then(|| {
            let fade = linear_gradient(90., linear_color_stop(bg, 0.), linear_color_stop(Hsla { a: 0., ..bg }, 1.));
            div()
                .absolute()
                .left_0()
                .top_0()
                .h_full()
                .flex()
                .opacity(shade)
                .child(div().w(px(FADE)).h_full().rounded_l_full().bg(bg))
                .child(div().w(px(SHADE)).h_full().bg(fade))
        });
        let button = |id: &'static str| {
            div().id(id).absolute().top_0().size(px(HEIGHT)).flex().items_center().justify_center().cursor_pointer()
        };
        let sign = match chosen {
            None => button("panel-search")
                .left_0()
                .child(icon("emoji_emoji_search_input", c("emojiIconFg"), scale))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.panel.moods.glide_to(f32::MAX, usize::MAX);
                    window.focus(&this.panel.find.focus_handle(cx), cx);
                    cx.notify();
                })),
            Some(_) => button("panel-back")
                .left_0()
                .child(icon("emoji_emoji_back", c("menuIconFg"), scale))
                .on_click(cx.listener(|this, _, _, cx| this.mood_leave(cx))),
        };
        let cross = (!empty).then(|| {
            button("panel-clear").right_0().child(icon("simple_close", c("menuIconFg"), scale)).on_click(
                cx.listener(|this, _, _, cx| this.panel.find.clone().update(cx, |field, cx| field.set("", cx))),
            )
        });
        div()
            .relative()
            .h(px(HEIGHT))
            .w(px(wide))
            .overflow_hidden()
            .rounded_full()
            .bg(bg)
            .child(div().absolute().left(px(at + 2.)).top(px(7.)).w(px(width - 4.)).child(panel.find.clone()))
            // The strip ends where the round edge of the field begins.
            .children(empty.then(|| {
                div().absolute().inset_0().right(px(7.)).overflow_hidden().child(strip)
            }))
            .children(cover)
            .child(sign)
            .children(cross)
    }

    fn mood_sign(&self, mood: &Mood, color: Hsla, scale: f32) -> Option<AnyElement> {
        let file = match mood.sign {
            Sign::Named(name) => return Some(icon(name, color, scale).into_any_element()),
            Sign::File(file) => file,
        };
        let path = self.files.get(&file)?;
        let rgba = Rgba::from(color);
        let rgba = [rgba.r, rgba.g, rgba.b, rgba.a].map(|part| (part * 255.).round() as u8);
        let side = (SIDE * scale).round() as u32;
        let mut tints = self.panel.moods.tints.borrow_mut();
        let picture = match tints.get(&(file, rgba, side)) {
            Some(picture) => picture.clone(),
            None => {
                let picture = tint(path, rgba, side)?;
                tints.insert((file, rgba, side), picture.clone());
                picture
            }
        };
        Some(img(picture).flex_none().size(px(SIDE)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_stays_in_the_field_and_pushes_the_words_out() {
        let wide = 321.;
        // Eight moods begin after the words and can be pulled over them.
        assert_eq!(placed(f32::MAX, wide, 8), FADE + FIELD);
        assert_eq!(placed(-500., wide, 8), wide - 240.);
        // Two of them stand at the right.
        assert_eq!(placed(0., wide, 2), wide - 60.);
        assert_eq!(field_at(FADE + FIELD, 50.), (HEIGHT, FADE + FIELD - HEIGHT));
        assert_eq!(field_at(60., 50.), (10., 50.));
        // The last one comes into view, and the first one again.
        let far = shown(7, FADE + FIELD, wide, 8);
        assert!(far + 240. <= wide && far >= wide - 240.);
        assert_eq!(shown(0, wide - 240., wide, 8), wide - 240.);
        assert!(shown(0, -100., wide, 20) >= FADE + SHADE);
    }

    #[test]
    fn moods_are_drawn_in_our_colour() {
        let path = std::env::temp_dir().join(format!("rustgram-mood-{}.png", std::process::id()));
        image::RgbaImage::from_fn(4, 4, |x, _| image::Rgba([255, 255, 255, if x < 2 { 255 } else { 0 }])).save(&path).unwrap();
        let picture = tint(&path, [10, 20, 30, 255], 4).unwrap();
        let bytes = picture.as_bytes(0).unwrap();
        assert_eq!((&bytes[..4], bytes[15]), (&[30, 20, 10, 255][..], 0));
        std::fs::remove_file(path).unwrap();
    }
}
