//! Where things are in the photo editor: rectangles, the turned photo in the
//! window, and what a drag does to the crop. Nothing here knows of a window.
//! editor_crop.cpp and photo_editor_content.cpp of Telegram Desktop.

pub type Pt = (f32, f32);

/// photoEditorCropPointSize and photoEditorCropMinSize
pub const POINT: f32 = 10.;
const LEAST: f32 = 20.;
/// kMaxCanvasRatio: how much larger than the photo the canvas may grow
const CANVAS: f32 = 2.;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn new(x: f32, y: f32, w: f32, h: f32) -> Self {
        Self { x, y, w, h }
    }

    /// The rectangle between two of its corners, in any order
    pub fn between(a: Pt, b: Pt) -> Self {
        Self { x: a.0.min(b.0), y: a.1.min(b.1), w: (a.0 - b.0).abs(), h: (a.1 - b.1).abs() }
    }

    pub fn right(self) -> f32 {
        self.x + self.w
    }

    pub fn bottom(self) -> f32 {
        self.y + self.h
    }

    pub fn center(self) -> Pt {
        (self.x + self.w / 2., self.y + self.h / 2.)
    }

    pub fn has(self, (x, y): Pt) -> bool {
        x >= self.x && x < self.right() && y >= self.y && y < self.bottom()
    }

    pub fn holds(self, other: Self) -> bool {
        other.x >= self.x && other.y >= self.y && other.right() <= self.right() && other.bottom() <= self.bottom()
    }

    pub fn united(self, other: Self) -> Self {
        let least = (self.x.min(other.x), self.y.min(other.y));
        Self::between(least, (self.right().max(other.right()), self.bottom().max(other.bottom())))
    }

    /// What both have; empty when they do not meet
    pub fn common(self, other: Self) -> Self {
        let (x, y) = (self.x.max(other.x), self.y.max(other.y));
        let (right, bottom) = (self.right().min(other.right()), self.bottom().min(other.bottom()));
        Self { x, y, w: (right - x).max(0.), h: (bottom - y).max(0.) }
    }

    /// Larger by so much on every side
    pub fn grown(self, by: f32) -> Self {
        Self { x: self.x - by, y: self.y - by, w: self.w + by * 2., h: self.h + by * 2. }
    }

    pub fn moved(self, (x, y): Pt) -> Self {
        Self { x: self.x + x, y: self.y + y, ..self }
    }

    pub fn rounded(self) -> Self {
        let (x, y) = (self.x.round(), self.y.round());
        Self { x, y, w: self.w.round(), h: self.h.round() }
    }

    /// AdjustCropToInner: as large as fits, moved until nothing sticks out
    pub fn within(self, bounds: Self) -> Self {
        if bounds.w <= 0. || bounds.h <= 0. {
            return self;
        }
        let (w, h) = (self.w.min(bounds.w), self.h.min(bounds.h));
        let x = self.x.max(bounds.x).min(bounds.right() - w);
        Self { x, y: self.y.max(bounds.y).min(bounds.bottom() - h), w, h }
    }
}

/// How the photo is turned: so many quarters clockwise, and then mirrored
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Turn {
    pub quarters: u8,
    pub flip: bool,
}

impl Turn {
    /// Where a point beside the centre comes to
    pub fn map(self, (x, y): Pt) -> Pt {
        let (x, y) = match self.quarters {
            0 => (x, y),
            1 => (-y, x),
            2 => (-x, -y),
            _ => (y, -x),
        };
        (if self.flip { -x } else { x }, y)
    }

    pub fn back(self, (x, y): Pt) -> Pt {
        let x = if self.flip { -x } else { x };
        match self.quarters {
            0 => (x, y),
            1 => (y, -x),
            2 => (-x, -y),
            _ => (-y, x),
        }
    }

    /// FlipSizeByRotation
    pub fn size(self, (w, h): Pt) -> Pt {
        if self.quarters % 2 == 1 { (h, w) } else { (w, h) }
    }
}

/// How the photo lies in the window: `focus` is the point of the photo that
/// is at `center`, and one of its points takes `scale`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct View {
    pub turn: Turn,
    pub scale: f32,
    pub center: Pt,
    pub focus: Pt,
}

impl View {
    pub fn map(self, (x, y): Pt) -> Pt {
        let (x, y) = self.turn.map(((x - self.focus.0) * self.scale, (y - self.focus.1) * self.scale));
        (self.center.0 + x, self.center.1 + y)
    }

