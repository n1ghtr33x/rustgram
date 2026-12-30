//! The soft shapes that move with the voices of a group call: around those who
//! speak (calls_group_members_row.cpp) and around the button of the own
//! microphone (call_mute_button.cpp).

use crate::{
    kit::anim::{self, Run, STILL},
    kit::theme::c,
    media::blobs::{Blobs, Kind},
};
use gpui::{
    AnyElement, Background, BoxShadow, Div, Hsla, PathBuilder, canvas, div, linear_color_stop,
    linear_gradient, prelude::*, px,
};
use std::{
    cell::RefCell,
    f32::consts::SQRT_2,
    rc::Rc,
    sync::atomic::Ordering,
    time::Instant,
};

/// kMaxSpeed of blob.cpp
const SPEED: f32 = 8.2;
/// RowBlobs: groupCallRowBlobMinRadius and MaxRadius, kBlobScale and kMinorBlobFactor
const ROW: [Kind; 2] = [
    Kind { segments: 6, min_scale: 0.605 * 0.9, radius: (27. * 0.9, 29. * 0.9), alpha: 0.5, max_speed: SPEED },
    Kind { segments: 8, min_scale: 0.605, radius: (27., 29.), alpha: 0.2, max_speed: SPEED },
];
/// kLevelDuration of a row, in ms
const ROW_LEVEL: f32 = 100. + 500. * 0.23;
/// kBlobsEnterDuration
const ENTER: f32 = 250.;
/// kSoundStatusKeptFor: so long after the last word a voice still counts as heard.
const KEPT: f32 = 1500.;
/// kSpeakLevelThreshold
pub const SPEAKS: f32 = 0.2;
/// photoSize of a row
pub const PHOTO: f32 = 40.;

/// bgSize of callMuteButton, and its circle with the edge of callConnectingRadial
const BUTTON: f32 = 42.;
const CIRCLE: f32 = BUTTON + 4.;
/// kMainRadiusFactor, and callMuteBlobRadiusForDiameter
const FIT: f32 = 50. / 57. * BUTTON / 100.;
/// kScaleSmallMax and kScaleBigMax
const SMALL: f32 = 0.926 + 0.604;
const BIG: f32 = 0.878 + 0.707;
/// MuteBlobs: callMuteMinorBlobMinRadius, callMuteMajorBlobMinRadius and so on
const OWN: [Kind; 2] = [
    Kind {
        segments: 9,
        min_scale: 0.926 / SMALL,
        radius: (64. * SMALL * FIT, 74. * SMALL * FIT),
        alpha: 76. / 255.,
        max_speed: SPEED,
    },
    Kind {
        segments: 12,
        min_scale: 0.878 / BIG,
        radius: (67. * BIG * FIT, 77. * BIG * FIT),
        alpha: 76. / 255.,
        max_speed: SPEED,
    },
];
/// How far the light around the button reaches: kGlowPaddingFactor
const GLOW: f32 = 77. * BIG * FIT * 1.2;

fn ms(from: Instant, to: Instant) -> f32 {
    to.duration_since(from).as_secs_f32() * 1000.
}

/// The voice of somebody who speaks, or did a moment ago
pub struct Heard {
    blobs: Blobs,
    enter: f32,
    /// From the colour of who makes a sound to the one of who speaks
    tone: Run,
    spoke: Instant,
}

impl Heard {
    pub fn new(now: Instant) -> Self {
        Self { blobs: Blobs::new(&ROW, now), enter: 0., tone: Run::at(0.), spoke: now }
    }

    /// MembersRow::updateLevel
    pub fn hear(&mut self, level: f32, now: Instant) {
        if ms(self.spoke, now) >= KEPT {
            if level < SPEAKS {
                return;
            }
            *self = Self::new(now);
        }
        if level >= SPEAKS {
            self.spoke = now;
        }
        let shown = &mut self.blobs.level;
        shown.go(level);
        shown.step = (level - shown.now) / ROW_LEVEL;
    }

    /// updateBlobAnimation. Returns whether the voice still counts as heard.
    fn pass(&mut self, now: Instant) -> bool {
        let (passed, left) = (ms(self.blobs.last, now), KEPT - ms(self.spoke, now));
        self.blobs.last = now;
        self.blobs.pass(&ROW, passed);
        self.enter = if left < ENTER { left / ENTER } else { self.enter + passed / ENTER }.clamp(0., 1.);
        left > 0.
    }

