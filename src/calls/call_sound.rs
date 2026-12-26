//! The microphone and the speakers of a call. The library for calls has its own
//! ways to both, but its speakers crash after some seconds, so it only gets and
//! gives the sound itself.

use crate::{
    calls::call_clean::Cleaner,
    media::record::{Microphone, RATE, endpoint},
};
use anyhow::{Context as _, Result};
use ntgcalls::Frame;
use std::{
    collections::{HashMap, VecDeque},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::{Duration, Instant},
};
use tokio::sync::mpsc::UnboundedSender;
use windows::Win32::{Media::Audio::*, System::Com::CLSCTX_ALL};

/// What the library takes at once: 10 ms, one channel
pub const PIECE: usize = RATE as usize / 100;
/// So much is gathered before playing, to get over uneven arrival
const START: usize = PIECE * 6;
/// More than this is an old conversation, and is thrown away
const MOST: usize = PIECE * 30;
/// So much is given to Windows ahead
const AHEAD: usize = PIECE * 4;

/// The voice of the other person on its way to the speakers
#[derive(Default)]
pub struct Queue {
    samples: VecDeque<i16>,
    flowing: bool,
}

impl Queue {
    pub fn put(&mut self, samples: &[i16]) {
        self.samples.extend(samples);
        if self.samples.len() > MOST {
            let old = self.samples.len() - START;
            self.samples.drain(..old);
        }
    }

    /// Fills the whole piece, with silence where nothing has come.
    pub fn take(&mut self, piece: &mut [i16]) {
        self.flowing |= self.samples.len() >= START;
        for sample in piece {
            *sample = match self.flowing {
                true => self.samples.pop_front().unwrap_or_else(|| {
                    self.flowing = false;
                    0
                }),
                false => 0,
            };
        }
    }
}

/// Everybody who is heard, each with a queue of their own
#[derive(Default)]
struct Voices {
    queues: HashMap<i32, (Queue, Instant)>,
    /// How loud somebody shall be, if not as they are
    volumes: HashMap<i32, f32>,
}

/// Who has said nothing for so long is forgotten.
const GONE: Duration = Duration::from_secs(5);

impl Voices {
    fn put(&mut self, source: i32, samples: &[i16]) {
        let now = Instant::now();
        let (queue, last) =
            self.queues.entry(source).or_insert_with(|| (Queue::default(), now));
        *last = now;
        queue.put(samples);
    }

    /// All voices at once
    fn take(&mut self, piece: &mut [i16]) {
        self.queues.retain(|_, (_, last)| last.elapsed() < GONE);
        let mut sum = vec![0f32; piece.len()];
        for (source, (queue, _)) in &mut self.queues {
            queue.take(piece);
            let volume = self.volumes.get(source).copied().unwrap_or(1.);
            for (sum, sample) in sum.iter_mut().zip(piece.iter()) {
                *sum += *sample as f32 * volume;
            }
        }
        for (sample, sum) in piece.iter_mut().zip(sum) {
            // Too loud together becomes as loud as possible, without wrapping.
            *sample = sum as i16;
        }
    }
}

/// Takes what the library gives: 16-bit samples of one channel for each person.
#[derive(Default)]
pub struct Voice {
    voices: Arc<Mutex<Voices>>,
    pub cleaner: Arc<Cleaner>,
}

impl Voice {
    /// Returns the samples of each person, by the number of their sound.
    pub fn hear(&self, frames: &[Frame]) -> Vec<(i32, Vec<i16>)> {
        let mut voices = self.voices.lock().unwrap_or_else(PoisonError::into_inner);
        let read = |frame: &Frame| {
            let samples: Vec<_> =
                frame.data.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
            // Telegram has these numbers with a sign.
            let source = frame.ssrc as u32 as i32;
            voices.put(source, &samples);
            (source, samples)
        };
        frames.iter().map(read).collect()
    }

    #[cfg(test)]
    pub fn put(&self, source: i32, samples: &[i16]) {
        self.voices.lock().unwrap().put(source, samples);
    }

    pub fn set_volumes(&self, volumes: HashMap<i32, f32>) {
        self.voices.lock().unwrap_or_else(PoisonError::into_inner).volumes = volumes;
    }
}

/// The pitch of a pure tone. Noise gives something else entirely.
pub fn pitch(samples: &[i16]) -> usize {
    let ups = samples.windows(2).filter(|pair| pair[0] < 0 && pair[1] >= 0).count();
    ups * RATE as usize / samples.len().max(1)
}

/// A thread that works with a device until this is dropped.
pub struct Running(Arc<AtomicBool>);

