//! The soft shapes around a button that move with a loudness: blob.cpp and
//! blobs.cpp of Telegram Desktop.

use crate::kit::anim::STILL;
use gpui::{Canvas, ElementId, Hsla, PathBuilder, Pixels, Point, canvas, point, px};
use std::{cell::RefCell, f32::consts::PI, rc::Rc, sync::atomic::Ordering, time::Instant};

/// BlobData: one shape of a set
pub struct Kind {
    pub segments: usize,
    pub min_scale: f32,
    pub radius: (f32, f32),
    pub alpha: f32,
    pub max_speed: f32,
}

/// Around the button that records: history_view_voice_record_button.cpp and
/// historyRecordMinorBlob, historyRecordMajorBlob.
pub const RECORD: [Kind; 2] = [
    Kind { segments: 9, min_scale: 0.605229, radius: (40., 47.), alpha: 76. / 255., max_speed: 5. },
    Kind { segments: 12, min_scale: 0.553943, radius: (43., 50.), alpha: 76. / 255., max_speed: 5. },
];

/// Around the button of a voice message that plays: VoicePlaybackBlobs of
/// history_view_document.cpp and msgVoicePlaybackMinorBlob, MajorBlob.
pub const VOICE: [Kind; 2] = [
    Kind { segments: 6, min_scale: 0.88, radius: (25., 28.), alpha: 0.25, max_speed: 2.5 },
    Kind { segments: 8, min_scale: 0.85, radius: (26., 29.), alpha: 0.25, max_speed: 2.5 },
];

/// kMinSpeed of blob.cpp
const MIN_SPEED: f32 = 0.8;
/// kLevelDuration: how long the loudness takes to a new value, in ms
const LEVEL: f32 = 100. + 500. * 0.33;
/// kRateLimitF: the length of a frame that the speeds are written for
const FRAME: f32 = 1000. / 60.;

#[derive(Clone, Copy, Default)]
struct Segment {
    progress: f32,
    speed: f32,
    /// Now and next
    radius: (f32, f32),
    angle: (f32, f32),
}

/// anim::continuous_value: a number that goes to another at a set pace
#[derive(Default)]
pub struct Level {
    pub now: f32,
    pub to: f32,
    pub step: f32,
}

impl Level {
    pub fn go(&mut self, to: f32) {
        (self.to, self.step) = (to, (to - self.now) / LEVEL);
    }

    pub fn pass(&mut self, ms: f32) {
        if self.to != self.now {
            self.now += self.step * ms;
            if (self.step > 0.) == (self.now > self.to) {
                self.now = self.to;
            }
        }
    }
}

pub struct Blobs {
    shapes: Vec<Vec<Segment>>,
    pub level: Level,
    pub last: Instant,
    seed: u32,
}

impl Blobs {
    pub fn new(kinds: &[Kind], now: Instant) -> Self {
        let shapes = kinds.iter().map(|kind| vec![Segment::default(); kind.segments]).collect();
        let mut blobs = Self { shapes, level: Level::default(), last: now, seed: 0x2545_F491 };
        for (shape, kind) in kinds.iter().enumerate() {
            for i in 0..kind.segments {
                // The second time fills what it is now, the first what comes next.
                blobs.renew(shape, i, kind);
                blobs.aim(shape, i, kind);
            }
        }
        blobs
    }

    /// RandomAdditional: hundredths from 0 up to 1
    // ponytail: a small generator of our own, only the look depends on it
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 16) as f32 % 100. / 100.
    }

    /// generateTwoValues: where a segment goes next
    fn aim(&mut self, shape: usize, i: usize, kind: &Kind) {
        let turn = 360. / kind.segments as f32;
        let (angle, radius) = (self.random(), self.random());
        let segment = &mut self.shapes[shape][i];
        segment.angle = (segment.angle.1, turn * i as f32 + angle * turn * 0.05);
        segment.radius = (segment.radius.1, kind.radius.0 + radius * (kind.radius.1 - kind.radius.0));
    }

    /// generateSingleValues and generateTwoValues: a segment starts anew
    fn renew(&mut self, shape: usize, i: usize, kind: &Kind) {
        // kMinSegmentSpeed and kSegmentSpeedDiff
        let speed = 0.017 + 0.003 * self.random();
        (self.shapes[shape][i].progress, self.shapes[shape][i].speed) = (0., speed);
        self.aim(shape, i, kind);
    }

    /// updateLevel: the loudness and the shapes after `ms` more
    pub fn pass(&mut self, kinds: &[Kind], ms: f32) {
        // kRateLimit: a late frame counts as one
        let ms = if ms > 20. { FRAME.round() } else { ms };
        self.level.pass(ms);
        for (shape, kind) in kinds.iter().enumerate() {
            for i in 0..kind.segments {
                let pace = MIN_SPEED + self.level.now * kind.max_speed;
                let segment = &mut self.shapes[shape][i];
                segment.progress += pace * segment.speed * ms / FRAME;
                if segment.progress >= 1. {
                    self.renew(shape, i, kind);
                }
            }
        }
    }

    /// RadialBlob::paint: the outline of one shape around `center`
    pub fn outline(&self, shape: usize, kind: &Kind, outer: f32, center: Point<Pixels>) -> Option<PathBuilder> {
        let scale = (kind.min_scale + (1. - kind.min_scale) * self.level.now) * outer;
        if scale <= 0. {
            return None;
        }
        let segments = &self.shapes[shape];
        let count = segments.len();
        let length = 4. / 3. * (PI / (2. * count as f32)).tan();
        let at = |i: usize| {
            let s = &segments[i];
            let mix = |(now, next): (f32, f32)| now * (1. - s.progress) + next * s.progress;
            (mix(s.radius), mix(s.angle).to_radians())
        };
        // A point turned clockwise around the centre, as QTransform::rotate does
        let turned = |x: f32, y: f32, angle: f32| {
            let (sin, cos) = angle.sin_cos();
            point(center.x + px((x * cos - y * sin) * scale), center.y + px((x * sin + y * cos) * scale))
        };
        let mut path = PathBuilder::fill();
        for i in 0..count {
            let ((r1, a1), (r2, a2)) = (at(i), at((i + 1) % count));
            let handle = length * (r1 + r2) / 2.;
            if i == 0 {
                path.move_to(turned(0., -r1, a1));
            }
            path.cubic_bezier_to(turned(0., -r2, a2), turned(handle, -r1, a1), turned(-handle, -r2, a2));
        }
        path.close();
        Some(path)
    }
}

