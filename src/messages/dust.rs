//! A deleted message falls to dust: thanos_effect_renderer.cpp and the
//! shaders thanos_init.comp, thanos_update.comp and thanos.vert. Each pixel
//! that the message had on the screen becomes a particle.

use crate::{
    app::hidden,
    kit::{anim, boxes::Dialog, grab},
    kit::theme::c,
    ui::{Rustgram, chosen_bg},
};
use gpui::{Bounds, Canvas, Context, Hsla, Pixels, RenderImage, Rgba, Window, canvas, point, prelude::*, px, size};
use image::{Frame, RgbaImage};
use std::{
    collections::HashMap,
    sync::{Arc, atomic::Ordering},
    time::Instant,
};

/// kMaxPhaseDuration, kPhaseSpeed and kTimeStepMultiplier
const END: f32 = 6.;
const PACE: f32 = 1.65;
/// kMaxParticleCount
const MOST: usize = 120_000;

struct Particle {
    /// Its first pixel in the picture
    from: (u32, u32),
    offset: (f32, f32),
    speed: (f32, f32),
    life: f32,
}

struct Dust {
    /// What the message looked like, in the order of colours that the screen has
    look: RgbaImage,
    /// Pixels of the picture that make a side of a particle
    grain: usize,
    /// Where the message was in the window
    at: gpui::Point<Pixels>,
    particles: Vec<Particle>,
    phase: f32,
}

#[derive(Default)]
pub struct Dusts {
    /// What may be deleted next. It is pictured when the window is drawn the
    /// next time, before a menu or a box lies over it.
    wanted: Vec<i64>,
    taken: HashMap<i64, RgbaImage>,
    /// Since when nothing asks any more whether to delete it
    idle: Option<Instant>,
    /// The messages that have left already, and how long their rows take to close
    gone: HashMap<i64, u64>,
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

/// kBaseDuration, kPerPixelDuration and kMaxDuration of
/// thanos_effect_controller.cpp: how long the rows of messages of this height
/// take to close.
fn closing(height: f32) -> u64 {
    (400. + height * 0.15).clamp(400., 600.) as u64
}

/// easeInWindow: the left edge begins to fall first.
fn begun(phase: f32, across: f32) -> f32 {
    let fraction = phase.clamp(0., 0.8) / 0.8;
    let from = -0.8 * (1. - fraction) + fraction;
    1. - (across - from).clamp(0., 0.8) / 0.8
}

impl Dust {
    fn new(look: RgbaImage, at: gpui::Point<Pixels>) -> Self {
        let (wide, high) = look.dimensions();
        let grain = ((wide * high) as usize).div_ceil(MOST) as f32;
        let grain = grain.sqrt().ceil().max(1.) as usize;
        let mut seed = (wide * 31 + high) | 1;
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 17;
            seed ^= seed << 5;
            seed as f32 / u32::MAX as f32
        };
        let places = (0..high).step_by(grain).flat_map(|y| (0..wide).step_by(grain).map(move |x| (x, y)));
        let particle = |from: (u32, u32)| {
            let (sin, cos) = (random() * std::f32::consts::TAU).sin_cos();
            let speed = (0.1 + random() * 0.1) * 320.;
            let life = 1.5 + random() * 1.5;
            Particle { from, offset: (0., 0.), speed: (cos * speed, sin * speed), life }
        };
        let particles = places.map(particle).collect();
        Self { look, grain, at, particles, phase: 0. }
    }

    fn step(&mut self, seconds: f32) {
        let step = seconds * hurry(self.phase) * PACE;
        self.phase += step;
        let wide = self.look.width() as f32;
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
                if px < 0 || py < 0 || px as u32 >= wide || py as u32 >= tall {
                    continue;
                }
                let from = dust.look.get_pixel_checked(one.from.0 + dx as u32, one.from.1 + dy as u32);
                let Some(&image::Rgba([b, g, r, _])) = from else { continue };
                // ponytail: of two particles on a pixel the denser one is
                // seen; mixing them would not be told from this.
                let pixel = picture.get_pixel_mut(px as u32, py as u32);
                if alpha >= pixel.0[3] {
                    pixel.0 = [b, g, r, alpha];
                }
            }
        }
    }
    Some((picture, point(left_edge, top)))
}

