//! What is put on a photo and stays a thing there: it is chosen, moved,
//! turned, resized and drawn by the mouse. scene_item_base.cpp,
//! scene_item_shape.cpp and the tool for shapes of scene.cpp.

use super::{
    Editor, Hold, Menu,
    draw::{self, arrow, arrow_height},
    frame::{Pt, Rect, View},
    row,
    scene::{Align, Body, Face, Item, Look, Shape, Thing},
};
use crate::kit::{anim, icons::icon, lang::t, theme::c};
use gpui::{Context, CursorStyle, Div, Modifiers, PathBuilder, Pixels, Point, Stateful, Window, div, point, prelude::*, px};

/// photoEditorItemHandleSize and photoEditorStickyTrigger
const HANDLE: f32 = 10.;
const STICKY: f32 = 12.;
/// kStickyLines
const LINES: usize = 5;
/// kShapeDragThreshold
const DRAFT: f32 = 4.;
/// kSnapAngle
const STEP: f32 = 45.;

/// What is moved by the mouse, and the place where it was taken
#[derive(Clone, Copy)]
pub enum Grip {
    /// How far the mouse is from the middle
    Whole(Pt),
    Left,
    Right,
    /// The middle of an arrow
    Bend,
    /// A new shape, from the point of the photo where it begins
    Draft(Pt, Shape),
}

fn snapped(angle: f32) -> f32 {
    (angle / STEP).round() * STEP
}

/// computeSticky for one of the axes: how far a thing goes to one of the five
/// lines of the canvas, and where that line is. The middle of a thing and of
/// the canvas come before the edges.
fn stick((from, length): (f32, f32), (start, whole): (f32, f32), trigger: f32) -> Option<(f32, f32)> {
    let mut found: Vec<(usize, f32, f32)> = Vec::new();
    for line in 0..LINES {
        let place = start + whole * line as f32 / (LINES - 1) as f32;
        let rank = if line * 2 == LINES - 1 { 0 } else if line % (LINES - 1) == 0 { 1 } else { 2 };
        for (edge, part) in [(1, 0.), (0, 0.5), (1, 1.)] {
            found.push((edge * 3 + rank, place - from - length * part, place));
        }
    }
    found.sort_by_key(|(rank, ..)| *rank);
    let (mut kept, mut best) = (Vec::<f32>::new(), None);
    for (_, shift, place) in found {
        if shift.abs() > trigger || kept.iter().any(|other| (other - shift).abs() < trigger * 2.) {
            continue;
        }
        kept.push(shift);
        if best.is_none_or(|(old, _): (f32, f32)| shift.abs() <= old.abs()) {
            best = Some((shift, place));
        }
    }
    best
}

/// A thing as wide as it is told: words change their font with it, and the
/// frame of an arrow follows its head.
fn resize(thing: &mut Thing, width: f32) {
    let part = width / thing.size.0;
    thing.size = match &mut thing.body {
        Body::Shape { shape: Shape::Arrow, line, bend, .. } => (width, arrow_height(width, *line, *bend)),
        Body::Text(text) => {
            text.size = (text.size * part).max(1.);
            draw::lay(text).size
        }
        _ => (width, thing.size.1 * part),
    };
}

/// The handle of the bend: it lies on the curve.
fn bend_at(thing: &Thing) -> Option<Pt> {
    let Body::Shape { shape: Shape::Arrow, line, bend, .. } = thing.body else { return None };
    let shaft = arrow((thing.size.0 - line).max(1.), line, bend);
    let middle = |get: fn(Pt) -> f32| (get(shaft.start) + get(shaft.end)) / 4. + get(shaft.control) / 2.;
    Some((middle(|p| p.0) * if thing.flip { -1. } else { 1. }, middle(|p| p.1)))
}

