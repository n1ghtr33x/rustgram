//! Takes the others and the noise of the room out of what the microphone hears.

use crate::{calls::call_sound::PIECE, media::record::RATE};
use serde_json::Value;
use sonora::{
    AudioProcessing, Config, StreamConfig,
    config::{EchoCanceller, HighPassFilter, NoiseSuppression},
};
use std::sync::{Mutex, PoisonError};

#[derive(Default)]
struct State {
    /// Whether echo and noise are taken out
    wanted: (bool, bool),
    work: Option<AudioProcessing>,
    /// What was played and does not fill a piece yet
    played: Vec<i16>,
}

#[derive(Default)]
pub struct Cleaner(Mutex<State>);

impl Cleaner {
    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads `{"echo": true, "noise": true}`. Without it nothing changes.
    pub fn choose(&self, value: &Value) {
        if let (Some(echo), Some(noise)) = (value["echo"].as_bool(), value["noise"].as_bool()) {
            self.set(echo, noise);
        }
    }

    fn set(&self, echo: bool, noise: bool) {
        let mut state = self.state();
        if state.wanted == (echo, noise) {
            return;
        }
        state.wanted = (echo, noise);
        state.played.clear();
        state.work = (echo || noise).then(|| {
            let config = Config {
                echo_canceller: echo.then(EchoCanceller::default),
                noise_suppression: noise.then(NoiseSuppression::default),
                high_pass_filter: Some(HighPassFilter::default()),
                ..Config::default()
            };
            let stream = StreamConfig::new(RATE, 1);
            AudioProcessing::builder()
                .config(config)
                .capture_config(stream)
                .render_config(stream)
                .build()
        });
    }

    /// Has to know everything that goes to the speakers.
    pub fn played(&self, samples: &[i16]) {
        let mut state = self.state();
        let State { wanted: (true, _), work: Some(work), played } = &mut *state else { return };
        played.extend_from_slice(samples);
        let whole = played.len() / PIECE * PIECE;
        let mut unused = [0; PIECE];
        for piece in played[..whole].chunks_exact(PIECE) {
            let _ = work.process_render_i16(piece, &mut unused);
        }
        played.drain(..whole);
    }

