//! What is typed in a box. `field` is Ui::InputField with defaultInputField:
//! its words leave the place of the text for the top, and a line grows under
//! it from the click. `search` is Ui::MultiSelect over a list, without the
//! people that are chosen already. lib_ui/ui/widgets/widgets.style

use crate::{
    app::hidden,
    kit::{anim, anim::Run, icons::icon, input::TextInput, theme::c},
};
use gpui::{
    App, Bounds, CursorStyle, Entity, Focusable, FontWeight, IntoElement, MouseButton, RenderOnce, SharedString, Window, canvas,
    div, fill, point, prelude::*, px, size,
};
use std::time::Instant;

/// defaultInputField.duration
const MS: u64 = 150;

#[derive(IntoElement)]
pub struct Field {
    input: Entity<TextInput>,
    before: SharedString,
    wrong: bool,
    /// Whether its words have a place over the text
    named: bool,
    /// The room over and under the text and at its sides: textMargins
    room: [f32; 3],
    /// heightMin
    least: f32,
    font: f32,
}

/// Its words are those that the input was made with.
pub fn field(input: &Entity<TextInput>) -> Field {
    let (input, before) = (input.clone(), SharedString::default());
    Field { input, before, wrong: false, named: true, room: [28., 4., 0.], least: 55., font: 14. }
}

impl Field {
    /// InputField::showError
    pub fn wrong(mut self, wrong: bool) -> Self {
        self.wrong = wrong;
        self
    }

    /// setupChannelLink: what stands before the text and is not typed, such
    /// as `t.me/`, instead of the words
    pub fn before(self, words: &'static str) -> Self {
        Self { before: words.into(), named: false, room: [6., 4., 0.], least: 32., ..self }
    }

    /// placeholderScale 0: the words are in the place of the text, for a
    /// field that has a title of its own. botInfoField
    pub fn low(self) -> Self {
        Self { named: false, room: [6., 6., 0.], least: 36., ..self }
    }

    /// scheduleDateField
    pub fn slim(self) -> Self {
        Self { named: false, room: [0., 0., 2.], least: 30., ..self }
    }

    /// introCountry, and introPhone with 12 at the sides
    pub fn intro(self, side: f32) -> Self {
        Self { room: [27., 6., side], least: 61., font: 16., ..self }
    }
}

/// How a field was drawn last
struct Seen {
    /// The words at the top, the colour of the focus and that of a mistake
    runs: [Run; 3],
    line: Line,
}

/// The thick line: it grows from where the field was clicked, or from the
/// middle, and fades away. InputField::startBorderAnimation
struct Line {
    lit: bool,
    from: f32,
    shown: Run,
    light: Run,
}

impl Line {
    /// Its left and right end, how solid it is and whether it goes on.
    fn step(&mut self, lit: bool, from: f32, width: f32, now: Instant) -> ([f32; 2], f32, bool) {
        if lit && !self.lit {
            (self.from, self.shown, self.light) = (from, Run::at(0.), Run::at(1.));
        }
        self.lit = lit;
        let (shown, grows) = self.shown.step(1., MS, now);
        let (light, fades) = self.light.step(lit as u8 as f32, MS, now);
        let from = self.from.clamp(0., width);
        ([from * (1. - shown), from + (width - from) * shown], light, grows || fades)
    }
}