/// Thanos: a chosen message falls as if it was not chosen, but the screen has
/// it with the colours of the selection. `pairs` are the colours of its bubble,
/// chosen and not, and `veil` what lies over a picture; both as the screen has
/// them.
/// ponytail: the letters keep the colour of the selection at their edges.
fn unmarked(look: &mut RgbaImage, pairs: &[([f32; 3], [f32; 3])], veil: Option<([f32; 3], f32)>) {
    for pixel in look.pixels_mut() {
        let [b, g, r, _] = pixel.0.map(f32::from);
        let near = |of: &[f32; 3]| [b, g, r].iter().zip(of).all(|(one, other)| (one - other).abs() < 3.);
        let plain = match (pairs.iter().find(|(chosen, _)| near(chosen)), veil) {
            (Some((_, plain)), _) => *plain,
            (None, Some((over, share))) if share < 1. => {
                std::array::from_fn(|i| ([b, g, r][i] - over[i] * share) / (1. - share))
            }
            _ => continue,
        };
        for (to, from) in pixel.0.iter_mut().zip(plain) {
            *to = from.round().clamp(0., 255.) as u8;
        }
    }
}

impl Rustgram {
    /// Notes what may be deleted next. How it looks is found out when the
    /// window is drawn again: until then it shows no menu and no box over it.
    pub fn dust_look(&self, ids: impl IntoIterator<Item = i64>) {
        let dusts = &mut *self.bar.shown.dusts.borrow_mut();
        let ids: Vec<i64> = ids.into_iter().collect();
        // The menu that has asked to delete them may be on the screen still.
        if !ids.iter().all(|id| dusts.taken.contains_key(id) || dusts.wanted.contains(id)) {
            dusts.taken.clear();
            dusts.wanted = ids;
        }
    }

    /// Pictures messages while the window still shows its last frame. Only
    /// for the time when it is drawn: Windows asks it to draw itself for this,
    /// and GPUI, busy at any other time, would lose what waits for that frame.
    fn dust_take(&self, ids: &[i64], window: &Window) {
        if anim::STILL.load(Ordering::Relaxed) {
            return;
        }
        let shown = &self.bar.shown;
        let (bodies, view) = (shown.bodies.borrow(), self.list.viewport_bounds());
        let places = ids.iter().filter_map(|id| Some((*id, bodies.get(id)?.intersect(&view))));
        let mut places = places.filter(|(_, place)| place.size.height > px(0.)).peekable();
        let Some(all) = places.peek().and_then(|_| grab::grab(hidden::handle(window)?)) else { return };
        let scale = window.scale_factor();
        let screen = |color: Hsla| {
            let color = Rgba::from(color);
            [color.b, color.g, color.r].map(|part| part * 255.)
        };
        let pairs = [("msgInBg", "msgInBgSelected"), ("msgOutBg", "msgOutBgSelected")]
            .map(|(plain, chosen)| (screen(chosen_bg(c(plain), c(chosen))), screen(c(plain))));
        let veil = c("msgSelectOverlay");
        let taken = places.filter_map(|(id, place)| {
            let mut look = grab::cut(&all, grab::whole(place, scale))?;
            if self.chosen.ids.contains(&id) {
                let messages = self.selected.and_then(|chat| self.chat(chat)).map_or(&[][..], |chat| &chat.messages);
                let pictured = messages.iter().any(|message| message.id == id && message.media.is_some());
                unmarked(&mut look, &pairs, pictured.then(|| (screen(veil), veil.a)));
            }
            Some((id, look))
        });
        shown.dusts.borrow_mut().taken = taken.collect();
    }

    /// Another chat or another account comes, or the lock: nothing is left
    /// of how the messages looked.
    pub fn dust_forget(&self, cx: &mut Context<Self>) {
        let dusts = self.bar.shown.dusts.take();
        if let Some((old, _)) = dusts.drawn {
            cx.drop_image(old, None);
        }
    }