    pub fn back(self, (x, y): Pt) -> Pt {
        let (x, y) = self.turn.back((x - self.center.0, y - self.center.1));
        (self.focus.0 + x / self.scale, self.focus.1 + y / self.scale)
    }

    pub fn map_rect(self, rect: Rect) -> Rect {
        Rect::between(self.map((rect.x, rect.y)), self.map((rect.right(), rect.bottom())))
    }

    pub fn back_rect(self, rect: Rect) -> Rect {
        Rect::between(self.back((rect.x, rect.y)), self.back((rect.right(), rect.bottom())))
    }

    /// layoutTarget: the whole canvas in the middle of `area`, not larger
    /// than it is, with room around it while Ctrl is held.
    pub fn fit(area: Rect, canvas: Rect, turn: Turn, room: bool) -> Self {
        let (w, h) = turn.size((area.w - POINT, area.h - POINT));
        // kExpansionRoomRatio
        let part = if room { 0.7 } else { 1. };
        let scale = (w * part / canvas.w).min(h * part / canvas.h).min(1.).max(0.001);
        Self { turn, scale, center: area.center(), focus: canvas.center() }
    }

    /// layoutAnimationStep: a part of the way to another place, and whether
    /// it is there. `size` is that of the photo.
    pub fn follow(self, to: Self, ms: f32, size: Pt) -> (Self, bool) {
        // kLayoutMaxFrameDelta, kLayoutSmoothTau, kLayoutEpsilon
        let part = 1. - (-ms.clamp(0., 64.) / 60.).exp();
        let mix = |from: f32, to: f32| from + (to - from) * part;
        // The photo by its corner and its size, as it lies around the centre
        let shape = |view: Self| [-view.focus.0 * view.scale, -view.focus.1 * view.scale, size.0 * view.scale, size.1 * view.scale];
        let (now, end) = (shape(self), shape(to));
        let next: [f32; 4] = std::array::from_fn(|at| mix(now[at], end[at]));
        if next.iter().zip(end).all(|(next, end)| (next - end).abs() < 0.5) {
            return (to, true);
        }
        let scale = next[2] / size.0;
        (Self { scale, focus: (-next[0] / scale, -next[1] / scale), ..to }, false)
    }
}

/// The sides of the crop that a drag moves; all four move the whole crop.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Edge {
    pub left: bool,
    pub top: bool,
    pub right: bool,
    pub bottom: bool,
}

impl Edge {
    const ALL: Self = Self { left: true, top: true, right: true, bottom: true };

    pub fn is_all(self) -> bool {
        self == Self::ALL
    }

    /// PointOfEdge
    fn point(self, rect: Rect) -> Pt {
        if self.is_all() {
            return (0., 0.);
        }
        let place = |low: bool, high: bool, from: f32, length: f32| match (low, high) {
            (true, false) => from,
            (false, true) => from + length,
            _ => from + length / 2.,
        };
        (place(self.left, self.right, rect.x, rect.w), place(self.top, self.bottom, rect.y, rect.h))
    }

    /// Crop::mouseState: the corners first, then the sides, which a locked
    /// ratio does not have, then the inside.
    pub fn at(crop: Rect, at: Pt, locked: bool) -> Option<Self> {
        let edge = |left, top, right, bottom| Self { left, top, right, bottom };
        let corners = [
            edge(true, true, false, false),
            edge(false, true, true, false),
            edge(true, false, false, true),
            edge(false, false, true, true),
        ];
        let sides = [
            edge(true, false, false, false),
            edge(false, false, true, false),
            edge(false, true, false, false),
            edge(false, false, false, true),
        ];
        let near = |edge: &Self| {
            let (x, y) = edge.point(crop);
            Rect::new(x, y, 0., 0.).grown(POINT / 2.).has(at)
        };
        let along = |edge: &Self| {
            let (x, y) = edge.point(crop);
            let half = if edge.left || edge.right { (POINT / 2., (crop.h - POINT) / 2.) } else { ((crop.w - POINT) / 2., POINT / 2.) };
            (at.0 - x).abs() < half.0 && (at.1 - y).abs() < half.1
        };
        corners
            .into_iter()
            .find(near)
            .or_else(|| sides.into_iter().filter(|_| !locked).find(along))
            .or_else(|| crop.has(at).then_some(Self::ALL))
    }
}

/// A drag of the crop, all in the points of the window: InfoAtDown
#[derive(Clone, Copy, Debug)]
pub struct Drag {
    pub edge: Edge,
    crop: Rect,
    at: Pt,
    bounds: Rect,
    /// The photo
    inner: Rect,
    /// The ratio that is kept
    ratio: Option<f32>,
}

