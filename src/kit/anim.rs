//! How things move: appearing, leaving, folding, ripples and so on.
//! The durations and curves with the names of Telegram Desktop have its
//! values: basic.style and animation_value.cpp of lib_ui.

use crate::kit::theme::c;
use gpui::{
    Animation, AnimationElement, AnimationExt, AnyElement, App, AvailableSpace, Bounds,
    Canvas, ContentMask, Corners, Div, Element, ElementId, GlobalElementId, HitboxBehavior, Hsla,
    InspectorElementId, IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseUpEvent,
    PathBuilder, Pixels, Point, Rgba, SpringAnimation, SpringConfig, Style, Window, canvas, div,
    fill, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    f32::consts::{PI, TAU},
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Menus and boxes
pub const QUICK: u64 = 150;
/// Panels, columns and messages that leave
pub const USUAL: u64 = 220;
/// universalDuration: a check mark, a switch, the width of the chat list
pub const UNIVERSAL_DURATION: u64 = 120;
/// slideWrapDuration: a bar that unfolds, the line under the tabs
pub const SLIDE_WRAP_DURATION: u64 = 150;
/// fadeWrapDuration: what only fades in and out
pub const FADE_WRAP_DURATION: u64 = 200;
/// boxDuration: a box and the shade under it
pub const BOX_DURATION: u64 = 200;
/// slideDuration: one section in the place of another, a scroll to a message
pub const SLIDE_DURATION: u64 = 240;
/// itemRevealDuration: a new message makes room for itself
pub const ITEM_REVEAL_DURATION: u64 = 150;
/// shakeDuration: a thing that says no
pub const SHAKE_DURATION: u64 = 300;
/// radialDuration: the arc of a transfer catches up with its progress
pub const RADIAL_DURATION: u64 = 350;
/// radialPeriod: one turn of that arc
pub const RADIAL_PERIOD: u64 = 3000;
/// activeFadeInDuration and activeFadeOutDuration: the mark of a message
/// that the chat has gone to comes and goes
pub const ACTIVE_FADE_IN_DURATION: u64 = 500;
pub const ACTIVE_FADE_OUT_DURATION: u64 = 3000;

thread_local! {
    /// How much is still seen of the thing that is being drawn while it leaves
    static SEEN: Cell<Option<f32>> = const { Cell::new(None) };
}

/// `RUSTGRAM_SLOW` makes everything slower by a factor, to look at it closely.
fn slow() -> f32 {
    static SLOW: OnceLock<f32> = OnceLock::new();
    let given = || std::env::var("RUSTGRAM_SLOW").ok()?.parse::<f32>().ok();
    *SLOW.get_or_init(|| given().filter(|by| *by > 0.).unwrap_or(1.))
}

/// Whether the user wants no animations
pub static STILL: AtomicBool = AtomicBool::new(false);

pub fn span(ms: u64) -> Duration {
    if STILL.load(Ordering::Relaxed) {
        return Duration::from_millis(1);
    }
    Duration::from_millis(ms).mul_f32(slow())
}

/// The part of `ms` that a time span makes up.
fn part(span: Duration, ms: u64) -> f32 {
    if STILL.load(Ordering::Relaxed) {
        return 1.;
    }
    span.as_secs_f32() * 1000. / (ms as f32 * slow())
}

/// anim::easeOutCubic
pub fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

/// anim::linear
pub fn linear(t: f32) -> f32 {
    t.clamp(0., 1.)
}

/// anim::easeOutCirc: menus, layers, sections, the width of the chat list
pub fn ease_out_circ(t: f32) -> f32 {
    let t = t.clamp(0., 1.) - 1.;
    (1. - t * t).sqrt()
}

/// anim::easeOutQuint: a ripple
pub fn ease_out_quint(t: f32) -> f32 {
    1. + (t.clamp(0., 1.) - 1.).powi(5)
}

/// anim::sineInOut: a scroll to a message
pub fn sine_in_out(t: f32) -> f32 {
    (1. - (PI * t.clamp(0., 1.)).cos()) / 2.
}

// The other curves of animation_value.cpp. Nothing takes them yet: they are
// here for the screens that are brought to Telegram Desktop next.

/// anim::halfSine
#[allow(dead_code)]
pub fn half_sine(t: f32) -> f32 {
    (PI * t.clamp(0., 1.) / 2.).sin()
}

/// anim::easeOutBack: it goes a little too far and comes back
#[allow(dead_code)]
pub fn ease_out_back(t: f32) -> f32 {
    let (s, t) = (1.70158, t.clamp(0., 1.) - 1.);
    t * t * ((s + 1.) * t + s) + 1.
}

/// anim::easeInCirc
#[allow(dead_code)]
pub fn ease_in_circ(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    1. - (1. - t * t).sqrt()
}

/// anim::easeInCubic
#[allow(dead_code)]
pub fn ease_in_cubic(t: f32) -> f32 {
    t.clamp(0., 1.).powi(3)
}

/// anim::easeInQuint
#[allow(dead_code)]
pub fn ease_in_quint(t: f32) -> f32 {
    t.clamp(0., 1.).powi(5)
}

/// anim::color: a colour on the way from one to another
pub fn mix(from: Hsla, to: Hsla, t: f32) -> Hsla {
    let (from, to) = (Rgba::from(from), Rgba::from(to));
    let part = |from: f32, to: f32| from + (to - from) * t;
    let (r, g, b) = (part(from.r, to.r), part(from.g, to.g), part(from.b, to.b));
    Rgba { r, g, b, a: part(from.a, to.a) }.into()
}

/// The part of `ms` that has passed since `start`, eased, from 0 to 1.
pub fn passed(start: Instant, ms: u64) -> f32 {
    ease(part(start.elapsed(), ms))
}

/// The milliseconds of an animation that have passed since `start`:
/// `RUSTGRAM_SLOW` stretches them.
pub fn since(start: Instant) -> f32 {
    start.elapsed().as_secs_f32() * 1000. / slow()
}

/// The part of `ms` that has passed since `start`, from 0 to 1, as it is:
/// Animations::Simple with the curve left to whoever asks.
pub fn progress(start: Instant, ms: u64) -> f32 {
    part(start.elapsed(), ms).min(1.)
}

/// DefaultShakeCallback of shake_animation.cpp: how far from its place a
/// thing that shakes stands after the share `t` of shakeDuration. It goes
/// to shakeShift on one side and on the other, three times, and comes back.
pub fn shake(t: f32) -> f32 {
    // kShiftProgress and kSegmentsCount
    let full = t.clamp(0., 1.) * 6.;
    let segment = (full as i32).min(5);
    let part = full - segment as f32;
    let (from, to) = match segment {
        0 => (0., 1.),
        1 | 3 => (1., -1.),
        2 | 4 => (-1., 1.),
        _ => (1., 0.),
    };
    ((from * (1. - part) + to * part) * 4.).round()
}

/// Draws something with the look it has while it leaves.
pub fn with_seen<R>(seen: Option<f32>, draw: impl FnOnce() -> R) -> R {
    let before = SEEN.replace(seen);
    let result = draw();
    SEEN.set(before);
    result
}

/// Lets an element appear, and disappear when it is drawn while leaving.
/// `look` gets 0 for what is not seen yet and 1 for what is there.
pub fn show<E: IntoElement + 'static>(
    id: impl Into<ElementId>,
    ms: u64,
    element: E,
    look: impl Fn(E, f32) -> E + 'static,
) -> AnimationElement<E> {
    show_as(id, ms, ease, element, look)
}

