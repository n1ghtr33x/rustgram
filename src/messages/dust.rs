//! A deleted message falls to dust: thanos_effect_renderer.cpp and the
//! shaders thanos_init.comp, thanos_update.comp and thanos.vert. Each pixel
//! that the message had on the screen becomes a particle.

use crate::{app::hidden, kit::anim, ui::Rustgram};
use gpui::{Bounds, Canvas, Context, Pixels, RenderImage, Window, canvas, point, prelude::*, px, size};
use image::{Frame, RgbaImage};
use std::{
    collections::{BTreeSet, HashMap, HashSet},
    sync::{Arc, atomic::Ordering},
    time::Instant,
};
use windows::Win32::{
    Foundation::{HWND, RECT},
    Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC,
        DeleteObject, GdiFlush, SelectObject,
    },
    Storage::Xps::{PRINT_WINDOW_FLAGS, PrintWindow},
    UI::WindowsAndMessaging::GetClientRect,
};

/// kMaxPhaseDuration, kPhaseSpeed and kTimeStepMultiplier
const END: f32 = 6.;
const PACE: f32 = 1.65;
/// kMaxParticleCount
const MOST: usize = 120_000;

/// What a message looked like: its pixels as blue, green, red.
struct Look {
    wide: usize,
    high: usize,
    pixels: Vec<[u8; 3]>,
}

struct Particle {
    /// Its first pixel in the picture
    from: (u32, u32),
    offset: (f32, f32),
    speed: (f32, f32),
    life: f32,
}

struct Dust {
    look: Look,
    /// Pixels of the picture that make a side of a particle
    grain: usize,
    /// Where the message was in the window
    at: gpui::Point<Pixels>,
    particles: Vec<Particle>,
    phase: f32,
}

#[derive(Default)]
pub struct Dusts {
    /// The window as Windows knows it, and its pixels to one of the styles
    window: Option<(isize, f32)>,
    /// What may be deleted next, as it looked before a menu or a box lay over it
    taken: HashMap<i64, Look>,
    /// The messages that have left already
    gone: HashSet<i64>,
    flying: Vec<Dust>,
    drawn: Option<(Arc<RenderImage>, Bounds<Pixels>)>,
    last: Option<Instant>,
}

/// AnimationSpeedMultiplier
fn hurry(phase: f32) -> f32 {
    let t = ((phase - 1.) / 2.5).clamp(0., 1.);
    1. + 1.2 * t * t * t * (t * (t * 6. - 15.) + 10.)
}

/// How much is left of the size and of the colour of every particle: one
/// less DisappearProgress.
fn left(phase: f32) -> f32 {
    (1. - ((phase - 0.9) / 5.1).clamp(0., 1.)).powi(3)
}

/// easeInWindow: the left edge begins to fall first.
fn begun(phase: f32, across: f32) -> f32 {
    let fraction = phase.clamp(0., 0.8) / 0.8;
    let from = -0.8 * (1. - fraction) + fraction;
    1. - (across - from).clamp(0., 0.8) / 0.8
}

impl Dust {
    fn new(look: Look, at: gpui::Point<Pixels>) -> Self {
        let grain = (look.wide * look.high).div_ceil(MOST) as f32;
        let grain = grain.sqrt().ceil().max(1.) as usize;
        let mut seed = (look.wide * 31 + look.high) as u32 | 1;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        let places = (0..look.high).step_by(grain).flat_map(|y| (0..look.wide).step_by(grain).map(move |x| (x, y)));
        let particle = |(x, y): (usize, usize)| {
            let (sin, cos) = (random() * std::f32::consts::TAU).sin_cos();
            let speed = (0.1 + random() * 0.1) * 320.;
            let life = 1.5 + random() * 1.5;
            Particle { from: (x as u32, y as u32), offset: (0., 0.), speed: (cos * speed, sin * speed), life }
        };
        let particles = places.map(particle).collect();
        Self { look, grain, at, particles, phase: 0. }
    }

    fn step(&mut self, seconds: f32) {
        let step = seconds * hurry(self.phase) * PACE;
        self.phase += step;
        let wide = self.look.wide as f32;
        for one in &mut self.particles {
            let step = step * begun(self.phase, one.from.0 as f32 / wide);
            one.offset.0 += one.speed.0 * step;
            one.offset.1 += one.speed.1 * step;
            one.speed.1 += 80. * step;
            one.life -= 0.6 * step;
        }
        self.particles.retain(|one| one.life > 0.);
    }

    fn over(&self) -> bool {
        self.phase >= END || self.particles.is_empty()
    }
}

