//! The second look of the editor: brushes, their colours and sizes, and the
//! photo under a magnifying glass. editor_paint.cpp and color_picker.cpp of
//! Telegram Desktop.

use super::{
    BAR, BETWEEN, Editor, Hold, Menu, SKIP,
    frame::{Pt, Rect, View},
    scene::{Align, Body, Face, Item, Line, Look, Seg, Text, Thing, Tool, curve, draw_to},
};
use crate::{kit::{anim, icons::icon, theme::c}, media::motion::opaque_bgra};
use gpui::{
    Bounds, Context, Div, Hsla, LineCap, LineJoin, MouseButton, PathBuilder, PathStyle, Pixels, RenderImage, ScrollDelta, ScrollEvent,
    Rgba, Stateful, StrokeOptions, Window, canvas, div, hsla, linear_color_stop, linear_gradient, point, prelude::*, px, rgb,
};
use image::RgbaImage;
use std::{sync::Arc, time::Instant};

/// PaletteColors
const COLORS: [u32; 10] =
    [0x000000, 0xffffff, 0xea2739, 0xfc964d, 0xfcde65, 0x80c864, 0x49c5ed, 0x3051e3, 0xdb3ad2, 0xff72a9];
/// photoEditorColorButtonSize, photoEditorToolButtonSize, Gap and SelectedExtra
const COLOR: f32 = 24.;
const TOOL: f32 = 20.;
const GAP: f32 = 18.;
const EXTRA: f32 = 8.;
/// kMinBrushSize
const LEAST: f32 = 0.1;
/// photoEditorBrushSizeControlHeight and HitPadding
const HIGH: f32 = 280.;
const PADDING: f32 = 24.;
/// kMaxCanvasZoom, and how much a notch of the wheel gives
const LARGEST: f32 = 8.;
const NOTCH: f32 = 1.15;
/// QApplication::startDragDistance
pub const DRAG: f32 = 10.;

#[derive(Clone, Copy)]
pub struct Brush {
    pub color: u32,
    /// From 0.1 to 1
    pub ratio: f32,
}

/// The brushes, one of each kind. The layout keeps them between launches.
#[derive(Clone)]
pub struct Brushes {
    pub tool: Tool,
    kinds: [Brush; 5],
    /// The shapes are filled.
    pub filled: bool,
    /// How new words look; their size is a share of the short side.
    pub words: Text,
}

impl Default for Brushes {
    fn default() -> Self {
        let kinds = [0xea2739, 0xfc964d, 0xfcde65, 0, 0].map(|color| Brush { color, ratio: 0.9 });
        let words = Text {
            typed: String::new(),
            text: String::new(),
            color: 0xffffff,
            size: 1. / 15.,
            look: Look::Plain,
            face: Face::Default,
            align: Align::Center,
        };
        Self { tool: Tool::Pen, kinds, filled: false, words }
    }
}

fn number(color: Hsla) -> u32 {
    let color = Rgba::from(color);
    [color.r, color.g, color.b].iter().fold(0, |number, part| number << 8 | (part * 255.).round() as u32)
}

impl Brushes {
    /// As one line: the tool, the brushes, whether shapes are filled, and how
    /// words look.
    pub fn line(&self) -> String {
        let kinds = self.kinds.map(|brush| format!("{:06x} {}", brush.color, brush.ratio)).join(" ");
        let Text { color, size, look, face, align, .. } = &self.words;
        let (tool, look, face, align) = (self.tool as u8, *look as u8, *face as u8, *align as u8);
        format!("{tool} {kinds} {} {color:06x} {size} {look} {face} {align}", u8::from(self.filled))
    }