    /// Cleans a piece from the microphone.
    pub fn clean(&self, piece: &mut Vec<i16>) {
        let mut state = self.state();
        let Some(work) = &mut state.work else { return };
        let mut cleaned = vec![0; piece.len()];
        if work.process_capture_i16(piece, &mut cleaned).is_ok() {
            *piece = cleaned;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    /// What the microphone hears of the speakers in a room: late, softer, and
    /// with some reflections
    fn echo(far: &[i16]) -> Vec<f32> {
        let paths = [(4000, 0.35), (4310, 0.18), (5200, -0.1), (7100, 0.06)];
        let heard = |i: usize| {
            paths.iter().map(|(late, part)| if i >= *late { far[i - late] as f32 * part } else { 0. }).sum()
        };
        (0..far.len()).map(heard).collect()
    }

    fn level(samples: &[i16]) -> f32 {
        let sum: f32 = samples.iter().map(|s| *s as f32 * *s as f32).sum();
        10. * (sum / samples.len().max(1) as f32 + 1e-3).log10()
    }

    /// The part of the loud moments that became much softer
    fn lost(before: &[i16], after: &[i16]) -> f32 {
        let levels = |sound: &[i16]| sound.chunks_exact(PIECE * 4).map(level).collect::<Vec<_>>();
        let (before, after) = (levels(before), levels(after));
        let top = before.iter().copied().fold(0., f32::max);
        let loud: Vec<_> = before.iter().zip(&after).filter(|(b, _)| **b > top - 20.).collect();
        loud.iter().filter(|(b, a)| *b - *a > 12.).count() as f32 / loud.len().max(1) as f32
    }

    /// Something like words: a buzzing voice with its own rhythm
    fn talk(pitch: f32, pace: f32, seconds: usize) -> Vec<i16> {
        let rate = RATE as f32;
        let sample = |i: usize| {
            let t = i as f32 / rate;
            let turn = std::f32::consts::TAU * t;
            let word = (turn * pace).sin().max(0.) * (0.6 + 0.4 * (turn * pace * 0.37).sin());
            let wave: f32 = (1..24)
                .map(|n| {
                    let n = n as f32;
                    let bend = 1. + 0.03 * (turn * 0.7).sin();
                    (turn * pitch * n + 9. * bend * n + n * n).sin() / n.sqrt()
                        * (1. + (turn * (0.9 + n * 0.21)).sin())
                })
                .sum();
            (wave * word * 1500.).clamp(-30_000., 30_000.) as i16
        };
        (0..RATE as usize * seconds).map(sample).collect()
    }

    fn run(cleaner: &Cleaner, far: &[i16], microphone: &[i16]) -> Vec<i16> {
        let mut out = Vec::new();
        for (far, heard) in far.chunks_exact(PIECE).zip(microphone.chunks_exact(PIECE)) {
            // Windows takes uneven parts.
            cleaner.played(&far[..100]);
            cleaner.played(&far[100..]);
            let mut piece = heard.to_vec();
            cleaner.clean(&mut piece);
            out.extend(piece);
        }
        out
    }

    fn check(far: &[i16], near: &[i16], name: &str) {
        let echo = echo(far);
        let cleaner = Cleaner::default();
        cleaner.set(true, true);
        let alone: Vec<i16> = echo.iter().map(|s| *s as i16).collect();
        // At first only the other one speaks, then both do.
        let half = alone.len() / 2;
        let both: Vec<i16> = echo
            .iter()
            .enumerate()
            .map(|(i, s)| (s + if i < half { 0. } else { near[i] as f32 }) as i16)
            .collect();
        let began = Instant::now();
        let out = run(&cleaner, far, &both);
        let cost = began.elapsed().as_secs_f32() / (both.len() as f32 / RATE as f32);
        let late = half / 2..half;
        let less = level(&alone[late.clone()]) - level(&out[late]);
        let kept = level(&out[half..]) - level(&near[half..out.len()]);
        println!("{name}: echo {less:.1} dB less, the own voice changed by {kept:.1} dB, {:.1}% of a core", cost * 100.);
        assert!(less > 20., "{less}");
        assert!(kept.abs() < 6., "{kept}");
        // When both speak, some of the own voice goes with the echo. That is why
        // this is only for loudspeakers.
        let gone = lost(&near[half..], &out[half..]);
        println!("{name}: {:.0}% of the own words much softer", gone * 100.);
        assert!(gone < 0.5, "{gone}");
        // Without an echo to remove, the voice stays whole.
        cleaner.set(false, true);
        let out = run(&cleaner, far, near);
        let gone = lost(near, &out);
        println!("{name}: {:.0}% with noise only", gone * 100.);
        assert!(gone < 0.05, "{gone}");
    }

    #[test]
    fn echo_goes_and_the_voice_stays() {
        check(&talk(140., 1.7, 12), &talk(215., 1.1, 12), "made up");
    }

    #[test]
    fn noise_goes() {
        let cleaner = Cleaner::default();
        cleaner.set(false, true);
        let mut seed = 1u32;
        let noise: Vec<i16> = (0..RATE as usize * 6)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                ((seed >> 16) as i16) / 40
            })
            .collect();
        let out = run(&cleaner, &vec![0; noise.len()], &noise);
        let end = noise.len() - RATE as usize..noise.len();
        let less = level(&noise[end.clone()]) - level(&out[end]);
        assert!(less > 8., "{less}");
    }

    #[test]
    fn nothing_changes_when_it_is_off() {
        let cleaner = Cleaner::default();
        let sound = talk(140., 1.7, 1);
        assert_eq!(run(&cleaner, &sound, &sound), sound);
        cleaner.choose(&serde_json::json!({ "echo": true, "noise": false }));
        assert!(cleaner.state().work.is_some());
        cleaner.choose(&Value::Null);
        assert!(cleaner.state().work.is_some());
        cleaner.choose(&serde_json::json!({ "echo": false, "noise": false }));
        assert_eq!(run(&cleaner, &sound, &sound), sound);
    }

    /// `RUSTGRAM_VOICES` is a folder with `far.wav` and `near.wav` (48 kHz, 16 bits,
    /// one channel).
    #[test]
    #[ignore = "needs recordings"]
    fn real_words_survive() {
        let dir = std::path::PathBuf::from(std::env::var_os("RUSTGRAM_VOICES").unwrap());
        let read = |name: &str| -> Vec<i16> {
            let file = std::fs::read(dir.join(name)).unwrap();
            file[44..].chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect()
        };
        let (far, near) = (read("far.wav"), read("near.wav"));
        let count = far.len().min(near.len());
        check(&far[..count], &near[..count], "words");
    }
}
