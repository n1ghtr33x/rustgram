//! Scroll bars and the lines at the edges of what scrolls: GPUI draws
//! neither. scroll_area.cpp and elastic_scroll.cpp of Telegram Desktop.

use crate::kit::{
    anim::{self, Run},
    theme::c,
};
use gpui::{
    AnyElement, App, Bounds, Canvas, CursorStyle, Div, Element, ElementId, GlobalElementId, HitboxBehavior,
    InspectorElementId, IntoElement, LayoutId, ListState, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderOnce, ScrollHandle, Stateful, Task, Window, WindowId,
    canvas, fill, point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::{Duration, Instant},
};

#[path = "scroll_auto.rs"]
mod auto;
pub use auto::stop_auto;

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
    /// Less than nothing makes the ends of the bar round.
    round: f32,
    /// minHeight, or scrollBarMin where the list is an ElasticScroll
    least: f32,
    /// An ElasticScroll shows its bar for a moment when it is first drawn.
    elastic: bool,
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
    elastic: false,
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

    /// Returns whether the list could go there at all.
    fn scroll_by(&self, by: f32) -> bool {
        match self {
            Self::Div(_) => {
                let (top, most) = self.place();
                let to = (top + by).clamp(0., most.max(0.));
                self.scroll_to(to);
                to != top
            }
            Self::List(list) => {
                let before = list.logical_scroll_top();
                scroll_list(list, px(by));
                list.logical_scroll_top() != before
            }
        }
    }
}