impl Drag {
    /// computeDownState. `place` is the whole area of the crop, and
    /// `expanding` lets the canvas grow past the photo.
    pub fn new(edge: Edge, crop: Rect, at: Pt, inner: Rect, place: Rect, locked: bool, expanding: bool) -> Self {
        let united = inner.united(crop);
        let bounds = if expanding && !edge.is_all() {
            // expansionBounds
            let (w, h) = (inner.w * CANVAS, inner.h * CANVAS);
            let low = ((united.right() - w).min(united.x), (united.bottom() - h).min(united.y));
            let high = ((united.x + w).max(united.right()), (united.y + h).max(united.bottom()));
            place.grown(-POINT / 2.).common(Rect::between(low, high)).united(crop)
        } else {
            united
        };
        Self { edge, crop, at, bounds, inner, ratio: locked.then_some(crop.w / crop.h.max(1.)) }
    }

    /// The crop for the place of the mouse
    pub fn to(&self, at: Pt) -> Rect {
        let (dx, dy) = (at.0 - self.at.0, at.1 - self.at.1);
        if self.edge.is_all() {
            return self.crop.moved((dx, dy)).within(self.bounds);
        }
        let (edge, crop, bounds) = (self.edge, self.crop, self.bounds);
        // How much each side grows outwards
        let (mut x, mut y) = (if edge.left { -dx } else { dx }, if edge.top { -dy } else { dy });
        let room = (
            if edge.left { crop.x - bounds.x } else { bounds.right() - crop.right() },
            if edge.top { crop.y - bounds.y } else { bounds.bottom() - crop.bottom() },
        );
        let (mut least_w, mut least_h) = (LEAST, LEAST);
        if let Some(ratio) = self.ratio {
            least_w *= ratio.max(1.);
            least_h /= ratio.min(1.);
            // A square follows the one that moves less; others follow x.
            if (ratio - 1.).abs() < 0.001 {
                x = x.min(y);
            }
            x = x.min(room.0).min(room.1 * ratio);
            y = x / ratio;
        }
        // performCrop: at least so much of the photo stays in it.
        let inward = (
            (crop.w - least_w).min(if edge.left { self.inner.right() - least_w - crop.x } else { crop.right() - least_w - self.inner.x }),
            (crop.h - least_h).min(if edge.top { self.inner.bottom() - least_h - crop.y } else { crop.bottom() - least_h - self.inner.y }),
        );
        x = x.min(room.0).max(-inward.0.max(0.));
        y = y.min(room.1).max(-inward.1.max(0.));
        if let Some(ratio) = self.ratio {
            x = x.max(y * ratio);
            y = x / ratio;
        }
        let mut sides = (crop.x, crop.y, crop.right(), crop.bottom());
        if edge.left {
            sides.0 -= x;
        } else if edge.right {
            sides.2 += x;
        }
        if edge.top {
            sides.1 -= y;
        } else if edge.bottom {
            sides.3 += y;
        }
        Rect::between((sides.0, sides.1), (sides.2, sides.3))
    }
}