    pub fn read(line: &str) -> Option<Self> {
        let mut parts = line.split_whitespace();
        let tool = *Tool::ALL.get(parts.next()?.parse::<usize>().ok()?)?;
        let mut brushes = Self { tool, ..Self::default() };
        let color = |part: &str| u32::from_str_radix(part, 16).ok().filter(|color| *color <= 0xffffff);
        let share = |part: &str| part.parse::<f32>().ok().filter(|share| share.is_finite() && *share > 0.);
        for brush in &mut brushes.kinds {
            *brush = Brush { color: color(parts.next()?)?, ratio: share(parts.next()?)?.clamp(LEAST, 1.) };
        }
        brushes.filled = parts.next()? == "1";
        (brushes.words.color, brushes.words.size) = (color(parts.next()?)?, share(parts.next()?)?.min(1.));
        let mut place = || parts.next()?.parse::<usize>().ok();
        brushes.words.look = *[Look::Plain, Look::Framed, Look::SemiTransparent, Look::Opaque].get(place()?)?;
        let faces = [Face::Default, Face::Italic, Face::Serif, Face::Condensed, Face::Monospace];
        brushes.words.face = *faces.get(place()?)?;
        brushes.words.align = *[Align::Left, Align::Center, Align::Right].get(place()?)?;
        Some(brushes)
    }

    pub fn now(&self) -> Brush {
        self.kinds[self.tool as usize]
    }

    fn now_mut(&mut self) -> &mut Brush {
        &mut self.kinds[self.tool as usize]
    }

    /// BrushSize, in the points of the photo
    pub fn size(&self) -> f32 {
        width(self.now().ratio)
    }
}

/// kMinBrushWidth and kMaxBrushWidth
fn width(ratio: f32) -> f32 {
    1. + 24. * ratio
}

/// The track of the size: from the largest at the top to the smallest
const TRACK: (f32, f32) = (PADDING + 12., HIGH - PADDING - 2.);

fn ratio_at(y: f32) -> f32 {
    (1. - (y - TRACK.0) / (TRACK.1 - TRACK.0)).clamp(LEAST, 1.)
}

fn y_of(ratio: f32) -> f32 {
    TRACK.1 + (TRACK.0 - TRACK.1) * ((ratio - LEAST) / (1. - LEAST)).clamp(0., 1.)
}

/// Where the photo has to be so that a point of it stays under the cursor,
/// but not further than its edges allow
fn held_focus(view: View, under: Pt, cursor: Pt) -> Pt {
    let (x, y) = view.turn.back(((cursor.0 - view.center.0) / view.scale, (cursor.1 - view.center.1) / view.scale));
    (under.0 - x, under.1 - y)
}

pub fn kept_focus(view: View, place: Rect, canvas: Rect) -> Pt {
    let (w, h) = view.turn.size((place.w / view.scale / 2., place.h / view.scale / 2.));
    let axis = |focus: f32, half: f32, from: f32, length: f32| match length <= half * 2. {
        true => from + length / 2.,
        false => focus.clamp(from + half, from + length - half),
    };
    (axis(view.focus.0, w, canvas.x, canvas.w), axis(view.focus.1, h, canvas.y, canvas.h))
}

/// A stroke as it is drawn at once, before the layer has it
pub fn paint_stroke(line: &Line, finished: bool, view: View, window: &mut Window) {
    let color = match line.tool {
        Tool::Blur | Tool::Eraser => gpui::black().opacity(0.25), // photoEditorEraserPreviewOpacity
        Tool::Marker => Hsla::from(rgb(line.color)).opacity(0.35),
        _ => rgb(line.color).into(),
    };
    let segs = curve(line.tool, line.size, &line.path, finished);
    paint_segs(&segs, line.tool.width(line.size) * view.scale, color, view, window);
}

pub fn paint_segs(segs: &[Seg], width: f32, color: Hsla, view: View, window: &mut Window) {
    let look = StrokeOptions { line_width: width, line_cap: LineCap::Round, line_join: LineJoin::Round, ..Default::default() };
    let mut path = PathBuilder::fill().with_style(PathStyle::Stroke(look));
    let at = |to: Pt| {
        let (x, y) = view.map(to);
        point(px(x), px(y))
    };
    for seg in segs {
        match *seg {
            Seg::Move(to) => path.move_to(at(to)),
            Seg::Line(to) => path.line_to(at(to)),
            Seg::Quad(control, to) => path.curve_to(at(to), at(control)),
        }
    }
    if let Ok(path) = path.build() {
        window.paint_path(path, color);
    }
}

