//! Rows, switches and headings that all pages are made of.

use super::*;
use crate::{
    kit::icons::icon,
    kit::theme::c,
};
use gpui::{
    Div, FontWeight, SharedString,
    Stateful, div, px,
};

pub use crate::kit::toggles::{radio, switch, switch_of};

/// settingsButtonNoIcon
pub fn plain_row(id: impl Into<SharedString>) -> Stateful<Div> {
    let row = div()
        .id(id.into())
        .relative()
        .flex_none()
        .min_h(px(40.))
        .px(px(22.))
        .py(px(10.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .cursor_pointer()
        .hover(|s| s.bg(c("windowBgOver")))
        .child(crate::kit::anim::ripple("ripple", None));
    // settings_key_navigation.cpp: the arrows go from row to row, and Enter
    // or the space bar press the one they are at.
    crate::ui::key_stop(row, "windowBgOver")
}

pub fn row(id: impl Into<SharedString>, label: impl Into<SharedString>, value: String) -> Stateful<Div> {
    plain_row(id)
        .child(div().min_w_0().truncate().child(label.into()))
        .child(div().flex_none().text_color(c("windowActiveTextFg")).child(value))
}

/// settingsButton
pub fn page_row(
    id: &'static str,
    name: &'static str,
    label: &'static str,
    value: String,
    scale: f32,
) -> Stateful<Div> {
    row(id, label, value)
        .pl(px(60.))
        .child(icon(name, c("menuIconFg"), scale).absolute().left(px(20.)).top(px(8.)))
}

pub fn toggle(id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
    plain_row(id).child(div().min_w_0().child(label)).child(switch(format!("{id}-switch"), on))
}

pub fn toggle_named(id: String, label: String, on: bool) -> Stateful<Div> {
    let switch = switch(format!("{id}-switch"), on);
    plain_row(id).child(div().min_w_0().truncate().child(crate::kit::emoji::text(&label))).child(switch)
}

pub fn choice(id: impl Into<SharedString>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    plain_row(id).justify_start().child(radio("radio", on)).child(div().min_w_0().child(label.into()))
}

pub fn head(label: &'static str) -> Div {
    div()
        .flex_none()
        .px(px(22.))
        .pt(px(14.))
        .pb(px(6.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("windowActiveTextFg"))
        .child(label)
}

pub fn note(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(px(22.))
        .pt(px(4.))
        .pb(px(12.))
        .text_color(c("windowSubTextFg"))
        .child(text.into())
}

pub fn gap() -> Div {
    div().flex_none().h(px(10.)).bg(c("boxDividerBg"))
}

pub fn danger(id: &'static str, label: &'static str) -> Stateful<Div> {
    plain_row(id).text_color(c("attentionButtonFg")).child(label)
}