/// Scrolls a list by so much. One that stands at its end is counted by
/// `ListState::scroll_by` from below its last row, so that a little way up
/// would lead nowhere.
pub fn scroll_list(list: &ListState, by: Pixels) {
    if by < px(0.) && list.logical_scroll_top().item_ix >= list.item_count() {
        let top = list.scroll_px_offset_for_scrollbar().y;
        list.set_offset_from_scrollbar(point(px(0.), top - by));
    } else {
        // It finds out the heights of the rows that it comes to.
        list.scroll_by(by);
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
    /// Whether the middle button makes the list go by itself
    auto: bool,
}

/// What is done after a bar has moved its list
type Moved = Rc<dyn Fn(&(), &mut Window, &mut App)>;

/// The bar of a `div` that scrolls.
pub fn bar(scroll: &ScrollHandle) -> Bar {
    Bar { source: Source::Div(scroll.clone()), look: USUAL, edges: false, outside: 0., moved: None, auto: false }
}

/// The bar of a `list`.
pub fn list_bar(list: &ListState) -> Bar {
    Bar { source: Source::List(list.clone()), look: USUAL, edges: false, outside: 0., moved: None, auto: false }
}

impl Bar {
    /// scrollBarMin: the chat list and the messages are ElasticScroll.
    pub fn long(mut self) -> Self {
        (self.look.least, self.look.elastic) = (40., true);
        self
    }

    /// historyScroll
    pub fn history(mut self) -> Self {
        let colors = ["historyScrollBg", "historyScrollBgOver", "historyScrollBarBg", "historyScrollBarBgOver"];
        self.look = Look { width: 12., round: 3., least: 40., elastic: true, colors, ..USUAL };
        self
    }

    /// defaultSolidScroll of the boxes: it stays.
    pub fn solid(mut self) -> Self {
        self.look = Look { width: 14., side: 5., ends: 6., hides: false, ..USUAL };
        self
    }

    /// emojiScroll of the emoji panel: a thin bar with round ends that stays.
    pub fn emoji(mut self) -> Self {
        self.look = Look { width: 7., side: 2., round: -1., hides: false, ..USUAL };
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

    /// The middle button scrolls the list: MiddleClickAutoscroll.
    pub fn auto(mut self) -> Self {
        self.auto = true;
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
    sight: Sight,
    /// For which moment of `sight.awake` the window is woken
    woken: Option<Instant>,
    /// Whether the pointer is over the list
    inside: bool,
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
    /// The list goes by itself
    going: Option<auto::Going>,
}

/// Whether a bar has a reason to be seen
struct Sight {
    /// When it last had one
    awake: Option<Instant>,
    /// The pointer was over the bar or held it when it was drawn last
    busy: bool,
}

impl Sight {
    /// Takes note of a frame in which the list has `moved` or the pointer is
    /// over the bar or holds it (`busy`). Returns whether the bar stays, and
    /// in how long the window is to be drawn again so that it can go. While
    /// the pointer keeps the bar nothing wakes the window: the second begins
    /// when the pointer leaves, as with ElasticScrollBar::leaveEventHook.
    fn keep(&mut self, moved: bool, busy: bool, hides: bool, now: Instant) -> (bool, Option<Duration>) {
        let was_busy = std::mem::replace(&mut self.busy, busy);
        if moved || busy || was_busy {
            self.awake = Some(now);
        }
        let since = self.awake.map(|at| now.duration_since(at));
        let stays = !hides || since.is_some_and(|since| since < HIDING);
        let left = || HIDING.saturating_sub(since.unwrap_or_default()) + Duration::from_millis(10);
        (stays, (hides && stays && !busy).then(left))
    }
}

/// Whether the pointer has just come: `inside` now, and it `was` not. What it
/// `was` is written in any case, or a leaving would never be noted.
fn entered(was: &mut bool, inside: bool) -> bool {
    !std::mem::replace(was, inside) && inside
}

impl RenderOnce for Bar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let Bar { source, look, edges, outside, moved, auto } = self;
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
                    // The list itself is watched for the pointer that comes.
                    scrolls.then(|| {
                        let list = window.insert_hitbox(source.view(), HitboxBehavior::Normal);
                        (list, window.insert_hitbox(room(), HitboxBehavior::BlockMouseExceptScroll))
                    })
                }
            },
            move |_, hitboxes, window, cx| {
                let Some((list, hitbox)) = hitboxes else { return };
                let now = Instant::now();
                let (view, (top, most)) = (view(), source.place());
                let track = Bounds::new(
                    point(view.right() - px(look.width - look.side), view.top() + px(look.ends)),
                    size(px(look.width - look.side * 2.), view.size.height - px(look.ends * 2.)),
                );
                let (length, free) =
                    bar_of(track.size.height.as_f32(), view.size.height.as_f32(), most, look.least);
                let bar = Bounds::new(
                    track.origin + point(px(0.), px(free * (top / most).clamp(0., 1.))),
                    size(track.size.width, px(length)),
                );
                let state = window.with_global_id("scroll-bar".into(), |id, window| {
                    window.with_element_state(id, |state: Option<Rc<RefCell<State>>>, _| {
                        let state = state.unwrap_or_else(|| {
                            let (on, off) = (Run::at(f32::from(!look.hides)), Run::at(0.));
                            Rc::new(RefCell::new(State {
                                // scroll_area.cpp shows no bar before something moves.
                                place: if look.elastic { (f32::NAN, f32::NAN) } else { (top, most) },
                                sight: Sight { awake: None, busy: false },
                                woken: None,
                                inside: false,
                                wake: None,
                                shown: on,
                                over: off,
                                over_bar: off,
                                pointer: (false, false),
                                above: off,
                                below: off,
                                held: None,
                                going: None,
                            }))
                        });
                        (state.clone(), state)
                    })
                });
                // Where the bar goes when the pointer at `y` holds it
                if auto {
                    window.on_mouse_event({
                        let (state, list) = (state.clone(), list.clone());
                        move |event: &MouseDownEvent, phase, window, cx| {
                            if !phase.capture() {
                                return;
                            }
                            // Any press ends it, and does nothing else.
                            let ends = state.borrow_mut().going.take().is_some();
                            if !ends {
                                if event.button != MouseButton::Middle || !list.is_hovered(window) {
                                    return;
                                }
                                state.borrow_mut().going = Some(auto::Going::new(event.position, window));
                                auto::note(Rc::downgrade(&state));
                            }
                            window.refresh();
                            cx.stop_propagation();
                        }
                    });
                    let state = state.clone();
                    window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                        if !phase.capture() || event.button != MouseButton::Middle {
                            return;
                        }
                        let mut state = state.borrow_mut();
                        let (own, ends) = state.going.as_mut().map(auto::Going::release).unwrap_or_default();
                        if ends {
                            state.going = None;
                            window.refresh();
                        }
                        if own {
                            cx.stop_propagation();
                        }
                    });
                }
                let pull = {
                    let (source, moved) = (source.clone(), moved.clone());
                    move |y: Pixels, held: f32, window: &mut Window, cx: &mut App| {
                        source.scroll_to(pulled((y - track.top()).as_f32(), held, free, most));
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
                    let (state, hitbox, release, list) = (state.clone(), hitbox.clone(), release.clone(), list.clone());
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
                        // enterEventHook: the pointer has come to the list.
                        let came = entered(&mut state.borrow_mut().inside, list.is_hovered(window));
                        if came {
                            state.borrow_mut().sight.awake = Some(Instant::now());
                        }
                        let going = state.borrow().going.is_some();
                        if going || came || before != (over, over && bar.contains(&event.position)) {
                            window.refresh();
                        }
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, window, _| {
                    if phase.capture() {
                        release(window);
                    }
                });
                let told = moved;
                let mut state = state.borrow_mut();
                let state = &mut *state;
                let over = hitbox.is_hovered(window);
                let over_bar = over && bar.contains(&window.mouse_position());
                let held = state.held.is_some();
                // ElasticScrollBar: it shows itself when the list has moved
                // and while the pointer is over it or holds it.
                let moved = std::mem::replace(&mut state.place, (top, most)) != (top, most);
                state.pointer = (over, over_bar);
                let (stays, wake) = state.sight.keep(moved, over || held, look.hides, now);
                let (lit_bar, a) = state.over_bar.step(f32::from(over_bar || held), DURATION, now);
                let (lit, b) = state.over.step(f32::from(over || held), DURATION, now);
                let (shown, c3) = state.shown.step(f32::from(stays), DURATION, now);
                let lit = lit.max(lit_bar);
                let shown = shown.max(lit);
                let [bg, bg_over, bar_bg, bar_over] = look.colors.map(c);
                let round = if look.round < 0. { track.size.width / 2. } else { px(look.round) };
                window.paint_quad(fill(track, anim::mix(bg, bg_over, lit).opacity(shown)).corner_radii(round));
                window.paint_quad(fill(bar, anim::mix(bar_bg, bar_over, lit_bar).opacity(shown)).corner_radii(round));
                let mut moving = a || b || c3;
                if let Some(to) = stop_reached(source.view(), (top, most), window) {
                    source.scroll_to(to);
                    moving = true;
                }
                if let Some(by) = key_scrolled(source.view(), window) {
                    source.scroll_by(by);
                    moving = true;
                }
                state.going.take_if(|going| going.is_over(window));
                if let Some(going) = &mut state.going {
                    let mouse = window.mouse_position().y;
                    let by = going.step(mouse, now);
                    if by != 0. {
                        going.moves = source.scroll_by(by);
                        if let Some(told) = told {
                            window.defer(cx, move |window, cx| told(&(), window, cx));
                        }
                    }
                    going.draw(mouse, window);
                    window.set_cursor_style(CursorStyle::ResizeUpDown, &list);
                    moving |= going.moves;
                }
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
                } else if let Some(left) = wake.filter(|_| state.woken != state.sight.awake) {
                    // Nothing draws the window when the time to go has come.
                    state.woken = state.sight.awake;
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

/// ElasticScrollBar::refreshGeometry: how long the bar is and how far it can
/// go in a track of `room`, for a list that shows `seen` of itself and can be
/// scrolled by `most`.
fn bar_of(room: f32, seen: f32, most: f32, least: f32) -> (f32, f32) {
    let length = (room * seen / (most + seen)).max(least.min(room / 2.));
    (length, (room - length).max(1.))
}

/// How far the list is scrolled when the pointer is `at` below the top of the
/// track and holds the bar `held` below the top of the bar.
fn pulled(at: f32, held: f32, free: f32, most: f32) -> f32 {
    most * (at - held).clamp(0., free) / free
}

/// The stop of the keys that has to be seen: the window, since when, and once
/// it has been drawn where it is and which part of the window it is seen in
type Stop = (WindowId, Instant, Option<[Bounds<Pixels>; 2]>);
/// A key that scrolls what lies at a place: the window, since when, the place,
/// and by how many pages and pixels
type Pressed = (WindowId, Instant, Point<Pixels>, [f32; 2]);

thread_local! {
    /// A key goes to one stop at a time.
    static STOP: Cell<Option<Stop>> = const { Cell::new(None) };
    /// The bar that is drawn at the place takes it.
    static KEY: Cell<Option<Pressed>> = const { Cell::new(None) };
}

/// Whether a bar still takes them. Where nothing scrolls no bar does, and a
/// list that comes later must not.
fn fresh(since: Instant) -> bool {
    since.elapsed() < Duration::from_millis(250)
}

/// The keys have gone to another stop: what it lies in scrolls to it.
pub fn show_stop(window: &Window) {
    STOP.set(Some((window.window_handle().window_id(), Instant::now(), None)));
}

thread_local! {
    /// The stops of the last frame of a window in their order, and which of
    /// them has the keys
    static STOPS: RefCell<Vec<(WindowId, Bounds<Pixels>, bool)>> = const { RefCell::new(Vec::new()) };
}

/// A new frame begins, and has no stops yet.
pub fn begin_stops(window: &Window) {
    let id = window.window_handle().window_id();
    STOPS.with_borrow_mut(|stops| stops.retain(|(other, ..)| *other != id));
}

/// How many stops an arrow goes on from the one that has the keys. Nothing
/// when none of them has.
pub fn stop_step(key: &str, window: &Window) -> Option<i32> {
    let id = window.window_handle().window_id();
    let stops = STOPS.with_borrow(|stops| {
        stops.iter().filter(|(other, ..)| *other == id).map(|(_, place, now)| (*place, *now)).collect::<Vec<_>>()
    });
    stepped(&stops, key)
}

/// The same by where the stops are: the arrows to the sides stay in a line,
/// the others go to the beginning of another one. KeyNavigation::handle
fn stepped(stops: &[(Bounds<Pixels>, bool)], key: &str) -> Option<i32> {
    let (count, at) = (stops.len(), stops.iter().position(|(_, now)| *now)?);
    let same = |a: usize, b: usize| {
        let (a, b) = (stops[a].0, stops[b].0);
        (a.center().y - b.center().y).abs() * 2. < a.size.height.min(b.size.height)
    };
    let by = |to: usize| to as i32 - at as i32;
    Some(match key {
        "left" => by(at.checked_sub(1).filter(|to| same(at, *to)).unwrap_or(at)),
        "right" => by(Some(at + 1).filter(|to| *to < count && same(at, *to)).unwrap_or(at)),
        // Past the last line comes the first one, and the other way round.
        "down" => by((at..count).find(|to| !same(at, *to)).unwrap_or(count)),
        "up" => {
            let above = (0..at).rev().find(|to| !same(at, *to));
            let end = above.unwrap_or(count - 1);
            let begin = (0..end).rev().take_while(|to| same(end, *to)).last().unwrap_or(end);
            by(begin) - if above.is_none() { count as i32 } else { 0 }
        }
        _ => return None,
    })
}

/// Lies in a stop of the keys and tells where that is. GPUI does not say which
/// element has the focus, but the style of the focus reaches what is in it: a
/// colour behind the words that nobody can see.
pub fn stop_mark() -> Canvas<()> {
    canvas(
        |_, _, _| (),
        |bounds, _, window, _| {
            let marked = window.text_style().background_color == Some(gpui::transparent_black());
            let id = window.window_handle().window_id();
            STOPS.with_borrow_mut(|stops| stops.push((id, bounds, marked)));
            if marked && let Some((asked, since, None)) = STOP.get() && asked == id {
                STOP.set(Some((id, since, Some([bounds, window.content_mask().bounds]))));
            }
        },
    )
    .absolute()
    .inset_0()
}

/// How far a key scrolls: ScrollArea::keyPressEvent. Pages, and then pixels.
fn key_way(key: &str) -> Option<[f32; 2]> {
    Some(match key {
        "up" => [0., -20.],
        "down" => [0., 20.],
        "pageup" => [-1., 0.],
        "pagedown" => [1., 0.],
        _ => return None,
    })
}

/// A key for the list with this handle. Returns whether it scrolls.
pub fn scroll_this(key: &str, list: &ScrollHandle, window: &mut Window) -> bool {
    let Some([pages, by]) = key_way(key) else { return false };
    let list = Source::Div(list.clone());
    list.scroll_by(pages * list.view().size.height.as_f32() + by);
    window.refresh();
    true
}

/// The same for what lies at a place of the window. It is the first list drawn
/// there, so nothing may lie under it.
pub fn scroll_key(key: &str, at: Point<Pixels>, window: &mut Window) -> bool {
    let Some(by) = key_way(key) else { return false };
    KEY.set(Some((window.window_handle().window_id(), Instant::now(), at, by)));
    window.refresh();
    true
}

/// How far the key moves the list with this view
fn key_scrolled(view: Bounds<Pixels>, window: &Window) -> Option<f32> {
    let (id, since, at, [pages, by]) = KEY.get()?;
    if id != window.window_handle().window_id() || !fresh(since) || !view.contains(&at) {
        return None;
    }
    KEY.set(None);
    Some(pages * view.size.height.as_f32() + by)
}

/// Where to scroll from `top` so that a stop that goes `from` .. `to` is in
/// the view: ScrollArea::scrollToY with two edges
fn reached((from, to): (f32, f32), (above, below): (f32, f32), top: f32, most: f32) -> f32 {
    let over = from - above;
    let by = if over < 0. { over } else { (to - below).clamp(0., over) };
    (top + by).clamp(0., most.max(0.))
}

/// The same for the stop that the keys have come to, by the bar of what it
/// lies in: the stop is seen nowhere else.
fn stop_reached(view: Bounds<Pixels>, (top, most): (f32, f32), window: &Window) -> Option<f32> {
    let (id, since, Some([stop, seen])) = STOP.get()? else { return None };
    let within = view.dilate(px(1.));
    if id != window.window_handle().window_id()
        || !fresh(since)
        || !within.contains(&seen.origin)
        || !within.contains(&seen.bottom_right())
    {
        return None;
    }
    STOP.set(None);
    let edges = |bounds: Bounds<Pixels>| (bounds.top().as_f32(), bounds.bottom().as_f32());
    let to = reached(edges(stop), edges(view), top, most);
    (to != top).then_some(to)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stop_of_the_keys_comes_into_view() {
        let view = (100., 300.);
        assert_eq!(reached((150., 190.), view, 40., 500.), 40.);
        assert_eq!(reached((80., 120.), view, 40., 500.), 20.);
        assert_eq!(reached((280., 320.), view, 40., 500.), 60.);
        // What is higher than the view shows its beginning.
        assert_eq!(reached((150., 900.), view, 40., 500.), 90.);
        assert_eq!(reached((290., 330.), view, 40., 45.), 45.);
    }

    #[test]
    fn the_arrows_know_which_stops_stand_in_a_line() {
        let place = |x: f32, y: f32| Bounds::new(point(px(x), px(y)), size(px(40.), px(30.)));
        // One, three beside one another (the last a little lower), two
        let places = [place(0., 0.), place(0., 40.), place(50., 40.), place(100., 44.), place(0., 80.), place(50., 80.)];
        let step = |at: usize, key: &str| {
            let stops: Vec<_> = places.iter().enumerate().map(|(i, place)| (*place, i == at)).collect();
            stepped(&stops, key)
        };
        assert_eq!([step(0, "left"), step(0, "right")], [Some(0); 2]);
        assert_eq!([step(1, "right"), step(2, "right"), step(3, "right")], [Some(1), Some(1), Some(0)]);
        assert_eq!([step(1, "left"), step(3, "left")], [Some(0), Some(-1)]);
        assert_eq!([step(0, "down"), step(2, "down"), step(3, "down")], [Some(1), Some(2), Some(1)]);
        assert_eq!([step(5, "up"), step(3, "up"), step(1, "up")], [Some(-4), Some(-3), Some(-1)]);
        // Round and round: from the last line to the first stop, and back
        assert_eq!([step(4, "down"), step(0, "up")], [Some(2), Some(-2)]);
        assert_eq!([step(9, "down"), step(1, "home")], [None; 2]);
    }

    #[test]
    fn the_bar_shows_how_much_is_seen() {
        // Half of the list is seen: half of the track, and half of it to go.
        assert_eq!(bar_of(100., 300., 300., 20.), (50., 50.));
        // A long list has a bar of the least length; a short track halves it.
        assert_eq!(bar_of(100., 300., 30000., 20.), (20., 80.));
        assert_eq!(bar_of(30., 300., 30000., 40.), (15., 15.));
        // A list that all fits, or an empty one, divides nothing by nothing.
        assert_eq!(bar_of(100., 300., 0., 20.), (100., 1.));
        assert_eq!(bar_of(0., 0., 10., 20.).1, 1.);
        // Dragged: the middle of the way is the middle of the list, and the
        // ends hold.
        assert_eq!(pulled(35., 10., 50., 600.), 300.);
        assert_eq!(pulled(-20., 10., 50., 600.), 0.);
        assert_eq!(pulled(500., 10., 50., 600.), 600.);
    }

    #[test]
    fn the_bar_goes_a_second_after_its_last_reason() {
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        let wake = |ms| Some(Duration::from_millis(ms));
        let mut sight = Sight { awake: None, busy: false };
        // Nothing has moved yet: it is not seen, and nothing wakes the window.
        assert_eq!(sight.keep(false, false, true, start), (false, None));
        assert_eq!(sight.keep(true, false, true, start), (true, wake(1010)));
        assert_eq!(sight.keep(false, false, true, later(400)), (true, wake(610)));
        // The pointer rests on the bar: it stays, and no timer draws the window.
        assert_eq!(sight.keep(false, true, true, later(500)), (true, None));
        assert_eq!(sight.keep(false, true, true, later(5000)), (true, None));
        // The pointer leaves: the second begins then.
        assert_eq!(sight.keep(false, false, true, later(6000)), (true, wake(1010)));
        assert_eq!(sight.keep(false, false, true, later(6500)), (true, wake(510)));
        assert_eq!(sight.keep(false, false, true, later(7100)), (false, None));
        // The bar of a box never goes.
        assert_eq!(sight.keep(false, false, false, later(9000)), (true, None));
    }

    #[test]
    fn the_pointer_comes_to_the_list_every_time() {
        let mut inside = false;
        assert!(entered(&mut inside, true));
        assert!(!entered(&mut inside, true));
        // It leaves and comes back: that is a coming again.
        assert!(!entered(&mut inside, false));
        assert!(!inside && entered(&mut inside, true));
    }
}