/// updateShapeDrawing: the shape between the point where the mouse went down
/// and the one where it is
fn draft(thing: &mut Thing, from: Pt, to: Pt, turned: f32, shift: bool) {
    let delta = (to.0 - from.0, to.1 - from.1);
    let (sin, cos) = turned.to_radians().sin_cos();
    let (mut w, mut h) = (delta.0 * cos + delta.1 * sin, delta.1 * cos - delta.0 * sin);
    let Body::Shape { shape, line, bend, .. } = thing.body else { return };
    if shape == Shape::Arrow {
        let length = delta.0.hypot(delta.1).max(1.);
        let mirror = if thing.flip { -1. } else { 1. };
        let angle = mirror * h.atan2(mirror * w).to_degrees();
        thing.angle = turned + if shift { snapped(angle) } else { angle };
        thing.center = (from.0 + delta.0 / 2., from.1 + delta.1 / 2.);
        thing.size = (length, arrow_height(length, line, bend));
        return;
    }
    if shift {
        let aspect = aspect(shape);
        let side = w.abs().max(h.abs() / aspect);
        (w, h) = (side.copysign(w), (side * aspect).copysign(h));
    }
    thing.angle = turned;
    thing.center = (from.0 + (cos * w - sin * h) / 2., from.1 + (sin * w + cos * h) / 2.);
    thing.size = (w.abs().max(1.), h.abs().max(1.));
}

/// defaultAspectRatio
fn aspect(shape: Shape) -> f32 {
    if shape == Shape::Star { 1.809017 / 1.902113 } else { 1. }
}

impl Editor {
    /// _sizeLimits: how small and how large a thing may be
    fn limits(&self, thing: &Thing) -> (f32, f32) {
        let side = self.size.0.max(self.size.1);
        // kMinSizeRatio and kImageMaxSizeRatio
        let most = if matches!(thing.body, Body::Picture(_)) { 4. } else { 1. };
        ((side * 0.05).max(1.), side * most)
    }

    /// A new thing in the middle of the canvas, upright for the eye
    pub(super) fn put(&mut self, size: Pt, body: Body) {
        let turned = -90. * self.turn.quarters as f32;
        let center = self.canvas().center();
        let thing = Thing { center, size, angle: turned, flip: self.turn.flip, faint: false, body };
        self.scene.add(Item::Thing(thing));
    }

    /// The shape with the brush that is taken now
    fn new_shape(&self, shape: Shape) -> Body {
        let brush = self.brushes.now();
        Body::Shape { shape, color: brush.color, line: self.brushes.size(), filled: self.brushes.filled, bend: 0. }
    }

    fn usual_size(&self, shape: Shape) -> Pt {
        // DefaultShapeSize
        let side = self.size.0.min(self.size.1) * 2. / 5.;
        match shape {
            Shape::Arrow => (side, arrow_height(side, self.brushes.size(), 0.)),
            shape => (side, side * aspect(shape)),
        }
    }

    /// Which part of the chosen thing is at a place of the window
    fn grip(&self, at: Pt) -> Option<Grip> {
        let (view, thing) = (self.view?, self.scene.thing()?);
        let near = |to: Pt| {
            let (x, y) = view.map(thing.outside(to));
            (x - at.0).hypot(y - at.1) <= HANDLE / 2. + 3.
        };
        let half = thing.size.0 / 2.;
        match () {
            _ if bend_at(thing).is_some_and(near) => Some(Grip::Bend),
            _ if near((half, 0.)) => Some(Grip::Right),
            _ if near((-half, 0.)) => Some(Grip::Left),
            _ => None,
        }
    }

    /// A press on a thing, on its handle or with a shape in hand. The way to
    /// the brush is free when it says no.
    pub(super) fn thing_press(&mut self, at: Pt, view: View) -> bool {
        let point = view.back(at);
        let grip = if let Some(shape) = self.armed {
            self.scene.chosen = None;
            Grip::Draft(point, shape)
        } else if let Some(grip) = self.grip(at) {
            grip
        } else if let Some(found) = self.scene.find(point) {
            self.scene.raise(found);
            let center = self.scene.thing().map_or(point, |thing| thing.center);
            Grip::Whole((center.0 - point.0, center.1 - point.1))
        } else {
            return false;
        };
        self.scene.hold();
        self.hold = Some(Hold::Thing { from: at, grip, drags: false });
        true
    }

