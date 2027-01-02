//! A film in a small window over all others: media/view/media_view_pip.cpp. The
//! player stays with the window that the film was opened in; this one shows its
//! pictures, and the film ends together with it.

use crate::{
    app::{hidden, layout::Layout, tray},
    kit::{anim, icons::icon, theme::c},
    media::{
        player::State,
        viewer::{Fade, Shot, is_kept, keep_from_capture, turns_of},
        viewer_film,
    },
    telegram::model::{self, MediaKind},
    ui::Rustgram,
};
use gpui::{
    AnyWindowHandle, Bounds, BoxShadow, Context, CursorStyle, Div, Entity, FontWeight, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, ObjectFit, Pixels, Point, Render, RenderImage, WeakEntity, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, canvas, div, img, point,
    prelude::*, px, relative, size,
};
use std::{path::PathBuf, sync::Arc, time::Instant};
use windows::Win32::{
    Foundation::{HWND, POINT, RECT},
    Graphics::Gdi::{
        ClientToScreen, GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTONULL, MONITOR_FROM_FLAGS,
        MONITORINFO, MonitorFromPoint,
    },
    UI::{
        WindowsAndMessaging::{
            GWL_EXSTYLE, GetClientRect, GetWindowLongPtrW, GetWindowRect, HWND_TOPMOST, SWP_NOACTIVATE,
            SWP_SHOWWINDOW, SetWindowLongPtrW, SetWindowPos, WS_EX_APPWINDOW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        },
    },
};

const USUAL: f32 = 320.; // pipDefaultSize
const LEAST: f32 = 120.; // pipMinimalSize
const BORDER: f32 = 20.; // pipBorderSkip
const SNAP: f32 = 16.; // pipBorderSnapArea
/// Left, top, right and bottom of callShadowExtend, where the edges for the mouse are too
const SHADOW: [f32; 4] = [9., 8., 9., 10.];
/// An icon with pipControlSkip on both sides
const BUTTON: f32 = 24. + 2. * 6.;
const LINE: f32 = 4.; // pipPlaybackWide and pipPlaybackSkip
const SOUND: f32 = 75.; // mediaviewVolumeWidth
/// QApplication::startDragDistance
const FAR: f32 = 10.;

/// Left, top, width and height in points of the screen
type Rect = [f32; 4];
/// Which side is meant across and down: -1, 0 for none or both, 1
type Side = (i8, i8);

/// What a drag changes of a size: Transformed
fn transformed([mut x, mut y, mut w, mut h]: Rect, least: (f32, f32), most: (f32, f32), by: (f32, f32), side: Side) -> Rect {
    if side == (0, 0) {
        return [x + by.0, y + by.1, w, h];
    }
    let grow = |at: &mut f32, long: &mut f32, least: f32, most: f32, by: f32, side: i8| {
        let more = (by * side as f32).clamp((least - *long).min(0.), (most - *long).max(0.));
        if side < 0 {
            *at -= more;
        }
        *long += more;
    };
    if side.0 != 0 {
        grow(&mut x, &mut w, least.0, most.0, by.0, side.0);
    }
    if side.1 != 0 {
        grow(&mut y, &mut h, least.1, most.1, by.1, side.1);
    }
    [x, y, w, h]
}

/// Gives it the shape of the film. The other side stays where it is, and what
/// is attached to an edge of the screen stays there: Constrained
fn constrained([x, y, w, h]: Rect, least: (f32, f32), most: (f32, f32), ratio: (f32, f32), side: Side, attached: Side) -> Rect {
    if side == (0, 0) {
        return [x, y, w, h];
    }
    let wider = w * ratio.1 > h * ratio.0;
    let inside = (side.0 != 0 && side.1 != 0) || (side.0 == 0 && wider) || (side.1 == 0 && !wider);
    let by_width = wider != inside;
    let (nw, nh) = if by_width { (w, w * ratio.1 / ratio.0) } else { (h * ratio.0 / ratio.1, h) };
    let (nw, nh) = (nw.min(most.0).max(least.0), nh.min(most.1).max(least.1));
    let from = |at: f32, old: f32, new: f32, side: i8, attached: i8| match if side != 0 { -side } else { attached } {
        0 => at + (old - new) / 2.,
        -1 => at,
        _ => at + old - new,
    };
    [from(x, w, nw, side.0, attached.0), from(y, h, nh, side.1, attached.1), nw, nh]
}

/// Near the border it comes to stand at it: ClampToEdges
fn at_border(area: Rect, [x, y, w, h]: Rect, scale: f32) -> (f32, f32) {
    let (skip, near) = (BORDER * scale, SNAP * scale);
    let along = |at: f32, long: f32, start: f32, room: f32| {
        let (first, last) = (start + skip, start + room - skip - long);
        let to = if (last - near..last + near).contains(&at) { last } else { at };
        if (first - near..first + near).contains(&to) { first } else { to }
    };
    (along(x, w, area[0], area[2]), along(y, h, area[1], area[3]))
}

