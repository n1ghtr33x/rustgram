//! How an ad looks: under the messages of a channel, and over the chat with a bot.

use super::{Ad, Menu, Which};
use crate::{
    kit::{
        anim, emoji,
        icons::icon,
        lang::t,
        theme::{accent_fg, c},
    },
    messages::{interact::is_telegram, rich},
    telegram::model::Media,
    ui::{BUBBLE_MAX, Files, LINE, RowContext, Rustgram},
};
use gpui::{
    AnyElement, App, Div, FontWeight, Hsla, MouseButton, MouseDownEvent, ObjectFit, Stateful, WeakEntity, Window,
    canvas, div, img, prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

/// historyFastCloseSize
const ROUND: f32 = 30.;
/// historyPageButtonHeight
const BUTTON: f32 = 36.;
/// sponsoredMessageBarMaxHeight
const BAR_MOST: f32 = 156.;
/// Above and below the words of the bar, and beside them
const BAR_SKIP: f32 = 8.;
const BAR_SIDE: f32 = 16.;
/// No message has such a number: what is selected is not looked for in an ad.
const KEY: (i64, i64) = (0, i64::MIN + 2);

/// Opens the menu of an ad at the pointer.
fn ask(ad: &Ad, which: Which, view: &WeakEntity<Rustgram>) -> impl Fn(gpui::Point<gpui::Pixels>, &mut App) + Clone + 'static {
    let (payer, reported, view) = (ad.payer.clone(), ad.reported, view.clone());
    move |at, cx: &mut App| {
        let menu = Menu { at, which, payer: payer.clone(), reported, told: false, about: true };
        let _ = view.update(cx, |this, cx| {
            this.ads.menu = Some(menu);
            cx.notify();
        });
    }
}

/// A click on a part of an ad, and the right button
fn pressed(part: Stateful<Div>, chat: i64, ad: &Rc<Ad>, media: bool, view: &WeakEntity<Rustgram>) -> Stateful<Div> {
    let (open, pressed) = (view.clone(), ad.clone());
    let ask = ask(ad, Which::Post { chat, id: ad.id }, view);
    part.cursor_pointer()
        .on_click(move |_, window, cx| {
            cx.stop_propagation();
            let _ = open.update(cx, |this, cx| this.ad_press(chat, &pressed, media, window, cx));
        })
        .on_mouse_down(MouseButton::Right, move |event: &MouseDownEvent, _, cx| {
            cx.stop_propagation();
            ask(event.position, cx)
        })
}

fn heights(bounds: gpui::Bounds<gpui::Pixels>) -> (f32, f32) {
    (bounds.top().as_f32(), bounds.bottom().as_f32())
}

/// Notes what can be seen at all where it lies, which has to be outside of
/// everything that cuts the ad itself.
fn sight() -> (Rc<Cell<(f32, f32)>>, impl IntoElement + use<>) {
    let seen = Rc::new(Cell::default());
    let note = seen.clone();
    let look = move |_, window: &mut Window, _: &mut App| note.set(heights(window.content_mask().bounds));
    (seen, canvas(look, |_, _, _, _| {}).absolute().size_0())
}

/// Tells how much of the text that it lies over is in `sight`, which is drawn
/// before it.
fn watch(chat: i64, ad: &Rc<Ad>, sight: Rc<Cell<(f32, f32)>>, view: &WeakEntity<Rustgram>) -> impl IntoElement + use<> {
    let (view, ad) = (view.clone(), ad.clone());
    let look = move |bounds: gpui::Bounds<gpui::Pixels>, _: &mut Window, cx: &mut App| {
        let _ = view.update(cx, |this, cx| this.ad_seen(chat, &ad, heights(bounds), sight.get(), cx));
    };
    canvas(look, |_, _, _, _| {}).absolute().inset_0()
}

/// «What's this?» beside the name: stickersHeaderBadgeFont in a round plate
fn pill(words: &str, color: Hsla) -> Stateful<Div> {
    div()
        .id("ad-pill")
        .relative()
        .flex_none()
        .h(px(16.))
        .px(px(7.))
        .rounded_full()
        .bg(color.opacity(0.15))
        .hover(|s| s.bg(color.opacity(0.25)))
        .text_size(px(10.))
        .line_height(px(16.))
        .font_weight(FontWeight::NORMAL)
        .text_color(color)
        .cursor_pointer()
        .child(words.to_string())
}

