//! Swipes with two fingers over the list of chats: over a row for its quick
//! action, and back out of the archive or the topics. And over any other
//! place that leads somewhere: `swipe_area`.
//! swipe_handler.cpp and setupSwipeBack of dialogs_widget.cpp.
//!
//! GPUI tells a touchpad from a wheel by the phases of its events: only the
//! touchpad says when the fingers come down. That they have gone it says only
//! after the contents have run on, which look like more `Moved`. Contents
//! that run on never become faster and fade slowly, while fingers brake in a
//! moment. So a swipe counts as far enough only where it has become faster
//! beyond that point, or has stopped short there and rests. What is left in
//! doubt does nothing.

use crate::{
    chats::quick::{Label, Quick},
    kit::{anim, backdrop, icons::icon, theme::c},
    messages::quotes::Quoted,
    telegram::model::{ALL, ARCHIVE, Way},
    ui::{Row, Rustgram},
};
use gpui::{
    App, Bounds, Canvas, Context, Div, Focusable, HitboxBehavior, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels,
    Point, ScrollDelta, ScrollEvent, TouchPhase, Window, canvas, div, point, prelude::*, px,
};
use std::{
    collections::VecDeque,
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
/// Over how long a time the speed of the fingers is measured
const PACE: Duration = Duration::from_millis(80);
/// So quickly fingers come to rest from half of their speed. What runs on
/// takes much longer.
const BRAKE: Duration = Duration::from_millis(300);
/// How often it is looked whether the fingers rest
const TICK: Duration = Duration::from_millis(90);
/// So many times without a move, and they do.
const RESTS: u32 = 3;
/// So many, and the end of the swipe was lost.
const LOST: u32 = 33;
/// So far may the list scroll before the fingers go aside.
const DRIFT: f32 = 15.;

/// Where a swipe leads
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Goal {
    Quick { chat: i64, label: Label },
    LeaveArchive,
    LeaveForum,
    Menu,
    /// To another folder, on the right of this one or on its left
    Folder { to: i32, next: bool },
    /// One step back in the settings or in a profile, or out of them
    Back,
    /// Out of the main menu
    Shut,
    /// To the picture beside this one in the viewer
    Leaf { next: bool },
    /// To another tab of the panel with emoji, or of the search
    Tab { next: bool },
    Found { next: bool },
    /// An answer to a message of the open chat, or to one picture of the
    /// album that `row` is
    Reply { row: i64, message: i64 },
    /// Out of the open chat, or out of the section over it
    Leave,
}

/// What a swipe to the left and one to the right lead to
type Ways = [Option<Goal>; 2];

/// What listens to the fingers: its name, and where they lead from there. The
/// list finds that out for itself.
#[derive(Clone, Copy)]
struct Place(&'static str, Option<Ways>);

const LIST: Place = Place("", None);

impl Goal {
    fn is_back(self) -> bool {
        !matches!(self, Self::Quick { .. } | Self::Reply { .. })
    }

    /// So wide is a swipe that is far enough.
    fn threshold(self) -> f32 {
        if self.is_back() { WIDTH * BACK } else { WIDTH }
    }

    /// reachRatioDuration, or else kBounceDuration
    fn reach_ms(self) -> u64 {
        if matches!(self, Self::Quick { .. }) { anim::SLIDE_WRAP_DURATION } else { 500 }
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
        let Some((from, start)) = self.end else { return self.held() };
        let ms = (from.min(1.) * anim::SLIDE_WRAP_DURATION as f32) as u64;
        from * (1. - anim::progress(start, ms.max(1)))
    }

    /// What is in doubt is not shown as more than enough.
    fn held(&self) -> f32 {
        if self.reach.0 { self.ratio } else { self.ratio.min(1.) }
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

/// Whether what moves is still moved by the fingers
#[derive(Default)]
struct Pace {
    /// When, how far along the way, and at which ratio of it
    steps: VecDeque<(Instant, f32, f32)>,
    /// The slowest since it has become faster last, and the shortest step
    slowest: Option<(f32, f32)>,
    /// The fastest since then, and when it has been half as fast last
    fastest: f32,
    fast: Option<Instant>,
}

impl Pace {
    /// Whether the last step came soon enough after a fast one for fingers
    /// that have stopped.
    fn braked(&self) -> bool {
        let last = self.steps.back().map(|(at, ..)| *at);
        last.zip(self.fast).is_some_and(|(last, fast)| last.duration_since(fast) < BRAKE)
    }

    /// Takes the next step. Returns whether the speed has grown, which only
    /// fingers can do, and the swipe was far enough before it did.
    fn step(&mut self, now: Instant, along: f32, ratio: f32) -> bool {
        self.steps.push_back((now, along, ratio));
        // A short swipe is over before its speed is known.
        self.fast.get_or_insert(now);
        while self.steps.get(1).is_some_and(|(at, ..)| now.duration_since(*at) >= PACE) {
            self.steps.pop_front();
        }
        let Some((at, from, was)) = self.steps.front().copied() else { return false };
        let passed = now.duration_since(at);
        if passed < PACE / 2 {
            return false;
        }
        let speed = ((along - from) / passed.as_secs_f32()).max(0.);
        let step = ((along - from) / (self.steps.len() - 1) as f32).max(0.);
        let (slowest, shortest) = self.slowest.unwrap_or((speed, step));
        // Frames are not even, so a little more says nothing. A step that
        // is told late seems fast, and one after a lost frame is long; only
        // fingers do both at once.
        let faster = speed > slowest * 1.2 + 30. && step > shortest * 1.2 + 0.5;
        self.slowest = Some(match faster {
            true => (speed, step),
            false => (slowest.min(speed), shortest.min(step)),
        });
        self.fastest = if faster { speed } else { self.fastest.max(speed) };
        if speed > 0. && speed >= self.fastest / 2. {
            self.fast = Some(now);
        }
        faster && enough(was)
    }
}

/// A way back is held at 1 by its range, give or take the rounding.
fn enough(ratio: f32) -> bool {
    ratio >= 0.999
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
    /// How far they have gone up and down before it was known
    drift: f32,
    pace: Pace,
    /// Which swipe it is, whether it was heard of since the last look, and
    /// how many looks have heard nothing
    round: u64,
    heard: bool,
    quiet: u32,
    /// RatioRange: the way back counts from the point that was furthest away.
    least: f32,
    /// Where the pointer is
    at: Point<Pixels>,
    shown: Option<Shown>,
    /// The name of the place that the fingers came down over last
    place: &'static str,
    /// When a wheel that stands for a touchpad has moved last
    played: Option<Instant>,
}

/// Where a swipe leads in a place that has one goal
fn one_way(goal: Goal, to_right: bool) -> Ways {
    if to_right { [None, Some(goal)] } else { [Some(goal), None] }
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
    fn feed(&mut self, (dx, dy): (f32, f32), now: Instant, find: impl FnOnce(bool) -> Option<Goal>) -> bool {
        self.heard = true;
        if !self.down || self.aside == Some(false) {
            return false;
        }
        if self.aside.is_none() {
            // Until then the list goes with the fingers, and what has
            // scrolled it is no swipe any more: checkSwipe asks `scrolls`.
            self.drift += dy.abs();
            if self.drift > DRIFT {
                self.aside = Some(false);
                return false;
            }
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
        let sure = self.pace.step(now, self.sum.0 * way / SLOW, ratio);
        let fresh = Shown { goal, ratio, reach: (false, None), end: None };
        let shown = self.shown.get_or_insert(fresh);
        if shown.end.is_some() {
            *shown = fresh;
        }
        shown.ratio = ratio;
        match shown.reach.0 {
            false if sure && enough(ratio) => shown.reach = (true, Some(now)),
            // kResetReachedOn; provideReachOutRatio is only there for a row.
            true if ratio < 0.95 => {
                shown.reach = (false, matches!(goal, Goal::Quick { .. }).then(Instant::now));
            }
            _ => {}
        }
        true
    }

    /// The fingers have rested where they are: nothing runs on.
    fn rest(&mut self) {
        let stopped = self.touches() && self.pace.braked();
        let shown = self.shown.as_mut().filter(|shown| stopped && shown.end.is_none());
        if let Some(shown) = shown.filter(|shown| !shown.reach.0 && enough(shown.ratio)) {
            shown.reach = (true, Some(Instant::now()));
        }
    }

    /// Looks whether the fingers have moved since the last look. Returns
    /// whether the swipe goes on: its end may have been lost.
    fn look(&mut self) -> bool {
        self.quiet = if std::mem::take(&mut self.heard) { 0 } else { self.quiet + 1 };
        if self.quiet == RESTS {
            self.rest();
        }
        self.quiet < LOST
    }

    /// The fingers go, or something else has come between. Returns where the
    /// swipe leads if it was far enough and the fingers have ended it.
    pub fn finish(&mut self, done: bool) -> Option<Goal> {
        let aside = self.aside == Some(true);
        let (at, played, shown, round, place) = (self.at, self.played, self.shown, self.round, self.place);
        *self = Self { at, played, shown, round, place, ..Self::default() };
        // What goes back already is over.
        let shown = self.shown.as_mut().filter(|shown| aside && shown.end.is_none())?;
        // kMaxRatio
        let ratio = shown.held().clamp(0., 1.5);
        shown.end = Some((ratio, Instant::now()));
        (done && shown.reach.0 && enough(ratio)).then_some(shown.goal)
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
        if self.forums.open.is_some() {
            return right.then_some(Goal::LeaveForum);
        }
        // Telegram Desktop goes from tab to tab there and never leaves it.
        if self.searching(cx) || self.chat_list.focused || !self.recent_chats().is_empty() {
            return self.search_tab_beside(!right).map(|_| Goal::Found { next: !right });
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
                let (client, folder) = (self.client(), self.folder);
                let wait = anim::span(anim::SLIDE_WRAP_DURATION);
                cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        // Another account has other chats, and another
                        // folder other pinned ones.
                        if this.client() == client && this.folder == folder {
                            this.quick_perform(chat, window, cx);
                        }
                    });
                })
                .detach();
            }
            Goal::LeaveArchive if self.folder == ARCHIVE => self.folder = ALL,
            Goal::LeaveForum => self.forums.open = None,
            Goal::Menu => self.drawer = true,
            Goal::Folder { to, .. } if self.folders.iter().any(|folder| folder.id == to) => {
                (self.folder, self.chat_list.by_swipe) = (to, true);
            }
            Goal::LeaveArchive | Goal::Folder { .. } => {}
            // setupSwipeHandler of info_content_widget.cpp: as the button
            // does, and with no way back it closes what it is in.
            Goal::Back if self.settings.is_some() => self.settings_back(window, cx),
            Goal::Back => drop(self.profile_back()),
            Goal::Shut => self.drawer = false,
            Goal::Leaf { next } => drop(self.leaf(if next { 1 } else { -1 }, cx)),
            Goal::Tab { next } => self.panel_tab_beside(next, cx),
            Goal::Found { next } => {
                if let Some(tab) = self.search_tab_beside(next) {
                    self.search_to(tab, window, cx);
                }
            }
            Goal::Reply { message, .. } => self.swipe_reply(message, window, cx),
            Goal::Leave => self.go_back(window, cx),
        }
        cx.notify();
    }

    /// Which message of the open chat a swipe over it answers: `init` of
    /// setupSwipeReplyAndBack.
    fn swipe_message(&self, at: Point<Pixels>) -> Option<Goal> {
        let spots = self.bar.shown.spots.borrow();
        let (row, _) = spots.iter().find(|(_, spot)| spot.contains(&at))?;
        let Some(Row::Message { message, .. }) = self.rows.get(*row) else { return None };
        let own = message.service.is_none() && message.id > 0 && message.way == Way::Sent;
        let may = own && self.chosen.ids.is_empty() && (self.can_write() || !self.is_kept(message.id));
        let part = self.part_at(at).unwrap_or(message.id);
        may.then_some(Goal::Reply { row: message.id, message: part })
    }

    /// The answer has what is selected of the message as its quote.
    fn swipe_reply(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(message) = self.message(chat, id).cloned() else { return };
        if !self.can_write() {
            return self.passing_answer(message, window, cx);
        }
        // What is selected in a translation is no quote: Message::selectedQuote.
        let own = self.translated_text(chat, &message).is_none();
        let picked = self.selecting.borrow().picked_range((chat, id), &message.text).filter(|_| own);
        match picked.and_then(|range| Quoted::new(&message, range)) {
            Some(quoted) => {
                self.start_quote(message, quoted, window, cx);
                self.selecting.borrow_mut().clear();
            }
            None => self.start_reply(message, window, cx),
        }
    }

    /// The message that is pushed aside, and how far
    pub fn swiped_message(&self) -> Option<(i64, f32)> {
        let shown = self.chat_list.swipe.shown?;
        let Goal::Reply { row, .. } = shown.goal else { return None };
        Some((row, travel(shown.ratio(), shown.goal.threshold())))
    }

    /// The arrow beside the message that is pushed aside: paintSwipeReplyIcon.
    /// `wide` tells that the chat has all its messages at the left.
    pub fn swipe_sign(&self, wide: bool, scale: f32) -> Option<impl IntoElement + Styled> {
        // historyFastShareSize, historySwipeIconSkip, kShiftRatio, kMaxHeightRatio
        const SIZE: f32 = 31.;
        const SKIP: f32 = 80.;
        const SHIFT: f32 = 1.5;
        const TALL: f32 = 3.5;
        let (id, by) = self.swiped_message()?;
        let shown = self.chat_list.swipe.shown?;
        let (ratio, reach) = (shown.ratio(), shown.reach());
        let out = self.message(self.selected?, id)?.out && !wide;
        let bounce = if reach > 0.25 { 0.5 - reach } else { reach }.clamp(0., 1.);
        let grown = 1. + bounce;
        let bodies = self.bar.shown.bodies.clone();
        let place = move |area: Bounds<Pixels>, window: &mut Window, cx: &mut App| {
            let body = bodies.borrow().get(&id).copied()?;
            // The bubble has been pushed already, and the arrow goes with it.
            let edge = if out { area.right() - px(by) } else { body.right() };
            let share = if body.size.height < px(SIZE * TALL) { SIZE } else { 0. };
            let come = (SIZE * SHIFT * ratio).min(by) + SKIP * ratio.min(1.) * if out { 1. } else { 0.7 };
            let left = edge + px(SKIP + share - come);
            let middle = point(left + px(SIZE / 2.), body.center().y);
            let side = 24. * grown;
            let sign = icon("fast_reply", c("msgServiceFg"), scale).size(px(side)).opacity(ratio.min(1.));
            let mut sign = sign.into_any_element();
            let room = gpui::size(px(side), px(side)).map(gpui::AvailableSpace::Definite);
            sign.prepaint_as_root(middle - point(px(side / 2.), px(side / 2.)), room, window, cx);
            Some((middle, sign))
        };
        Some(canvas(place, move |_, found, window, cx| {
            let Some((middle, mut sign)) = found else { return };
            let middle = (middle.x.as_f32(), middle.y.as_f32());
            let ratio = ratio.min(1.);
            let night = c("windowBg").l < 0.5;
            let bg = backdrop::service_bg();
            let line = if night { c("msgServiceFg").opacity(0.3) } else { bg };
            anim::paint_disc(middle, SIZE / 2. * grown, bg.opacity(ratio * bg.a), window);
            // An arc from the top, as long as the swipe has come
            let arc = |radius: f32| -> Vec<(f32, f32)> {
                let turn = |step| TAU * (ratio * step as f32 / 64. - 0.25);
                (0..=64).map(turn).map(|at| (middle.0 + radius * at.cos(), middle.1 + radius * at.sin())).collect()
            };
            // kStrokeWidth and kWaveWidth
            let (radius, stroke) = (SIZE / 2. - 2., 2. - bounce / 0.25);
            anim::paint_line(&arc(radius * grown), stroke * grown, line.opacity(ratio * line.a), window);
            if reach > 0. {
                let wave = arc((radius + reach * reach * 10.) * grown);
                anim::paint_line(&wave, stroke * grown, line.opacity((ratio - reach).max(0.) * line.a), window);
            }
            sign.paint(window, cx);
        }))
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

    /// The swipe is over. `done` tells that the fingers have ended it over
    /// the list; whatever else comes between does not do what it leads to.
    fn swipe_finish(&mut self, done: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.stories_let_go(cx);
        let touches = self.chat_list.swipe.touches();
        if let Some(goal) = self.chat_list.swipe.finish(done) {
            self.swipe_reached(goal, window, cx);
        }
        if touches {
            cx.notify();
        }
    }

    /// Something else happens over the list: interrupt.
    fn swipe_interrupt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat_list.swipe.down {
            self.swipe_finish(false, window, cx);
        }
    }

    /// Looks from time to time whether the fingers rest, for as long as they
    /// are down. Each look waits for the one before it, so a window that was
    /// busy for a while does not take that for a rest.
    fn swipe_watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_list.swipe.round += 1;
        let round = self.chat_list.swipe.round;
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                let goes = this.update_in(cx, |this, window, cx| {
                    let swipe = &mut this.chat_list.swipe;
                    if !swipe.down || swipe.round != round {
                        return false;
                    }
                    let before = swipe.shown.map(|shown| shown.reach.0);
                    let goes = swipe.look();
                    if swipe.shown.map(|shown| shown.reach.0) != before {
                        cx.notify();
                    }
                    if !goes {
                        this.swipe_interrupt(window, cx);
                    }
                    goes
                });
                if !goes.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// Something is about to be scrolled, `over` the place or elsewhere.
    /// Returns whether it must not be.
    fn swipe_scrolls(
        &mut self,
        event: &ScrollEvent,
        place: Place,
        over: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // Every place hears of the fingers, and only one has them.
        let mine = self.chat_list.swipe.place == place.0;
        if !mine && !over {
            return false;
        }
        let delta = event.delta.pixel_delta(px(crate::ui::LINE));
        let delta = (delta.x.as_f32(), delta.y.as_f32());
        let mut phase = event.touch_phase;
        if self.chat_list.touchpad {
            // The fingers of the example go where the wheel turns elsewhere.
            phase = if over { self.swipe_played(window, cx) } else { TouchPhase::Ended };
        }
        if !mine && phase != TouchPhase::Started {
            return false;
        }
        // The end is heard wherever the pointer is by then.
        if matches!(phase, TouchPhase::Ended | TouchPhase::Cancelled) {
            let done = over && phase == TouchPhase::Ended;
            self.swipe_finish(done, window, cx);
            return false;
        }
        if !over {
            return false;
        }
        if matches!(event.delta, ScrollDelta::Lines(_)) && !self.chat_list.touchpad {
            // A wheel has come between.
            self.swipe_interrupt(window, cx);
            return false;
        }
        match phase {
            TouchPhase::Started => {
                self.swipe_interrupt(window, cx);
                let at_top = place.1.is_none() && self.chat_list.scroll.offset().y >= px(-0.5);
                let swipe = &mut self.chat_list.swipe;
                (swipe.down, swipe.at_top, swipe.at) = (true, at_top, event.position);
                swipe.place = place.0;
                self.swipe_watch(window, cx);
            }
            TouchPhase::Moved | TouchPhase::Ended | TouchPhase::Cancelled => {}
        }
        // It began elsewhere, or is over for us.
        if !self.chat_list.swipe.down {
            return false;
        }
        let at = event.position;
        // `find` needs the whole state, so the swipe is taken out for a moment.
        let mut swipe = std::mem::take(&mut self.chat_list.swipe);
        let stops = swipe.feed(delta, Instant::now(), |right| match place.1 {
            Some(ways) => match ways[right as usize] {
                Some(Goal::Reply { .. }) => self.swipe_message(at),
                way => way,
            },
            None => self.swipe_goal(right, at, cx),
        });
        let (aside, at_top) = (swipe.aside == Some(true), swipe.at_top);
        self.chat_list.swipe = swipe;
        if stops {
            cx.notify();
        }
        // The topics and any page would scroll by what goes aside alone.
        let sideways = (place.1.is_some() || self.forums.open.is_some()) && delta.1 == 0.;
        stops || sideways || (!aside && at_top && self.stories_pull(delta.1, cx))
    }

    /// With `--touchpad` the wheel of the example stands for two fingers: they
    /// come down with its first step and go when it rests.
    fn swipe_played(&mut self, window: &mut Window, cx: &mut Context<Self>) -> TouchPhase {
        const REST: Duration = Duration::from_millis(600);
        let now = Instant::now();
        let before = self.chat_list.swipe.played.replace(now);
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(REST).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.chat_list.swipe.played == Some(now) {
                    this.swipe_finish(true, window, cx);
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

    /// Lets a swipe to the right, or else to the left, lead from a place to
    /// `goal`. It lies over the place, as the last thing in it, and shows the
    /// arrow there. `name` is its own.
    pub fn swipe_area(&self, name: &'static str, goal: Goal, to_right: bool, cx: &Context<Self>) -> Div {
        self.swipe_ways(name, one_way(goal, to_right), 0., cx)
    }

    /// The same for a place of this width where both ways lead somewhere.
    pub fn swipe_ways(&self, name: &'static str, ways: Ways, width: f32, cx: &Context<Self>) -> Div {
        let gestures = self.gestures(Place(name, Some(ways)), cx);
        div().absolute().inset_0().overflow_hidden().child(gestures).children(self.arrow_over(name, width))
    }

    pub fn list_gestures(&self, cx: &Context<Self>) -> Canvas<gpui::Hitbox> {
        self.gestures(LIST, cx)
    }

    /// Listens to the mouse over a place, before what is in it does. It lies
    /// over the place and takes nothing of what it does not need.
    fn gestures(&self, place: Place, cx: &Context<Self>) -> Canvas<gpui::Hitbox> {
        let list = place.1.is_none();
        let view = cx.weak_entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event({
                    let view = view.clone();
                    move |event: &ScrollEvent, phase, window, cx| {
                        if !phase.capture() {
                            return;
                        }
                        let over = hitbox.should_handle_scroll(window);
                        let stops = view.update(cx, |this, cx| this.swipe_scrolls(event, place, over, window, cx));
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
                            if list {
                                let held = event.pressed_button == Some(MouseButton::Left);
                                this.pins_move(event.position.y, held, cx);
                                this.choice_drag(event.position.y, held, cx);
                                this.carry_move(event.position, held, window, cx);
                                // The photo has to be under the pointer all the time.
                                let left = this.chat_list.scroll.bounds().left();
                                let photo = event.position.x - left < px(68.);
                                let under = this.row_under(event.position).filter(|_| photo);
                                this.chat_list.hold.take_if(|hold| under != Some(hold.chat));
                            }
                        });
                    }
                });
                window.on_mouse_event({
                    let view = view.clone();
                    move |_: &MouseDownEvent, phase, window, cx| {
                        if phase.capture() {
                            let _ = view.update(cx, |this, cx| {
                                this.swipe_interrupt(window, cx);
                                if list {
                                    this.pins_forget();
                                    this.choice_forget();
                                    this.carry_forget();
                                    (this.chat_list.hold, this.chat_list.spent) = (None, false);
                                    this.chat_list.pressed = None;
                                }
                            });
                        }
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                    if list && phase.capture() {
                        let _ = view.update(cx, |this, cx| match event.button {
                            MouseButton::Left => {
                                this.pins_release(cx);
                                this.choice_release(cx);
                                this.carry_release(window, cx);
                                this.chat_list.hold = None;
                            }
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

    pub fn swipe_arrow(&self, width: f32) -> Option<Canvas<()>> {
        self.arrow_over(LIST.0, width)
    }

    /// SetupSwipeBack: the arrow in a circle that comes from the side while
    /// the fingers go back. `width` is that of the list.
    fn arrow_over(&self, place: &str, width: f32) -> Option<Canvas<()>> {
        let swipe = Some(&self.chat_list.swipe).filter(|swipe| swipe.place == place)?;
        let shown = swipe.shown.filter(|shown| shown.goal.is_back())?;
        let (ratio, reach) = (shown.ratio().min(1.), shown.reach());
        // It comes from the right for the next folder or picture, and shows to
        // the right for the main menu.
        let mirrored = matches!(
            shown.goal,
            Goal::Folder { next: true, .. } | Goal::Leaf { next: true } | Goal::Tab { next: true } | Goal::Found { next: true }
        );
        let (bg, fg) = match shown.goal {
            Goal::Leaf { .. } => (c("mediaviewControlBg"), c("mediaviewControlFg")),
            Goal::Leave => (backdrop::service_bg(), c("msgServiceFg")),
            _ => (c("historyForwardChooseBg"), c("historyForwardChooseFg")),
        };
        let turned = shown.goal == Goal::Menu;
        let left = arrow_left(ratio, width, mirrored);
        let arrow = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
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

    /// A frame of the screen, in which the touchpad says something once
    const FRAME: Duration = Duration::from_millis(16);

    /// Feeds steps of the fingers to a new swipe that leads to `goal`, one a frame.
    fn play(goal: Goal, steps: &[(f32, f32)]) -> Swipe {
        let mut swipe = Swipe { down: true, ..Swipe::default() };
        let start = Instant::now();
        for (at, step) in steps.iter().enumerate() {
            // Frames come a little early or late.
            let early = Duration::from_millis([0, 3, 1, 4][at % 4]);
            swipe.feed(*step, start + FRAME * at as u32 + early, |_| Some(goal));
        }
        swipe
    }

    /// `count` steps aside, as fingers do them: they begin slowly.
    fn drag(step: f32, count: usize) -> Vec<(f32, f32)> {
        let speed = |at: usize| ((at + 1) as f32 / 8.).min(1.) * (1. + 0.05 * (at % 3) as f32);
        (0..count).map(|at| (step * speed(at), 0.)).collect()
    }

    /// The contents run on: a step of `step` that shrinks by 5% a frame
    fn tail(step: f32) -> Vec<(f32, f32)> {
        (1..90).map(|at| (step * 0.95f32.powi(at), 0.)).collect()
    }

    /// Looks as often as the fingers would have rested.
    fn hold(swipe: &mut Swipe) {
        swipe.heard = false;
        (0..RESTS).for_each(|_| assert!(swipe.look()));
    }

    #[test]
    fn a_slow_drag_that_rests_reaches_its_goal() {
        let mut swipe = play(ROW, &drag(-6., 60));
        // Nothing says yet that the fingers are there.
        assert!(swipe.shown.is_some_and(|shown| shown.ratio > 1. && !shown.reach.0 && shown.ratio() == 1.));
        hold(&mut swipe);
        assert!(swipe.shown.unwrap().reach.0);
        assert_eq!(swipe.finish(true), Some(ROW));
        // It is reached once, and nothing listens until the fingers come again.
        assert_eq!(swipe.finish(true), None);
        assert!(!swipe.feed((-10., 0.), Instant::now(), |_| Some(ROW)));
    }

    #[test]
    fn fingers_may_brake_before_they_rest() {
        let mut steps = drag(-12., 24);
        steps.extend([(-8., 0.), (-5., 0.), (-3., 0.), (-2., 0.), (-1., 0.), (-0.5, 0.)]);
        let mut swipe = play(ROW, &steps);
        hold(&mut swipe);
        assert_eq!(swipe.finish(true), Some(ROW));
    }

    #[test]
    fn fingers_that_become_faster_need_no_rest() {
        let mut steps = drag(-6., 60);
        steps.extend([(-14., 0.); 8]);
        steps.extend(tail(-14.));
        assert_eq!(play(ROW, &steps).finish(true), Some(ROW));
    }

    #[test]
    fn a_flick_does_nothing() {
        // The fingers go 90 of the 250, and the contents run on for 500.
        for step in [-15., -25., -40.] {
            let mut steps = drag(step, 7);
            steps.extend(tail(step));
            assert!(steps.iter().map(|step| step.0).sum::<f32>() < -250.);
            let mut swipe = play(ROW, &steps);
            assert!(swipe.shown.is_some_and(|shown| shown.ratio > 1. && !shown.reach.0), "{step}");
            // Not even if its end is told late.
            hold(&mut swipe);
            assert_eq!(swipe.finish(true), None);
        }
        // Nor does a short one lead back, though that needs only 87.
        let mut steps = drag(12., 6);
        steps.extend(tail(12.));
        assert_eq!(play(Goal::Menu, &steps).finish(true), None);
    }

    #[test]
    fn an_uneven_screen_makes_no_fingers() {
        // Every few frames one is lost, and the next step has both.
        let mut swipe = Swipe { down: true, ..Swipe::default() };
        let start = Instant::now();
        let mut steps = drag(-25., 7);
        steps.extend(tail(-25.));
        let mut lost = 0.;
        for (at, (dx, _)) in steps.into_iter().enumerate() {
            if at % 5 == 4 || (30..42).contains(&at) {
                lost += dx;
                continue;
            }
            swipe.feed((dx + std::mem::take(&mut lost), 0.), start + FRAME * at as u32, |_| Some(ROW));
        }
        assert_eq!((swipe.shown.unwrap().ratio > 1., swipe.finish(true)), (true, None));
    }

    #[test]
    fn steps_that_are_told_late_make_no_fingers() {
        let mut steps = drag(-30., 7);
        steps.extend(tail(-30.));
        for late in [[0, 20, 4, 24], [0, 0, 40, 40], [30, 0, 10, 0]] {
            let mut swipe = Swipe { down: true, ..Swipe::default() };
            let start = Instant::now();
            for (at, step) in steps.iter().enumerate() {
                let told = FRAME * 2 * at as u32 + Duration::from_millis(late[at / 4 % 4]);
                swipe.feed(*step, start + told, |_| Some(ROW));
            }
            hold(&mut swipe);
            assert_eq!((swipe.shown.unwrap().ratio > 1., swipe.finish(true)), (true, None), "{late:?}");
        }
    }

    #[test]
    fn a_flick_back_takes_it_back() {
        let mut steps = drag(-8., 60);
        steps.extend([(-18., 0.); 8]);
        assert!(play(ROW, &steps).shown.unwrap().reach.0);
        steps.extend(drag(30., 8));
        steps.extend(tail(30.));
        let mut swipe = play(ROW, &steps);
        assert!(!swipe.shown.unwrap().reach.0);
        assert_eq!(swipe.finish(true), None);
        // A short one goes back by itself.
        let mut swipe = play(ROW, &drag(-6., 30));
        hold(&mut swipe);
        assert_eq!(swipe.finish(true), None);
        assert!(swipe.shown.is_some_and(|shown| shown.end.is_some()));
    }

    #[test]
    fn what_comes_between_does_nothing() {
        let mut swipe = play(ROW, &drag(-6., 60));
        hold(&mut swipe);
        assert_eq!(swipe.finish(false), None);
        // The end was lost: it is dropped after a while.
        let mut swipe = play(ROW, &drag(-6., 60));
        assert_eq!((0..100).take_while(|_| swipe.look()).count(), LOST as usize);
    }

    #[test]
    fn scrolling_is_no_swipe() {
        let swipe = play(ROW, &[(1., -20.); 10]);
        assert_eq!((swipe.aside, swipe.shown.is_none()), (Some(false), true));
        // Going aside after the list has scrolled changes nothing, neither
        // where the way aside was found before nor where it was not.
        for first in [(0., -8.), (-7., -8.)] {
            let mut steps = vec![first; 5];
            steps.extend(drag(-10., 60));
            let swipe = play(ROW, &steps);
            assert_eq!((swipe.aside, swipe.shown.is_none()), (Some(false), true), "{first:?}");
        }
        // Fingers are never quite even.
        let mut steps = vec![(-1., -2.), (-2., 1.)];
        steps.extend(drag(-10., 40));
        assert_eq!(play(ROW, &steps).aside, Some(true));
        // A place without a goal
        let mut swipe = Swipe { down: true, ..Swipe::default() };
        let now = Instant::now();
        assert!(!swipe.feed((-50., 0.), now, |_| None) && !swipe.feed((-50., 0.), now, |_| Some(ROW)));
        assert_eq!(swipe.finish(true), None);
        // A wheel never puts fingers down.
        assert!(!Swipe::default().feed((-50., 0.), now, |_| Some(ROW)));
    }

    #[test]
    fn the_way_back_counts_from_the_furthest_point() {
        // 0.35 of the width: 87.5 of the fingers
        let mut steps = drag(10., 60);
        let mut swipe = play(Goal::LeaveArchive, &steps);
        assert!((swipe.shown.unwrap().ratio - 1.).abs() < 1e-3);
        hold(&mut swipe);
        assert_eq!(swipe.finish(true), Some(Goal::LeaveArchive));
        // A third of that back, and it is no longer far enough.
        steps.extend([(-10., 0.); 3]);
        let mut swipe = play(Goal::LeaveArchive, &steps);
        assert!((swipe.shown.unwrap().ratio - 0.657).abs() < 1e-2);
        hold(&mut swipe);
        assert_eq!(swipe.finish(true), None);
    }

    #[test]
    fn a_few_steps_and_a_rest_lead_back() {
        // Over before there is a speed to speak of
        let mut swipe = play(Goal::LeaveArchive, &[(48., 0.); 4]);
        hold(&mut swipe);
        assert_eq!(swipe.finish(true), Some(Goal::LeaveArchive));
    }

    /// The same as `play` over a place with one goal
    fn play_over(place: (Goal, bool), steps: &[(f32, f32)]) -> Option<Goal> {
        let mut swipe = Swipe { down: true, ..Swipe::default() };
        let start = Instant::now();
        for (at, step) in steps.iter().enumerate() {
            swipe.feed(*step, start + FRAME * at as u32, |right| one_way(place.0, place.1)[right as usize]);
        }
        hold(&mut swipe);
        swipe.finish(true)
    }

    #[test]
    fn a_page_leads_back_to_the_right_only() {
        assert_eq!(play_over((Goal::Back, true), &drag(10., 60)), Some(Goal::Back));
        assert_eq!(play_over((Goal::Back, true), &drag(-10., 60)), None);
        // A page that scrolls does not go back.
        assert_eq!(play_over((Goal::Back, true), &[(3., -20.); 20]), None);
    }

    #[test]
    fn the_menu_shuts_to_the_left_only() {
        assert_eq!(play_over((Goal::Shut, false), &drag(-10., 60)), Some(Goal::Shut));
        assert_eq!(play_over((Goal::Shut, false), &drag(10., 60)), None);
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