    pub(super) fn thing_move(&mut self, at: Pt, keys: Modifiers) {
        let Some(view) = self.view else { return };
        let Some(Hold::Thing { from, grip, drags }) = &mut self.hold else { return };
        let grip = *grip;
        let far = (at.0 - from.0).abs() + (at.1 - from.1).abs();
        let first = !*drags;
        *drags |= far >= if let Grip::Draft(..) = grip { DRAFT } else { super::paint::DRAG };
        if !*drags {
            return;
        }
        let point = view.back(at);
        if let Grip::Draft(_, shape) = grip
            && first
        {
            let body = self.new_shape(shape);
            let thing = Thing { center: point, size: (1., 1.), angle: 0., flip: self.turn.flip, faint: false, body };
            self.scene.items.push(Item::Thing(thing));
            self.scene.chosen = Some(self.scene.items.len() - 1);
        }
        let Some(limits) = self.scene.thing().map(|thing| self.limits(thing)) else { return };
        let (canvas, turned) = (self.canvas(), -90. * self.turn.quarters as f32);
        self.guides = [None; 2];
        let Some(thing) = self.scene.thing_mut() else { return };
        let local = thing.inside(point);
        let distance = (point.0 - thing.center.0, point.1 - thing.center.1);
        match grip {
            Grip::Whole(away) => {
                thing.center = (point.0 + away.0, point.1 + away.1);
                if keys.shift {
                    let (own, trigger) = (thing.bounds(), STICKY / view.scale);
                    let x = stick((own.x, own.w), (canvas.x, canvas.w), trigger);
                    let y = stick((own.y, own.h), (canvas.y, canvas.h), trigger);
                    thing.center.0 += x.map_or(0., |(shift, _)| shift);
                    thing.center.1 += y.map_or(0., |(shift, _)| shift);
                    self.guides = [x, y].map(|found| found.map(|(_, place)| place));
                }
            }
            Grip::Bend => {
                if let Body::Shape { line, bend, .. } = &mut thing.body {
                    // kArrowMaxBendRatio
                    *bend = (local.1 / (0.35 * (thing.size.0 - *line).max(1.))).clamp(-1., 1.);
                    thing.size.1 = arrow_height(thing.size.0, *line, *bend);
                }
            }
            Grip::Left | Grip::Right => {
                let shape = if let Body::Shape { shape, .. } = thing.body { Some(shape) } else { None };
                if let Some(shape) = shape.filter(|_| keys.control && !keys.shift) {
                    let side = |half: f32| (half * 2.).abs().clamp(limits.0, limits.1);
                    match shape {
                        Shape::Arrow => resize(thing, side(local.0)),
                        _ => thing.size = (side(local.0), side(local.1)),
                    }
                    return;
                }
                if !keys.shift {
                    resize(thing, (distance.0.hypot(distance.1) * 2.).clamp(limits.0, limits.1));
                }
                let back = if let Grip::Left = grip { 180. } else { 0. };
                let angle = distance.1.atan2(distance.0).to_degrees() + back;
                thing.angle = (if keys.shift { snapped(angle) } else { angle }).rem_euclid(360.);
            }
            Grip::Draft(from, shape) => {
                draft(thing, from, point, turned, keys.shift);
                thing.size = (thing.size.0.min(limits.1), thing.size.1.min(limits.1));
                thing.faint = thing.size.0 < limits.0 || (shape != Shape::Arrow && thing.size.1 < limits.0);
            }
        }
    }

    /// finishShapeDrawing, and the end of every other drag
    pub(super) fn thing_drop(&mut self, grip: Grip, drags: bool) {
        self.guides = [None; 2];
        let Grip::Draft(from, shape) = grip else { return self.scene.settle() };
        if self.scene.thing().is_some_and(|thing| thing.faint) {
            return self.scene.drop_held();
        }
        self.scene.settle();
        if !drags {
            // A click puts a shape of the usual size there.
            self.put(self.usual_size(shape), self.new_shape(shape));
            if let Some(thing) = self.scene.thing_mut() {
                thing.center = from;
            }
        }
        self.armed = None;
    }

    pub(super) fn thing_cursor(&self, at: Pt) -> CursorStyle {
        match self.grip(at) {
            _ if self.armed.is_some() => CursorStyle::Crosshair,
            Some(_) => CursorStyle::OpenHand,
            None => CursorStyle::Arrow,
        }
    }

    /// Colours the chosen shape or the words, and gives a shape the width of
    /// the brush. Returns whether there was one of them.
    pub(super) fn tint(&mut self, color: Option<u32>, size: Option<f32>) -> bool {
        if !matches!(self.scene.thing(), Some(Thing { body: Body::Shape { .. } | Body::Text(_), .. })) {
            return false;
        }
        self.scene.hold();
        let Some(thing) = self.scene.thing_mut() else { return false };
        let width = thing.size.0;
        match &mut thing.body {
            Body::Shape { color: old, line, .. } => {
                *old = color.unwrap_or(*old);
                *line = size.unwrap_or(*line);
            }
            Body::Text(text) => {
                text.color = color.unwrap_or(text.color);
                self.brushes.words.color = text.color;
                return true;
            }
            Body::Picture(_) => {}
        }
        if let Body::Shape { shape: Shape::Arrow, .. } = thing.body {
            resize(thing, width);
        }
        true
    }

