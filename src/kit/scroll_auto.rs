//! Scrolling with the middle button: from where it was pressed the list goes
//! on by itself, the faster the farther away the pointer is.
//! middle_click_autoscroll.cpp of Telegram Desktop.

use super::State;
use crate::kit::theme::c;
use gpui::{Bounds, Hsla, PathBuilder, Pixels, Point, Window, fill, point, px, size};
use std::{
    cell::RefCell,
    rc::Weak,
    time::{Duration, Instant},
};

/// Deadzone: so near to the press nothing moves
const DEAD: f32 = 6.;
/// middleClickAutoscrollSpeedScale and middleClickAutoscrollMaxSpeed
const SPEED: f32 = 30.;
const MOST: f32 = 7200.;
/// kHoldToToggleThreshold: a longer press lasts until the button is let go
const HOLD: Duration = Duration::from_millis(220);
/// How large the picture is
const SIZE: f32 = 27.;

thread_local! {
    /// The bar whose list goes by itself: the mouse is one for all windows.
    static NOW: RefCell<Weak<RefCell<State>>> = const { RefCell::new(Weak::new()) };
}

pub(super) fn note(state: Weak<RefCell<State>>) {
    NOW.set(state);
}

/// Esc ends it. Returns whether there was anything to end.
pub fn stop_auto(window: &mut Window) -> bool {
    let state = NOW.take().upgrade();
    let ended = state.is_some_and(|state| state.borrow_mut().going.take().is_some());
    if ended {
        window.refresh();
    }
    ended
}

pub(super) struct Going {
    from: Point<Pixels>,
    /// While the button that began it has not been let go
    pressed: Option<Instant>,
    last: Instant,
    /// What was not a whole pixel yet
    rest: f32,
    /// Whether the list moves, and the window has to be drawn again and again.
    /// Near the press and at an end of the list it waits for the mouse.
    pub moves: bool,
    /// Whether the window had the user when it began: it ends when the
    /// window loses the user.
    awake: bool,
}

/// How far a list goes in a second, by how far the pointer is from the press
fn speed(away: f32) -> f32 {
    ((away.abs() - DEAD).max(0.) * SPEED).min(MOST).copysign(away)
}

impl Going {
    pub fn new(from: Point<Pixels>, window: &Window) -> Self {
        let now = Instant::now();
        Self { from, pressed: Some(now), last: now, rest: 0., moves: false, awake: window.is_window_active() }
    }

    /// The button is let go. Returns whether it was the one that began it,
    /// and whether that ends it.
    pub fn release(&mut self) -> (bool, bool) {
        let pressed = self.pressed.take();
        (pressed.is_some(), pressed.is_some_and(|at| at.elapsed() >= HOLD))
    }

    pub fn is_over(&self, window: &Window) -> bool {
        self.awake && !window.is_window_active()
    }

    /// By how many pixels the list goes in this frame
    pub fn step(&mut self, mouse: Pixels, now: Instant) -> f32 {
        let speed = speed((mouse - self.from.y).as_f32());
        // The time that it has stood does not count.
        let past = if self.moves { now.duration_since(self.last).as_secs_f32().min(0.1) } else { 0. };
        (self.last, self.moves) = (now, speed != 0.);
        self.rest += speed * past;
        let whole = self.rest.trunc();
        self.rest -= whole;
        whole
    }

    /// The cursor of Telegram Desktop.
    /// ponytail: GPUI has no cursors of one's own (`CursorStyle`) and none
    /// that is not seen, so the picture stays where the button was pressed.
    pub fn draw(&self, mouse: Pixels, window: &mut Window) {
        let away = speed((mouse - self.from.y).as_f32());
        let circle = |inset: f32, color: Hsla| {
            let origin = self.from - point(px(SIZE / 2. - inset), px(SIZE / 2. - inset));
            let side = SIZE - 2. * inset;
            fill(Bounds::new(origin, size(px(side), px(side))), color).corner_radii(px(side / 2.))
        };
        let still = away == 0.;
        let color = c(if still { "windowSubTextFg" } else { "windowFg" }).opacity(210. / 255.);
        if still {
            window.paint_quad(circle(0.5, c("windowBg").opacity(240. / 255.)).border_widths(px(1.5)).border_color(color));
        }
        window.paint_quad(circle(11., color));
        for down in [-1., 1.] {
            if away * down < 0. {
                continue;
            }
            // arrowGap, headHalfWidth, headHeight and the stroke of 2
            let tip = self.from + point(px(0.), px(down * 8.5));
            let mut path = PathBuilder::stroke(px(2.));
            path.move_to(tip + point(px(-4.5), px(-down * 3.5)));
            path.line_to(tip);
            path.line_to(tip + point(px(4.5), px(-down * 3.5)));
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_farther_the_faster() {
        assert_eq!([speed(0.), speed(6.), speed(-6.)].map(f32::abs), [0.; 3]);
        assert_eq!([speed(16.), speed(-16.)], [300., -300.]);
        assert_eq!([speed(9000.), speed(-9000.)], [MOST, -MOST]);
        let begin = Instant::now();
        let from = point(px(50.), px(100.));
        let mut going = Going { from, pressed: Some(begin), last: begin, rest: 0., moves: false, awake: false };
        let at = |ms| begin + Duration::from_millis(ms);
        // Near the press nothing is drawn, and the wait makes no leap.
        assert_eq!((going.step(px(103.), at(0)), going.moves), (0., false));
        assert_eq!((going.step(px(107.), at(5000)), going.moves), (0., true));
        // A slow one goes a pixel now and then, and loses nothing.
        let frames = (1..=50).map(|n| going.step(px(107.), at(5000 + 10 * n)));
        assert!((frames.sum::<f32>() - 15.).abs() <= 1.);
        // A short press goes on, and only its own button is told of.
        assert_eq!([going.release(), going.release()], [(true, false), (false, false)]);
    }
}
