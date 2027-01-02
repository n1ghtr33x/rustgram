//! The box where a colour is made: ColorEditor of Telegram Desktop in its HSL
//! mode (ui/widgets/color_editor.cpp), with which a theme takes an accent of
//! the user's own.

use super::colorize::{hsl, limited, of_hsl};
use crate::{
    kit::boxes::Dialog,
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::theme::c,
    stickers::face_maker::{MOST, swatch},
    ui::Rustgram,
};
use gpui::{
    Bounds, Context, CursorStyle, Div, Entity, Focusable, Hsla, MouseButton, MouseDownEvent, MouseMoveEvent,
    Pixels, Point, RenderImage, ScrollDelta, ScrollEvent, Stateful, Window, canvas, div, fill, linear_color_stop, linear_gradient,
    point, prelude::*, px, rgb, size,
};
use std::{cell::Cell, rc::Rc, sync::Arc};

/// colorEditSkip, colorPickerSize, colorSliderWidth, colorSliderSkip,
/// colorSampleSize, colorFieldSkip and heightMin of colorValueInput
const SKIP: f32 = 10.;
const FIELD: f32 = 256.;
const SLIDER: f32 = 19.;
const SLIDER_SKIP: f32 = 8.;
const SAMPLE: (f32, f32) = (60., 34.);
const FIELD_SKIP: f32 = 13.;
const INPUT: f32 = 27.;
/// Where the field of colours begins in the row of a box that is
/// colorEditWidth wide, and where the samples and the inputs do
const LEFT: f32 = 3.;
const RIGHT: f32 = LEFT + FIELD + SKIP;
/// The most that H, S, L, R, G and B may say, and what stands before and after them
const INPUTS: [(&str, i32, &str); 6] =
    [("H", 360, "°"), ("S", 100, "%"), ("L", 100, "%"), ("R", 255, ""), ("G", 255, ""), ("B", 255, "")];
const HEX: usize = 6;

/// What the mouse holds: the field of colours, the slider of the lightness or
/// that of the opacity
#[derive(Clone, Copy, PartialEq)]
enum Held {
    Field,
    Slider,
    Opacity,
}

/// What the hex digits say about an opacity: nothing when all is seen
/// (updateResultField), and the two last of eight digits
fn clear(opacity: u8) -> String {
    if opacity == 255 { String::new() } else { format!("{opacity:02x}") }
}

fn opacity(hex: &str) -> Option<u8> {
    match hex.len() {
        6 => Some(255),
        8 => u8::from_str_radix(&hex[6..], 16).ok(),
        _ => None,
    }
}

/// What is made, and where its controls are: the hue of 0 to 360 and the
/// saturation of 0 to 255 in the field, the lightness on the slider
#[derive(Clone, Copy, Debug, PartialEq)]
struct Made {
    hsl: [i32; 3],
    now: [u8; 3],
}

impl Made {
    /// updateFromColor and setRGB: a colour from outside, as light as it may
    /// be, and the controls where that colour is
    fn of(color: [u8; 3], limits: (i32, i32)) -> Self {
        let now = limited(color, limits);
        let [hue, saturation, lightness] = hsl(now);
        Self { hsl: [hue.max(0), saturation, lightness], now }
    }

    /// setHSB: the colour of where the controls are
    fn of_hsl([hue, saturation, lightness]: [i32; 3]) -> Self {
        Self { hsl: [hue, saturation, lightness], now: of_hsl([hue % 360, saturation, lightness]) }
    }

    /// What the seven inputs say: percentFromByte for two of them
    fn texts(self) -> [String; 7] {
        let percent = |byte: i32| ((byte as f32 * 100. / 255.).round() as i32).clamp(0, 100);
        let ([hue, saturation, lightness], [r, g, b]) = (self.hsl, self.now);
        let numbers = [hue, percent(saturation), percent(lightness), r.into(), g.into(), b.into()];
        let [h, s, l, red, green, blue] = numbers.map(|number| number.to_string());
        [h, s, l, red, green, blue, format!("{r:02x}{g:02x}{b:02x}")]
    }

