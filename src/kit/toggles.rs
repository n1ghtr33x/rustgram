//! A check mark, a radio button and a switch as checkbox.cpp of Telegram
//! Desktop draws them: every change takes universalDuration, linearly.

use crate::kit::{
    anim::{self, Follow},
    icons::icon,
    theme::c,
};
use gpui::{Div, ElementId, SharedString, div, prelude::*, px};

/// CheckView with defaultCheck: a square of 22 with a line of 2 and corners
/// of roundRadiusSmall. Its frame and its filling change colour, and its
/// mark, defaultCheckboxIcon, is there at once.
pub fn check(on: bool, scale: f32) -> Follow<Div, 1> {
    let square = div().flex_none().relative().size(px(22.)).rounded(px(3.)).border_2();
    anim::follow("check", [f32::from(on)], anim::UNIVERSAL_DURATION, square, move |el, [t]| {
        let fg = anim::mix(c("checkboxFg"), c("windowBgActive"), t);
        // The mark lies at (4, 7) of the square, which is (2, 5) inside its frame.
        let mark = || icon("default_checkbox_check", c("overviewCheckFgActive"), scale).absolute().left(px(2.)).top(px(5.));
        el.border_color(fg).bg(fg.opacity(t)).when(t > 0., |el| el.child(mark()))
    })
}

/// RadioView with defaultRadio: a ring of 20 in a place of 22, and a dot that
/// grows to 10.
pub fn radio(id: impl Into<ElementId>, on: bool) -> Follow<Div, 1> {
    let place = div().flex_none().relative().size(px(22.));
    anim::follow(id, [f32::from(on)], anim::UNIVERSAL_DURATION, place, |el, [t]| {
        let fg = anim::mix(c("checkboxFg"), c("windowBgActive"), t);
        let ring = div().absolute().left(px(1.)).top(px(1.)).size(px(20.)).rounded_full().border_2();
        // skip: the dot ends 6 from the edges of the place.
        let skip = 11. - 5. * t;
        let dot = div().absolute().left(px(skip)).top(px(skip)).size(px(22. - skip * 2.)).rounded_full();
        el.child(ring.border_color(fg)).when(t > 0., |el| el.child(dot.bg(fg)))
    })
}

/// infoProfileToggle
pub fn switch(id: impl Into<SharedString>, on: bool) -> Div {
    switch_of(id, on, "windowBgActive", "checkboxFg")
}

/// ToggleView with defaultToggle and the toggledFg and untoggledFg of its
/// place: a track of 28 by 14 and a knob of 16 with a frame of 2, which is
/// wider than the track. The knob slides while the colour changes.
pub fn switch_of(id: impl Into<SharedString>, on: bool, toggled: &'static str, untoggled: &'static str) -> Div {
    let look = move |el: Div, [t]: [f32; 1]| {
        let fg = anim::mix(c(untoggled), c(toggled), t);
        let track = div().absolute().left(px(3.)).top(px(3.)).w(px(28.)).h(px(14.)).rounded(px(7.));
        // The frame of the knob is drawn half outside of its 16.
        let knob = div().absolute().left(px(1. + 14. * t)).top(px(1.)).size(px(18.)).rounded_full().border_2();
        el.child(track.bg(fg)).child(knob.border_color(fg).bg(c("windowBg")))
    };
    let knob = anim::follow(id.into(), [f32::from(on)], anim::UNIVERSAL_DURATION, div().relative().size_full(), look);
    div().flex_none().w(px(34.)).h(px(20.)).child(knob)
}
