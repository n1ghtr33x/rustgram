//! Small pieces that many screens use.

use super::*;
use crate::{
    app::keys::Keys,
    kit::anim,
    kit::icons::icon,
    telegram::model::{
        self,
    },
    kit::theme::{self, c, userpic},
};
use gpui::{
    AnyElement, App, Context, Div, FocusHandle, FontWeight, Hsla, MouseButton, ObjectFit, Pixels, Point,
    SharedString, Stateful, Window, anchored, deferred, div, img, linear_color_stop, linear_gradient, px,
};
use std::{
    cell::{Cell, RefCell},
    path::PathBuf,
};

thread_local! {
    /// The focus of the open menu: the arrows go from one of its entries to
    /// the next. A window has one menu at a time.
    static MENU_FOCUS: RefCell<Option<FocusHandle>> = const { RefCell::new(None) };
    /// Whether the frame that is being made has a menu in it
    static MENU_DRAWN: Cell<bool> = const { Cell::new(false) };
    /// How high the window of that frame is
    static MENU_ROOM: Cell<f32> = const { Cell::new(0.) };
    /// The focus around the rows of the settings, so that Tab and the arrows
    /// stay among them
    static PAGE_FOCUS: RefCell<Option<FocusHandle>> = const { RefCell::new(None) };
}

/// The focus that every menu is drawn with
pub fn menu_focus(cx: &App) -> FocusHandle {
    MENU_FOCUS.with_borrow_mut(|focus| focus.get_or_insert_with(|| cx.focus_handle()).clone())
}

/// The focus that the page of the settings is drawn with
pub fn page_focus(cx: &App) -> FocusHandle {
    PAGE_FOCUS.with_borrow_mut(|focus| focus.get_or_insert_with(|| cx.focus_handle()).clone())
}

/// How high a list in a box may be: `most`, or what the window leaves beside
/// the title, the buttons and the margins of the box, which take `around`.
pub fn list_room(around: f32, most: f32) -> f32 {
    (MENU_ROOM.get() - around).clamp(120., most)
}

/// A new frame begins, and no menu has been drawn into it yet.
pub fn begin_menus(window: &Window) {
    MENU_DRAWN.set(false);
    MENU_ROOM.set(window.viewport_size().height.as_f32());
    crate::kit::scroll::begin_stops(window);
}

/// Whether a menu is in the window, so that the keys are its own. Every menu
/// is drawn by `popup`; one that is fading away has no keys any more.
pub fn menu_shown(window: &Window, cx: &App) -> bool {
    menu_focus(cx).is_rendered(window)
}

/// Lets the keys reach a button: Tab and the arrows stop at it, and Enter or
/// the space bar press it. A click leaves the focus where it was, as the
/// buttons of Telegram Desktop do: an element that can have the focus would
/// take it otherwise, out of the text field beside it.
pub fn key_stop(button: Stateful<Div>, over: &'static str) -> Stateful<Div> {
    button
        .tab_index(0)
        .focus_visible(move |s| s.bg(c(over)).text_bg(gpui::transparent_black()))
        .child(crate::kit::scroll::stop_mark())
        .on_any_mouse_down(|_, window, _| window.prevent_default())
}

/// Moves the focus to the next stop inside a menu or a box, or to the one
/// before, round and round: the keys never leave it. Says whether it has come
/// past an end; the window always has other stops between the two.
pub fn step_focus(forward: bool, within: &FocusHandle, window: &mut Window, cx: &mut App) -> bool {
    let before = window.focused(cx);
    let mut past = false;
    // ponytail: GPUI knows the stops of the whole window only, so the ones
    // outside are passed by; a window has far fewer of them than this.
    for _ in 0..512 {
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        if within.contains_focused(window, cx) && !within.is_focused(window) {
            crate::kit::scroll::show_stop(window);
            return past;
        }
        past = true;
    }
    // Nothing inside can have the focus.
    if let Some(before) = before {
        window.focus(&before, cx);
    }
    past
}

pub fn avatar(id: i64, title: &str, photo: Option<&PathBuf>, size: f32) -> Div {
    rounded_avatar(id, title, photo, size, size / 2.)
}

pub fn rounded_avatar(id: i64, title: &str, photo: Option<&PathBuf>, size: f32, round: f32) -> Div {
    if let Some(path) = photo {
        let photo = img(path.clone()).size_full().rounded(px(round)).object_fit(ObjectFit::Cover);
        return div().flex_none().size(px(size)).rounded(px(round)).child(photo);
    }
    if theme::is_gone(id) {
        return sign_avatar(Sign::Gone(id), size, round);
    }
    empty_avatar(userpic(id), size, round)
        .text_size(px((size * 13. / 33.).floor()))
        .line_height(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("historyPeerUserpicFg"))
        .child(model::initials(title))
}

