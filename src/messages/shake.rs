//! A wrong answer to a quiz shakes its bubble: Poll::bubbleRoll of
//! history_view_poll.cpp. GPUI turns nothing but icons of one colour, so what
//! is turned is a picture of the bubble. It is taken once the results stand,
//! and not while they still count as there.

use crate::{
    app::hidden,
    kit::{anim, grab},
    ui::Rustgram,
};
use gpui::{Bounds, Canvas, ContentMask, Context, Pixels, RenderImage, Window, canvas, point, prelude::*, px, size};
use image::{Frame, Rgba, RgbaImage};
use std::{sync::{Arc, atomic::Ordering}, time::Instant};

/// kRotateSegments, kRotateAmplitude, kScaleSegments, kScaleAmplitude and kRollDuration
const TURNS: f32 = 8.;
const ANGLE: f32 = 3.;
const SWELLS: f32 = 2.;
const SWELL: f32 = 0.03;
const SPAN: u64 = 400;
/// How long the results take to stand: historyPollDuration, and a few frames
const COUNTS: f32 = 360.;
/// bubbleRadiusLarge
const ROUND: f32 = 16.;

pub enum Shake {
    /// The results are on their way since then.
    Waits(Instant),
    /// The bubble as it was on the screen, its place there, and since when it shakes
    Runs { look: RgbaImage, body: Bounds<Pixels>, start: Instant, drawn: Option<Arc<RenderImage>> },
}

impl Shake {
    /// Nothing moves for those who have turned it off.
    pub fn new() -> Option<Self> {
        (!anim::STILL.load(Ordering::Relaxed)).then(|| Self::Waits(Instant::now()))
    }
}

/// From nothing to one side, back, to the other side and back
fn swing(full: f32) -> f32 {
    let part = full.fract();
    match full as u32 % 4 {
        0 => -part,
        1 => part - 1.,
        2 => part,
        _ => 1. - part,
    }
}

/// Takes the corners away, where the picture has what is behind the bubble.
// ponytail: all four are as round as the largest; a corner beside a message of
// the same author is less round, and misses a few points while it shakes.
fn rounded(look: &mut RgbaImage, round: f32) {
    let (w, h) = (look.width() as f32, look.height() as f32);
    for (x, y, pixel) in look.enumerate_pixels_mut() {
        let (x, y) = (x as f32 + 0.5, y as f32 + 0.5);
        let out = ((round - x.min(w - x)).max(0.)).hypot((round - y.min(h - y)).max(0.)) - round;
        pixel.0[3] = (pixel.0[3] as f32 * (0.5 - out).clamp(0., 1.)) as u8;
    }
}

/// The picture turned around its middle and made larger, with `more` around it
fn turned(look: &RgbaImage, degrees: f32, scale: f32, more: u32) -> RgbaImage {
    let (w, h) = look.dimensions();
    let (sin, cos) = degrees.to_radians().sin_cos();
    let middle = (w as f32 / 2., h as f32 / 2.);
    let pixel = |x: i32, y: i32| {
        let inside = x >= 0 && y >= 0 && (x as u32) < w && (y as u32) < h;
        let pixel = look.get_pixel(x.clamp(0, w as i32 - 1) as u32, y.clamp(0, h as i32 - 1) as u32).0;
        [pixel[0], pixel[1], pixel[2], if inside { pixel[3] } else { 0 }].map(f32::from)
    };
    RgbaImage::from_fn(w + more * 2, h + more * 2, |x, y| {
        let (x, y) = (x as f32 + 0.5 - more as f32 - middle.0, y as f32 + 0.5 - more as f32 - middle.1);
        let from = ((x * cos + y * sin) / scale + middle.0 - 0.5, (y * cos - x * sin) / scale + middle.1 - 0.5);
        let (left, top) = (from.0.floor(), from.1.floor());
        let (right, below) = (from.0 - left, from.1 - top);
        let (left, top) = (left as i32, top as i32);
        let corners = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(dx, dy)| pixel(left + dx, top + dy));
        Rgba(std::array::from_fn(|at| {
            let upper = corners[0][at] + (corners[1][at] - corners[0][at]) * right;
            let lower = corners[2][at] + (corners[3][at] - corners[2][at]) * right;
            (upper + (lower - upper) * below).round() as u8
        }))
    })
}

