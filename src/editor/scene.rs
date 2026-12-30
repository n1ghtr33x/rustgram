//! What is drawn on a photo, in the points of the photo, and the way back
//! through its changes. scene.cpp and the items of Telegram Desktop.

use super::frame::{Pt, Rect, Turn};
use std::sync::Arc;

/// What was done to a photo. It is kept with the photo, so that the editor
/// goes on from it when it is opened again: PhotoModifications.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Edits {
    /// In whole points of the photo; past its edges when the canvas has grown
    pub crop: Option<Rect>,
    pub turn: Turn,
    /// From 0 to 100
    pub enhance: u8,
    pub items: Vec<Item>,
}

impl Edits {
    pub fn is_none(&self) -> bool {
        *self == Self::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tool {
    Pen,
    Arrow,
    Marker,
    Blur,
    Eraser,
}

impl Tool {
    pub const ALL: [Self; 5] = [Self::Pen, Self::Arrow, Self::Marker, Self::Blur, Self::Eraser];

    /// strokeWidth: photoEditorMarkerSizeMultiplier, photoEditorBlurSizeMultiplier
    pub fn width(self, size: f32) -> f32 {
        match self {
            Self::Marker => size * 2.5,
            Self::Blur => size * 3.,
            _ => size,
        }
    }
}

/// A stroke of a brush. The eraser rubs out parts of strokes only, and what
/// it did is kept with each of them.
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub tool: Tool,
    pub color: u32,
    pub size: f32,
    pub path: Arc<[Pt]>,
    pub rubbed: Vec<(f32, Arc<[Pt]>)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    Circle,
    Rectangle,
    Star,
    Bubble,
    Arrow,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    Default,
    Italic,
    Serif,
    Condensed,
    Monospace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Look {
    Plain,
    Framed,
    SemiTransparent,
    Opaque,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Text {
    pub text: String,
    /// The same before long lines were wrapped
    pub typed: String,
    pub color: u32,
    /// The height of the font
    pub size: f32,
    pub look: Look,
    pub face: Face,
    pub align: Align,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Body {
    Shape { shape: Shape, color: u32, line: f32, filled: bool, bend: f32 },
    Text(Text),
    /// A picture as PNG
    Picture(Arc<[u8]>),
}

/// ItemBase: something that is moved, turned and resized
#[derive(Clone, Debug, PartialEq)]
pub struct Thing {
    pub center: Pt,
    pub size: Pt,
    /// Degrees clockwise
    pub angle: f32,
    pub flip: bool,
    /// Words that ask for words, or a shape that is still too small
    pub faint: bool,
    pub body: Body,
}

impl Thing {
    /// A point of the photo as the thing sees it: from its middle
    pub fn inside(&self, at: Pt) -> Pt {
        let (x, y) = (at.0 - self.center.0, at.1 - self.center.1);
        let (sin, cos) = (-self.angle.to_radians()).sin_cos();
        (x * cos - y * sin, x * sin + y * cos)
    }

    pub fn outside(&self, (x, y): Pt) -> Pt {
        let (sin, cos) = self.angle.to_radians().sin_cos();
        (self.center.0 + x * cos - y * sin, self.center.1 + x * sin + y * cos)
    }

    pub fn has(&self, at: Pt) -> bool {
        let (x, y) = self.inside(at);
        x.abs() <= self.size.0 / 2. && y.abs() <= self.size.1 / 2.
    }

    /// The upright rectangle around it
    pub fn bounds(&self) -> Rect {
        let (w, h) = (self.size.0 / 2., self.size.1 / 2.);
        let corners = [(-w, -h), (w, -h), (w, h), (-w, h)].map(|corner| self.outside(corner));
        let first = Rect::between(corners[0], corners[2]);
        first.united(Rect::between(corners[1], corners[3]))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    Line(Line),
    Thing(Thing),
}

impl Item {
    pub fn thing(&self) -> Option<&Thing> {
        match self {
            Self::Thing(thing) => Some(thing),
            Self::Line(_) => None,
        }
    }
}

/// The items in the order in which they lie over each other, and their history.
#[derive(Clone, Debug, Default)]
pub struct Scene {
    pub items: Vec<Item>,
    /// Another number with every change
    pub version: u64,
    past: Vec<Vec<Item>>,
    future: Vec<Vec<Item>>,
    /// The thing that is chosen
    pub chosen: Option<usize>,
    /// What was there when a drag began
    held: Option<Vec<Item>>,
}

impl Scene {
    /// Begins a change that takes several steps: `settle` makes one of them.
    pub fn hold(&mut self) {
        self.held.get_or_insert_with(|| self.items.clone());
    }

    pub fn settle(&mut self) {
        self.version += 1;
        if let Some(before) = self.held.take().filter(|before| *before != self.items) {
            self.past.push(before);
            // The other way ends where something new is done: clearRedoList.
            self.future.clear();
        }
    }

    /// Goes back to what `hold` saw.
    pub fn drop_held(&mut self) {
        self.version += 1;
        if let Some(before) = self.held.take() {
            self.items = before;
            self.chosen = None;
        }
    }

    pub fn change<R>(&mut self, change: impl FnOnce(&mut Vec<Item>) -> R) -> R {
        self.settle();
        self.hold();
        let result = change(&mut self.items);
        self.settle();
        result
    }

    pub fn add(&mut self, item: Item) {
        let thing = item.thing().is_some();
        self.change(|items| items.push(item));
        self.chosen = thing.then(|| self.items.len() - 1);
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        !self.future.is_empty()
    }

    pub fn undo(&mut self) -> bool {
        self.settle();
        let Some(before) = self.past.pop() else { return false };
        self.future.push(std::mem::replace(&mut self.items, before));
        self.chosen = None;
        true
    }

    pub fn redo(&mut self) -> bool {
        self.settle();
        let Some(after) = self.future.pop() else { return false };
        self.past.push(std::mem::replace(&mut self.items, after));
        self.chosen = None;
        true
    }

    pub fn thing(&self) -> Option<&Thing> {
        self.items.get(self.chosen?)?.thing()
    }

    pub fn thing_mut(&mut self) -> Option<&mut Thing> {
        self.version += 1;
        match self.items.get_mut(self.chosen?)? {
            Item::Thing(thing) => Some(thing),
            Item::Line(_) => None,
        }
    }

    /// The uppermost thing at a point of the photo
    pub fn find(&self, at: Pt) -> Option<usize> {
        self.items.iter().rposition(|item| item.thing().is_some_and(|thing| thing.has(at)))
    }

    /// The eraser: it rubs out what strokes are there, and nothing else.
    /// There is no step back from what touched nothing.
    pub fn rub(&mut self, size: f32, path: &Arc<[Pt]>) {
        self.change(|items| {
            for item in items {
                if let Item::Line(line) = item
                    && meet(&line.path, path, (line.tool.width(line.size) + size) / 2.)
                {
                    line.rubbed.push((size, path.clone()));
                }
            }
        });
    }

    /// A press lifts a thing over all others.
    pub fn raise(&mut self, at: usize) {
        self.version += 1;
        let item = self.items.remove(at);
        self.items.push(item);
        self.chosen = Some(self.items.len() - 1);
    }

    /// raiseItem and lowerItem: the chosen thing changes places with the next.
    pub fn shift(&mut self, up: bool) {
        let Some(at) = self.chosen else { return };
        let Some(to) = (if up { Some(at + 1) } else { at.checked_sub(1) }).filter(|to| *to < self.items.len()) else {
            return;
        };
        self.change(|items| items.swap(at, to));
        self.chosen = Some(to);
    }

    /// actionDuplicate: a third of its size further
    pub fn double(&mut self) {
        let Some(mut thing) = self.thing().cloned() else { return };
        thing.center = (thing.center.0 + thing.size.0 / 3., thing.center.1 + thing.size.1 / 3.);
        self.add(Item::Thing(thing));
    }

    pub fn flip(&mut self) {
        // Words are not mirrored: ItemText::actionFlip.
        if self.thing().is_none_or(|thing| matches!(thing.body, Body::Text(_))) {
            return;
        }
        self.settle();
        self.hold();
        if let Some(thing) = self.thing_mut() {
            thing.flip = !thing.flip;
        }
        self.settle();
    }

    pub fn delete(&mut self) {
        if let Some(at) = self.chosen.take() {
            self.change(|items| items.remove(at));
        }
    }
}

/// Whether two strokes come as near as `reach` to each other
fn meet(a: &[Pt], b: &[Pt], reach: f32) -> bool {
    // ponytail: every point with every point. The points of a stroke are at
    // most 15 apart, so nothing slips through between them.
    let reach = reach + 8.;
    a.iter().any(|a| b.iter().any(|b| (a.0 - b.0).hypot(a.1 - b.1) < reach))
}

/// The points of a stroke while it is drawn: addStrokePoint. Points that are
/// too near are left out, and long gaps get points between.
pub fn draw_to(path: &mut Vec<Pt>, to: Pt, zoom: f32) {
    let Some(last) = path.last().copied() else { return path.push(to) };
    let far = (to.0 - last.0).hypot(to.1 - last.1);
    // kMinPointDistanceBase and kMaxPointDistance
    let least = if zoom > 1. { 2. / zoom } else { 2. * zoom };
    if far < least {
        return;
    }
    let steps = (far / (15. / zoom.max(1.))).ceil().max(1.) as usize;
    path.extend((1..=steps).map(|step| {
        let part = step as f32 / steps as f32;
        (last.0 + (to.0 - last.0) * part, last.1 + (to.1 - last.1) * part)
    }));
}

/// A part of an outline
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Seg {
    Move(Pt),
    Line(Pt),
    Quad(Pt, Pt),
}

/// The curve of a stroke: smoothed twice, through the middles of its parts,
/// and the head of an arrow. renderSegment and drawArrowHead.
pub fn curve(tool: Tool, size: f32, path: &[Pt], finished: bool) -> Vec<Seg> {
    let [first, .., last] = path else { return Vec::new() };
    let mut smooth = path.to_vec();
    if smooth.len() >= 4 {
        for _ in 0..2 {
            let from = smooth.clone();
            for at in 2..from.len() - 1 {
                // kSmoothingStrength
                let part = |get: fn(Pt) -> f32| get(from[at]) * 0.5 + (get(from[at - 1]) + get(from[at + 1])) * 0.25;
                smooth[at] = (part(|p| p.0), part(|p| p.1));
            }
        }
    }
    let middle = |a: Pt, b: Pt| ((a.0 + b.0) / 2., (a.1 + b.1) / 2.);
    let mut segs = vec![Seg::Move(*first), Seg::Line(middle(smooth[0], smooth[1]))];
    segs.extend(smooth[1..].windows(2).map(|pair| Seg::Quad(pair[0], middle(pair[0], pair[1]))));
    segs.push(Seg::Line(*last));
    if tool == Tool::Arrow && finished {
        // photoEditorArrowHeadMinDistanceFactor, photoEditorArrowHeadLengthFactor
        // and photoEditorArrowHeadAngleDegrees
        let far = |p: &&Pt| (p.0 - last.0).hypot(p.1 - last.1) >= size * 1.5;
        let base = path.iter().rev().skip(1).find(far).unwrap_or(first);
        let way = (last.0 - base.0, last.1 - base.1);
        let length = way.0.hypot(way.1);
        if length > 0. {
            let angle = way.1.atan2(way.0);
            for side in [26f32, -26.] {
                let (sin, cos) = (angle + side.to_radians()).sin_cos();
                segs.push(Seg::Move(*last));
                segs.push(Seg::Line((last.0 - cos * size * 2.5, last.1 - sin * size * 2.5)));
            }
        }
    }
    segs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(tool: Tool, points: &[Pt]) -> Item {
        Item::Line(Line { tool, color: 0, size: 4., path: points.into(), rubbed: Vec::new() })
    }

    fn thing(center: Pt, size: Pt) -> Thing {
        let body = Body::Shape { shape: Shape::Circle, color: 0, line: 2., filled: false, bend: 0. };
        Thing { center, size, angle: 0., flip: false, faint: false, body }
    }

    #[test]
    fn steps_lead_back_and_forth() {
        let mut scene = Scene::default();
        assert!(!scene.undo() && !scene.redo());
        scene.add(line(Tool::Pen, &[(0., 0.), (50., 0.)]));
        scene.add(Item::Thing(thing((100., 100.), (40., 20.))));
        assert_eq!(scene.chosen, Some(1));
        // A drag is one step, however many moves it had.
        scene.hold();
        for x in 0..5 {
            scene.thing_mut().unwrap().center.0 = 200. + x as f32;
        }
        scene.settle();
        assert!(scene.undo());
        assert_eq!(scene.items[1].thing().unwrap().center, (100., 100.));
        assert!(scene.redo());
        assert_eq!(scene.items[1].thing().unwrap().center, (204., 100.));
        // Something new ends the way forward.
        assert!(scene.undo() && scene.can_redo());
        scene.add(line(Tool::Pen, &[(0., 9.), (50., 9.)]));
        assert!(!scene.can_redo() && scene.items.len() == 3);
        assert!(scene.undo() && scene.undo() && scene.undo() && !scene.can_undo());
        assert!(scene.items.is_empty());
        // A drag that came back to its place is no step.
        scene.hold();
        scene.settle();
        assert!(!scene.can_undo() && scene.can_redo());
    }

    #[test]
    fn the_eraser_takes_strokes_only() {
        let items = vec![
            line(Tool::Pen, &[(0., 0.), (10., 0.), (20., 0.)]),
            line(Tool::Pen, &[(0., 300.), (10., 300.)]),
            Item::Thing(thing((10., 0.), (40., 40.))),
        ];
        let mut scene = Scene { items, ..Default::default() };
        let rubbed = |scene: &Scene| scene.items.iter().map(|item| matches!(item, Item::Line(line) if !line.rubbed.is_empty())).collect::<Vec<_>>();
        scene.rub(5., &[(10., -20.), (10., 20.), (10., 5.)].into());
        assert_eq!(rubbed(&scene), [true, false, false]);
        assert!(scene.undo());
        assert_eq!(rubbed(&scene), [false; 3]);
        // Nothing was there.
        scene.rub(5., &[(500., 500.), (510., 500.)].into());
        assert!(!scene.can_undo());
    }

    #[test]
    fn things_change_their_places() {
        let items = vec![Item::Thing(thing((0., 0.), (90., 30.))), Item::Thing(thing((10., 0.), (20., 20.)))];
        let mut scene = Scene { items, ..Default::default() };
        assert_eq!((scene.find((10., 0.)), scene.find((-40., 0.)), scene.find((-40., 20.))), (Some(1), Some(0), None));
        scene.raise(0);
        assert_eq!(scene.items[1].thing().unwrap().size, (90., 30.));
        scene.shift(false);
        assert_eq!((scene.chosen, scene.items[0].thing().unwrap().size), (Some(0), (90., 30.)));
        scene.shift(false);
        assert_eq!(scene.chosen, Some(0));
        scene.double();
        assert_eq!(scene.items[2].thing().unwrap().center, (30., 10.));
        scene.delete();
        scene.delete();
        assert_eq!(scene.items.len(), 2);
        // A turned thing is found where it is seen.
        let turned = Thing { angle: 90., ..thing((0., 0.), (90., 30.)) };
        assert!(turned.has((0., 40.)) && !turned.has((40., 0.)));
        let around = turned.bounds();
        assert!((around.w - 30.).abs() < 0.01 && (around.h - 90.).abs() < 0.01);
    }

    #[test]
    fn strokes_are_smooth_and_have_no_gaps() {
        let mut path = Vec::new();
        for to in [(0., 0.), (1., 0.), (3., 0.), (43., 0.)] {
            draw_to(&mut path, to, 1.);
        }
        assert_eq!(path.len(), 5);
        assert!(path.windows(2).all(|pair| (1.9..=15.).contains(&(pair[1].0 - pair[0].0))));
        let pen = curve(Tool::Pen, 4., &path, true);
        assert_eq!((pen[0], *pen.last().unwrap()), (Seg::Move((0., 0.)), Seg::Line((43., 0.))));
        // The head: two lines back from the tip, while it is drawn there is none.
        let arrow = curve(Tool::Arrow, 4., &path, true);
        assert_eq!(arrow.len(), pen.len() + 4);
        let Seg::Line((x, y)) = arrow[pen.len() + 1] else { panic!() };
        assert!((x - (43. - 8.988)).abs() < 0.01 && (y + 4.384).abs() < 0.01, "{x} {y}");
        assert_eq!(curve(Tool::Arrow, 4., &path, false).len(), pen.len());
        assert!(curve(Tool::Pen, 4., &path[..1], true).is_empty());
    }
}
