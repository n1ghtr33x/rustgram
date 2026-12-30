//! Moving pictures without sound: TGS stickers (gzipped Lottie), WEBM stickers
//! (VP9 with transparency), and the MP4 films of GIFs and round messages.
//!
//! Only what is on the screen are decoded, a frame at a time and off the main
//! thread, so memory does not grow with the length of the animation.

use crate::{
    media::{power, video::Film},
    stickers::options::options,
};
use anyhow::{Context as _, Result, bail, ensure};
use gpui::RenderImage;
use image::{DynamicImage, Frame, RgbaImage, imageops};
use rusty_vp9::{BitReader, DecodedFrame, Vp9Decoder, parse_uncompressed_header};
use std::{
    cell::RefCell,
    collections::HashMap,
    fs::File,
    io::Read,
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    ptr::NonNull,
    rc::Rc,
    sync::{Arc, LazyLock},
    time::{Duration, Instant},
};

/// Time between the frames of films, and how soon what has come into sight
/// is noticed
const STEP: Duration = Duration::from_millis(33);
/// The least time between frames; stickers have 30 or 60 of them per second.
const FAST: Duration = Duration::from_nanos(1_000_000_000 / 60);
/// A sticker that has not been drawn for this long is off the screen.
const HIDDEN: Duration = Duration::from_millis(500);
/// And after this long its decoder is thrown away.
const FORGOTTEN: Duration = Duration::from_secs(5);

/// Limits for files from strangers; Telegram's own are 64 KB and 256 KB.
const MAX_FILE: u64 = 4 << 20;
const MAX_JSON: u64 = 8 << 20;
const MAX_SIDE: u32 = 1024;

#[repr(C)]
struct Lottie {
    _private: [u8; 0],
}

unsafe extern "C" {
    fn rustgram_lottie_open(
        json: *const u8,
        length: usize,
        frames: *mut usize,
        rate: *mut f64,
    ) -> *mut Lottie;
    fn rustgram_lottie_draw(
        animation: *mut Lottie,
        frame: usize,
        pixels: *mut u32,
        width: usize,
        height: usize,
    ) -> bool;
    fn rustgram_lottie_close(animation: *mut Lottie);
}

struct Tgs {
    animation: NonNull<Lottie>,
    frames: usize,
    rate: f64,
    last: Option<usize>,
}

// SAFETY: an animation is not tied to a thread, and `Tgs` is its only owner.
unsafe impl Send for Tgs {}

impl Drop for Tgs {
    fn drop(&mut self) {
        // SAFETY: the pointer came from `rustgram_lottie_open` and is closed once.
        unsafe { rustgram_lottie_close(self.animation.as_ptr()) }
    }
}

impl Tgs {
    fn open(packed: &[u8]) -> Result<Self> {
        let mut json = Vec::new();
        flate2::read::GzDecoder::new(packed).take(MAX_JSON + 1).read_to_end(&mut json)?;
        ensure!(json.len() as u64 <= MAX_JSON, "the animation is too large");
        let (mut frames, mut rate) = (0, 0.);
        // SAFETY: the pointers are valid for the call, which copies the text.
        let animation =
            unsafe { rustgram_lottie_open(json.as_ptr(), json.len(), &mut frames, &mut rate) };
        let animation = NonNull::new(animation).context("not a Lottie animation")?;
        let tgs = Self { animation, frames, rate, last: None };
        ensure!(tgs.frames > 0 && tgs.rate.is_finite() && tgs.rate > 0., "an empty animation");
        Ok(tgs)
    }

    fn frame(&mut self, at: Duration, (w, h): (u32, u32)) -> Result<Option<RgbaImage>> {
        let number = (at.as_secs_f64() * self.rate) as usize % self.frames;
        if self.last == Some(number) {
            return Ok(None);
        }
        let mut pixels = vec![0u32; w as usize * h as usize];
        // SAFETY: the buffer holds exactly w * h pixels.
        let drawn = unsafe {
            rustgram_lottie_draw(
                self.animation.as_ptr(),
                number,
                pixels.as_mut_ptr(),
                w as usize,
                h as usize,
            )
        };
        ensure!(drawn, "the frame cannot be drawn");
        self.last = Some(number);
        // Premultiplied 0xAARRGGBB
        let bytes = pixels.iter().flat_map(|p| {
            let [b, g, r, a] = p.to_le_bytes();
            [r, g, b, a]
        });
        Ok(RgbaImage::from_raw(w, h, bytes.collect()))
    }
}

/// One coded picture of a WEBM file and its separately coded transparency.
struct Packet {
    ms: u64,
    picture: Vec<u8>,
    alpha: Option<Vec<u8>>,
}

/// Reads an EBML number of variable length, keeping the length mark for ids.
fn vint(data: &[u8], at: &mut usize, keep_mark: bool) -> Option<u64> {
    let first = *data.get(*at)?;
    let length = first.leading_zeros() as usize + 1;
    if length > 8 {
        return None;
    }
    let bytes = data.get(*at..*at + length)?;
    *at += length;
    let value = bytes.iter().fold(0, |value, byte| value << 8 | *byte as u64);
    let bits = 7 * length as u32;
    Some(if keep_mark { value } else { value & ((1 << bits) - 1) })
}

