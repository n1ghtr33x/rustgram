//! The ring around the photo of someone who has stories: a part for every
//! story, the new ones with a gradient. outline_segments.cpp

use crate::kit::theme::c;
use gpui::{
    Background, Canvas, Hsla, PathBuilder, Pixels, Point, canvas, linear_color_stop, linear_gradient, point, prelude::*, px,
};
use std::{ops::Range, sync::LazyLock, time::Instant};

/// kOutlineSegmentsMax
const MOST: usize = 50;
/// What turns goes on from here.
static START: LazyLock<Instant> = LazyLock::new(Instant::now);
/// A whole turn, in the parts of a degree that Qt counts with
const FULL: f32 = 360. * 16.;

#[derive(Clone, Copy)]
pub struct Ring {
    pub count: usize,
    /// How many of them are new; those are the last ones.
    pub new: usize,
    /// The width of the line of the new ones and how far its middle is from
    /// the centre, and then of those that were seen
    pub fresh: (f32, f32),
    pub seen: (f32, f32),
    /// The radius of the corners of a photo that is not round
    pub corners: Option<f32>,
    /// How far the gaps between the parts are open
    pub open: f32,
    pub seen_fg: Hsla,
    /// One colour for the new ones in place of the gradient
    pub plain: Option<Hsla>,
}

/// Where the stories of `shown` begin and how long they are, in degrees
/// against the clock from the right side. The newest one is number 0 and
/// begins at the top.
fn parts(count: usize, shown: Range<usize>, open: f32) -> Vec<(f32, f32)> {
    let gap = if FULL > 1.1 * 160. * count as f32 { 160. } else { FULL / (count as f32 * 1.1) };
    let length = FULL / count as f32 - gap;
    let spin = gap * (1. - open);
    let mut start = FULL / 4. + gap / 2. + 3. * spin;
    let mut parts: Vec<(f32, f32)> = Vec::new();
    for i in 0..count {
        if shown.contains(&i) {
            parts.push((start, length + spin));
        } else if let Some(last) = parts.last_mut() {
            // While the ring is closed, nothing is left free for the others.
            last.1 += (gap + length) * (1. - open);
        }
        start += length + gap;
    }
    parts.into_iter().map(|(from, length)| (from / 16., length / 16.)).collect()
}

/// The point at `degrees` against the clock
fn on(center: Point<Pixels>, radius: f32, degrees: f32) -> Point<Pixels> {
    let (sin, cos) = degrees.to_radians().sin_cos();
    point(center.x + px(radius * cos), center.y - px(radius * sin))
}

fn arc(path: &mut PathBuilder, center: Point<Pixels>, radius: f32, from: f32, length: f32) {
    let pieces = (length.abs() / 90.).ceil().max(1.);
    for piece in 1..=pieces as usize {
        let to = on(center, radius, from + length * piece as f32 / pieces);
        path.arc_to(point(px(radius), px(radius)), px(0.), false, length < 0., to);
    }
}

/// A line along a part of the ring, with round ends
fn stroke(path: &mut PathBuilder, center: Point<Pixels>, (line, radius): (f32, f32), (from, length): (f32, f32)) {
    let half = line / 2.;
    path.move_to(on(center, radius + half, from));
    arc(path, center, radius + half, from, length);
    arc(path, on(center, radius, from + length), half, from + length, 180.);
    arc(path, center, radius - half, from + length, -length);
    arc(path, on(center, radius, from), half, from + 180., 180.);
    path.close();
}

/// The line around the whole photo; `corners` is as large as `radius` when it is round.
fn around(path: &mut PathBuilder, center: Point<Pixels>, (line, radius): (f32, f32), corners: f32) {
    let away = px(radius - corners);
    let corner = |at: usize| match at {
        0 => point(center.x + away, center.y - away),
        1 => point(center.x - away, center.y - away),
        2 => point(center.x - away, center.y + away),
        _ => point(center.x + away, center.y + away),
    };
    for (round, inner) in [(corners + line / 2., false), ((corners - line / 2.).max(0.), true)] {
        path.move_to(on(corner(if inner { 3 } else { 0 }), round, 0.));
        for step in 0..4 {
            let (at, length) = if inner { (3 - step, -90.) } else { (step, 90.) };
            let from = at as f32 * 90. + if inner { 90. } else { 0. };
            path.line_to(on(corner(at), round, from));
            arc(path, corner(at), round, from, length);
        }
        path.close();
    }
}

