//! What was recorded, before it is sent: its shape, or its pictures if it is a
//! round message, with a handle at each end that cuts it. ListenWrap of
//! history_view_voice_record_bar.cpp.

use crate::{kit::theme::c, ui::Rustgram};
use gpui::{
    Bounds, Canvas, ContentMask, Corners, CursorStyle, Hitbox, HitboxBehavior, Hsla, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage, WeakEntity, canvas, fill, point, px, size,
};
use std::sync::Arc;

/// historyRecordTrimHandleWidth
pub const HANDLE: f32 = 10.;
/// historyRecordTrimHandleInnerSize
const MARK: (f32, f32) = (2., 8.);
/// historyRecordWaveformBgRadius
pub const ROUND: f32 = 7.;
/// historyRecordWaveformOutsideAlpha and InactiveAlpha
pub const OUTSIDE: f32 = 0.6;
const INACTIVE: f32 = 0.7;
/// The least width between the handles: historyRecordCenterControlPadding and
/// MinimumProgressPadding on both sides of the button that plays
const LEAST: f32 = 18. + 2. * 4. + 2. * 5.;

/// The kept part after a handle was dragged to a place: the other handle
/// stays, and so much is always left between them.
pub fn drag((from, till): (f32, f32), end: bool, to: f32, least: f32) -> (f32, f32) {
    match end {
        true => (from, to.clamp((from + least).min(1.), 1.)),
        false => (to.clamp(0., (till - least).max(0.)), till),
    }
}

/// minimumTrimProgress: the least part that may be left of so many seconds,
/// when the room between the handles is `room` wide.
pub fn least(seconds: f32, shortest: f32, room: f32) -> f32 {
    (shortest / seconds.max(0.01)).max(LEAST / room.max(1.)).clamp(0., 1.)
}

/// How the strip looks at a moment
pub struct Look {
    /// The bars of a voice message, or the pictures of a round one
    pub bars: Vec<f32>,
    pub pictures: Vec<Arc<RenderImage>>,
    /// The part that is kept
    pub trim: (f32, f32),
    pub progress: f32,
    /// The handle that is held: the first or the last one
    pub held: Option<bool>,
}

/// Where the handles and the room between them are.
fn places(bounds: Bounds<Pixels>, (from, till): (f32, f32)) -> (Bounds<Pixels>, Bounds<Pixels>, Bounds<Pixels>) {
    let room = (bounds.size.width.as_f32() - 2. * HANDLE).max(0.);
    let inner = Bounds::new(
        point(bounds.left() + px(HANDLE), bounds.top()),
        size(px(room), bounds.size.height),
    );
    let handle = |left: Pixels| Bounds::new(point(left, bounds.top()), size(px(HANDLE), bounds.size.height));
    let first = handle(bounds.left() + px((room * from).round()));
    let last = handle(inner.left() + px((room * till).round()));
    (inner, first, last)
}

/// The strip over a plate of historySendIconFg that is `OUTSIDE` solid.
/// The handles can be taken when it is `ready`.
pub fn strip(look: Look, ready: bool, view: WeakEntity<Rustgram>) -> Canvas<[Hitbox; 2]> {
    let trim = look.trim;
    canvas(
        move |bounds, window, _| {
            let (_, first, last) = places(bounds, trim);
            [first, last].map(|place| window.insert_hitbox(place, HitboxBehavior::Normal))
        },
        move |bounds, handles, window, _| {
            let (inner, first, last) = places(bounds, trim);
            let (fg, plate) = (c("windowFgActive"), c("historySendIconFg"));
            // What is not kept lies on the solid colour, the handles with it.
            let left = Bounds::from_corners(bounds.origin, first.bottom_right());
            let right = Bounds::from_corners(last.origin, bounds.bottom_right());
            let round = |left: bool| Corners {
                top_left: px(if left { ROUND } else { 0. }),
                bottom_left: px(if left { ROUND } else { 0. }),
                top_right: px(if left { 0. } else { ROUND }),
                bottom_right: px(if left { 0. } else { ROUND }),
            };
            window.paint_quad(fill(left, plate).corner_radii(round(true)));
            window.paint_quad(fill(right, plate).corner_radii(round(false)));

            if look.pictures.is_empty() {
                paint_bars(&look, inner, fg, window);
            } else {
                paint_pictures(&look, inner, plate, window);
            }

            for handle in [first, last] {
                let mark = Bounds::centered_at(handle.center(), size(px(MARK.0), px(MARK.1)));
                window.paint_quad(fill(mark, fg).corner_radii(px(MARK.0 / 2.)));
            }
            for x in [first.right(), last.left()] {
                let line = Bounds::new(point(x, bounds.top()), size(px(1.), bounds.size.height));
                window.paint_quad(fill(line, c("historyComposeAreaBg")));
            }

            let part = move |at: Point<Pixels>| {
                ((at.x - inner.left()).as_f32() / inner.size.width.as_f32().max(1.)).clamp(0., 1.)
            };
            if !ready {
                return;
            }
            for handle in &handles {
                window.set_cursor_style(CursorStyle::ResizeLeftRight, handle);
            }
            window.on_mouse_event({
                let view = view.clone();
                move |event: &MouseDownEvent, phase, window, cx| {
                    let hit = handles.iter().position(|handle| handle.is_hovered(window));
                    if phase.bubble() && event.button == MouseButton::Left
                        && let Some(hit) = hit
                    {
                        cx.stop_propagation();
                        let _ = view.update(cx, |this, cx| this.trim_recorded(hit == 1, None, false, cx));
                    }
                }
            });
            let Some(end) = look.held else { return };
            window.on_mouse_event({
                let view = view.clone();
                move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        // The button may have been released outside the window.
                        let over = event.pressed_button != Some(MouseButton::Left);
                        let to = (!over).then(|| part(event.position));
                        let _ = view.update(cx, |this, cx| this.trim_recorded(end, to, over, cx));
                    }
                }
            });
            window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                if phase.capture() && event.button == MouseButton::Left {
                    let to = Some(part(event.position));
                    let _ = view.update(cx, |this, cx| this.trim_recorded(end, to, true, cx));
                }
            });
        },
    )
}

