//! The particles that hide a spoiler: lib_ui/ui/effects/spoiler_mess.cpp.
//! Sixty frames of a square tile are drawn once for a colour, and any place
//! is filled with them. That takes longer than a frame of the window, so it is
//! done aside, and one colour covers the place until then.

use crate::{app::hidden, kit::anim};
use gpui::{App, Bounds, Corners, Hsla, Pixels, Point, RenderImage, Rgba, Window, WindowId, fill, point, px, size};
use image::{Frame, RgbaImage};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet, hash_map::Entry},
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

const SIDE: f32 = 128.;
const FRAMES: u32 = 60;
/// kDefaultFrameDuration
const STEP: u64 = 33;
/// kImageSpoilerDarkenAlpha
const DARK: f32 = 32. / 255.;

/// The colour of the particles, which picture, and the pixels of its side
type Key = ([u8; 3], bool, u32);

thread_local! {
    /// Nothing stands for a tile that is being made
    static TILES: RefCell<HashMap<Key, Option<Arc<RenderImage>>>> = RefCell::default();
    /// When the last frame was drawn, unless they stand still, and how long they have moved
    static CLOCK: Cell<(Option<Instant>, Duration)> = const { Cell::new((None, Duration::ZERO)) };
    /// The windows that will be drawn again for the next frame
    static WAITING: RefCell<HashSet<WindowId>> = RefCell::default();
}

/// DefaultDescriptorText and DefaultDescriptorImage
struct Mess {
    count: u32,
    /// Milliseconds
    fade: f32,
    shown: f32,
    speed: (f32, f32),
}

const TEXT: Mess = Mess { count: 9000, fade: 200., shown: 200., speed: (4., 8.) };
const PICTURE: Mess = Mess { count: 3000, fade: 300., shown: 0., speed: (10., 20.) };

/// How much of each pixel a particle covers: a rounded rectangle one pixel
/// from the corner of its square (GenerateSprite).
fn sprite(kind: u32, scale: f32) -> (u32, Vec<f32>) {
    let (min, more) = (1.5 * scale, 0.5 * scale);
    let wide = min + more * [1., 0.5, 0., 0., 0.][kind as usize];
    let high = min + more * [0., 0., 0., 0.5, 1.][kind as usize];
    let side = 2 + (2. * scale).ceil() as u32;
    let radius = min / 2.;
    let inside = |x: f32, y: f32| {
        let dx = (x - 1. - wide / 2.).abs() - (wide / 2. - radius);
        let dy = (y - 1. - high / 2.).abs() - (high / 2. - radius);
        dx.max(0.).hypot(dy.max(0.)) <= radius
    };
    let covered = |x: u32, y: u32| {
        let points = (0..16).filter(|i| inside(x as f32 + (i % 4) as f32 / 4. + 0.125, y as f32 + (i / 4) as f32 / 4. + 0.125));
        points.count() as f32 / 16.
    };
    (side, (0..side * side).map(|at| covered(at % side, at / side)).collect())
}

/// GenerateSpoilerMess: how much the particles cover of each pixel of each frame.
fn mess(mess: &Mess, side: u32) -> Vec<Vec<f32>> {
    let scale = side as f32 / SIDE;
    let mut seed = 0x2545_F491u32;
    let mut random = || {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        seed as f32 / u32::MAX as f32
    };
    let sprites: Vec<_> = (0..5).map(|kind| sprite(kind, scale)).collect();
    let (life, whole) = (2. * mess.fade + mess.shown, (FRAMES as u64 * STEP) as f32);
    let mut frames = vec![vec![0f32; (side * side) as usize]; FRAMES as usize];
    for index in 0..mess.count {
        let start = index as f32 * whole / mess.count as f32;
        let speed = (mess.speed.0 + (mess.speed.1 - mess.speed.0) * random()) / life;
        let up = if random() < 0.5 { -1. } else { 1. };
        let dx = 2. * random() - 1.;
        let dy = up * (1. - dx * dx).sqrt();
        let (x, y) = ((random() * side as f32).floor(), (random() * side as f32).floor());
        let (wide, covers) = &sprites[(random() * 5.) as usize % 5];
        for (number, frame) in frames.iter_mut().enumerate() {
            let now = (number as f32 * STEP as f32 - start).rem_euclid(whole);
            if now <= 0. || now >= life {
                continue;
            }
            let seen = (now / mess.fade).min((life - now) / mess.fade).min(1.);
            let place = |from: f32, step: f32| (from + (now * speed * step).round()).rem_euclid(side as f32) as u32;
            let (x, y) = (place(x, dx), place(y, dy));
            for (at, cover) in covers.iter().enumerate().filter(|(_, cover)| **cover > 0.) {
                let (px, py) = ((x + at as u32 % wide) % side, (y + at as u32 / wide) % side);
                let pixel = &mut frame[(py * side + px) as usize];
                *pixel += seen * cover * (1. - *pixel);
            }
        }
    }
    frames
}

fn tile((color, picture, side): Key) -> Arc<RenderImage> {
    let [r, g, b] = color;
    let frames = mess(if picture { &PICTURE } else { &TEXT }, side);
    let frames = frames.into_iter().map(|covers| {
        Frame::new(RgbaImage::from_fn(side, side, |x, y| {
            let cover = covers[(y * side + x) as usize];
            if !picture {
                return image::Rgba([b, g, r, (cover * 255.).round() as u8]);
            }
            // White over a black that is hardly there
            let alpha = cover + DARK * (1. - cover);
            let light = (cover / alpha * 255.).round() as u8;
            image::Rgba([light, light, light, (alpha * 255.).round() as u8])
        }))
    });
    Arc::new(RenderImage::new(frames.collect::<Vec<_>>()))
}