/// The sides at the edges of the screen, and those at its border: countPosition
fn sides(area: Rect, [x, y, w, h]: Rect, scale: f32) -> (Side, Side) {
    let same = |a: f32, b: f32| (a - b).abs() < 1.;
    let along = |at: f32, long: f32, start: f32, room: f32| {
        let (end, last, skip) = (at + long, start + room, BORDER * scale);
        match () {
            _ if same(at, start) => (-1, 0),
            _ if same(end, last) => (1, 0),
            _ if same(at, start + skip) => (0, -1),
            _ if same(end, last - skip) => (0, 1),
            _ => (0, 0),
        }
    };
    let (across, down) = (along(x, w, area[0], area[2]), along(y, h, area[1], area[3]));
    ((across.0, down.0), (across.1, down.1))
}

/// The smallest and the largest size of a film on a screen
fn limits(area: Rect, ratio: (f32, f32), scale: f32) -> ((f32, f32), (f32, f32)) {
    let least = LEAST * scale / ratio.0.min(ratio.1);
    // MaxAllowedSizeForScreen: not at both edges at once
    let room = |long: f32| (long - 3. * BORDER * scale).max(1.);
    let most = (room(area[2]) / ratio.0).min(room(area[3]) / ratio.1).max(least);
    ((ratio.0 * least, ratio.1 * least), (ratio.0 * most, ratio.1 * most))
}

/// Where a film of another shape comes to stand, at the same edges:
/// setPositionOnScreen
fn placed(area: Rect, before: Rect, (attached, snapped): (Side, Side), ratio: (f32, f32), scale: f32) -> Rect {
    let (least, most) = limits(area, ratio, scale);
    let long = before[2].max(before[3]) / ratio.0.max(ratio.1);
    let w = (ratio.0 * long).min(most.0).max(least.0);
    let h = w * ratio.1 / ratio.0;
    let along = |at: f32, long: f32, start: f32, room: f32, attached: i8, snapped: i8| {
        let (last, skip) = (start + room - long, BORDER * scale);
        match (attached, snapped) {
            (-1, _) => start,
            (1, _) => last,
            (_, -1) => start + skip,
            (_, 1) => last - skip,
            _ => at.min(last).max(start),
        }
    };
    let x = along(before[0], w, area[0], area[2], attached.0, snapped.0);
    [x, along(before[1], h, area[1], area[3], attached.1, snapped.1), w, h].map(f32::round)
}

/// What of the screen is free at a point; only a real monitor with `exact`.
/// Without anything on the screen there is a monitor where nobody sees it.
fn area((x, y): (f32, f32), exact: bool) -> Option<Rect> {
    if hidden::on() {
        let area = [-30000., -30000., 1920., 1080.];
        let inside = (area[0]..area[0] + area[2]).contains(&x) && (area[1]..area[1] + area[3]).contains(&y);
        return (inside || !exact).then_some(area);
    }
    let how: MONITOR_FROM_FLAGS = if exact { MONITOR_DEFAULTTONULL } else { MONITOR_DEFAULTTONEAREST };
    let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
    // SAFETY: the structure knows its size, and no monitor is an error.
    let known = unsafe {
        let monitor = MonitorFromPoint(POINT { x: x as i32, y: y as i32 }, how);
        !monitor.is_invalid() && GetMonitorInfoW(monitor, &mut info).as_bool()
    };
    let RECT { left, top, right, bottom } = info.rcWork;
    known.then(|| [left, top, right - left, bottom - top].map(|n| n as f32))
}

fn middle([x, y, w, h]: Rect) -> (f32, f32) {
    (x + w / 2., y + h / 2.)
}

/// Puts the window over all others, so that what is drawn in it lies at
/// `rect` and the shadow around it. GPUI must not be busy, because it hears
/// about the new place at once.
fn lay(handle: isize, rect: Rect, attached: Side) {
    let hwnd = HWND(handle as *mut _);
    // SAFETY: a stale handle only makes the calls fail.
    unsafe {
        let style = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
        let own = style & !(WS_EX_APPWINDOW.0 as isize) | (WS_EX_TOOLWINDOW.0 | WS_EX_NOACTIVATE.0) as isize;
        if own != style {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, own);
        }
        let scale = crate::kit::scale::of(handle);
        let [left, top, right, bottom] = shadow(attached).map(|n| (n * scale).round());
        // Windows adds an invisible frame to resize by; it goes around our size.
        let (mut outer, mut inner, mut corner) = (RECT::default(), RECT::default(), POINT::default());
        let known = GetWindowRect(hwnd, &mut outer).is_ok()
            && GetClientRect(hwnd, &mut inner).is_ok()
            && ClientToScreen(hwnd, &mut corner).as_bool();
        let (mut x, mut y, mut w, mut h) = (0, 0, 0, 0);
        if known {
            (x, y) = (corner.x - outer.left, corner.y - outer.top);
            (w, h) = (outer.right - outer.left - inner.right, outer.bottom - outer.top - inner.bottom);
        }
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            (rect[0] - left) as i32 - x,
            (rect[1] - top) as i32 - y,
            (rect[2] + left + right) as i32 + w,
            (rect[3] + top + bottom) as i32 + h,
            SWP_NOACTIVATE | SWP_SHOWWINDOW,
        );
    }
}

