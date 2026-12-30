//! The soft shapes that move with the voices of a group call: around those who
//! speak (calls_group_members_row.cpp), around the button of the own
//! microphone (call_mute_button.cpp) and under the bar over the chats
//! (calls_top_bar.cpp).

use crate::{
    kit::anim::{self, Run, STILL},
    kit::theme::c,
    media::blobs::{Blobs, Kind, Level},
};
use gpui::{
    AnyElement, Background, Bounds, BoxShadow, Canvas, ContentMask, Div, Hsla, PathBuilder, Pixels, Window,
    canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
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
    /// Under the bar over the chats
    waves: Waves,
}

impl Own {
    /// Whether the waves have come to rest and nobody waits for a voice yet.
    /// From then on somebody does, until `heard`.
    pub fn rests(&mut self) -> bool {
        self.waves.calm() && !std::mem::replace(&mut self.waves.waits, true)
    }

    pub fn heard(&mut self) {
        self.waves.waits = false;
    }

    pub fn new() -> Self {
        let now = Instant::now();
        let blobs = Blobs::new(&OWN, now);
        Self { blobs, enter: Run::at(0.), live: Run::at(0.), forced: Run::at(0.), waves: Waves::new(now) }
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

/// What the bar over the chats says: BarState
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Bar {
    Connecting,
    Live,
    Muted,
    Forced,
}

/// Where the middle one of three colours stands
const MIDDLE: f32 = 0.35;

impl Bar {
    /// Colors of calls_top_bar.cpp, from the left to the right. The middle one
    /// belongs to a bar that is mute; the others have theirs on the way.
    fn colors(self) -> [Hsla; 3] {
        let two = |from, to| [c(from), anim::mix(c(from), c(to), MIDDLE), c(to)];
        match self {
            Self::Connecting => [c("callBarBgMuted"); 3],
            Self::Live => two("groupCallLive1", "groupCallLive2"),
            Self::Muted => two("groupCallMuted1", "groupCallMuted2"),
            Self::Forced => ["groupCallForceMutedBar1", "groupCallForceMutedBar2", "groupCallForceMutedBar3"].map(c),
        }
    }
}

/// LinearBlobs of the bar: into how many parts a wave is divided
/// (kWaveSegments), its maxRadius, speedScale and alpha
const WAVES: [(usize, f32, f32, f32); 3] = [(5, 4., 0.3, 1.), (7, 12., 0.7, 76. / 255.), (8, 12., 0.7, 76. / 255.)];
/// groupCallMinorBlobIdleRadius: how far the waves reach while it is quiet
const IDLE: f32 = 3.;
/// maxRadius: how far they reach at most
pub const REACH: f32 = 12.;

/// One end of a part of a wave
#[derive(Clone, Copy, Default)]
struct Node {
    progress: f32,
    speed: f32,
    now: f32,
    next: f32,
}

impl Node {
    /// LinearBlob::radiusAt
    fn at(&self) -> f32 {
        self.now + (self.next - self.now) * self.progress
    }
}

/// The waves under the bar over the chats: LinearBlobs with TopDown
struct Waves {
    shapes: [Vec<Node>; 3],
    level: Level,
    last: Instant,
    seed: u32,
    /// How far they have gone back under the bar
    hidden: Run,
    /// The colours that the bar had and has, and since when
    bar: (Bar, Bar, Instant),
    /// Whether somebody waits for a voice while they rest
    waits: bool,
}

impl Waves {
    fn new(now: Instant) -> Self {
        let shapes = WAVES.map(|(parts, ..)| vec![Node::default(); parts + 1]);
        let bar = (Bar::Connecting, Bar::Connecting, now);
        let mut waves = Self { shapes, level: Level::default(), last: now, seed: 0x1B87_3593, hidden: Run::at(1.), bar, waits: false };
        for shape in 0..WAVES.len() {
            for node in 0..waves.shapes[shape].len() {
                // The second time fills what it is now, the first what comes next.
                waves.renew(shape, node, IDLE);
                waves.renew(shape, node, IDLE);
            }
        }
        waves
    }

    /// RandomAdditional: hundredths from 0 up to 1
    fn random(&mut self) -> f32 {
        self.seed = self.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.seed >> 16) as f32 % 100. / 100.
    }

    /// generateSingleValues and generateTwoValues of LinearBlob
    fn renew(&mut self, shape: usize, node: usize, most: f32) {
        let (speed, next) = (0.017 + 0.003 * self.random(), self.random() * most);
        let node = &mut self.shapes[shape][node];
        *node = Node { progress: 0., speed, now: node.next, next };
    }

    /// LinearBlobs::setLevel, with kBlobLevelDuration
    fn hear(&mut self, level: f32) {
        let level = level.min(1.);
        if level != self.level.to {
            self.level.go(level);
            self.level.step = (level - self.level.now) / 250.;
        }
    }

    /// LinearBlobs::updateLevel, `ms` later
    fn pass(&mut self, ms: f32) {
        // kRateLimit: a late frame counts as one
        let ms = if ms > 20. { 17. } else { ms };
        self.level.pass(ms);
        let level = self.level.now;
        for (shape, (_, most, scale, _)) in WAVES.iter().enumerate() {
            for i in 0..self.shapes[shape].len() {
                let node = &mut self.shapes[shape][i];
                // kMinSpeed
                node.progress += (0.8 + level * SPEED * scale) * node.speed * ms / (1000. / 60.);
                if node.progress >= 1. {
                    self.renew(shape, i, IDLE + (most - IDLE) * level);
                }
            }
        }
    }

    /// Whether nobody is heard and the last loud wave has gone
    fn calm(&self) -> bool {
        let low = |node: &Node| node.now <= IDLE && node.next <= IDLE;
        self.level.now == 0. && self.level.to == 0. && self.shapes.iter().flatten().all(low)
    }

    /// The colours of the bar now, and whether they are changing: the
    /// gradients of _switchStateAnimation.
    fn colors(&mut self, bar: Bar, now: Instant) -> ([Hsla; 3], bool) {
        if bar != self.bar.1 {
            self.bar = (self.bar.1, bar, now);
        }
        let t = anim::progress(self.bar.2, anim::UNIVERSAL_DURATION);
        let (from, to) = (self.bar.0.colors(), self.bar.1.colors());
        (std::array::from_fn(|i| anim::mix(from[i], to[i], t)), t < 1.)
    }
}

/// Paints with three colours from the left to the right of `place`. GPUI has
/// gradients of two, so each half is painted for itself.
fn pour(place: Bounds<Pixels>, colors: [Hsla; 3], window: &mut Window, paint: impl Fn(Background, &mut Window)) {
    let [first, middle, last] = colors;
    let split = place.left() + place.size.width * MIDDLE;
    let part = |from, till| Bounds::from_corners(point(from, place.top()), point(till, place.bottom()));
    let halves = [
        (part(place.left(), split), [linear_color_stop(first, 0.), linear_color_stop(middle, MIDDLE)]),
        (part(split, place.right()), [linear_color_stop(middle, MIDDLE), linear_color_stop(last, 1.)]),
    ];
    for (bounds, [from, to]) in halves {
        window.with_content_mask(Some(ContentMask { bounds }), |window| paint(linear_gradient(90., from, to), window));
    }
}

/// TopBar::paintEvent: the ground of the bar over the chats
pub fn ground(own: &Rc<RefCell<Own>>, bar: Bar) -> Canvas<()> {
    let own = own.clone();
    let paint = move |place: Bounds<Pixels>, _: (), window: &mut Window, _: &mut gpui::App| {
        let (colors, moves) = own.borrow_mut().waves.colors(bar, Instant::now());
        pour(place, colors, window, |color, window| window.paint_quad(fill(place, color)));
        if moves {
            window.request_animation_frame();
        }
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

/// How loud the loudest one is that is heard at the moment: levelUpdates
pub fn loudest<'a>(own: &Own, heard: impl Iterator<Item = &'a Rc<RefCell<Heard>>>) -> f32 {
    let now = Instant::now();
    let level = |heard: &Rc<RefCell<Heard>>| {
        let heard = heard.borrow();
        if ms(heard.spoke, now) < KEPT { heard.blobs.level.to } else { 0. }
    };
    heard.map(level).fold(own.blobs.level.to, f32::max)
}

/// TopBar::initBlobsUnder: the waves that hang from the bar over the chats.
/// Telegram Desktop moves them all the time, here they rest while it is quiet.
/// They are not there without animations.
pub fn waves(own: &Rc<RefCell<Own>>, bar: Bar, shown: bool, level: f32) -> Option<Canvas<()>> {
    if STILL.load(Ordering::Relaxed) {
        return None;
    }
    let own = own.clone();
    let paint = move |place: Bounds<Pixels>, _: (), window: &mut Window, _: &mut gpui::App| {
        let now = Instant::now();
        let mut state = own.borrow_mut();
        let waves = &mut state.waves;
        waves.hear(if shown { level } else { 0. });
        // kHideBlobsDuration
        let (hidden, slides) = waves.hidden.step(f32::from(!shown), 500, now);
        let passed = ms(waves.last, now);
        waves.last = now;
        let calm = waves.calm();
        if !calm {
            waves.pass(passed);
        }
        if slides || !calm {
            window.request_animation_frame();
        }
        if hidden >= 1. {
            return;
        }
        let (colors, _) = waves.colors(bar, now);
        let top = place.top() - px(REACH * hidden);
        for (nodes, (parts, _, _, alpha)) in waves.shapes.iter().zip(&WAVES) {
            let step = place.size.width / *parts as f32;
            let at = |i: usize| point(place.left() + step * i as f32, top + px(nodes[i].at()));
            // LinearBlob::paint
            let mut path = PathBuilder::fill();
            path.move_to(point(place.right(), top));
            path.line_to(point(place.left(), top));
            path.line_to(at(0));
            for i in 1..nodes.len() {
                let (from, to) = (at(i - 1), at(i));
                let middle = from.x + (to.x - from.x) / 2.;
                path.cubic_bezier_to(to, point(middle, from.y), point(middle, to.y));
            }
            path.close();
            let Ok(path) = path.build() else { continue };
            let colors = colors.map(|color| color.opacity(alpha * (1. - hidden)));
            pour(place, colors, window, |color, window| window.paint_path(path.clone(), color));
        }
    };
    Some(canvas(|_, _, _| (), paint))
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

    #[test]
    fn the_waves_under_the_bar_rest_when_it_is_quiet() {
        let mut waves = Waves::new(Instant::now());
        assert!(waves.calm());
        waves.hear(1.);
        (0..120).for_each(|_| waves.pass(16.));
        let far = |waves: &Waves| waves.shapes.iter().flatten().map(Node::at).fold(0., f32::max);
        assert!(waves.level.now == 1. && !waves.calm());
        assert!((IDLE..=REACH).contains(&far(&waves)), "{}", far(&waves));
        // The major wave stays low all the time.
        assert!(waves.shapes[0].iter().all(|node| node.at() <= 4.));
        waves.hear(0.);
        let steps = (0..600).take_while(|_| {
            waves.pass(16.);
            !waves.calm()
        });
        assert!((60..300).contains(&steps.count()));
        assert!(far(&waves) <= IDLE);
    }
}