/// setAspectRatio: the largest crop of a ratio, around the middle of the one
/// that was
pub fn with_ratio(crop: Rect, inner: Rect, ratio: f32) -> Rect {
    let bounds = inner.united(crop);
    let (mut w, mut h) = (bounds.w, bounds.w / ratio);
    if h > bounds.h {
        (w, h) = (bounds.h * ratio, bounds.h);
    }
    let (x, y) = crop.center();
    Rect::new(x - w / 2., y - h / 2., w, h).within(bounds)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn near(a: Rect, b: Rect) -> bool {
        [a.x - b.x, a.y - b.y, a.w - b.w, a.h - b.h].iter().all(|v| v.abs() < 0.01)
    }

    #[test]
    fn a_turned_photo_lies_where_it_should() {
        let photo = Rect::new(0., 0., 400., 200.);
        let area = Rect::new(20., 40., 310., 310.);
        for quarters in 0..4 {
            for flip in [false, true] {
                let turn = Turn { quarters, flip };
                let view = View::fit(area, photo, turn, false);
                assert_eq!(view.scale, 0.75);
                let seen = view.map_rect(photo);
                assert_eq!(seen.center(), area.center());
                assert_eq!((seen.w, seen.h), turn.size((300., 150.)));
                // Every point comes back.
                let there = view.back(view.map((30., 170.)));
                assert!((there.0 - 30.).abs() < 0.01 && (there.1 - 170.).abs() < 0.01);
            }
        }
        // A quarter clockwise brings the upper left corner to the right, and
        // the mirror brings it back to the left.
        let corner = |flip| View::fit(area, photo, Turn { quarters: 1, flip }, false).map((0., 0.));
        assert_eq!(corner(false), (250., 45.));
        assert_eq!(corner(true), (100., 45.));
        // A small photo keeps its size, with Ctrl there is room around it.
        let small = Rect::new(0., 0., 30., 30.);
        assert_eq!(View::fit(area, small, Turn::default(), true).scale, 1.);
        assert!((View::fit(area, photo, Turn::default(), true).scale - 0.525).abs() < 0.001);
    }

    #[test]
    fn the_layout_moves_smoothly_and_ends() {
        let (area, photo) = (Rect::new(0., 0., 410., 410.), Rect::new(0., 0., 400., 200.));
        let from = View::fit(area, photo, Turn::default(), false);
        let to = View::fit(area, photo.united(Rect::new(-200., 0., 400., 200.)), Turn::default(), false);
        let (first, over) = from.follow(to, 16., (400., 200.));
        assert!(!over && first.scale < from.scale && first.scale > to.scale);
        let mut view = from;
        let steps = (0..100).take_while(|_| {
            let (next, over) = view.follow(to, 16., (400., 200.));
            view = next;
            !over
        });
        assert!(steps.count() < 40);
        assert_eq!(view, to);
    }

    #[test]
    fn the_mouse_finds_the_edges() {
        let crop = Rect::new(100., 100., 200., 100.);
        let edge = |at, locked| Edge::at(crop, at, locked);
        assert_eq!(edge((102., 97.), false), Some(Edge { left: true, top: true, ..Default::default() }));
        assert_eq!(edge((301., 150.), false), Some(Edge { right: true, ..Default::default() }));
        assert_eq!(edge((200., 97.), false), Some(Edge { top: true, ..Default::default() }));
        assert!(edge((200., 150.), false).unwrap().is_all());
        // With a ratio only the corners are left.
        assert_eq!(edge((301., 150.), true), None);
        assert!(edge((298., 150.), true).unwrap().is_all());
        assert_eq!(edge((50., 50.), false), None);
    }

    #[test]
    fn a_drag_stays_on_the_photo() {
        let photo = Rect::new(100., 100., 400., 200.);
        let place = Rect::new(0., 0., 600., 400.);
        let drag = |edge: Edge, crop: Rect, by: Pt, locked: bool, expanding: bool| {
            let from = (crop.x, crop.y);
            Drag::new(edge, crop, from, photo, place, locked, expanding).to((from.0 + by.0, from.1 + by.1))
        };
        let corner = Edge { right: true, bottom: true, ..Default::default() };
        let crop = Rect::new(100., 100., 200., 100.);
        assert_eq!(drag(corner, crop, (50., 20.), false, false), Rect::new(100., 100., 250., 120.));
        // Not past the photo, and not smaller than the least
        assert_eq!(drag(corner, crop, (900., 900.), false, false), photo);
        assert_eq!(drag(corner, crop, (-900., -900.), false, false), Rect::new(100., 100., 20., 20.));
        // The whole crop moves and keeps its size.
        assert_eq!(drag(Edge::ALL, crop, (500., 10.), false, false), Rect::new(300., 110., 200., 100.));
        // With Ctrl it goes to the edge of its place: 5 are left.
        assert_eq!(drag(corner, photo, (900., 900.), false, true), Rect::new(100., 100., 495., 295.));
        // A ratio is kept up to the first border.
        assert!(near(drag(corner, crop, (100., 0.), true, false), Rect::new(100., 100., 300., 150.)));
        assert!(near(drag(corner, crop, (900., 0.), true, false), photo));
        assert!(near(drag(corner, crop, (-900., 0.), true, false), Rect::new(100., 100., 40., 20.)));
        let top = Edge { left: true, top: true, ..Default::default() };
        let square = Rect::new(200., 150., 100., 100.);
        assert!(near(drag(top, square, (-30., -80.), true, false), Rect::new(170., 120., 130., 130.)));
    }

    #[test]
    fn a_ratio_takes_the_largest_crop() {
        let photo = Rect::new(0., 0., 400., 200.);
        assert_eq!(with_ratio(photo, photo, 1.), Rect::new(100., 0., 200., 200.));
        // Around the middle of the old crop, but on the photo
        assert_eq!(with_ratio(Rect::new(0., 0., 50., 50.), photo, 1.), Rect::new(0., 0., 200., 200.));
        assert_eq!(with_ratio(photo, photo, 4.), Rect::new(0., 50., 400., 100.));
    }
}