    /// paintScaledUserpic: the louder, the larger, from kUserpicMinScale
    fn scale(&self) -> f32 {
        1. - (1. - 0.8) * (1. - self.blobs.level.now) * self.enter
    }
}

/// paintComplexUserpic: the photo of somebody, which `draw` makes of a size, and
/// their voice behind it. It moves only while they are heard. Without
/// animations a ring says who speaks.
pub fn photo(
    heard: Option<&Rc<RefCell<Heard>>>,
    speaks: bool,
    silenced: bool,
    draw: impl FnOnce(f32) -> Div,
) -> Div {
    let place = div().relative().flex_none().size(px(PHOTO)).flex().items_center().justify_center();
    if STILL.load(Ordering::Relaxed) {
        let ring = div().absolute().inset(px(-4.)).rounded_full().border_2().border_color(c("windowBgActive"));
        return place.child(draw(PHOTO)).when(speaks, |el| el.child(ring));
    }
    let now = Instant::now();
    let alive = |heard: &&Rc<RefCell<Heard>>| heard.borrow_mut().pass(now);
    let Some(heard) = heard.filter(alive).cloned() else { return place.child(draw(PHOTO)) };
    let scale = heard.borrow().scale();
    let (tone, _) = heard.borrow_mut().tone.step(speaks as u8 as f32, anim::FADE_WRAP_DURATION, now);
    let color = if silenced {
        c("groupCallMemberMutedIcon")
    } else {
        anim::mix(c("groupCallMemberInactiveStatus"), c("groupCallMemberActiveStatus"), tone)
    };
    let shapes = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for (shape, kind) in ROW.iter().enumerate() {
                let path = heard.borrow().blobs.outline(shape, kind, 1., bounds.center());
                if let Some(Ok(path)) = path.map(PathBuilder::build) {
                    window.paint_path(path, color.opacity(kind.alpha));
                }
            }
            window.request_animation_frame();
        },
    );
    place.child(shapes.absolute().size_full()).child(draw(PHOTO * scale))
}

/// What the button of the own microphone says
#[derive(Clone, Copy, PartialEq)]
pub enum Tone {
    Live,
    Muted,
    /// An administrator has to allow to speak.
    Forced,
}

/// What moves in the button of the own microphone
pub struct Own {
    blobs: Blobs,
    /// Whether the call is connected: the shapes come out then
    enter: Run,
    live: Run,
    forced: Run,
}

impl Own {
    pub fn new() -> Self {
        let blobs = Blobs::new(&OWN, Instant::now());
        Self { blobs, enter: Run::at(0.), live: Run::at(0.), forced: Run::at(0.) }
    }

    pub fn hear(&mut self, level: f32) {
        if level != self.blobs.level.to {
            self.blobs.level.go(level);
        }
    }
}

/// CallMuteButton::refreshGradients: from the upper right to the lower left,
/// between the points of the circle at 45 degrees, for something `side` wide
fn sweep((from, to): (Hsla, Hsla), side: f32) -> Background {
    let half = CIRCLE / 2. / (side * SQRT_2);
    linear_gradient(225., linear_color_stop(from, 0.5 - half), linear_color_stop(to, 0.5 + half))
}

