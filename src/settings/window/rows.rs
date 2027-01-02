//! Rows, switches and headings that all pages are made of.

use super::*;
use crate::{
    kit::anim,
    kit::icons::icon,
    kit::theme::c,
};
use gpui::{
    App, Bounds, Canvas, ClickEvent, Div, FocusHandle, FontWeight, HighlightStyle, HitboxBehavior, InteractiveText,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, SharedString, Stateful, StyledText, canvas,
    div, fill, point, px, size, transparent_black,
};
use std::{cell::RefCell, time::Instant};

thread_local! {
    /// The rows that are made while the search looks at a page
    static TOLD: RefCell<Option<Vec<Told>>> = const { RefCell::new(None) };
    /// The head above them
    static HEAD: Cell<&'static str> = const { Cell::new("") };
    /// What the rows of the open page need to know of it
    static OPEN: RefCell<Open> = RefCell::default();
}

/// A row as the search knows it
pub struct Told {
    pub id: SharedString,
    pub label: SharedString,
    pub icon: Option<&'static str>,
    pub head: &'static str,
}

/// The open page as its rows see it
#[derive(Default)]
struct Open {
    scroll: ScrollHandle,
    /// The row that a search or a link has led to, and when it was drawn first
    lit: Option<(SharedString, Option<Instant>)>,
    /// The row that the keys have come to and that was scrolled to already
    seen: Option<FocusHandle>,
}

/// HighlightArgs: showDelay, showDuration, shownDuration and hideDuration
const LIT: [f32; 4] = [400., 600., 400., 600.];
/// settingsNavigationMargin
const MARGIN: f32 = 60.;

/// Tells the rows about the page that is drawn next.
pub fn begin_page(scroll: &ScrollHandle) {
    OPEN.with_borrow_mut(|open| open.scroll = scroll.clone());
}

/// Shows where a row is once it is there: setHighlightControlId.
pub fn light(id: impl Into<SharedString>) {
    OPEN.with_borrow_mut(|open| open.lit = Some((id.into(), None)));
}

/// The rows that `make` makes.
pub fn told(make: impl FnOnce()) -> Vec<Told> {
    TOLD.set(Some(Vec::new()));
    HEAD.set("");
    make();
    TOLD.take().unwrap_or_default()
}

/// Lets the search know a row. Rows of people, folders and the like are made
/// by `plain_row` and are not looked for.
pub fn tell(id: &SharedString, label: &SharedString) {
    TOLD.with_borrow_mut(|told| {
        if let Some(told) = told {
            told.push(Told { id: id.clone(), label: label.clone(), icon: None, head: HEAD.get() });
        }
    });
}

/// How strong the colour over a row is `ms` after it was led to:
/// HighlightOverlay.
fn lit(ms: f32) -> f32 {
    let [wait, comes, stays, goes] = LIT;
    match ms - wait {
        ms if ms < comes => 1. - (1. - (ms / comes).max(0.)).powi(3),
        ms => 1. - anim::ease_in_cubic((ms - comes - stays) / goes),
    }
}

/// Moves the page so that a row at `row` is `margin` from its edges, or in
/// its middle. A row that is seen well enough stays where it is.
fn scrolled(at: f32, most: f32, view: (f32, f32), row: (f32, f32), margin: Option<f32>) -> f32 {
    let (top, bottom) = view;
    let moved = match margin {
        None => (top + bottom) / 2. - (row.0 + row.1) / 2.,
        Some(margin) if row.0 - margin < top => top - row.0 + margin,
        Some(margin) if row.1 + margin > bottom => bottom - row.1 - margin,
        Some(_) => 0.,
    };
    (at + moved).clamp(-most.max(0.), 0.)
}

fn scroll_to(row: Bounds<Pixels>, margin: Option<f32>, window: &mut Window) {
    let scroll = OPEN.with_borrow(|open| open.scroll.clone());
    let (view, at) = (scroll.bounds(), scroll.offset());
    let ends = |area: Bounds<Pixels>| (area.top().as_f32(), area.bottom().as_f32());
    let to = scrolled(at.y.as_f32(), scroll.max_offset().y.as_f32(), ends(view), ends(row), margin);
    if (to - at.y.as_f32()).abs() > 0.5 {
        scroll.set_offset(point(at.x, px(to)));
        window.request_animation_frame();
    }
}