    /// One of the inputs has another text: the colour from its group of
    /// inputs, unless six hex digits are not there yet.
    fn typed(at: usize, texts: &[String; 7], limits: (i32, i32)) -> Option<Self> {
        let number = |at: usize| texts[at].parse::<i32>().unwrap_or(0);
        // percentToByte
        let byte = |at: usize| ((number(at) as f32 * 255. / 100.).round() as i32).clamp(0, 255);
        Some(match at {
            0..=2 => Self::of_hsl([number(0), byte(1), byte(2).clamp(limits.0, limits.1)]),
            3..=5 => Self::of([3, 4, 5].map(|at| number(at) as u8), limits),
            _ => {
                let digits = texts[HEX].get(..6).filter(|_| matches!(texts[HEX].len(), 6 | 8))?;
                let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
                Self::of([r, g, b], limits)
            }
        })
    }
}

/// correctValue: only digits, as many as the largest number has, and no
/// number above it; or eight hex digits at most
fn corrected(at: usize, text: &str) -> String {
    let Some((_, limit, _)) = INPUTS.get(at) else {
        return text.chars().filter(char::is_ascii_hexdigit).take(8).collect();
    };
    let digits: String = text.chars().filter(char::is_ascii_digit).take(limit.to_string().len()).collect();
    if digits.parse::<i32>().is_ok_and(|number| number > *limit) { limit.to_string() } else { digits }
}

/// The colours of a gradient, which one of them is made now, and how they look
#[derive(Clone)]
struct Many {
    colors: Vec<u32>,
    at: usize,
    shown: Arc<RenderImage>,
}

/// RandomColor: another hue, not pale, and as light as the one before
fn another(color: u32) -> u32 {
    let mut random = [0; 2];
    // Without it the colour only repeats.
    let _ = getrandom::fill(&mut random);
    let [hue, saturation] = random.map(i32::from);
    let [_, r, g, b] = color.to_be_bytes();
    let [_, _, lightness] = hsl([r, g, b]);
    let [r, g, b] = of_hsl([hue % 100 * 360 / 100, 128 + saturation % 50 * 255 / 100, lightness]);
    u32::from_be_bytes([0, r, g, b])
}

#[derive(Clone)]
pub struct Editor {
    /// The name of a colour of the palette, or nothing for the accent
    pub name: Option<String>,
    /// It makes the colours of a photo of an emoji, and not one.
    many: Option<Many>,
    /// The colour that the box opened with: the lower sample
    was: ([u8; 3], u8),
    /// How much of a colour of the palette is seen. The accent hides all.
    opacity: u8,
    made: Made,
    /// How dark and how light the colour may be: setLightnessLimits
    limits: (i32, i32),
    /// H, S, L, R, G, B and the hex digits
    inputs: [Entity<TextInput>; 7],
    held: Option<Held>,
}

impl Editor {
    /// The colour that was made
    pub fn color(&self) -> u32 {
        let [r, g, b] = self.made.now;
        u32::from_be_bytes([0, r, g, b])
    }

    fn texts(&self) -> [String; 7] {
        let mut texts = self.made.texts();
        texts[HEX] += &clear(self.opacity);
        texts
    }

    /// The input that has the focus when the box opens: setInnerFocus
    pub fn first(&self) -> &Entity<TextInput> {
        &self.inputs[HEX]
    }
}

fn seen([r, g, b]: [u8; 3]) -> Hsla {
    rgb(u32::from_be_bytes([0, r, g, b])).into()
}

impl Rustgram {
    fn accent_editor(&mut self) -> Option<&mut Editor> {
        self.open_box(|dialog| match dialog {
            Dialog::Accent(editor) => Some(editor),
            _ => None,
        })
    }

