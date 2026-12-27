//! Swipes with two fingers over the list of chats: over a row for its quick
//! action, and back out of the archive, the topics or the search.
//! swipe_handler.cpp and setupSwipeBack of dialogs_widget.cpp.
//!
//! GPUI tells a touchpad from a wheel by the phases of its events: only the
//! touchpad says when the fingers come down and when they go. While the
//! contents run on after the fingers have gone, it still says `Moved`, so a
//! fling counts as a longer swipe.

use crate::{
    chats::quick::{Label, Quick},
    kit::{anim, theme::c},
    telegram::model::{ALL, ARCHIVE},
    ui::Rustgram,
};
use gpui::{
    Canvas, Context, Focusable, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollEvent, TouchPhase, Window, canvas, prelude::*, px,
};
use std::{
    f32::consts::TAU,
    time::{Duration, Instant},
};

/// kSwipeSlow: the row goes slower than the fingers
const SLOW: f32 = 0.2;
/// kThresholdWidth: a swipe of this width is far enough
const WIDTH: f32 = 50.;
/// kSwipedBackSpeedRatio: a way back needs less
const BACK: f32 = 0.35;
/// swipeBackSize: the arrow that comes from the side
const ARROW: f32 = 150.;

/// Where a swipe leads
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    Quick { chat: i64, label: Label },
    LeaveSearch,
    LeaveArchive,
    LeaveForum,
    Menu,
    /// To another folder, on the right of this one or on its left
    Folder { to: i32, next: bool },
}

impl Goal {
    fn is_back(self) -> bool {
        !matches!(self, Self::Quick { .. })
    }

    /// So wide is a swipe that is far enough.
    fn threshold(self) -> f32 {
        if self.is_back() { WIDTH * BACK } else { WIDTH }
    }

    /// reachRatioDuration, or else kBounceDuration
    fn reach_ms(self) -> u64 {
        if self.is_back() { 500 } else { anim::SLIDE_WRAP_DURATION }
    }
}

/// What is seen of a swipe
#[derive(Clone, Copy)]
struct Shown {
    goal: Goal,
    ratio: f32,
    /// Whether it is far enough, and since when
    reach: (bool, Option<Instant>),
    /// It is over and goes back from where it was.
    end: Option<(f32, Instant)>,
}

impl Shown {
    fn ratio(&self) -> f32 {
        let Some((from, start)) = self.end else { return self.ratio };
        let ms = (from.min(1.) * anim::SLIDE_WRAP_DURATION as f32) as u64;
        from * (1. - anim::progress(start, ms.max(1)))
    }

    /// reachRatio: how much of its answer to a swipe that is far enough
    /// has been played
    fn reach(&self) -> f32 {
        let (reached, Some(since)) = self.reach else { return 0. };
        let passed = anim::progress(since, self.goal.reach_ms());
        if reached { passed } else { 1. - passed }
    }

    fn moves(&self) -> bool {
        self.end.is_some() || self.reach.1.is_some_and(|since| anim::progress(since, self.goal.reach_ms()) < 1.)
    }
}

/// One swipe, from the fingers coming down to their going
#[derive(Default)]
pub struct Swipe {
    /// The fingers are down.
    down: bool,
    /// Whether they were put down while the list stood at its top
    at_top: bool,
    /// They go aside and not up or down, once that is known.
    aside: Option<bool>,
    /// Where it leads, and 1 to the right or -1 to the left
    goal: Option<(Goal, f32)>,
    sum: (f32, f32),
    /// RatioRange: the way back counts from the point that was furthest away.
    least: f32,
    /// Where the pointer is
    at: Point<Pixels>,
    shown: Option<Shown>,
    /// When a wheel that stands for a touchpad has moved last
    played: Option<Instant>,
}

/// DampedOverswipe: what goes beyond the end goes ever slower.
fn damped(over: f32) -> f32 {
    16. * (1. + over / 10.).ln()
}

/// How far a swipe of this ratio moves what it is over
fn travel(ratio: f32, threshold: f32) -> f32 {
    ratio.min(1.) * threshold + damped((ratio - 1.).max(0.) * threshold)
}