/// ColorButton: the ring of all colours, which starts at 15 degrees
fn ring(scale: f32) -> Arc<RenderImage> {
    const STOPS: [[f32; 3]; 8] = [
        [235., 75., 75.],
        [255., 165., 0.],
        [255., 255., 0.],
        [143., 206., 0.],
        [0., 255., 255.],
        [96., 128., 228.],
        [238., 130., 238.],
        [235., 75., 75.],
    ];
    let side = (COLOR * scale).round();
    let picture = RgbaImage::from_fn(side as u32, side as u32, |x, y| {
        let (x, y) = (x as f32 + 0.5 - side / 2., side / 2. - y as f32 - 0.5);
        let turn = ((y.atan2(x).to_degrees() - 15.) / 360.).rem_euclid(1.) * 7.;
        let (from, part) = ((turn as usize).min(6), turn.fract());
        let [r, g, b] = std::array::from_fn(|at| STOPS[from][at] * (1. - part) + STOPS[from + 1][at] * part);
        // photoEditorColorPaletteSelectionWidth
        let far = side / 2. - x.hypot(y);
        let solid = (far + 0.5).min(2. * scale - far + 0.5).clamp(0., 1.);
        image::Rgba([b, g, r, solid * 255.].map(|part| part as u8))
    });
    opaque_bgra(picture)
}

impl Editor {
    /// Where a zoomed photo belongs
    pub(super) fn zoomed(&self, view: View) -> View {
        if !self.paints || self.zoom <= 1. {
            return view;
        }
        let view = View { scale: view.scale * self.zoom, focus: self.pan, ..view };
        View { focus: kept_focus(view, self.place, self.canvas()), ..view }
    }

    pub(super) fn wheel(&mut self, event: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if self.paints != event.modifiers.control || self.hold.is_some() || self.photo.is_none() {
            return;
        }
        let notches = match event.delta {
            ScrollDelta::Lines(lines) => lines.y / crate::media::viewer::wheel_lines(),
            ScrollDelta::Pixels(far) => far.y.as_f32() / 120.,
        };
        let cursor = super::at(event.position);
        if !self.paints {
            return self.enhance_by(notches, cursor, cx);
        }
        let before = self.target(false);
        let under = before.back(cursor);
        self.zoom = (self.zoom * NOTCH.powf(notches)).clamp(1., LARGEST);
        let after = View { scale: View::fit(self.place, self.canvas(), self.turn, false).scale * self.zoom, ..before };
        self.pan = held_focus(after, under, cursor);
        cx.notify();
    }

    pub(super) fn pan_to(&mut self, from: Pt, to: Pt) {
        let view = self.target(false);
        self.pan = held_focus(view, view.back(from), to);
        // The photo stays under the mouse, without the smooth way there.
        self.view = Some(self.target(false));
    }

    /// The control of the size: it hangs at the left edge of the window
    fn size_top(&self) -> f32 {
        let canvas = self.view.map(|view| view.map_rect(self.canvas()).common(self.place)).unwrap_or(self.place);
        canvas.center().1 - HIGH / 2.
    }

    pub(super) fn over_size(&self, (x, y): Pt) -> bool {
        let top = self.size_top();
        let canvas = self.view.map(|view| view.map_rect(self.canvas()).common(self.place)).unwrap_or(self.place);
        (x < 60. && (top..top + HIGH).contains(&y)) || (x < PADDING && (canvas.y..canvas.bottom()).contains(&y))
    }

    pub(super) fn size_press(&mut self, at: Pt) -> bool {
        let y = at.1 - self.size_top();
        if at.0 > 48. || !(PADDING..HIGH - PADDING).contains(&y) {
            return false;
        }
        self.hold = Some(Hold::Size);
        self.size_to(at);
        true
    }

    pub(super) fn size_to(&mut self, at: Pt) {
        let ratio = ratio_at(at.1 - self.size_top());
        // A chosen shape takes the size, and otherwise the brush does.
        if !self.tint(None, Some(width(ratio))) {
            self.brushes.now_mut().ratio = ratio;
        }
        self.size_at = anim::Run::at(ratio);
    }