    /// The button after the circles: the box opens with the accent that is on.
    /// The editor of the palette opens it too, with the name of a colour and its opacity.
    pub fn accent_ask(
        &mut self,
        color: u32,
        limits: (i32, i32),
        name: Option<(String, u8)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let [_, r, g, b] = color.to_be_bytes();
        let made = Made::of([r, g, b], limits);
        let (name, opacity) = name.map_or((None, 255), |(name, opacity)| (Some(name), opacity));
        let mut texts = made.texts();
        texts[HEX] += &clear(opacity);
        let inputs = std::array::from_fn(|at| {
            let input = cx.new(|cx| TextInput::new("", cx));
            input.update(cx, |input, cx| input.set(&texts[at], cx));
            cx.subscribe_in(&input, window, move |this, _, event, window, cx| match event {
                InputEvent::Changed => this.accent_typed(at, cx),
                InputEvent::Submitted => this.accent_enter(at, window, cx),
                _ => {}
            })
            .detach();
            input
        });
        let editor = Editor { name, many: None, was: ([r, g, b], opacity), opacity, made, limits, inputs, held: None };
        editor.first().update(cx, |input, cx| input.select_all(cx));
        self.ask(Dialog::Accent(editor), window, cx);
    }

    /// CreateGradientEditor: the colours of a photo, one after the other
    pub fn accent_ask_many(&mut self, colors: Vec<u32>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(last) = colors.last().copied() else { return };
        self.accent_ask(last, (0, 255), None, window, cx);
        if let Some(editor) = self.accent_editor() {
            editor.many = Some(Many { at: colors.len() - 1, shown: swatch(&colors), colors });
        }
    }

    /// Another of the colours is made now. `change` may add one or take one away.
    fn accent_turn(&mut self, at: usize, change: impl Fn(&mut Vec<u32>), cx: &mut Context<Self>) {
        let Some(editor) = self.accent_editor() else { return };
        let limits = editor.limits;
        let Some(many) = &mut editor.many else { return };
        change(&mut many.colors);
        many.at = at.min(many.colors.len() - 1);
        let [_, r, g, b] = many.colors[many.at].to_be_bytes();
        editor.was = ([r, g, b], 255);
        self.accent_made(Made::of([r, g, b], limits), 0..7, cx);
    }

    /// ColorsLine and the photo over it: a circle for each colour, and buttons
    /// that take the last one away or add one
    pub fn accent_line(&self, editor: &Editor, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let Many { colors, at, shown } = editor.many.as_ref()?;
        let (count, last) = (colors.len(), colors[colors.len() - 1]);
        let button = |id: &'static str, name: &'static str| {
            let button = div().id(id).size(px(30.)).rounded_full().flex().items_center().justify_center().cursor_pointer();
            crate::ui::key_stop(button, "windowBgOver").hover(|s| s.bg(c("windowBgOver"))).child(icon(name, c("menuIconFg"), scale))
        };
        let room = || div().size(px(30.)).into_any_element();
        let minus = match count > 1 {
            true => button("accent-less", "info_colors_remove")
                .on_click(cx.listener(move |this, _, _, cx| this.accent_turn(count, |colors| _ = colors.pop(), cx)))
                .into_any_element(),
            false => room(),
        };
        let plus = match count < MOST {
            true => button("accent-more", "info_colors_add")
                .on_click(cx.listener(move |this, _, _, cx| this.accent_turn(count, |colors| colors.push(another(last)), cx)))
                .into_any_element(),
            false => room(),
        };
        let circles = colors.iter().enumerate().map(|(index, color)| {
            let ring = (index == *at).then(|| {
                div().absolute().inset(px(2.5)).rounded_full().border(px(3.)).border_color(c("boxBg"))
            });
            let circle = div().id(("accent-of", index)).relative().size(px(30.)).rounded_full().bg(rgb(*color)).cursor_pointer();
            crate::ui::key_stop(circle, "windowBgOver")
                .focus_visible(|s| s.opacity(0.6))
                .children(ring)
                .on_click(cx.listener(move |this, _, _, cx| this.accent_turn(index, |_| {}, cx)))
                .into_any_element()
        });
        let line = div().flex().justify_center().gap(px(30.)).child(minus).children(circles).child(plus);
        // A low window has no room for the photo: the box under it shows it.
        let high = crate::ui::list_room(0., f32::MAX) > 580.;
        let photo = div().flex().justify_center().child(self.face_look(shown.clone(), 76., scale));
        let border = || div().h(px(1.)).my(px(10.)).bg(c("shadowFg"));
        Some(div().children(high.then_some(photo)).child(border()).child(line).child(border()))
    }