/// historyRecordWaveformBar and msgWaveformSkip: bars of 3 with 1 between
/// them, between msgWaveformMin and msgWaveformMax high
fn paint_bars(look: &Look, inner: Bounds<Pixels>, fg: Hsla, window: &mut gpui::Window) {
    let wide = inner.size.width.as_f32();
    let [from, till, played] = [look.trim.0, look.trim.1, look.progress].map(|part| (wide * part).round());
    for (i, bar) in look.bars.iter().enumerate() {
        let (x, height) = (i as f32 * 4., 3. + bar);
        let mut ends = [x, from, played, till, x + 3.].map(|end| end.clamp(x, x + 3.));
        ends.sort_by(f32::total_cmp);
        for pair in ends.windows(2).filter(|pair| pair[1] > pair[0]) {
            let middle = (pair[0] + pair[1]) / 2.;
            let solid = match middle {
                _ if middle < from || middle >= till => INACTIVE * OUTSIDE,
                _ if middle < played => 1.,
                _ => INACTIVE,
            };
            let at = point(inner.left() + px(pair[0]), inner.center().y - px(height / 2.));
            let piece = Bounds::new(at, size(px(pair[1] - pair[0]), px(height)));
            window.paint_quad(fill(piece, fg.opacity(solid)));
        }
    }
}

/// FillWithMinithumbs: squares side by side, the last one as wide as fits
fn paint_pictures(look: &Look, inner: Bounds<Pixels>, plate: Hsla, window: &mut gpui::Window) {
    // msgWaveformMin above and below
    let room = Bounds::new(inner.origin + point(px(0.), px(3.)), inner.size - size(px(0.), px(6.)));
    let (wide, side) = (room.size.width.as_f32(), room.size.height.as_f32());
    if wide <= 0. || side <= 0. {
        return;
    }
    let count = (wide / side).ceil() as usize;
    window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
        for i in 0..count {
            let picture = look.pictures[i * look.pictures.len() / count].clone();
            let at = Bounds::new(room.origin + point(px(i as f32 * side), px(0.)), size(px(side), px(side)));
            let _ = window.paint_image(at, at, Corners::default(), picture, 0, false);
        }
    });
    // Outside they are `OUTSIDE` solid, over the plate.
    let (from, till) = ((wide * look.trim.0).round(), (wide * look.trim.1).round());
    for (from, till) in [(0., from), (till, wide)] {
        let veil = Bounds::new(room.origin + point(px(from), px(0.)), size(px(till - from), px(side)));
        window.paint_quad(fill(veil, plate.opacity(1. - OUTSIDE)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_never_pass_each_other() {
        assert_eq!(drag((0., 1.), false, 0.4, 0.1), (0.4, 1.));
        assert_eq!(drag((0.4, 1.), true, 0.7, 0.1), (0.4, 0.7));
        assert_eq!(drag((0.4, 0.7), false, 0.9, 0.1), (0.7 - 0.1, 0.7));
        assert_eq!(drag((0.4, 0.7), true, 0.1, 0.1), (0.4, 0.4 + 0.1));
        // What is too short to be cut stays whole.
        assert_eq!(drag((0., 1.), false, 0.5, 1.), (0., 1.));
        assert_eq!(drag((0., 1.), true, 0.5, 1.), (0., 1.));
    }

    #[test]
    fn enough_is_left_to_send_and_to_show() {
        // A second: a fifth of it has to be left. A minute: the button needs its room.
        assert_eq!(least(1., 0.2, 360.), 0.2);
        assert_eq!(least(60., 0.2, 360.), 0.1);
        assert_eq!(least(0.1, 0.2, 360.), 1.);
    }
}