/// At an edge of the screen there is no shadow: updateDecorations
fn shadow(attached: Side) -> [f32; 4] {
    let [left, top, right, bottom] = SHADOW;
    let side = |value: f32, at: i8, own: i8| if at == own { 0. } else { value };
    [
        side(left, attached.0, -1),
        side(top, attached.1, -1),
        side(right, attached.0, 1),
        side(bottom, attached.1, 1),
    ]
}

/// What the mouse is over: OverState
#[derive(Clone, Copy, Debug, PartialEq)]
enum Over {
    Close,
    Enlarge,
    Film,
    Sound,
    /// The lines of the film and of its loudness
    Line,
    Loud,
}

/// Whether there is room for the line of the loudness
fn has_loud(width: f32) -> bool {
    SOUND + 2. * 6. + 3. * BUTTON < width
}

/// computeState; the point is in the picture
fn over((x, y): (f32, f32), (w, h): (f32, f32)) -> Option<Over> {
    let loud = (BUTTON..BUTTON + SOUND).contains(&x) && (y - BUTTON / 2.).abs() <= 1.5 * LINE;
    match () {
        _ if x < 0. || y < 0. || x >= w || y >= h => None,
        _ if y < BUTTON && x >= w - BUTTON => Some(Over::Close),
        _ if y < BUTTON && x >= w - 2. * BUTTON => Some(Over::Enlarge),
        _ if y >= h - 3. * LINE => Some(Over::Line),
        _ if y < BUTTON && x < BUTTON => Some(Over::Sound),
        _ if loud && has_loud(w) => Some(Over::Loud),
        _ => Some(Over::Film),
    }
}

/// A button of the mouse that is held
struct Press {
    over: Option<Over>,
    side: Side,
    /// Where on the screen, and where the picture was
    from: (f32, f32),
    rect: Rect,
    drags: bool,
}

/// The small window
pub struct Pip {
    view: WeakEntity<Rustgram>,
    shot: Shot,
    turns: u8,
    protect: bool,
    /// What the player has made, and the state and the part that is played
    film: Option<Arc<RenderImage>>,
    state: Option<(State, f32)>,
    still: Option<PathBuf>,
    handle: Option<isize>,
    /// Where the picture is on the screen
    rect: Rect,
    attached: Side,
    snapped: Side,
    /// It slides from here since then: moveAnimated
    glide: Option<(Rect, Instant)>,
    over: Option<Over>,
    side: Side,
    press: Option<Press>,
    /// The part of the film that its line is dragged to
    seek: Option<f32>,
    seen: Fade,
    lines: [Fade; 2],
}

/// What a window knows about the small one that it has sent a film to
pub struct Small {
    shot: Shot,
    /// The window that the film comes back to
    from: AnyWindowHandle,
    window: Option<WindowHandle<Pip>>,
}

impl Pip {
    fn ratio(&self) -> (f32, f32) {
        ratio(&self.shot, self.turns)
    }

    /// The window that the film comes from has told of something. It is not
    /// looked at while this one is drawn: GPUI would take this window for the
    /// one that the timers of the other are for.
    fn hear(&mut self, view: &Entity<Rustgram>, cx: &mut Context<Self>) {
        let view = view.read(cx);
        let (shot, [.., w, h]) = (&self.shot, self.rect);
        self.still = view.files.get(&shot.media.thumb).cloned();
        // The chat may have been protected since.
        self.protect |= view.chat(shot.chat).is_some_and(|chat| chat.protected);
        let mut playing = view.playing.borrow_mut();
        let player = playing.as_mut().filter(|player| player.plays(shot.chat, shot.message));
        let Some(player) = player else { return };
        player.turn(self.turns);
        // No sharper than the film itself
        let part = (shot.media.width.max(shot.media.height).max(1.) / w.max(h)).min(1.);
        player.resize((w * part, h * part));
        self.film = player.shown.clone();
        self.state = Some((player.state.clone(), player.progress()));
        drop(playing);
        cx.notify();
    }

    /// The window goes where the picture is.
    fn put(&self, rect: Rect, cx: &mut Context<Self>) {
        let (handle, attached) = (self.handle, self.attached);
        cx.spawn(async move |this, _| {
            // Another window may have the number of one that is gone.
            if let Some(handle) = handle.filter(|_| this.upgrade().is_some()) {
                lay(handle, rect, attached);
            }
        })
        .detach();
    }