/// BlobsWidget: the button of the own microphone with its light and its shapes.
/// Telegram Desktop moves them all the time, here they rest while it is quiet.
pub fn button(own: &Rc<RefCell<Own>>, connected: bool, tone: Tone, icon: impl IntoElement) -> AnyElement {
    let (now, still) = (Instant::now(), STILL.load(Ordering::Relaxed));
    let mut state = own.borrow_mut();
    let passed = ms(state.blobs.last, now);
    state.blobs.last = now;
    // kBlobsScaleEnterDuration and kSwitchStateDuration
    let (enter, comes) = state.enter.step(connected as u8 as f32, 400, now);
    let (live, turns) = state.live.step((tone == Tone::Live) as u8 as f32, anim::UNIVERSAL_DURATION, now);
    let (forced, locks) = state.forced.step((tone == Tone::Forced) as u8 as f32, anim::UNIVERSAL_DURATION, now);
    let sounds = state.blobs.level.now != 0. || state.blobs.level.to != 0.;
    let moves = !still && (comes || turns || locks || sounds);
    if moves {
        state.blobs.pass(&OWN, passed);
    }
    let outer = if connected { anim::ease_out_back(enter) } else { 1. - anim::ease_in_circ(1. - enter) };
    let level = if still { 0. } else { state.blobs.level.now };
    drop(state);
    let from = anim::mix(c("groupCallMuted1"), c("groupCallLive1"), live);
    let to = anim::mix(c("groupCallMuted2"), c("groupCallLive2"), live);
    // Colors: only who may not speak has a third colour in the middle.
    let color = |free, forced_color| anim::mix(c("windowBgOver"), anim::mix(free, c(forced_color), forced), enter);
    let first = color(from, "groupCallForceMuted3");
    let middle = color(anim::mix(from, to, 0.5), "groupCallForceMuted2");
    let last = color(to, "groupCallForceMuted1");
    // ponytail: without the middle one, the shapes hardly show around a button that is mute
    let colors = (first, last);
    // GPUI has gradients of two colours, so the second half lies over the first.
    let half = CIRCLE / 2. / (CIRCLE * SQRT_2);
    let halves = [
        [linear_color_stop(first, 0.5 - half), linear_color_stop(middle, 0.5)],
        [linear_color_stop(last.opacity(0.), 0.5), linear_color_stop(last, 0.5 + half)],
    ];
    let [below, above] = halves.map(|[from, to]| linear_gradient(225., from, to));
    // A light of kGlowAlpha in the middle and of nothing where it ends, seen
    // from the edge of the circle on; it grows from kGlowMinScale.
    let reach = GLOW * (0.6 + 0.4 * level);
    let light = anim::mix(from, c("groupCallForceMuted2"), forced)
        .opacity(2. * 150. / 255. * (1. - CIRCLE / 2. / reach) * enter);
    let glow = BoxShadow::new(px(0.), px(0.), light).blur_radius(px((reach - CIRCLE / 2.) / 2.));
    let own = own.clone();
    let shapes = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            for (shape, kind) in OWN.iter().enumerate().filter(|_| !still) {
                let path = own.borrow().blobs.outline(shape, kind, outer, bounds.center());
                if let Some(Ok(path)) = path.map(PathBuilder::build) {
                    let size = kind.min_scale + (1. - kind.min_scale) * level;
                    let side = (kind.radius.0 + kind.radius.1) * size * outer;
                    window.paint_path(path, sweep(colors, side).opacity(kind.alpha));
                }
            }
            if moves {
                window.request_animation_frame();
            }
        },
    );
    let around = |el: Div| el.absolute().inset_0().rounded_full();
    div()
        .relative()
        .flex_none()
        .size(px(CIRCLE))
        .child(around(div()).shadow(vec![glow]))
        .child(shapes.absolute().size_full())
        .child(
            around(div())
                .bg(below)
                .flex()
                .items_center()
                .justify_center()
                .child(around(div()).bg(above))
                .child(icon),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn a_voice_comes_and_goes() {
        let start = Instant::now();
        let at = |ms: u64| start + Duration::from_millis(ms);
        let mut heard = Heard::new(start);
        heard.hear(1., start);
        // The photo gets small at once and grows with the loudness.
        (1..=16).for_each(|i| assert!(heard.pass(at(i * 16))));
        assert_eq!((heard.enter, heard.blobs.level.now, heard.scale()), (1., 1., 1.));
        heard.hear(0., at(256));
        (17..=40).for_each(|i| assert!(heard.pass(at(i * 16))));
        assert_eq!((heard.blobs.level.now, heard.scale()), (0., 0.8));
        // It is whole again when the voice is forgotten.
        assert!(heard.pass(at(1375)));
        assert_eq!((heard.enter, heard.scale()), (0.5, 0.9));
        assert!(!heard.pass(at(1600)));
        assert_eq!(heard.scale(), 1.);
        // A murmur does not bring it back, a word does.
        heard.hear(0.1, at(2000));
        assert!(!heard.pass(at(2010)));
        heard.hear(0.5, at(2020));
        assert!(heard.pass(at(2030)));
    }
}