/// The same along a curve of Telegram Desktop.
pub fn show_as<E: IntoElement + 'static>(
    id: impl Into<ElementId>,
    ms: u64,
    curve: fn(f32) -> f32,
    element: E,
    look: impl Fn(E, f32) -> E + 'static,
) -> AnimationElement<E> {
    let seen = SEEN.get();
    let animation = Animation::new(span(ms)).with_easing(curve);
    element.with_animation(id, animation, move |element, t| look(element, seen.unwrap_or(t)))
}

/// Something that covers the whole window.
pub fn cover(id: &'static str, element: impl IntoElement) -> AnyElement {
    let whole = div().absolute().inset_0().child(element).children(shield());
    show(id, QUICK, whole, |el, t| el.opacity(t)).into_any_element()
}

/// Covers what is leaving, so that nothing in it can be clicked again.
pub fn shield() -> Option<Div> {
    SEEN.get().map(|_| div().absolute().inset_0().occlude())
}

/// defaultPanelAnimation: how a panel that opens from a corner looks after the
/// share `t` of its time. Its width and its height as shares of the whole,
/// how solid it is, and how far down its contents are clear already.
fn unfolded(t: f32) -> (f32, f32, f32, f32) {
    let part = |from: f32, share: f32| match t < share {
        true => from + (1. - from) * ease_out_circ(t / share),
        false => 1.,
    };
    // startWidth in widthDuration, startHeight in heightDuration, opacityDuration
    (part(0.5, 0.6), part(0.3, 0.9), part(0., 0.3), ease_out_circ(t))
}

/// How solid the contents of such a panel are after the share `t` of its time.
pub fn unfolded_alpha(t: f32) -> f32 {
    unfolded(t).2
}