    /// The colour has changed: the inputs at `others` say what it is now.
    fn accent_made(&mut self, made: Made, others: impl Iterator<Item = usize>, cx: &mut Context<Self>) {
        let Some(editor) = self.accent_editor() else { return };
        editor.made = made;
        let now = editor.color();
        if let Some(many) = &mut editor.many {
            many.colors[many.at] = now;
            cx.drop_image(std::mem::replace(&mut many.shown, swatch(&many.colors)), None);
        }
        let Some(editor) = self.accent_editor() else { return };
        let (texts, inputs) = (editor.texts(), editor.inputs.clone());
        for at in others {
            if *inputs[at].read(cx).text() != texts[at] {
                inputs[at].update(cx, |input, cx| input.set(&texts[at], cx));
            }
        }
        cx.notify();
    }

    /// An input has changed. What the editor wrote there itself changes nothing.
    fn accent_typed(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some(editor) = self.accent_editor() else { return };
        let (known, limits, inputs) = (editor.texts(), editor.limits, editor.inputs.clone());
        let named = editor.name.is_some();
        let texts = inputs.clone().map(|input| input.read(cx).text().to_string());
        let right = corrected(at, &texts[at]);
        if right != texts[at] {
            return inputs[at].update(cx, |input, cx| input.set(&right, cx));
        }
        if texts[at] == known[at] {
            return;
        }
        if let Some(opacity) = opacity(&texts[at]).filter(|_| at == HEX && named)
            && let Some(editor) = self.accent_editor()
        {
            editor.opacity = opacity;
        }
        // updateFromHSBFields, updateFromRGBFields and updateFromResultField
        // leave the inputs of their own group as they were typed.
        let others = (0..7).filter(|other| match at {
            0..=2 => *other > 2,
            3..=5 => !(3..=5).contains(other),
            _ => *other != HEX,
        });
        if let Some(made) = Made::typed(at, &texts, limits) {
            self.accent_made(made, others, cx);
        }
    }

    /// fieldSubmitted: Enter goes to the next input, and saves in the last one.
    fn accent_enter(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.accent_editor() else { return };
        let (made, next) = (editor.clone(), editor.inputs.get(at + 1).cloned());
        match next {
            Some(next) => {
                window.focus(&next.focus_handle(cx), cx);
                next.update(cx, |input, cx| input.select_all(cx));
            }
            None => {
                self.close_dialog(window, cx);
                self.accent_save(&made, cx);
            }
        }
    }

    /// «Save»: the colour goes to where the box was opened for.
    pub fn accent_save(&mut self, editor: &Editor, cx: &mut Context<Self>) {
        if let Some(many) = &editor.many {
            return self.face_mixed(many.colors.clone(), cx);
        }
        match &editor.name {
            Some(name) => self.palette_change(name, editor.color(), editor.opacity, cx),
            None => self.theme_accent_choose(editor.color(), cx),
        }
    }

