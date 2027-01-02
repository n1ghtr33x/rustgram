//! The panel under a video in the viewer: playing, the place in the film,
//! loudness, speed and the whole screen (media_view_playback_controls of
//! Telegram Desktop), and playing faster while a key or the mouse is held.

use crate::{
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    media::player::State,
    media::viewer::{FADE, Fade, PANEL, SKIP, Viewer},
    media::viewer_menu::{EDGE, ENTRY, Shown, menu_box},
    media::viewer_quality,
    messages::rich::{Entity, Kind, Link},
    telegram::model,
    ui::{Rustgram, measure},
};
use gpui::{
    AnyElement, App, Bounds, ContentMask, Context, Div, FontWeight, HitboxBehavior, Hsla,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, PathBuilder, Pixels, Rgba, Stateful,
    Window, canvas, div, fill, point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell},
    rc::Rc,
    time::Instant,
};

thread_local! {
    /// How loud and how fast films are, for every account as in Telegram
    /// Desktop (videoVolume and videoPlaybackSpeed)
    static VOLUME: Cell<f32> = const { Cell::new(1.) };
    /// The loudness to come back to from silence
    static LOUD: Cell<f32> = const { Cell::new(1.) };
    static SPEED: Cell<f32> = const { Cell::new(1.) };
}

pub fn volume() -> f64 {
    VOLUME.get() as f64
}

pub fn speed() -> f64 {
    SPEED.get() as f64
}

/// The lines of `layout.txt` about films
pub(super) fn lines() -> String {
    let line = |name: &str, value: f32| match value == 1. {
        true => String::new(),
        false => format!("{name} = {value:.2}\n"),
    };
    line("film_volume", VOLUME.get()) + &line("film_speed", SPEED.get()) + &viewer_quality::line()
}

/// Takes one of those lines. Returns whether it was one.
pub(super) fn read(name: &str, value: &str) -> bool {
    if name == "film_quality" {
        viewer_quality::read(value);
        return true;
    }
    let (place, least, most) = match name {
        "film_volume" => (&VOLUME, 0., 1.),
        "film_speed" => (&SPEED, SLOWEST, FASTEST),
        _ => return false,
    };
    if let Some(value) = value.parse().ok().filter(|value: &f32| (least..=most).contains(value)) {
        place.set(value);
        if name == "film_volume" && value > 0. {
            LOUD.set(value);
        }
    }
    true
}

/// kSpeedMin and kSpeedMax
const SLOWEST: f32 = 0.5;
const FASTEST: f32 = 2.5;
/// mediaviewSpeedBoostHoldDelay, Showing and Hiding, and how far the mouse goes for one more
const HOLD: u64 = 200;
const BOOST: [u64; 2] = [150, 200];
const PER_UNIT: f32 = 300.;
/// The speeds of the menu and what they are called (FillSpeedMenu)
const SPEEDS: [(f32, &str, &str); 6] = [
    (0.5, "player_speed_05", "lng_voice_speed_slow"),
    (1.0, "player_speed_10", "lng_voice_speed_normal"),
    (1.2, "player_speed_12", "lng_voice_speed_medium"),
    (1.5, "player_speed_15", "lng_voice_speed_fast"),
    (1.7, "player_speed_17", "lng_voice_speed_very_fast"),
    (2.0, "player_speed_20", "lng_voice_speed_super_fast"),
];

/// mediaviewTimestampLabelHeight: what the name of a chapter adds to the panel
const NAMED: f32 = 10.;
/// mediaviewChapterShowing, Shown and Hiding
const CHAPTER: [f32; 3] = [200., 1500., 400.];
/// mediaviewChapterArrowSlide, Pause and Fade
const ARROW: [f32; 3] = [350., 1500., 300.];

/// What is open on the panel of a film.
#[derive(Clone, Default)]
pub(super) struct Film {
    /// The menu of speeds
    pub speeds: Option<Shown>,
    /// A slider is held
    pub sliding: bool,
    /// The chapter that was gone to: its name, which way and when
    chapter: Option<(String, isize, Instant)>,
    /// The chapter whose name is under the line, the one before it, and since when
    said: Cell<(Option<usize>, Option<usize>, Option<Instant>)>,
    /// When a picture of the film that stands was stepped to last
    pub stepped: Option<Instant>,
}

/// A moment of a film that its caption names: where it is in the film, from
/// 0 to 1, and what the line that begins with it says (refreshTimestampDividers).
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Chapter {
    pub part: f32,
    pub label: String,
}

fn chapters(text: &str, entities: &[Entity], seconds: i32) -> Vec<Chapter> {
    let chapter = |entity: &Entity| {
        let Kind::Link(Link::Time(at)) = entity.kind else { return None };
        if seconds <= 0 || !(0..=seconds).contains(&at) {
            return None;
        }
        let before = text.get(..entity.range.start)?;
        let line = text.get(entity.range.end..)?.lines().next().unwrap_or_default().trim();
        let label = match before.is_empty() || before.ends_with('\n') {
            true => line.strip_prefix('-').unwrap_or(line).trim(),
            false => "",
        };
        Some(Chapter { part: at as f32 / seconds as f32, label: label.into() })
    };
    let mut found: Vec<Chapter> = entities.iter().filter_map(chapter).collect();
    found.sort_by(|a, b| a.part.total_cmp(&b.part));
    found
}