/// Takes the coded pictures out of a WEBM file. Containers are simply entered,
/// which also covers those of unknown length.
fn packets(data: &[u8]) -> Result<Vec<Packet>> {
    let number = |body: &[u8]| body.iter().take(8).fold(0, |n, byte| n << 8 | *byte as u64);
    let (mut at, mut cluster, mut scale) = (0, 0u64, 1_000_000u64);
    let mut track = None;
    let mut packets: Vec<Packet> = Vec::new();
    // The first elements, to tell what a broken file is like
    let mut parts = Vec::new();
    // Whether the block just read is ours, so that its transparency is too.
    let mut ours = false;
    while at < data.len() {
        let Some(id) = vint(data, &mut at, true) else { break };
        let Some(size) = vint(data, &mut at, false) else { break };
        if parts.len() < 24 {
            parts.push(id);
        }
        // Segment, Info, Tracks, TrackEntry, Cluster, BlockGroup, BlockAdditions, BlockMore
        if matches!(
            id,
            0x18538067 | 0x1549A966 | 0x1654AE6B | 0xAE | 0x1F43B675 | 0xA0 | 0x75A1 | 0xA6
        ) {
            continue;
        }
        let Some(body) =
            usize::try_from(size).ok().and_then(|size| data.get(at..at.checked_add(size)?))
        else {
            // A file cut short still shows what it has.
            break;
        };
        at += body.len();
        match id {
            0x2AD7B1 => scale = number(body).max(1), // TimestampScale
            0x86 => ensure!(body.starts_with(b"V_VP9"), "not VP9"), // CodecID
            0xE7 => cluster = number(body),          // Timestamp
            // SimpleBlock, Block
            0xA3 | 0xA1 => {
                let mut start = 0;
                let Some(from) = vint(body, &mut start, false) else { continue };
                let Some(&[high, low, _flags]) = body.get(start..start + 3) else { continue };
                ours = *track.get_or_insert(from) == from;
                if ours {
                    let shift = i16::from_be_bytes([high, low]) as i64;
                    let time = cluster.saturating_add_signed(shift);
                    packets.push(Packet {
                        ms: time.saturating_mul(scale) / 1_000_000,
                        picture: body[start + 3..].to_vec(),
                        alpha: None,
                    });
                }
            }
            // BlockAdditional
            0xA5 if ours => {
                if let Some(packet) = packets.last_mut() {
                    packet.alpha = Some(body.to_vec());
                }
            }
            _ => {}
        }
    }
    ensure!(
        !packets.is_empty(),
        "no pictures inside: {} bytes, read up to {at}, {}",
        data.len(),
        parts.iter().map(|id| format!("{id:X}")).collect::<Vec<_>>().join(" ")
    );
    Ok(packets)
}

/// The coded frames of a packet, which may be a "superframe" with an index at its end.
fn coded_frames(data: &[u8]) -> Vec<&[u8]> {
    let Some(&mark) = data.last().filter(|mark| **mark & 0xE0 == 0xC0) else { return vec![data] };
    let (count, width) = ((mark & 7) as usize + 1, (mark >> 3 & 3) as usize + 1);
    let Some(index) = data.len().checked_sub(2 + count * width).filter(|i| data[*i] == mark) else {
        return vec![data];
    };
    let mut at = 0;
    let sizes = data[index + 1..data.len() - 1].chunks(width);
    sizes
        .map_while(|size| {
            let size = size.iter().rev().fold(0, |n, byte| n << 8 | *byte as usize);
            let frame = data[..index].get(at..at + size)?;
            at += size;
            Some(frame)
        })
        .collect()
}

/// Decodes one packet after checking that it does not ask for a huge picture.
fn decode(decoder: &mut Vp9Decoder, data: &[u8]) -> Result<Option<DecodedFrame>> {
    for frame in coded_frames(data) {
        if let Ok(header) = parse_uncompressed_header(&mut BitReader::new(frame), &[(0, 0); 8]) {
            ensure!(
                header.width <= MAX_SIDE && header.height <= MAX_SIDE,
                "the picture is too large"
            );
        }
    }
    decoder.push(data, None).map_err(|error| anyhow::anyhow!("{error:?}"))?;
    let mut last = None;
    loop {
        match decoder.next_frame() {
            Ok(frame) => last = Some(frame),
            Err(rusty_vp9::Error::Again) => return Ok(last),
            Err(error) => bail!("{error:?}"),
        }
    }
}

struct Webm {
    packets: Vec<Packet>,
    length: u64,
    next: usize,
    picture: Vp9Decoder,
    alpha: Vp9Decoder,
}

impl Webm {
    fn open(data: &[u8]) -> Result<Self> {
        let packets = packets(data)?;
        let last = packets.last().map_or(0, |packet| packet.ms);
        // The last picture stays for as long as the others do.
        let gap = last.checked_div(packets.len() as u64 - 1).unwrap_or(0).max(1);
        Ok(Self {
            packets,
            length: last + gap,
            next: 0,
            picture: Vp9Decoder::new(),
            alpha: Vp9Decoder::new(),
        })
    }

