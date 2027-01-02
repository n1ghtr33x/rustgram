//! The colours of Premium: ui/effects/premium_graphics.cpp, premium_bubble.cpp

use crate::{kit::{icons::icon, theme::c}, messages::reactions::pixels};
use gpui::{
    Background, Div, FontWeight, Hsla, PathBuilder, Window, canvas, div, linear_color_stop, linear_gradient, point,
    prelude::*, px, relative,
};

fn between(from: &str, to: &str) -> Background {
    linear_gradient(90., linear_color_stop(c(from), 0.), linear_color_stop(c(to), 1.))
}

/// ButtonGradientStops, behind everything else in its parent. GPUI knows only
/// two colours of a gradient, so two parts of it lie side by side.
pub fn gradient(radius: f32) -> Div {
    gradient_ends(radius, radius)
}

fn gradient_ends(start: f32, stop: f32) -> Div {
    let part = |from, to| div().h_full().bg(between(from, to));
    div()
        .absolute()
        .inset_0()
        .flex()
        .child(part("premiumButtonBg1", "premiumButtonBg2").w(relative(0.6)).rounded_l(px(start)))
        .child(part("premiumButtonBg2", "premiumButtonBg3").flex_1().rounded_r(px(stop)))
}

/// The big star of the page about Premium: white over the colours, or in them
pub fn star(white: bool) -> Div {
    const WIDE: f32 = 84.;
    const PARTS: usize = 21;
    let place = div().relative().w(px(WIDE)).h(px(81.));
    if white {
        return place.child(icon("settings_premium_cover", c("premiumButtonFg"), pixels()));
    }
    // An icon has one colour, so narrow strips of it make the gradient.
    let strip = WIDE / PARTS as f32;
    place.children((0..PARTS).map(|at| {
        let left = at as f32 * strip;
        let color = mixed(&[(0., "premiumButtonBg1"), (0.6, "premiumButtonBg2"), (1., "premiumButtonBg3")], left / WIDE);
        div().absolute().left(px(left)).top_0().w(px(strip)).h_full().overflow_hidden().child(
            icon("settings_premium_cover", color, pixels()).absolute().left(px(-left)).top_0(),
        )
    }))
}

/// A part of FullHeightGradientStops: the colour of a row by its place from
/// 0 to 1 among all of them
pub fn height_color(at: f32) -> Hsla {
    const STOPS: [(f32, &str); 5] =
        [(0., "premiumIconBg1"), (0.28, "premiumIconBg2"), (0.55, "premiumButtonBg2"), (0.75, "premiumButtonBg1"), (1., "premiumIconBg3")];
    mixed(&STOPS, at)
}

fn mixed(stops: &[(f32, &str)], at: f32) -> Hsla {
    let next = stops.iter().position(|(stop, _)| *stop >= at).unwrap_or(stops.len() - 1).max(1);
    let ((from, low), (to, high)) = (stops[next - 1], stops[next]);
    let t = ((at - from) / (to - from)).clamp(0., 1.);
    let (a, b) = (gpui::Rgba::from(c(low)), gpui::Rgba::from(c(high)));
    let mix = |a: f32, b: f32| a + (b - a) * t;
    gpui::Rgba { r: mix(a.r, b.r), g: mix(a.g, b.g), b: mix(a.b, b.b), a: mix(a.a, b.a) }.into()
}

/// PremiumBubble
pub struct Look {
    height: f32,
    /// On the left of the sign, and on the right of the words
    pads: (f32, f32),
    tail: (f32, f32),
    font: f32,
}

/// defaultPremiumBubble and boostBubble
pub const LIMIT: Look = Look { height: 40., pads: (14., 14.), tail: (21., 7.), font: 19. };
pub const BOOST: Look = Look { height: 32., pads: (7., 11.), tail: (14., 6.), font: 16. };

/// The bubble with a sign and a number over a line of `room`, where `part` of
/// it is taken: AddBubbleRow
pub fn bubble(sign: &'static str, words: &str, part: f32, room: f32, look: &Look) -> Div {
    // ponytail: digits are taken for 0.58 of the font each, a measured text if a number ever looks off
    let wide = look.pads.0 + 24. + 3. + words.chars().count() as f32 * look.font * 0.58 + look.pads.1;
    let middle = part.clamp(0., 1.) * room;
    let left = (middle - wide / 2.).clamp(0., (room - wide).max(0.));
    let (tail, high) = look.tail;
    // The tail stays under the round end of the bubble.
    let inside = (middle - left).clamp(look.height / 2., wide - look.height / 2.) - tail / 2.;
    let color = c("premiumButtonBg2");
    let point_down = canvas(
        |_, _, _| (),
        move |area, (), window: &mut Window, _| {
            let mut path = PathBuilder::fill();
            path.move_to(area.origin);
            path.line_to(point(area.right(), area.top()));
            path.line_to(point(area.center().x, area.bottom()));
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, color);
            }
        },
    );
    div().relative().w(px(room)).h(px(look.height + high)).child(
        div()
            .absolute()
            .left(px(left))
            .w(px(wide))
            .h(px(look.height))
            .flex()
            .items_center()
            .justify_center()
            .child(gradient(look.height / 2.))
            .child(point_down.absolute().left(px(inside)).top(px(look.height - 0.5)).w(px(tail)).h(px(high + 0.5)))
            .child(
                div()
                    .relative()
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .text_color(c("premiumButtonFg"))
                    .text_size(px(look.font))
                    .child(icon(sign, c("premiumButtonFg"), pixels()))
                    .child(words.to_string()),
            ),
    )
}

/// AddLimitRow: two sides of one line with words at the ends of each. `part`
/// of it belongs to the first side, and `first` tells which one has the colours.
pub fn line(left: (&str, &str), right: (&str, &str), part: f32, first: bool) -> Div {
    const RADIUS: f32 = 5.; // premiumLineRadius
    let part = part.clamp(0., 1.);
    let side = |words: (&str, &str), on: bool, ends: (bool, bool)| {
        let radius = |end: bool| if end { RADIUS } else { 0. };
        let (start, stop) = (radius(ends.0), radius(ends.1));
        let back = match on {
            true => gradient_ends(start, stop),
            false => div().absolute().inset_0().rounded_l(px(start)).rounded_r(px(stop)).bg(c("windowBgOver")),
        };
        let words = [words.0, words.1].map(|text| div().relative().child(text.to_string()));
        div()
            .relative()
            .h_full()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .items_center()
            .justify_between()
            .px(px(11.)) // premiumLineTextSkip
            .text_color(c(if on { "premiumButtonFg" } else { "windowFg" }))
            .font_weight(FontWeight::SEMIBOLD)
            .whitespace_nowrap()
            .child(back)
            .children(words)
    };
    // requestsAcceptButton.height
    div()
        .w_full()
        .h(px(28.))
        .flex()
        .when(part > 0., |el| el.child(side(left, first, (true, part >= 1.)).w(relative(part))))
        .when(part < 1., |el| el.child(side(right, !first, (part <= 0., true)).w(relative(1. - part))))
}