    /// Where a point of the window is on the screen
    fn on_screen(&self, at: Point<Pixels>, window: &Window) -> (f32, f32) {
        let scale = window.scale_factor();
        let mut corner = POINT::default();
        // SAFETY: a stale handle only makes the call fail.
        let _ = unsafe { ClientToScreen(HWND(self.handle.unwrap_or_default() as *mut _), &mut corner) };
        (corner.x as f32 + at.x.as_f32() * scale, corner.y as f32 + at.y.as_f32() * scale)
    }

    /// The same in the picture, and its size
    fn in_film(&self, at: Point<Pixels>, window: &Window) -> ((f32, f32), (f32, f32)) {
        let [left, top, right, bottom] = shadow(self.attached);
        let view = window.viewport_size();
        let size = (view.width.as_f32() - left - right, view.height.as_f32() - top - bottom);
        ((at.x.as_f32() - left, at.y.as_f32() - top), size)
    }

    /// Which edges are under the mouse: updateOverState
    fn side_at(&self, at: Point<Pixels>, window: &Window) -> Side {
        let view = window.viewport_size();
        let edge = |at: Pixels, long: Pixels, before: f32, after: f32, taken: [i8; 2]| {
            // The shadow is there to be pulled at, except at an edge or a border.
            let wide = |side: i8, wide: f32| px(if taken.contains(&side) { 0. } else { wide });
            (at >= long - wide(1, after)) as i8 - (at < wide(-1, before)) as i8
        };
        let [left, top, right, bottom] = SHADOW;
        (
            edge(at.x, view.width, left, right, [self.attached.0, self.snapped.0]),
            edge(at.y, view.height, top, bottom, [self.attached.1, self.snapped.1]),
        )
    }

    fn down(&mut self, event: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        self.moved(event.position, window, cx);
        let from = self.on_screen(event.position, window);
        self.glide = None;
        self.press = Some(Press { over: self.over, side: self.side, from, rect: self.rect, drags: false });
        self.slide(event.position, false, window, cx);
        cx.notify();
    }

    fn moved(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        if self.press.is_none() {
            let (place, size) = self.in_film(at, window);
            let (over, side) = (over(place, size), self.side_at(at, window));
            if (over, side) != (self.over, self.side) {
                (self.over, self.side) = (over, side);
                cx.notify();
            }
            return;
        }
        if self.slide(at, false, window, cx) {
            return;
        }
        let (to, scale) = (self.on_screen(at, window), window.scale_factor());
        let (attached, ratio) = (self.attached, self.ratio());
        let Some(press) = &mut self.press else { return };
        let by = (to.0 - press.from.0, to.1 - press.from.1);
        press.drags |= by.0.abs() + by.1.abs() > FAR * scale;
        if !press.drags {
            return;
        }
        let (side, first) = (press.side, press.rect);
        // It may be carried to another monitor, but grows only on its own.
        let Some(area) = area(if side == (0, 0) { to } else { middle(first) }, false) else { return };
        let (least, most) = limits(area, ratio, scale);
        let rect = transformed(first, least, most, by, side);
        let mut rect = constrained(rect, least, most, ratio, side, attached).map(f32::round);
        if side != (0, 0) {
            (self.glide, self.rect) = (None, rect);
            self.put(rect, cx);
            return;
        }
        let free = (rect[0], rect[1]);
        let to = at_border(area, rect, scale);
        (rect[0], rect[1]) = (to.0.round(), to.1.round());
        if to != free {
            self.go(rect, cx);
        } else {
            (self.glide, self.rect) = (None, rect);
            self.put(rect, cx);
        }
    }

    /// Slides to a place.
    fn go(&mut self, to: Rect, cx: &mut Context<Self>) {
        if self.rect != to {
            self.glide = Some((self.now(), Instant::now()));
            self.rect = to;
            cx.notify();
        }
    }

    /// Where the picture is while it slides
    fn now(&self) -> Rect {
        let Some((from, since)) = self.glide else { return self.rect };
        let part = since.elapsed().as_secs_f32() / anim::span(150).as_secs_f32(); // slideWrapDuration
        let t = (1. - (1. - part.min(1.)).powi(2)).sqrt(); // easeOutCirc
        [0, 1, 2, 3].map(|n| from[n] + (self.rect[n] - from[n]) * t)
    }