/// PanelAnimation of Telegram Desktop: a panel that opens from its corner at
/// `at`, where the pointer is. `seen` holds the share of its time that has
/// passed and how solid it is while it leaves: whoever animates the body
/// writes both. The body brings neither a background nor a shadow.
pub fn unfold(body: impl IntoElement, at: Point<Pixels>, seen: Rc<Cell<(f32, f32)>>, bg: Hsla) -> Unfold {
    Unfold { body: body.into_any_element(), at, seen, bg }
}

pub struct Unfold {
    body: AnyElement,
    at: Point<Pixels>,
    seen: Rc<Cell<(f32, f32)>>,
    bg: Hsla,
}

impl Element for Unfold {
    type RequestLayoutState = ();
    /// Whether it opens from its right and from its lower edge
    type PrepaintState = (bool, bool);

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        (self.body.request_layout(window, cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> (bool, bool) {
        // The whole body takes the mouse from the first frame, also where it is
        // not seen yet: PopupMenu::mousePressEvent hands a press to the menu
        // by its full place while it opens, and Menu::handleMousePress
        // presses the entry there.
        self.body.prepaint(window, cx);
        // PopupMenu::prepareGeometryFor: the corner that the pointer is at.
        let center = bounds.center();
        (self.at.x > center.x, self.at.y > center.y)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        (right, bottom): &mut (bool, bool),
        window: &mut Window,
        cx: &mut App,
    ) {
        let (t, fade) = self.seen.get();
        let (wide, high, solid, clear) = unfolded(t);
        let alpha = solid * fade;
        let frame = size(bounds.size.width * wide, bounds.size.height * high);
        let left = if *right { bounds.right() - frame.width } else { bounds.left() };
        let top = if *bottom { bounds.bottom() - frame.height } else { bounds.top() };
        let frame = Bounds::new(point(left, top), frame);
        // defaultPopupMenu: radius
        let round = px(8.);
        let mut shadow = crate::kit::shadow::menu();
        shadow.iter_mut().for_each(|shadow| shadow.color.a *= alpha);
        window.paint_drop_shadows(frame, Corners::all(round), &shadow);
        window.paint_quad(fill(frame, self.bg.opacity(alpha)).corner_radii(round));
        let within = |bounds| Some(ContentMask { bounds });
        window.with_content_mask(within(frame), |window| self.body.paint(window, cx));
        if t >= 1. {
            return;
        }
        // fadeHeight and fadeBg: what is not clear yet lies under the colour
        // of the panel, behind a soft edge.
        let (bg, none) = (self.bg.opacity(alpha), self.bg.opacity(0.));
        let band = bounds.size.height * 0.2;
        let clear = (bounds.size.height * clear).min(frame.size.height);
        let across = |top: Pixels, bottom: Pixels| {
            Bounds::from_corners(point(frame.left(), top), point(frame.right(), bottom.max(top)))
        };
        let (soft, hidden, from, to) = match *bottom {
            false => {
                let edge = frame.top() + clear;
                (across(edge, edge + band), across(edge + band, frame.bottom()), none, bg)
            }
            true => {
                let edge = frame.bottom() - clear;
                (across(edge - band, edge), across(frame.top(), edge - band), bg, none)
            }
        };
        let soft = fill(soft, linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.)));
        // The round corners of the panel stay free of it: a content mask has
        // only straight edges.
        let strip = match *bottom {
            false => across(frame.bottom() - round, frame.bottom()),
            true => across(frame.top(), frame.top() + round),
        };
        let body = match *bottom {
            false => across(frame.top(), frame.bottom() - round),
            true => across(frame.top() + round, frame.bottom()),
        };
        let strip = Bounds::new(strip.origin + point(round, px(0.)), size(strip.size.width - round * 2., strip.size.height));
        for part in [body, strip] {
            window.with_content_mask(within(part), |window| {
                window.paint_quad(soft.clone());
                window.paint_quad(fill(hidden, bg));
            });
        }
    }
}

/// Remembers a thing for the moment in which it leaves.
pub struct Ghost<T> {
    last: Option<T>,
    since: Option<Instant>,
}

impl<T> Default for Ghost<T> {
    fn default() -> Self {
        Self { last: None, since: None }
    }
}

impl<T: Clone> Ghost<T> {
    /// Takes note of what is there now. When it has just gone, returns it and
    /// how much of it is still seen.
    pub fn step(&mut self, current: Option<&T>, now: Instant) -> Option<(T, f32)> {
        self.step_for(current, now, QUICK)
    }