    fn frame(&mut self, at: Duration, size: (u32, u32)) -> Result<Option<RgbaImage>> {
        let now = at.as_millis() as u64 % self.length;
        let target = self.packets.iter().rposition(|packet| packet.ms <= now).unwrap_or(0);
        if target + 1 < self.next {
            // Around again
            self.next = 0;
            self.picture = Vp9Decoder::new();
            self.alpha = Vp9Decoder::new();
        }
        let mut shown = None;
        // Every picture depends on the previous ones, so none can be skipped, but
        // after a pause catch up in several steps.
        let end = (target + 1).min(self.next + 15);
        while self.next < end {
            let packet = &self.packets[self.next];
            self.next += 1;
            let picture = decode(&mut self.picture, &packet.picture)?;
            let alpha = match &packet.alpha {
                Some(alpha) => decode(&mut self.alpha, alpha)?,
                None => None,
            };
            if let Some(picture) = picture {
                shown = Some((picture, alpha));
            }
        }
        let Some((picture, alpha)) = shown else { return Ok(None) };
        let full = premultiplied(&picture, alpha.as_ref())?;
        let (w, h) = size;
        // The graphics card enlarges well, but shrinks badly.
        Ok(Some(if full.width() > w && full.height() > h {
            imageops::thumbnail(&full, w, h)
        } else {
            full
        }))
    }
}

/// Converts a picture in BT.601 video colours.
fn premultiplied(picture: &DecodedFrame, alpha: Option<&DecodedFrame>) -> Result<RgbaImage> {
    ensure!(picture.bit_depth == 8 && picture.planes.len() == 3, "unsupported colours");
    let (w, h) = (picture.width, picture.height);
    let alpha = alpha.filter(|a| a.bit_depth == 8 && (a.width, a.height) == (w, h));
    let plane = |frame: &DecodedFrame, n: usize, x: usize, y: usize| {
        frame.planes[n].get(y * frame.strides[n] + x).copied().unwrap_or(0) as i32
    };
    Ok(RgbaImage::from_fn(w, h, |x, y| {
        let (x, y) = (x as usize, y as usize);
        let a = alpha.map_or(255, |alpha| plane(alpha, 0, x, y));
        if a == 0 {
            return image::Rgba([0; 4]);
        }
        let (cx, cy) = (x >> picture.subsampling_x, y >> picture.subsampling_y);
        let luma = 298 * (plane(picture, 0, x, y) - 16) + 128;
        let (u, v) = (plane(picture, 1, cx, cy) - 128, plane(picture, 2, cx, cy) - 128);
        let [r, g, b] = [luma + 409 * v, luma - 100 * u - 208 * v, luma + 516 * u]
            .map(|value| (((value >> 8).clamp(0, 255) * a + 127) / 255) as u8);
        image::Rgba([r, g, b, a as u8])
    }))
}

/// A silent film that starts again at its end.
struct Loop {
    film: Film,
    /// Time from the start of the film to the picture shown now
    at: Duration,
    /// When this round began, by the clock of the caller
    round: Duration,
    /// The picture after the one shown, already decoded
    ready: Option<(Duration, image::RgbImage)>,
    frames: usize,
    still: bool,
}

impl Loop {
    fn open(path: &Path) -> Result<Self> {
        let film = Film::open(path)?;
        Ok(Self { film, at: Duration::ZERO, round: Duration::ZERO, ready: None, frames: 0, still: false })
    }

    fn frame(&mut self, at: Duration, (w, h): (u32, u32)) -> Result<Option<RgbaImage>> {
        let mut shown = None;
        // After a pause catch up in several steps.
        for _ in 0..8 {
            // At the start, or after being off the screen, go on from here
            // instead of racing through what was missed.
            if let Some((time, _)) = &self.ready
                && (self.frames == 0 || self.round + *time + Duration::from_millis(500) < at)
            {
                self.round = at.saturating_sub(*time);
            }
            let due = |time: Duration| self.round + time <= at;
            if let Some((time, picture)) = self.ready.take_if(|(time, _)| due(*time)) {
                self.at = time;
                self.frames += 1;
                shown = Some(picture);
            }
            if self.ready.is_some() {
                break;
            }
            self.ready = self.film.next_frame()?;
            if self.ready.is_none() {
                // The last picture stays for as long as the others did.
                ensure!(self.frames > 0 || shown.is_some(), "no pictures inside");
                if self.frames == 1 {
                    self.still = true;
                    break;
                }
                let gap = self.at / (self.frames as u32 - 1).max(1);
                let end = self.round + (self.at + gap).max(self.film.length);
                if end > at {
                    // Nothing to do until then, but the end has to be found again.
                    self.ready = Some((end - self.round, image::RgbImage::new(0, 0)));
                    break;
                }
                self.film.rewind()?;
                self.round = at;
                self.frames = 0;
            }
        }
        let Some(picture) = shown else { return Ok(None) };
        if picture.width() == 0 {
            // The end that was put off above.
            self.film.rewind()?;
            self.round = at;
            self.frames = 0;
            self.ready = None;
            return Ok(None);
        }
        // Fill the box and cut off what does not fit.
        let (pw, ph) = picture.dimensions();
        let shrink = (pw as f32 / w as f32).min(ph as f32 / h as f32).max(1.);
        let (cw, ch) = if pw * h > ph * w { (ph * w / h, ph) } else { (pw, pw * h / w) };
        let cut = imageops::crop_imm(&picture, (pw - cw) / 2, (ph - ch) / 2, cw.max(1), ch.max(1));
        let size = [cw, ch].map(|side| ((side as f32 / shrink).round() as u32).max(1));
        let small = imageops::thumbnail(&*cut, size[0], size[1]);
        Ok(Some(DynamicImage::ImageRgb8(small).into_rgba8()))
    }
}