    /// Drags one of the lines. Returns whether one of them is held.
    fn slide(&mut self, at: Point<Pixels>, done: bool, window: &Window, cx: &mut Context<Self>) -> bool {
        let Some(held) = self.press.as_ref().and_then(|press| press.over) else { return false };
        let ((x, _), (w, _)) = self.in_film(at, window);
        match held {
            Over::Line => {
                let part = ((x - LINE) / (w - 2. * LINE)).clamp(0., 1.);
                self.seek = (!done).then_some(part);
                if done {
                    let _ = self.view.update(cx, |this, _| {
                        if let Some(player) = this.playing.borrow().as_ref() {
                            player.seek(part as f64);
                        }
                    });
                }
            }
            Over::Loud => {
                let part = ((x - BUTTON) / SOUND).clamp(0., 1.);
                let _ = self.view.update(cx, |this, cx| this.viewer_volume(part, done, cx));
            }
            _ => return false,
        }
        cx.notify();
        true
    }

    fn up(&mut self, event: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let slid = self.slide(event.position, true, window, cx);
        let Some(press) = self.press.take() else { return };
        cx.notify();
        if slid {
            return;
        }
        if press.drags {
            return self.settle(window, cx);
        }
        let (place, size) = self.in_film(event.position, window);
        if press.over != over(place, size) {
            return;
        }
        let view = self.view.clone();
        match press.over {
            Some(Over::Close) => drop(view.update(cx, |this, cx| this.stop_playing(cx))),
            Some(Over::Enlarge) => self.enlarge(cx),
            Some(Over::Sound) => drop(view.update(cx, |this, cx| this.viewer_silence(cx))),
            Some(Over::Film) => {
                let _ = view.update(cx, |this, _| {
                    if let Some(player) = this.playing.borrow().as_ref() {
                        player.toggle();
                    }
                });
                // The first click has stopped it, and this one goes on.
                if event.click_count == 2 {
                    self.enlarge(cx);
                }
            }
            _ => {}
        }
    }

    /// Back to the viewer of the window that it came from: closeAndContinue
    fn enlarge(&self, cx: &mut Context<Self>) {
        let view = self.view.clone();
        let from = view.read_with(cx, |this, _| this.windows.pip.as_ref().map(|pip| pip.from));
        let Ok(Some(from)) = from else { return };
        // It ends this window, which is busy now.
        cx.spawn(async move |_, cx| {
            let _ = from.update(cx, |_, window, cx| view.update(cx, |this, cx| this.pip_back(window, cx)));
        })
        .detach();
    }

    /// After a drag it lies on the screen whole, and the place is remembered: finishDrag
    fn settle(&mut self, window: &Window, cx: &mut Context<Self>) {
        let scale = window.scale_factor();
        let Some(area) = area(middle(self.rect), false) else { return };
        let [x, y, w, h] = self.rect;
        let to = [x.min(area[0] + area[2] - w).max(area[0]), y.min(area[1] + area[3] - h).max(area[1]), w, h];
        (self.attached, self.snapped) = sides(area, to, scale);
        match to == self.rect {
            true => self.put(to, cx),
            false => self.go(to, cx),
        }
        let _ = self.view.update(cx, |this, cx| this.change_layout(|layout| layout.pip = Some(to), cx));
        cx.notify();
    }
}