    /// paintSizeControl: a wedge that is only a thin line until the mouse
    /// comes, and a disc as large as the brush
    pub(super) fn size_over_canvas(&mut self, now: Instant, window: &mut Window) -> impl FnOnce(&mut Window) + use<> {
        let open = self.size_over || matches!(self.hold, Some(Hold::Size));
        let (t, opens) = self.size_open.step(f32::from(open), 200, now);
        let (ratio, moves) = self.size_at.step(self.shown_ratio(), 140, now);
        if opens || moves {
            window.request_animation_frame();
        }
        let t = if open { anim::ease_out_circ(t) } else { 1. - anim::ease_out_circ(1. - t) };
        let top = self.size_top();
        move |window| {
            let mix = |from: f32, to: f32| from + (to - from) * t;
            let x = mix(0., 23.5);
            let (above, below) = (mix(6., 25.) / 2. - 1., mix(6., 4.) / 2.);
            let (first, last) = (top + PADDING + 1. + above, top + HIGH - PADDING - below);
            let mut wedge = PathBuilder::fill();
            let to = |x: f32, y: f32| point(px(x), px(y));
            wedge.move_to(to(x - above, first));
            wedge.arc_to(to(above, above), px(0.), false, true, to(x + above, first));
            wedge.line_to(to(x + below, last));
            wedge.arc_to(to(below, below), px(0.), false, true, to(x - below, last));
            wedge.close();
            if let Ok(wedge) = wedge.build() {
                window.paint_path(wedge, gpui::white().opacity(mix(96., 176.) / 255.));
            }
            let radius = width(ratio).clamp(4., 25.) / 2.;
            anim::paint_disc((x, top + y_of(ratio)), radius, gpui::white().opacity(244. / 255.), window);
        }
    }

    /// The stroke that the mouse draws at the moment
    pub(super) fn stroke(&self, path: &[Pt]) -> Line {
        let Brush { color, .. } = self.brushes.now();
        Line { tool: self.brushes.tool, color, size: self.brushes.size(), path: path.into(), rubbed: Vec::new() }
    }

    pub(super) fn stroke_to(&mut self, at: Pt) {
        let Some(view) = self.view else { return };
        if let Some(Hold::Stroke { from, path, drags }) = &mut self.hold {
            *drags |= (at.0 - from.0).abs() + (at.1 - from.1).abs() >= DRAG;
            if *drags {
                draw_to(path, view.back(at), self.zoom);
            }
        }
    }

    pub(super) fn stroke_end(&mut self, path: &[Pt]) {
        if path.len() < 2 {
            return;
        }
        let line = self.stroke(path);
        match line.tool {
            Tool::Eraser => self.scene.rub(line.size, &line.path),
            _ => self.scene.add(Item::Line(line.clone())),
        }
        self.fresh.push((self.scene.version, line));
    }