/// What lies over every row: it shows where a search has led, and brings the
/// row that the keys have come to into view: RevealWidget. GPUI does not
/// tell a child that the row has the focus, but the child inherits the text
/// style of the row, and `plain_row` marks it there.
fn watch(id: &SharedString) -> Canvas<Option<f32>> {
    let id = id.clone();
    canvas(
        move |area, window, cx| {
            if window.text_style().background_color.is_some() {
                let now = window.focused(cx);
                let came = OPEN.with_borrow_mut(|open| open.seen.as_ref() != now.as_ref() && {
                    open.seen = now;
                    true
                });
                if came {
                    scroll_to(area, Some(MARGIN), window);
                }
            }
            let ms = OPEN.with_borrow_mut(|open| {
                let (_, since) = open.lit.as_mut().filter(|(lit, _)| *lit == id)?;
                let ms = anim::since(*since.get_or_insert_with(Instant::now));
                if ms >= LIT.iter().sum() {
                    open.lit = None;
                }
                Some(ms)
            })?;
            // The page may still grow to its height.
            if ms < LIT[0] {
                scroll_to(area, None, window);
            }
            window.request_animation_frame();
            Some(lit(ms))
        },
        |area, shown, window, _| {
            if let Some(shown) = shown {
                window.paint_quad(fill(area, c("windowBgActive").opacity(0.4 * shown)));
            }
        },
    )
}

pub use crate::kit::toggles::{radio, switch, switch_of};

/// settingsButtonNoIcon
pub fn plain_row(id: impl Into<SharedString>) -> Stateful<Div> {
    let id = id.into();
    let row = div()
        .id(id.clone())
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
        .child(anim::ripple("ripple", None));
    // settings_key_navigation.cpp: the arrows go from row to row, and Enter
    // or the space bar press the one they are at.
    crate::ui::key_stop(row, "windowBgOver")
        .focus_visible(|s| s.bg(c("windowBgOver")).text_bg(transparent_black()))
        .child(watch(&id).absolute().inset_0())
}

pub fn row(id: impl Into<SharedString>, label: impl Into<SharedString>, value: String) -> Stateful<Div> {
    let (id, label) = (id.into(), label.into());
    tell(&id, &label);
    plain_row(id)
        .child(div().min_w_0().truncate().child(label))
        .child(div().flex_none().text_color(c("windowActiveTextFg")).child(value))
}

/// settingsButton
pub fn page_row(
    id: &'static str,
    name: &'static str,
    label: impl Into<SharedString>,
    value: String,
    scale: f32,
) -> Stateful<Div> {
    let row = row(id, label, value);
    TOLD.with_borrow_mut(|told| {
        if let Some(row) = told.as_mut().and_then(|told| told.last_mut()) {
            row.icon = Some(name);
        }
    });
    row.pl(px(60.))
        .child(icon(name, c("menuIconFg"), scale).absolute().left(px(20.)).top(px(8.)))
}

pub fn toggle(id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
    tell(&id.into(), &label.into());
    plain_row(id).child(div().min_w_0().child(label)).child(switch(format!("{id}-switch"), on))
}

/// A row that leads to a page and has a switch of its own: SetupSplitToggle
pub fn split_row(
    id: &'static str,
    label: &'static str,
    about: String,
    on: bool,
    turn: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    tell(&id.into(), &label.into());
    let turned = div().id("turn").absolute().right_0().top_0().bottom_0().w(px(80.)).flex().items_center();
    plain_row(id)
        .min_h(px(56.))
        .pr(px(86.))
        .child(div().min_w_0().child(label).child(
            div().truncate().text_color(c("windowSubTextFg")).text_size(px(12.)).child(about),
        ))
        .child(
            turned
                .child(div().w(px(1.)).h(px(24.)).mr(px(18.)).bg(c("windowBgRipple")))
                .child(switch(format!("{id}-switch"), on))
                .on_click(move |event, window, cx| {
                    cx.stop_propagation();
                    turn(event, window, cx)
                }),
        )
}

/// Someone in a list, with a line of words below the name
pub fn person_row(
    id: impl Into<SharedString>,
    face: impl IntoElement,
    name: &str,
    about: impl Into<SharedString>,
) -> Stateful<Div> {
    let about = about.into();
    plain_row(id).min_h(px(56.)).py(px(4.)).justify_start().child(face).child(
        div()
            .flex_1()
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(crate::kit::emoji::text(name)))
            .when(!about.is_empty(), |el| {
                el.child(div().truncate().text_color(c("windowSubTextFg")).child(about))
            }),
    )
}