impl Render for Pip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::kit::scale::keep(window, cx);
        keep_from_capture(window, self.protect);
        if self.glide.is_some() {
            let now = self.now();
            if now == self.rect {
                self.glide = None;
            }
            self.put(now, cx);
            window.request_animation_frame();
        }
        let held = self.press.as_ref().map(|press| press.over);
        self.seen.go(if self.over.is_some() { 1. } else { 0. }, 200); // fadeWrapDuration
        for (line, own) in self.lines.iter_mut().zip([&[Over::Line][..], &[Over::Loud, Over::Sound]]) {
            let on = held.unwrap_or(self.over).is_some_and(|over| own.contains(&over));
            line.go(if on { 1. } else { 0. }, 200);
        }
        if self.seen.moving() || self.lines.iter().any(Fade::moving) {
            window.request_animation_frame();
        }
        let scale = window.scale_factor();
        let (_, (w, h)) = self.in_film(Point::default(), window);
        let (state, still) = (self.state.clone(), self.still.clone().filter(|_| self.turns == 0));
        let layer = |image: gpui::Img| image.absolute().inset_0().size_full().object_fit(ObjectFit::Fill);
        let film = self.film.clone().map(img).or(still.map(img)).map(layer);
        let [left, top, right, bottom] = shadow(self.attached);
        // No round corner at an edge of the screen: roundRadiusLarge
        let round = |x: i8, y: i8| px(if self.attached.0 == x || self.attached.1 == y { 0. } else { 6. });
        let shade = BoxShadow::new(px(0.), px(1.), c("windowShadowFg")).blur_radius(px(4.));
        let picture = div()
            .relative()
            .size_full()
            .overflow_hidden()
            .bg(c("mediaviewBg"))
            .shadow(vec![shade])
            .rounded_tl(round(-1, -1))
            .rounded_tr(round(1, -1))
            .rounded_bl(round(-1, 1))
            .rounded_br(round(1, 1))
            .children(film.map(|film| {
                film.rounded_tl(round(-1, -1))
                    .rounded_tr(round(1, -1))
                    .rounded_bl(round(-1, 1))
                    .rounded_br(round(1, 1))
            }))
            .children(state.as_ref().filter(|(state, _)| state.waits && !state.ended).map(|_| {
                let ring = anim::infinite_radial("waits", 50. - 6., 3., c("radialFg")); // radialSize, radialLine
                let disc = div().absolute().left(px((w - 50.) / 2.)).top(px((h - 50.) / 2.)).size(px(50.));
                disc.p(px(3.)).rounded(px(25.)).bg(c("radialBg")).child(ring)
            }));
        let seen = self.seen.now();
        let picture = match state.filter(|_| seen > 0.) {
            Some((state, progress)) => {
                let progress = self.seek.unwrap_or(progress);
                let seconds = self.shot.media.clip.map_or(0, |clip| clip.seconds) as f64;
                let total = if state.duration > 0. { state.duration } else { seconds };
                let shown = (state.paused || state.ended, progress, total);
                picture.child(self.controls(shown, (w, h), scale).opacity(seen))
            }
            None => picture,
        };
        let this = cx.weak_entity();
        // A window that is pulled at stays behind the mouse, which is heard outside of it then.
        let mouse = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
                    if phase.capture() {
                        let _ = this.update(cx, |this, cx| this.moved(event.position, window, cx));
                    }
                });
            },
        );
        div()
            .size_full()
            .pl(px(left))
            .pt(px(top))
            .pr(px(right))
            .pb(px(bottom))
            .child(picture)
            .child(mouse.absolute().size_0())
            .id("pip")
            .cursor(match self.press.as_ref().map_or(self.side, |press| press.side) {
                (0, 0) => CursorStyle::PointingHand,
                (_, 0) => CursorStyle::ResizeLeftRight,
                (0, _) => CursorStyle::ResizeUpDown,
                (x, y) if x == y => CursorStyle::ResizeUpLeftDownRight,
                _ => CursorStyle::ResizeUpRightDownLeft,
            })
            .on_hover(cx.listener(|this, on: &bool, _, cx| {
                if !on && this.press.is_none() {
                    (this.over, this.side) = (None, (0, 0));
                    cx.notify();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::up))
    }
}

impl Pip {
    /// What is over the picture while the mouse is
    fn controls(&self, (paused, progress, total): (bool, f32, f64), (w, h): (f32, f32), scale: f32) -> Div {
        let knob = |own: Over, name: &'static str, left: f32, top: f32| {
            let held = self.press.as_ref().map_or(self.over, |press| press.over);
            let color = if held == Some(own) { "mediaviewPipControlsFgOver" } else { "mediaviewPipControlsFg" };
            icon(name, c(color), scale).absolute().left(px(left)).top(px(top))
        };
        let volume = viewer_film::volume() as f32;
        let sound = match volume {
            loud if loud <= 0. => "player_player_volume_off",
            loud if loud < 0.5 => "player_player_volume_small",
            _ => "player_player_volume_on",
        };
        let line = |part: f32, on: f32| {
            // From pipPlaybackWidth to pipPlaybackWide under the mouse
            let tall = 2. + (LINE - 2.) * on;
            let half = |color: &'static str| div().h_full().bg(c(color));
            div()
                .absolute()
                .h(px(tall))
                .rounded(px(LINE / 2.))
                .overflow_hidden()
                .flex()
                .child(half("mediaviewPipPlaybackActive").flex_none().w(relative(part.clamp(0., 1.))))
                .child(half("mediaviewPipPlaybackInactive").flex_1())
        };
        let now = progress as f64 * total;
        let words = |text: String| {
            let text = div().absolute().bottom(px(2. * LINE)).h(px(15.)).line_height(px(15.)).child(text);
            text.text_size(px(11.)).text_color(c("mediaviewPipControlsFgOver")).font_weight(FontWeight::NORMAL)
        };
        let [film, loud] = self.lines.map(|line| line.now());
        let tall = 2. + (LINE - 2.) * loud;
        div()
            .absolute()
            .inset_0()
            .bg(c("radialBg"))
            .child(knob(Over::Film, if paused { "player_player_pip_play" } else { "player_player_pip_pause" }, (w - 30.) / 2., (h - 30.) / 2.))
            .child(knob(Over::Close, "player_player_pip_close", w - BUTTON + 6., 6.))
            .child(knob(Over::Enlarge, "player_player_pip_enlarge", w - 2. * BUTTON + 6., 6.))
            .child(knob(Over::Sound, sound, 6., 6.))
            .children(has_loud(w).then(|| line(volume, loud).left(px(BUTTON)).w(px(SOUND)).top(px((BUTTON - tall) / 2.))))
            .child(words(model::duration(now as i32)).left(px(6.))) // pipPlaybackTextSkip
            .child(words(format!("\u{2212}{}", model::duration(total as i32 - now as i32))).right(px(6.)))
            .child(line(progress, film).left(px(LINE)).right(px(LINE)).bottom(px(LINE)))
    }
}