    /// ItemBase::paint: the frame of the chosen thing with its handles, and
    /// the lines that it sticks to
    pub(super) fn thing_over(&self, view: View) -> impl FnOnce(&mut Window) + use<> {
        let thing = self.scene.thing().filter(|_| self.typing.is_none()).cloned();
        let place = view.map_rect(self.canvas());
        let canvas = self.canvas();
        let guides = [
            self.guides[0].map(|x| view.map_rect(Rect::new(x, canvas.y, 0., canvas.h))),
            self.guides[1].map(|y| view.map_rect(Rect::new(canvas.x, y, canvas.w, 0.))),
        ];
        move |window| {
            for guide in guides.into_iter().flatten() {
                let line = guide.grown(1.).common(place.grown(1.)); // photoEditorStickyLineWidth
                window.paint_quad(gpui::fill(super::bounds(line), gpui::white()));
            }
            let Some(thing) = thing else { return };
            let at = |to: Pt| view.map(thing.outside(to));
            let (w, h) = (thing.size.0 / 2., thing.size.1 / 2.);
            let mut frame = PathBuilder::stroke(px(1.)).dash_array(&[px(4.), px(2.)]);
            for (number, corner) in [(-w, -h), (w, -h), (w, h), (-w, h), (-w, -h)].into_iter().enumerate() {
                let (x, y) = at(corner);
                let to = point(px(x), px(y));
                if number == 0 { frame.move_to(to) } else { frame.line_to(to) }
            }
            if let Ok(frame) = frame.build() {
                window.paint_path(frame, gpui::white());
            }
            for handle in [Some((-w, 0.)), Some((w, 0.)), bend_at(&thing)].into_iter().flatten() {
                anim::paint_disc(at(handle), HANDLE / 2. + 0.5, gpui::white(), window);
                anim::paint_disc(at(handle), HANDLE / 2. - 0.5, c("photoEditorItemBaseHandleFg"), window);
            }
        }
    }

