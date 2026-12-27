//! The round progress of a transfer: radial_animation.cpp of Telegram Desktop.

use crate::kit::anim::{RADIAL_DURATION, RADIAL_PERIOD, STILL};
use gpui::{
    Canvas, ElementId, Hsla, LineCap, LineJoin, PathBuilder, PathStyle, StrokeOptions, canvas,
    point, px,
};
use std::{cell::RefCell, f32::consts::TAU, rc::Rc, sync::atomic::Ordering, time::Instant};

/// radialLine and msgFileRadialLine
const LINE: f32 = 3.;

/// RadialAnimation: when the transfer was first drawn, when its progress last
/// changed, and the arc on its way from one length to another
struct Radial {
    first: Instant,
    last: Instant,
    from: f32,
    to: f32,
}

impl Radial {
    /// How long the arc is as a share of the circle, how far it is turned, and
    /// how solid it is, when the transfer is at `progress` of 1.
    fn step(&mut self, progress: f32, now: Instant, still: bool) -> (f32, f32, f32) {
        let passed = |since: Instant| now.duration_since(since).as_secs_f32() * 1000.;
        let period = RADIAL_DURATION as f32;
        // arc::kAlmostFullLength of the circle, and never nothing
        let to = progress.clamp(0.0001, 1.) * 359. / 360.;
        let done = progress >= 1.;
        let length = |radial: &Self| {
            let since = passed(radial.last);
            // What is not finished comes ever closer; the end is reached.
            let share = match (still, done) {
                (true, _) => 1.,
                (false, false) => since / (period + since),
                (false, true) => (since / period).min(1.),
            };
            radial.from + (radial.to - radial.from) * share
        };
        if to != self.to {
            (self.from, self.to, self.last) = (length(self), to, now);
        }
        let mut solid = (passed(self.first) / period).min(1.);
        if done {
            solid *= 1. - (passed(self.last) / period).min(1.);
        }
        let turned = if still { 0. } else { (passed(self.first) / RADIAL_PERIOD as f32).fract() };
        // arc::kMinLength
        (1. / 360. + length(self), turned, solid)
    }
}

/// The arc around a file that is on its way: it catches up with `progress`,
/// which goes from 0 to 1, in radialDuration and turns once in radialPeriod.
/// It fills the square that it is given, the line inside of it; at 1 it
/// closes and fades away.
pub fn radial(id: impl Into<ElementId>, progress: f32, color: Hsla) -> Canvas<()> {
    let id = id.into();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let now = Instant::now();
            let state = window.with_global_id(id, |id, window| {
                window.with_element_state(id, |state: Option<Rc<RefCell<Radial>>>, _| {
                    let state = state.unwrap_or_else(|| {
                        Rc::new(RefCell::new(Radial { first: now, last: now, from: 0., to: 0. }))
                    });
                    (state.clone(), state)
                })
            });
            let still = STILL.load(Ordering::Relaxed);
            let (length, turned, solid) = state.borrow_mut().step(progress, now, still);
            if solid <= 0. {
                // It is not seen in its first frame, and nothing else may draw the next one.
                if progress < 1. {
                    window.request_animation_frame();
                }
                return;
            }
            let center = bounds.center();
            let radius = bounds.size.width.min(bounds.size.height) / 2. - px(LINE / 2.);
            let line = StrokeOptions {
                line_width: LINE,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..Default::default()
            };
            let mut path = PathBuilder::fill().with_style(PathStyle::Stroke(line));
            let steps = (length * 90.).ceil().max(1.) as usize;
            for step in 0..=steps {
                // Clockwise from the top
                let angle = (turned + length * step as f32 / steps as f32) * TAU;
                let at = point(center.x + radius * angle.sin(), center.y - radius * angle.cos());
                if step == 0 { path.move_to(at) } else { path.line_to(at) }
            }
            if let Ok(path) = path.build() {
                window.paint_path(path, color.opacity(solid));
            }
            // Without animations it only fades in and out.
            if !still || solid < 1. {
                window.request_animation_frame();
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_arc_follows_the_transfer() {
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        let mut radial = Radial { first: start, last: start, from: 0., to: 0. };
        // It fades in, and the new progress is not reached at once.
        let (length, turned, solid) = radial.step(0.5, later(0), false);
        assert!(length < 0.01 && turned == 0. && solid == 0.);
        // After radialDuration it is half of the way there and wholly solid.
        let (length, turned, solid) = radial.step(0.5, later(350), false);
        assert!((length - 0.25).abs() < 0.01 && solid == 1., "{length}");
        assert!((turned - 350. / 3000.).abs() < 0.001);
        // What is finished closes in radialDuration and is gone then.
        let (_, _, solid) = radial.step(1., later(700), false);
        assert_eq!(solid, 1.);
        let (length, _, solid) = radial.step(1., later(1050), false);
        assert!(length > 0.99 && solid == 0.);
        // Without animations the arc is where the transfer is.
        let mut radial = Radial { first: start, last: start, from: 0., to: 0. };
        let (length, turned, _) = radial.step(0.5, later(10), true);
        assert!((length - 0.5).abs() < 0.01 && turned == 0.);
    }
}