/// The shape of a film as it is turned
fn ratio(shot: &Shot, turns: u8) -> (f32, f32) {
    let (w, h) = (shot.media.width.max(1.), shot.media.height.max(1.));
    if turns % 2 == 1 { (h, w) } else { (w, h) }
}

/// Where the small window opens: where it was, or in the corner of the
/// monitor of the window that it comes from (setPositionDefault)
fn first(layout: &Layout, ratio: (f32, f32), window: &Window, scale: f32) -> Option<(Rect, Side, Side)> {
    let known = layout.pip.and_then(|rect| Some((area(middle(rect), true)?, rect)));
    let (area, before, at) = match known {
        Some((area, rect)) => (area, rect, sides(area, rect, scale)),
        None => {
            let middle = window.bounds().center();
            let area = area((middle.x.as_f32() * scale, middle.y.as_f32() * scale), false)?;
            (area, [area[0], area[1], USUAL * scale, USUAL * scale], ((0, 0), (-1, -1)))
        }
    };
    let rect = placed(area, before, at, ratio, scale);
    let (attached, snapped) = sides(area, rect, scale);
    Some((rect, attached, snapped))
}

impl Rustgram {
    /// Whether the small window shows the film that plays
    pub fn pip_plays(&self) -> bool {
        let playing = self.playing.borrow();
        self.windows.pip.as_ref().zip(playing.as_ref()).is_some_and(|(pip, player)| player.plays(pip.shot.chat, pip.shot.message))
    }

