//! Writes a part of a film anew before it is sent: shorter, smaller, without
//! its sound or as a GIF. media_video_encode.cpp of Telegram Desktop, with
//! Media Foundation in place of FFmpeg.

use super::{record::FilmWriter, video};
use anyhow::{Result, bail, ensure};
use image::{RgbImage, imageops};
use std::{
    path::Path,
    sync::atomic::{AtomicBool, AtomicU32, Ordering},
    time::Duration,
};

/// kLevels: the shorter sides that a film may be made smaller to
const LEVELS: [u32; 4] = [360, 480, 720, 1080];
/// The most that H.264 of Windows takes
const LONGEST_SIDE: f32 = 4096.;
/// The sound that FilmWriter writes, in bits a second
const SOUND: f64 = 96_000.;

/// What is done to a film: VideoModifications
#[derive(Clone, Copy, PartialEq, Debug, Default)]
pub struct Cut {
    /// In seconds. A `till` of zero is the end.
    pub from: f64,
    pub till: f64,
    /// The shorter side, or zero for the size that it has
    pub quality: u32,
    /// With silence in place of its sound
    pub mute: bool,
    /// Without any sound: Telegram takes that for a GIF.
    pub gif: bool,
}

impl Cut {
    /// Where the part of a film of this length begins and ends
    pub fn part(&self, length: f64) -> (f64, f64) {
        let till = if self.till > 0. { self.till.min(length) } else { length };
        (self.from.clamp(0., till), till)
    }

    /// DownscaledSize: the sides are even, as H.264 wants them.
    pub fn size(&self, (w, h): (u32, u32)) -> (u32, u32) {
        let (w, h) = (w.max(2) as f32, h.max(2) as f32);
        let level = if self.quality > 0 { self.quality as f32 / w.min(h) } else { 1. };
        let scale = level.min(1.).min(LONGEST_SIDE / w.max(h));
        let even = |side: f32| ((side * scale / 2.).round() as u32 * 2).max(2);
        (even(w), even(h))
    }

    /// How many bytes come out of it: EstimateTranscodedSize
    pub fn estimate(&self, size: (u32, u32), length: f64, bytes: i64) -> i64 {
        if *self == Self::default() {
            return bytes;
        }
        let (from, till) = self.part(length);
        let sound = if self.gif { 0. } else { SOUND };
        ((bitrate(self.size(size), length, bytes) as f64 + sound) * (till - from) / 8.) as i64
    }
}

/// VideoQualityLevels: those that are smaller than the film, and it itself
pub fn levels((w, h): (u32, u32)) -> Vec<u32> {
    LEVELS.into_iter().filter(|level| *level < w.min(h)).chain([0]).collect()
}

/// TargetBitrate, but no more than the film itself has
fn bitrate((w, h): (u32, u32), length: f64, bytes: i64) -> u32 {
    let wanted = (w as f64 * h as f64 * 30. * 0.07).clamp(600_000., 6_800_000.);
    let own = if length > 0. { bytes as f64 * 8. / length } else { wanted };
    wanted.min(own.max(100_000.)) as u32
}

/// Writes the film `from` to a new file. `done` tells how far it is, up to a
/// thousand, and `stop` ends it with an error.
pub fn recode(from: &Path, to: &Path, cut: Cut, done: &AtomicU32, stop: &AtomicBool) -> Result<()> {
    let mut film = video::Film::open(from)?;
    let length = film.length.as_secs_f64();
    let (begin, end) = cut.part(length);
    let seconds = end - begin;
    ensure!(seconds > 0., "nothing is left of the film");
    let size = cut.size(film.size());
    let begin = Duration::from_secs_f64(begin);
    film.seek(begin)?;
    // Many films have no sound.
    let mut sound = (!cut.mute && !cut.gif).then(|| video::Sound::open(from, begin).ok()).flatten();
    let rate = bitrate(size, length, std::fs::metadata(from)?.len() as i64);
    let mut writer = FilmWriter::make(to, size, rate, false, !cut.gif)?;
    let (step, whole) = (Duration::from_micros(1_000_000 / 30), Duration::from_secs_f64(seconds));
    let (mut next, mut any) = (Duration::ZERO, false);
    while let Some((at, picture)) = film.next_frame()? {
        if stop.load(Ordering::Relaxed) {
            bail!("it was stopped");
        }
        // Half a picture early is still the picture of the beginning.
        let Some(at) = (at + step / 2).checked_sub(begin) else { continue };
        let at = if any { at.saturating_sub(step / 2) } else { Duration::ZERO };
        if at.as_secs_f64() >= seconds {
            break;
        }
        // At most 30 pictures a second
        if any && at + step / 2 < next {
            continue;
        }
        writer.picture(&fitted(picture, size), at)?;
        (next, any) = (at + step, true);
        listen(&mut writer, &mut sound, at, whole)?;
        done.store((at.as_secs_f64() / seconds * 1000.) as u32, Ordering::Relaxed);
    }
    ensure!(any, "the film has no pictures");
    listen(&mut writer, &mut sound, whole, whole)?;
    writer.finish_whole()?;
    video::index_first(to)
}