impl Swipe {
    /// The fingers move. `find` tells where a swipe to the right, or else to
    /// the left, leads. Returns whether the list must not scroll.
    fn feed(&mut self, (dx, dy): (f32, f32), find: impl FnOnce(bool) -> Option<Goal>) -> bool {
        if !self.down || self.aside == Some(false) {
            return false;
        }
        let Some((goal, way)) = self.goal else {
            if dx != 0. {
                match find(dx > 0.) {
                    Some(goal) => self.goal = Some((goal, dx.signum())),
                    None => self.aside = Some(false),
                }
            }
            return false;
        };
        self.sum.0 += dx * SLOW;
        self.sum.1 += dy * SLOW;
        if self.aside.is_none() {
            let more = self.sum.0.abs() - self.sum.1.abs();
            self.aside = match more {
                more if more > 1. => Some(true),
                more if more < -1. => Some(false),
                _ => None,
            };
            return self.aside == Some(true);
        }
        let mut ratio = self.sum.0 * way / goal.threshold();
        if goal.is_back() {
            self.least = self.least.clamp(ratio - 1., ratio);
            ratio -= self.least;
        }
        let ratio = ratio.max(0.);
        let fresh = Shown { goal, ratio, reach: (false, None), end: None };
        let shown = self.shown.get_or_insert(fresh);
        if shown.end.is_some() {
            *shown = fresh;
        }
        shown.ratio = ratio;
        match shown.reach.0 {
            false if ratio >= 1. => shown.reach = (true, Some(Instant::now())),
            // kResetReachedOn; provideReachOutRatio is only there for a row.
            true if ratio < 0.95 => {
                shown.reach = (false, (!goal.is_back()).then(Instant::now));
            }
            _ => {}
        }
        true
    }

    /// The fingers go, or something else has come between. Returns where the
    /// swipe leads if it was far enough.
    fn finish(&mut self) -> Option<Goal> {
        let aside = self.aside == Some(true);
        let done = Self { at: self.at, played: self.played, shown: self.shown, ..Self::default() };
        *self = done;
        // What goes back already is over.
        let shown = self.shown.as_mut().filter(|shown| aside && shown.end.is_none())?;
        // kMaxRatio
        let ratio = shown.ratio.clamp(0., 1.5);
        shown.end = Some((ratio, Instant::now()));
        (ratio >= 1.).then_some(shown.goal)
    }

    fn touches(&self) -> bool {
        self.down && self.aside == Some(true)
    }
}

impl Rustgram {
    /// What a swipe leads to from here: `init` of setupSwipeBack.
    fn swipe_goal(&self, right: bool, at: Point<Pixels>, cx: &Context<Self>) -> Option<Goal> {
        if self.chat_list.moving.dragging() {
            return None;
        }
        // Telegram Desktop goes from tab to tab there.
        let searching = !self.search.read(cx).text().trim().is_empty();
        if searching || !self.recent_chats().is_empty() {
            return right.then_some(Goal::LeaveSearch);
        }
        if self.forums.open.is_some() {
            return right.then_some(Goal::LeaveForum);
        }
        if !right
            && let Some(chat) = self.row_under(at)
            && let Some(label) = self.quick_label(chat)
        {
            return Some(Goal::Quick { chat, label });
        }
        if self.folder == ARCHIVE {
            return right.then_some(Goal::LeaveArchive);
        }
        let place = self.folders.iter().position(|folder| folder.id == self.folder);
        // isMainList
        if right && place.unwrap_or(0) == 0 {
            return Some(Goal::Menu);
        }
        if self.layout.quick_action != Quick::Off {
            return None;
        }
        // CheckAndJumpToNearChatsFilter
        let near = if right { place?.checked_sub(1)? } else { place? + 1 };
        Some(Goal::Folder { to: self.folders.get(near)?.id, next: !right })
    }