/// Draws all of the dust into one picture that covers no more than it needs.
/// `room` is the chat, in pixels of the screen from the corner of the window.
fn draw(dusts: &[Dust], room: Bounds<i32>, scale: f32) -> Option<(RgbaImage, gpui::Point<i32>)> {
    let place = |dust: &Dust, one: &Particle| {
        let at = |from: u32, offset: f32, start: Pixels| from as i32 + ((offset + start.as_f32()) * scale).round() as i32;
        (at(one.from.0, one.offset.0, dust.at.x), at(one.from.1, one.offset.1, dust.at.y))
    };
    let all = || dusts.iter().flat_map(|dust| dust.particles.iter().map(move |one| (dust, place(dust, one))));
    let (mut low, mut high) = ((i32::MAX, i32::MAX), (i32::MIN, i32::MIN));
    for (dust, (x, y)) in all() {
        let side = dust.grain as i32;
        low = (low.0.min(x), low.1.min(y));
        high = (high.0.max(x + side), high.1.max(y + side));
    }
    let (left_edge, top) = (low.0.max(room.left()), low.1.max(room.top()));
    let (right, bottom) = (high.0.min(room.right()), high.1.min(room.bottom()));
    if left_edge >= right || top >= bottom {
        return None;
    }
    let (wide, tall) = ((right - left_edge) as u32, (bottom - top) as u32);
    let mut picture = RgbaImage::new(wide, tall);
    for dust in dusts {
        let small = left(dust.phase);
        for one in &dust.particles {
            let (x, y) = place(dust, one);
            // A particle gets smaller: below a pixel it is only paler.
            let alpha = ((one.life / 0.6).min(1.) * small.powi(3) * 255.) as u8;
            for (dx, dy) in (0..dust.grain).flat_map(|dy| (0..dust.grain).map(move |dx| (dx, dy))) {
                let (px, py) = (x + dx as i32 - left_edge, y + dy as i32 - top);
                let from = (one.from.0 as usize + dx, one.from.1 as usize + dy);
                if px < 0 || py < 0 || px as u32 >= wide || py as u32 >= tall || from.0 >= dust.look.wide || from.1 >= dust.look.high {
                    continue;
                }
                // ponytail: of two particles on a pixel the denser one is
                // seen; mixing them would not be told from this.
                let pixel = picture.get_pixel_mut(px as u32, py as u32);
                if alpha >= pixel.0[3] {
                    let [b, g, r] = dust.look.pixels[from.1 * dust.look.wide + from.0];
                    pixel.0 = [b, g, r, alpha];
                }
            }
        }
    }
    Some((picture, point(left_edge, top)))
}

/// The pixels of the window as they are on the screen now.
fn window_pixels(handle: isize) -> Option<Look> {
    let hwnd = HWND(handle as *mut _);
    let mut rect = RECT::default();
    // SAFETY: the bitmap has four bytes for each pixel and is read before it
    // is deleted; Windows has finished drawing after `GdiFlush`.
    unsafe {
        GetClientRect(hwnd, &mut rect).ok()?;
        let (wide, high) = (rect.right.max(0) as usize, rect.bottom.max(0) as usize);
        if wide == 0 || high == 0 {
            return None;
        }
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: wide as i32,
            biHeight: -(high as i32),
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let info = BITMAPINFO { bmiHeader: header, ..Default::default() };
        let mut bits = std::ptr::null_mut();
        let bitmap = CreateDIBSection(None, &info, DIB_RGB_COLORS, &mut bits, None, 0).ok()?;
        let dc = CreateCompatibleDC(None);
        let old = SelectObject(dc, bitmap.into());
        // PW_CLIENTONLY and PW_RENDERFULLCONTENT
        let done = PrintWindow(hwnd, dc, PRINT_WINDOW_FLAGS(3)).as_bool();
        let _ = GdiFlush();
        let bytes = std::slice::from_raw_parts(bits.cast::<[u8; 4]>(), wide * high);
        let look = done.then(|| Look { wide, high, pixels: bytes.iter().map(|&[b, g, r, _]| [b, g, r]).collect() });
        SelectObject(dc, old);
        let _ = DeleteObject(bitmap.into());
        let _ = DeleteDC(dc);
        look
    }
}

impl Look {
    fn cut(&self, place: Bounds<i32>) -> Option<Self> {
        let (left, top) = (place.left().max(0) as usize, place.top().max(0) as usize);
        let (right, bottom) = ((place.right().max(0) as usize).min(self.wide), (place.bottom().max(0) as usize).min(self.high));
        if left >= right || top >= bottom {
            return None;
        }
        let rows = (top..bottom).flat_map(|y| self.pixels[y * self.wide + left..y * self.wide + right].iter().copied());
        let pixels: Vec<_> = rows.collect();
        // Windows gives black for what must not be pictured.
        pixels.iter().any(|pixel| *pixel != [0; 3]).then_some(Self { wide: right - left, high: bottom - top, pixels })
    }
}

fn whole(place: Bounds<Pixels>, scale: f32) -> Bounds<i32> {
    let of = |v: Pixels| (v.as_f32() * scale).round() as i32;
    let (from, till) = (place.origin.map(of), place.bottom_right().map(of));
    Bounds::from_corners(from, till)
}