    /// The same for a thing that takes `ms` to leave.
    pub fn step_for(&mut self, current: Option<&T>, now: Instant, ms: u64) -> Option<(T, f32)> {
        if let Some(current) = current {
            *self = Self { last: Some(current.clone()), since: None };
            return None;
        }
        let last = self.last.as_ref()?;
        let since = *self.since.get_or_insert(now);
        let gone = part(now.duration_since(since), ms);
        if gone >= 1. {
            *self = Self::default();
            return None;
        }
        Some((last.clone(), 1. - gone))
    }
}

/// A length that moves to its new value when `state` changes, but follows at
/// once when only the length does, as while the window is being resized.
#[derive(Default)]
pub struct Tween {
    state: Option<u8>,
    from: f32,
    shown: f32,
    start: Option<Instant>,
}

impl Tween {
    /// The length now, and whether it is still moving.
    pub fn step(&mut self, to: f32, state: u8, may_move: bool, now: Instant) -> (f32, bool) {
        self.step_as(to, state, may_move, now, USUAL, ease)
    }

    /// The same in a time and along a curve of Telegram Desktop.
    pub fn step_as(
        &mut self,
        to: f32,
        state: u8,
        may_move: bool,
        now: Instant,
        ms: u64,
        curve: fn(f32) -> f32,
    ) -> (f32, bool) {
        if self.state.replace(state).is_some_and(|before| before != state) {
            (self.from, self.start) = (self.shown, may_move.then_some(now));
        }
        let t = self.start.map_or(1., |start| curve(part(now.duration_since(start), ms)));
        if t >= 1. {
            self.start = None;
        }
        self.shown = self.from + (to - self.from) * t;
        (self.shown, t < 1.)
    }
}

/// A number on its way to a new value: in a set time, linearly, from where
/// it is. Animations::Simple of Telegram Desktop goes the same way.
#[derive(Clone, Copy)]
pub struct Run {
    from: f32,
    to: f32,
    start: Option<Instant>,
}

impl Run {
    pub fn at(value: f32) -> Self {
        Self { from: value, to: value, start: None }
    }

    /// Whether it was still on its way when it was drawn last
    pub fn moves(&self) -> bool {
        self.start.is_some()
    }

    /// Whether it was drawn last where it was to go
    pub fn rests_at(&self, to: f32) -> bool {
        self.start.is_none() && self.to == to
    }

    /// Where it is on its way to `to`, and whether it is still moving.
    pub fn step(&mut self, to: f32, ms: u64, now: Instant) -> (f32, bool) {
        let t = self.start.map_or(1., |start| part(now.duration_since(start), ms).min(1.));
        let shown = self.from + (self.to - self.from) * t;
        if to != self.to {
            *self = Self { from: shown, to, start: Some(now) };
            return (shown, true);
        }
        if t >= 1. {
            self.start = None;
        }
        (shown, t < 1.)
    }
}

/// Draws an element with numbers that go to new values in `ms`, linearly.
/// What is drawn for the first time has them at once.
pub fn follow<E: IntoElement + 'static, const N: usize>(
    id: impl Into<ElementId>,
    to: [f32; N],
    ms: u64,
    element: E,
    look: impl FnOnce(E, [f32; N]) -> E + 'static,
) -> Follow<E, N> {
    Follow { id: id.into(), to, ms, element: Some(element), look: Some(Box::new(look)) }
}

/// What draws an element with its numbers where they are
type Look<E, const N: usize> = Box<dyn FnOnce(E, [f32; N]) -> E>;

pub struct Follow<E, const N: usize> {
    id: ElementId,
    to: [f32; N],
    ms: u64,
    element: Option<E>,
    look: Option<Look<E, N>>,
}

impl<E: IntoElement + 'static, const N: usize> Element for Follow<E, N> {
    type RequestLayoutState = AnyElement;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, AnyElement) {
        let to = self.to;
        window.with_element_state(id.unwrap(), |runs: Option<[Run; N]>, window| {
            let mut runs = runs.unwrap_or_else(|| to.map(Run::at));
            let (now, mut moving) = (Instant::now(), false);
            let shown = std::array::from_fn(|i| {
                let (shown, moves) = runs[i].step(to[i], self.ms, now);
                moving |= moves;
                shown
            });
            if moving {
                window.request_animation_frame();
            }
            let (element, look) = (self.element.take().unwrap(), self.look.take().unwrap());
            let mut element = look(element, shown).into_any_element();
            ((element.request_layout(window, cx), element), runs)
        })
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        element.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        element: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        element.paint(window, cx);
    }
}

/// Settles in about a fifth of a second without going too far.
pub fn spring(on: bool) -> SpringAnimation<bool> {
    let slow = slow();
    SpringAnimation::new(SpringConfig::new(900. / slow / slow, 60. / slow, 1.)).to(on)
}