    /// The button of the viewer: the film that it shows goes on over all windows.
    pub fn pip_from_viewer(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shot) = self.viewer.as_ref().map(|viewer| viewer.shot().clone()) else { return };
        if self.playing.borrow().as_ref().is_some_and(|player| player.plays(shot.chat, shot.message)) {
            let kept = is_kept(window);
            let act = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.pip_open(shot, kept, window, cx);
                this.close_viewer(window, cx);
            };
            self.viewer_home(act, window, cx);
        }
    }

    /// _showAsPip: after one film was sent to the small window the next ones
    /// open there at once, until one comes back from it. Returns whether this
    /// one does.
    pub(super) fn pip_instead(&mut self, shot: &Shot, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(clip) = shot.media.clip.filter(|_| self.windows.small && shot.media.kind == MediaKind::Video) else {
            return false;
        };
        // What may be done with a message is not known here yet.
        let kept = shot.vanishes || self.chat(shot.chat).is_none() || self.is_file_kept(shot.chat, shot.message);
        let here = self.files.contains_key(&clip.file) || self.streams(shot.chat, shot.message);
        if kept || !here || self.viewer.is_some() || self.pip_plays_this(shot) {
            return false;
        }
        self.start_playing(shot.chat, shot.message, clip.file, cx);
        self.pip_open(shot.clone(), false, window, cx);
        true
    }

    fn pip_plays_this(&self, shot: &Shot) -> bool {
        self.windows.pip.as_ref().is_some_and(|pip| (pip.shot.chat, pip.shot.message) == (shot.chat, shot.message))
    }

    /// switchToPip
    fn pip_open(&mut self, shot: Shot, protect: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.pip_close(cx);
        let (turns, scale) = (turns_of(shot.chat, shot.message), window.scale_factor());
        let Some((rect, attached, snapped)) = first(&self.layout, ratio(&shot, turns), window, scale) else { return };
        self.windows.small = true;
        self.windows.pip = Some(Small { shot: shot.clone(), from: window.window_handle(), window: None });
        let [left, top, right, bottom] = shadow(attached);
        let [x, y, w, h] = rect.map(|n| n / scale);
        let origin = point(px(x - left), px(y - top));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size(px(w + left + right), px(h + top + bottom))))),
            titlebar: None,
            focus: false,
            show: false,
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let view = cx.entity();
        let mut pip = Pip {
            view: view.downgrade(),
            shot: shot.clone(),
            turns,
            protect,
            film: None,
            state: None,
            still: None,
            handle: None,
            rect,
            attached,
            snapped,
            glide: None,
            over: None,
            side: (0, 0),
            press: None,
            seek: None,
            seen: Fade::at(0.),
            lines: [Fade::at(0.); 2],
        };
        let opening = cx.open_window(options, move |window, cx| {
            cx.new(|cx| {
                pip.hear(&view, cx);
                cx.observe(&view, |pip: &mut Pip, view, cx| pip.hear(&view, cx)).detach();
                cx.observe_release_in(&view, window, |_, _, window, _| window.remove_window()).detach();
                pip
            })
        });
        cx.spawn(async move |this, cx| {
            let opened = match opening.await {
                Ok(opened) => opened,
                Err(error) => {
                    eprintln!("small window: {error:#}");
                    let _ = this.update(cx, |this, cx| this.stop_playing(cx));
                    return;
                }
            };
            let known = this.update(cx, |this, _| match &mut this.windows.pip {
                Some(pip) if pip.window.is_none() && (pip.shot.chat, pip.shot.message) == (shot.chat, shot.message) => {
                    pip.window = Some(opened);
                    true
                }
                _ => false,
            });
            let handle = opened.update(cx, |pip, window, _| {
                if !known.unwrap_or(false) {
                    // It was closed before it could open.
                    window.remove_window();
                    return None;
                }
                pip.handle = hidden::handle(window);
                pip.handle
            });
            if let Ok(Some(handle)) = handle {
                lay(handle, rect, attached);
            }
        })
        .detach();
        cx.notify();
    }

    /// The small window goes, whoever has ended the film.
    pub(super) fn pip_close(&mut self, cx: &mut Context<Self>) {
        if let Some(window) = self.windows.pip.take().and_then(|pip| pip.window) {
            // It may be the one whose click is being handled.
            cx.spawn(async move |_, cx| {
                let _ = window.update(cx, |_, window, _| window.remove_window());
            })
            .detach();
        }
    }

    fn pip_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(shot) = self.windows.pip.as_ref().map(|pip| pip.shot.clone()) else { return };
        self.windows.small = false;
        self.pip_close(cx);
        match self.windows.kind {
            None => tray::show(window, cx),
            Some(_) if !hidden::on() => window.activate_window(),
            Some(_) => {}
        }
        let message = shot.message;
        self.view_message(shot.chat, message, window, cx);
        // The chat may not hold it any more.
        if self.viewer.is_none() {
            self.view(vec![shot], message, window, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const AREA: Rect = [0., 0., 1920., 1080.];
    const WIDE: (f32, f32) = (16., 9.);

    #[test]
    fn it_opens_in_the_corner_and_keeps_to_an_edge_with_another_shape() {
        let first = placed(AREA, [0., 0., 320., 320.], ((0, 0), (-1, -1)), WIDE, 1.);
        assert_eq!(first, [20., 20., 320., 180.]);
        assert_eq!(sides(AREA, first, 1.), ((0, 0), (-1, -1)));
        // At the right edge and the lower border a tall film stays there.
        let before = [1600., 880., 320., 180.];
        let at = sides(AREA, before, 1.);
        assert_eq!(at, ((1, 0), (0, 1)));
        assert_eq!(placed(AREA, before, at, (9., 16.), 1.), [1740., 740., 180., 320.]);
        // What is remembered beyond the screen comes back to it.
        assert_eq!(placed(AREA, [1900., -50., 320., 180.], ((0, 0), (0, 0)), WIDE, 1.), [1600., 0., 320., 180.]);
    }

    #[test]
    fn a_corner_keeps_the_shape_and_the_other_corner_stays() {
        let (least, most) = limits(AREA, WIDE, 1.);
        assert_eq!(least.1, 120.);
        assert!(most.0 <= 1860. && most.1 <= 1020.);
        let first = [100., 100., 320., 180.];
        let grown = |by, side| constrained(transformed(first, least, most, by, side), least, most, WIDE, side, (0, 0));
        assert_eq!(grown((160., 500.), (1, 1)), [100., 100., 480., 270.]);
        let [x, y, w, h] = grown((-160., -90.), (-1, -1));
        assert_eq!((x + w, y + h, w), (420., 280., 480.));
        // A side alone grows around its middle.
        assert_eq!(grown((160., 0.), (1, 0)), [100., 55., 480., 270.]);
        // No smaller than the least size
        assert!((grown((-900., -900.), (1, 1))[3] - 120.).abs() < 0.01);
    }

    #[test]
    fn it_snaps_to_the_border_only_near_it() {
        let film = |x, y| at_border(AREA, [x, y, 320., 180.], 1.);
        assert_eq!(film(30., 500.), (20., 500.));
        assert_eq!(film(40., 890.), (40., 880.));
        assert_eq!(film(1590., 3.), (1580., 3.));
    }

    #[test]
    fn the_mouse_finds_the_buttons() {
        let at = |x, y| over((x, y), (320., 180.));
        assert_eq!(at(310., 10.), Some(Over::Close));
        assert_eq!(at(270., 10.), Some(Over::Enlarge));
        assert_eq!(at(10., 10.), Some(Over::Sound));
        assert_eq!(at(60., 18.), Some(Over::Loud));
        assert_eq!(at(160., 90.), Some(Over::Film));
        assert_eq!(at(160., 175.), Some(Over::Line));
        assert_eq!(at(-1., 90.), None);
        assert_eq!(over((60., 18.), (150., 120.)), Some(Over::Film));
    }
}
