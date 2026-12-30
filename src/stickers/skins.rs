//! Choosing the tone of skin of an emoji in the panel: EmojiColorPicker.

use super::{
    options::{set_skin, skin_chosen},
    panel::{EMOJI_COLUMNS, EMOJI_HEIGHT, INNER},
};
use crate::{
    kit::{anim, emoji, icons::icon, lang::t, theme::c},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, Div, MouseButton, WeakEntity, deferred, div, prelude::*, px};

const CELL: f32 = INNER / EMOJI_COLUMNS as f32;
const PADDING: f32 = 8.; // emojiColorsPadding
/// Itself, a line and its five tones
const WIDTH: f32 = 6. * CELL + 4. * PADDING + 1.;
const HEIGHT: f32 = EMOJI_HEIGHT + 2. * PADDING;
/// The words that all emoji change, with emojiPanColorAllPadding
const LABEL: f32 = 6. + 16. - 1.;
/// How far below the top of an emoji the picker ends, or above its bottom
/// begins, and the same for the button in a head of 33: showPicker with
/// emojiPanMargins and emojiPanRadius
const PLACES: [(f32, f32); 2] = [(EMOJI_HEIGHT + 2., EMOJI_HEIGHT + 2.), (25., 36.)];

/// The emoji whose tone is being chosen
#[derive(Clone, PartialEq)]
pub struct Skins {
    /// Without a tone
    plain: u16,
    /// The tone goes to every emoji.
    all: bool,
    /// Where it lies in the list
    pub at: (usize, usize),
    /// There is no room above.
    below: bool,
}

impl Rustgram {
    /// An emoji of the list is pressed that may have a tone.
    pub fn skin_press(&mut self, index: u16, at: (usize, usize), cx: &mut Context<Self>) {
        let plain = emoji::plain(index);
        if emoji::tones(plain).is_none() {
            return;
        }
        // The first time the tones are there at once.
        if skin_chosen(plain).is_none() {
            self.skin_open(plain, false, at, cx);
        } else {
            self.panel_hold(cx, move |this, cx| this.skin_open(plain, false, at, cx));
        }
    }

    pub fn skin_open(&mut self, plain: u16, all: bool, at: (usize, usize), cx: &mut Context<Self>) {
        let need = HEIGHT + if all { LABEL } else { 0. };
        let list = &self.panel.emoji;
        let above = list.bounds_for_item(at.0).map(|row| row.top() - list.viewport_bounds().top());
        let below = above.is_some_and(|room| room < px(need));
        self.panel.skins = Some(Skins { plain, all, at, below });
        cx.notify();
    }

    pub fn skin_close(&mut self, cx: &mut Context<Self>) {
        if self.panel.skins.take().is_some() {
            cx.notify();
        }
    }

    /// The mouse lets go. What was held open closes; what one click has opened
    /// waits for another one.
    pub fn skin_release(&mut self, cx: &mut Context<Self>) {
        if self.panel.skins.as_ref().is_some_and(|skins| skins.all || skin_chosen(skins.plain).is_some()) {
            self.skin_close(cx);
        }
    }
}

/// The tones above what is pressed, which this is a child of.
pub fn picker(skins: &Skins, seen: Option<f32>, wide: f32, scale: f32, view: &WeakEntity<Rustgram>) -> AnyElement {
    let Skins { plain, all, at, below } = skins.clone();
    let tones = emoji::tones(plain).unwrap_or([plain; 6]);
    let cell = |tone: usize| {
        let view = view.clone();
        div()
            .id(("skin", tone))
            .flex_none()
            .w(px(CELL))
            .h(px(EMOJI_HEIGHT))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.)) // emojiPanRadius
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(emoji::picture(tones[tone], 24., scale))
            .on_mouse_up(MouseButton::Left, move |_, window, cx| {
                let _ = view.update(cx, |this, cx| {
                    set_skin(plain, tone, all);
                    this.skin_close(cx);
                    match all {
                        true => this.change_layout(|_| (), cx),
                        // This writes the choice down too.
                        false => this.insert_emoji(emoji::symbol(tones[tone]), window, cx),
                    }
                });
            })
    };
    // It goes from edge to edge of the panel with the emoji in its row, and
    // the button for all is at the right.
    let (from, part) = match all {
        true => (0., 1.),
        false => (at.1 as f32 * wide / EMOJI_COLUMNS as f32, at.1 as f32 / (EMOJI_COLUMNS - 1) as f32),
    };
    let left = part * (wide + 14. + 11. - WIDTH - 20.) - 4. - from;
    let out = view.clone();
    let body = div()
        .absolute()
        .left(px(left))
        .map(|el| match below {
            true => el.top(px(PLACES[usize::from(all)].1)),
            false => el.bottom(px(PLACES[usize::from(all)].0)),
        })
        .w(px(WIDTH))
        .occlude()
        .rounded(px(8.))
        .bg(c("emojiPanBg"))
        .shadow(crate::kit::shadow::menu())
        .on_mouse_down_out(move |_, _, cx| {
            let _ = out.update(cx, |this, cx| this.skin_close(cx));
        })
        .when(all, |el| {
            let label = div().h(px(LABEL)).pt(px(6.)).text_center().text_size(px(12.));
            el.child(label.text_color(c("windowSubTextFg")).child(t("lng_emoji_color_all")))
        })
        .child(
            div()
                .p(px(PADDING))
                .flex()
                .child(cell(0))
                .child(div().mx(px(PADDING)).w(px(1.)).h(px(EMOJI_HEIGHT)).bg(c("shadowFg")))
                .children((1..6).map(cell)),
        )
        .children(anim::with_seen(seen, anim::shield));
    let shown = || anim::show_as("skins-in", anim::FADE_WRAP_DURATION, anim::linear, body, |el, t| el.opacity(t));
    deferred(anim::with_seen(seen, shown)).with_priority(1).into_any_element()
}

/// The button for the tone of all emoji, in the head of the people:
/// emojiPanColorAll
pub fn all_button(row: usize, open: bool, scale: f32, view: &WeakEntity<Rustgram>) -> Div {
    let view = view.clone();
    let color = if open { "smallCloseIconFgOver" } else { "smallCloseIconFg" };
    let button = div()
        .id("skin-all")
        .group("skin-all")
        .relative()
        .size(px(24.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(anim::ripple("ripple", Some(12.)))
        .child(icon("emoji_emoji_skin", c(color), scale))
        .on_click(move |_, _, cx| {
            let hand = emoji::isolated("👋").map_or(0, |found| found[0]);
            let _ = view.update(cx, |this, cx| this.skin_open(hand, true, (row, 0), cx));
        });
    // emojiPanColorAllSkip, emojiPanRemoveTop
    div().absolute().right(px(9.)).top(px(9.)).child(button)
}