/// A bar of a known height that unfolds and folds.
pub fn fold(
    id: impl Into<ElementId>,
    height: f32,
    bg: Hsla,
    child: Option<impl IntoElement>,
) -> AnyElement {
    let open = child.is_some();
    div()
        .flex_none()
        .w_full()
        .overflow_hidden()
        .bg(bg)
        .children(child)
        .with_spring(id, spring(open), move |el, p| el.h(px((height * p.0).clamp(0., height))))
        .into_any_element()
}

/// The three dots of somebody who is typing.
pub fn dots(color: Hsla) -> Div {
    let dot = |i: usize| {
        let wave = Animation::new(Duration::from_millis(1100)).repeat_synced().with_max_fps(20.);
        div().size(px(3.)).rounded_full().bg(color).with_animation(("dot", i), wave, move |el, t| {
            let phase = (t - i as f32 * 0.16).rem_euclid(1.);
            el.opacity(0.3 + 0.7 * (phase * std::f32::consts::PI).sin().powi(4))
        })
    };
    div().flex_none().flex().items_end().gap(px(2.)).pl(px(3.)).h(px(13.)).children((0..3).map(dot))
}

/// Presses, and when each was released
type Waves = Rc<RefCell<Vec<(Point<Pixels>, Instant, Option<Instant>)>>>;

/// defaultRippleAnimation: showDuration and hideDuration
const RIPPLE_SHOW: u64 = 650;
const RIPPLE_HIDE: u64 = 200;

/// What a ripple stays inside: the mask of ripple_animation.cpp
#[derive(Clone, Copy)]
pub enum Shape {
    /// The whole element, as in a row
    Rect,
    /// The element with its corners rounded, as in a button
    Rounded(f32),
    /// A circle of this radius in the middle, as in a button with an icon
    Circle(f32),
}

/// The circle that spreads from a press, in the colour of most places. It
/// belongs into a relative element as its first child. With `round` it stays
/// in a circle of that radius.
pub fn ripple(id: impl Into<ElementId>, round: Option<f32>) -> Canvas<gpui::Hitbox> {
    ripple_of(id, round.map_or(Shape::Rect, Shape::Circle), "windowBgRipple")
}

/// The same in the colour that the style of its place names.
pub fn ripple_of(id: impl Into<ElementId>, shape: Shape, color: &'static str) -> Canvas<gpui::Hitbox> {
    let id = id.into();
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let waves: Waves = window.with_global_id(id, |id, window| {
                window.with_element_state(id, |waves: Option<Waves>, _| {
                    let waves = waves.unwrap_or_default();
                    (waves.clone(), waves)
                })
            });
            window.on_mouse_event({
                let waves = waves.clone();
                move |event: &MouseDownEvent, phase, window, _| {
                    if phase.capture()
                        && event.button == MouseButton::Left
                        && hitbox.is_hovered(window)
                    {
                        waves.borrow_mut().push((event.position, Instant::now(), None));
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event({
                let waves = waves.clone();
                move |_: &MouseUpEvent, phase, window, _| {
                    let mut waves = waves.borrow_mut();
                    if phase.capture() && !waves.is_empty() {
                        for (_, _, released) in waves.iter_mut() {
                            released.get_or_insert_with(Instant::now);
                        }
                        window.refresh();
                    }
                }
            });
            let mut waves = waves.borrow_mut();
            // It grows while the button is held and fades once it is let go.
            let left = |released: &Option<Instant>| {
                released.map_or(1., |at| 1. - part(at.elapsed(), RIPPLE_HIDE))
            };
            waves.retain(|(_, _, released)| left(released) > 0.);
            let moving = waves
                .iter()
                .any(|(_, start, released)| released.is_some() || part(start.elapsed(), RIPPLE_SHOW) < 1.);
            let (inside, corner) = match shape {
                Shape::Rect => (bounds, 0.),
                Shape::Rounded(corner) => (bounds, corner),
                Shape::Circle(radius) => {
                    let half = point(px(radius), px(radius));
                    (Bounds::new(bounds.center() - half, size(px(radius * 2.), px(radius * 2.))), radius)
                }
            };
            let half = (inside.size.width.as_f32() / 2., inside.size.height.as_f32() / 2.);
            let corner = corner.min(half.0).min(half.1);
            window.with_content_mask(Some(ContentMask { bounds, ..Default::default() }), |window| {
                for (at, start, released) in waves.iter() {
                    let mut color = c(color);
                    color.a *= left(released);
                    // From the press to the corner that is farthest from it
                    let from = *at - inside.center();
                    let from = (from.x.as_f32().clamp(-half.0, half.0), from.y.as_f32().clamp(-half.1, half.1));
                    let far = (from.0.abs() + half.0).hypot(from.1.abs() + half.1);
                    let radius = far * ease_out_quint(part(start.elapsed(), RIPPLE_SHOW));
                    if corner == 0. {
                        let (center, radius) = (inside.center() + point(px(from.0), px(from.1)), px(radius));
                        let circle = Bounds::new(center - point(radius, radius), size(radius * 2., radius * 2.));
                        window.paint_quad(fill(circle, color).corner_radii(radius));
                        continue;
                    }
                    // A content mask has no round corners, so the part of the
                    // circle inside the shape is drawn as one outline.
                    let from = pull_inside(from, half, corner);
                    let mut path = PathBuilder::fill();
                    for step in 0..RIPPLE_STEPS {
                        let angle = TAU * step as f32 / RIPPLE_STEPS as f32;
                        let reach = radius.min(reach(from, angle, half, corner));
                        let at = inside.center()
                            + point(px(from.0 + reach * angle.cos()), px(from.1 + reach * angle.sin()));
                        if step == 0 { path.move_to(at) } else { path.line_to(at) }
                    }
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color);
                    }
                }
            });
            if moving {
                window.request_animation_frame();
            }
        },
    )
    .absolute()
    .inset_0()
}