impl RenderOnce for Field {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let Self { input, before, wrong, named, room: [above, below, side], least, font } = self;
        let focus = input.focus_handle(cx);
        // A hidden window of the checks is never the one that is worked in.
        let focused = focus.is_focused(window) && (window.is_window_active() || hidden::on());
        let full = !input.read(cx).text().is_empty();
        let outside = named || !before.is_empty();
        let words = outside.then(|| input.update(cx, |input, _| input.words_outside())).filter(|_| named);
        let seen = window.use_keyed_state(("field", input.entity_id()), cx, |_, _| Seen {
            runs: [full as u8 as f32, 0., 0.].map(Run::at),
            line: Line { lit: false, from: 0., shown: Run::at(1.), light: Run::at(0.) },
        });
        let now = Instant::now();
        let to = [focused || full, focused, wrong].map(|on| on as u8 as f32);
        let steps = seen.update(cx, |seen, _| std::array::from_fn::<_, 3, _>(|at| seen.runs[at].step(to[at], MS, now)));
        if steps.iter().any(|(_, moves)| *moves) {
            window.request_animation_frame();
        }
        let [up, blue, red] = steps.map(|(shown, _)| shown);
        let color = anim::mix(c("windowSubTextFg"), c("windowActiveTextFg"), blue);
        // placeholderScale 0.9 and placeholderShift -20
        let small = 1. - 0.1 * up;
        let label = div()
            .absolute()
            .left(px(side))
            .right(px(side))
            .top(px(above - 20. * up))
            .text_size(px(14. * small))
            .line_height(px(19. * small))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(anim::mix(color, c("attentionButtonFg"), red))
            .truncate()
            .children(words);
        let line = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                let (at, width) = (window.mouse_position(), bounds.size.width.as_f32());
                let clicked = !window.last_input_was_keyboard() && bounds.contains(&at);
                let from = if clicked { (at.x - bounds.left()).as_f32() } else { width / 2. };
                let lit = focused || wrong;
                let ([left, right], light, moves) = seen.update(cx, |seen, _| seen.line.step(lit, from, width, now));
                if moves {
                    window.request_animation_frame();
                }
                let bar = |left: f32, right: f32, thick: f32| {
                    let at = point(bounds.left() + px(left), bounds.bottom() - px(thick));
                    Bounds::new(at, size(px(right - left), px(thick)))
                };
                window.paint_quad(fill(bar(0., width, 1.), c("inputBorderFg")));
                if light > 0. && right > left {
                    let color = anim::mix(c("activeLineFg"), c("activeLineFgError"), red);
                    window.paint_quad(fill(bar(left, right, 2.), color.opacity(light)));
                }
            },
        );
        let text = div()
            .id(("field-text", input.entity_id()))
            .flex_1()
            .min_w_0()
            .max_h(px(148. - above - below)) // heightMax
            .overflow_y_scroll()
            .track_scroll(input.read(cx).scroll())
            .child(input);
        div()
            .relative()
            .w_full()
            .min_h(px(least))
            .pt(px(above))
            .pb(px(below))
            .px(px(side))
            .flex()
            .cursor(CursorStyle::IBeam)
            .text_size(px(font))
            .line_height(px(if font > 14. { 22. } else { 19. }))
            // The words and the room around the text belong to the field too.
            .on_mouse_down(MouseButton::Left, move |_, window, cx| window.focus(&focus, cx))
            .child(label)
            .when(!before.is_empty(), |el| el.child(div().flex_none().text_color(c("windowSubTextFg")).child(before)))
            .child(text)
            .child(line.absolute().inset_0())
    }
}

/// defaultMultiSelect, from side to side of the box
#[derive(IntoElement)]
pub struct Search(Entity<TextInput>);

pub fn search(input: &Entity<TextInput>) -> Search {
    Search(input.clone())
}

impl RenderOnce for Search {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (input, scale) = (self.0, window.scale_factor());
        let full = !input.read(cx).text().is_empty();
        let find = input.clone();
        let clear = div()
            .id(("search-clear", input.entity_id()))
            .absolute()
            .right_0()
            .top_0()
            .size(px(44.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(icon("box_button_close", c("boxTitleCloseFg"), scale))
            .on_click(move |_, window, cx| {
                find.update(cx, |find, cx| find.set("", cx));
                window.focus(&find.focus_handle(cx), cx);
            });
        div()
            .relative()
            .flex_none()
            .h(px(44.))
            .bg(c("boxSearchBg"))
            // padding 8 and 6, the icon at 10 and 9, the text after fieldIconSkip
            .child(icon("box_search", c("menuIconFg"), scale).absolute().left(px(18.)).top(px(15.)))
            .child(div().absolute().left(px(46.)).right(px(48.)).top(px(13.)).line_height(px(19.)).child(input))
            .when(full, |el| el.child(clear))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn the_line_grows_from_the_click_and_fades() {
        let mut line = Line { lit: false, from: 0., shown: Run::at(1.), light: Run::at(0.) };
        let start = Instant::now();
        let at = |ms| start + Duration::from_millis(ms);
        assert_eq!(line.step(false, 50., 200., start), ([0., 200.], 0., false));
        assert_eq!(line.step(true, 50., 200., start), ([50., 50.], 1., true));
        // Another place of the mouse changes nothing on the way.
        let ([left, right], light, moves) = line.step(true, 180., 200., at(75));
        assert!((left - 25.).abs() < 0.1 && (right - 125.).abs() < 0.1 && light == 1. && moves);
        assert_eq!(line.step(true, 180., 200., at(150)), ([0., 200.], 1., false));
        assert!(line.step(false, 0., 200., at(200)).2);
        assert_eq!(line.step(false, 0., 200., at(350)), ([0., 200.], 0., false));
    }
}