/// Writes the sound up to a moment, and nothing of it past the end. Where there
/// is none it writes silence: Windows holds the pictures back until the sound
/// has come as far.
fn listen(writer: &mut FilmWriter, sound: &mut Option<video::Sound>, until: Duration, end: Duration) -> Result<()> {
    let left = |writer: &FilmWriter, to: Duration| {
        (to.saturating_sub(writer.heard()).as_secs_f64() * FilmWriter::RATE as f64).ceil() as usize
    };
    while writer.heard() < until {
        let next = match sound {
            Some(sound) => sound.next()?,
            None => None,
        };
        let mut part = next.unwrap_or_else(|| {
            *sound = None;
            vec![0; left(writer, until)]
        });
        part.truncate(left(writer, end));
        writer.sound(&part)?;
    }
    Ok(())
}

fn fitted(picture: RgbImage, (w, h): (u32, u32)) -> RgbImage {
    match picture.dimensions() {
        size if size == (w, h) => picture,
        // An odd side loses its last line.
        (wide, high) if wide.abs_diff(w) < 2 && high.abs_diff(h) < 2 && wide >= w && high >= h => {
            imageops::crop_imm(&picture, 0, 0, w, h).to_image()
        }
        _ => imageops::thumbnail(&picture, w, h),
    }
}

/// Pictures from all over a film, for the strip under it.
// ponytail: each is the nearest one that stands on its own; films with few of
// those show some of them twice.
pub fn strip(path: &Path, count: u32, height: u32) -> Result<Vec<RgbImage>> {
    let mut film = video::Film::open(path)?;
    let (w, h) = film.size();
    let mut pictures = Vec::new();
    for number in 0..count {
        film.seek(film.length.mul_f64((number as f64 + 0.5) / count as f64))?;
        let Some((_, picture)) = film.next_frame()? else { break };
        pictures.push(imageops::thumbnail(&picture, (w * height / h.max(1)).max(1), height));
    }
    Ok(pictures)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_qualities_follow_the_film() {
        assert_eq!(levels((1920, 1080)), [360, 480, 720, 0]);
        assert_eq!(levels((320, 240)), [0]);
        let cut = Cut { quality: 360, ..Cut::default() };
        assert_eq!(cut.size((1920, 1080)), (640, 360));
        // Never larger than it was, and never odd
        assert_eq!((cut.size((321, 241)), cut.size((607, 1080))), ((322, 242), (360, 640)));
        assert_eq!(Cut::default().size((8192, 4320)), (4096, 2160));
        assert_eq!(Cut::default().estimate((1920, 1080), 10., 5_000_000), 5_000_000);
        let half = Cut { from: 5., ..cut }.estimate((1920, 1080), 10., 5_000_000);
        assert!(half < cut.estimate((1920, 1080), 10., 5_000_000) && half > 0);
        assert_eq!(Cut { from: 2., till: 30., ..cut }.part(10.), (2., 10.));
    }

    #[test]
    fn a_part_of_a_film_is_written() {
        let dir = std::env::temp_dir().join(format!("rustgram-recode-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (film, made) = (dir.join("film.mp4"), dir.join("made.mp4"));
        // A second of red, one of green and one of blue
        let color = |n: u32, _, _| [[255, 0, 0], [0, 255, 0], [0, 0, 255]][(n / 10) as usize];
        video::write_film(&film, 640, 480, 3, color);
        let (done, stop) = (AtomicU32::new(0), AtomicBool::new(false));
        let cut = Cut { from: 1., till: 2., quality: 360, ..Cut::default() };
        recode(&film, &made, cut, &done, &stop).unwrap();
        let info = video::probe(&made).unwrap();
        assert_eq!((info.width, info.height, info.seconds), (480, 360, 1));
        let [r, g, b] = info.first_frame.unwrap().get_pixel(200, 200).0;
        assert!(g > 200 && r < 60 && b < 60, "{r} {g} {b}");
        // Silence takes the place of the sound that there is not, but a GIF has none.
        assert!(video::sound(&made, Duration::from_secs(9)).unwrap().iter().all(|v| v.abs() < 50));
        recode(&film, &made, Cut { gif: true, ..cut }, &done, &stop).unwrap();
        assert!(video::sound(&made, Duration::from_secs(9)).is_err());
        assert!(done.load(Ordering::Relaxed) > 800);
        assert_eq!(strip(&film, 6, 54).unwrap().len(), 6);
        stop.store(true, Ordering::Relaxed);
        assert!(recode(&film, &made, cut, &done, &stop).is_err());
        std::fs::remove_dir_all(dir).unwrap();
    }
}
