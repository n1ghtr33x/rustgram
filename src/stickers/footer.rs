//! What stands below the stickers of the panel: a button for the settings and
//! the pictures of the sets in a strip that can be pulled: StickersListFooter.

use super::panel::Panel;
use crate::{
    kit::{anim, icons::icon, theme::c},
    settings::window::Page,
    ui::{Rustgram, avatar},
};
use gpui::{
    Context, Div, Hsla, ListOffset, MouseButton, MouseDownEvent, MouseMoveEvent, ObjectFit, Pixels, ScrollHandle,
    Window, div, img, linear_color_stop, linear_gradient, point, prelude::*, px,
};
use std::{cell::Cell, time::Instant};

pub const HEIGHT: f32 = 36.; // footer
const STEP: f32 = 30.; // iconWidth
const AREA: f32 = 28.; // iconArea
const SKIP: f32 = 3.; // iconSkip
/// stickerIconMove
const MOVE: u64 = 400;
/// QApplication::startDragDistance
const PULLED: f32 = 10.;

/// What a part of the list of stickers is
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The favourite ones and the recent ones share a sign.
    Recent,
    /// The set of the open group
    Group,
    /// A set by its number
    Set(i64),
    /// Usual emoji, with the icon for them
    Category(&'static str),
}

/// A part of the list of stickers; each has one head there.
#[derive(Clone, Debug)]
pub struct Part {
    pub kind: Kind,
    /// The short name of a set, as in links
    pub name: String,
    pub title: String,
    /// The file of the picture for it
    pub cover: i32,
    /// Whether it is one of the user's own sets, and not one that is offered
    pub mine: bool,
}

impl Part {
    /// A set of the made-up chats
    pub fn made_up(id: i64, title: &str, mine: bool) -> Self {
        Self { kind: Kind::Set(id), name: format!("primer_{id}"), title: title.into(), cover: 2, mine }
    }

    /// A part that is no set
    pub fn plain(kind: Kind, title: &str) -> Self {
        Self { kind, name: String::new(), title: title.into(), cover: 0, mine: true }
    }
}

/// Where the strip is and where it goes
#[derive(Default)]
pub struct Strip {
    scroll: ScrollHandle,
    /// The part whose picture was the chosen one in the last frame
    at: Cell<Option<usize>>,
    glide: Cell<Option<(f32, f32, Instant)>>,
    /// Where the mouse has pressed it, where it was then, and whether it was pulled
    pull: Option<(Pixels, Pixels, bool)>,
}

/// How far the strip is scrolled with a picture in its middle
fn middle(at: usize, view: f32, most: f32) -> f32 {
    (SKIP + (at as f32 + 0.5) * STEP - view / 2.).clamp(0., most.max(0.))
}

impl Strip {
    /// Brings the picture of the part that is on the screen to the middle.
    fn step(&self, at: usize, window: &mut Window) {
        let now = self.scroll.offset().x.as_f32();
        let (view, most) = (self.scroll.bounds().size.width.as_f32(), self.scroll.max_offset().x.as_f32().abs());
        // Before the first frame it has no size.
        if view > 0. && self.at.replace(Some(at)) != Some(at) {
            self.glide.set(Some((now, -middle(at, view, most), Instant::now())));
        }
        if let Some((from, to, start)) = self.glide.get() {
            let t = anim::progress(start, MOVE);
            self.scroll.set_offset(point(px(from + (to - from) * t), px(0.)));
            if t >= 1. {
                self.glide.set(None);
            } else {
                window.request_animation_frame();
            }
        }
    }
}

impl Panel {
    /// The part that the row at the top of the list belongs to
    pub fn part_at(&self, row: usize) -> Option<usize> {
        self.heads().iter().filter(|head| **head <= row).count().checked_sub(1)
    }
}

