//! What flies over a message when a quiz was answered right or a list is done:
//! fireworks_animation.cpp.

use crate::{kit::anim, ui::Rustgram};
use gpui::{Bounds, Canvas, ContentMask, Context, Hsla, Pixels, Window, canvas, prelude::*, rgb};
use std::{f32::consts::TAU, time::Instant};

/// kParticlesCount and kFallCount
const THROWN: usize = 60;
const FALLING: usize = 30;
/// kFireworkWidth and kFireworkHeight: the room in which they fly, whatever
/// the size of the message is
const WIDTH: f32 = 480.;
const HEIGHT: f32 = 320.;
/// PrepareBrushes
const COLORS: [u32; 6] = [0xE8BC2C, 0xD0049E, 0x02CBFE, 0x5723FD, 0xFE8C27, 0x6CB859];

struct Piece {
    at: (f32, f32),
    speed: (f32, f32),
    /// How a strip is turned; the others are round
    turned: Option<f32>,
    color: usize,
    right: bool,
    size: f32,
    /// To which side it sways once it does not fly aside any more
    sways: Option<bool>,
    /// The side to which it will sway first
    first: bool,
}

pub struct Fireworks {
    pieces: Vec<Piece>,
    seed: u32,
    last: Instant,
    /// How many of the thrown ones fall by now
    sinking: usize,
    /// _speedCoef: how heavy those are that fall
    weight: f32,
    rained: bool,
}

impl Fireworks {
    pub fn new() -> Self {
        let seed = std::time::SystemTime::UNIX_EPOCH.elapsed().map_or(1, |time| time.subsec_nanos()) | 1;
        let mut new =
            Self { pieces: Vec::new(), seed, last: Instant::now(), sinking: 0, weight: 1., rained: false };
        (0..THROWN).for_each(|_| new.add(false));
        new
    }

    fn random(&mut self) -> f32 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 17;
        self.seed ^= self.seed << 5;
        self.seed as f32 / u32::MAX as f32
    }

    /// initParticle
    fn add(&mut self, falls: bool) {
        let [color, strip, right, first, size, turn, x, y, dx, dy] = std::array::from_fn(|_| self.random());
        let (strip, right) = (strip < 0.5, right < 0.5);
        let first = first < 0.5;
        let side = if right { 1. } else { -1. };
        let (at, speed) = match falls {
            true => ((5. + x * (WIDTH - 10.), -y * HEIGHT * 1.2), (0., 0.)),
            false => {
                let out = 4. + x * 10.;
                let x = if right { WIDTH + out } else { -out };
                ((x, HEIGHT / 8. + y * HEIGHT / 2.), (-side * (1.2 + dx * 4.), -(4. + dy * 4.)))
            }
        };
        self.pieces.push(Piece {
            at,
            speed,
            turned: strip.then_some(turn * TAU),
            color: (color * COLORS.len() as f32) as usize % COLORS.len(),
            right,
            size: 6. + size * if strip { 6. } else { 3. },
            sways: falls.then_some(first),
            first,
        });
    }

    /// updateParticle for all of them. `steps` is the time in 16 ms.
    fn step(&mut self, steps: f32) {
        for piece in &mut self.pieces {
            piece.at.0 += piece.speed.0 * steps;
            piece.at.1 += piece.speed.1 * steps;
            let (aside, bit) = (&mut piece.speed.0, steps * 0.05);
            match piece.sways {
                Some(right) => {
                    *aside += 0.5 * if right { bit } else { -bit };
                    if aside.abs() >= 0.5 && (*aside > 0.) == right {
                        piece.sways = Some(!right);
                    }
                }
                None => {
                    *aside += if piece.right { bit } else { -bit };
                    if (*aside >= 0.) == piece.right {
                        (*aside, piece.sways) = (0., Some(piece.first));
                    }
                }
            }
            let rose = piece.speed.1 < -0.5;
            piece.speed.1 += steps / 3. * if piece.speed.1 > -0.5 { self.weight } else { 1. };
            self.sinking += usize::from(rose && piece.speed.1 > -0.5);
            piece.turned = piece.turned.map(|turned| turned + (steps * 10.).to_radians());
        }
        self.pieces.retain(|piece| piece.at.1 < HEIGHT);
        if self.sinking >= THROWN / 2 && self.weight > 0.2 {
            if !std::mem::replace(&mut self.rained, true) {
                (0..FALLING).for_each(|_| self.add(true));
            }
            self.weight = (self.weight - steps * 0.15).max(0.2);
        }
    }

    fn paint(&self, area: Bounds<Pixels>, window: &mut Window) {
        let (left, top) = (area.left().as_f32(), area.top().as_f32());
        for piece in &self.pieces {
            let x = left + piece.at.0 * area.size.width.as_f32() / WIDTH;
            let y = top + piece.at.1 * area.size.height.as_f32() / HEIGHT;
            let color = Hsla::from(rgb(COLORS[piece.color]));
            match piece.turned {
                Some(turned) => {
                    let (sin, cos) = turned.sin_cos();
                    anim::paint_line(&[(x, y), (x - cos * piece.size, y - sin * piece.size)], 2., color, window);
                }
                None => {
                    let half = piece.size / 2.;
                    anim::paint_disc((x + half, y + half), half, color, window);
                }
            }
        }
    }
}

impl Rustgram {
    /// The fireworks over the messages of the open chat.
    pub fn fireworks_layer(&self, cx: &mut Context<Self>) -> Canvas<()> {
        let view = cx.weak_entity();
        let paint = move |room: Bounds<Pixels>, _: (), window: &mut Window, cx: &mut gpui::App| {
            let _ = view.update(cx, |this, _| {
                let shown = &this.bar.shown;
                let bodies = shown.bodies.borrow();
                for (id, count) in shown.counts.borrow_mut().iter_mut() {
                    let Some(fireworks) = &mut count.fireworks else { continue };
                    // No more than four frames at once, or a slow one would tear them apart
                    let steps = anim::since(fireworks.last) / 16.;
                    fireworks.last = Instant::now();
                    fireworks.step(steps.min(4.));
                    if let Some(body) = bodies.get(id) {
                        let mask = ContentMask { bounds: body.intersect(&room) };
                        window.with_content_mask(Some(mask), |window| fireworks.paint(*body, window));
                    }
                    if fireworks.pieces.is_empty() {
                        count.fireworks = None;
                    }
                    window.request_animation_frame();
                }
            });
        };
        canvas(|_, _, _| (), paint).absolute().inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pieces_fly_up_then_more_rain_and_all_are_gone() {
        let mut fireworks = Fireworks::new();
        assert_eq!(fireworks.pieces.len(), THROWN);
        fireworks.step(1.);
        assert!(fireworks.pieces.iter().all(|piece| piece.speed.1 < 0.));
        let steps = (0..2000).take_while(|_| {
            fireworks.step(1.);
            !fireworks.pieces.is_empty()
        });
        // Between one second and ten
        assert!((60..625).contains(&steps.count()));
        assert!(fireworks.rained);
    }
}
