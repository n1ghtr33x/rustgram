//! Small pieces that many screens use.

use super::*;
use crate::{
    kit::anim,
    kit::icons::icon,
    telegram::model::{
        self,
    },
    kit::theme::{c, userpic},
};
use gpui::{
    AnyElement, App, Div, FontWeight, Hsla, MouseButton, ObjectFit, Pixels, Point,
    SharedString, Stateful, Window, anchored, deferred, div, img, linear_color_stop, linear_gradient, px,
};
use std::path::PathBuf;

pub fn avatar(id: i64, title: &str, photo: Option<&PathBuf>, size: f32) -> Div {
    rounded_avatar(id, title, photo, size, size / 2.)
}

pub fn rounded_avatar(id: i64, title: &str, photo: Option<&PathBuf>, size: f32, round: f32) -> Div {
    let base = div().flex_none().size(px(size)).rounded(px(round));
    if let Some(path) = photo {
        return base.child(
            img(path.clone()).size_full().rounded(px(round)).object_fit(ObjectFit::Cover),
        );
    }
    let (top, bottom) = userpic(id);
    base.flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
        .text_size(px((size * 13. / 33.).floor()))
        .line_height(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("historyPeerUserpicFg"))
        .child(model::initials(title))
}

pub fn badge(text: String, bg: Hsla, fg: Hsla, height: f32) -> Div {
    div()
        .flex_none()
        .h(px(height))
        .min_w(px(height))
        .rounded(px(height / 2.))
        .flex()
        .items_center()
        .justify_center()
        .bg(bg)
        .text_color(fg)
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(text)
}

/// The rounded plate used for dates and other service texts.
pub fn service(text: impl Into<SharedString>) -> Div {
    plate().child(text.into())
}

pub fn plate() -> Div {
    div()
        .px(px(12.)) // msgServicePadding
        .pt(px(3.))
        .pb(px(4.))
        .rounded(px(12.5))
        .bg(crate::kit::backdrop::service_bg())
        .text_color(c("msgServiceFg"))
        .font_weight(FontWeight::SEMIBOLD)
}

/// An entry of popupMenuWithIcons.
pub fn menu_item(
    id: impl Into<gpui::ElementId>,
    name: &'static str,
    label: impl Into<SharedString>,
    scale: f32,
) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .pl(px(54.)) // itemPadding
        .pr(px(17.))
        .py(px(8.))
        .cursor_pointer()
        .hover(|s| s.bg(c("windowBgOver")))
        .child(crate::kit::anim::ripple("ripple", None))
        .child(icon(name, c("menuIconFg"), scale).absolute().left(px(15.)).top(px(5.)))
        .child(label.into())
}

/// A menu at a point of the window, with what to do on a click outside.
pub fn popup(
    at: Point<Pixels>,
    items: Vec<Stateful<Div>>,
    close: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    deferred(
        anchored().position(at).snap_to_window().child(anim::show(
            SharedString::from(format!("popup-{}-{}", at.x.as_f32(), at.y.as_f32())),
            anim::QUICK,
            div()
                .relative()
                .occlude()
                .min_w(px(156.)) // widthMin
                .py(px(5.)) // scrollPadding
                .rounded(px(8.))
                .bg(c("boxBg"))
                .text_color(c("windowFg"))
                .whitespace_nowrap()
                .shadow_lg()
                .on_mouse_down_out(close)
                .children(items)
                .children(anim::shield()),
            |el, t| el.opacity(t).top(px(-10. * (1. - t))),
        )),
    )
    .with_priority(1)
    .into_any_element()
}

pub fn play_circle(name: &'static str, scale: f32) -> Div {
    div()
        .absolute()
        .size(px(PLAY))
        .rounded(px(PLAY / 2.))
        .bg(c("msgDateImgBg"))
        .flex()
        .items_center()
        .justify_center()
        .child(icon(name, c("historyFileThumbIconFg"), scale))
}

pub fn length_plate(text: String) -> Div {
    div()
        .absolute()
        .left(px(4.)) // msgDateImgDelta
        .top(px(4.))
        .h(px(LINE + 4.))
        .px(px(8.)) // msgDateImgPadding
        .py(px(2.))
        .rounded(px(11.))
        .whitespace_nowrap()
        .bg(c("msgDateImgBg"))
        .text_color(c("msgDateImgFg"))
        .child(text)
}

/// A click target styled like Telegram's default active button.
pub fn active_button(id: &'static str, label: impl Into<SharedString>) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(42.))
        .px(px(28.))
        .rounded(px(6.))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .bg(c("activeButtonBg"))
        .hover(|s| s.bg(c("activeButtonBgOver")))
        .text_color(c("activeButtonFg"))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(label.into())
}
