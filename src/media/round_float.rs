//! The round message that plays goes on in a circle over the window once it is
//! out of sight. The circle stands in a corner of a column, is dragged to
//! another one, and stops when it is thrown out (media_player_float.cpp).

use crate::{
    app::layout::is_single,
    kit::anim::{self, Run},
    kit::theme::c,
    media::{playback::paint_arc, player_bar},
    ui::{Rustgram, title_height},
};
use gpui::{
    AnyElement, BoxShadow, Bounds, Context, CursorStyle, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ObjectFit, Pixels, Point, Window, WindowId, canvas, div, img, point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    time::Instant,
};

/// mediaPlayerFloatSize and mediaPlayerFloatMargin
const SIZE: f32 = 128.;
const MARGIN: f32 = 12.;
const WHOLE: f32 = SIZE + 2. * MARGIN;
/// startDragDistance
const DRAG: f32 = 10.;

/// A chat and a message in it
type Id = (i64, i64);
type Place = Point<f32>;
/// left, top, right and bottom
type Area = [f32; 4];

#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Left,
    Top,
    Right,
    Bottom,
}

#[derive(Clone, Copy)]
enum Hold {
    None,
    /// The mouse went down there.
    Down(Place),
    /// It drags the circle by that point of it.
    Drag(Place),
}

struct Round {
    message: Id,
    /// It plays no more and only leaves (detached).
    over: bool,
    visible: bool,
    seen: Run,
    side: Side,
    hold: Hold,
    /// Where it was drawn last, and where it was let go and when
    at: Place,
    dropped: Option<(Place, Instant)>,
    /// It was thrown out of the window (hiddenByDrag).
    thrown: bool,
}

thread_local! {
    /// Every window has its own.
    static ROUND: RefCell<HashMap<WindowId, Round>> = RefCell::default();
    /// The round message that this frame of the window has drawn in its chat
    static SIGHT: Cell<Option<(WindowId, Id)>> = const { Cell::new(None) };
    /// The column, from 1, and its corner: the first bit is the right one and
    /// the second the bottom one (floatPlayerColumn and floatPlayerCorner)
    static CORNER: Cell<(u8, u8)> = const { Cell::new(USUAL) };
}

const USUAL: (u8, u8) = (2, 1);

/// The line of `layout.txt` about it
pub(super) fn lines() -> String {
    let (column, corner) = CORNER.get();
    if (column, corner) == USUAL { String::new() } else { format!("round_corner = {column} {corner}\n") }
}

/// Takes that line. Returns whether it was it.
pub(super) fn read(name: &str, value: &str) -> bool {
    if name == "round_corner" {
        let numbers = value.split_once(' ').and_then(|(column, corner)| Some((column.parse().ok()?, corner.parse().ok()?)));
        if let Some(place) = numbers.filter(|(column, corner)| (1..=3).contains(column) && *corner < 4) {
            CORNER.set(place);
        }
    }
    name == "round_corner"
}

/// The round message that plays is drawn in its chat, in `bounds`.
pub(super) fn in_sight(message: Id, bounds: Bounds<Pixels>, window: &Window) {
    let seen = bounds.intersect(&window.content_mask().bounds);
    if seen.size.width > px(0.) && seen.size.height > px(0.) {
        SIGHT.set(Some((window.window_handle().window_id(), message)));
    }
}

/// Where the circle begins in a corner of a column
fn in_corner([left, top, right, bottom]: Area, corner: u8) -> Place {
    point(if corner & 1 == 1 { right - WHOLE } else { left }, if corner & 2 == 2 { bottom - WHOLE } else { top })
}

fn middle(at: Place) -> Place {
    point(at.x + WHOLE / 2., at.y + WHOLE / 2.)
}

/// The corner that is the nearest to a circle (updateColumnCorner)
fn nearest(columns: &[(u8, Area)], at: Place) -> (u8, u8) {
    let corners = columns.iter().flat_map(|(column, area)| (0..4).map(move |corner| (*column, *area, corner)));
    let far = |(_, area, corner): &(u8, Area, u8)| {
        let place = in_corner(*area, *corner);
        (place.x - at.x).abs() + (place.y - at.y).abs()
    };
    corners.min_by(|a, b| far(a).total_cmp(&far(b))).map_or(USUAL, |(column, _, corner)| (column, corner))
}

