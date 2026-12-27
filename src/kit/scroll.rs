//! Scroll bars and the lines at the edges of what scrolls: GPUI draws
//! neither. scroll_area.cpp and elastic_scroll.cpp of Telegram Desktop.

use crate::kit::{
    anim::{self, Run},
    theme::c,
};
use gpui::{
    AnyElement, App, Bounds, Div, Element, ElementId, GlobalElementId, HitboxBehavior,
    InspectorElementId, IntoElement, LayoutId, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, RenderOnce, ScrollHandle, Stateful, Task, Window,
    canvas, fill, point, prelude::*, px, size,
};
use std::{
    cell::RefCell,
    rc::Rc,
    time::{Duration, Instant},
};

/// ScrollArea.hiding: how long a bar stays when nothing moves any more
const HIDING: Duration = Duration::from_millis(1000);
/// ScrollArea.duration: it appears, goes and changes its colour in this
const DURATION: u64 = 150;

/// A ScrollArea of widgets.style
#[derive(Clone, Copy)]
struct Look {
    /// width, and deltax: what stays free on both sides of the bar
    width: f32,
    side: f32,
    /// deltat and deltab
    ends: f32,
    round: f32,
    /// minHeight, or scrollBarMin where the list is an ElasticScroll
    least: f32,
    /// hiding: whether it goes away when nothing moves
    hides: bool,
    /// bg, bgOver, barBg, barBgOver
    colors: [&'static str; 4],
}

/// defaultScrollArea
const USUAL: Look = Look {
    width: 10.,
    side: 3.,
    ends: 3.,
    round: 2.,
    least: 20.,
    hides: true,
    colors: ["scrollBg", "scrollBgOver", "scrollBarBg", "scrollBarBgOver"],
};

/// What a bar shows the place of, and moves
#[derive(Clone)]
enum Source {
    Div(ScrollHandle),
    List(ListState),
}

impl Source {
    /// The part of the window in which it scrolls
    fn view(&self) -> Bounds<Pixels> {
        match self {
            Self::Div(scroll) => scroll.bounds(),
            Self::List(list) => list.viewport_bounds(),
        }
    }

    /// How far down it is scrolled, and how far it can be
    fn place(&self) -> (f32, f32) {
        let (at, most) = match self {
            Self::Div(scroll) => (scroll.offset(), scroll.max_offset()),
            // ponytail: a list knows the heights of the rows that it has drawn
            // only, so in a long chat the bar is too long until they are seen.
            Self::List(list) => (list.scroll_px_offset_for_scrollbar(), list.max_offset_for_scrollbar()),
        };
        (-at.y.as_f32(), most.y.as_f32())
    }

    fn scroll_to(&self, top: f32) {
        match self {
            Self::Div(scroll) => scroll.set_offset(point(scroll.offset().x, px(-top))),
            Self::List(list) => list.set_offset_from_scrollbar(point(px(0.), px(-top))),
        }
    }
}

/// The scroll bar of a list. It is the last child of what scrolls, or lies
/// after it: it draws itself over the right edge of the list wherever it is.
#[derive(IntoElement)]
pub struct Bar {
    source: Source,
    look: Look,
    edges: bool,
    /// How far to the right of its list it stands
    outside: f32,
    moved: Option<Moved>,
}

/// What is done after a bar has moved its list
type Moved = Rc<dyn Fn(&(), &mut Window, &mut App)>;

/// The bar of a `div` that scrolls.
pub fn bar(scroll: &ScrollHandle) -> Bar {
    Bar { source: Source::Div(scroll.clone()), look: USUAL, edges: false, outside: 0., moved: None }
}

/// The bar of a `list`.
pub fn list_bar(list: &ListState) -> Bar {
    Bar { source: Source::List(list.clone()), look: USUAL, edges: false, outside: 0., moved: None }
}

impl Bar {
    /// scrollBarMin: the chat list and the messages are ElasticScroll.
    pub fn long(mut self) -> Self {
        self.look.least = 40.;
        self
    }

    /// historyScroll
    pub fn history(mut self) -> Self {
        let colors = ["historyScrollBg", "historyScrollBgOver", "historyScrollBarBg", "historyScrollBarBgOver"];
        self.look = Look { width: 12., round: 3., least: 40., colors, ..USUAL };
        self
    }

    /// defaultSolidScroll of the boxes and of the emoji panel: it stays.
    pub fn solid(mut self) -> Self {
        self.look = Look { width: 14., side: 5., ends: 6., hides: false, ..USUAL };
        self
    }