    pub(super) fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        // The field has its own steps while words are typed.
        if self.typing.is_some() {
            return;
        }
        let moved = if back { self.scene.undo() } else { self.scene.redo() };
        if moved {
            self.fresh.clear();
            cx.notify();
        }
    }

    fn set_color(&mut self, color: u32) {
        if self.tint(Some(color), None) {
            return;
        }
        // The blur and the eraser have no colour of their own.
        if !matches!(self.brushes.tool, Tool::Blur | Tool::Eraser) {
            self.brushes.now_mut().color = color;
        }
    }

    pub(super) fn shade_to(&mut self, at: Pt, area: Bounds<Pixels>, light: bool) {
        let part = |at: f32, from: Pixels, length: Pixels| ((at - from.as_f32()) / length.as_f32().max(1.)).clamp(0., 1.);
        let (x, y) = (part(at.0, area.left(), area.size.width), part(at.1, area.top(), area.size.height));
        self.shade = match light {
            true => Hsla { l: x, ..self.shade },
            false => hsla(x, 1. - y, self.shade.l, 1.),
        };
        self.set_color(number(self.shade));
    }

    /// A box where a colour is mixed: the field of hues and saturations, and
    /// the slider of the lightness. EditColorBox of Telegram Desktop has
    /// numbers beside them.
    pub(super) fn color_rows(&self, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let Hsla { h, s, l, .. } = self.shade;
        let across = |from: Hsla, to: Hsla| {
            let shade = linear_gradient(90., linear_color_stop(from, 0.), linear_color_stop(to, 1.));
            div().flex_1().h_full().bg(shade)
        };
        let hues = (0..6).map(|at| across(hsla(at as f32 / 6., 1., l, 1.), hsla((at + 1) as f32 / 6., 1., l, 1.)));
        let grey = linear_gradient(180., linear_color_stop(hsla(0., 0., l, 0.), 0.), linear_color_stop(hsla(0., 0., l, 1.), 1.));
        let field = div().absolute().size_full().flex().children(hues).child(div().absolute().size_full().bg(grey));
        let lights = [0., 0.5, 1.].map(|light| hsla(h, s, light, 1.));
        let slider = div().absolute().size_full().flex().children(lights.windows(2).map(|pair| across(pair[0], pair[1])));
        let mark = |x: f32, y: f32| {
            let mark = div().absolute().left(gpui::relative(x)).top(gpui::relative(y)).ml(px(-7.)).mt(px(-7.)).size(px(14.));
            mark.rounded_full().border_2().border_color(gpui::white()).shadow(crate::kit::shadow::menu()).bg(self.shade)
        };
        let part = |id: &'static str, high: f32, light: bool, mark: Div, back: Div, cx: &mut Context<Self>| {
            let area = std::rc::Rc::new(std::cell::Cell::new(Bounds::default()));
            let place = area.clone();
            let place = canvas(move |bounds, _, _| place.set(bounds), |_, _, _, _| {}).absolute().size_full();
            let press = cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                this.hold = Some(Hold::Shade { area: area.get(), light });
                this.shade_to(super::at(event.position), area.get(), light);
                cx.notify();
            });
            let body = div().relative().w(px(220.)).h(px(high)).child(back).child(place).child(mark);
            div().id(id).px(px(14.)).py(px(6.)).cursor_pointer().child(body).on_mouse_down(MouseButton::Left, press)
        };
        vec![part("editor-hue", 140., false, mark(h, 1. - s), field, cx), part("editor-light", 14., true, mark(l, 0.5), slider, cx)]
    }

    /// The bar with the brushes, over the lower one
    fn tools_bar(&mut self, scale: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let step = |this: &Self, back: bool| {
            let (id, name, able) = match back {
                true => ("editor-undo", "photo_editor_undo", this.scene.can_undo()),
                false => ("editor-redo", "photo_editor_redo", this.scene.can_redo()),
            };
            this.icon_button_as(id, name, if able && this.typing.is_none() { None } else { Some("mediaviewPipPlaybackInactive") }, scale)
        };
        let undo = step(self, true).on_click(cx.listener(|this, _, _, cx| this.step(true, cx)));
        let redo = step(self, false).on_click(cx.listener(|this, _, _, cx| this.step(false, cx)));
        let row = if self.palette { self.palette_row(cx) } else { self.tools_row(scale, cx) };
        super::pill(SKIP + BAR + BETWEEN, window).justify_between().child(undo).child(row).child(redo)
    }

    fn tools_row(&mut self, scale: f32, cx: &mut Context<Self>) -> Div {
        let ring = self.ring.get_or_insert_with(|| ring(scale)).clone();
        let color = self.shown_color();
        let parts = [16, 8, 0].map(|shift| (color >> shift & 0xff) as f32);
        let inner = anim::follow("editor-color", parts, 140, div(), |el, [r, g, b]| {
            let color = (r as u32) << 16 | (g as u32) << 8 | b as u32;
            // The ring, the gap and the border around the disc
            el.absolute().inset(px(4.)).rounded_full().bg(rgb(color))
        });
        let color = div()
            .id("editor-colors")
            .absolute()
            .left_0()
            .top(px((BAR - COLOR) / 2.))
            .size(px(COLOR))
            .rounded_full()
            .child(gpui::img(ring).absolute().size_full())
            .child(inner);
        let color = crate::ui::key_stop(color, "shadowFg").cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
            this.palette = true;
            cx.notify();
        }));
        let place = |at: usize| COLOR + GAP + at as f32 * (TOOL + GAP) - EXTRA;
        let tools: [_; 5] = std::array::from_fn(|at| self.tool_button(at, place(at), scale, cx));
        let mark = div().absolute().top(px((BAR - TOOL) / 2. - EXTRA + 3.)).size(px(30.)).rounded_full();
        let mark = mark.bg(c("mediaviewCaptionFg").opacity(0.35));
        // setToolSelectionVisible: words have no brush.
        let mark = if self.typing.is_some() { mark.invisible() } else { mark };
        let mark = anim::follow("editor-tool", [place(self.brushes.tool as usize) + 3.], 120, mark, |el, [x]| el.left(px(x)));
        let row = COLOR + (TOOL + GAP) * 5.;
        div().relative().flex_none().w(px(row)).h(px(BAR)).child(mark).child(color).children(tools)
    }

    fn tool_button(&self, at: usize, left: f32, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        const NAMES: [&str; 5] =
            ["photo_editor_pen", "photo_editor_arrow", "photo_editor_marker", "photo_editor_blur", "photo_editor_eraser"];
        let button = div()
            .id(NAMES[at])
            .absolute()
            .left(px(left))
            .top(px((BAR - TOOL) / 2. - EXTRA))
            .size(px(TOOL + EXTRA * 2.))
            .rounded_full()
            .cursor_pointer()
            .flex()
            .items_center()
            .justify_center()
            .child(icon(NAMES[at], gpui::white(), scale));
        crate::ui::key_stop(button, "shadowFg").on_click(cx.listener(move |this, _, _, cx| {
            this.words_done(true, cx);
            (this.brushes.tool, this.armed) = (Tool::ALL[at], None);
            this.scene.chosen = None;
            cx.notify();
        }))
    }

    /// The colours in place of the brushes: rebuildPalette
    fn palette_row(&self, cx: &mut Context<Self>) -> Div {
        let current = self.shown_color();
        let mut colors = COLORS.to_vec();
        if !colors.contains(&current) {
            // It takes the place of the last one: there is no room for more.
            colors[COLORS.len() - 1] = current;
        }
        let samples = colors.into_iter().map(|color| {
            let sample = div().id(("editor-sample", color as usize)).relative().size(px(TOOL)).rounded_full().cursor_pointer();
            let sample = match color == current {
                // The chosen one has a ring around it.
                true => sample.border_2().border_color(rgb(color)).child(div().absolute().inset(px(2.)).rounded_full().bg(rgb(color))),
                false => sample.bg(rgb(color)),
            };
            crate::ui::key_stop(sample, "shadowFg").on_click(cx.listener(move |this, _, _, cx| {
                this.palette = false;
                this.set_color(color);
                if this.typing.is_none() {
                    this.scene.settle();
                }
                cx.notify();
            }))
        });
        let samples: Vec<_> = samples.collect();
        // PlusCircle
        let line = || div().absolute().rounded_full().bg(c("mediaviewCaptionFg"));
        let plus = self.remembered("editor-more").size(px(TOOL)).rounded_full().cursor_pointer();
        let plus = plus.child(line().left(px(2.5)).right(px(2.5)).top(px(9.)).h(px(2.)));
        let plus = plus.child(line().top(px(2.5)).bottom(px(2.5)).left(px(9.)).w(px(2.)));
        let plus = crate::ui::key_stop(plus, "shadowFg").on_click(cx.listener(move |this, _, window, cx| {
            this.shade = rgb(current).into();
            this.open_menu(Menu::Color, window, cx);
        }));
        // photoEditorColorPaletteGap
        div().flex().items_center().gap(px(6.)).children(samples).child(plus)
    }

    /// Both bars of the second look
    pub(super) fn paint_bars(&mut self, scale: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let tools = self.tools_bar(scale, window, cx);
        let brush = self.icon_button("editor-brush", "photo_editor_paint", true, scale);
        // TextToolButton: a letter, half as high as its place of 42
        let glyph = div().absolute().inset_0().pt(px(3.)).flex().items_center().justify_center();
        let glyph = glyph.text_size(px(21.)).line_height(px(27.)).font_weight(gpui::FontWeight::SEMIBOLD).child("A");
        let typed = c(if self.typing.is_some() { "lightButtonFg" } else { "mediaviewPipControlsFg" });
        let words = self.plain_button("editor-words").text_color(typed).child(glyph);
        let words = words.on_click(cx.listener(|this, _, window, cx| this.words_new(window, cx)));
        let shapes = self.icon_button("editor-shapes", "photo_editor_shapes", self.armed.is_some(), scale);
        let shapes = shapes.on_click(cx.listener(|this, _, window, cx| {
            this.words_done(true, cx);
            this.open_menu(Menu::Shapes, window, cx);
        }));
        let picks = matches!(self.menu, Some((Menu::Stickers, _)));
        let stickers = self.icon_button("editor-stickers", "photo_editor_stickers", picks, scale);
        let stickers = stickers.on_click(cx.listener(|this, _, window, cx| {
            this.stickers_ask(cx);
            this.open_menu(Menu::Stickers, window, cx);
        }));
        let middle = [brush, stickers, words, shapes].map(|button| button.into_any_element()).into();
        let lower = super::bar(self.cancel_button(cx), middle, (self.done_words(), self.done_button(cx)), window);
        div().size_full().child(tools).child(lower)
    }

    /// The colour of what is chosen, or that of the brush
    fn shown_color(&self) -> u32 {
        match self.scene.thing() {
            Some(Thing { body: Body::Shape { color, .. } | Body::Text(Text { color, .. }), .. }) => *color,
            _ => self.brushes.now().color,
        }
    }

    fn shown_ratio(&self) -> f32 {
        match self.scene.thing() {
            Some(Thing { body: Body::Shape { line, .. }, .. }) => ((line - 1.) / 24.).clamp(LEAST, 1.),
            _ => self.brushes.now().ratio,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::frame::Turn;

    #[test]
    fn the_brushes_come_back_from_their_line() {
        let mut brushes = Brushes { tool: Tool::Blur, filled: true, ..Brushes::default() };
        brushes.kinds[1] = Brush { color: 0x0a0b0c, ratio: 0.25 };
        brushes.words = Text { look: Look::Opaque, face: Face::Monospace, align: Align::Right, size: 0.1, ..brushes.words };
        let line = brushes.line();
        assert_eq!(Brushes::read(&line).unwrap().line(), line);
        assert_eq!(Brushes::read(&line).unwrap().kinds[1].color, 0x0a0b0c);
        // A file that somebody has changed
        for bad in ["", "9", "pen", &line[..line.len() - 2], &line.replace("0a0b0c", "zz"), &line.replace("0.25", "NaN")] {
            assert!(Brushes::read(bad).is_none(), "{bad}");
        }
    }

    #[test]
    fn the_track_tells_the_size() {
        for ratio in [0.1, 0.5, 1.] {
            assert!((ratio_at(TRACK.0 + (TRACK.1 - TRACK.0) * (1. - ratio)) - ratio).abs() < 0.001);
        }
        assert_eq!((ratio_at(0.), ratio_at(HIGH)), (1., LEAST));
        assert_eq!((y_of(1.), y_of(LEAST)), TRACK);
        assert_eq!((width(LEAST), width(1.)), (3.4, 25.));
    }

    #[test]
    fn the_glass_holds_what_is_under_the_cursor() {
        let turn = Turn { quarters: 1, flip: true };
        let view = View { turn, scale: 2., center: (300., 200.), focus: (500., 400.) };
        let under = view.back((350., 170.));
        let near = View { scale: 3., ..view };
        let near = View { focus: held_focus(near, under, (350., 170.)), ..near };
        let (x, y) = near.map(under);
        assert!((x - 350.).abs() < 0.01 && (y - 170.).abs() < 0.01);
        // It does not leave the photo, and what is smaller stands in the middle.
        let place = Rect::new(0., 0., 600., 400.);
        let far = View { focus: (-900., 5000.), ..near };
        let turned = kept_focus(far, place, Rect::new(0., 0., 1000., 100.));
        assert!((turned.0 - 200. / 3.).abs() < 0.01 && turned.1 == 50., "{turned:?}");
    }
}
