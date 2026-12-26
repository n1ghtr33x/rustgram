//! How things move: appearing, leaving, folding, ripples and so on.
//! Durations follow Telegram Desktop's basic.style.

use crate::kit::theme::c;
use gpui::{
    Animation, AnimationElement, AnimationExt, AnyElement, App, AvailableSpace, Bounds, Canvas,
    ContentMask, Div, Element, ElementId, GlobalElementId, HitboxBehavior, Hsla, InspectorElementId,
    IntoElement, LayoutId, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point,
    SpringAnimation, SpringConfig, Style, Window, canvas, div, fill, point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    sync::{
        OnceLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};

/// Menus and boxes
pub const QUICK: u64 = 150;
/// Panels, columns and new messages
pub const USUAL: u64 = 220;
/// How long a message stays marked after a jump to it
const FLASH: f32 = 1.4;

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

pub fn ease(t: f32) -> f32 {
    1. - (1. - t.clamp(0., 1.)).powi(3)
}

/// The part of `ms` that has passed since `start`, eased, from 0 to 1.
pub fn passed(start: Instant, ms: u64) -> f32 {
    ease(part(start.elapsed(), ms))
}

/// How strongly a message is marked `start` after a jump to it.
pub fn flash(start: Instant) -> f32 {
    (1. - start.elapsed().as_secs_f32() / FLASH).clamp(0., 1.)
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
    let seen = SEEN.get();
    let animation = Animation::new(span(ms)).with_easing(ease);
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
        if let Some(current) = current {
            *self = Self { last: Some(current.clone()), since: None };
            return None;
        }
        let last = self.last.as_ref()?;
        let since = *self.since.get_or_insert(now);
        let gone = part(now.duration_since(since), QUICK);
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
        if self.state.replace(state).is_some_and(|before| before != state) {
            (self.from, self.start) = (self.shown, may_move.then_some(now));
        }
        let t = self.start.map_or(1., |start| ease(part(now.duration_since(start), USUAL)));
        if t >= 1. {
            self.start = None;
        }
        self.shown = self.from + (to - self.from) * t;
        (self.shown, t < 1.)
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

/// The circle that spreads from a press. It belongs into a relative element as
/// its first child. With `round` it stays in a circle of that radius.
pub fn ripple(id: impl Into<ElementId>, round: Option<f32>) -> Canvas<gpui::Hitbox> {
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
            let left = |released: &Option<Instant>| {
                released.map_or(1., |at| 1. - at.elapsed().as_secs_f32() / 0.35)
            };
            waves.retain(|(_, _, released)| left(released) > 0.);
            let corner = bounds.size.width.as_f32().hypot(bounds.size.height.as_f32());
            let moving =
                waves.iter().any(|(_, start, released)| released.is_some() || passed(*start, 450) < 1.);
            window.with_content_mask(Some(ContentMask { bounds, ..Default::default() }), |window| {
                for (at, start, released) in waves.iter() {
                    let (center, most) = match round {
                        Some(round) => (bounds.center(), round),
                        None => (*at, corner),
                    };
                    let radius = px(most * (0.15 + 0.85 * passed(*start, 450)));
                    let circle = Bounds::new(
                        center - point(radius, radius),
                        size(radius * 2., radius * 2.),
                    );
                    let color = c("windowFg").opacity(0.09 * left(released));
                    window.paint_quad(fill(circle, color).corner_radii(radius));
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

/// A row of a list that makes room for itself.
pub struct Grow {
    child: AnyElement,
    width: f32,
    start: Instant,
    /// It gives its room back instead.
    leaving: bool,
}

impl Grow {
    fn amount(&self) -> f32 {
        let passed = passed(self.start, USUAL);
        if self.leaving { 1. - passed } else { passed }
    }
}

/// Whether it still needs help to make room
pub fn growing(start: Instant) -> bool {
    passed(start, USUAL) < 1.
}

pub fn grow(child: AnyElement, width: f32, start: Instant) -> Grow {
    let child = div().w_full().opacity(passed(start, USUAL)).child(child).into_any_element();
    Grow { child, width, start, leaving: false }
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
    Grow { child, width, start, leaving: true }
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
}