/// Makes a tile aside and draws the window again when it is there.
fn make(key: Key, window: &mut Window, cx: &mut App) {
    let view = window.current_view();
    let window = window.window_handle();
    let made = cx.background_executor().spawn(async move { tile(key) });
    cx.spawn(async move |cx| {
        let made = made.await;
        TILES.with_borrow_mut(|tiles| tiles.insert(key, Some(made)));
        let _ = window.update(cx, |_, _, cx| cx.notify(view));
    })
    .detach();
}

/// SpoilerAnimation::index: the frame of this moment. While nothing moves
/// the time stands too.
fn frame(moves: bool) -> usize {
    let (last, mut run) = CLOCK.get();
    let now = Instant::now();
    if let Some(last) = last {
        run += (now - last).min(anim::span(STEP));
    }
    CLOCK.set((moves.then_some(now), run));
    let step = anim::span(STEP).as_millis().max(1);
    (run.as_millis() / step % FRAMES as u128) as usize
}

/// Asks for the next frame, once for all spoilers of a window.
fn wake(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    if !WAITING.with_borrow_mut(|waiting| waiting.insert(id)) {
        return;
    }
    let view = window.current_view();
    let window = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(anim::span(STEP)).await;
        WAITING.with_borrow_mut(|waiting| waiting.remove(&id));
        let _ = window.update(cx, |_, _, cx| cx.notify(view));
    })
    .detach();
}

/// Fills places with particles; the pattern begins at `origin`, so that it
/// goes on from line to line. A picture has white ones on something darker
/// and its own corners. Only what is in sight is drawn, and only in the
/// active window it moves.
pub fn cover(
    places: &[Bounds<Pixels>],
    origin: Point<Pixels>,
    corners: Corners<Pixels>,
    // None for a picture
    color: Option<Hsla>,
    window: &mut Window,
    cx: &mut App,
) {
    let seen = window.content_mask().bounds;
    let mut places = places.iter().filter(|place| place.intersects(&seen)).peekable();
    if places.peek().is_none() {
        return;
    }
    let scale = window.scale_factor();
    let of = |v: f32| (v * 255.).round() as u8;
    let paint = color.map(Rgba::from).map_or([255; 3], |color| [of(color.r), of(color.g), of(color.b)]);
    let key = (paint, color.is_none(), (SIDE * scale).round() as u32);
    let image = TILES.with_borrow_mut(|tiles| {
        // Those of another theme or of another screen; a tile takes some
        // megabytes. ponytail: all go at once, an order of use if more
        // colours than these are ever seen together.
        if tiles.len() > 8 && !tiles.contains_key(&key) {
            tiles.drain().filter_map(|(_, old)| old).for_each(|old| drop(window.drop_image(old)));
        }
        match tiles.entry(key) {
            Entry::Occupied(known) => known.get().clone(),
            Entry::Vacant(place) => {
                place.insert(None);
                make(key, window, cx);
                None
            }
        }
    });
    let Some(image) = image else {
        // What the particles cover of a text, and what is behind those of a picture
        let plain = color.map_or(gpui::black().opacity(DARK), |color| color.opacity(0.4));
        return places.for_each(|place| window.paint_quad(fill(*place, plain).corner_radii(corners)));
    };
    let still = anim::STILL.load(Ordering::Relaxed) || crate::media::power::saves(crate::media::power::CHAT_SPOILER);
    let moves = !still && (window.is_window_active() || hidden::on());
    let frame = frame(moves);
    let side = px(key.2 as f32 / scale);
    // On whole pixels, or the particles would be smeared
    let origin = origin.map(|v| px((v.as_f32() * scale).round() / scale));
    for place in places {
        let from = (place.origin - origin).map(|v| (v / side).floor() as i32);
        let till = (place.bottom_right() - origin).map(|v| (v / side).floor() as i32);
        for (x, y) in (from.y..=till.y).flat_map(|y| (from.x..=till.x).map(move |x| (x, y))) {
            let tile = Bounds::new(point(origin.x + side * x as f32, origin.y + side * y as f32), size(side, side));
            let part = tile.intersect(place);
            if part.size.width <= px(0.) || part.size.height <= px(0.) || !part.intersects(&seen) {
                continue;
            }
            let at = |across: bool, down: bool, radius: Pixels| if across && down { radius } else { px(0.) };
            let (left, right) = (part.left() <= place.left(), part.right() >= place.right());
            let (top, bottom) = (part.top() <= place.top(), part.bottom() >= place.bottom());
            let corners = Corners {
                top_left: at(left, top, corners.top_left),
                top_right: at(right, top, corners.top_right),
                bottom_right: at(right, bottom, corners.bottom_right),
                bottom_left: at(left, bottom, corners.bottom_left),
            };
            let _ = window.paint_image(part, tile, corners, image.clone(), frame, false);
        }
    }
    if moves {
        wake(window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_particles_go_round_and_are_spread_evenly() {
        let frames = mess(&TEXT, 128);
        let filled = |frame: &Vec<f32>| frame.iter().sum::<f32>() / frame.len() as f32;
        let shares: Vec<f32> = frames.iter().map(filled).collect();
        // About a third of the particles is alive in any frame, also in the first and the last.
        assert!(shares.iter().all(|share| (0.2..0.6).contains(share)), "{shares:?}");
        let change = |a: &Vec<f32>, b: &Vec<f32>| a.iter().zip(b).map(|(a, b)| (a - b).abs()).sum::<f32>();
        // The end goes over into the beginning as any two frames do.
        assert!(change(&frames[59], &frames[0]) < 1.5 * change(&frames[0], &frames[1]));
    }
}
