//! A column of values that is turned like a drum: VerticalDrumPicker of
//! ui/widgets/vertical_drum_picker.cpp, as the box for a period and the one
//! for the birthday have it.

use crate::{
    kit::anim,
    kit::theme::c,
    settings::account::Step,
    ui::{Rustgram, key_stop},
};
use gpui::{
    Context, Div, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, ScrollEvent, Stateful, canvas, div,
    prelude::*, px,
};
use std::time::Instant;

/// settingsWorkingHoursPicker and settingsWorkingHoursPickerItemHeight
const TALL: f32 = 200.;
const ROW: f32 = 40.;
/// st::fadeWrapDuration
const TURN: f32 = 200.;

#[derive(Clone, Debug, PartialEq)]
pub struct Wheel {
    count: usize,
    from: f32,
    to: f32,
    since: Instant,
    /// Where the mouse has taken it, what was in the middle then, and
    /// whether it has moved
    held: Option<(f32, f32, bool)>,
}

impl Wheel {
    pub fn new(count: usize, index: usize) -> Self {
        let at = index.min(count.saturating_sub(1)) as f32;
        Self { count, from: at, to: at, since: Instant::now(), held: None }
    }

    /// The chosen value
    pub fn index(&self) -> usize {
        self.to.round() as usize
    }

    /// What is in the middle now
    fn at(&self) -> f32 {
        self.from + (self.to - self.from) * anim::ease(anim::since(self.since) / TURN)
    }

    fn go(&mut self, to: f32) {
        self.from = self.at();
        self.to = to.round().clamp(0., self.count.saturating_sub(1) as f32);
        self.since = Instant::now();
    }

    pub fn turn(&mut self, by: i32) {
        self.go(self.to + by as f32);
    }

    /// Another number of values: a month has fewer days.
    pub fn fit(&mut self, count: usize) {
        if self.count != count {
            self.count = count;
            if self.index() >= count {
                self.go(count as f32);
            }
        }
    }

    fn drag(&mut self, y: f32) {
        let last = self.count.saturating_sub(1) as f32;
        if let Some((from, before, moved)) = &mut self.held {
            *moved |= (y - *from).abs() > 3.;
            if *moved {
                let at = (*before + (*from - y) / ROW).clamp(0., last);
                (self.from, self.to) = (at, at);
            }
        }
    }
}

/// The wheels of a box, side by side over the lines that mark the middle
pub fn wheels(all: Vec<Stateful<Div>>) -> Div {
    let line = |top: f32| div().absolute().left_0().right_0().top(px(top)).h(px(2.)).bg(c("activeLineFg"));
    div()
        .relative()
        .h(px(TALL))
        .flex()
        .child(line((TALL - ROW) / 2.))
        .child(line((TALL + ROW) / 2.))
        .children(all)
}

impl Rustgram {
    /// One wheel of the open box, the `which`th from the left. It takes as
    /// much of the width as its `part` is of all.
    pub fn wheel(
        &self,
        which: usize,
        part: f32,
        wheel: &Wheel,
        label: impl Fn(usize) -> String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let at = wheel.at();
        let moves = (at - wheel.to).abs() > 0.001;
        let middle = TALL / 2.;
        let rows = (0..wheel.count).filter(|i| (*i as f32 - at).abs() * ROW < middle).map(|i| {
            let from = (i as f32 - at) * ROW;
            // ponytail: values fade towards the edges but are not pressed
            // flat, since GPUI does not scale text along one side.
            div()
                .id(i)
                .absolute()
                .left_0()
                .right_0()
                .top(px(middle - ROW / 2. + from))
                .h(px(ROW))
                .flex()
                .items_center()
                .justify_center()
                .opacity(1. - from.abs() / middle)
                .child(label(i))
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        this.turn_wheel(which, cx, |wheel| {
                            if wheel.held.is_some_and(|(_, _, moved)| !moved) {
                                wheel.held = None;
                                wheel.go(i as f32);
                            }
                        })
                    }),
                )
        });
        let let_go = |wheel: &mut Wheel| {
            if wheel.held.take().is_some_and(|(_, _, moved)| moved) {
                wheel.go(wheel.to);
            }
        };
        let column = div()
            .id(("wheel", which))
            .relative()
            .h_full()
            .w(gpui::relative(part))
            .overflow_hidden()
            .text_size(px(14.))
            .cursor_pointer()
            .children(rows)
            .child(
                canvas(
                    move |_, window, _| {
                        if moves {
                            window.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute(),
            )
            .on_scroll(cx.listener(move |this, event: &ScrollEvent, _, cx| {
                cx.stop_propagation();
                let turned = event.delta.pixel_delta(px(20.)).y.as_f32();
                if turned != 0. {
                    this.turn_wheel(which, cx, |wheel| wheel.turn(-turned.signum() as i32));
                }
            }))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let y = event.position.y.as_f32();
                    this.turn_wheel(which, cx, |wheel| wheel.held = Some((y, wheel.at(), false)));
                }),
            )
            .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                if event.dragging() {
                    let y = event.position.y.as_f32();
                    this.turn_wheel(which, cx, |wheel| wheel.drag(y));
                }
            }))
            .on_mouse_up(MouseButton::Left, cx.listener(move |this, _, _, cx| this.turn_wheel(which, cx, let_go)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(move |this, _, _, cx| this.turn_wheel(which, cx, let_go)))
            .on_key_down(cx.listener(move |this, event: &KeyDownEvent, _, cx| {
                let by = match event.keystroke.key.as_str() {
                    "up" | "left" => -1,
                    "down" | "right" => 1,
                    "pageup" => -5,
                    "pagedown" => 5,
                    _ => return,
                };
                cx.stop_propagation();
                this.turn_wheel(which, cx, |wheel| wheel.turn(by));
            }));
        key_stop(column, "windowBgOver")
    }

    fn turn_wheel(&mut self, which: usize, cx: &mut Context<Self>, change: impl FnOnce(&mut Wheel)) {
        let Some(step) = self.form_step() else {
            self.business_wheel(which, change);
            return cx.notify();
        };
        match step {
            Step::Period { wheel } => change(wheel),
            Step::Away { wheels } => change(&mut wheels[which]),
            Step::Birthday { wheels } => {
                change(&mut wheels[which]);
                Self::birthday_turned(wheels);
            }
            _ => {}
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_wheel_stops_at_its_ends() {
        let mut wheel = Wheel::new(31, 40);
        assert_eq!(wheel.index(), 30);
        wheel.turn(5);
        assert_eq!(wheel.index(), 30);
        wheel.fit(28);
        assert_eq!(wheel.index(), 27);
        wheel.turn(-100);
        assert_eq!(wheel.index(), 0);
        // Half a row down shows the value before it.
        let mut wheel = Wheel::new(10, 5);
        wheel.held = Some((100., 5., false));
        wheel.drag(102.);
        assert_eq!(wheel.index(), 5);
        wheel.drag(100. + ROW * 1.2);
        assert_eq!(wheel.index(), 4);
    }
}