/// How much of the circle is inside of the window (outRatio)
fn inside(at: Place, window: Place) -> f32 {
    let out = [-at.x, -at.y, at.x + WHOLE - window.x, at.y + WHOLE - window.y];
    out.into_iter().fold(1., |least: f32, out| least.min(1. - out / WHOLE)).clamp(0., 1.)
}

/// The side of the window that is the nearest (getSide)
fn side(at: Place, window: Place) -> Side {
    let middle = middle(at);
    let [left, right] = [middle.x.abs(), (window.x - middle.x).abs()];
    let [top, bottom] = [middle.y.abs(), (window.y - middle.y).abs()];
    if left < right && left < top && left < bottom {
        Side::Left
    } else if right < top && right < bottom {
        Side::Right
    } else if top < bottom {
        Side::Top
    } else {
        Side::Bottom
    }
}

/// The place behind that side (getHiddenPosition)
fn behind(at: Place, side: Side, window: Place) -> Place {
    match side {
        Side::Left => point(-WHOLE, at.y),
        Side::Top => point(at.x, -WHOLE),
        Side::Right => point(window.x, at.y),
        Side::Bottom => point(at.x, window.y),
    }
}

fn between(from: Place, to: Place, t: f32) -> Place {
    point(from.x + (to.x - from.x) * t, from.y + (to.y - from.y) * t)
}

fn numbers(at: Point<Pixels>) -> Place {
    point(at.x.as_f32(), at.y.as_f32())
}

impl Round {
    fn new(message: Id) -> Self {
        Self {
            message,
            over: false,
            visible: false,
            seen: Run::at(0.),
            side: Side::Right,
            hold: Hold::None,
            at: point(0., 0.),
            dropped: None,
            thrown: false,
        }
    }

    /// Where it is now and how much of it is seen, and whether it still moves;
    /// nothing once it has gone (toggle and updatePosition). `corner` is its
    /// place at rest.
    fn step(&mut self, visible: bool, corner: Place, window: Place, now: Instant) -> Option<(f32, bool)> {
        if self.visible != visible {
            self.hold = Hold::None;
            self.visible = visible;
            if !self.seen.moves() && !self.thrown {
                self.side = side(corner, window);
            }
        }
        let (t, moves) = self.seen.step(f32::from(u8::from(visible)), anim::SLIDE_DURATION, now);
        let t = if visible { anim::ease_out_circ(t) } else { t };
        if !visible && !moves {
            return None;
        }
        if let Hold::Drag(_) = self.hold {
            return Some((inside(self.at, window), moves));
        }
        let dropped = self.dropped.map_or(1., |(_, start)| anim::progress(start, anim::SLIDE_DURATION));
        let (mut to, seen) = match self.thrown {
            true => (behind(self.dropped.map_or(self.at, |(from, _)| from), self.side, window), None),
            false => (between(behind(corner, self.side, window), corner, t), Some(t * t)),
        };
        if let Some((from, _)) = self.dropped.filter(|_| dropped < 1.) {
            to = between(from, to, anim::sine_in_out(dropped));
        }
        self.at = to;
        Some((seen.unwrap_or_else(|| inside(to, window)), moves || dropped < 1.))
    }
}

impl Rustgram {
    /// The columns where the circle can stand: their numbers and places
    /// (floatPlayerEnumerateSections).
    fn round_columns(&self, window: &Window) -> Vec<(u8, Area)> {
        let area = |bounds: Bounds<Pixels>| {
            let (from, to) = (numbers(bounds.origin), numbers(bounds.bottom_right()));
            [from.x, from.y, to.x, to.y]
        };
        let whole = numbers(window.viewport_size().into());
        let (single, chat) = (is_single(window), self.selected.is_some());
        let mut columns = Vec::new();
        if !single || !chat {
            columns.push((1, area(self.chat_list.scroll.bounds())));
        }
        if chat {
            let history = area(self.list.viewport_bounds());
            columns.push((2, history));
            // The profile beside the chat has the rest of the window.
            if !single && whole.x - history[2] >= WHOLE {
                columns.push((3, [history[2], history[1], whole.x, whole.y]));
            }
        } else if !single {
            let main = self.columns(window).1;
            columns.push((2, [whole.x - main, title_height() + player_bar::HEIGHT, whole.x, whole.y]));
        }
        columns
    }