    /// scroll_content_shadow.cpp: a line where more lies above or below.
    pub fn edges(mut self) -> Self {
        self.edges = true;
        self
    }

    /// The list has room to its right in what holds it, and the bar stands at
    /// the edge of that.
    pub fn outside(mut self, by: f32) -> Self {
        self.outside = by;
        self
    }

    /// What to do after the bar has moved the list: a list tells its own
    /// handler of the wheel only.
    pub fn moved(mut self, moved: impl Fn(&(), &mut Window, &mut App) + 'static) -> Self {
        self.moved = Some(Rc::new(moved));
        self
    }
}

struct State {
    /// How far it was scrolled and could be when it was drawn last
    place: (f32, f32),
    /// When it last had a reason to be seen, and for when it is woken
    awake: Instant,
    woken: Option<Instant>,
    wake: Option<Task<()>>,
    shown: Run,
    /// The pointer is over its room, and over the bar itself
    over: Run,
    over_bar: Run,
    pointer: (bool, bool),
    /// The lines above and below
    above: Run,
    below: Run,
    /// The bar is being dragged: how far below its top it is held
    held: Option<f32>,
}

impl RenderOnce for Bar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Bar { source, look, edges, outside, moved } = self;
        // The part of the window in which the list scrolls, with what lies
        // to its right
        let view = {
            let source = source.clone();
            move || {
                let mut view = source.view();
                view.size.width += px(outside);
                view
            }
        };
        let room = {
            let view = view.clone();
            move || {
                let view = view();
                let origin = point(view.right() - px(look.width), view.top());
                Bounds::new(origin, size(px(look.width), view.size.height))
            }
        };
        canvas(
            {
                let source = source.clone();
                // The wheel still reaches the list under it.
                move |_, window, _| {
                    let scrolls = source.place().1 > 0.;
                    scrolls.then(|| window.insert_hitbox(room(), HitboxBehavior::BlockMouseExceptScroll))
                }
            },
            move |_, hitbox, window, cx| {
                let Some(hitbox) = hitbox else { return };
                let now = Instant::now();
                let (view, (top, most)) = (view(), source.place());
                let track = Bounds::new(
                    point(view.right() - px(look.width - look.side), view.top() + px(look.ends)),
                    size(px(look.width - look.side * 2.), view.size.height - px(look.ends * 2.)),
                );
                let (seen, available) = (view.size.height.as_f32(), track.size.height.as_f32());
                // ElasticScrollBar::refreshGeometry
                let length = (available * seen / (most + seen)).max(look.least.min(available / 2.));
                let free = (available - length).max(1.);
                let bar = Bounds::new(
                    track.origin + point(px(0.), px(free * (top / most).clamp(0., 1.))),
                    size(track.size.width, px(length)),
                );
                let state = window.with_global_id("scroll-bar".into(), |id, window| {
                    window.with_element_state(id, |state: Option<Rc<RefCell<State>>>, _| {
                        let state = state.unwrap_or_else(|| {
                            let (on, off) = (Run::at(f32::from(!look.hides)), Run::at(0.));
                            Rc::new(RefCell::new(State {
                                place: (f32::NAN, f32::NAN),
                                awake: now,
                                woken: None,
                                wake: None,
                                shown: on,
                                over: off,
                                over_bar: off,
                                pointer: (false, false),
                                above: off,
                                below: off,
                                held: None,
                            }))
                        });
                        (state.clone(), state)
                    })
                });
                // Where the bar goes when the pointer at `y` holds it
                let pull = {
                    let (source, moved) = (source.clone(), moved.clone());
                    move |y: Pixels, held: f32, window: &mut Window, cx: &mut App| {
                        let at = ((y - track.top()).as_f32() - held).clamp(0., free);
                        source.scroll_to(most * at / free);
                        if let Some(moved) = &moved {
                            moved(&(), window, cx);
                        }
                        window.refresh();
                    }
                };
                window.on_mouse_event({
                    let (state, source, hitbox, pull) = (state.clone(), source.clone(), hitbox.clone(), pull.clone());
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if !phase.bubble() || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                            return;
                        }
                        // ScrollBar::mousePressEvent: beside the bar, the bar
                        // comes under the pointer.
                        let held = match bar.contains(&event.position) {
                            true => (event.position.y - bar.top()).as_f32(),
                            false => length / 2.,
                        };
                        state.borrow_mut().held = Some(held);
                        if let Source::List(list) = &source {
                            list.scrollbar_drag_started();
                        }
                        pull(event.position.y, held, window, cx);
                        cx.stop_propagation();
                    }
                });
                let release = {
                    let (state, source) = (state.clone(), source.clone());
                    move |window: &mut Window| {
                        if state.borrow_mut().held.take().is_some() {
                            if let Source::List(list) = &source {
                                list.scrollbar_drag_ended();
                            }
                            window.refresh();
                        }
                    }
                };
                window.on_mouse_event({
                    let (state, hitbox, release) = (state.clone(), hitbox.clone(), release.clone());
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if !phase.capture() {
                            return;
                        }
                        let (held, before) = (state.borrow().held, state.borrow().pointer);
                        match held {
                            Some(held) if event.dragging() => return pull(event.position.y, held, window, cx),
                            // The button was let go outside of the window.
                            Some(_) => release(window),
                            None => {}
                        }
                        let over = hitbox.is_hovered(window);
                        if before != (over, over && bar.contains(&event.position)) {
                            window.refresh();
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _| {
                    if phase.capture() {
                        release(window);
                    }
                });
                let mut state = state.borrow_mut();
                let state = &mut *state;
                let over = hitbox.is_hovered(window);
                let over_bar = over && bar.contains(&window.mouse_position());
                let held = state.held.is_some();
                // ElasticScrollBar: it shows itself when the list has moved
                // and while the pointer is over it or holds it.
                if state.place != (top, most) || over || held {
                    (state.place, state.awake) = ((top, most), now);
                }
                state.pointer = (over, over_bar);
                let stays = !look.hides || now.duration_since(state.awake) < HIDING;
                let (lit_bar, a) = state.over_bar.step(f32::from(over_bar || held), DURATION, now);
                let (lit, b) = state.over.step(f32::from(over || held), DURATION, now);
                let (shown, c3) = state.shown.step(f32::from(stays), DURATION, now);
                let lit = lit.max(lit_bar);
                let shown = shown.max(lit);
                let [bg, bg_over, bar_bg, bar_over] = look.colors.map(c);
                let round = px(look.round);
                window.paint_quad(fill(track, anim::mix(bg, bg_over, lit).opacity(shown)).corner_radii(round));
                window.paint_quad(fill(bar, anim::mix(bar_bg, bar_over, lit_bar).opacity(shown)).corner_radii(round));
                let mut moving = a || b || c3;
                if edges {
                    let (above, d) = state.above.step(f32::from(top > 0.5), anim::FADE_WRAP_DURATION, now);
                    let (below, e) = state.below.step(f32::from(top < most - 0.5), anim::FADE_WRAP_DURATION, now);
                    for (y, alpha) in [(view.top(), above), (view.bottom() - px(1.), below)] {
                        let line = Bounds::new(point(view.left(), y), size(view.size.width, px(1.)));
                        window.paint_quad(fill(line, c("shadowFg").opacity(alpha)));
                    }
                    moving |= d || e;
                }
                if moving {
                    window.request_animation_frame();
                } else if look.hides && stays && state.woken != Some(state.awake) {
                    // Nothing draws the window when the time to go has come.
                    let left = HIDING.saturating_sub(now.duration_since(state.awake)) + Duration::from_millis(10);
                    state.woken = Some(state.awake);
                    state.wake = Some(window.spawn(cx, async move |cx| {
                        cx.background_executor().timer(left).await;
                        cx.update(|window, _| window.refresh()).ok();
                    }));
                }
            },
        )
        .absolute()
        .size_0()
    }
}

/// A `div` that scrolls and keeps no handle of its own gets one here, and its
/// bar with it. `look` chooses the bar: `|bar| bar.solid()`.
pub fn scrolled(id: impl Into<ElementId>, list: Stateful<Div>, look: fn(Bar) -> Bar) -> Scrolled {
    Scrolled { id: id.into(), list: Some(list), look }
}

pub struct Scrolled {
    id: ElementId,
    list: Option<Stateful<Div>>,
    look: fn(Bar) -> Bar,
}

impl Element for Scrolled {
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
        window.with_element_state(id.unwrap(), |scroll: Option<ScrollHandle>, window| {
            let scroll = scroll.unwrap_or_default();
            let list = self.list.take().unwrap().track_scroll(&scroll).child((self.look)(bar(&scroll)));
            let mut list = list.into_any_element();
            ((list.request_layout(window, cx), list), scroll)
        })
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        list: &mut AnyElement,
        window: &mut Window,
        cx: &mut App,
    ) {
        list.prepaint(window, cx);
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        list: &mut AnyElement,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        list.paint(window, cx);
    }
}