impl Rustgram {
    pub fn panel_footer(&self, scale: f32, window: &mut Window, cx: &mut Context<Self>) -> Option<Div> {
        let panel = &self.panel;
        let marks = panel.marks();
        if marks.is_empty() || !panel.query.is_empty() {
            return None;
        }
        let current = panel.part_at(panel.list().logical_scroll_top().item_ix).unwrap_or(0);
        panel.strip.step(current, window);
        let bg = c("emojiPanCategories");
        let covers = marks.iter().map(|(_, cover)| *cover);
        let missing: Vec<i32> = covers.filter(|file| *file != 0 && !self.files.contains_key(file)).collect();
        if !missing.is_empty() {
            let view = cx.weak_entity();
            cx.defer(move |cx| {
                let _ = view.update(cx, |this, cx| this.want_files(&missing, cx));
            });
        }
        let cells = marks.iter().enumerate().map(|(at, (kind, cover))| {
            let color = c(if at == current { "emojiSubIconFgActive" } else { "emojiIconFg" });
            let picture = match *kind {
                Kind::Category(name) => icon(name, color, scale).into_any_element(),
                Kind::Recent => icon("emoji_emoji_recent", color, scale).into_any_element(),
                Kind::Group => {
                    let chat = self.selected.and_then(|id| self.chat(id));
                    let photo = chat.and_then(|chat| chat.photo.as_ref());
                    let (id, title) = chat.map_or((0, ""), |chat| (chat.id, chat.title.as_str()));
                    avatar(id, title, photo, AREA).into_any_element()
                }
                Kind::Set(_) => match self.files.get(cover) {
                    Some(path) => img(path.clone())
                        .size(px(AREA))
                        .rounded(px(8.)) // emojiPanRadius
                        .object_fit(ObjectFit::Contain)
                        .into_any_element(),
                    None => icon("menu_stickers", color, scale).into_any_element(),
                },
            };
            div()
                .id(("set-icon", at))
                .flex_none()
                .w(px(STEP))
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(picture)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if !this.panel.strip.pull.take().is_some_and(|(.., pulled)| pulled) {
                        this.panel_show_part(at);
                        cx.notify();
                    }
                }))
        });
        let chosen = div().absolute().top(px((HEIGHT - AREA) / 2.)).size(px(AREA)).rounded(px(8.)).bg(c("windowBgRipple"));
        let x = SKIP + current as f32 * STEP + (STEP - AREA) / 2.;
        let chosen = anim::follow("set-chosen", [x], MOVE, chosen, |el, [x]| el.left(px(x)));
        let strip = div()
            .id("set-strip")
            .size_full()
            .relative()
            .overflow_x_scroll()
            .track_scroll(&panel.strip.scroll)
            .flex()
            .px(px(SKIP))
            .child(chosen)
            .children(cells)
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.panel.strip.glide.set(None);
                cx.notify();
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, event: &MouseDownEvent, _, _| {
                let strip = &mut this.panel.strip;
                strip.glide.set(None);
                strip.pull = Some((event.position.x, strip.scroll.offset().x, false));
            }))
            .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                let strip = &mut this.panel.strip;
                let Some((mouse, from, pulled)) = &mut strip.pull else { return };
                if event.pressed_button != Some(MouseButton::Left) {
                    strip.pull = None;
                    return;
                }
                let by = event.position.x - *mouse;
                *pulled |= by.abs() >= px(PULLED);
                if *pulled {
                    let most = -strip.scroll.max_offset().x.abs();
                    let to = (*from + by).clamp(most, px(0.));
                    strip.scroll.set_offset(point(to, px(0.)));
                    cx.notify();
                }
            }));
        // stickerIconsFade: more of them lie past an edge.
        let (at, most) = (panel.strip.scroll.offset().x, panel.strip.scroll.max_offset().x.abs());
        let none = Hsla { a: 0., ..bg };
        let fade = |angle: f32| {
            let fade = linear_gradient(angle, linear_color_stop(bg, 0.), linear_color_stop(none, 1.));
            div().absolute().top_0().bottom_0().w(px(16.)).bg(fade)
        };
        let settings = div()
            .id("set-settings")
            .flex_none()
            .ml(px(SKIP))
            .w(px(STEP))
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon("emoji_emoji_settings", c("emojiIconFg"), scale))
            .on_click(cx.listener(|this, _, window, cx| this.panel_settings(window, cx)));
        Some(
            div().flex_none().h(px(HEIGHT)).flex().bg(bg).child(settings).child(
                div()
                    .relative()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .child(strip)
                    .when(at < px(-0.5), |el| el.child(fade(90.).left_0()))
                    .when(at > px(0.5) - most, |el| el.child(fade(270.).right_0())),
            ),
        )
    }

    /// Scrolls the list to a part of it.
    fn panel_show_part(&mut self, at: usize) {
        if let Some(row) = self.panel.heads().get(at).copied() {
            self.panel.list().scroll_to(ListOffset { item_ix: row, offset_in_item: px(0.) });
        }
    }

    /// The settings of stickers and emoji, from the panel
    fn panel_settings(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.panel.open = false;
        self.open_settings(window, cx);
        self.turn_to(Page::Stickers, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::middle;

    #[test]
    fn the_chosen_set_comes_to_the_middle() {
        // Twenty pictures in a place for ten
        let (view, most) = (300., 306.);
        assert_eq!(middle(0, view, most), 0.);
        assert_eq!(middle(10, view, most), 168.);
        assert_eq!(middle(19, view, most), most);
        assert_eq!(middle(3, view, -5.), 0.);
    }}
