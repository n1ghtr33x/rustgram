//! The button of reactions that comes up at the corner of a message under the
//! mouse and opens into a column of them: `Reactions::Manager` and
//! `Reactions::Button` of history_view_reactions_button.cpp. The words that
//! answer a message of a group come up at its other corner:
//! history_view_reply_button.cpp.

use crate::{
    kit::{anim, lang::t, theme::c},
    messages::{interact, reactions::{OVER, OVER_LASTS}},
    telegram::model::{ChatKind, MediaKind, ReactionKind, Way},
    ui::{Row, Rustgram, lone_emoji, measure, menu_item, popup},
};
use gpui::{
    AnyElement, Bounds, BoxShadow, Canvas, Context, DispatchPhase, Hitbox, HitboxBehavior,
    MouseButton, MouseMoveEvent, Pixels, Point, ScrollEvent, Window, canvas, div, fill,
    linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use std::{
    rc::Rc,
    time::{Duration, Instant},
};

/// reactionCornerSize, reactionCornerCenter and reactionCornerImage
const WIDE: f32 = 36.;
const HIGH: f32 = 32.;
const CENTER: (f32, f32) = (7., -9.);
const IMAGE: f32 = 22.;
/// reactionCornerSkip after each of them, and reactionExpandedSkip at both ends
const STEP: f32 = HIGH - 4.;
const ENDS: f32 = 2.;
/// reactionCornerAddedHeightMax and reactionCornerActiveAreaPadding
const ADDED: f32 = 100.;
const NEAR: f32 = 10.;
/// reactionCollapseFadeThreshold and reactionMainAppearShift
const FAR: f32 = 40.;
const SHIFT: f32 = 20.;
/// reactionGradientSize and reactionGradientFadeSize
const FADE: f32 = 24.;

/// kButtonShowDelay, kButtonExpandDelay and kButtonHideDelay. One that was
/// open hides at once: kButtonExpandedHideDelay.
const SHOW: Duration = Duration::from_millis(300);
const EXPAND: Duration = Duration::from_millis(25);
const HIDE: Duration = Duration::from_millis(300);

/// replyCornerHeight, replyCornerCenter and replyCornerTextPadding
const WORDS: f32 = 20.;
const ABOVE: f32 = -2.;
const ASIDE: f32 = 6.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Stage {
    Hidden,
    Shown,
    /// The mouse is near
    Active,
    /// It is open
    Inside,
}

/// The message in whose row the mouse is
#[derive(Clone, Copy)]
struct Over {
    message: i64,
    out: bool,
    /// Its bubble, without what lies under it, and how high that is
    body: Bounds<Pixels>,
    below: f32,
    /// Whether the mouse is in the bubble and not beside it
    inside: bool,
}

struct Button {
    message: i64,
    /// What the message may be given
    kinds: Rc<Vec<ReactionKind>>,
    out: bool,
    below: f32,
    stage: Stage,
    /// How long the way to that stage takes
    ms: u64,
    /// Whether it opens upwards
    up: bool,
    scroll: f32,
    /// The reaction under the mouse
    over: Option<usize>,
    /// Where the mouse was in it last
    pointed: Option<Point<Pixels>>,
    scale: anim::Tween,
    alpha: anim::Tween,
    height: anim::Tween,
    /// Its size and its height as they were drawn last
    last: f32,
    high: f32,
}

/// «Ответить» at the upper corner of a message in a group
struct Words {
    message: i64,
    /// No: it is on its way out
    here: bool,
    alpha: anim::Tween,
}

#[derive(Default)]
pub struct Corner {
    words: Vec<Words>,
    /// When the words go, as the mouse has left the message
    hush: Option<Instant>,
    /// How wide they are
    wide: f32,
    /// The message under the mouse that Telegram was asked about, and what it
    /// may be given once that is known. A message that has as many different
    /// reactions as it may takes only those: UniqueReactionsLimitValue.
    asked: Option<i64>,
    kinds: Option<Rc<Vec<ReactionKind>>>,
    button: Option<Button>,
    /// Those that are on their way out
    gone: Vec<Button>,
    /// Where the mouse was last over a message that has no button yet
    rest: Option<(Point<Pixels>, Over)>,
    show: Option<Instant>,
    expand: Option<Instant>,
    hide: Option<Instant>,
    /// The time that somebody waits for
    waits: Option<Instant>,
    /// A right click on a reaction: where, and on which
    menu: Option<(Point<Pixels>, ReactionKind)>,
    /// The menu of a tag on a message in «Избранное»: `chats/tags.rs`
    pub tag: Option<(Point<Pixels>, i64, ReactionKind)>,
}

/// How much is added to the button when it is open, and how high all is that
/// it has then: Button::updateExpandDirection.
fn added(count: usize) -> (f32, f32) {
    let whole = count.saturating_sub(1) as f32 * STEP + if count > 1 { 2. * ENDS } else { 0. };
    (whole.min(ADDED), whole)
}

/// Where the closed button lies beside a bubble.
fn closed(body: Bounds<Pixels>, out: bool) -> Bounds<Pixels> {
    let x = if out { body.left() - px(CENTER.0) } else { body.right() + px(CENTER.0) };
    Bounds::centered_at(point(x, body.bottom() + px(CENTER.1)), size(px(WIDE), px(HIGH)))
}

/// Message::replyButtonParameters: where the words are, which are so wide.
fn worded(body: Bounds<Pixels>, wide: f32) -> Bounds<Pixels> {
    let x = body.right() + px(CENTER.0 + WIDE / 2. - wide);
    Bounds::centered_at(point(x, body.top() + px(ABOVE)), size(px(wide), px(WORDS)))
}

impl Button {
    fn new(over: &Over, kinds: Rc<Vec<ReactionKind>>, now: Instant) -> Self {
        let mut button = Self {
            message: over.message,
            kinds,
            out: over.out,
            below: over.below,
            stage: Stage::Hidden,
            ms: 0,
            up: true,
            scroll: 0.,
            over: None,
            pointed: None,
            scale: Default::default(),
            alpha: Default::default(),
            height: Default::default(),
            last: 0.,
            high: HIGH,
        };
        button.scale.step(1. / 3., 0, false, now);
        button.alpha.step(0., 0, false, now);
        button.height.step(HIGH, 0, false, now);
        button.go(Stage::Shown);
        button
    }

    /// Button::applyState
    fn go(&mut self, stage: Stage) {
        // kToggleDuration and kActivateDuration
        let toggles = self.stage == Stage::Hidden || stage == Stage::Hidden;
        self.ms = if toggles { 120 } else { 150 };
        self.stage = stage;
    }

    /// Where it is, with the part that is open.
    fn place(&self, body: Bounds<Pixels>) -> Bounds<Pixels> {
        let mut place = closed(body, self.out);
        let more = px(self.high - HIGH);
        place.size.height += more;
        if self.up {
            place.origin.y -= more;
        }
        place
    }

    /// How large and how solid it is now, and whether that or its height is
    /// still on the way.
    fn look(&mut self, now: Instant) -> (f32, bool) {
        let count = self.kinds.len();
        let (open, there) = (self.stage == Stage::Inside, self.stage != Stage::Hidden);
        let (alpha, mut moving) =
            self.alpha.step_as(there.into(), there.into(), true, now, self.ms, anim::sine_in_out);
        // One that goes away keeps its size.
        if there {
            // Button::ScaleForState
            let near = self.stage != Stage::Shown;
            let scale = if near { 1. } else { 2. / 3. };
            let (scale, grows) = self.scale.step_as(scale, 1 + u8::from(near), true, now, self.ms, anim::sine_in_out);
            // kExpandDuration and kCollapseDuration
            let (high, ms) = if open { (HIGH + added(count).0, 300) } else { (HIGH, 250) };
            let (high, opens) = self.height.step_as(high, open.into(), true, now, ms, anim::ease_out_circ);
            (self.last, self.high) = (scale, high);
            moving |= grows || opens;
            if !open && !opens {
                self.scroll = 0.;
            }
        }
        (alpha, moving)
    }
}

impl Corner {
    /// Manager::updateButton: the mouse is at `at`, in the row of `over`.
    /// Whether the look of the button changes by it.
    fn mouse(&mut self, at: Point<Pixels>, over: Option<Over>, now: Instant) -> bool {
        let mut changed = false;
        if self.button.as_ref().map(|button| button.message) != over.map(|over| over.message) {
            changed = self.leave();
        }
        let Some(over) = over else {
            (self.rest, self.show) = (None, None);
            return changed;
        };
        let Some(button) = &mut self.button else {
            if !over.inside {
                (self.rest, self.show) = (None, None);
            } else if self.rest.replace((at, over)).is_none_or(|(before, _)| before != at) {
                self.show = Some(now + SHOW);
            }
            return changed;
        };
        let place = button.place(over.body);
        let open = button.stage == Stage::Inside;
        let near = place.dilate(px(NEAR)).contains(&at);
        let inside = place.contains(&at) || near && open;
        if inside && !open {
            if button.pointed.replace(at) != Some(at) {
                self.expand = Some(now + EXPAND);
            }
        } else {
            (button.pointed, self.expand) = (None, None);
        }
        let stage = match (inside && open, near) {
            (true, _) => Stage::Inside,
            (_, true) => Stage::Active,
            _ => Stage::Shown,
        };
        if stage != button.stage {
            button.go(stage);
            changed = true;
        }
        let away = !over.inside && stage == Stage::Shown;
        self.hide = away.then(|| if open { now } else { now + HIDE });
        changed
    }

    /// ReplyButton::Manager::updateButton: the words come at once in a bubble and
    /// go a little after the mouse has left it, or at once in another row.
    fn speak(&mut self, over: Option<(i64, bool)>, now: Instant) -> bool {
        let before = self.spoken();
        if before.is_some() && before != over.map(|(message, _)| message) {
            self.hush();
        }
        let Some((message, inside)) = over else { return before.is_some() };
        if inside && self.spoken().is_none() {
            let mut alpha = anim::Tween::default();
            alpha.step(0., 0, false, now);
            self.words.push(Words { message, here: true, alpha });
        }
        self.hush = (!inside && self.spoken().is_some()).then(|| now + HIDE);
        before != self.spoken()
    }

    /// The message that has the words now
    fn spoken(&self) -> Option<i64> {
        self.words.iter().find(|words| words.here).map(|words| words.message)
    }

    fn hush(&mut self) {
        self.hush = None;
        self.words.iter_mut().for_each(|words| words.here = false);
    }

    /// The button goes away.
    fn leave(&mut self) -> bool {
        (self.rest, self.show, self.expand, self.hide) = (None, None, None, None);
        let Some(mut button) = self.button.take() else { return false };
        // The next time it may be given something else.
        self.asked = None;
        button.go(Stage::Hidden);
        self.gone.push(button);
        true
    }

    /// Does what the time has come for.
    fn tick(&mut self, now: Instant) -> bool {
        let due = |at: &mut Option<Instant>| at.take_if(|at| *at <= now).is_some();
        let (show, expand, hide) = (due(&mut self.show), due(&mut self.expand), due(&mut self.hide));
        let hush = due(&mut self.hush);
        if hush {
            self.hush();
        }
        if hide {
            return self.leave();
        }
        if let (true, Some(button)) = (expand, &mut self.button) {
            button.go(Stage::Inside);
            return true;
        }
        if show && let Some(kinds) = self.kinds.clone() && let Some((at, over)) = self.rest.take() {
            self.button = Some(Button::new(&over, kinds, now));
            self.mouse(at, Some(over), now);
            return true;
        }
        hush
    }

    fn next(&self) -> Option<Instant> {
        [self.show, self.expand, self.hide, self.hush].into_iter().flatten().min()
    }

    /// The message to ask about: the mouse has come to another one.
    fn ask(&mut self) -> Option<i64> {
        let message = self.rest?.1.message;
        if self.asked.replace(message) == Some(message) {
            return None;
        }
        self.kinds = None;
        Some(message)
    }

    /// Telegram has told what a message may be given.
    fn answer(&mut self, message: i64, kinds: Vec<ReactionKind>, now: Instant) {
        if self.asked != Some(message) || kinds.is_empty() {
            return;
        }
        self.kinds = Some(Rc::new(kinds));
        // The mouse has rested there long enough already.
        if self.rest.is_some() {
            self.show.get_or_insert(now);
        }
    }

    /// The time to wait for, unless somebody waits for it or for an earlier one.
    fn wait(&mut self) -> Option<Instant> {
        let next = self.next().filter(|next| self.waits.is_none_or(|at| *next < at))?;
        self.waits = Some(next);
        Some(next)
    }
}

impl Rustgram {
    /// The message whose row is under a point.
    fn corner_over(&self, at: Point<Pixels>) -> Option<Over> {
        let shown = &self.bar.shown;
        let (spots, bodies) = (shown.spots.borrow(), shown.bodies.borrow());
        let (ix, _) = spots.iter().find(|(_, spot)| spot.contains(&at))?;
        let Row::Message { message, .. } = self.rows.get(*ix)? else { return None };
        if message.service.is_some() || message.way != Way::Sent {
            return None;
        }
        // hasRightLayout
        let out = message.out && !shown.wide.get() && self.chat(self.selected?)?.kind != ChatKind::Channel;
        let (mut body, below) = (*bodies.get(&message.id)?, interact::below(message));
        body.size.height -= px(below);
        Some(Over { message: message.id, out, body, below, inside: body.contains(&at) })
    }

    /// The mouse has moved over the open chat, or is elsewhere now.
    pub fn corner_mouse(&mut self, at: Option<Point<Pixels>>, on_button: bool, cx: &mut Context<Self>) {
        let free = self.chosen.ids.is_empty() && self.menu.is_none() && !self.viewer_covers();
        let at = at.filter(|_| free);
        let mut corner = std::mem::take(&mut *self.bar.shown.corner.borrow_mut());
        let spoken = at.filter(|_| !on_button).and_then(|at| self.spoken_over(at, corner.spoken(), corner.wide));
        if corner.speak(spoken, Instant::now()) {
            cx.notify();
        }
        let at = at.filter(|_| !self.layout.no_corner);
        if corner.menu.is_none() {
            let over = at.and_then(|at| match &corner.button {
                Some(button) if on_button => {
                    let mut body = *self.bar.shown.bodies.borrow().get(&button.message)?;
                    body.size.height -= px(button.below);
                    Some(Over { message: button.message, out: button.out, body, below: button.below, inside: false })
                }
                _ => self.corner_over(at),
            });
            if corner.mouse(at.unwrap_or_default(), over, Instant::now()) {
                cx.notify();
            }
        }
        let ask = corner.ask();
        *self.bar.shown.corner.borrow_mut() = corner;
        if let (Some(message), Some(chat)) = (ask, self.selected) {
            self.want_reactions(chat, message, cx, move |this, kinds, cx| {
                if this.selected == Some(chat) {
                    this.bar.shown.corner.borrow_mut().answer(message, kinds, Instant::now());
                    this.corner_wait(cx);
                }
            });
        }
        self.corner_wait(cx);
    }

    /// The message under a point that has words to answer it, and whether the
    /// point is in its bubble or on the words: Message::displayFastReply.
    fn spoken_over(&self, at: Point<Pixels>, spoken: Option<i64>, wide: f32) -> Option<(i64, bool)> {
        let group = self.chat(self.selected?)?.kind == ChatKind::Group;
        if self.layout.no_corner_reply || !group || !self.can_write() {
            return None;
        }
        if let Some(message) = spoken {
            let body = *self.bar.shown.bodies.borrow().get(&message)?;
            if worded(body, wide).contains(&at) {
                return Some((message, true));
            }
        }
        let over = self.corner_over(at)?;
        let message = self.message(self.selected?, over.message)?;
        // One without a bubble has no place for them.
        let bare = message.media.as_ref().is_some_and(|media| matches!(media.kind, MediaKind::Sticker | MediaKind::Circle));
        let bare = bare || message.media.is_none() && message.card.is_none() && lone_emoji(message).is_some();
        (!over.out && !bare).then_some((over.message, over.inside))
    }

    /// The words as they are now: Manager::paintButton
    fn words_view(&self, window: &mut Window, cx: &mut Context<Self>) -> Vec<(AnyElement, Bounds<Pixels>, bool)> {
        let now = Instant::now();
        let text = t("lng_fast_reply");
        let wide = measure(text, 400., gpui::FontWeight::NORMAL, window).0 + 2. * ASIDE;
        let bodies = self.bar.shown.bodies.borrow();
        let corner = &mut *self.bar.shown.corner.borrow_mut();
        corner.wide = wide;
        let mut found = Vec::new();
        corner.words.retain_mut(|words| {
            let Some(body) = bodies.get(&words.message) else { return false };
            let (alpha, moving) = words.alpha.step_as(words.here.into(), words.here.into(), true, now, 120, anim::sine_in_out);
            if moving {
                window.request_animation_frame();
            }
            let message = words.message;
            // It grows as it comes, and only fades as it goes.
            let grown = if words.here { alpha } else { 1. };
            let back = div().w(px(wide * grown)).h(px(WORDS * grown)).rounded_full().bg(c("windowBg"));
            let back = back.shadow(vec![BoxShadow::new(px(0.), px(1.), c("shadowFg")).blur_radius(px(2.))]);
            let pill = div()
                .id(("corner-words", message as u64))
                .relative()
                .size_full()
                .rounded_full()
                .overflow_hidden()
                .opacity(alpha)
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(13.))
                .text_color(c("msgInDateFg"))
                .cursor_pointer()
                .child(anim::ripple(("corner-words-press", message as u64), None))
                .child(div().relative().child(text))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let chat = this.selected.unwrap_or_default();
                    if let Some(message) = this.message(chat, message).cloned() {
                        this.start_reply(message, window, cx);
                    }
                }));
            let pill = div().relative().size_full().child(
                div().absolute().inset_0().flex().items_center().justify_center().opacity(alpha).child(back),
            ).child(pill);
            found.push((pill.into_any_element(), worded(*body, wide), words.here));
            words.here || alpha > 0.
        });
        found
    }

    /// Waits for the next of the times of the button.
    fn corner_wait(&mut self, cx: &mut Context<Self>) {
        let Some(next) = self.bar.shown.corner.borrow_mut().wait() else { return };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(next.saturating_duration_since(Instant::now())).await;
            let _ = this.update(cx, |this, cx| {
                let mut corner = this.bar.shown.corner.borrow_mut();
                corner.waits.take_if(|at| *at == next);
                let changed = corner.tick(Instant::now());
                drop(corner);
                if changed {
                    cx.notify();
                }
                this.corner_wait(cx);
            });
        })
        .detach();
    }

    /// The button as it is now, and one that has been left. The rows have
    /// written down by then where their bubbles are.
    fn corner_view(&self, list: Bounds<Pixels>, window: &mut Window, cx: &mut Context<Self>) -> Vec<(AnyElement, Bounds<Pixels>)> {
        let (now, scale) = (Instant::now(), window.scale_factor());
        let bodies = self.bar.shown.bodies.borrow();
        let corner = &mut *self.bar.shown.corner.borrow_mut();
        let mut found = Vec::new();
        corner.gone.retain_mut(|button| button.look(now).0 > 0.);
        if corner.button.as_ref().is_some_and(|button| !bodies.contains_key(&button.message)) {
            corner.button = None;
        }
        for button in corner.gone.iter_mut().chain(&mut corner.button) {
            let Some(body) = bodies.get(&button.message) else { continue };
            let mut body = *body;
            body.size.height -= px(button.below);
            let kinds = button.kinds.clone();
            let (more, whole) = added(kinds.len());
            let (alpha, moving) = button.look(now);
            if moving {
                window.request_animation_frame();
            }
            let open = button.high - HIGH;
            let rest = closed(body, button.out);
            if open <= 0. {
                button.up = rest.top() - px(more) >= list.top() || rest.bottom() + px(more) > list.bottom();
            }
            // All of it grows from the middle of what is closed.
            let (whole_place, large, up) = (button.place(body), button.last, button.up);
            let origin = rest.center() + (whole_place.origin - rest.center()) * large;
            let place = Bounds::new(origin, whole_place.size.map(|side| side * large));
            let ratio = if more > 0. { (open / more).clamp(0., 1.) } else { 0. };
            // CollapseType::Fade: one that was scrolled far shows the first
            // reaction again while the others fade.
            let faded = button.stage != Stage::Inside && button.scroll >= FAR;
            let scroll = if faded { button.scroll } else { button.scroll * ratio };
            let here = button.stage != Stage::Hidden;
            let cell = |i: usize, shift: f32| {
                let kind = kinds[i].clone();
                let on = button.over == Some(i) && here;
                let picture = self.reaction_icon(&kind, IMAGE, on, scale);
                let far = ENDS * ratio + i as f32 * STEP - shift + (HIGH - STEP) / 2.;
                let grown = anim::follow(("corner-over", i), [f32::from(on)], OVER_LASTS, div(), move |el, [t]| {
                    let side = IMAGE * large * (1. + (OVER - 1.) * anim::sine_in_out(t));
                    el.flex_none().children(picture.map(|picture| picture.size(px(side))))
                });
                let (chosen, message) = (kind.clone(), button.message);
                let middle = {
                    let y = (far + STEP / 2.) * large;
                    point(place.center().x, if up { place.bottom() - px(y) } else { place.top() + px(y) })
                };
                div()
                    .id(("corner", i))
                    .absolute()
                    .left_0()
                    .w_full()
                    .h(px(STEP * large))
                    .map(|el| if up { el.bottom(px(far * large)) } else { el.top(px(far * large)) })
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(grown)
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        if let Some(button) = &mut this.bar.shown.corner.borrow_mut().button {
                            match on {
                                true => button.over = Some(i),
                                false if button.over == Some(i) => button.over = None,
                                false => {}
                            }
                        }
                        this.reaction_over(&kind, *on, cx);
                    }))
                    .on_click(cx.listener({
                        let kind = chosen.clone();
                        move |this, _, _, cx| {
                            let Some(chat) = this.selected else { return };
                            this.bar.shown.corner.borrow_mut().leave();
                            let side = px(IMAGE * OVER);
                            let from = Bounds::centered_at(middle, size(side, side));
                            this.react_from(chat, message, kind.clone(), Some(from), cx);
                        }
                    }))
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                        cx.stop_propagation();
                        this.bar.shown.corner.borrow_mut().menu = Some((event.position, chosen.clone()));
                        cx.notify();
                    }))
            };
            // Only what is in sight, and only the first one while it is closed.
            let shown = if ratio > 0. { kinds.len() } else { 1 };
            let inner = open + HIGH;
            let sight = |i: &usize| (i + 1) as f32 * STEP + 8. > scroll && (*i as f32 * STEP) < scroll + inner;
            let cells: Vec<_> = (0..shown).filter(sight).map(|i| cell(i, scroll)).collect();
            // Manager::paintInnerGradients
            let bg = c("windowBg");
            let ends = [(up, whole - more - scroll), (!up, scroll)].map(|(top, left)| {
                let solid = bg.opacity(ratio * (left / FADE).clamp(0., 1.));
                let (from, to) = if top { (solid, bg.opacity(0.)) } else { (bg.opacity(0.), solid) };
                let edge = canvas(|_, _, _| (), move |bounds, _, window, _| {
                    let shade = linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
                    let round = px(WIDE / 2.);
                    let quad = fill(bounds, shade);
                    window.paint_quad(if top { quad.corner_radii(gpui::Corners { top_left: round, top_right: round, ..Default::default() }) } else {
                        quad.corner_radii(gpui::Corners { bottom_left: round, bottom_right: round, ..Default::default() })
                    });
                });
                let edge = edge.absolute().left_0().w_full().h(px(FADE));
                if top { edge.top_0() } else { edge.bottom_0() }
            });
            let first = faded.then(|| {
                let shift = SHIFT * ratio;
                let picture = self.reaction_icon(&kinds[0], IMAGE * large, false, scale);
                let low = px((HIGH - IMAGE) / 2. * large + shift);
                let place = div().absolute().left(px((WIDE - IMAGE) / 2. * large)).opacity(1. - ratio).children(picture);
                if up { place.bottom(low) } else { place.top(low) }
            });
            // The radius goes from half of the height to half of the width.
            let round = (HIGH + (WIDE - HIGH) * ratio) / 2. * large;
            let message = button.message;
            let pill = div()
                .id(("corner-pill", message as u64))
                .relative()
                .size_full()
                .rounded(px(round))
                .bg(bg)
                .opacity(alpha)
                .shadow(vec![BoxShadow::new(px(0.), px(1.), c("shadowFg")).blur_radius(px(2.))])
                .child(
                    div()
                        .size_full()
                        .relative()
                        .overflow_hidden()
                        .child(div().absolute().inset_0().when(faded, |el| el.opacity(ratio)).children(cells))
                        .children(first)
                        .when(ratio > 0., |el| el.children(ends)),
                )
                .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                    let mut corner = this.bar.shown.corner.borrow_mut();
                    let Some(button) = corner.button.as_mut().filter(|button| button.stage == Stage::Inside) else { return };
                    // kMaxReactionsScrollAtOnce
                    let by = event.delta.pixel_delta(px(STEP)).y.as_f32().clamp(-2. * STEP, 2. * STEP);
                    let by = if button.up { by } else { -by };
                    button.scroll = (button.scroll + by).clamp(0., whole - more);
                    cx.stop_propagation();
                    cx.notify();
                }));
            found.push((pill.into_any_element(), place));
        }
        found
    }

    /// What lies over the list for the button.
    pub fn corner_layer(&self, cx: &mut Context<Self>) -> Canvas<(Hitbox, [Option<Hitbox>; 2], Vec<AnyElement>)> {
        let (view, mouse) = (cx.weak_entity(), cx.weak_entity());
        let layer = canvas(
            move |bounds, window, cx| {
                let under = window.insert_hitbox(bounds, HitboxBehavior::Normal);
                let found = view.update(cx, |this, cx| this.corner_view(bounds, window, cx)).unwrap_or_default();
                let words = view.update(cx, |this, cx| this.words_view(window, cx)).unwrap_or_default();
                let (mut own, mut said) = (None, None);
                let mut pills = Vec::new();
                for (mut pill, place, here) in words {
                    if here {
                        said = Some(window.insert_hitbox(place, HitboxBehavior::BlockMouse));
                    }
                    pill.prepaint_as_root(place.origin, place.size.into(), window, cx);
                    pills.push(pill);
                }
                for (mut pill, place) in found {
                    own = Some(window.insert_hitbox(place, HitboxBehavior::BlockMouse));
                    pill.prepaint_as_root(place.origin, place.size.into(), window, cx);
                    pills.push(pill);
                }
                (under, [own, said], pills)
            },
            move |_, (under, [own, said], mut pills), window, cx| {
                for pill in &mut pills {
                    pill.paint(window, cx);
                }
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase != DispatchPhase::Bubble {
                        return;
                    }
                    let on_button = own.as_ref().is_some_and(|own| own.is_hovered(window));
                    let on_words = said.as_ref().is_some_and(|said| said.is_hovered(window));
                    let over = (on_button || on_words || under.is_hovered(window)) && event.pressed_button.is_none();
                    let at = over.then_some(event.position);
                    let _ = mouse.update(cx, |this, cx| this.corner_mouse(at, on_button, cx));
                });
            },
        );
        layer.absolute().inset_0()
    }

    /// Whether a small menu of the open chat is there: of the button, of the
    /// pinned bar, of the clip, of a bar above the composer or of the box that
    /// passes messages on.
    pub fn has_corner_menu(&self) -> bool {
        let box_menu = self.passing.ways.or(self.passing.mark.map(|(_, at)| at));
        let others = [self.passing.menu, box_menu, self.pins.menu, self.link_bar.menu];
        let corner = self.bar.shown.corner.borrow();
        self.attaching.open || self.talks.menu.is_some() || self.ads.menu.is_some() || self.suggest.menu.is_some() || corner.menu.is_some() || corner.tag.is_some() || others.iter().any(Option::is_some)
    }

    pub fn close_corner_menu(&mut self) -> bool {
        let had = self.has_corner_menu();
        let mut corner = self.bar.shown.corner.borrow_mut();
        (corner.menu, corner.tag) = (None, None);
        drop(corner);
        (self.passing.menu, self.pins.menu, self.link_bar.menu) = (None, None, None);
        (self.passing.ways, self.passing.mark) = (None, None);
        self.talks.menu = None;
        (self.ads.menu, self.suggest.menu) = (None, None);
        self.attach_close();
        had
    }

    /// The menu of a reaction in the button.
    pub fn corner_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, kind) = self.bar.shown.corner.borrow().menu.clone()?;
        let words = t("lng_context_set_as_quick");
        let item = menu_item("corner-quick", "menu_favorite", words, scale);
        let item = item.on_click(cx.listener(move |this, _, _, cx| {
            this.bar.shown.corner.borrow_mut().menu = None;
            this.choose_quick(kind.clone(), cx);
        }));
        let close = cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
            this.bar.shown.corner.borrow_mut().menu = None;
            cx.notify();
        });
        Some(popup(at, vec![item], close))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_button_comes_opens_and_leaves() {
        let start = Instant::now();
        let after = |ms: u64| start + Duration::from_millis(ms);
        let body = Bounds::new(point(px(100.), px(100.)), size(px(200.), px(60.)));
        let over = |inside| Some(Over { message: 5, out: false, body, below: 0., inside });
        let mut corner = Corner { kinds: Some(Rc::new(vec![ReactionKind::Paid; 7])), asked: Some(5), ..Corner::default() };
        let stage = |corner: &Corner| corner.button.as_ref().map(|button| button.stage);
        // It comes when the mouse has rested in a bubble, not beside it.
        corner.mouse(point(px(50.), px(110.)), over(false), after(0));
        assert_eq!(corner.next(), None);
        corner.mouse(point(px(150.), px(110.)), over(true), after(0));
        corner.mouse(point(px(151.), px(110.)), over(true), after(200));
        assert!(!corner.tick(after(400)) && corner.tick(after(500)));
        assert_eq!(stage(&corner), Some(Stage::Shown));
        // It lies 7 beside the bubble and 9 above its end. It opens under the mouse.
        assert_eq!(closed(body, false).center(), point(px(307.), px(151.)));
        corner.mouse(point(px(307.), px(150.)), over(false), after(600));
        assert_eq!(stage(&corner), Some(Stage::Active));
        assert!(corner.tick(after(625)));
        assert_eq!(stage(&corner), Some(Stage::Inside));
        // Away from it, it closes at once; in another row there is none.
        corner.mouse(point(px(400.), px(110.)), over(false), after(700));
        assert_eq!(stage(&corner), Some(Stage::Shown));
        assert!(corner.tick(after(700)));
        assert!(corner.button.is_none() && corner.gone.len() == 1);
        // The answer about another message is not for this one, and one that
        // has come late shows the button at once if the mouse still rests.
        let mut corner = Corner::default();
        let paid = || vec![ReactionKind::Paid];
        corner.mouse(point(px(150.), px(110.)), over(true), after(0));
        assert_eq!((corner.ask(), corner.ask()), (Some(5), None));
        assert!(!corner.tick(after(300)) && corner.next().is_none());
        corner.answer(6, paid(), after(400));
        corner.answer(5, Vec::new(), after(400));
        assert_eq!(corner.next(), None);
        corner.answer(5, paid(), after(500));
        assert!(corner.tick(after(500)) && stage(&corner) == Some(Stage::Shown));
        // An earlier time does not wait for the one before it.
        corner.hide = Some(after(900));
        assert_eq!((corner.wait(), corner.wait()), (Some(after(900)), None));
        corner.expand = Some(after(600));
        assert_eq!(corner.wait(), Some(after(600)));
        // Gone and come again, it asks once more.
        corner.leave();
        corner.mouse(point(px(150.), px(110.)), over(true), after(1000));
        assert_eq!(corner.ask(), Some(5));
        // The words come at once in a bubble and wait a little before they go;
        // in another row there are others.
        let mut corner = Corner::default();
        assert!(!corner.speak(Some((5, false)), after(0)) && corner.spoken().is_none());
        assert!(corner.speak(Some((5, true)), after(0)) && corner.spoken() == Some(5));
        corner.speak(Some((5, false)), after(100));
        assert!(!corner.tick(after(399)) && corner.tick(after(400)) && corner.spoken().is_none());
        corner.speak(Some((5, true)), after(500));
        assert!(corner.speak(Some((6, true)), after(510)) && corner.spoken() == Some(6));
        assert!(corner.speak(None, after(520)) && corner.spoken().is_none() && corner.next().is_none());
        // They end 25 beside the bubble less half of their width, 2 above its top.
        assert_eq!(worded(body, 60.).center(), point(px(265.), px(98.)));
        // Seven of them: six more of 28 and the ends, of which 100 are seen.
        assert_eq!((added(1), added(3), added(7)), ((0., 0.), (60., 60.), (100., 172.)));
    }
}