/// The way back: the first frame as an ordinary picture
pub fn rgba(image: &RenderImage) -> Option<RgbaImage> {
    let (size, pixels) = (image.size(0), image.as_bytes(0)?.to_vec());
    let mut picture = RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)?;
    picture.pixels_mut().for_each(|pixel| pixel.0.swap(0, 2));
    Some(picture)
}

/// Wraps pixels that are BGRA already.
pub fn opaque_bgra(image: RgbaImage) -> Arc<RenderImage> {
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

/// GPUI takes BGRA whose colours are not multiplied by the transparency.
fn to_render_image(mut image: RgbaImage) -> Arc<RenderImage> {
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0;
        if a == 0 {
            pixel.0 = [0; 4];
        } else {
            let plain = |v: u8| ((v as u32 * 255 + a as u32 / 2) / a as u32).min(255) as u8;
            pixel.0 = [plain(b), plain(g), plain(r), a];
        }
    }
    Arc::new(RenderImage::new(vec![Frame::new(image)]))
}

enum Decoder {
    Tgs(Tgs),
    Webm(Webm),
    Film(Box<Loop>),
}

impl Decoder {
    fn open(path: &Path) -> Result<Self> {
        let mut data = Vec::new();
        let mut file = File::open(path)?;
        file.by_ref().take(4).read_to_end(&mut data)?;
        if !data.starts_with(&[0x1F, 0x8B]) && data != [0x1A, 0x45, 0xDF, 0xA3] {
            // Films are read piece by piece, so their size does not matter.
            return Ok(Self::Film(Box::new(Loop::open(path)?)));
        }
        file.take(MAX_FILE).read_to_end(&mut data)?;
        ensure!(data.len() as u64 <= MAX_FILE, "the file is too large");
        if data.starts_with(&[0x1F, 0x8B]) {
            Tgs::open(&data).map(Self::Tgs)
        } else {
            Webm::open(&data).map(Self::Webm)
        }
    }

    fn frame(&mut self, at: Duration, size: (u32, u32)) -> Result<Option<RgbaImage>> {
        match self {
            Self::Tgs(tgs) => tgs.frame(at, size),
            Self::Webm(webm) => webm.frame(at, size),
            Self::Film(film) => film.frame(at, size),
        }
    }

    fn length(&self) -> Option<Duration> {
        match self {
            Self::Tgs(tgs) => Some(Duration::from_secs_f64(tgs.frames as f64 / tgs.rate.max(1.))),
            Self::Webm(webm) => Some(Duration::from_millis(webm.length)),
            Self::Film(_) => None,
        }
    }

    /// The time between two frames of the file
    fn step(&self) -> Duration {
        let step = match self {
            Self::Tgs(tgs) => Duration::from_secs_f64(1. / tgs.rate.max(1.)),
            Self::Webm(webm) => Duration::from_millis(webm.length) / webm.packets.len() as u32,
            Self::Film(_) => STEP,
        };
        step.max(FAST)
    }

    /// Whether there is nothing to play after the first frame.
    fn is_still(&self) -> bool {
        match self {
            Self::Tgs(tgs) => tgs.frames == 1,
            Self::Webm(webm) => webm.packets.len() == 1,
            Self::Film(film) => film.still,
        }
    }
}

/// The last moment up to `now` at which files with this time between their
/// frames go on, all of them together, so that the window is drawn once.
fn beat(now: Instant, step: Duration) -> Instant {
    static START: LazyLock<Instant> = LazyLock::new(Instant::now);
    let start = *START;
    start + step * (now.saturating_duration_since(start).as_nanos() / step.as_nanos()) as u32
}

/// Whether what is of this kind plays only once: loopAnimatedStickers
fn ends(kind: u32) -> bool {
    kind == power::STICKERS_CHAT && !options().loops
}

/// The file id, the width in screen pixels, and the kind for `power::saves`
type Key = (i32, u32, u32);

struct Player {
    path: PathBuf,
    size: (u32, u32),
    /// Absent before the first frame and while a frame is being made.
    decoder: Option<Decoder>,
    /// Broken files and single pictures need no further work.
    finished: bool,
    born: Instant,
    seen: Instant,
    /// The time between its frames, and when the last one was due
    step: Duration,
    due: Option<Instant>,
    /// How long it lasts, once it has been opened
    length: Option<Duration>,
    /// Whether it has come to its last frame
    ended: bool,
    shown: Option<Arc<RenderImage>>,
}

