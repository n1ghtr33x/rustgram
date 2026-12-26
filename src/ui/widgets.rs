//! Small pieces that many screens use.

use super::*;
use crate::{
    app::keys::Keys,
    kit::anim,
    kit::icons::icon,
    telegram::model::{
        self,
    },
    kit::theme::{c, userpic},
};
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, Hsla, MouseButton, ObjectFit, Pixels, Point,
    SharedString, Stateful, Window, anchored, deferred, div, img, linear_color_stop, linear_gradient, px,
};
use std::{cell::RefCell, path::PathBuf};

thread_local! {
    /// The focus of the open menu: the arrows go from one of its entries to
    /// the next. A window has one menu at a time.
    static MENU_FOCUS: RefCell<Option<FocusHandle>> = const { RefCell::new(None) };
}

/// The focus that every menu is drawn with
pub fn menu_focus(cx: &App) -> FocusHandle {
    MENU_FOCUS.with_borrow_mut(|focus| focus.get_or_insert_with(|| cx.focus_handle()).clone())
}

/// Lets the keys reach a button: Tab and the arrows stop at it, and Enter or
/// the space bar press it. A click leaves the focus where it was: an element
/// that can have the focus would take it otherwise.
pub fn key_stop(button: Stateful<Div>, over: &'static str) -> Stateful<Div> {
    button
        .tab_index(0)
        .focus_visible(move |s| s.bg(c(over)))
        .on_any_mouse_down(|_, window, _| window.prevent_default())
}

/// Moves the focus to the next stop inside a menu or a box, or to the one
/// before, round and round: the keys never leave it.
pub fn step_focus(forward: bool, within: &FocusHandle, window: &mut Window, cx: &mut App) {
    let before = window.focused(cx);
    // ponytail: GPUI knows the stops of the whole window only, so the ones
    // outside are passed by; a window has far fewer of them than this.
    for _ in 0..512 {
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if within.contains_focused(window, cx) && !within.is_focused(window) {
            return;
        }
    }
    // Nothing inside can have the focus.
    if let Some(before) = before {
        window.focus(&before, cx);
    }
}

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
        .bg(c("msgServiceBg"))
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
    // menu.cpp and popup_menu.cpp: the arrows go through the entries, and
    // Enter or the space bar press the one they are at.
    let focus = MENU_FOCUS.with_borrow(|focus| focus.clone());
    let items = items.into_iter().map(|item| key_stop(item, "windowBgOver"));
    deferred(
        anchored().position(at).snap_to_window().child(anim::show(
            SharedString::from(format!("popup-{}-{}", at.x.as_f32(), at.y.as_f32())),
            anim::QUICK,
            div()
                // The focus is for the arrows; a click must not bring it here,
                // where it would stay after the menu is gone.
                .when_some(focus, |el, focus| el.track_focus(&focus))
                .on_any_mouse_down(|_, window, _| window.prevent_default())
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

impl Rustgram {
    /// Whether a menu is open: the arrows, Enter and the space bar are its own.
    pub fn key_has_menu(&self) -> bool {
        self.menu.is_some()
            || self.chat_menu.is_some()
            || self.folder_menu.is_some()
            || self.field_menu.is_some()
            || self.send_menu.is_some()
            || self.filter_menu.is_some()
            || self.member_menu.is_some()
            || self.thing_menu.is_some()
            || self.profile_menu.is_some()
            || self.commands_open.is_some()
            || self.recent.menu.is_some()
            || self.albums.menu.is_some()
            || self.sets.menu.is_some()
            || self.forums.menu.is_some()
            || self.chat_list.archive_menu.is_some()
    }

    /// A key while a menu is open. The entry with the focus is pressed by
    /// GPUI itself when Enter or the space bar goes up.
    pub fn menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let menu = menu_focus(cx);
        let inside = menu.contains_focused(window, cx);
        match key {
            "up" | "down" => {
                if !inside {
                    // The focus comes back when the menu is gone.
                    let before = window.focused(cx);
                    cx.global_mut::<Keys>().before_menu = before;
                    window.focus(&menu, cx);
                }
                step_focus(key == "down", &menu, window, cx);
            }
            // Without an entry there is nothing to press, and nothing behind
            // the menu may take the key.
            "enter" | "space" => return !inside,
            _ => return false,
        }
        cx.notify();
        true
    }

    /// Gives the focus back after a menu that the arrows went into is gone.
    pub fn key_leave_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.key_has_menu() {
            return;
        }
        let menu = menu_focus(cx);
        let now = window.focused(cx);
        let inside = now.as_ref().is_some_and(|now| *now == menu || menu.contains(now, window));
        let went = cx.global::<Keys>().before_menu.is_some();
        // An entry may have given the focus to something of its own.
        if inside || (went && now.is_none()) {
            let before = cx.global_mut::<Keys>().before_menu.take();
            window.focus(&before.unwrap_or_else(|| self.root_focus.clone()), cx);
        } else if went {
            cx.global_mut::<Keys>().before_menu = None;
        }
    }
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