impl Rustgram {
    /// The message whose bubble shakes now: its row is not seen meanwhile. The
    /// window is being drawn, and still shows its last frame.
    pub fn shaken(&self, window: &mut Window) -> Option<i64> {
        let shown = &self.bar.shown;
        let mut counts = shown.counts.borrow_mut();
        let (id, count) = counts.iter_mut().find(|(_, count)| count.shake.is_some())?;
        window.request_animation_frame();
        let (bodies, view) = (shown.bodies.borrow(), self.list.viewport_bounds());
        let body = bodies.get(id).copied();
        if let Some(Shake::Waits(since)) = &count.shake {
            if anim::since(*since) < COUNTS {
                return None;
            }
            count.shake = body.and_then(|body| {
                // Only what the window shows whole can be pictured.
                let covered = self.menu.is_some() || self.dialog.is_some() || self.viewer_covers() || self.story.is_some();
                if covered || body.top() < view.top() || body.bottom() > view.bottom() {
                    return None;
                }
                let scale = window.scale_factor();
                let mut look = grab::cut(&grab::grab(hidden::handle(window)?)?, grab::whole(body, scale))?;
                rounded(&mut look, ROUND * scale);
                Some(Shake::Runs { look, body, start: Instant::now(), drawn: None })
            });
        }
        // It ends with its time, and when the list moves under it.
        let Some(Shake::Runs { body: was, start, .. }) = &count.shake else { return None };
        if body != Some(*was) || anim::progress(*start, SPAN) >= 1. {
            if let Some(Shake::Runs { drawn: Some(old), .. }) = count.shake.take() {
                let _ = window.drop_image(old);
            }
            return None;
        }
        Some(*id)
    }

    /// The bubble that shakes, over the messages
    pub fn shake_layer(&self, cx: &mut Context<Self>) -> Canvas<()> {
        let view = cx.weak_entity();
        let paint = move |room: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut gpui::App| {
            let _ = view.update(cx, |this, _| {
                let mut counts = this.bar.shown.counts.borrow_mut();
                for count in counts.values_mut() {
                    let Some(Shake::Runs { look, body, start, drawn }) = &mut count.shake else { continue };
                    let scale = window.scale_factor();
                    let t = anim::progress(*start, SPAN);
                    // bubbleRollRepaintMargins
                    let long = look.width().max(look.height()) as f32;
                    let more = (long * (ANGLE.to_radians().sin() + SWELL) / 2.).ceil() as u32 + 1;
                    let picture = turned(look, swing(t * TURNS) * ANGLE, 1. + swing(t * SWELLS) * SWELL, more);
                    let sides = size(picture.width(), picture.height()).map(|side| px(side as f32 / scale));
                    let origin = grab::whole(*body, scale).origin;
                    let origin = point(origin.x - more as i32, origin.y - more as i32).map(|v| px(v as f32 / scale));
                    let place = Bounds::new(origin, sides);
                    let image = Arc::new(RenderImage::new(vec![Frame::new(picture)]));
                    window.with_content_mask(Some(ContentMask { bounds: room }), |window| {
                        let _ = window.paint_image(place, place, Default::default(), image.clone(), 0, false);
                    });
                    if let Some(old) = drawn.replace(image) {
                        let _ = window.drop_image(old);
                    }
                }
            });
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bubble_swings_to_both_sides_and_comes_back() {
        let at = |t: f32| swing(t * TURNS);
        assert_eq!([0., 0.125, 0.25, 0.375, 0.5, 1.].map(at), [0., -1., 0., 1., 0., 0.]);
        assert!((1..100).all(|step| at(step as f32 / 100.).abs() <= 1.));
    }

    #[test]
    fn a_turned_picture_keeps_its_middle() {
        let mut look = RgbaImage::from_pixel(41, 21, Rgba([9, 9, 9, 255]));
        rounded(&mut look, 6.);
        assert_eq!([look.get_pixel(0, 0).0[3], look.get_pixel(20, 0).0[3], look.get_pixel(6, 6).0[3]], [0, 255, 255]);
        look.put_pixel(20, 10, Rgba([250, 0, 0, 255]));
        // Nothing is changed by no turn.
        let same = turned(&look, 0., 1., 5);
        assert_eq!((same.dimensions(), same.get_pixel(25, 15), same.get_pixel(2, 2).0[3]), ((51, 31), look.get_pixel(20, 10), 0));
        // The right edge goes down when it turns with the clock.
        let low = turned(&look, 3., 1., 5);
        let first = |x| (0..31).find(|y| low.get_pixel(x, *y).0[3] > 127).unwrap();
        assert!(first(38) > first(12));
        assert!(low.get_pixel(25, 15).0[0] > 200);
    }
}