/// The corners of the outline of a ripple in a round shape
const RIPPLE_STEPS: usize = 72;

/// A point of a rectangle around zero, moved into the rectangle with rounded
/// corners if it is in what the rounding cuts off.
fn pull_inside(at: (f32, f32), half: (f32, f32), corner: f32) -> (f32, f32) {
    let middle = (half.0 - corner, half.1 - corner);
    let out = ((at.0.abs() - middle.0).max(0.), (at.1.abs() - middle.1).max(0.));
    let far = out.0.hypot(out.1);
    if far <= corner {
        return at;
    }
    let keep = corner / far;
    ((middle.0 + out.0 * keep).copysign(at.0), (middle.1 + out.1 * keep).copysign(at.1))
}

/// How far a ray from a point inside a rectangle with rounded corners goes
/// before it leaves it. The rectangle lies around zero.
fn reach(from: (f32, f32), angle: f32, half: (f32, f32), corner: f32) -> f32 {
    let way = (angle.cos(), angle.sin());
    let to_side = |from: f32, way: f32, half: f32| match way {
        way if way > 0. => (half - from) / way,
        way if way < 0. => (-half - from) / way,
        _ => f32::INFINITY,
    };
    let straight = to_side(from.0, way.0, half.0).min(to_side(from.1, way.1, half.1));
    let out = (from.0 + way.0 * straight, from.1 + way.1 * straight);
    let middle = (half.0 - corner, half.1 - corner);
    if out.0.abs() <= middle.0 || out.1.abs() <= middle.1 {
        return straight;
    }
    // It leaves through the arc of a corner.
    let apart = (from.0 - middle.0.copysign(out.0), from.1 - middle.1.copysign(out.1));
    let along = apart.0 * way.0 + apart.1 * way.1;
    let inside = along * along - (apart.0 * apart.0 + apart.1 * apart.1 - corner * corner);
    -along + inside.max(0.).sqrt()
}

/// The line under the tabs of one strip: the tab it is under, how far it is
/// from that tab and how much wider, and where it was drawn last
struct TabLine {
    tab: u64,
    left: Run,
    wider: Run,
    shown: (f32, f32),
    drawn: Instant,
}

impl TabLine {
    /// Where the line is, as its left edge and its width, when the chosen
    /// `tab` lies at `own`, and whether it is still on its way. It is led
    /// from its tab and not from the window: a strip that moves as a whole
    /// takes the line along.
    fn step(&mut self, tab: u64, own: (f32, f32), now: Instant) -> ((f32, f32), bool) {
        if self.tab != tab {
            // A strip that comes back after a while has its line in place.
            let lately = now.duration_since(self.drawn) < Duration::from_millis(300);
            let from = if lately { (self.shown.0 - own.0, self.shown.1 - own.1) } else { (0., 0.) };
            self.left = Run { from: from.0, to: 0., start: Some(now) };
            self.wider = Run { from: from.1, to: 0., start: Some(now) };
            self.tab = tab;
        }
        let (left, a) = self.left.step(0., SLIDE_WRAP_DURATION, now);
        let (wider, b) = self.wider.step(0., SLIDE_WRAP_DURATION, now);
        (self.shown, self.drawn) = ((own.0 + left, own.1 + wider), now);
        (self.shown, a || b)
    }
}

thread_local! {
    /// By the names of the strips. A window has one strip of a name.
    static TAB_LINES: RefCell<HashMap<&'static str, TabLine>> = RefCell::new(HashMap::new());
}