/// The gradient goes over the whole ring, not over the part that is drawn. So
/// a speck in two corners makes the path as large.
fn corners(path: &mut PathBuilder, center: Point<Pixels>, (line, radius): (f32, f32)) {
    let edge = px(radius + line / 2.);
    for side in [-edge, edge] {
        let corner = point(center.x + side, center.y + side);
        path.move_to(corner);
        path.line_to(point(corner.x + px(0.01), corner.y));
        path.line_to(point(corner.x, corner.y + px(0.01)));
        path.close();
    }
}

/// UnreadStoryOutlineGradient: from the top right corner to the bottom left
/// one, where the gradient of GPUI is already over
fn fresh_colors((line, radius): (f32, f32)) -> Background {
    let over = std::f32::consts::FRAC_1_SQRT_2 * radius / (radius + line / 2.);
    let stops = [("groupCallLive1", 0.5 - over), ("groupCallMuted1", 0.5 + over)];
    let [from, to] = stops.map(|(name, at)| linear_color_stop(c(name), at));
    linear_gradient(225., from, to)
}

/// The ring of somebody whose story is uploaded: a part of it that goes round,
/// or a red one if that has failed
pub fn sending(size: (f32, f32), sent: Result<f32, ()>) -> Canvas<()> {
    /// kUploadRotationDuration and kUploadArcMin
    const TURN: f32 = 3.;
    const LEAST: f32 = 4.;
    let paint = move |bounds: gpui::Bounds<Pixels>, _, window: &mut gpui::Window, _: &mut gpui::App| {
        let center = bounds.center();
        let mut path = PathBuilder::fill();
        corners(&mut path, center, size);
        match sent {
            Err(()) => around(&mut path, center, size, size.1),
            Ok(part) => {
                let sweep = (360. * part).clamp(LEAST, 359.9);
                let spin = START.elapsed().as_secs_f32() / TURN % 1.;
                stroke(&mut path, center, size, (90. - spin * 360. - sweep, sweep));
                window.request_animation_frame();
            }
        }
        let Ok(path) = path.build() else { return };
        match sent {
            Err(()) => window.paint_path(path, c("attentionButtonFg")),
            Ok(_) => window.paint_path(path, fresh_colors(size)),
        }
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

/// Draws the ring in the middle of the element.
pub fn ring(ring: Ring) -> Canvas<()> {
    let paint = move |bounds: gpui::Bounds<Pixels>, _, window: &mut gpui::Window, _: &mut gpui::App| {
        let center = bounds.center();
        let count = ring.count.min(MOST);
        let new = ring.new.min(count);
        for (size, shown) in [(ring.fresh, 0..new), (ring.seen, new..count)] {
            let fresh = shown.start == 0 && new > 0;
            // Around a forum there is one line, without parts.
            let hidden = !fresh && new > 0 && ring.corners.is_some();
            if size.0 <= 0. || shown.is_empty() || hidden {
                continue;
            }
            let mut path = PathBuilder::fill();
            corners(&mut path, center, size);
            match ring.corners {
                Some(corners) => around(&mut path, center, size, corners),
                None if count == 1 => around(&mut path, center, size, size.1),
                None => parts(count, shown, ring.open)
                    .into_iter()
                    .for_each(|part| stroke(&mut path, center, size, part)),
            }
            let Ok(path) = path.build() else { continue };
            let color = if fresh { ring.plain } else { Some(ring.seen_fg) };
            match color {
                Some(color) => window.paint_path(path, color),
                None => window.paint_path(path, fresh_colors(size)),
            }
        }
    };
    canvas(|_, _, _| (), paint).absolute().inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_story_has_its_part() {
        // Three stories, one of them new: it begins at the top, and all of
        // them with their gaps go around once.
        let (new, seen) = (parts(3, 0..1, 1.), parts(3, 1..3, 1.));
        assert_eq!((new.len(), seen.len()), (1, 2));
        assert_eq!(new[0], (95., 110.));
        assert_eq!(seen[0].0, 95. + 120.);
        assert_eq!(seen[1].0 + seen[1].1 + 10., 95. + 360.);
        // While it is closed, the new ones take the whole ring.
        let closed = parts(3, 0..1, 0.);
        assert_eq!(closed.iter().map(|part| part.1).sum::<f32>(), 360.);
        // So many stories still leave gaps.
        assert!(parts(MOST, 0..MOST, 1.).iter().all(|part| part.1 > 0.));
    }
}