/// Playing faster while the space bar or the mouse is held (startSpeedBoost).
#[derive(Clone, Copy)]
pub(super) struct Boost {
    number: u64,
    /// Held, but not long enough yet
    waits: bool,
    active: bool,
    /// Where the mouse is, if it is the mouse that holds
    mouse: Option<f32>,
    speed: f32,
    seen: Fade,
    since: Instant,
}

impl Default for Boost {
    fn default() -> Self {
        let (seen, since) = (Fade::at(0.), Instant::now());
        Self { number: 0, waits: false, active: false, mouse: None, speed: 2., seen, since }
    }
}

/// A speed as the slider of the menu gives it: in tenths.
fn speed_at(part: f32) -> f32 {
    ((part * (FASTEST - SLOWEST) + SLOWEST) * 10.).round() / 10.
}

/// What the button of speeds says beside its wheel: `1.5`, `2X`, nothing at the usual speed.
fn badge(speed: f32) -> Option<String> {
    let tenths = (speed * 10.).round() as i32;
    match (tenths, tenths % 10) {
        (10, _) => None,
        (_, 0) => Some(format!("{}X", tenths / 10)),
        _ => Some(format!("{}", tenths as f32 / 10.)),
    }
}

/// How a slider looks: the played part, the same under the mouse, the rest,
/// what has been received of it and up to where, the width of the line and of
/// the mark, and whether the mark is always there.
#[derive(Clone, Copy)]
pub(super) struct Look {
    pub active: Hsla,
    pub over: Hsla,
    pub rest: Hsla,
    pub got: (f32, Hsla),
    pub line: f32,
    pub mark: f32,
    pub always: bool,
    pub seen: f32,
}

/// What a slider remembers between two pictures of it.
#[derive(Clone, Copy)]
struct Slide {
    pressed: bool,
    hovered: bool,
    over: Fade,
    value: f32,
}

fn between(a: Hsla, b: Hsla, t: f32) -> Hsla {
    let (a, b) = (Rgba::from(a), Rgba::from(b));
    let mix = |a: f32, b: f32| a + (b - a) * t;
    Rgba { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: mix(a.a, b.a) }.into()
}