    /// The menu of a thing: contextMenuEvent of the items
    pub(super) fn thing_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(found) = self.view.and_then(|view| self.scene.find(view.back(super::at(at)))) else { return };
        self.scene.raise(found);
        self.menu = Some((Menu::Thing, at));
        cx.notify();
    }

    fn act(&mut self, act: impl FnOnce(&mut Self), cx: &mut Context<Self>) {
        self.menu = None;
        act(self);
        cx.notify();
    }

    pub(super) fn thing_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let fg = c("mediaviewMenuFg");
        let Some(thing) = self.scene.thing() else { return Vec::new() };
        let mut rows = Vec::new();
        if let Body::Text(text) = &thing.body {
            let looks = [
                (Look::Plain, "photo_editor_text_plain", t("lng_photo_editor_text_style_plain")),
                (Look::Framed, "photo_editor_text_framed", t("lng_photo_editor_text_style_framed")),
                (Look::SemiTransparent, "photo_editor_text_semi", t("lng_photo_editor_text_style_semi_transparent")),
                (Look::Opaque, "photo_editor_text_opaque", t("lng_photo_editor_text_style_opaque")),
            ];
            rows.extend(looks.map(|(look, name, label)| {
                let picture = match look == text.look {
                    true => icon("player_player_check", c("mediaPlayerActiveFg"), scale),
                    false => icon(name, fg, scale),
                };
                row(name, label, Some(picture)).on_click(cx.listener(move |this, _, _, cx| {
                    this.act(|this| this.restyle(|text| text.look = look), cx)
                }))
            }));
            let font = row("editor-font", t("lng_photo_editor_font"), Some(icon("menu_fonts", fg, scale)));
            rows.push(font.child(more()).on_click(cx.listener(|this, _, _, cx| {
                this.menu = this.menu.map(|(_, at)| (Menu::Font, at));
                cx.notify();
            })));
            let next = match text.align {
                Align::Left => Align::Center,
                Align::Center => Align::Right,
                Align::Right => Align::Left,
            };
            let align = row("editor-align", t("lng_photo_editor_align"), None);
            let align = align.child(lines(text.align, fg)).on_click(cx.listener(move |this, _, _, cx| {
                this.restyle(|text| text.align = next);
                cx.notify();
            }));
            rows.push(align.mb(px(11.)).child(divider()));
        }
        let words = matches!(thing.body, Body::Text(_));
        let delete = row("editor-delete", t("lng_photo_editor_menu_delete"), Some(icon("menu_delete", fg, scale)));
        // The keys are written in the menu of the other things only.
        let delete = delete.when(!words, |el| el.child(keys("Del"))).on_click(cx.listener(|this, _, _, cx| {
            this.act(|this| this.scene.delete(), cx)
        }));
        let double = row("editor-double", t("lng_photo_editor_menu_duplicate"), Some(icon("menu_copy", fg, scale)));
        let double = double.when(!words, |el| el.child(keys("Ctrl+D")));
        let double = double.on_click(cx.listener(|this, _, _, cx| this.act(|this| this.scene.double(), cx)));
        if words {
            rows.extend([double, delete]);
        } else {
            let flip = row("editor-mirror", t("lng_photo_editor_menu_flip"), Some(icon("photo_editor_flip", fg, scale)));
            let flip = flip.child(keys("Ctrl+S")).on_click(cx.listener(|this, _, _, cx| this.act(|this| this.scene.flip(), cx)));
            rows.extend([delete, flip, double]);
        }
        rows
    }

    pub(super) fn font_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let now = match self.scene.thing() {
            Some(Thing { body: Body::Text(text), .. }) => text.face,
            _ => return Vec::new(),
        };
        const NAMES: [&str; 5] = [
            "lng_photo_editor_font_default",
            "lng_photo_editor_font_italic",
            "lng_photo_editor_font_serif",
            "lng_photo_editor_font_condensed",
            "lng_photo_editor_font_monospace",
        ];
        let rows = Face::ALL.into_iter().zip(NAMES).map(|(face, name)| {
            let check = (face == now).then(|| icon("player_player_check", c("mediaPlayerActiveFg"), scale));
            row(name, t(name), check)
                .on_click(cx.listener(move |this, _, _, cx| this.act(|this| this.restyle(|text| text.face = face), cx)))
        });
        rows.collect()
    }

    /// showShapesMenu. A click with a modifier puts the shape there at once.
    pub(super) fn shape_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let filled = self.brushes.filled;
        let rows = [
            (Shape::Circle, "photo_editor_shape_circle", "photo_editor_shape_circle_fill", t("lng_photo_editor_shape_circle")),
            (Shape::Rectangle, "photo_editor_shape_rectangle", "photo_editor_shape_rectangle_fill", t("lng_photo_editor_shape_rectangle")),
            (Shape::Star, "photo_editor_shape_star", "photo_editor_shape_star_fill", t("lng_photo_editor_shape_star")),
            (Shape::Bubble, "photo_editor_shape_bubble", "photo_editor_shape_bubble_fill", t("lng_photo_editor_shape_bubble")),
            (Shape::Arrow, "photo_editor_shape_arrow", "photo_editor_shape_arrow", t("lng_photo_editor_shape_arrow")),
        ];
        let mut rows: Vec<_> = rows
            .into_iter()
            .map(|(shape, empty, full, label)| {
                let picture = icon(if filled { full } else { empty }, c("mediaviewMenuFg"), scale);
                row(empty, label, Some(picture)).on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                    let at_once = event.modifiers().modified();
                    this.act(
                        |this| match at_once {
                            true => this.put(this.usual_size(shape), this.new_shape(shape)),
                            false => (this.armed, this.scene.chosen) = (Some(shape), None),
                        },
                        cx,
                    )
                }))
            })
            .collect();
        if let Some(last) = rows.pop() {
            rows.push(last.mb(px(11.)).child(divider()));
        }
        // photoEditorMenuRoundCheck
        let ring = div().absolute().left(px(17.)).top(px(8.)).size(px(20.)).rounded_full().border_2();
        let ring = match filled {
            true => ring.border_color(c("mediaviewTextLinkFg")).bg(c("mediaviewTextLinkFg")).child(
                icon("default_checkbox_check", c("groupCallMenuBg"), scale).absolute().left(px(1.)).top(px(4.)),
            ),
            false => ring.border_color(c("groupCallMemberNotJoinedStatus")),
        };
        let check = row("editor-filled", t("lng_photo_editor_shape_filled"), None).child(ring);
        rows.push(check.on_click(cx.listener(|this, _, _, cx| {
            this.brushes.filled = !this.brushes.filled;
            cx.notify();
        })));
        rows
    }
}