/// What stands where there is nobody to show: PaintHiddenAuthor, PaintMyNotes
/// and PaintInaccessibleAccount of empty_userpic.cpp
pub enum Sign {
    Hidden,
    Notes,
    /// Somebody who has deleted the account
    Gone(i64),
}

pub fn sign_avatar(sign: Sign, size: f32, round: f32) -> Div {
    let pair = |top: &str, bottom: &str| (c(top), c(bottom));
    let (name, part, color, colors) = match sign {
        Sign::Hidden => {
            ("dialogs_avatar_hidden", 32. / 46., "premiumButtonFg", pair("premiumButtonBg2", "premiumButtonBg3"))
        }
        Sign::Notes => {
            let colors = pair("historyPeerSavedMessagesBg", "historyPeerSavedMessagesBg2");
            ("dialogs_avatar_notes", 32. / 46., "historyPeerUserpicFg", colors)
        }
        // The large picture of a profile has an icon of its own.
        Sign::Gone(id) if size > 46. => ("info_inaccessible_userpic", 1., "historyPeerUserpicFg", userpic(id)),
        Sign::Gone(id) => ("dialogs_inaccessible_userpic", 1., "historyPeerUserpicFg", userpic(id)),
    };
    empty_avatar(colors, size, round).child(icon(name, c(color), 2.).size(px(size * part)))
}

fn empty_avatar((top, bottom): (Hsla, Hsla), size: f32, round: f32) -> Div {
    div()
        .flex_none()
        .size(px(size))
        .rounded(px(round))
        .flex()
        .items_center()
        .justify_center()
        .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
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
        .children((!name.is_empty()).then(|| icon(name, c("menuIconFg"), scale).absolute().left(px(15.)).top(px(5.))))
        .child(label.into())
}

/// A menu at a point of the window, with what to do on a click outside.
pub fn popup(
    at: Point<Pixels>,
    items: Vec<Stateful<Div>>,
    close: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    popup_of(at, items.into_iter().map(menu_stop).collect(), close)
}

/// An entry of a menu as the keys reach it. menu.cpp and popup_menu.cpp: the
/// arrows go through the entries, and Enter or the space bar press the one
/// they are at. A menu that is fading away has no keys: the focus is
/// elsewhere by then.
pub fn menu_stop(entry: Stateful<Div>) -> Stateful<Div> {
    if anim::shield().is_some() { entry } else { key_stop(entry, "windowBgOver") }
}

/// An entry that opens another menu, with the arrow of such ones: a click does
/// it, or the arrow to the right as showSubmenuFromKeyboard. `menu_back` leads
/// out of that menu again.
pub fn menu_more(
    entry: Stateful<Div>,
    scale: f32,
    cx: &mut Context<Rustgram>,
    open: impl Fn(&mut Rustgram, &mut Context<Rustgram>) + 'static,
) -> Stateful<Div> {
    let open = std::rc::Rc::new(cx.listener(move |this, _: &(), window, cx| {
        open(this, cx);
        if window.last_input_was_keyboard() {
            // The keys are at its first entry, which the next frame draws.
            cx.on_next_frame(window, |_, window, cx| {
                cx.on_next_frame(window, |this, window, cx| {
                    this.menu_key("down", window, cx);
                });
                cx.notify();
            });
        }
        cx.notify();
    }));
    let press = open.clone();
    entry
        .pr(px(40.))
        // defaultMenuArrow, where Action::paint puts it
        .child(icon("menu_submenu_arrow", c("windowBoldFg"), scale).absolute().right(px(17.)).top(px(8.)))
        .on_click(move |_, window, cx| open(&(), window, cx))
        .on_key_down(move |event, window, cx| {
            if event.keystroke.key == "right" && !event.keystroke.modifiers.modified() {
                cx.stop_propagation();
                press(&(), window, cx);
            }
        })
}

/// A tab of chatsFiltersTabs, with its ripple and the line under the chosen
/// one, which stands `margin` inside
pub fn strip_tab(strip: &'static str, number: u64, chosen: bool, margin: f32) -> Stateful<Div> {
    let line = anim::tab_line(strip, number, chosen, "lightButtonFg");
    div()
        .id((strip, number))
        .relative()
        .flex_none()
        .h(px(33.))
        .px(px(9.))
        .flex()
        .items_center()
        .cursor_pointer()
        .whitespace_nowrap()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(if chosen { "lightButtonFg" } else { "windowSubTextFg" }))
        .child(anim::ripple_of("ripple", anim::Shape::Rect, if chosen { "lightButtonBgOver" } else { "windowBgOver" }))
        .child(line.absolute().left(px(margin)).right(px(margin)).bottom_0().h(px(3.)))
}

