//! The panel under a video in the viewer: playing, the place in the film,
//! loudness, speed and the whole screen (media_view_playback_controls of
//! Telegram Desktop), and playing faster while a key or the mouse is held.

use crate::{
    kit::anim,
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    media::player::State,
    media::viewer::{FADE, Fade, PANEL, SKIP, Viewer},
    media::viewer_menu::{EDGE, ENTRY, Shown, menu_box},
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
    /// Desktop. They last until the program ends: `layout.txt` has no lines for them.
    static VOLUME: Cell<f32> = const { Cell::new(1.) };
    /// The loudness to come back to from silence
    static LOUD: Cell<f32> = const { Cell::new(1.) };
    static SPEED: Cell<f32> = const { Cell::new(1.) };
    /// The speed that the button goes to from the usual one
    static FAST: Cell<f32> = const { Cell::new(2.) };
}

pub fn volume() -> f64 {
    VOLUME.get() as f64
}

pub fn speed() -> f64 {
    SPEED.get() as f64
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

/// What is open on the panel of a film.
#[derive(Clone, Default)]
pub(super) struct Film {
    /// The menu of speeds
    pub speeds: Option<Shown>,
    /// A slider is held
    pub sliding: bool,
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
/// the width of the line and of the mark, and whether the mark is always there.
#[derive(Clone, Copy)]
struct Look {
    active: Hsla,
    over: Hsla,
    rest: Hsla,
    line: f32,
    mark: f32,
    always: bool,
    seen: f32,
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
/// (MediaSlider). `change` hears every new part, and whether it is the last one.
fn slider(
    id: &'static str,
    value: f32,
    look: Look,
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
            let part_of = |from: f32, to: f32, color: Hsla, window: &mut Window| {
                let mask = ContentMask { bounds: line(from, to), ..Default::default() };
                window.with_content_mask(Some(mask), |window| {
                    let whole = line((from - look.line).max(0.), (to + look.line).min(length));
                    window.paint_quad(fill(whole, color).corner_radii(round));
                });
            };
            part_of(0., mid, active, window);
            part_of(mid, length, look.rest.opacity(look.seen), window);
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

    /// Sets how loud films are; `done` when the slider was let go.
    fn viewer_volume(&mut self, volume: f32, done: bool, cx: &mut Context<Self>) {
        VOLUME.set(volume);
        if done && volume > 0. {
            LOUD.set(volume);
        }
        if let Some(player) = self.playing.borrow().as_ref().filter(|player| player.track.film) {
            player.volume(volume as f64);
        }
        self.viewer_slid(done, cx);
    }

    fn viewer_speed(&mut self, speed: f32, cx: &mut Context<Self>) {
        SPEED.set(speed);
        if speed != 1. {
            FAST.set(speed);
        }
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
            line: 3., // mediaviewPlayback
            mark: 12.,
            always: false,
            seen,
        };
        let view = cx.weak_entity();
        let volume = slider("volume", loud, line, {
            let view = view.clone();
            move |part, done, _, cx| {
                let _ = view.update(cx, |this, cx| this.viewer_volume(part, done, cx));
            }
        });
        // The whole file is here, so all of the rest is drawn as received.
        let seek = slider("seek", progress, Look { rest: c("mediaviewPlaybackInactiveOver"), ..line }, {
            let playing = self.playing.clone();
            move |part, done, _, cx| {
                if let Some(player) = playing.borrow().as_ref() {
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
            .h(px(PANEL.1))
            .rounded(px(9.)) // mediaviewControllerRadius
            .bg(c("mediaviewSaveMsgBg").opacity(seen))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_mouse_down(MouseButton::Right, |_, _, cx| cx.stop_propagation())
            .child(
                // mediaviewVolumeToggle
                knob("sound", sound, 32.).left(px(6.)).top(px(6.)).on_click(cx.listener(|this, _, _, cx| {
                    let silent = VOLUME.get() <= 0.;
                    this.viewer_volume(if silent { LOUD.get() } else { 0. }, true, cx);
                })),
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
                    .on_click(cx.listener(|this, _, _, cx| {
                        // Between the usual speed and the last other one
                        this.viewer_speed(if SPEED.get() == 1. { FAST.get() } else { 1. }, cx);
                    })),
            )
            .child(
                // mediaviewFullScreenButton, where the picture-in-picture button would be
                knob("fullscreen", if viewer.full { "player_player_minimize" } else { "player_player_fullscreen" }, 32.)
                    .left(px(width - 8. - 32. - 4. - 32.))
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
                    .child(div().flex_1().mt(px(3.)).h(px(12.)).child(seek))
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
        let widest = SPEEDS
            .iter()
            .map(|(_, _, key)| measure(t(key), 4000., FontWeight::NORMAL, window).0)
            .fold(0f32, f32::max);
        // itemPadding of mediaviewSpeedMenuInner; the slider needs sliderPadding and sliderWidth
        let width = (54. + widest.ceil() + 54.).max(50. + 122. + 12.).clamp(156., 300.);
        let height = 2. * EDGE + ENTRY + 14. + ENTRY * SPEEDS.len() as f32;
        let view = cx.weak_entity();
        let look = Look {
            active: c("mediaviewTextLinkFg"),
            over: c("mediaviewTextLinkFg"),
            rest: c("mediaviewMenuBgOver"),
            line: 6.,
            mark: 6.,
            always: true,
            seen: 1.,
        };
        let part = (now - SLOWEST) / (FASTEST - SLOWEST);
        let slide = slider("speed-slider", part, look, move |part, done, _, cx| {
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
        let separator = div().my(px(4.)).h(px(6.)).bg(c("groupCallMenuBgOver"));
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
        let content = div().child(slider_row).child(separator).children(speeds);
        // menuPosition of mediaviewSpeedButton: its right edge 2 inside that of
        // the button, its bottom 31 above the top of the button
        let panel = PANEL.0.min(vw - 2. * SKIP);
        let corner = (((vw - panel) / 2.).floor() + panel - 8. - 2., panel_top + 6. - 31.);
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
    fn the_button_names_every_speed_but_the_usual_one() {
        assert_eq!(badge(1.), None);
        assert_eq!(badge(2.).as_deref(), Some("2X"));
        assert_eq!(badge(1.5).as_deref(), Some("1.5"));
        assert_eq!(badge(0.5).as_deref(), Some("0.5"));
    }
}
