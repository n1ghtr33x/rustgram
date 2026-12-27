//! The lock above the button that records: RecordLock and DrawLockCircle of
//! history_view_voice_record_bar.cpp.

use crate::kit::{icons::icon, shadow, theme::c};
use gpui::{Bounds, Div, PathBuilder, canvas, div, fill, point, prelude::*, px, size};

/// The width of historyRecordLockTopShadow and the height of historyRecordLockSize
pub const SIZE: (f32, f32) = (48., 133.);
/// historyRecordLockPosition: how far it is from the right edge and above the bar
pub const PLACE: (f32, f32) = (1., 22.);
/// historyRecordLockMargin, and the height of the round ends of its plate
const MARGIN: f32 = 4.;
const END: f32 = 20.;
/// historyRecordLockIconSize
const GLYPH: (f32, f32) = (14., 17.);
/// kLockArcAngle
const ANGLE: f32 = 15.;

/// How the lock looks at a moment
#[derive(Clone, Copy)]
pub struct Look {
    /// How far it is closed, from 0 to 1
    pub closed: f32,
    /// How far the closed lock has become the button that lets the
    /// recording wait (lockToStopProgress)
    pub stop: f32,
    /// How far that button has become the one that goes on recording
    /// (pauseToInputProgress)
    pub input: f32,
    /// Whether a round message is recorded
    pub circle: bool,
}

/// Where the plate of the lock is inside its place: its top and its height.
/// Open, it hangs lower and is long; closed, it is a circle at the top, which
/// goes down to the bar as it becomes a button.
pub fn plate(look: Look) -> (f32, f32) {
    let room = SIZE.1 - 2. * (MARGIN + END);
    let below = (room * look.closed).round();
    let above = (SIZE.1 / 4.).floor() * (1. - look.closed);
    let down = if look.closed >= 1. { room * look.stop } else { 0. };
    (above.round() + down.round(), SIZE.1 - above.round() - below)
}

/// The lock in a place of `SIZE`.
pub fn lock(look: Look, scale: f32) -> Div {
    let (top, height) = plate(look);
    let fg = c("historyToDownFg");
    // lockTranslation: the sign lies in the middle of the upper end of the plate
    let (left, sign_top) = ((SIZE.0 - GLYPH.0) / 2., top + MARGIN + ((2. * END - GLYPH.1) / 2.).floor());
    let stop = if look.closed >= 1. { look.stop } else { 0. };
    let mix = move |from: f32, to: f32| from + (to - from) * stop;
    // The body of the lock becomes the two bars of a pause.
    let (wide, tall) = (mix(GLYPH.0, 12.), mix(9., 12.));
    let body_top = mix(GLYPH.1 - 9., ((GLYPH.1 - tall) / 2.).round());
    let apart = mix(0., wide / 2. + 2.);
    let closed = look.closed;
    let sign = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let origin = bounds.origin;
            let bar = |from: f32, to: f32, window: &mut gpui::Window| {
                let at = origin + point(px((GLYPH.0 - wide) / 2. + from), px(body_top));
                let round = mix(2., 3.).min((to - from) / 2.);
                let bar = Bounds::new(at, size(px(to - from), px(tall)));
                window.paint_quad(fill(bar, fg.opacity(1. - look.input)).corner_radii(px(round)));
            };
            bar(0., wide - apart, window);
            bar(apart, wide, window);
            // The shackle: thinner and deeper in the body as the lock becomes a pause.
            let line = 2. * (1. - stop);
            if line < 0.1 {
                return;
            }
            let hinge = (GLYPH.0 - 3., body_top + stop * 10.);
            let angle = if closed > 0. && closed < 1. { (ANGLE * closed).to_radians() } else { 0. };
            let (sin, cos) = angle.sin_cos();
            let at = |x: f32, y: f32| {
                origin + point(px(hinge.0 + x * cos - y * sin), px(hinge.1 + x * sin + y * cos))
            };
            let mut path = PathBuilder::stroke(px(line));
            path.move_to(at(0., 1.));
            path.line_to(at(0., -4.));
            for step in 1..=12 {
                let turn = step as f32 / 12. * std::f32::consts::PI;
                path.line_to(at(-4. + 4. * turn.cos(), -4. - 4. * turn.sin()));
            }
            // Its free end comes down to the body once it is closed.
            path.line_to(at(-8., if closed >= 1. { -3. + 3. * stop } else { -3. }));
            if let Ok(path) = path.build() {
                window.paint_path(path, fg);
            }
        },
    );
    div()
        .relative()
        .w(px(SIZE.0))
        .h(px(SIZE.1))
        .child(
            div()
                .absolute()
                .left(px(MARGIN))
                .top(px(top + MARGIN))
                .w(px(SIZE.0 - 2. * MARGIN))
                .h(px(height - 2. * MARGIN))
                .rounded(px(END))
                .bg(c("historyToDownBg"))
                .shadow(shadow::button()),
        )
        .when(closed < 1., |el| {
            // historyRecordLockArrow, half over the lower end of the plate
            let arrow = icon("recorded_lock_arrow", fg, scale).absolute().left(px(12.)).top(px(top + height - MARGIN - END - 12.));
            el.child(arrow.opacity(1. - closed))
        })
        .child(sign.absolute().left(px(left)).top(px(sign_top)).w(px(GLYPH.0)).h(px(GLYPH.1)))
        .when(look.input > 0., |el| {
            // historyRecordLockInput and Round, in the middle of the bars
            let name = if look.circle { "recorded_lock_round" } else { "recorded_lock_mic" };
            let middle = (left + GLYPH.0 / 2., sign_top + body_top + tall / 2.);
            el.child(icon(name, fg, scale).absolute().left(px(middle.0 - 12.)).top(px(middle.1 - 12.)).opacity(look.input))
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_plate_closes_into_a_circle_and_goes_down_to_the_bar() {
        let look = |closed, stop| Look { closed, stop, input: 0., circle: false };
        // Open: a quarter of the height is free above it.
        assert_eq!(plate(look(0., 0.)), (33., 100.));
        // Closed: as tall as it is wide, at the top.
        assert_eq!(plate(look(1., 0.)), (0., SIZE.0));
        // As a button it stands right above the bar.
        assert_eq!(plate(look(1., 1.)), (SIZE.1 - SIZE.0, SIZE.0));
        // An open lock does not go down, whatever is asked.
        assert_eq!(plate(look(0.5, 1.)).0, 17.);
    }
}