/// Words at the end of a row that are pressed apart from it
pub fn row_link(
    label: &'static str,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    div()
        .id("link")
        .flex_none()
        .cursor_pointer()
        .text_color(c("windowActiveTextFg"))
        .hover(|s| s.underline())
        .child(label)
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            press(event, window, cx)
        })
}

/// A checkbox over a wallpaper: MakeChatServiceCheckbox
pub fn pill(id: &'static str, label: &'static str, on: bool, scale: f32) -> Stateful<Div> {
    tell(&id.into(), &label.into());
    let fg = c("msgServiceFg");
    let mark = div()
        .size(px(18.))
        .rounded_full()
        .border_2()
        .border_color(fg)
        .flex()
        .items_center()
        .justify_center()
        .when(on, |el| el.child(icon("default_checkbox_check", fg, scale)));
    let pill = div()
        .id(id)
        .relative()
        .overflow_hidden()
        .h(px(32.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(16.))
        .bg(c("msgServiceBg"))
        .text_color(fg)
        .cursor_pointer();
    crate::ui::key_stop(pill, "msgServiceBgSelected")
        .child(mark)
        .child(label)
        .child(watch(&id.into()).absolute().inset_0())
}

pub fn toggle_named(id: String, label: String, on: bool) -> Stateful<Div> {
    let switch = switch(format!("{id}-switch"), on);
    plain_row(id).child(div().min_w_0().truncate().child(crate::kit::emoji::text(&label))).child(switch)
}

pub fn choice(id: impl Into<SharedString>, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    let (id, label) = (id.into(), label.into());
    tell(&id, &label);
    plain_row(id).justify_start().child(radio("radio", on)).child(div().min_w_0().child(label))
}

/// A choice that is only for those with Premium, with a lock in place of the
/// circle: CreateRadiobuttonLock
pub fn locked_choice(id: impl Into<SharedString>, label: impl Into<SharedString>, scale: f32) -> Stateful<Div> {
    let (id, label) = (id.into(), label.into());
    tell(&id, &label);
    let lock = icon("dialogs_dialogs_lock_on", c("windowSubTextFg"), scale);
    let lock = div().flex_none().size(px(20.)).flex().items_center().justify_center().child(lock);
    plain_row(id).justify_start().child(lock).child(div().min_w_0().child(label))
}

/// A line that is pressed or pulled to a part of its length. `change` hears
/// every new part, and whether the mouse has let go: Ui::MediaSlider, as in
/// media/player_bar.rs. The keys move it by a hundredth.
pub fn slider(
    id: &'static str,
    value: f32,
    change: impl Fn(&(f32, bool), &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    slider_of(id, value, 100, change)
}

/// The same for a line of so many steps, one of which is what a key moves it
/// by: ContinuousSlider::keyPressEvent. The other arrows and the pages lead to
/// other rows, as in settings_key_navigation.cpp.
pub fn slider_of(
    id: &'static str,
    value: f32,
    steps: usize,
    change: impl Fn(&(f32, bool), &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    const LINE: f32 = 3.;
    const MARK: f32 = 15.;
    let change = Rc::new(change);
    let by_key = change.clone();
    let line = canvas(
        |area, window, _| window.insert_hitbox(area, HitboxBehavior::Normal),
        move |area: Bounds<Pixels>, hitbox, window, _| {
            // Where it is held, if it is
            let held: Rc<Cell<Option<f32>>> = window.with_global_id(id.into(), |id, window| {
                window.with_element_state(id, |held: Option<Rc<Cell<Option<f32>>>>, _| {
                    let held = held.unwrap_or_default();
                    (held.clone(), held)
                })
            });
            let (left, room) = (area.left() + px(MARK / 2.), area.size.width.as_f32() - MARK);
            let part = move |at: Point<Pixels>| ((at.x - left).as_f32() / room).clamp(0., 1.);
            let shown = px(held.get().unwrap_or(value).clamp(0., 1.) * room);
            let middle = area.center().y;
            let line = |to: Pixels| Bounds::new(point(left, middle - px(LINE / 2.)), size(to, px(LINE)));
            let mark = Bounds::new(point(left + shown - px(MARK / 2.), middle - px(MARK / 2.)), size(px(MARK), px(MARK)));
            window.paint_quad(fill(line(px(room)), c("mediaPlayerInactiveFg")).corner_radii(px(LINE / 2.)));
            window.paint_quad(fill(line(shown), c("mediaPlayerActiveFg")).corner_radii(px(LINE / 2.)));
            window.paint_quad(fill(mark, c("mediaPlayerActiveFg")).corner_radii(px(MARK / 2.)));
            window.set_cursor_style(gpui::CursorStyle::PointingHand, &hitbox);
            window.on_mouse_event({
                let (held, change) = (held.clone(), change.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                        cx.stop_propagation();
                        held.set(Some(part(event.position)));
                        change(&(part(event.position), false), window, cx);
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event({
                let (held, change) = (held.clone(), change.clone());
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() && let Some(was) = held.get() {
                        // The button may have been released outside the window.
                        let still = event.pressed_button == Some(MouseButton::Left);
                        let value = if still { part(event.position) } else { was };
                        held.set(still.then_some(value));
                        change(&(value, !still), window, cx);
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && held.take().is_some() {
                    change(&(part(event.position), true), window, cx);
                    window.refresh();
                }
            });
        },
    );
    let stop = div().id((id, 1usize)).flex_1().h(px(24.)).rounded(px(4.)).child(line.size_full());
    crate::ui::key_stop(stop, "windowBgOver").on_key_down(move |event, window, cx| {
        let by = match event.keystroke.key.as_str() {
            _ if event.keystroke.modifiers.modified() => return,
            "right" => 1. / steps as f32,
            "left" => -1. / steps as f32,
            "home" => -1.,
            "end" => 1.,
            _ => return,
        };
        cx.stop_propagation();
        let to = (value + by).clamp(0., 1.);
        if to != value {
            by_key(&(to, false), window, cx);
            by_key(&(to, true), window, cx);
        }
    })
}

/// A note with words inside of it that can be pressed
pub fn note_link(
    id: &'static str,
    text: String,
    link: &str,
    press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Div {
    note_links(id, text, &[link], move |_, window, cx| press(&ClickEvent::default(), window, cx))
}

/// The same with several of them, in the order of the text; `press` is given
/// which one it was.
pub fn note_links(
    id: &'static str,
    text: String,
    links: &[&str],
    press: impl Fn(usize, &mut Window, &mut App) + 'static,
) -> Div {
    let range = |link: &&str| {
        let from = text.find(link).unwrap_or(0);
        from..from + link.len()
    };
    let ranges: Vec<_> = links.iter().map(range).collect();
    let look = HighlightStyle { color: Some(c("windowActiveTextFg")), ..Default::default() };
    let styled = StyledText::new(text).with_highlights(ranges.iter().map(|range| (range.clone(), look)));
    note(InteractiveText::new(id, styled).on_click(ranges, press))
}

pub fn head(label: &'static str) -> Div {
    HEAD.set(label);
    head_named(label)
}

/// A head that is put together, for pages that the search does not read
pub fn head_named(label: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .px(px(22.))
        .pt(px(14.))
        .pb(px(6.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("windowActiveTextFg"))
        .child(label.into())
}

pub fn note(text: impl IntoElement) -> Div {
    div()
        .flex_none()
        .px(px(22.))
        .pt(px(4.))
        .pb(px(12.))
        .text_color(c("windowSubTextFg"))
        .child(text)
}

pub fn gap() -> Div {
    HEAD.set("");
    div().flex_none().h(px(10.)).bg(c("boxDividerBg"))
}

pub fn danger(id: &'static str, label: &'static str) -> Stateful<Div> {
    tell(&id.into(), &label.into());
    plain_row(id).text_color(c("attentionButtonFg")).child(label)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_row_is_brought_into_view() {
        // A page 500 high that can be scrolled by 1000
        let to = |at, row, margin| scrolled(at, 1000., (100., 600.), row, margin);
        // It is seen well enough.
        assert_eq!(to(-200., (300., 340.), Some(MARGIN)), -200.);
        assert_eq!(to(-200., (580., 620.), Some(MARGIN)), -280.);
        assert_eq!(to(-200., (90., 130.), Some(MARGIN)), -130.);
        // Not further than the page goes
        assert_eq!(to(-10., (90., 130.), Some(MARGIN)), 0.);
        assert_eq!(to(-990., (590., 630.), Some(MARGIN)), -1000.);
        // To the middle
        assert_eq!(to(-200., (480., 520.), None), -350.);
        assert_eq!(scrolled(0., -5., (100., 600.), (580., 620.), None), 0.);
    }

    #[test]
    fn a_row_lights_up_and_goes_out() {
        assert_eq!((lit(0.), lit(400.), lit(1000.), lit(1400.)), (0., 0., 1., 1.));
        assert!(lit(600.) > 0.5 && lit(1900.) < 0.6 && lit(2000.) < 0.001);
    }
}