/// A menu whose entries are not what it is given: they lie in a list that
/// scrolls, and each of them is a `menu_stop` already.
pub fn popup_of(
    at: Point<Pixels>,
    items: Vec<Stateful<Div>>,
    close: impl Fn(&gpui::MouseDownEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let leaving = anim::shield().is_some();
    if !leaving {
        MENU_DRAWN.set(true);
    }
    let focus = MENU_FOCUS.with_borrow(|focus| focus.clone()).filter(|_| !leaving);
    // A menu of the original is a window of its own and may be higher than
    // this one; here it scrolls, with the arrows too: `show_stop`.
    let list = div().id("menu-list").max_h(px(MENU_ROOM.get() - 10.)).overflow_y_scroll().children(items);
    let body = div()
        // The focus is for the arrows; a click must not bring it here,
        // where it would stay after the menu is gone.
        .when_some(focus, |el, focus| el.track_focus(&focus))
        .on_any_mouse_down(|_, window, _| window.prevent_default())
        .relative()
        .occlude()
        .min_w(px(156.)) // widthMin
        .py(px(5.)) // scrollPadding
        .text_color(c("windowFg"))
        .whitespace_nowrap()
        .on_mouse_down_out(close)
        .child(crate::kit::scroll::scrolled("menu-scroll", list, |bar| bar.solid()))
        .children(anim::shield());
    let id = SharedString::from(format!("popup-{}-{}", at.x.as_f32(), at.y.as_f32()));
    // popup_menu.cpp puts a menu that has no room on the other side of the
    // pointer, which is what `anchored` does unless told to snap.
    deferred(anchored().position(at).child(anim::unfold(id, body, at, c("boxBg"))))
        .with_priority(1)
        .into_any_element()
}

impl Rustgram {
    /// A key while a menu is in the window. popup_menu.cpp takes the whole
    /// keyboard: nothing behind the menu gets a key.
    pub fn menu_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let menu = menu_focus(cx);
        let inside = menu.contains_focused(window, cx);
        // Whether the strip of reactions had the keys until now
        let left = crate::messages::reactions::strip_led(cx.entity_id());
        if self.strip_key(key, false, cx) {
            return true;
        }
        match key {
            "up" | "down" => {
                if !inside {
                    // The focus comes back when the menu is gone. After the
                    // menu that this one was opened from it is known already.
                    let before = cx.global_mut::<Keys>().before_menu.take().or_else(|| window.focused(cx));
                    cx.global_mut::<Keys>().before_menu = before;
                    window.focus(&menu, cx);
                }
                // The strip stands between the two ends of the menu.
                if step_focus(key == "down", &menu, window, cx) && !left && self.strip_key(key, true, cx) {
                    window.focus(&menu, cx);
                }
                let entry = window.focused(cx);
                cx.global_mut::<Keys>().menu_entry = entry;
                cx.notify();
            }
            // The entry with the focus is pressed by GPUI itself when the
            // key goes up.
            "enter" | "space" if inside => return false,
            "left" if self.menu_back() => cx.notify(),
            _ => {}
        }
        true
    }

    /// Out of a menu that another one has opened, back into that one
    pub fn menu_back(&mut self) -> bool {
        self.mute_back() || self.tabs_look_back() || self.ad_menu_back()
    }

    /// Gives the focus back after a menu that the arrows went into is gone.
    /// Called at the end of every frame, when it is known whether the frame
    /// has a menu.
    pub fn key_leave_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let keys = cx.global::<Keys>();
        if MENU_DRAWN.get() || (keys.before_menu.is_none() && keys.menu_entry.is_none()) {
            return;
        }
        let keys = cx.global_mut::<Keys>();
        let (before, entry) = (keys.before_menu.take(), keys.menu_entry.take());
        let now = window.focused(cx);
        // An entry may have given the focus to something of its own; a click
        // has given it to the window already.
        if now.is_none() || now == entry || now == Some(menu_focus(cx)) {
            window.focus(&before.unwrap_or_else(|| self.root_focus.clone()), cx);
            // A frame is being made, so GPUI asks for no other one by itself.
            window.request_animation_frame();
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