    /// changeValue: the arrows up and down count in the number that has the
    /// focus, and the wheel does over that one.
    fn accent_step(&mut self, by: i32, over: Option<usize>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(editor) = self.accent_editor() else { return false };
        let inputs = editor.inputs.clone();
        let focused = (0..HEX).find(|at| inputs[*at].focus_handle(cx).is_focused(window));
        let Some(at) = focused.filter(|at| over.is_none_or(|over| over == *at)) else { return false };
        let (limit, input) = (INPUTS[at].1, &inputs[at]);
        let was = input.read(cx).text().parse::<i32>().unwrap_or(0);
        let now = (was + by).clamp(0, limit);
        if now != was {
            input.update(cx, |input, cx| {
                input.set(&now.to_string(), cx);
                input.select_all(cx);
            });
        }
        true
    }

    /// The keys of the box, before its inputs have them
    pub fn accent_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        match key {
            "up" => self.accent_step(1, None, window, cx),
            "down" => self.accent_step(-1, None, window, cx),
            _ => false,
        }
    }

    /// The mouse is followed wherever it goes while its button is held, as
    /// the field and the slider of ColorEditor take it.
    fn accent_drag(&mut self, which: Held, at: Point<Pixels>, area: Bounds<Pixels>, held: bool, cx: &mut Context<Self>) {
        let Some(editor) = self.accent_editor().filter(|editor| editor.held == Some(which)) else { return };
        // The button may have been released outside of the window.
        editor.held = held.then_some(which);
        if !held || area.size.width <= px(0.) {
            return cx.notify();
        }
        let part = |at: Pixels, from: Pixels, length: Pixels| ((at - from) / length).clamp(0., 1.);
        let (x, y) = (part(at.x, area.left(), area.size.width), part(at.y, area.top(), area.size.height));
        let ([hue, saturation, lightness], (darkest, lightest)) = (editor.made.hsl, editor.limits);
        // hsbFromControls
        let made = Made::of_hsl(match which {
            Held::Field => [(x * 360.).round() as i32, ((1. - y) * 255.).round() as i32, lightness],
            Held::Slider => [hue, saturation, darkest + (x * (lightest - darkest) as f32).round() as i32],
            Held::Opacity => {
                editor.opacity = (x * 255.).round() as u8;
                let made = editor.made;
                return self.accent_made(made, HEX..7, cx);
            }
        });
        self.accent_made(made, 0..7, cx);
    }

    /// What follows the mouse over the field or over the slider
    fn accent_follow(&self, which: Held, cx: &mut Context<Self>) -> (gpui::Canvas<()>, Rc<Cell<Bounds<Pixels>>>) {
        let bounds: Rc<Cell<Bounds<Pixels>>> = Rc::default();
        let view = cx.weak_entity();
        let follow = canvas(
            {
                let bounds = bounds.clone();
                move |area, _, _| bounds.set(area)
            },
            move |area, _, window, _| {
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.capture() {
                        let held = event.pressed_button == Some(MouseButton::Left);
                        let _ = view.update(cx, |this, cx| this.accent_drag(which, event.position, area, held, cx));
                    }
                });
            },
        );
        (follow.absolute().size_full(), bounds)
    }

    /// Where the mouse goes down in the field or on the slider, it begins to hold it.
    fn accent_press(&mut self, which: Held, at: Point<Pixels>, area: Bounds<Pixels>, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if let Some(editor) = self.accent_editor() {
            editor.held = Some(which);
        }
        self.accent_drag(which, at, area, true, cx);
    }

    /// A slider `top` below the top of the box, whose arrows are at a part of it
    fn accent_slider(&self, which: Held, top: f32, at: f32, bar: Div, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let (follow, bounds) = self.accent_follow(which, cx);
        let bar = bar.absolute().left(px(SLIDER_SKIP)).top(px(SLIDER_SKIP)).w(px(FIELD)).h(px(SLIDER)).flex();
        let bar = bar.shadow(crate::kit::shadow::menu()).child(follow);
        // colorSliderArrowTop and colorSliderArrowBottom, seven wide
        let arrows = px(SLIDER_SKIP + (at * FIELD).round() - 3.5);
        let arrow = |name: &'static str| icon(name, c("sliderBgActive"), scale).absolute().left(arrows);
        div()
            .id(("accent-slider", which as usize))
            .absolute()
            .left(px(LEFT - SLIDER_SKIP))
            .top(px(top - SLIDER_SKIP))
            .w(px(FIELD + SLIDER_SKIP * 2.))
            .h(px(SLIDER + SLIDER_SKIP * 2.))
            .cursor_pointer()
            .child(bar)
            .child(arrow("color_slider_arrow_vertical").top_0())
            .child(arrow("color_slider_arrow_vertical_flipped").bottom_0())
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.accent_press(which, event.position, bounds.get(), cx)
            }))
    }

    /// ColorEditor: the field of hues and saturations, the slider of the
    /// lightness under it, and beside them the new colour over the old one,
    /// the inputs and the hex digits.
    pub fn accent_box(&self, editor: &Editor, scale: f32, cx: &mut Context<Self>) -> Div {
        let Made { hsl: [hue, saturation, lightness], now } = editor.made;
        let (darkest, lightest) = editor.limits;
        let shadow = crate::kit::shadow::menu;
        // Every hue at its fullest, in six steps between the colours of the
        // corners of the cube; then as light as the slider says, and greyer
        // towards the bottom: preparePaletteHSL.
        let corners = [0xff0000, 0xffff00, 0x00ff00, 0x00ffff, 0x0000ff, 0xff00ff, 0xff0000].map(|color| Hsla::from(rgb(color)));
        let hues = corners.windows(2).map(|pair| {
            div().flex_1().h_full().bg(linear_gradient(90., linear_color_stop(pair[0], 0.), linear_color_stop(pair[1], 1.)))
        });
        let light = lightness as f32 / 255.;
        let veil = if light < 0.5 { gpui::black().opacity(1. - 2. * light) } else { gpui::white().opacity(2. * light - 1.) };
        let grey = seen([lightness as u8; 3]);
        let fade = linear_gradient(180., linear_color_stop(grey.opacity(0.), 0.), linear_color_stop(grey, 1.));
        // The mark is black on what is light: colorPickerMarkRadius and colorPickerMarkLine.
        let bright = 0.2989 * now[0] as f32 + 0.587 * now[1] as f32 + 0.114 * now[2] as f32 > 0.6 * 255.;
        let mark = div()
            .absolute()
            .left(px(hue as f32 / 360. * (FIELD - 1.) - 6.))
            .top(px((1. - saturation as f32 / 255.) * (FIELD - 1.) - 6.))
            .size(px(13.))
            .rounded_full()
            .border_1()
            .border_color(if bright { gpui::black() } else { gpui::white() });
        let (follow, bounds) = self.accent_follow(Held::Field, cx);
        let field = div()
            .id("accent-field")
            .absolute()
            .left(px(LEFT))
            .top(px(SKIP))
            .size(px(FIELD))
            .overflow_hidden()
            .shadow(shadow())
            // GPUI has the cursors of Windows only, not the ring of generateCursor.
            .cursor(CursorStyle::Crosshair)
            .child(div().absolute().size_full().flex().children(hues))
            .child(div().absolute().size_full().bg(veil))
            .child(div().absolute().size_full().bg(fade))
            .child(mark)
            .child(follow)
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.accent_press(Held::Field, event.position, bounds.get(), cx)
            }));
        // The lightness between its limits, with the hue and the saturation
        // of the colour: it is straight below the middle and above it.
        let shade = |lightness: i32| seen(of_hsl([hue % 360, saturation, lightness]));
        let middle = 128.clamp(darkest, lightest);
        let part = |from: i32, to: i32| {
            div()
                .h_full()
                .w(gpui::relative((to - from) as f32 / (lightest - darkest) as f32))
                .bg(linear_gradient(90., linear_color_stop(shade(from), 0.), linear_color_stop(shade(to), 1.)))
        };
        let at = (lightness - darkest) as f32 / (lightest - darkest) as f32;
        let bar = div().child(part(darkest, middle)).child(part(middle, lightest));
        let below = SKIP + FIELD + SKIP;
        let slider = self.accent_slider(Held::Slider, below, at, bar, scale, cx);
        // ponytail: white shows through instead of the squares of transparentBrush.
        let through = |color: [u8; 3], opacity: u8| seen(color).opacity(opacity as f32 / 255.);
        let opacity = editor.name.is_some().then(|| {
            let run = linear_gradient(90., linear_color_stop(through(now, 0), 0.), linear_color_stop(seen(now), 1.));
            let bar = div().bg(gpui::white()).child(div().size_full().bg(run));
            self.accent_slider(Held::Opacity, below + SLIDER + SKIP, editor.opacity as f32 / 255., bar, scale, cx)
        });
        // The new colour over the one that the box opened with; a click on
        // that one brings it back.
        let wide = px(SAMPLE.0 + SKIP);
        let sample = |color, opacity| {
            div().w_full().h(px(SAMPLE.1)).bg(gpui::white()).child(div().size_full().bg(through(color, opacity)))
        };
        let (was, before) = editor.was;
        let samples = div()
            .absolute()
            .left(px(RIGHT))
            .top(px(SKIP))
            .w(wide)
            .shadow(shadow())
            .child(sample(now, editor.opacity))
            .child(sample(was, before).id("accent-was").cursor_pointer().on_click(cx.listener(move |this, _, _, cx| {
                if let Some(editor) = this.accent_editor() {
                    editor.opacity = before;
                    let limits = editor.limits;
                    this.accent_made(Made::of(was, limits), 0..7, cx);
                }
            })));
        // colorValueInput: the letter, the number that is typed 16 from the
        // left, the unit at the right, and the line of an input under them.
        let input = |at: usize, top: f32| {
            let (letter, _, unit) = INPUTS.get(at).copied().unwrap_or(("#", 0, ""));
            let focus = editor.inputs[at].focus_handle(cx);
            let line = canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    let (color, thick) = if focus.is_focused(window) { ("activeLineFg", 2.) } else { ("inputBorderFg", 1.) };
                    let origin = point(bounds.left(), bounds.bottom() - px(thick));
                    window.paint_quad(fill(Bounds::new(origin, size(bounds.size.width, px(thick))), c(color)));
                },
            );
            let label = |text: &'static str| div().absolute().top(px(3.)).text_color(c("windowSubTextFg")).child(text);
            // What is too long for its place is cut off at the letter, and
            // its end stays in sight, where it is typed.
            let room = SAMPLE.0 + SKIP - 16. - if unit.is_empty() { 0. } else { 12. };
            let system = cx.text_system();
            let font = system.resolve_font(&gpui::font(crate::ui::FONT));
            let advance = |sign: char| system.advance(font, px(14.), sign).map_or(0., |size| size.width.as_f32());
            let text: f32 = editor.inputs[at].read(cx).text().chars().map(advance).sum();
            let hidden = (text + 2. - room).max(0.);
            div()
                .id(("accent-input", at))
                .absolute()
                .left(px(RIGHT))
                .top(px(top))
                .w(wide)
                .h(px(INPUT))
                .text_size(px(14.))
                .line_height(px(20.))
                .child(line.absolute().size_full())
                .child(label(letter).left_0())
                .child(label(unit).right_0())
                .child(
                    div()
                        .absolute()
                        .left(px(16.))
                        .top(px(3.))
                        .w(px(room))
                        .overflow_hidden()
                        .child(div().ml(px(-hidden)).w(px(room + hidden)).child(editor.inputs[at].clone())),
                )
                .on_scroll(cx.listener(move |this, event: &ScrollEvent, window, cx| {
                    // ponytail: a notch of the wheel is taken for the usual three lines; it is 24 steps there.
                    let steps = match event.delta {
                        ScrollDelta::Lines(lines) => lines.y * 8.,
                        ScrollDelta::Pixels(pixels) => pixels.y.as_f32() / 5.,
                    };
                    if this.accent_step(steps.round() as i32, Some(at), window, cx) {
                        cx.stop_propagation();
                    }
                }))
        };
        let top = SKIP + SAMPLE.1 * 2. + FIELD_SKIP;
        let tops = [0., 1., 2.].map(|row| top + INPUT * row);
        let lower = tops.map(|top| top + INPUT * 3. + FIELD_SKIP);
        // The hex digits end where the slider does.
        let hex = SKIP + FIELD + SKIP + SLIDER - INPUT;
        div()
            .relative()
            .h(px(below + SLIDER + SKIP + if opacity.is_some() { SLIDER + SKIP } else { 0. }))
            .child(field)
            .child(slider)
            .children(opacity)
            .child(samples)
            .children(tops.into_iter().chain(lower).enumerate().map(|(at, top)| input(at, top)))
            .child(input(HEX, hex))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_made_within_the_limits() {
        // A colour from outside puts the controls where it is.
        let made = Made::of([0x40, 0xa7, 0xe3], (0, 160));
        assert_eq!(made, Made { hsl: [202, 190, 146], now: [0x40, 0xa7, 0xe3] });
        assert_eq!(made.texts(), ["202", "75", "57", "64", "167", "227", "40a7e3"]);
        // White is too light for a theme of the day, and a grey has no hue.
        assert_eq!(Made::of([255; 3], (0, 160)), Made { hsl: [0, 0, 160], now: [160; 3] });
        assert_eq!(Made::of([0; 3], (64, 255)).now, [64; 3]);
        // The right edge of the field is the hue of the left one.
        assert_eq!(Made::of_hsl([360, 255, 128]), Made { hsl: [360, 255, 128], now: [255, 1, 1] });
        assert_eq!(Made::of_hsl([120, 255, 64]).now, [0, 128, 0]);
    }

    #[test]
    fn inputs_make_the_colour() {
        let texts = |texts: [&str; 7]| texts.map(String::from);
        let typed = texts(["120", "100", "25", "1", "2", "3", "ff80"]);
        assert_eq!(Made::typed(0, &typed, (0, 255)), Some(Made { hsl: [120, 255, 64], now: [0, 128, 0] }));
        // The lightness that is typed stays within the limits.
        assert_eq!(Made::typed(2, &typed, (100, 255)).unwrap().hsl, [120, 255, 100]);
        assert_eq!(Made::typed(4, &typed, (0, 255)).unwrap().now, [1, 2, 3]);
        // Hex digits count when there are six of them, or eight with an opacity that is left out.
        assert_eq!(Made::typed(HEX, &typed, (0, 255)), None);
        for hex in ["FF8000", "ff800080"] {
            let typed = texts(["", "", "", "", "", "", hex]);
            assert_eq!(Made::typed(HEX, &typed, (0, 255)).unwrap().now, [255, 128, 0]);
        }
        assert_eq!(Made::typed(HEX, &texts(["", "", "", "", "", "", "ffffff"]), (0, 160)).unwrap().now, [160; 3]);
        // All of a colour is seen unless its two last digits say less.
        assert_eq!(["ff8000", "ff800080", "ff80008"].map(opacity), [Some(255), Some(128), None]);
        assert_eq!((clear(255), clear(7)), (String::new(), "07".into()));
        // What an input lets through
        for (at, text, right) in [(0, "36x1", "360"), (0, "999", "360"), (1, "100", "100"), (1, "101", "100"), (3, "0255", "025"), (5, "", ""), (HEX, "#ff-80zz00112", "ff800011")] {
            assert_eq!(corrected(at, text), right, "{text}");
        }
    }
}