/// How a set of shapes is drawn this time
pub struct Look {
    /// The loudness to go to, from 0 to 1
    pub level: f32,
    pub color: Hsla,
    /// How much of their size the shapes have, from 0 to 1
    pub outer: f32,
    /// The smallest and the largest radius of the circle in the middle, which
    /// grows with the loudness too; `outer` of it is drawn
    pub main: Option<(f32, f32)>,
    /// Whether the shapes go on moving
    pub moving: bool,
}

/// Shapes of the given kinds around the middle of the place they are given.
/// They are drawn over its edges. Without animations there are none, as in
/// Telegram Desktop.
pub fn blobs(id: impl Into<ElementId>, kinds: &'static [Kind], look: Look) -> Canvas<()> {
    let id = id.into();
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let now = Instant::now();
            let state = window.with_global_id(id, |id, window| {
                window.with_element_state(id, |state: Option<Rc<RefCell<Blobs>>>, _| {
                    let state = state.unwrap_or_else(|| Rc::new(RefCell::new(Blobs::new(kinds, now))));
                    (state.clone(), state)
                })
            });
            let mut blobs = state.borrow_mut();
            let still = STILL.load(Ordering::Relaxed);
            // setLevel: a new loudness is gone to from where the old one has got.
            let level = if still { 0. } else { look.level.clamp(0., 1.) };
            if level != blobs.level.to {
                blobs.level.go(level);
            }
            let ms = now.duration_since(blobs.last).as_secs_f32() * 1000.;
            blobs.last = now;
            if look.moving {
                blobs.pass(kinds, ms);
            }
            let center = bounds.center();
            if !still {
                for (shape, kind) in kinds.iter().enumerate() {
                    if let Some(Ok(path)) = blobs.outline(shape, kind, look.outer, center).map(PathBuilder::build) {
                        window.paint_path(path, look.color.opacity(look.color.a * kind.alpha));
                    }
                }
            }
            if let Some((least, most)) = look.main {
                let radius = (least + (most - least) * blobs.level.now) * look.outer;
                let mut path = PathBuilder::fill();
                let steps = 72;
                for step in 0..steps {
                    let angle = step as f32 / steps as f32 * 2. * PI;
                    let at = point(center.x + px(radius * angle.cos()), center.y + px(radius * angle.sin()));
                    if step == 0 { path.move_to(at) } else { path.line_to(at) }
                }
                path.close();
                if radius > 0.
                    && let Ok(path) = path.build()
                {
                    window.paint_path(path, look.color);
                }
            }
            if look.moving && !still {
                window.request_animation_frame();
            }
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shapes_follow_the_loudness_and_stay_between_their_radii() {
        let start = Instant::now();
        let mut blobs = Blobs::new(&RECORD, start);
        // The loudness is reached in kLevelDuration and not passed.
        blobs.level.go(1.);
        blobs.pass(&RECORD, 16.);
        assert!(blobs.level.now > 0. && blobs.level.now < 0.1, "{}", blobs.level.now);
        (0..40).for_each(|_| blobs.pass(&RECORD, 16.));
        assert_eq!(blobs.level.now, 1.);
        // Every segment has been somewhere and goes somewhere else, inside the radii.
        for (shape, kind) in blobs.shapes.iter().zip(&RECORD) {
            for segment in shape {
                assert!(segment.progress < 1. && segment.speed >= 0.017);
                for radius in [segment.radius.0, segment.radius.1] {
                    assert!((kind.radius.0..=kind.radius.1).contains(&radius), "{radius}");
                }
            }
        }
        // A loud sound moves the shapes faster than silence does.
        let quiet = { let mut b = Blobs::new(&RECORD, start); b.pass(&RECORD, 16.); b.shapes[0][0].progress };
        let loud = { let mut b = Blobs::new(&RECORD, start); b.level.now = 1.; b.pass(&RECORD, 16.); b.shapes[0][0].progress };
        assert!(loud > quiet * 5., "{quiet} {loud}");
        assert!(blobs.outline(0, &RECORD[0], 1., point(px(50.), px(50.))).is_some());
        assert!(blobs.outline(0, &RECORD[0], 0., point(px(50.), px(50.))).is_none());
    }
}