    /// Does what a swipe has led to.
    fn swipe_reached(&mut self, goal: Goal, window: &mut Window, cx: &mut Context<Self>) {
        match goal {
            Goal::Quick { chat, .. } => {
                // The row is back in its place first: slideWrapDuration.
                let (client, wait) = (self.client(), anim::span(anim::SLIDE_WRAP_DURATION));
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        // Another account has other chats.
                        if this.client() == client {
                            this.quick_perform(chat, window, cx);
                        }
                    });
                })
                .detach();
            }
            Goal::LeaveSearch => self.leave_search(window, cx),
            Goal::LeaveArchive if self.folder == ARCHIVE => self.folder = ALL,
            Goal::LeaveForum => self.forums.open = None,
            Goal::Menu => self.drawer = true,
            Goal::Folder { to, .. } if self.folders.iter().any(|folder| folder.id == to) => {
                (self.folder, self.chat_list.by_swipe) = (to, true);
            }
            Goal::LeaveArchive | Goal::Folder { .. } => {}
        }
        cx.notify();
    }

    /// The search is left with all that was typed and found.
    pub fn leave_search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.clear_search(cx);
        self.recent = self.recent.closed();
        if self.search.focus_handle(cx).is_focused(window) {
            window.focus(&self.root_focus, cx);
        }
        cx.notify();
    }

    fn swipe_finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stories_let_go(cx);
        let touches = self.chat_list.swipe.touches();
        if let Some(goal) = self.chat_list.swipe.finish() {
            self.swipe_reached(goal, window, cx);
        }
        if touches {
            cx.notify();
        }
    }

    /// Something else happens over the list: interrupt.
    fn swipe_interrupt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat_list.swipe.down {
            self.swipe_finish(window, cx);
        }
    }

    /// The list, or what stands in its place, is about to be scrolled.
    /// Returns whether it must not be.
    fn swipe_scrolls(&mut self, event: &ScrollEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let delta = event.delta.pixel_delta(px(crate::ui::LINE));
        let delta = (delta.x.as_f32(), delta.y.as_f32());
        let mut phase = event.touch_phase;
        if self.chat_list.touchpad {
            phase = self.swipe_played(window, cx);
        }
        match phase {
            TouchPhase::Started => {
                self.swipe_finish(window, cx);
                let at_top = self.chat_list.scroll.offset().y >= px(-0.5);
                let swipe = &mut self.chat_list.swipe;
                (swipe.down, swipe.at_top, swipe.at) = (true, at_top, event.position);
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                self.swipe_finish(window, cx);
                return false;
            }
            TouchPhase::Moved => {}
        }
        // A wheel never says that it has started.
        if !self.chat_list.swipe.down {
            return false;
        }
        let at = event.position;
        // `find` needs the whole state, so the swipe is taken out for a moment.
        let mut swipe = std::mem::take(&mut self.chat_list.swipe);
        let stops = swipe.feed(delta, |right| self.swipe_goal(right, at, cx));
        let (aside, at_top) = (swipe.aside == Some(true), swipe.at_top);
        self.chat_list.swipe = swipe;
        if stops {
            cx.notify();
        }
        stops || (!aside && at_top && self.stories_pull(delta.1, cx))
    }

    /// With `--touchpad` the wheel of the example stands for two fingers: they
    /// come down with its first step and go when it rests.
    fn swipe_played(&mut self, window: &mut Window, cx: &mut Context<Self>) -> TouchPhase {
        const REST: Duration = Duration::from_millis(400);
        let now = Instant::now();
        let before = self.chat_list.swipe.played.replace(now);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.chat_list.swipe.played == Some(now) {
                    this.swipe_finish(window, cx);
                }
            });
        })
        .detach();
        match before.is_some_and(|before| now.duration_since(before) < REST) {
            true => TouchPhase::Moved,
            false => TouchPhase::Started,
        }
    }

    /// Whether what is seen of a swipe still moves by itself. Called with
    /// every frame.
    pub fn swipe_step(&mut self) -> bool {
        let swipe = &mut self.chat_list.swipe;
        if swipe.shown.is_some_and(|shown| shown.end.is_some() && shown.ratio() <= 0.) {
            swipe.shown = None;
        }
        swipe.shown.is_some_and(|shown| shown.moves())
    }

    /// How far the row of a chat is pushed aside, by what action, and how
    /// much of the answer of that has been played
    pub fn swiped_row(&self, chat: i64) -> Option<(f32, Label, f32)> {
        let shown = self.chat_list.swipe.shown?;
        match shown.goal {
            Goal::Quick { chat: of, label } if of == chat => {
                // paintRow moves it twice as far as the swipe has come.
                let by = travel(shown.ratio(), shown.goal.threshold()) * 2.;
                (by > 0.).then_some((by, label, shown.reach()))
            }
            _ => None,
        }
    }

    /// Listens to the mouse over the list, before the rows do. It lies over
    /// the list and takes nothing of what it does not need.
    pub fn list_gestures(&self, cx: &Context<Self>) -> Canvas<gpui::Hitbox> {
        let view = cx.weak_entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event({
                    let view = view.clone();
                    move |event: &ScrollEvent, phase, window, cx| {
                        if !phase.capture() || !hitbox.should_handle_scroll(window) {
                            return;
                        }
                        let stops = view.update(cx, |this, cx| this.swipe_scrolls(event, window, cx));
                        if stops.unwrap_or(false) {
                            cx.stop_propagation();
                        }
                    }
                });
                window.on_mouse_event({
                    let view = view.clone();
                    move |event: &MouseMoveEvent, phase, window, cx| {
                        if !phase.capture() {
                            return;
                        }
                        let _ = view.update(cx, |this, cx| {
                            // startDragDistance
                            let far = (event.position.y - this.chat_list.swipe.at.y).abs() > px(10.);
                            if this.chat_list.swipe.touches() && far {
                                this.swipe_interrupt(window, cx);
                            }
                            let held = event.pressed_button == Some(MouseButton::Left);
                            this.pins_move(event.position.y, held, cx);
                        });
                    }
                });
                window.on_mouse_event({
                    let view = view.clone();
                    move |_: &MouseDownEvent, phase, window, cx| {
                        if phase.capture() {
                            let _ = view.update(cx, |this, cx| {
                                this.swipe_interrupt(window, cx);
                                this.pins_forget();
                                this.chat_list.pressed = None;
                            });
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = view.update(cx, |this, cx| match event.button {
                            MouseButton::Left => this.pins_release(cx),
                            MouseButton::Middle => this.quick_fade(cx),
                            _ => {}
                        });
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// SetupSwipeBack: the arrow in a circle that comes from the side while
    /// the fingers go back. `width` is that of the list.
    pub fn swipe_arrow(&self, width: f32) -> Option<Canvas<()>> {
        let shown = self.chat_list.swipe.shown.filter(|shown| shown.goal.is_back())?;
        let (ratio, reach) = (shown.ratio().min(1.), shown.reach());
        // It comes from the right for the next folder, and shows to the
        // right for the main menu.
        let mirrored = matches!(shown.goal, Goal::Folder { next: true, .. });
        let turned = shown.goal == Goal::Menu;
        let left = arrow_left(ratio, width, mirrored);
        let arrow = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (bg, fg) = (c("historyForwardChooseBg"), c("historyForwardChooseFg"));
                let size_ratio = ARROW / 100.;
                // kBouncePart: it grows by a quarter and comes back.
                let bounce = if reach > 0.25 { 0.5 - reach } else { reach }.clamp(0., 1.);
                let (scale, side) = (1. + bounce, if mirrored { -1. } else { 1. });
                let middle = (bounds.center().x.as_f32(), bounds.center().y.as_f32());
                let radius = ARROW / 4.;
                // Twice, because its colour lets half of the light through.
                for _ in 0..2 {
                    anim::paint_disc(middle, radius * scale, bg.opacity(ratio), window);
                }
                let at = |x: f32, y: f32| (middle.0 + x * scale * side, middle.1 + y * scale);
                let direction = if turned { -1. } else { 1. };
                let (long, half) = (radius / 2., radius / 4.);
                // It lies in the half of the circle that is seen.
                let tip = ARROW / 8. - direction * half;
                let line = 3. * size_ratio * scale;
                let parts = [
                    [at(tip + direction * long, 0.), at(tip, 0.)],
                    [at(tip + direction * half, -half), at(tip, 0.)],
                    [at(tip, 0.), at(tip + direction * half, half)],
                ];
                for part in &parts {
                    anim::paint_line(part, line, fg.opacity(ratio), window);
                }
                if reach > 0. {
                    // kStrokeWidth and kWaveWidth
                    let stroke = 2. * size_ratio;
                    let wide = (radius - stroke + reach * reach * 10. * size_ratio) * scale;
                    let ring: Vec<_> = (0..=64)
                        .map(|step| {
                            let angle = TAU * step as f32 / 64.;
                            (middle.0 + wide * angle.cos(), middle.1 + wide * angle.sin())
                        })
                        .collect();
                    let color = bg.opacity((ratio - reach).max(0.));
                    anim::paint_line(&ring, (stroke - bounce / 0.25) * scale, color, window);
                }
            },
        );
        let arrow = arrow.absolute().left(px(left)).top(gpui::relative(0.5)).mt(px(-ARROW / 2.));
        Some(arrow.size(px(ARROW)))
    }
}

/// Where the arrow stands: kMaxOuterOffset outside of the list at first, and
/// kMaxInnerOffset inside of it in the end
fn arrow_left(ratio: f32, width: f32, mirrored: bool) -> f32 {
    let (from, to) = match mirrored {
        false => (-ARROW * 0.8, ARROW * 0.5 - ARROW),
        true => (width + ARROW * 0.8, width - ARROW * 0.5),
    };
    from + (to - from) * ratio
}

#[cfg(test)]
mod tests {
    use super::*;

    const ROW: Goal = Goal::Quick { chat: 3, label: Label::Mute };

    fn begun() -> Swipe {
        Swipe { down: true, ..Swipe::default() }
    }

    /// Feeds steps of the fingers to a swipe that leads to `goal`.
    fn play(swipe: &mut Swipe, goal: Goal, step: (f32, f32), times: usize) -> bool {
        (0..times).map(|_| swipe.feed(step, |_| Some(goal))).last().unwrap_or(false)
    }

    #[test]
    fn a_long_swipe_reaches_its_goal() {
        let mut swipe = begun();
        // The first step only finds the goal; 250 of the fingers are 50 of the row.
        assert!(!play(&mut swipe, ROW, (-10., 0.), 1));
        assert!(play(&mut swipe, ROW, (-10., 0.), 26));
        let shown = swipe.shown.unwrap();
        assert!((shown.ratio - 1.04).abs() < 1e-3 && shown.reach.0);
        assert_eq!(swipe.finish(), Some(ROW));
        // It is reached once, and nothing listens until the fingers come again.
        assert_eq!(swipe.finish(), None);
        assert!(!swipe.feed((-10., 0.), |_| Some(ROW)));
    }

    #[test]
    fn a_short_swipe_goes_back() {
        let mut swipe = begun();
        play(&mut swipe, ROW, (-10., 0.), 20);
        assert_eq!(swipe.finish(), None);
        assert!(swipe.shown.is_some_and(|shown| shown.end.is_some()));
        // Far enough, and then back below 0.95 of the way
        let mut swipe = begun();
        play(&mut swipe, ROW, (-10., 0.), 30);
        play(&mut swipe, ROW, (10., 0.), 8);
        assert!(!swipe.shown.unwrap().reach.0);
        assert_eq!(swipe.finish(), None);
    }

    #[test]
    fn scrolling_is_no_swipe() {
        let mut swipe = begun();
        assert!(!play(&mut swipe, ROW, (1., -20.), 10));
        assert_eq!((swipe.aside, swipe.shown.is_none()), (Some(false), true));
        // Going aside later changes nothing, and neither does a place without a goal.
        assert!(!play(&mut swipe, ROW, (-50., 0.), 10));
        let mut swipe = begun();
        assert!(!swipe.feed((-50., 0.), |_| None) && !swipe.feed((-50., 0.), |_| Some(ROW)));
        assert_eq!(swipe.finish(), None);
        // A wheel never puts fingers down.
        assert!(!play(&mut Swipe::default(), ROW, (-50., 0.), 10));
    }

    #[test]
    fn the_way_back_counts_from_the_furthest_point() {
        let mut swipe = begun();
        // 0.35 of the width: 87.5 of the fingers
        play(&mut swipe, Goal::LeaveArchive, (10., 0.), 60);
        assert!((swipe.shown.unwrap().ratio - 1.).abs() < 1e-3);
        // A third of that back, and it is no longer far enough.
        play(&mut swipe, Goal::LeaveArchive, (-10., 0.), 3);
        assert!((swipe.shown.unwrap().ratio - 0.657).abs() < 1e-2);
        assert_eq!(swipe.finish(), None);
    }

    #[test]
    fn a_row_goes_slower_beyond_the_end() {
        assert_eq!((travel(0.5, 50.), travel(1., 50.)), (25., 50.));
        assert!((travel(1.5, 50.) - (50. + 16. * 3.5f32.ln())).abs() < 1e-3);
    }

    #[test]
    fn the_arrow_comes_from_outside() {
        assert_eq!((arrow_left(0., 300., false), arrow_left(1., 300., false)), (-120., -75.));
        assert_eq!((arrow_left(0., 300., true), arrow_left(1., 300., true)), (420., 225.));
    }
}