impl Rustgram {
    /// Notes how messages look that may be deleted next, before a menu or a
    /// box comes over them.
    pub fn dust_look(&self, ids: &[i64]) {
        let shown = &self.bar.shown;
        let dusts = &mut *shown.dusts.borrow_mut();
        dusts.taken.clear();
        let Some((window, scale)) = dusts.window.filter(|_| !anim::STILL.load(Ordering::Relaxed)) else { return };
        let (bodies, view) = (shown.bodies.borrow(), self.list.viewport_bounds());
        let places: Vec<_> = ids.iter().filter_map(|id| Some((*id, bodies.get(id)?.intersect(&view)))).collect();
        let places = places.into_iter().filter(|(_, place)| place.size.height > px(0.));
        let places: Vec<_> = places.collect();
        if places.is_empty() {
            return;
        }
        let Some(all) = window_pixels(window) else { return };
        dusts.taken = places.into_iter().filter_map(|(id, place)| Some((id, all.cut(whole(place, scale))?))).collect();
    }

    /// Whether it is known how all of them look.
    pub fn dust_ready(&self, ids: &BTreeSet<i64>) -> bool {
        let dusts = self.bar.shown.dusts.borrow();
        ids.iter().all(|id| dusts.taken.contains_key(id))
    }

    /// Lets the messages that have just gone fall to dust. Returns all that
    /// do: their rows only close.
    pub fn dust_gone(&self, window: &Window) -> HashSet<i64> {
        let dusts = &self.bar.shown.dusts;
        dusts.borrow_mut().window = hidden::handle(window).map(|handle| (handle, window.scale_factor()));
        let new: Vec<i64> = {
            let dusts = dusts.borrow();
            self.leaving.iter().map(|(message, _)| message.id).filter(|id| !dusts.gone.contains(id)).collect()
        };
        if new.is_empty() {
            return dusts.borrow().gone.clone();
        }
        // Somebody else has deleted them: the window still shows them, if nothing lies over it.
        let free = self.menu.is_none() && self.dialog.is_none() && self.viewer.is_none() && self.story.is_none();
        if free && !new.iter().any(|id| dusts.borrow().taken.contains_key(id)) {
            self.dust_look(&new);
        }
        let (bodies, view) = (self.bar.shown.bodies.borrow(), self.list.viewport_bounds());
        let mut dusts = dusts.borrow_mut();
        for id in new {
            let look = dusts.taken.remove(&id);
            if let (Some(look), Some(place)) = (look, bodies.get(&id)) {
                dusts.gone.insert(id);
                let at = place.intersect(&view).origin;
                dusts.flying.push(Dust::new(look, at));
            }
        }
        dusts.gone.clone()
    }

    /// The dust over the messages.
    pub fn dust_layer(&self, cx: &mut Context<Self>) -> Canvas<()> {
        let view = cx.weak_entity();
        let paint = move |room: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut gpui::App| {
            let _ = view.update(cx, |this, _| {
                let dusts = &mut *this.bar.shown.dusts.borrow_mut();
                if let Some((old, _)) = dusts.drawn.take() {
                    let _ = window.drop_image(old);
                }
                if dusts.flying.is_empty() {
                    dusts.last = None;
                    return;
                }
                // No more than kMaxDt at once, or a slow frame would tear it apart
                let seconds = dusts.last.map_or(0., |last| anim::progress(last, 1000).min(0.066));
                dusts.last = Some(Instant::now());
                dusts.flying.iter_mut().for_each(|dust| dust.step(seconds));
                dusts.flying.retain(|dust| !dust.over());
                window.request_animation_frame();
                let scale = window.scale_factor();
                let Some((picture, at)) = draw(&dusts.flying, whole(room, scale), scale) else { return };
                let sides = size(picture.width(), picture.height()).map(|side| px(side as f32 / scale));
                let place = Bounds::new(at.map(|v| px(v as f32 / scale)), sides);
                let image = Arc::new(RenderImage::new(vec![Frame::new(picture)]));
                let _ = window.paint_image(place, place, Default::default(), image.clone(), 0, false);
                dusts.drawn = Some((image, place));
            });
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_message_falls_from_the_left_and_is_gone_in_the_end() {
        let look = Look { wide: 40, high: 10, pixels: vec![[1, 2, 3]; 400] };
        let mut dust = Dust::new(look, point(px(0.), px(0.)));
        assert_eq!((dust.particles.len(), dust.grain), (400, 1));
        dust.step(0.1);
        let moved = |one: &Particle| one.offset.0.hypot(one.offset.1);
        assert!(moved(&dust.particles[0]) > 0. && moved(&dust.particles[39]) == 0.);
        let room = Bounds::new(point(-500, -500), size(1000, 1000));
        assert!(draw(std::slice::from_ref(&dust), room, 1.).is_some());
        let steps = (0..200).take_while(|_| {
            dust.step(0.016);
            !dust.over()
        });
        // A little more than two seconds
        assert!((100..180).contains(&steps.count()));
        assert!(Dust::new(Look { wide: 700, high: 500, pixels: vec![[0; 3]; 350_000] }, point(px(0.), px(0.))).particles.len() <= MOST);
    }
}