impl Running {
    pub fn new(stop: Arc<AtomicBool>) -> Self {
        Self(stop)
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Tries again after a device was unplugged. `trouble` is told once.
pub fn keep(
    trouble: impl FnOnce() + Send + 'static,
    mut work: impl FnMut(&AtomicBool) -> Result<()> + Send + 'static,
) -> Running {
    let stop = Arc::new(AtomicBool::new(false));
    let running = Running(stop.clone());
    thread::spawn(move || {
        let mut trouble = Some(trouble);
        while !stop.load(Ordering::Relaxed) {
            let started = Instant::now();
            if let Err(error) = work(&stop) {
                eprintln!("call: {error:#}");
                // One that has worked for a while was only unplugged.
                if started.elapsed() < Duration::from_secs(1)
                    && let Some(trouble) = trouble.take()
                {
                    trouble();
                }
                thread::sleep(Duration::from_millis(700));
            }
        }
    });
    running
}

pub fn play(voice: &Voice, chosen: Option<String>, trouble: impl FnOnce() + Send + 'static) -> Running {
    let (voices, cleaner) = (voice.voices.clone(), voice.cleaner.clone());
    keep(trouble, move |stop| play_on(&voices, &cleaner, chosen.clone(), stop))
}

fn play_on(
    voices: &Mutex<Voices>,
    cleaner: &Cleaner,
    chosen: Option<String>,
    stop: &AtomicBool,
) -> Result<()> {
    crate::media::video::start_media_foundation()?;
    let format = crate::media::record::format();
    // SAFETY: COM calls with valid arguments; Windows gives a buffer for as many
    // samples as were asked for, and it is released before the next one.
    unsafe {
        let device = endpoint(eRender, chosen).context("no speakers")?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        client
            .Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                2_000_000, // 200 ms, in units of 100 ns
                0,
                &format,
                None,
            )
            .context("the speakers do not open")?;
        let size = client.GetBufferSize()? as usize;
        let render: IAudioRenderClient = client.GetService()?;
        client.Start()?;
        let work = || -> Result<()> {
            while !stop.load(Ordering::Relaxed) {
                let waiting = client.GetCurrentPadding()? as usize;
                let count = AHEAD.min(size).saturating_sub(waiting);
                if count > 0 {
                    let data = render.GetBuffer(count as u32)?.cast::<i16>();
                    let piece = std::slice::from_raw_parts_mut(data, count);
                    voices.lock().unwrap_or_else(PoisonError::into_inner).take(piece);
                    cleaner.played(piece);
                    render.ReleaseBuffer(count as u32, 0)?;
                }
                thread::sleep(Duration::from_millis(8));
            }
            Ok(())
        };
        let result = work();
        let _ = client.Stop();
        result
    }
}

/// Listens to the microphone and passes on pieces of 10 ms.
pub fn listen(sender: UnboundedSender<Vec<i16>>, trouble: impl FnOnce() + Send + 'static) -> Running {
    keep(trouble, move |stop| {
        let mut rest = Vec::new();
        Microphone::open()?.listen(stop, |samples| {
            rest.extend_from_slice(samples);
            let whole = rest.len() / PIECE * PIECE;
            for piece in rest[..whole].chunks_exact(PIECE) {
                let _ = sender.send(piece.to_vec());
            }
            rest.drain(..whole);
            Ok(())
        })
    })
}

/// Speaks from a WAV file (48 kHz, 16 bits, one channel), for checks.
pub fn read(sender: UnboundedSender<Vec<i16>>, path: String) -> Running {
    keep(|| {}, move |stop| {
        let file = std::fs::read(&path)?;
        let sound = file.get(44..).context("no sound")?;
        let samples: Vec<_> =
            sound.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
        let start = Instant::now();
        for (i, piece) in samples.chunks_exact(PIECE).cycle().enumerate() {
            if stop.load(Ordering::Relaxed) {
                break;
            }
            let _ = sender.send(piece.to_vec());
            let next = Duration::from_millis(10 * (i as u64 + 1));
            thread::sleep(next.saturating_sub(start.elapsed()));
        }
        Ok(())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tone_has_its_pitch() {
        let tone = |i| ((i as f32 * 440. * std::f32::consts::TAU / RATE as f32).sin() * 9000.) as i16;
        let samples: Vec<_> = (0..RATE).map(tone).collect();
        assert!((435..=445).contains(&pitch(&samples)));
    }

    #[test]
    fn uneven_arrival_is_evened_out() {
        let mut queue = Queue::default();
        let mut piece = [7; PIECE];
        queue.put(&[5; PIECE]);
        queue.take(&mut piece);
        // Not enough has been gathered yet.
        assert_eq!(piece, [0; PIECE]);
        queue.put(&[5; START]);
        queue.take(&mut piece);
        assert_eq!(piece, [5; PIECE]);
        // It never lags far behind.
        queue.put(&vec![6; MOST * 3]);
        assert_eq!(queue.samples.len(), START);
        // After a gap it gathers again.
        queue.take(&mut [0; START + 1]);
        queue.put(&[5; PIECE]);
        queue.take(&mut piece);
        assert_eq!(piece, [0; PIECE]);
    }

    #[test]
    fn voices_sound_together() {
        let mut voices = Voices::default();
        let mut piece = [0; PIECE];
        voices.put(-1, &[1000; START]);
        voices.put(2, &[200; START]);
        voices.volumes = HashMap::from([(2, 0.5)]);
        voices.take(&mut piece);
        assert_eq!(piece, [1100; PIECE]);
        // Nobody is heard twice, and too much together does not wrap around.
        voices.queues.clear();
        voices.put(-1, &[30_000; START]);
        voices.put(3, &[30_000; START]);
        voices.take(&mut piece);
        assert_eq!(piece, [i16::MAX; PIECE]);
        voices.volumes = HashMap::from([(-1, 0.), (3, 0.)]);
        voices.take(&mut piece);
        assert_eq!(piece, [0; PIECE]);
    }
}