    /// How long the row of a message that leaves takes to close.
    pub fn dust_closing(&self, id: i64) -> u64 {
        self.bar.shown.dusts.borrow().gone.get(&id).copied().unwrap_or(anim::USUAL)
    }

    /// Lets the messages that have just gone fall to dust. Returns all that
    /// do: their rows only close, in the time that is told with them. The
    /// window is being drawn.
    pub fn dust_gone(&self, window: &mut Window) -> HashMap<i64, u64> {
        let dusts = &self.bar.shown.dusts;
        let wanted = std::mem::take(&mut dusts.borrow_mut().wanted);
        self.dust_take(&wanted, window);
        // Those whose rows have closed
        dusts.borrow_mut().gone.retain(|id, _| self.leaving.iter().any(|(message, _)| message.id == *id));
        let new: Vec<i64> = {
            let dusts = dusts.borrow();
            self.leaving.iter().map(|(message, _)| message.id).filter(|id| !dusts.gone.contains_key(id)).collect()
        };
        let asks = self.menu.is_some() || matches!(self.dialog, Some(Dialog::Delete { .. }));
        if new.is_empty() {
            let dusts = &mut *dusts.borrow_mut();
            if asks || dusts.taken.is_empty() {
                dusts.idle = None;
            } else if dusts.idle.get_or_insert_with(Instant::now).elapsed() > anim::span(anim::BOX_DURATION) {
                // The box has faded away, so the window shows them again.
                dusts.taken.clear();
            } else {
                window.request_animation_frame();
            }
            return dusts.gone.clone();
        }
        // Somebody else has deleted them: the window still shows them, if nothing lies over it.
        let free = !asks && self.dialog.is_none() && !self.viewer_covers() && self.story.is_none();
        if free && !new.iter().any(|id| dusts.borrow().taken.contains_key(id)) {
            self.dust_take(&new, window);
        }
        let (bodies, view) = (self.bar.shown.bodies.borrow(), self.list.viewport_bounds());
        let mut dusts = dusts.borrow_mut();
        let height = new.iter().filter_map(|id| Some(bodies.get(id)?.size.height.as_f32())).sum();
        for id in new {
            let look = dusts.taken.remove(&id);
            if let (Some(look), Some(place)) = (look, bodies.get(&id)) {
                dusts.gone.insert(id, closing(height));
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
                let Some((picture, at)) = draw(&dusts.flying, grab::whole(room, scale), scale) else { return };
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
    fn a_chosen_message_falls_without_the_selection() {
        let (chosen, plain) = ([200., 150., 100.], [255., 255., 255.]);
        let mut look = RgbaImage::from_pixel(2, 1, image::Rgba([200, 151, 100, 255]));
        look.put_pixel(1, 0, image::Rgba([10, 20, 30, 255]));
        unmarked(&mut look, &[(chosen, plain)], None);
        assert_eq!((look.get_pixel(0, 0).0, look.get_pixel(1, 0).0), ([255; 4], [10, 20, 30, 255]));
        // 40 under a half of 200 is 120.
        let mut look = RgbaImage::from_pixel(1, 1, image::Rgba([120, 120, 120, 255]));
        unmarked(&mut look, &[], Some(([200.; 3], 0.5)));
        assert_eq!(look.get_pixel(0, 0).0, [40, 40, 40, 255]);
    }

    #[test]
    fn a_message_falls_from_the_left_and_is_gone_in_the_end() {
        let look = RgbaImage::from_pixel(40, 10, image::Rgba([1, 2, 3, 255]));
        // Of a message at the edge only what is in the window is taken.
        let part = grab::cut(&look, Bounds::new(point(30, -5), size(20, 10))).unwrap();
        assert_eq!(part.dimensions(), (10, 5));
        assert!(grab::cut(&RgbaImage::new(40, 10), Bounds::new(point(0, 0), size(9, 9))).is_none());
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
        assert!(Dust::new(RgbaImage::new(700, 500), point(px(0.), px(0.))).particles.len() <= MOST);
        assert_eq!([0., 400., 5000.].map(closing), [400, 460, 600]);
    }
}