/// The text with what is marked in it. Nothing of it can be selected: what
/// lies over it takes the mouse and leaves only the wheel.
fn words(
    chat: i64,
    ad: &Rc<Ad>,
    pictures: Vec<(std::ops::Range<usize>, std::sync::Arc<gpui::RenderImage>)>,
    (text, link): (Hsla, Hsla),
    scale: f32,
    (selecting, view): (&rich::Selected, &WeakEntity<Rustgram>),
) -> Div {
    let look = rich::Look { text, link, mono: c("msgInMonoFg"), bar: c("msgInReplyBarColor"), selection: c("msgInBgSelected") };
    let lid = div().id("ad-text").absolute().inset_0().block_mouse_except_scroll();
    div()
        .relative()
        .child(rich::draw(KEY, &ad.text, &ad.entities, pictures, vec![], None, &[], look, scale, selecting, view))
        .child(pressed(lid, chat, ad, false, view))
}

fn square(ad: &Ad, files: &Files, side: f32, round: f32) -> Option<Div> {
    let path = files.get(&ad.photo?).cloned();
    let picture = path.map(|path| img(path).size_full().rounded(px(round)).object_fit(ObjectFit::Cover));
    Some(div().flex_none().size(px(side)).rounded(px(round)).overflow_hidden().bg(c("windowBgOver")).children(picture))
}

/// What an ad has to show instead of the photo of who pays for it
fn picture(media: &Media, room: f32, context: &RowContext) -> Div {
    let h = (room * media.height / media.width.max(1.)).clamp(60., 320.);
    let size = (room * context.scale, h * context.scale);
    let moving = media.motion.and_then(|file| context.motions.show(file, context.files.get(&file)?, size)).map(img);
    let frame = moving
        .or_else(|| context.files.get(&media.file).map(|path| img(path.clone())))
        .or_else(|| media.preview.clone().map(img));
    div()
        .w(px(room))
        .h(px(h))
        .rounded(px(4.))
        .overflow_hidden()
        .bg(c("windowBgOver"))
        .children(frame.map(|el| el.size_full().rounded(px(4.)).object_fit(ObjectFit::Cover)))
}