/// The line that parts the entries of a menu, under one of them
pub(super) fn divider() -> Div {
    div().absolute().left_0().right_0().bottom(px(-6.)).h(px(1.)).bg(c("groupCallMenuBgOver"))
}

fn keys(keys: &'static str) -> Div {
    div().ml(px(24.)).text_color(c("groupCallMemberNotJoinedStatus")).child(keys)
}

/// The arrow of an entry that leads to more of them
fn more() -> Div {
    div().ml(px(24.)).child("\u{203a}")
}

/// AlignAction: four lines that go to the side of the words
fn lines(align: Align, color: gpui::Hsla) -> Div {
    let line = |wide: f32| div().w(px(wide)).h(px(1.5)).rounded_full().bg(color);
    let stack = div().absolute().left(px(19.)).top(px(11.)).w(px(16.)).flex().flex_col().gap(px(2.5));
    let stack = match align {
        Align::Left => stack.items_start(),
        Align::Center => stack.items_center(),
        Align::Right => stack.items_end(),
    };
    stack.children([16., 10., 16., 10.].map(line))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shape(shape: Shape, flip: bool) -> Thing {
        let body = Body::Shape { shape, color: 0, line: 4., filled: false, bend: 0. };
        Thing { center: (0., 0.), size: (1., 1.), angle: 0., flip, faint: false, body }
    }

    #[test]
    fn things_stick_to_the_lines_of_the_canvas() {
        let canvas = (0., 400.);
        // The middle of the thing is 3 from the middle of the canvas.
        assert_eq!(stick((157., 80.), canvas, 12.), Some((3., 200.)));
        // The right edge to the right edge
        assert_eq!(stick((325., 80.), canvas, 12.), Some((-5., 400.)));
        assert_eq!(stick((130., 30.), canvas, 12.), None);
    }

    #[test]
    fn a_shape_is_drawn_between_two_points() {
        let mut circle = shape(Shape::Circle, false);
        draft(&mut circle, (10., 10.), (50., 90.), 0., false);
        assert_eq!((circle.center, circle.size), ((30., 50.), (40., 80.)));
        draft(&mut circle, (100., 100.), (60., 90.), 0., true);
        assert_eq!((circle.center, circle.size), ((80., 80.), (40., 40.)));
        // On a photo that lies on its side the frame is upright for the eye.
        draft(&mut circle, (0., 0.), (40., 80.), -90., false);
        assert!((circle.size.0 - 80.).abs() < 0.01 && (circle.size.1 - 40.).abs() < 0.01);
        assert!((circle.center.0 - 20.).abs() < 0.01 && (circle.center.1 - 40.).abs() < 0.01);
        assert_eq!(circle.angle, -90.);
        let mut arrow = shape(Shape::Arrow, false);
        draft(&mut arrow, (0., 0.), (100., 90.), 0., true);
        assert_eq!(arrow.angle, 45.);
        // The tip is where the mouse is, also when the photo is mirrored.
        for flip in [false, true] {
            let mut arrow = shape(Shape::Arrow, flip);
            draft(&mut arrow, (0., 0.), (30., -40.), 0., false);
            let tip = arrow.outside((if flip { -25. } else { 25. }, 0.));
            assert!((tip.0 - 30.).abs() < 0.01 && (tip.1 + 40.).abs() < 0.01, "{flip} {tip:?}");
        }
    }

    #[test]
    fn a_thing_keeps_its_form() {
        let mut star = Thing { size: (100., 50.), ..shape(Shape::Star, false) };
        resize(&mut star, 200.);
        assert_eq!(star.size, (200., 100.));
        let mut arrow = Thing { size: (100., 9.), ..shape(Shape::Arrow, true) };
        resize(&mut arrow, 200.);
        assert_eq!(arrow.size, (200., arrow_height(200., 4., 0.)));
        if let Body::Shape { bend, .. } = &mut arrow.body {
            *bend = 1.;
        }
        let (_, y) = bend_at(&arrow).unwrap();
        assert!((y - 0.35 * 196.).abs() < 0.01);
    }
}