/// The line under the chosen tab of a strip, as discrete_sliders.cpp moves
/// it: from the tab that was chosen before it slides over and changes its
/// width in 150 ms. Every tab holds one where its line belongs, and the
/// chosen tab draws it.
pub fn tab_line(strip: &'static str, tab: u64, chosen: bool, color: &'static str) -> Canvas<()> {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            if !chosen {
                return;
            }
            let now = Instant::now();
            let own = (bounds.left().as_f32(), bounds.size.width.as_f32());
            let ((left, width), moving) = TAB_LINES.with_borrow_mut(|lines| {
                let line = lines.entry(strip).or_insert_with(|| {
                    TabLine { tab, left: Run::at(0.), wider: Run::at(0.), shown: own, drawn: now }
                });
                line.step(tab, own, now)
            });
            let line = Bounds::new(point(px(left), bounds.top()), size(px(width), bounds.size.height));
            // barRadius
            let round = Corners { top_left: px(2.), top_right: px(2.), ..Default::default() };
            window.paint_quad(fill(line, c(color)).corner_radii(round));
            if moving {
                window.request_animation_frame();
            }
        },
    )
}

/// skeleton_glare.cpp: a soft light of the colour behind them runs over the
/// shapes that stand for what is on its way, a second across after a second
/// of rest. It belongs into a relative element as its last child.
pub fn glare(id: impl Into<ElementId>, behind: &'static str) -> AnyElement {
    // anim::Disabled: no light at all.
    if STILL.load(Ordering::Relaxed) {
        return div().into_any_element();
    }
    // kMaxGlareOpaque
    let (middle, edge) = (c(behind).opacity(0.5), c(behind).opacity(0.));
    let half = |from, to| {
        div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
    };
    let light = div().absolute().top_0().bottom_0().w_full().flex().child(half(edge, middle)).child(half(middle, edge));
    // kWait and kSlide
    let turn = Animation::new(span(2000)).repeat();
    let light = light.with_animation(id, turn, |el, t| el.left(gpui::relative((t * 2. - 1.).max(0.) * 2. - 1.)));
    div().absolute().inset_0().overflow_hidden().child(light).into_any_element()
}

/// A row of a list that makes room for itself.
pub struct Grow {
    child: AnyElement,
    width: f32,
    start: Instant,
    /// It gives its room back instead.
    leaving: bool,
    /// How long it takes, and along which curve
    pace: (u64, fn(f32) -> f32),
}

impl Grow {
    fn amount(&self) -> f32 {
        let (ms, curve) = self.pace;
        let passed = curve(part(self.start.elapsed(), ms));
        if self.leaving { 1. - passed } else { passed }
    }
}

/// Whether it still needs help to make room
pub fn growing(start: Instant) -> bool {
    passed(start, USUAL) < 1.
}

/// HistoryWidget::startItemRevealAnimations: a new message makes room for
/// itself in itemRevealDuration along anim::easeOutCirc. It does not fade
/// in: the list uncovers it from its top.
pub fn reveal(child: AnyElement, width: f32, start: Instant) -> Grow {
    let child = div().w_full().child(child).into_any_element();
    Grow { child, width, start, leaving: false, pace: (ITEM_REVEAL_DURATION, ease_out_circ) }
}

/// Whether it is still being uncovered
pub fn revealing(start: Instant) -> bool {
    part(start.elapsed(), ITEM_REVEAL_DURATION) < 1.
}

/// The same for a row that goes away. It can no longer be clicked.
pub fn shrink(child: AnyElement, width: f32, start: Instant) -> Grow {
    let child = div()
        .relative()
        .w_full()
        .opacity(1. - passed(start, USUAL))
        .child(child)
        .child(div().absolute().inset_0().occlude())
        .into_any_element();
    Grow { child, width, start, leaving: true, pace: (USUAL, ease) }
}