/// A line with a mark that is pressed or dragged to a part of its length
/// (MediaSlider). The line is cut at the `gaps`, which are parts of its
/// length. `change` hears every new part, and whether it is the last one.
pub(super) fn slider(
    id: &'static str,
    value: f32,
    look: Look,
    gaps: Vec<f32>,
    change: impl Fn(f32, bool, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let change = Rc::new(change);
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |bounds, hitbox, window, _| {
            let state: Rc<RefCell<Slide>> = window.with_global_id(id.into(), |id, window| {
                window.with_element_state(id, |state: Option<Rc<RefCell<Slide>>>, _| {
                    let state = state.unwrap_or_else(|| {
                        let slide = Slide { pressed: false, hovered: false, over: Fade::at(0.), value };
                        Rc::new(RefCell::new(slide))
                    });
                    (state.clone(), state)
                })
            });
            let length = bounds.size.width.as_f32();
            // The mark that is always there stays inside the line.
            let (start, room) = if look.always { (look.mark / 2., length - look.mark) } else { (0., length) };
            let part = move |x: Pixels| (((x - bounds.left()).as_f32() - start) / room.max(1.)).clamp(0., 1.);
            let (shown, over) = {
                let mut slide = state.borrow_mut();
                let on = slide.pressed || hitbox.is_hovered(window);
                slide.over.go(if on { 1. } else { 0. }, FADE);
                if slide.over.moving() {
                    window.request_animation_frame();
                }
                (if slide.pressed { slide.value } else { value.clamp(0., 1.) }, slide.over.now())
            };
            let active = between(look.active, look.over, over).opacity(look.seen);
            let middle = bounds.center().y;
            let mid = (start + shown * room).round();
            let line = |from: f32, to: f32| {
                let origin = point(bounds.left() + px(from), middle - px(look.line / 2.));
                Bounds::new(origin, size(px(to - from), px(look.line)))
            };
            let round = px(look.line / 2.);
            // Each part is cut straight where the other one begins.
            let cut = |from: f32, to: f32, color: Hsla, window: &mut Window| {
                let mask = ContentMask { bounds: line(from, to) };
                window.with_content_mask(Some(mask), |window| {
                    let whole = line((from - look.line).max(0.), (to + look.line).min(length));
                    window.paint_quad(fill(whole, color).corner_radii(round));
                });
            };
            // mediaviewPlaybackTimestamp: two points are left out at each gap.
            let mut edges: Vec<f32> = gaps.iter().map(|gap| (gap * length).round()).collect();
            edges.push(length + 1.);
            let part_of = |from: f32, to: f32, color: Hsla, window: &mut Window| {
                let mut start = from;
                for edge in &edges {
                    let end = to.min(edge - 1.);
                    if end > start {
                        cut(start, end, color, window);
                    }
                    start = start.max(edge + 1.);
                }
            };
            part_of(0., mid, active, window);
            let got = (look.got.0 * length).round().max(mid);
            part_of(mid, got, look.got.1.opacity(look.seen), window);
            part_of(got, length, look.rest.opacity(look.seen), window);
            let wide = look.mark * if look.always { 1. } else { over };
            if wide >= 1. {
                let origin = point(bounds.left() + px(mid - wide / 2.), middle - px(wide / 2.));
                let mark = Bounds::new(origin, size(px(wide), px(wide)));
                window.paint_quad(fill(mark, active).corner_radii(px(wide / 2.)));
            }
            window.set_cursor_style(gpui::CursorStyle::PointingHand, &hitbox);
            window.on_mouse_event({
                let (state, change, hitbox) = (state.clone(), change.clone(), hitbox.clone());
                move |event: &MouseDownEvent, phase, window, cx| {
                    if phase.bubble() && event.button == MouseButton::Left && hitbox.is_hovered(window) {
                        cx.stop_propagation();
                        let value = part(event.position.x);
                        let held = Slide { pressed: true, value, ..*state.borrow() };
                        state.replace(held);
                        change(value, false, window, cx);
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event({
                let (state, change) = (state.clone(), change.clone());
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.capture() {
                        return;
                    }
                    let pressed = state.borrow().pressed;
                    if pressed {
                        // The button may have been released outside the window.
                        let held = event.pressed_button == Some(MouseButton::Left);
                        let value = if held { part(event.position.x) } else { state.borrow().value };
                        let moved = Slide { pressed: held, value, ..*state.borrow() };
                        state.replace(moved);
                        change(value, !held, window, cx);
                        window.refresh();
                    } else if hitbox.is_hovered(window) != state.borrow().hovered {
                        let hovered = hitbox.is_hovered(window);
                        state.borrow_mut().hovered = hovered;
                        window.refresh();
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, window, cx| {
                if phase.capture() && event.button == MouseButton::Left && state.borrow().pressed {
                    let value = part(event.position.x);
                    let free = Slide { pressed: false, value, ..*state.borrow() };
                    state.replace(free);
                    change(value, true, window, cx);
                    window.refresh();
                }
            });
        },
    )
    .size_full()
}

impl Rustgram {
    /// The space bar or the mouse went down on a video: held for a while, it
    /// plays faster. `mouse` is where the mouse is, if it is the mouse.
    pub(super) fn viewer_hold(&mut self, mouse: Option<f32>, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        if viewer.boost.active {
            return;
        }
        let number = viewer.boost.number + 1;
        viewer.boost = Boost { number, waits: true, mouse, ..viewer.boost };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(anim::span(HOLD)).await;
            let _ = this.update(cx, |this, cx| {
                let Some(viewer) = &mut this.viewer else { return };
                let playing = this.playing.borrow();
                let player = playing.as_ref().filter(|player| player.track.film);
                let boost = &mut viewer.boost;
                if let Some(player) = player.filter(|_| boost.waits && boost.number == number) {
                    (boost.waits, boost.active, boost.speed) = (false, true, 2.);
                    boost.since = Instant::now();
                    boost.seen.go(1., BOOST[0]);
                    player.rate(2.);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The key or the mouse went up. Returns whether it was a short press,
    /// which is for the one who asked; a long one ends here.
    pub(super) fn viewer_let_go(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(viewer) = &mut self.viewer else { return false };
        let boost = &mut viewer.boost;
        if std::mem::take(&mut boost.waits) {
            boost.number += 1;
            return true;
        }
        if std::mem::take(&mut boost.active) {
            boost.mouse = None;
            boost.seen.go(0., BOOST[1]);
            if let Some(player) = self.playing.borrow().as_ref().filter(|player| player.track.film) {
                player.rate(speed());
            }
            cx.notify();
        }
        false
    }

    /// The mouse that holds a video moved: to the right it plays faster still.
    pub(super) fn viewer_boost_drag(&mut self, x: f32, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        let boost = &mut viewer.boost;
        // Without it the key holds, or nothing.
        let Some(from) = boost.mouse else { return };
        boost.mouse = Some(x);
        if !boost.active {
            return;
        }
        let speed = (boost.speed + (x - from) / PER_UNIT).clamp(SLOWEST, FASTEST);
        if speed != boost.speed {
            boost.speed = speed;
            if let Some(player) = self.playing.borrow().as_ref().filter(|player| player.track.film) {
                player.rate(speed as f64);
            }
            cx.notify();
        }
    }

    /// The sign at the top that a film plays faster, with its speed.
    pub(super) fn viewer_boost_sign(&self, viewer: &Viewer, window: &Window) -> Option<Div> {
        let boost = viewer.boost;
        let seen = boost.seen.now();
        if seen <= 0. {
            return None;
        }
        window.request_animation_frame();
        // The arrows light up one after the other, sooner at a higher speed.
        let phase = boost.since.elapsed().as_secs_f32() * 1.5 * boost.speed.min(4.);
        let color = c("mediaviewSaveMsgFg");
        let arrows = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                // mediaviewSpeedBoostArrowWidth 7, Height 9, a step of 7
                for i in 0..2 {
                    let pulse = ((phase + i as f32 * 0.17) * std::f32::consts::PI).sin() / 2. + 0.5;
                    let left = bounds.left() + px(i as f32 * 7.);
                    let mut path = PathBuilder::fill();
                    path.move_to(point(left, bounds.top()));
                    path.line_to(point(left + px(7.), bounds.center().y));
                    path.line_to(point(left, bounds.bottom()));
                    path.close();
                    if let Ok(path) = path.build() {
                        window.paint_path(path, color.opacity(seen * (0.2 + 0.75 * pulse)));
                    }
                }
            },
        )
        .w(px(14.))
        .h(px(9.));
        let line = div().absolute().left_0().right_0().top(px(12.)).flex().justify_center(); // mediaviewSpeedBoostTop
        Some(
            line.child(
                div()
                    .px(px(12.)) // mediaviewSpeedBoostPadding
                    .py(px(6.))
                    .rounded(px(9.))
                    .bg(c("mediaviewSaveMsgBg"))
                    .text_color(color)
                    .text_size(px(16.)) // mediaviewSpeedBoostFont
                    .font_weight(FontWeight::SEMIBOLD)
                    .opacity(seen)
                    .flex()
                    .items_center()
                    .gap(px(8.)) // mediaviewSpeedBoostTextRight
                    .child(format!("{:.1}\u{d7}", boost.speed))
                    .child(arrows),
            ),
        )
    }

    /// The chapters of the film that is shown, as its caption names them.
    fn viewer_chapters(&self, viewer: &Viewer) -> Vec<Chapter> {
        let shot = viewer.shot();
        let Some(clip) = shot.media.clip else { return Vec::new() };
        let entities = self.shot_message(shot).map(|message| &message.entities[..]);
        chapters(&shot.caption, entities.unwrap_or_default(), clip.seconds)
    }

    /// How tall the panel of the shown film is: the names of chapters make it taller.
    pub(super) fn viewer_panel_tall(&self, viewer: &Viewer) -> f32 {
        let named = self.viewer_chapters(viewer).iter().any(|chapter| !chapter.label.is_empty());
        PANEL.1 + if named { NAMED } else { 0. }
    }

    /// Goes to the next chapter of the film, or to the one before; the keys
    /// for it are Alt with the arrows. Returns whether the film has chapters:
    /// without them the keys leaf as the arrows do.
    pub(super) fn viewer_chapter(&mut self, step: isize, cx: &mut Context<Self>) -> bool {
        let Some(viewer) = &self.viewer else { return false };
        let chapters = self.viewer_chapters(viewer);
        let playing = self.playing.borrow();
        let film = playing.as_ref().filter(|p| viewer.shows(p.track.chat, p.track.message));
        let Some(player) = film.filter(|_| chapters.iter().any(|chapter| !chapter.label.is_empty()))
        else {
            return false;
        };
        // kEps of the panel
        let (now, near) = (player.progress(), 1e-4);
        let to = match step > 0 {
            true => chapters.iter().find(|chapter| chapter.part > now + near),
            false => chapters.iter().rev().find(|chapter| chapter.part < now - near),
        };
        match to {
            Some(chapter) => player.seek(chapter.part as f64),
            // Before the first one the film begins.
            None if step < 0 => player.seek(0.),
            None => return true,
        }
        let shown = to.filter(|chapter| !chapter.label.is_empty()).map(|c| (c.label.clone(), step, Instant::now()));
        drop(playing);
        if let (Some(viewer), Some(shown)) = (&mut self.viewer, shown) {
            viewer.film.chapter = Some(shown);
        }
        self.viewer_wake(cx);
        true
    }

    /// The name of the chapter that was gone to, in the middle of the window,
    /// with an arrow that slides the way it went (showChapterIndicator).
    pub(super) fn viewer_chapter_sign(&self, viewer: &Viewer, window: &Window) -> Option<Div> {
        let (label, step, since) = viewer.film.chapter.as_ref()?;
        let passed = since.elapsed().as_secs_f32() / anim::span(1).as_secs_f32();
        let [showing, shown, hiding] = CHAPTER;
        let seen = match passed {
            passed if passed < showing => passed / showing,
            passed if passed < showing + shown => 1.,
            passed => 1. - (passed - showing - shown) / hiding,
        };
        if seen <= 0. {
            return None;
        }
        window.request_animation_frame();
        let [slide, pause, fade] = ARROW;
        let slid = (passed / slide).min(1.);
        let left = slide + pause + fade - passed;
        let arrow_seen = if left > fade { slid } else { (left / fade).max(0.) };
        let (color, forward) = (c("mediaviewSaveMsgFg"), *step > 0);
        let arrow = canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                // mediaviewChapterArrowWidth and Size, gone by mediaviewChapterArrowShift at most
                let (shift, way) = (px(16. * slid), if forward { 1. } else { -1. });
                let back = if forward { bounds.left() + shift } else { bounds.right() - shift };
                let middle = bounds.center().y;
                let mut path = PathBuilder::stroke(px(1.5));
                path.move_to(point(back, middle - px(5.)));
                path.line_to(point(back + px(6. * way), middle));
                path.line_to(point(back, middle + px(5.)));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color.opacity(seen * arrow_seen));
                }
            },
        )
        .w(px(6.))
        .h(px(10.));
        // The arrow has its room on both sides, its width and mediaviewChapterArrowGap:
        // it begins at the text and slides away from it.
        let room = || div().w(px(6. + 12.)).flex().items_center();
        let mut arrow = Some(arrow);
        let line = div().absolute().inset_0().flex().items_center().justify_center();
        Some(
            line.child(
                div()
                    .px(px(20.)) // mediaviewChapterPadding
                    .py(px(12.))
                    .rounded(px(9.))
                    .bg(c("mediaviewSaveMsgBg"))
                    .text_color(color)
                    .text_size(px(15.)) // mediaviewChapterFont
                    .font_weight(FontWeight::SEMIBOLD)
                    .opacity(seen)
                    .flex()
                    .items_center()
                    .child(room().justify_end().children(arrow.take_if(|_| !forward)))
                    .child(emoji::text(label))
                    .child(room().children(arrow)),
            ),
        )
    }

    /// Sets how loud films are; `done` when the slider was let go.
    pub fn viewer_volume(&mut self, volume: f32, done: bool, cx: &mut Context<Self>) {
        VOLUME.set(volume);
        if done {
            LOUD.set(if volume > 0. { volume } else { LOUD.get() });
            self.media_settings_save(cx);
        }
        if let Some(player) = self.playing.borrow().as_ref().filter(|player| player.track.film) {
            player.volume(volume as f64);
        }
        self.viewer_slid(done, cx);
    }

    /// Silences films, or brings back how loud they were.
    pub(super) fn viewer_silence(&mut self, cx: &mut Context<Self>) {
        self.viewer_volume(if VOLUME.get() <= 0. { LOUD.get() } else { 0. }, true, cx);
    }

    fn viewer_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        SPEED.set(speed);
        self.media_settings_save(cx);
        if let Some(player) = self.playing.borrow().as_ref().filter(|player| player.track.film) {
            player.rate(speed as f64);
        }
        cx.notify();
    }

    /// A slider is held or was let go: the panel stays while it is held.
    fn viewer_slid(&mut self, done: bool, cx: &mut Context<Self>) {
        if let Some(viewer) = &mut self.viewer {
            viewer.film.sliding = !done;
        }
        self.viewer_wake(cx);
    }

    /// The mouse came to the button of speeds or left it: its menu opens, and
    /// goes unless the mouse has gone over to it (otherEnter, otherLeave).
    fn viewer_speeds_hover(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(viewer) = &mut self.viewer else { return };
        let speeds = &mut viewer.film.speeds;
        match speeds.as_mut().filter(|menu| menu.is_open()) {
            None if on => *speeds = Some(Shown::open(Default::default(), true)),
            Some(menu) if !on && !menu.inside() => menu.close(),
            _ => {}
        }
        cx.notify();
    }

    /// The panel under a video, `top` from the top of the window.
    pub(super) fn viewer_panel(
        &self,
        viewer: &Viewer,
        state: Option<(State, f32)>,
        top: f32,
        vw: f32,
        scale: f32,
        cx: &Context<Self>,
    ) -> Option<Stateful<Div>> {
        // It only goes away from a film that has the whole screen.
        let seen = if viewer.full { viewer.panel.now() } else { 1. };
        if seen <= 0. {
            return None;
        }
        let width = PANEL.0.min(vw - 2. * SKIP);
        let seconds = viewer.shot().media.clip.map_or(0, |clip| clip.seconds);
        let (position, total, paused, progress) = match &state {
            Some((state, progress)) => (
                state.position as i32,
                if state.duration > 0. { state.duration as i32 } else { seconds },
                state.paused || state.ended,
                *progress,
            ),
            None => (0, seconds, true, 0.),
        };
        // IconButton of mediaviewControlsButton: lighter under the mouse.
        let knob = |id: &'static str, name: &'static str, side: f32| {
            div()
                .id(id)
                .group(id)
                .absolute()
                .size(px(side))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(anim::ripple("ripple", Some(side / 2.)))
                .child(icon(name, c("mediaviewPlaybackIconFg"), scale).absolute().opacity(seen))
                .child(
                    icon(name, c("mediaviewPlaybackIconFgOver"), scale)
                        .absolute()
                        .opacity(0.)
                        .group_hover(id, move |s| s.opacity(seen)),
                )
        };
        let loud = VOLUME.get();
        let sound = match loud {
            loud if loud <= 0. => "player_player_volume_off",
            loud if loud < 0.5 => "player_player_volume_small",
            _ => "player_player_volume_on",
        };
        let line = Look {
            active: c("mediaviewPlaybackActive"),
            over: c("mediaviewPlaybackActiveOver"),
            rest: c("mediaviewPlaybackInactive"),
            got: (0., c("mediaviewPlaybackInactiveOver")),
            line: 3., // mediaviewPlayback
            mark: 12.,
            always: false,
            seen,
        };
        let view = cx.weak_entity();
        let volume = slider("volume", loud, line, Vec::new(), {
            let view = view.clone();
            move |part, done, _, cx| {
                let _ = view.update(cx, |this, cx| this.viewer_volume(part, done, cx));
            }
        });
        let chapters = self.viewer_chapters(viewer);
        let gaps = chapters.iter().map(|chapter| chapter.part).filter(|part| *part > 0.).collect();
        let named = chapters.iter().any(|chapter| !chapter.label.is_empty());
        let chapter = chapters.iter().rposition(|chapter| chapter.part <= progress);
        let (mut said, mut before, mut since) = viewer.film.said.get();
        if said != chapter {
            (before, said, since) = (said, chapter, Some(Instant::now()));
            viewer.film.said.set((said, before, since));
        }
        // CrossFadeLabel: the names pass by each other, the way that the film goes.
        let shift = since.map_or(1., |since| anim::ease_out_circ(anim::progress(since, 200)));
        let way = if said > before { 16. } else { -16. };
        let names = [(before, 1. - shift, way * shift), (said, shift, -way * (1. - shift))].map(|(at, shown, dx)| {
            let label = at.and_then(|at| chapters.get(at)).filter(|_| shown > 0.)?.label.clone();
            Some((label, shown, dx))
        });
        // Up to where the film is here (receivedTill)
        let received = state.as_ref().map_or(0., |(state, _)| state.received.unwrap_or(1.));
        let seek = slider("seek", progress, Look { got: (received, line.got.1), ..line }, gaps, {
            let playing = self.playing.clone();
            let (chat, message) = (viewer.shot().chat, viewer.shot().message);
            move |part, done, _, cx| {
                // Something else may be playing while this film is still coming.
                if let Some(player) = playing.borrow().as_ref().filter(|p| p.plays(chat, message)) {
                    player.seek(part as f64);
                }
                let _ = view.update(cx, |this, cx| this.viewer_slid(done, cx));
            }
        });
        let label = || {
            // mediaviewPlayProgressLabel
            div()
                .flex_none()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("mediaviewPlaybackProgressFg").opacity(seen))
        };
        let fast = SPEED.get();
        let turned = viewer.film.speeds.as_ref().is_some_and(Shown::is_open);
        let panel = div()
            .id("controls")
            .absolute()
            .left(px(((vw - width) / 2.).floor()))
            .top(px(top))
            .w(px(width))
            .h(px(PANEL.1 + if named { NAMED } else { 0. }))
            .rounded(px(9.)) // mediaviewControllerRadius
            .bg(c("mediaviewSaveMsgBg").opacity(seen))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                // mediaviewVolumeToggle
                knob("sound", sound, 32.)
                    .left(px(6.))
                    .top(px(6.))
                    .on_click(cx.listener(|this, _, _, cx| this.viewer_silence(cx))),
            )
            .child(
                // mediaviewVolumeWidth, in the middle of the height of its button
                div().absolute().left(px(6. + 32. + 3.)).top(px(6. + 10.)).w(px(75.)).h(px(12.)).child(volume),
            )
            .child(
                // mediaviewPlayButton
                knob("play", if paused { "player_player_play_big" } else { "player_player_pause_big" }, 40.)
                    .left(px(((width - 40.) / 2.).floor()))
                    .top(px(2.))
                    .on_click(cx.listener(|this, _, _, cx| this.viewer_play(cx))),
            )
            .child(
                // mediaviewSpeedButton
                knob("speed", "player_player_settings", 32.)
                    .left(px(width - 8. - 32.))
                    .top(px(6.))
                    .when(turned, |el| el.bg(c("mediaviewPlaybackIconRipple").opacity(seen)).rounded(px(16.)))
                    .children(badge(fast).map(|text| {
                        // What stands on the badge is cut out of it.
                        div()
                            .absolute()
                            .left_0()
                            .top(px(2.))
                            .px(px(2.))
                            .rounded(px(3.))
                            .bg(c("mediaviewPlaybackIconFg").opacity(seen))
                            .text_color(c("mediaviewPlaybackInactive").opacity(seen))
                            .text_size(px(8.))
                            .line_height(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .child(text)
                    }))
                    .on_hover(cx.listener(|this, on: &bool, _, cx| this.viewer_speeds_hover(*on, cx)))
                    // A click shows the menu as well: in the viewer the button
                    // never switches the speed itself (SpeedController, showMenu).
                    .on_click(cx.listener(|this, _, _, cx| this.viewer_speeds_hover(true, cx))),
            )
            .child(
                // mediaviewPipButton
                knob("pip", "player_player_pip", 32.)
                    .left(px(width - 8. - 32. - 4. - 32.))
                    .top(px(6.))
                    .on_click(cx.listener(|this, _, window, cx| this.pip_from_viewer(window, cx))),
            )
            .child(
                // mediaviewFullScreenButton
                knob("fullscreen", if viewer.full { "player_player_minimize" } else { "player_player_fullscreen" }, 32.)
                    .left(px(width - 8. - 32. - 2. * (4. + 32.)))
                    .top(px(6.))
                    .on_click(cx.listener(|this, _, window, cx| this.viewer_full(window, cx))),
            )
            .child(
                // The times at mediaviewPlayProgressTop, the line at mediaviewPlaybackTop between them
                div()
                    .absolute()
                    .left(px(14.))
                    .right(px(14.))
                    .top(px(46.))
                    .flex()
                    .items_start()
                    .gap(px(10.)) // mediaviewPlayProgressSkip
                    .child(label().child(model::duration(position)))
                    .child(
                        div().relative().flex_1().mt(px(3.)).h(px(12.)).child(seek).when(named, |el| {
                            el.children(names.into_iter().flatten().map(|(label, shown, dx)| {
                                // mediaviewTimestampLabel at mediaviewTimestampLabelTop
                                let line = div().absolute().left(px(dx)).right(px(-dx)).top(px(63. - 49.)).h(px(16.));
                                line.flex()
                                    .justify_center()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(c("mediaviewPlaybackProgressFg").opacity(seen * shown))
                                    .child(div().min_w_0().truncate().child(emoji::text(&label)))
                            }))
                            .children((shift < 1.).then(anim::awake))
                        }),
                    )
                    .child(label().child(format!("\u{2212}{}", model::duration(total - position)))),
            );
        Some(panel)
    }

    /// The menu of speeds above their button.
    pub(super) fn viewer_speeds(
        &self,
        viewer: &Viewer,
        vw: f32,
        panel_top: f32,
        scale: f32,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<AnyElement> {
        let shown = viewer.film.speeds.as_ref().filter(|shown| !shown.gone())?;
        let now = SPEED.get();
        let shot = viewer.shot();
        let here = shot.media.clip.is_some_and(|clip| self.files.contains_key(&clip.file));
        let side = shot.media.width.min(shot.media.height) as i32;
        let sent = shot.media.clip.is_some_and(|clip| {
            let plays = self.playing.borrow().as_ref().is_some_and(|player| player.track.file == clip.file);
            plays && viewer.more.qualities.iter().all(|quality| quality.file != clip.file)
        });
        let sizes = viewer_quality::entries(&viewer.more.qualities, side, here, sent);
        let widest = SPEEDS
            .iter()
            .map(|(_, _, key)| t(key))
            .chain(sizes.iter().map(|size| size.name.as_str()))
            .map(|text| measure(text, 4000., FontWeight::NORMAL, window).0)
            .fold(0f32, f32::max);
        // itemPadding of mediaviewSpeedMenuInner; the slider needs sliderPadding and sliderWidth
        let width = (54. + widest.ceil() + 54.).max(50. + 122. + 12.).clamp(156., 300.);
        let tall = ENTRY + 14. + ENTRY * SPEEDS.len() as f32;
        let tall = if sizes.is_empty() { tall } else { tall + 14. + ENTRY * sizes.len() as f32 };
        // A low window has room for a part of it.
        let bottom = panel_top + 6. - 31.;
        let height = (2. * EDGE + tall).min((bottom - EDGE).max(100.));
        let view = cx.weak_entity();
        let look = Look {
            active: c("mediaviewTextLinkFg"),
            over: c("mediaviewTextLinkFg"),
            rest: c("mediaviewMenuBgOver"),
            got: (0., c("mediaviewMenuBgOver")),
            line: 6.,
            mark: 6.,
            always: true,
            seen: 1.,
        };
        let part = (now - SLOWEST) / (FASTEST - SLOWEST);
        let slide = slider("speed-slider", part, look, Vec::new(), move |part, done, _, cx| {
            // It is taken when the slider is let go.
            if done {
                let _ = view.update(cx, |this, cx| this.viewer_speed(speed_at(part), cx));
            }
        });
        let slider_row = div()
            .relative()
            .h(px(ENTRY))
            .child(
                // sliderStyle, in the middle of what sliderPadding leaves on the left
                div()
                    .absolute()
                    .left_0()
                    .top(px(7.))
                    .w(px(50.))
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(format!("{now:.1}x")),
            )
            .child(div().absolute().left(px(50.)).right(px(12.)).top(px(8.)).bottom(px(8.)).child(slide));
        // mediaviewWideMenuSeparator
        let separator = || div().flex_none().my(px(4.)).h(px(6.)).bg(c("groupCallMenuBgOver"));
        let speeds = SPEEDS.into_iter().map(|(speed, name, key)| {
            let chosen = (speed - now).abs() < 0.01;
            let color = if chosen { c("mediaviewTextLinkFg") } else { c("mediaviewMenuFg") };
            div()
                .id(name)
                .relative()
                .h(px(ENTRY))
                .pl(px(54.))
                .pt(px(7.))
                .child(anim::ripple("ripple", None))
                .child(icon(name, color, scale).absolute().left(px(15.)).top(px(5.)))
                .child(t(key))
                .when(chosen, |el| {
                    // activeCheckSkip
                    let check = icon("player_player_check", color, scale).absolute().right(px(8.)).top(px(5.));
                    el.text_color(color).child(check)
                })
                .when(!chosen, |el| {
                    el.cursor_pointer().hover(|s| s.bg(c("groupCallMenuBgOver"))).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.viewer_speed(speed, cx);
                            this.viewer_close_menus(cx);
                        },
                    ))
                })
        });
        // They are called by their sizes, without pictures (qualityMenu).
        let qualities = sizes.iter().map(|size| {
            let (chosen, wanted) = (size.chosen, size.side);
            let color = if chosen { c("mediaviewTextLinkFg") } else { c("mediaviewMenuFg") };
            div()
                .id(("quality", wanted as u64))
                .relative()
                .h(px(ENTRY))
                .pl(px(17.))
                .pr(px(if chosen { 40. } else { 17. }))
                .pt(px(7.))
                .text_color(color)
                .child(anim::ripple("ripple", None))
                .child(size.name.clone())
                .children((!size.beside.is_empty()).then(|| {
                    let beside = div().absolute().right(px(40.)).top(px(7.)).child(size.beside.clone());
                    beside.text_color(c("mediaviewMenuFg").opacity(0.6))
                }))
                .when(chosen, |el| {
                    el.child(icon("player_player_check", color, scale).absolute().right(px(8.)).top(px(5.)))
                })
                .when(!chosen, |el| {
                    el.cursor_pointer().hover(|s| s.bg(c("groupCallMenuBgOver"))).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.viewer_quality(wanted, cx);
                            this.viewer_close_menus(cx);
                        },
                    ))
                })
        });
        let qualities: Vec<_> = qualities.collect();
        let rows = div().child(slider_row).child(separator()).children(speeds);
        let rows = rows.when(!qualities.is_empty(), |el| el.child(separator()).children(qualities));
        let content = div().child(div().id("speeds-rows").size_full().overflow_y_scroll().child(rows));
        // menuPosition of mediaviewSpeedButton: its right edge 2 inside that of
        // the button, its bottom 31 above the top of the button
        let panel = PANEL.0.min(vw - 2. * SKIP);
        let corner = (((vw - panel) / 2.).floor() + panel - 8. - 2., bottom);
        let menu = menu_box(shown, corner, (width, height), (true, true), content);
        Some(self.viewer_hanging(menu, true, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_of_speeds_gives_tenths_between_the_ends() {
        assert_eq!((speed_at(0.), speed_at(1.)), (0.5, 2.5));
        assert_eq!(speed_at(0.25), 1.);
        assert_eq!(speed_at(0.26), 1.);
        assert_eq!(speed_at(0.74), 2.);
    }

    #[test]
    fn chapters_are_the_moments_that_begin_the_lines_of_a_caption() {
        let text = "0:00 Начало\n1:00 - Горы\nсм. 2:00 там\n9:00 мимо";
        let at = |part: &str, seconds| {
            let start = text.find(part).unwrap();
            Entity { range: start..start + part.len(), kind: Kind::Link(Link::Time(seconds)) }
        };
        // In any order; the last one is after the end of the film.
        let entities = [at("1:00", 60), at("0:00", 0), at("2:00", 120), at("9:00", 540)];
        let found = chapters(text, &entities, 240);
        let labels: Vec<&str> = found.iter().map(|chapter| chapter.label.as_str()).collect();
        assert_eq!(labels, ["Начало", "Горы", ""]);
        assert_eq!(found[1].part, 0.25);
        assert!(chapters(text, &entities, 0).is_empty());
    }

    #[test]
    fn the_button_names_every_speed_but_the_usual_one() {
        assert_eq!(badge(1.), None);
        assert_eq!(badge(2.).as_deref(), Some("2X"));
        assert_eq!(badge(1.5).as_deref(), Some("1.5"));
        assert_eq!(badge(0.5).as_deref(), Some("0.5"));
    }
}