/// A row under the messages of a channel. Telegram Desktop shows it as the
/// page behind a link, with the two round buttons of historyFastClose beside it.
pub fn row(ad: &Rc<Ad>, context: &RowContext) -> AnyElement {
    let (chat, view, scale) = (context.chat, &context.view, context.scale);
    let which = Which::Post { chat, id: ad.id };
    let accent = accent_fg(ad.color);
    // msgMargin 16/56, msgPadding 11/8, historyPagePreview.padding 10/5/7/7
    let room = (context.width - 16. - 56.).clamp(182., BUBBLE_MAX);
    let inner = room - 22. - 10. - 7.;
    let about = {
        let (view, payer, reported) = (view.clone(), ad.payer.clone(), ad.reported);
        move |_: &gpui::ClickEvent, window: &mut Window, cx: &mut App| {
            cx.stop_propagation();
            let _ = view.update(cx, |this, cx| this.ad_about(which, payer.clone(), reported, window, cx));
        }
    };
    let name = t(if ad.recommended { "lng_recommended_message_title" } else { "lng_sponsored_message_title" });
    let head = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(accent)
        .child(div().min_w_0().truncate().child(name))
        .when(ad.reported, |el| el.child(pill(t("lng_sponsored_message_revenue_button"), accent).on_click(about)));
    let marks = ad.entities.iter().filter_map(|entity| Some((entity.range.clone(), context.frame(entity)?))).collect();
    let colors = (c("historyTextInFg"), c("historyLinkInFg"));
    let text = div()
        .flex_1()
        .min_w_0()
        .child(head)
        .when(!ad.title.is_empty(), |el| {
            el.child(div().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&ad.title)))
        })
        .when(!ad.text.is_empty(), |el| {
            el.child(words(chat, ad, marks, colors, scale, (&context.selecting, view)))
        });
    let large = ad.media.as_ref().map(|media| {
        pressed(picture(media, inner, context).id("ad-media"), chat, ad, true, view).mb(px(6.))
    });
    // Of two lines, and only where there is nothing larger
    let photo = square(ad, &context.files, 2. * LINE, 4.).filter(|_| large.is_none());
    let outside = !is_telegram(&ad.url);
    let button = div()
        .id("ad-button")
        .relative()
        .mt(px(6.))
        .h(px(BUTTON))
        .border_t_1()
        .border_color(accent.opacity(0.3))
        .flex()
        .items_center()
        .justify_center()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(accent)
        .child(anim::ripple("ripple", None))
        .child(div().min_w_0().truncate().child(emoji::text(&ad.button.to_uppercase())))
        .when(outside, |el| {
            el.child(icon("inline_button_url", accent, scale).absolute().right_0().top(px(5.)))
        });
    let (seen, sight) = sight();
    let frame = div()
        .id("ad-frame")
        .relative()
        .pl(px(10.))
        .pr(px(7.))
        .pt(px(5.))
        .rounded(px(5.))
        .overflow_hidden()
        .bg(accent.opacity(0.1))
        .child(div().absolute().left_0().top_0().h_full().w(px(3.)).bg(accent))
        .children(large)
        .child(
            // Telegram wants to know of the text, and not of the button.
            div().relative().flex().gap(px(8.)).child(text).children(photo).child(watch(chat, ad, seen, view)),
        )
        .when(!ad.button.is_empty(), |el| el.child(pressed(button, chat, ad, false, view)))
        .when(ad.button.is_empty(), |el| el.pb(px(7.)));
    let bubble = div()
        .relative()
        .flex_none()
        .w(px(room))
        .px(px(11.))
        .py(px(8.))
        .rounded(px(16.)) // bubbleRadiusLarge
        .bg(c("msgInBg"))
        .text_color(c("historyTextInFg"))
        .text_size(px(rich::line_height() / 18. * 13.))
        .line_height(px(rich::line_height()))
        .shadow(vec![gpui::BoxShadow::new(px(0.), px(2.), c("msgInShadow"))])
        .child(pressed(frame, chat, ad, false, view));
    div()
        .id(("ad", ad.id as u64))
        .w_full()
        .pl(px(16.))
        .pt(px(6.))
        .pb(px(2.))
        .flex()
        .items_end()
        .gap(px(6.))
        .child(sight)
        .child(bubble)
        .child(rounds(ad, which, view, scale))
        .into_any_element()
}

/// The cross and the dots beside an ad: drawRightAction
fn rounds(ad: &Ad, which: Which, view: &WeakEntity<Rustgram>, scale: f32) -> Div {
    let round = |id: &'static str, name: &'static str| {
        div()
            .id(id)
            .relative()
            .size(px(ROUND))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(anim::ripple("ripple", Some(ROUND / 2.)))
            .child(icon(name, c("msgServiceFg"), scale))
    };
    let (hide, ask) = (view.clone(), ask(ad, which, view));
    div()
        .flex_none()
        .rounded(px(ROUND / 2.))
        .bg(crate::kit::backdrop::service_bg())
        .child(round("ad-hide", "box_button_close").on_click(move |_, _, cx| {
            let _ = hide.update(cx, |this, cx| this.ad_hide(which, cx));
        }))
        .when(ad.reported, |el| {
            el.child(round("ad-more", "title_menu_dots").on_click(move |event, _, cx| ask(event.position(), cx)))
        })
}