impl Element for Grow {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let room = size(AvailableSpace::Definite(px(self.width)), AvailableSpace::MinContent);
        let full = self.child.layout_as_root(room, window, cx);
        window.request_animation_frame();
        let mut style = Style::default();
        style.size.width = px(self.width).into();
        style.size.height = (full.height * self.amount()).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds, ..Default::default() }), |window| {
            self.child.prepaint_at(bounds.origin, window, cx);
        });
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds, ..Default::default() }), |window| {
            self.child.paint(window, cx);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_closed_fades_once() {
        let mut ghost = Ghost::default();
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        assert!(ghost.step(None, start).is_none());
        assert!(ghost.step(Some(&7), start).is_none());
        assert_eq!(ghost.step(None, start), Some((7, 1.)));
        let (value, seen) = ghost.step(None, later(QUICK / 2)).unwrap();
        assert!(value == 7 && (0.4..0.6).contains(&seen));
        assert!(ghost.step(None, later(QUICK)).is_none());
        assert!(ghost.step(None, later(QUICK + 1)).is_none());
    }

    #[test]
    fn lengths_move_only_with_their_state() {
        let mut width = Tween::default();
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        assert_eq!(width.step(300., 0, true, start), (300., false));
        // The window became wider.
        assert_eq!(width.step(400., 0, true, later(5)), (400., false));
        assert_eq!(width.step(60., 1, true, later(10)), (400., true));
        let (half, moving) = width.step(60., 1, true, later(60));
        assert!(moving && half > 60. && half < 400.);
        assert_eq!(width.step(60., 1, true, later(400)), (60., false));
        assert_eq!(width.step(300., 0, false, later(500)), (300., false));
    }

    #[test]
    fn numbers_run_to_their_new_values() {
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        let mut run = Run::at(0.);
        assert_eq!(run.step(0., 120, start), (0., false));
        assert_eq!(run.step(1., 120, start), (0., true));
        let (half, moving) = run.step(1., 120, later(60));
        assert!(moving && (half - 0.5).abs() < 0.01);
        // It turns back from where it is, and takes the whole time again.
        let (from, _) = run.step(0., 120, later(60));
        let (quarter, _) = run.step(0., 120, later(120));
        assert!((from - 0.5).abs() < 0.01 && (quarter - 0.25).abs() < 0.01);
        assert_eq!(run.step(0., 120, later(400)), (0., false));
    }

    #[test]
    fn the_line_under_the_tabs_slides_with_its_strip() {
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        let mut line = TabLine { tab: 1, left: Run::at(0.), wider: Run::at(0.), shown: (10., 40.), drawn: start };
        assert_eq!(line.step(1, (10., 40.), later(10)), ((10., 40.), false));
        // Another tab is chosen while the whole strip has moved by 30: the
        // line starts where it was seen and is half of the way after 75 ms.
        assert_eq!(line.step(2, (130., 60.), later(20)), ((10., 40.), true));
        let ((left, width), moving) = line.step(2, (100., 60.), later(95));
        assert!(moving && (left - 40.).abs() < 0.5 && (width - 50.).abs() < 0.5, "{left} {width}");
        assert_eq!(line.step(2, (100., 60.), later(400)), ((100., 60.), false));
        // Its tab moves: it goes along at once.
        assert_eq!(line.step(2, (70., 60.), later(410)), ((70., 60.), false));
        // The strip is back after a while with another tab: no slide.
        assert_eq!(line.step(3, (200., 30.), later(2000)).0, (200., 30.));
    }

    #[test]
    fn curves_and_shapes_are_those_of_telegram() {
        let curves: [fn(f32) -> f32; 10] = [
            linear, ease, ease_out_circ, ease_out_quint, sine_in_out, half_sine, ease_out_back,
            ease_in_circ, ease_in_cubic, ease_in_quint,
        ];
        for curve in curves {
            assert!(curve(0.).abs() < 1e-5 && (curve(1.) - 1.).abs() < 1e-5);
        }
        assert!((ease_out_circ(0.5) - 0.866).abs() < 0.001);
        assert!((ease_out_quint(0.5) - 0.96875).abs() < 0.001);
        // A thing that shakes: there, back through its place to the other
        // side, and at rest when the time is over.
        assert_eq!([0., 1. / 6., 0.25, 2. / 6., 5. / 6., 1.].map(shake), [0., 4., 0., -4., 4., 0.]);
        // A menu starts half as wide and a third as high, and is not seen yet.
        assert_eq!(unfolded(0.), (0.5, 0.3, 0., 0.));
        assert_eq!(unfolded(0.95), (1., 1., 1., ease_out_circ(0.95)));
        // A ripple in a button of 40 by 20 with corners of 10: straight out
        // to a side, and to the arc of a corner, not to the corner itself.
        let (half, corner) = ((20., 10.), 10.);
        assert!((reach((0., 0.), 0., half, corner) - 20.).abs() < 1e-4);
        assert!((reach((0., 0.), PI / 2., half, corner) - 10.).abs() < 1e-4);
        assert!((reach((10., 0.), PI / 4., half, corner) - 10.).abs() < 1e-3);
        let pulled = pull_inside((20., 10.), half, corner);
        assert!((pulled.0 - 17.07).abs() < 0.01 && (pulled.1 - 7.07).abs() < 0.01);
        assert_eq!(pull_inside((3., -4.), half, corner), (3., -4.));
    }
}