impl Player {
    /// Whether it has more to show. One that saves power stands after its
    /// first frame, and one that is not to begin anew after its last one.
    fn goes(&self, kind: u32) -> bool {
        !self.finished && !(self.ended && ends(kind)) && !(self.shown.is_some() && power::saves(kind))
    }
}

/// A frame to be made in the background.
pub struct Job {
    key: Key,
    path: PathBuf,
    size: (u32, u32),
    decoder: Option<Decoder>,
    at: Duration,
}

pub struct Done {
    key: Key,
    result: Result<(Decoder, Option<Arc<RenderImage>>)>,
}

impl Job {
    pub fn run(self) -> Done {
        let Self { key, path, size, decoder, at } = self;
        let work = || {
            let mut decoder = match decoder {
                Some(decoder) => decoder,
                None => Decoder::open(&path)?,
            };
            let frame = decoder.frame(at, size)?;
            Ok((decoder, frame.map(to_render_image)))
        };
        let result = catch_unwind(AssertUnwindSafe(work))
            .unwrap_or_else(|_| Err(anyhow::anyhow!("the decoder failed")));
        Done { key, result: result.with_context(|| path.display().to_string()) }
    }
}

/// The stickers being played, and what kind of them is asked for.
#[derive(Clone, Default)]
pub struct Motions(Rc<RefCell<HashMap<Key, Player>>>, u32);

impl Motions {
    /// For stickers of a kind of `power.rs`, which may have to stand still.
    pub fn of(&self, kind: u32) -> Self {
        Self(self.0.clone(), kind)
    }

    /// The current picture of a sticker that is being drawn, once there is one.
    pub fn show(&self, file: i32, path: &Path, (w, h): (f32, f32)) -> Option<Arc<RenderImage>> {
        let side = |v: f32| (v.round() as u32).clamp(1, MAX_SIDE);
        let size = (side(w), side(h));
        let now = Instant::now();
        let mut players = self.0.borrow_mut();
        let player = players.entry((file, size.0, self.1)).or_insert_with(|| Player {
            path: path.into(),
            size,
            decoder: None,
            finished: false,
            born: now,
            seen: now,
            step: STEP,
            due: None,
            length: None,
            ended: false,
            shown: None,
        });
        player.seen = now;
        player.shown.clone()
    }

    /// The same for something that is played only once: nothing after its
    /// end, and nothing at all where effects are not wanted.
    pub fn once(&self, file: i32, path: &Path, size: (f32, f32)) -> Option<Arc<RenderImage>> {
        let kind = if self.1 == 0 { power::CHAT_EFFECTS } else { self.1 };
        if power::saves(kind) {
            return None;
        }
        let frame = self.show(file, path, size);
        let players = self.0.borrow();
        let over = players
            .iter()
            .filter(|((id, ..), _)| *id == file)
            .any(|(_, player)| player.length.is_some_and(|length| player.born.elapsed() >= length));
        frame.filter(|_| !over)
    }

    /// Plays a file from the start again.
    pub fn restart(&self, file: i32) {
        for ((id, ..), player) in self.0.borrow_mut().iter_mut() {
            if *id == file {
                (player.born, player.ended) = (Instant::now(), false);
            }
        }
    }

    /// How long it is until the next frame of what is on the screen.
    pub fn rest(&self) -> Duration {
        let now = Instant::now();
        let players = self.0.borrow();
        let seen = players.iter().filter(|((.., kind), player)| player.goes(*kind) && now.duration_since(player.seen) < HIDDEN);
        let next = seen.map(|(_, player)| beat(now, player.step) + player.step - now);
        next.fold(STEP, Duration::min)
    }

    /// Frames to make now, and pictures that will not be needed again.
    pub fn plan(&self) -> (Vec<Job>, Vec<Arc<RenderImage>>) {
        let now = Instant::now();
        let changed = power::watch();
        let mut players = self.0.borrow_mut();
        let mut old = Vec::new();
        // What stands still does not draw the window anew, so it is there
        // until something else has been drawn without it.
        let latest = players.values().map(|player| player.seen).max().unwrap_or(now);
        players.retain(|(.., kind), player| {
            let until = if power::saves(*kind) || !player.goes(*kind) { latest } else { now };
            let keep = until.duration_since(player.seen) < FORGOTTEN || changed;
            if !keep {
                old.extend(player.shown.take());
            }
            keep
        });
        let jobs = players
            .iter_mut()
            .filter(|((.., kind), player)| {
                player.goes(*kind) && (changed || now.duration_since(player.seen) < HIDDEN)
            })
            .filter_map(|(key, player)| {
                let due = beat(now, player.step);
                if player.due.replace(due) == Some(due) {
                    return None;
                }
                let mut at = due.saturating_duration_since(player.born);
                player.ended = player.length.is_some_and(|length| at >= length);
                if let Some(length) = player.length.filter(|_| player.ended && ends(key.2)) {
                    at = length - player.step / 2;
                }
                Some(Job {
                    key: *key,
                    path: player.path.clone(),
                    size: player.size,
                    decoder: player.decoder.take(),
                    at,
                })
            })
            .collect();
        (jobs, old)
    }