    /// The circle itself. It is a child of the window after everything that
    /// has messages, because it has to know which of them have been drawn.
    pub fn round_float(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let view = cx.entity().downgrade();
        canvas(
            {
                let view = view.clone();
                move |_, window, cx| view.update(cx, |this, cx| this.place_round(window, cx)).ok().flatten()
            },
            move |_, drawn, window, cx| {
                let Some((mut circle, hitbox)) = drawn else { return };
                let own = window.window_handle().window_id();
                circle.paint(window, cx);
                window.set_cursor_style(CursorStyle::PointingHand, &hitbox);
                window.on_mouse_event({
                    let view = view.clone();
                    move |event: &MouseDownEvent, phase, window, cx| {
                        if !phase.bubble() || event.button != MouseButton::Left || !hitbox.is_hovered(window) {
                            return;
                        }
                        cx.stop_propagation();
                        let twice = event.click_count == 2;
                        let hold = if twice { Hold::None } else { Hold::Down(numbers(event.position)) };
                        let message = ROUND.with_borrow_mut(|round| {
                            round.get_mut(&own).map(|round| {
                                round.hold = hold;
                                round.message
                            })
                        });
                        if let Some((chat, message)) = message.filter(|_| twice) {
                            let _ = view.update(cx, |this, cx| {
                                // The first click has stopped it or let it go on.
                                this.toggle_round();
                                this.show_message(chat, message, window, cx);
                            });
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, _| {
                    let at = numbers(event.position);
                    let moved = phase.capture()
                        && ROUND.with_borrow_mut(|round| {
                            let Some(round) = round.get_mut(&own) else { return false };
                            match round.hold {
                                Hold::Down(from) if (at.x - from.x).abs() + (at.y - from.y).abs() > DRAG => {
                                    round.hold = Hold::Drag(point(at.x - round.at.x, at.y - round.at.y));
                                }
                                Hold::Drag(by) => round.at = point(at.x - by.x, at.y - by.y),
                                _ => return false,
                            }
                            true
                        });
                    if moved {
                        window.refresh();
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let _ = view.update(cx, |this, cx| this.drop_round(window, cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn toggle_round(&self) {
        if let Some(player) = self.playing.borrow().as_ref() {
            player.toggle();
        }
    }

    /// The mouse lets the circle go (mouseReleaseEvent and finishDrag).
    fn drop_round(&mut self, window: &Window, cx: &mut Context<Self>) {
        let own = window.window_handle().window_id();
        let held = ROUND.with_borrow_mut(|round| {
            round.get_mut(&own).map(|round| (std::mem::replace(&mut round.hold, Hold::None), round.at))
        });
        let at = match held {
            Some((Hold::Down(_), _)) => return self.toggle_round(),
            Some((Hold::Drag(_), at)) => at,
            _ => return,
        };
        let whole = numbers(window.viewport_size().into());
        let closed = inside(at, whole) < 0.5;
        CORNER.set(nearest(&self.round_columns(window), at));
        self.media_settings_save(cx);
        ROUND.with_borrow_mut(|round| {
            let Some(round) = round.get_mut(&own) else { return };
            round.dropped = Some((at, Instant::now()));
            if closed {
                (round.thrown, round.side) = (true, side(at, whole));
            }
        });
        if closed {
            self.stop_playing(cx);
        }
        cx.notify();
    }

    /// Says where the circle is in this frame and draws it there.
    fn place_round(&mut self, window: &mut Window, cx: &mut gpui::App) -> Option<(AnyElement, gpui::Hitbox)> {
        let own = window.window_handle().window_id();
        let sight = SIGHT.take().filter(|(window, _)| *window == own).map(|(_, message)| message);
        let mut playing = self.playing.borrow_mut();
        let player = playing.as_mut().filter(|player| !player.track.song && !player.track.film);
        let id = player.as_ref().map(|player| (player.track.chat, player.track.message));
        let frame = player.and_then(|player| {
            // One that has not been drawn in its chat has no size yet.
            let side = SIZE * window.scale_factor();
            player.first_size((side, side));
            Some((player.shown.clone()?, player.progress()))
        });
        let columns = self.round_columns(window);
        let (column, corner) = CORNER.get();
        let area = columns.iter().find(|(known, _)| *known == column).or(columns.last()).map(|(_, area)| *area)?;
        let (corner, whole) = (in_corner(area, corner), numbers(window.viewport_size().into()));
        let now = Instant::now();
        let (at, seen, moves) = ROUND.with_borrow_mut(|all| {
            match (all.get_mut(&own), id.filter(|_| frame.is_some())) {
                (Some(round), Some(id)) if round.message == id => {}
                // The next one comes in the place of the last.
                (Some(round), Some(id)) if !round.thrown => (round.message, round.over) = (id, false),
                (_, Some(id)) => drop(all.insert(own, Round::new(id))),
                (Some(round), None) => round.over = true,
                (None, None) => return None,
            }
            let round = all.get_mut(&own)?;
            let visible = !round.over && sight != Some(round.message);
            match round.step(visible, corner, whole, now) {
                Some((seen, moves)) => Some((round.at, seen, moves)),
                None => {
                    if round.over {
                        all.remove(&own);
                    }
                    None
                }
            }
        })?;
        if moves {
            window.request_animation_frame();
        }
        // One that is over is an empty circle with the whole line.
        let (frame, part) = frame.map_or((None, 1.), |(frame, part)| (Some(frame), part));
        let line = c("historyVideoMessageProgressFg").opacity(0.72); // historyVideoMessageProgressOpacity
        let shadow = BoxShadow {
            color: c("shadowFg"),
            offset: point(px(0.), px(0.)),
            blur_radius: px(3.),
            spread_radius: px(2.),
            inset: false,
        };
        let radius = px(SIZE / 2.);
        let mut circle = div()
            .size(px(WHOLE))
            .p(px(MARGIN))
            .opacity(seen)
            .child(
                div()
                    .relative()
                    .size(px(SIZE))
                    .rounded(radius)
                    .shadow(vec![shadow])
                    .children(frame.map(|frame| img(frame).size_full().object_fit(ObjectFit::Cover).rounded(radius)))
                    .child(
                        // radialLine
                        canvas(|_, _, _| {}, move |bounds, _, window, _| paint_arc(window, bounds, 0., part, 3., 0., line))
                            .absolute()
                            .inset_0(),
                    ),
            )
            .into_any_element();
        let origin = point(px(at.x), px(at.y));
        let room = size(px(WHOLE), px(WHOLE));
        circle.prepaint_as_root(origin, room.into(), window, cx);
        // The wheel goes to what lies under it.
        let hitbox = window.insert_hitbox(Bounds::new(origin, room), HitboxBehavior::BlockMouseExceptScroll);
        Some((circle, hitbox))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_circle_goes_to_the_nearest_corner_or_out() {
        let window = point(1000., 700.);
        let columns = [(1, [0., 60., 300., 700.]), (2, [300., 60., 1000., 640.])];
        assert_eq!(nearest(&columns, point(820., 80.)), (2, 1));
        assert_eq!(nearest(&columns, point(10., 600.)), (1, 2));
        assert_eq!(nearest(&columns, point(340., 500.)), (2, 2));
        assert_eq!(in_corner(columns[1].1, 3), point(1000. - WHOLE, 640. - WHOLE));
        assert_eq!(inside(point(500., 300.), window), 1.);
        assert!(inside(point(-WHOLE * 0.6, 300.), window) < 0.5);
        assert_eq!(side(point(-60., 300.), window), Side::Left);
        assert_eq!(side(point(400., 600.), window), Side::Bottom);

        // It comes from the side and rests in the corner; back in sight it goes.
        let mut round = Round::new((1, 1));
        let (start, corner) = (Instant::now(), in_corner(columns[1].1, 1));
        let later = |ms| start + Duration::from_millis(ms);
        round.step(true, corner, window, start);
        assert_eq!((round.side, round.at), (Side::Right, point(1000., 60.)));
        assert_eq!(round.step(true, corner, window, later(60_000)), Some((1., false)));
        assert_eq!(round.at, corner);
        assert!(round.step(false, corner, window, later(60_001)).is_some());
        assert_eq!(round.step(false, corner, window, later(120_000)), None);

        assert!(read("round_corner", "1 2") && !read("volume", "1"));
        assert_eq!(lines(), "round_corner = 1 2\n");
        read("round_corner", "4 9");
        assert_eq!(CORNER.get(), (1, 2));
    }
}