impl Rustgram {
    /// The ad over the open chat with a bot, and how high its bar is:
    /// FillSponsoredMessageBar.
    pub fn ad_bar(&self, width: f32, scale: f32, window: &Window, cx: &mut gpui::Context<Self>) -> (f32, Option<Stateful<Div>>) {
        self.ad_watch(cx);
        let (chat, premium) = (self.selected, self.has_premium());
        let chat = chat.filter(|_| self.thread.is_none() && !self.rows.is_empty());
        let Some((chat, ad)) = chat.and_then(|chat| Some((chat, self.ads.first(chat, premium).filter(|_| self.ad_of_bot(chat))?))) else {
            return (BAR_MOST, None);
        };
        let view = cx.weak_entity();
        let which = Which::Post { chat, id: ad.id };
        let side = 3. * LINE;
        let right = if ad.photo.is_some() { side + BAR_SIDE } else { 40. };
        let room = rich::measure(KEY, &ad.text, &ad.entities, width - 2. * BAR_SIDE - right, &self.selecting, window);
        // A longer text is scrolled, and whole lines of it are shown at first.
        let line = rich::line_height();
        let most = ((BAR_MOST - 2. * BAR_SKIP - LINE) / line).floor();
        let longer = room.lines as f32 > most;
        let high = 2. * BAR_SKIP + (LINE + (room.lines as f32).clamp(1., most) * line).max(side);
        let accent = c("windowActiveTextFg");
        // BadgeButton: what can be complained of is explained, the rest is hidden.
        let words_of = if ad.reported { "lng_sponsored_message_revenue_button" } else { "lng_sponsored_top_bar_hide" };
        let (payer, reported) = (ad.payer.clone(), ad.reported);
        let badge = pill(t(words_of), accent).on_click(cx.listener(move |this, _, window, cx| {
            cx.stop_propagation();
            match reported {
                true => this.ad_about(which, payer.clone(), reported, window, cx),
                false => this.ad_hide(which, cx),
            }
        }));
        let name = t(if ad.recommended { "lng_recommended_message_title" } else { "lng_sponsored_message_title" });
        let head = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_none().text_color(accent).child(name))
            .child(div().min_w_0().truncate().child(emoji::text(&ad.title)))
            .child(badge);
        let hide = || {
            div()
                .id("ad-hide")
                .relative()
                .flex_none()
                .size(px(28.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(anim::ripple_of("ripple", anim::Shape::Circle(14.), "windowBgOver"))
                .child(icon("dialogs_cancel_search", c("menuIconFg"), scale))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.ad_hide(which, cx);
                }))
        };
        let pictures = ad.entities.iter().filter_map(|entity| match entity.kind {
            rich::Kind::Custom(id) => {
                let file = self.custom.get(&id)?.media.as_ref()?.motion?;
                let motions = self.motions.of(crate::media::power::EMOJI_CHAT);
                Some((entity.range.clone(), motions.show(file, self.files.get(&file)?, (LINE * scale, LINE * scale))?))
            }
            _ => None,
        });
        let colors = (c("windowFg"), c("windowActiveTextFg"));
        let text = words(chat, ad, pictures.collect(), colors, scale, (&self.selecting, &view));
        let (seen, sight) = sight();
        // `sight` is in the part that scrolls, which is all that is ever seen of the text.
        let part = div()
            .id("ad-bar-part")
            .max_h(px(high - 2. * BAR_SKIP))
            .overflow_y_scroll()
            .when(longer, |el| el.pr(px(10.))) // clear of the scroll bar
            .child(sight)
            .child(div().relative().child(head).child(text).child(watch(chat, ad, seen, &view)));
        let photo = square(ad, &self.files, side, 6.);
        let none = photo.is_none();
        let bar = div()
            .id("ad-bar")
            .h(px(high))
            .pl(px(BAR_SIDE))
            .pr(px(if none { 6. } else { BAR_SIDE }))
            .flex()
            .items_center()
            .gap(px(BAR_SIDE))
            .overflow_hidden()
            .bg(c("historyPinnedBg"))
            .border_b_1()
            .border_color(c("shadowFg"))
            .text_color(c("windowFg"))
            .child(div().flex_1().min_w_0().child(if longer {
                crate::kit::scroll::scrolled("ad-bar-scroll", part, |bar| bar.solid()).into_any_element()
            } else {
                part.into_any_element()
            }))
            .children(photo)
            .when(none, |el| el.child(hide()));
        (high, Some(pressed(bar, chat, ad, false, &view)))
    }
}