    /// Takes a finished frame. Returns whether there is something new to be
    /// drawn, and the picture that it replaces.
    pub fn finish(&self, done: Done) -> (bool, Option<Arc<RenderImage>>) {
        let mut players = self.0.borrow_mut();
        let Some(player) = players.get_mut(&done.key) else { return (false, None) };
        match done.result {
            Ok((decoder, frame)) => {
                player.finished = decoder.is_still();
                player.length = decoder.length();
                player.step = decoder.step();
                player.decoder = Some(decoder);
                // What is played once goes when its time is over.
                let over = player.length.is_some_and(|length| player.born.elapsed() >= length);
                (frame.is_some() || over, frame.and_then(|frame| player.shown.replace(frame)))
            }
            Err(error) => {
                eprintln!("moving picture: {error:#}");
                player.finished = true;
                (true, None)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use rusty_vp9::{Vp9Encoder, Vp9EncoderConfig};
    use std::io::Write;

    /// A red square on the left half that turns blue on the last frame.
    const SQUARE: &str = r#"{"v":"5.5.2","fr":30,"ip":0,"op":30,"w":512,"h":512,"nm":"","ddd":0,
        "assets":[],"layers":[{"ddd":0,"ind":1,"ty":4,"nm":"","sr":1,"ks":{"o":{"a":0,"k":100},
        "r":{"a":0,"k":0},"p":{"a":0,"k":[0,0,0]},"a":{"a":0,"k":[0,0,0]},"s":{"a":0,"k":[100,100,100]}},
        "ao":0,"shapes":[{"ty":"gr","it":[{"ty":"rc","d":1,"s":{"a":0,"k":[256,512]},
        "p":{"a":0,"k":[128,256]},"r":{"a":0,"k":0},"nm":""},{"ty":"fl","c":{"a":1,"k":[
        {"t":0,"s":[1,0,0,1],"h":1},{"t":29,"s":[0,0,1,1],"h":1}]},"o":{"a":0,"k":100},"r":1,"nm":""},
        {"ty":"tr","p":{"a":0,"k":[0,0]},"a":{"a":0,"k":[0,0]},"s":{"a":0,"k":[100,100]},
        "r":{"a":0,"k":0},"o":{"a":0,"k":100},"sk":{"a":0,"k":0},"sa":{"a":0,"k":0}}],"nm":""}],
        "ip":0,"op":30,"st":0,"bm":0}]}"#;

    fn gzip(text: &str) -> Vec<u8> {
        let mut packer = GzEncoder::new(Vec::new(), Compression::default());
        packer.write_all(text.as_bytes()).unwrap();
        packer.finish().unwrap()
    }

    #[test]
    fn tgs_is_drawn_and_repeats() {
        let mut tgs = Tgs::open(&gzip(SQUARE)).unwrap();
        assert_eq!((tgs.frames, tgs.rate), (30, 30.));
        let same = Decoder::Tgs(Tgs::open(&gzip(SQUARE)).unwrap());
        assert_eq!(same.length(), Some(Duration::from_secs(1)));
        let first = tgs.frame(Duration::ZERO, (64, 64)).unwrap().unwrap();
        assert_eq!(first.get_pixel(10, 32).0, [255, 0, 0, 255]);
        assert_eq!(first.get_pixel(50, 32).0, [0; 4]);
        // The same frame is not made twice.
        assert!(tgs.frame(Duration::from_millis(10), (64, 64)).unwrap().is_none());
        let last = tgs.frame(Duration::from_millis(980), (64, 64)).unwrap().unwrap();
        assert_eq!(last.get_pixel(10, 32).0, [0, 0, 255, 255]);
        let again = tgs.frame(Duration::from_millis(1005), (64, 64)).unwrap().unwrap();
        assert_eq!(again, first);
    }

    #[test]
    fn what_saves_power_shows_one_frame() {
        let path = std::env::temp_dir().join(format!("rustgram-still-{}.tgs", std::process::id()));
        std::fs::write(&path, gzip(SQUARE)).unwrap();
        power::read("battery_saver_ignored", "true");
        power::read("power_saving", &(power::STICKERS_CHAT | power::CHAT_EFFECTS).to_string());
        let motions = Motions::default();
        // How many of the two are played now
        let step = || {
            std::thread::sleep(STEP);
            motions.of(power::STICKERS_CHAT).show(1, &path, (32., 32.));
            motions.show(2, &path, (32., 32.));
            let (jobs, _) = motions.plan();
            let count = jobs.len();
            jobs.into_iter().for_each(|job| drop(motions.finish(job.run())));
            count
        };
        assert_eq!([step(), step(), step()], [2, 1, 1]);
        assert!(motions.of(power::STICKERS_CHAT).show(1, &path, (32., 32.)).is_some());
        assert!(motions.once(3, &path, (32., 32.)).is_none());
        power::read("power_saving", "0");
        assert_eq!(step(), 2);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn what_does_not_loop_stays_at_its_last_frame() {
        let path = std::env::temp_dir().join(format!("rustgram-once-{}.tgs", std::process::id()));
        std::fs::write(&path, gzip(&SQUARE.replace("\"op\":30", "\"op\":3"))).unwrap();
        crate::stickers::options::read("stickers_loop", "false");
        let motions = Motions::default();
        let step = |kind| {
            std::thread::sleep(STEP);
            let shown = motions.of(kind).show(1, &path, (32., 32.));
            let (jobs, _) = motions.plan();
            let count = jobs.len();
            jobs.into_iter().for_each(|job| drop(motions.finish(job.run())));
            (shown.is_some(), count)
        };
        let steps: Vec<_> = (0..8).map(|_| step(power::STICKERS_CHAT)).collect();
        assert_eq!((steps[1], steps[7]), ((true, 1), (true, 0)));
        // Elsewhere it goes on, and so it does when the choice is taken back.
        assert_eq!((step(0).1, step(0)), (1, (true, 1)));
        crate::stickers::options::read("stickers_loop", "true");
        assert_eq!(step(power::STICKERS_CHAT).1, 2);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn frames_come_as_often_as_the_file_says() {
        let step = |fr| Decoder::Tgs(Tgs::open(&gzip(&SQUARE.replace("\"fr\":30", fr))).unwrap()).step();
        assert_eq!(step("\"fr\":30").as_millis(), 33);
        assert_eq!(step("\"fr\":60").as_millis(), 16);
        assert_eq!(step("\"fr\":240"), FAST);
        // All of one rate go on together, once in a step.
        let now = beat(Instant::now(), STEP) + STEP;
        assert_eq!(beat(now + STEP / 2, STEP), now);
        assert_eq!(beat(now + STEP, STEP), now + STEP);
        let motions = Motions::default();
        motions.show(1, Path::new("none"), (8., 8.));
        assert_eq!(motions.plan().0.len(), 1);
        assert!(motions.rest() <= STEP);
        std::thread::sleep(motions.rest() + Duration::from_millis(1));
        assert_eq!(motions.plan().0.len(), 1);
    }

    #[test]
    fn broken_files_are_refused() {
        assert!(Tgs::open(b"\x1F\x8Bnot gzip").is_err());
        assert!(Tgs::open(&gzip("not json")).is_err());
        assert!(Tgs::open(&gzip("{}")).is_err());
        assert!(Webm::open(&[0x1A, 0x45, 0xDF, 0xA3]).is_err());
        assert!(Webm::open(&[0xFF; 64]).is_err());
    }

    fn element(id: &[u8], body: &[u8]) -> Vec<u8> {
        let size = (body.len() as u32 | 0x1000_0000).to_be_bytes();
        [id, &size, body].concat()
    }

    /// Codes grey pictures of the given brightness.
    fn encode(values: &[u8], side: u32) -> Vec<Vec<u8>> {
        let mut encoder = Vp9Encoder::default();
        encoder.configure(&Vp9EncoderConfig { crf: Some(10), ..Default::default() }).unwrap();
        let (full, half) = (side as usize, side as usize / 2);
        let mut coded = Vec::new();
        for value in values {
            let luma = vec![*value; full * full];
            let chroma = vec![128; half * half];
            encoder
                .push_frame([&luma, &chroma, &chroma], [full, half, half], side, side)
                .unwrap();
            while let Ok(packet) = encoder.next_packet() {
                coded.push(packet.data);
            }
        }
        encoder.flush();
        while let Ok(packet) = encoder.next_packet() {
            coded.push(packet.data);
        }
        coded
    }

    fn webm(pictures: &[Vec<u8>], alphas: &[Vec<u8>], step: u16) -> Vec<u8> {
        let mut cluster = element(&[0xE7], &[0]);
        for (i, (picture, alpha)) in pictures.iter().zip(alphas).enumerate() {
            let [high, low] = (i as u16 * step).to_be_bytes();
            let block = [&[0x81, high, low, 0], &picture[..]].concat();
            let more = element(&[0xA6], &element(&[0xA5], alpha));
            let group = [element(&[0xA1], &block), element(&[0x75, 0xA1], &more)].concat();
            cluster.extend(element(&[0xA0], &group));
        }
        let tracks = element(&[0x16, 0x54, 0xAE, 0x6B], &element(&[0xAE], &element(&[0x86], b"V_VP9")));
        let body = [tracks, element(&[0x1F, 0x43, 0xB6, 0x75], &cluster)].concat();
        [element(&[0x1A, 0x45, 0xDF, 0xA3], b""), element(&[0x18, 0x53, 0x80, 0x67], &body)].concat()
    }

    #[test]
    fn webm_has_transparency_and_repeats() {
        let pictures = encode(&[235, 235, 16], 64);
        let alphas = encode(&[255, 128, 255], 64);
        assert_eq!((pictures.len(), alphas.len()), (3, 3));
        let mut webm = Webm::open(&webm(&pictures, &alphas, 40)).unwrap();
        assert_eq!(webm.length, 120);
        let mut pixel = |ms| {
            let frame = webm.frame(Duration::from_millis(ms), (32, 32)).unwrap()?;
            assert_eq!(frame.dimensions(), (32, 32));
            Some(frame.get_pixel(16, 16).0)
        };
        let near = |[r, _, _, a]: [u8; 4], red: u8, alpha: u8| {
            assert!(r.abs_diff(red) < 6 && a.abs_diff(alpha) < 6, "{r} {a}");
        };
        near(pixel(0).unwrap(), 255, 255);
        assert_eq!(pixel(20), None);
        // Half transparent white, multiplied
        near(pixel(45).unwrap(), 128, 128);
        near(pixel(85).unwrap(), 0, 255);
        near(pixel(125).unwrap(), 255, 255);
    }

    #[test]
    fn films_repeat() {
        let path = std::env::temp_dir().join(format!("rustgram-loop-{}.mp4", std::process::id()));
        // Ten frames: dark, then light
        let color = |n, _, _| if n < 5 { [20, 20, 20] } else { [230, 230, 230] };
        crate::media::video::write_film(&path, 320, 240, 1, color);
        let mut film = Loop::open(&path).unwrap();
        let mut lights = Vec::new();
        for step in 0..100 {
            let at = Duration::from_millis(1000 + step * 33);
            if let Some(frame) = film.frame(at, (100, 100)).unwrap() {
                assert_eq!(frame.dimensions(), (100, 100));
                lights.push(frame.get_pixel(50, 50).0[0] > 128);
            }
        }
        lights.dedup();
        // Three rounds in 3.3 seconds
        assert!((6..=8).contains(&lights.len()), "{lights:?}");
        assert!(!lights[0] && !film.still);
        drop(film);
        std::fs::remove_file(path).unwrap();
    }

    #[test]
    fn huge_pictures_are_refused() {
        let coded = encode(&[100], 1088);
        assert!(decode(&mut Vp9Decoder::new(), &coded[0]).is_err());
    }

    /// Makes the moving files of the made-up chats.
    #[test]
    #[ignore = "rewrites assets/demo"]
    fn write_demo_files() {
        // `--include-ignored` alone must not rewrite files that git tracks.
        if std::env::var_os("RUSTGRAM_WRITE_DEMO").is_none() {
            return;
        }
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("assets").join("demo");
        // A ball that jumps, on a transparent background
        const SIDE: usize = 256;
        let film = |value: &dyn Fn(f32) -> u8| {
            let mut encoder = Vp9Encoder::default();
            encoder.configure(&Vp9EncoderConfig { crf: Some(20), ..Default::default() }).unwrap();
            let mut coded = Vec::new();
            for n in 0..24 {
                let phase = n as f32 / 24. * std::f32::consts::PI;
                let center = 200. - 130. * phase.sin();
                let luma: Vec<u8> = (0..SIDE * SIDE)
                    .map(|i| {
                        let (x, y) = ((i % SIDE) as f32 - 128., (i / SIDE) as f32 - center);
                        value(x.hypot(y))
                    })
                    .collect();
                let (u, v) = (vec![90; SIDE * SIDE / 4], vec![190; SIDE * SIDE / 4]);
                let strides = [SIDE, SIDE / 2, SIDE / 2];
                encoder.push_frame([&luma, &u, &v], strides, SIDE as u32, SIDE as u32).unwrap();
                while let Ok(packet) = encoder.next_packet() {
                    coded.push(packet.data);
                }
            }
            encoder.flush();
            while let Ok(packet) = encoder.next_packet() {
                coded.push(packet.data);
            }
            coded
        };
        let picture = film(&|distance| (200. - distance) as u8);
        let alpha = film(&|distance| ((50. - distance) * 128. + 128.).clamp(0., 255.) as u8);
        std::fs::write(dir.join("sticker.webm"), webm(&picture, &alpha, 40)).unwrap();

        // A walk over the photo
        let photo = image::open(dir.join("photo.jpg")).unwrap().to_rgb8();
        let film = dir.join("video.mp4");
        let color = |n, x, y| photo.get_pixel(n * 4 + x, 80 + y).0;
        crate::media::video::write_film(&film, 640, 360, 3, color);
        let still = crate::media::video::probe(&film).unwrap().first_frame.unwrap();
        still.save(dir.join("video.jpg")).unwrap();

        // Silence is enough to look at the interface.
        let voice = crate::media::voice::write_ogg(&[crate::media::voice::SILENCE; 350], 960);
        std::fs::write(dir.join("voice.ogg"), voice).unwrap();

        let circle = |n, x, y| photo.get_pixel(60 + n * 6 + x, 100 + y).0;
        crate::media::video::write_film(&dir.join("circle.mp4"), 384, 384, 4, circle);
    }

    /// Writes a few frames of the file named by `RUSTGRAM_SAMPLE` next to it.
    #[test]
    #[ignore = "needs a file"]
    fn sample() {
        let path = PathBuf::from(std::env::var("RUSTGRAM_SAMPLE").unwrap());
        let mut decoder = Decoder::open(&path).unwrap();
        for ms in [0, 400, 800] {
            let start = Instant::now();
            let frame = decoder.frame(Duration::from_millis(ms), (224, 224)).unwrap().unwrap();
            println!("{ms} ms: {:?} in {:?}", frame.dimensions(), start.elapsed());
            frame.save(path.with_extension(format!("{ms}.png"))).unwrap();
        }
    }
}
