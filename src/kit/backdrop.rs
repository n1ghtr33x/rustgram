//! What is behind the messages: the colours, the pattern or the picture of a
//! wallpaper, put together as Telegram Desktop does it (ui/chat/chat_theme.cpp).
//! The wallpaper of all chats is kept by this computer, one for the day and
//! one for the night.

use crate::{app::layout::Layout, kit::theme::c, media::attach};
use anyhow::{Context as _, Result, bail};
use gpui::{
    App, DevicePixels, Div, Hsla, ObjectFit, RenderImage, SharedString, SvgRenderer, SvgSize,
    Window, canvas, div, img, prelude::*, rgb, size,
};
use image::{GrayImage, Luma, Rgb, Rgb32FImage, RgbImage, Rgba, RgbaImage, imageops};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    io::Read as _,
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Instant,
};

/// kDefaultBackground: the pattern that Telegram Desktop starts with
pub const USUAL: i64 = 5_933_856_211_186_221_059;
/// kBackgroundFadeDuration
const FADE: u64 = 200;
/// The side of GenerateSmallComplexGradient
const SIDE: u32 = 64;
/// The side of colours without a picture, which the video card stretches
/// over any place. GenerateDitheredGradient has 512.
const PLAIN: u32 = 256;
/// kMaxSize of a picture, and the width a pattern is drawn with
const LONGEST: u32 = 2960;
const PATTERN_WIDTH: i32 = 1440;
/// kMaxGzipFileSize
const UNPACKED: u64 = 5 * 1024 * 1024;
/// How much is kept of what was made, in bytes
const KEPT: usize = 48 * 1024 * 1024;
const PREFIX: &str = "background-";
const PATTERN: &[u8] = include_bytes!("../../assets/wallpapers/pattern.tgv");

/// The gradients this program had before the wallpapers of Telegram: `chat_background = 1` to `5`
const OLD: [(u32, u32); 5] = [
    (0x4a2f26, 0x1f1b1a),
    (0x24402f, 0x161d1a),
    (0x223a52, 0x15191f),
    (0x43294a, 0x1d1820),
    (0x4a4024, 0x1e1c17),
];

#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    /// The pattern that comes with the program
    Usual,
    /// For the wallpaper of all chats, the name of a file beside the other settings
    File(PathBuf),
}

/// How large a pattern is drawn
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Lines {
    /// As high as the place: a chat
    #[default]
    High,
    /// As wide as the place: the box where a wallpaper is tried on
    Wide,
    /// This many points high: a small picture of a wallpaper
    Tall(u32),
}

/// A wallpaper as Telegram describes it
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Paper {
    /// Telegram's number of it, or zero
    pub id: i64,
    /// Up to four colours; none leaves only the picture
    pub colors: Vec<u32>,
    /// Where two colours run to, in degrees: a multiple of 45
    pub angle: i32,
    pub picture: Option<Picture>,
    /// The picture is a pattern over the colours, this many percent strong.
    /// Below zero only the pattern has the colours and the rest is black.
    pub pattern: Option<i32>,
    pub blurred: bool,
    pub tile: bool,
    /// Percent of black over a picture
    pub dim: i32,
}

impl Paper {
    /// WallPaper::ConstructDefault
    pub fn usual() -> Self {
        Self {
            id: USUAL,
            colors: vec![0xdbddbb, 0x6ba587, 0xd5d88d, 0x88b884],
            picture: Some(Picture::Usual),
            pattern: Some(50),
            ..Self::default()
        }
    }

    /// A line of `layout.txt`, also as older versions wrote it.
    pub fn parse(text: &str) -> Option<Self> {
        if let Ok(n) = text.parse::<usize>() {
            let (from, to) = *OLD.get(n.checked_sub(1)?)?;
            return Some(Self { colors: vec![from, to], angle: 45, ..Self::default() });
        }
        if let Some(picture) = file(text) {
            return Some(Self { picture: Some(picture), ..Self::default() });
        }
        let mut paper = Self::default();
        for word in text.split_whitespace() {
            let (name, value) = word.split_once(':').unwrap_or((word, ""));
            match name {
                "id" => paper.id = value.parse().ok()?,
                "colors" => {
                    let colors = value.split(',').map(|color| u32::from_str_radix(color, 16));
                    paper.colors = colors.collect::<Result<_, _>>().ok()?;
                }
                "angle" => paper.angle = value.parse().ok()?,
                "pattern" => paper.pattern = Some(value.parse().ok()?),
                "usual" => paper.picture = Some(Picture::Usual),
                "picture" => paper.picture = Some(file(value)?),
                "blurred" => paper.blurred = true,
                "dim" => paper.dim = value.parse().ok()?,
                _ => return None,
            }
        }
        let fits = paper.colors.len() <= 4 && paper.colors.iter().all(|color| *color <= 0xff_ff_ff);
        let seen = !paper.colors.is_empty() || paper.picture.is_some();
        (fits && seen && (paper.pattern.is_none() || paper.picture.is_some())).then_some(paper)
    }

    pub fn text(&self) -> String {
        let mut words = Vec::new();
        if self.id != 0 {
            words.push(format!("id:{}", self.id));
        }
        if !self.colors.is_empty() {
            let colors: Vec<String> = self.colors.iter().map(|color| format!("{color:06x}")).collect();
            words.push(format!("colors:{}", colors.join(",")));
        }
        if self.angle != 0 {
            words.push(format!("angle:{}", self.angle));
        }
        if let Some(intensity) = self.pattern {
            words.push(format!("pattern:{intensity}"));
        }
        match &self.picture {
            Some(Picture::Usual) => words.push("usual".into()),
            Some(Picture::File(name)) => words.push(format!("picture:{}", name.display())),
            None => {}
        }
        if self.blurred {
            words.push("blurred".into());
        }
        if self.dim != 0 {
            words.push(format!("dim:{}", self.dim));
        }
        words.join(" ")
    }

    /// The file that belongs to the settings, if there is one
    pub fn kept(&self) -> Option<&PathBuf> {
        match &self.picture {
            Some(Picture::File(name)) => Some(name),
            _ => None,
        }
    }

    /// IsPatternInverted: light lines, because the colours are dark
    fn light_lines(&self) -> bool {
        let value = mean(&self.colors).map_or(0, |[r, g, b]| r.max(g).max(b));
        self.pattern.is_some_and(|intensity| intensity > 0) && value as f32 / 255. <= 0.3
    }

    /// What is seen before the picture is there
    fn flat(&self) -> Hsla {
        match (self.pattern, mean(&self.colors)) {
            (Some(intensity), _) if intensity < 0 => gpui::black(),
            (_, Some([r, g, b])) => rgb(u32::from_be_bytes([0, r, g, b])).into(),
            (_, None) => c("chatBg"),
        }
    }
}

/// Only a name that this program gave to a file of its own is taken.
fn file(name: &str) -> Option<Picture> {
    let safe = |ch: char| ch.is_ascii_alphanumeric() || "-.".contains(ch);
    let known = [".jpg", ".png", ".tgv"].iter().any(|end| name.ends_with(end));
    (name.starts_with(PREFIX) && known && !name.contains("..") && name.chars().all(safe))
        .then(|| Picture::File(name.into()))
}

/// A new name for a file of the wallpaper of all chats
pub fn new_name(extension: &str) -> String {
    let time = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    format!("{PREFIX}{}.{extension}", time.map_or(0, |time| time.as_millis()))
}

/// The wallpaper of all chats: what the user has chosen for this time of day,
/// or the pattern that the classic theme has in Telegram Desktop. The other
/// themes have one colour there, `chatBg`.
pub fn common(layout: &Layout) -> Option<Paper> {
    let night = layout.themes.dark;
    let chosen = layout.backdrop[night as usize].clone().map(|mut paper| {
        if let Some(Picture::File(name)) = &mut paper.picture {
            *name = layout.folder().join(&*name);
        }
        paper.tile = layout.backdrop_tiled();
        paper
    });
    let classic = layout.themes.theme() == crate::kit::theme::Theme::Classic;
    chosen.or_else(|| classic.then(Paper::usual))
}

type Color = [u8; 3];

fn color(value: u32) -> Color {
    let [_, r, g, b] = value.to_be_bytes();
    [r, g, b]
}

/// CountAverageColor of the colours
fn mean(colors: &[u32]) -> Option<Color> {
    let count = colors.len() as u32;
    let sum = colors.iter().fold([0u32; 3], |sum, value| {
        let color = color(*value);
        [0, 1, 2].map(|at| sum[at] + color[at] as u32)
    });
    (count > 0).then(|| sum.map(|part| (part / count) as u8))
}

/// ThemeAdjustedColor: the hue and the saturation of the wallpaper, as light as the original
fn adjusted(original: Hsla, [r, g, b]: Color) -> Hsla {
    let wall = Hsla::from(rgb(u32::from_be_bytes([0, r, g, b])));
    Hsla { h: wall.h, s: wall.s, ..original }
}

/// ComputeRealRotation and ComputeRealProgress: where the colours of a free
/// gradient stand after `turn` messages were sent, each of which adds
/// kAddRotationDoubled.
fn stand(turn: u32) -> (i32, f32) {
    let doubled = (turn as u64 * (720 - 45) % 720) as i32;
    if doubled % 2 == 1 { ((doubled - 45) / 2 % 360, 0.5) } else { (doubled / 2 % 360, 1.) }
}

/// The colours alone as a small picture that is stretched over any place:
/// GenerateLinearGradient for two colours, GenerateSmallComplexGradient for
/// more. Its colours are not rounded yet, so that stretching leaves no steps.
fn fill(colors: &[u32], angle: i32, turn: u32) -> Rgb32FImage {
    let colors: Vec<[f32; 3]> = colors.iter().map(|value| color(*value).map(f32::from)).collect();
    match colors[..] {
        // DefaultBackgroundColor
        [] => Rgb32FImage::from_pixel(1, 1, Rgb([213., 223., 233.])),
        [one] => Rgb32FImage::from_pixel(1, 1, Rgb(one)),
        [first, second] => {
            let (from, to): ((f32, f32), (f32, f32)) = match angle.clamp(0, 315) / 45 {
                0 => ((0., 0.), (0., 1.)),
                1 => ((1., 0.), (0., 1.)),
                2 => ((1., 0.), (0., 0.)),
                3 => ((1., 1.), (0., 0.)),
                4 => ((0., 1.), (0., 0.)),
                5 => ((0., 1.), (1., 0.)),
                6 => ((0., 0.), (1., 0.)),
                _ => ((0., 0.), (1., 1.)),
            };
            let way = (to.0 - from.0, to.1 - from.1);
            let length = way.0 * way.0 + way.1 * way.1;
            Rgb32FImage::from_fn(SIDE, SIDE, |x, y| {
                let at = ((x as f32 + 0.5) / SIDE as f32, (y as f32 + 0.5) / SIDE as f32);
                let part = ((at.0 - from.0) * way.0 + (at.1 - from.1) * way.1) / length;
                let part = part.clamp(0., 1.);
                Rgb([0, 1, 2].map(|i| first[i] + (second[i] - first[i]) * part))
            })
        }
        _ => {
            const POINTS: [(f32, f32); 8] = [
                (0.80, 0.10),
                (0.60, 0.20),
                (0.35, 0.25),
                (0.25, 0.60),
                (0.20, 0.90),
                (0.40, 0.80),
                (0.65, 0.75),
                (0.75, 0.40),
            ];
            let (rotation, progress) = stand(turn);
            let phase = (rotation.clamp(0, 315) / 45) as usize;
            let point = |phase: usize, i: usize| {
                let (x, y) = POINTS[(phase + i * 2) % 8];
                (x, 1. - y)
            };
            // Every colour is strongest at its own point, which is on its way
            // from the place of the phase after this one.
            let points: Vec<(f32, f32)> = (0..colors.len().min(4))
                .map(|i| {
                    let (was, now) = (point((phase + 1) % 8, i), point(phase, i));
                    (was.0 + (now.0 - was.0) * progress, was.1 + (now.1 - was.1) * progress)
                })
                .collect();
            Rgb32FImage::from_fn(SIDE, SIDE, |x, y| {
                let (dx, dy) = (x as f32 / SIDE as f32 - 0.5, y as f32 / SIDE as f32 - 0.5);
                let swirl = 0.35 * (dx * dx + dy * dy).sqrt();
                let (sin, cos) = (swirl * swirl * 0.8 * 8.).sin_cos();
                let px = (0.5 + dx * cos - dy * sin).clamp(0., 1.);
                let py = (0.5 + dx * sin + dy * cos).clamp(0., 1.);
                let (mut all, mut sum) = (0f32, [0f32; 3]);
                for (color, (cx, cy)) in colors.iter().zip(&points) {
                    let near = (0.9 - ((px - cx).powi(2) + (py - cy).powi(2)).sqrt()).max(0.);
                    let weight = near.powi(4);
                    all += weight;
                    sum = [0, 1, 2].map(|i| sum[i] + weight * color[i]);
                }
                Rgb(sum.map(|part| part / all))
            })
        }
    }
}

/// A colour of the small picture at a place between 0 and 1, as a smooth stretch finds it
fn stretched(small: &Rgb32FImage, x: f32, y: f32) -> [f32; 3] {
    let (w, h) = small.dimensions();
    let fx = (x * w as f32 - 0.5).clamp(0., (w - 1) as f32);
    let fy = (y * h as f32 - 0.5).clamp(0., (h - 1) as f32);
    let (x0, y0) = (fx as u32, fy as u32);
    let (x1, y1) = ((x0 + 1).min(w - 1), (y0 + 1).min(h - 1));
    let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
    let at = |x, y| small.get_pixel(x, y).0;
    let (a, b, c, d) = (at(x0, y0), at(x1, y0), at(x0, y1), at(x1, y1));
    [0, 1, 2].map(|i| {
        let top = a[i] + (b[i] - a[i]) * tx;
        let bottom = c[i] + (d[i] - c[i]) * tx;
        top + (bottom - top) * ty
    })
}

/// Less than a step of brightness, different at every point. Added before a
/// colour is rounded it leaves no bands in a gradient, which is what
/// DitherImage is for; that one moves points about instead.
fn grain(x: u32, y: u32) -> f32 {
    let mixed = x.wrapping_mul(0x9e37_79b1) ^ y.wrapping_mul(0x85eb_ca77);
    let mixed = (mixed ^ (mixed >> 15)).wrapping_mul(0x2c1b_3c6d);
    ((mixed >> 12) & 0xffff) as f32 / 65536. - 0.5
}

/// CompositionMode_SoftLight of a black or a white line over a colour from 0
/// to 1, as strong as the line is opaque
fn soft(value: f32, strength: f32, white: bool) -> f32 {
    let lit = match white {
        false => value * value,
        true if value <= 0.25 => value + ((16. * value - 12.) * value + 3.) * value,
        true => value.sqrt(),
    };
    value + strength * (lit - value)
}

/// The colours with the pattern over them. The pattern repeats to both sides
/// of a column in the middle, and downwards from `top`.
fn patterned(colors: &Rgb32FImage, mask: &GrayImage, (w, h): (u32, u32), top: i64, paper: &Paper) -> RgbaImage {
    let intensity = paper.pattern.unwrap_or(0) as f32 / 100.;
    let white = paper.light_lines();
    let (tw, th) = (mask.width() as i64, mask.height() as i64);
    let columns = ((w as i64 + tw - 1) / tw / 2) * 2 + 1;
    let shift = (w as i64 - columns * tw) / 2;
    RgbaImage::from_fn(w, h, |x, y| {
        let under = stretched(colors, (x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
        let at = ((x as i64 - shift).rem_euclid(tw) as u32, (y as i64 - top).rem_euclid(th) as u32);
        let line = mask.get_pixel(at.0, at.1).0[0] as f32 / 255.;
        let [r, g, b] = under.map(|value| {
            let value = value / 255.;
            let seen = if intensity < 0. {
                // CompositionMode_DestinationIn, and then black over it
                value * line * -intensity * 255.
            } else {
                soft(value, line * intensity, white) * 255. + grain(x, y)
            };
            seen.round().clamp(0., 255.) as u8
        });
        Rgba([b, g, r, 255])
    })
}

/// A picture over the whole place: repeated from the corner as it is, or its
/// middle as large as the place, which is ComputeChatBackgroundRects.
fn pictured(photo: &RgbImage, (w, h): (u32, u32), paper: &Paper) -> RgbaImage {
    let (pw, ph) = photo.dimensions();
    let light = 1. - paper.dim.clamp(0, 100) as f32 / 100.;
    let seen = |Rgb([r, g, b]): Rgb<u8>| {
        let [r, g, b] = [r, g, b].map(|value| (value as f32 * light) as u8);
        Rgba([b, g, r, 255])
    };
    if paper.tile {
        return RgbaImage::from_fn(w, h, |x, y| seen(*photo.get_pixel(x % pw, y % ph)));
    }
    let (cw, ch) = if pw as u64 * h as u64 > ph as u64 * w as u64 {
        ((ph as u64 * w as u64 / h as u64) as u32, ph)
    } else {
        (pw, (pw as u64 * h as u64 / w as u64) as u32)
    };
    let (cw, ch) = (cw.clamp(1, pw), ch.clamp(1, ph));
    let middle = imageops::crop_imm(photo, (pw - cw) / 2, (ph - ch) / 2, cw, ch);
    let fit = imageops::resize(&*middle, w, h, imageops::FilterType::Triangle);
    RgbaImage::from_fn(w, h, |x, y| seen(*fit.get_pixel(x, y)))
}

/// What a file of a wallpaper holds: how opaque a pattern is, or a picture
enum Loaded {
    Mask(GrayImage),
    Photo(RgbImage),
}

/// A file that was read: whether as a pattern, and whether blurred
type Read = (Picture, bool, bool, Arc<Loaded>);

/// The last files that were read
static LOADED: Mutex<Vec<Read>> = Mutex::new(Vec::new());

/// A pattern may only draw. SanitizeSvg of Telegram Desktop is far more
/// careful; this refuses everything that could reach for another file.
fn only_draws(svg: &str) -> bool {
    const DRAWING: [&str; 16] = [
        "svg", "g", "path", "rect", "circle", "ellipse", "line", "polygon", "polyline", "defs",
        "title", "desc", "clipPath", "linearGradient", "radialGradient", "stop",
    ];
    let named = |tag: &str| {
        let name: String = tag.chars().take_while(|ch| ch.is_alphanumeric() || *ch == ':').collect();
        tag.starts_with(['/', '?', '!']) || DRAWING.contains(&name.as_str())
    };
    !svg.contains("href") && svg.split('<').skip(1).all(named)
}

/// ReadGzipSvg: how opaque the lines of a pattern are
fn mask(bytes: &[u8], svg: &SvgRenderer) -> Result<GrayImage> {
    let mut unpacked = Vec::new();
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes).take(UNPACKED + 1).read_to_end(&mut unpacked)?;
        anyhow::ensure!(unpacked.len() as u64 <= UNPACKED, "the pattern is too large");
        &unpacked[..]
    } else {
        bytes
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        // Older patterns are pictures.
        let picture = image::load_from_memory(bytes)?;
        let clear = picture.color().has_alpha();
        let picture = picture.into_rgba8();
        return Ok(GrayImage::from_fn(picture.width(), picture.height(), |x, y| {
            let [r, g, b, a] = picture.get_pixel(x, y).0;
            Luma([if clear { a } else { 255 - ((r as u16 + g as u16 + b as u16) / 3) as u8 }])
        }));
    };
    anyhow::ensure!(only_draws(text), "the pattern does more than draw");
    let parsed = svg.parse_svg(bytes).context("the pattern")?;
    let width = SvgSize::Size(size(DevicePixels(PATTERN_WIDTH), DevicePixels(0)));
    let drawn = svg.render_parsed(&parsed, width).context("the pattern")?;
    let (side, pixels) = (drawn.size(0), drawn.as_bytes(0).context("no pattern")?);
    let (w, h) = (side.width.0 as u32, side.height.0 as u32);
    Ok(GrayImage::from_fn(w, h, |x, y| Luma([pixels[((y * w + x) * 4 + 3) as usize]])))
}

fn load(picture: &Picture, pattern: bool, blurred: bool, svg: &SvgRenderer) -> Result<Arc<Loaded>> {
    let same = |(other, a, b, _): &Read| (other, *a, *b) == (picture, pattern, blurred);
    if let Some(found) = LOADED.lock().unwrap().iter().find(|kept| same(kept)) {
        return Ok(found.3.clone());
    }
    let read;
    let bytes = match picture {
        Picture::Usual => PATTERN,
        Picture::File(path) => {
            read = fs::read(path).with_context(|| path.display().to_string())?;
            &read[..]
        }
    };
    let loaded = if pattern {
        Loaded::Mask(mask(bytes, svg)?)
    } else {
        let side = |w: u32, h: u32| (w.min(LONGEST), h.min(LONGEST));
        let photo = attach::upright(bytes.to_vec(), side)?;
        Loaded::Photo(if blurred { blur(photo) } else { photo })
    };
    let loaded = Arc::new(loaded);
    let mut kept = LOADED.lock().unwrap();
    kept.push((picture.clone(), pattern, blurred, loaded.clone()));
    if kept.len() > 3 {
        kept.remove(0);
    }
    Ok(loaded)
}

/// PrepareBlurredBackground: a stack blur of 24 on at most 900 points, which
/// spreads about as far as this one.
fn blur(photo: RgbImage) -> RgbImage {
    let small = if photo.width() > 900 || photo.height() > 900 {
        image::DynamicImage::ImageRgb8(photo).resize(900, 900, imageops::FilterType::Triangle).into_rgb8()
    } else {
        photo
    };
    imageops::fast_blur(&small, 10.2)
}

/// The colours alone, in the byte order of GPUI. The video card mixes the
/// points at the edge with what is beside the picture, so the edge is there
/// twice and the outer one is not shown.
fn plain(paper: &Paper, turn: u32) -> RgbaImage {
    let colors = fill(&paper.colors, paper.angle, turn);
    let at = |point: u32| (point.clamp(1, PLAIN) as f32 - 0.5) / PLAIN as f32;
    RgbaImage::from_fn(PLAIN + 2, PLAIN + 2, |x, y| {
        let [r, g, b] = stretched(&colors, at(x), at(y)).map(|value| (value + grain(x, y)).round().clamp(0., 255.) as u8);
        Rgba([b, g, r, 255])
    })
}

/// CacheBackgroundByRequest: a wallpaper with a picture for a place of this
/// size in the byte order of GPUI, and its mean colour
fn compose(paper: &Paper, turn: u32, (w, h): (u32, u32), lines: Lines, svg: &SvgRenderer) -> Result<(RgbaImage, Option<Color>)> {
    let Some(picture) = &paper.picture else { bail!("no picture") };
    match &*load(picture, paper.pattern.is_some(), paper.blurred, svg)? {
        Loaded::Mask(mask) => {
            let (mw, mh) = (mask.width().max(1) as u64, mask.height().max(1) as u64);
            // In a chat it fits a square as high as the place.
            let (tw, th) = match lines {
                Lines::Wide => (w, (mh * w as u64 / mw) as u32),
                Lines::High if mw > mh => (h, (mh * h as u64 / mw) as u32),
                Lines::High => ((mw * h as u64 / mh) as u32, h),
                Lines::Tall(high) => ((mw * high as u64 / mh) as u32, high),
            };
            let (tw, th) = (tw.max(1), th.max(1));
            let top = if lines == Lines::High { 0 } else { (h as i64 - th as i64) / 2 };
            let mask = imageops::resize(mask, tw, th, imageops::FilterType::Triangle);
            let colors = fill(&paper.colors, paper.angle, turn);
            Ok((patterned(&colors, &mask, (w, h), top, paper), mean(&paper.colors)))
        }
        Loaded::Photo(photo) => {
            let seen = pictured(photo, (w, h), paper);
            let count = (seen.width() * seen.height()).max(1) as u64;
            let sum = seen.pixels().fold([0u64; 3], |sum, pixel| [0, 1, 2].map(|i| sum[i] + pixel.0[2 - i] as u64));
            Ok((seen, Some(sum.map(|part| (part / count) as u8))))
        }
    }
}

/// A wallpaper that was made for a place of some size, as it looked after
/// `turn` sent messages. No picture means that it cannot be made.
struct Made {
    paper: Paper,
    turn: u32,
    size: (u32, u32),
    lines: Lines,
    image: Option<Arc<RenderImage>>,
    mean: Option<Color>,
}

/// What a place shows: a colour, and a picture over it once that is made
#[derive(Clone)]
struct Look {
    paper: Option<Paper>,
    turn: u32,
    flat: Hsla,
    image: Option<Arc<RenderImage>>,
}

#[derive(Default)]
struct Place {
    chat: i64,
    now: Option<Look>,
    /// What `now` appears over, and since when
    was: Option<(Look, Instant)>,
    /// In the points of the screen, as the last frame laid it out
    size: (u32, u32),
    lines: Lines,
    busy: bool,
}

thread_local! {
    static MADE: RefCell<Vec<Made>> = const { RefCell::new(Vec::new()) };
    // ponytail: a place is never forgotten, so each small picture of the gallery
    // stays until the program ends. Forget those that were not drawn for a
    // while if somebody has hundreds of wallpapers.
    static PLACES: RefCell<HashMap<SharedString, Place>> = RefCell::new(HashMap::new());
    /// The colour of service messages over the wallpaper that is being laid out
    static PLATE: Cell<Option<Hsla>> = const { Cell::new(None) };
}

fn made<R>(paper: &Paper, turn: u32, size: (u32, u32), lines: Lines, read: impl FnOnce(&Made) -> R) -> Option<R> {
    let same = |made: &&Made| (made.turn, made.size, made.lines) == (turn, size, lines) && made.paper == *paper;
    MADE.with_borrow(|made| made.iter().find(same).map(read))
}

fn keep(new: Made) {
    MADE.with_borrow_mut(|made| {
        made.push(new);
        let bytes = |made: &Made| (made.size.0 as usize * made.size.1 as usize).max((PLAIN + 2).pow(2) as usize) * 4;
        while made.len() > 1 && made.iter().map(bytes).sum::<usize>() > KEPT {
            made.remove(0);
        }
    });
}

/// Colours alone are made at once, in a size that fits every place.
fn made_now(paper: &Paper, turn: u32) -> Option<Arc<RenderImage>> {
    if let Some(image) = made(paper, turn, (0, 0), Lines::High, |made| made.image.clone()) {
        return image;
    }
    let image = Some(crate::media::motion::opaque_bgra(plain(paper, turn)));
    let mean = mean(&paper.colors);
    keep(Made { paper: paper.clone(), turn, size: (0, 0), lines: Lines::High, image: image.clone(), mean });
    image
}

impl Place {
    /// What to draw now, and what it appears over and how far it has come.
    fn show(&mut self, chat: i64, paper: Option<&Paper>, turn: u32) -> (Look, Option<(Look, f32)>) {
        let sized = paper.is_some_and(|paper| paper.picture.is_some());
        let image = match paper {
            Some(paper) if sized => made(paper, turn, self.size, self.lines, |made| made.image.clone()).flatten(),
            Some(paper) if paper.colors.len() > 1 => made_now(paper, turn),
            _ => None,
        };
        let flat = paper.map_or_else(|| c("chatBg"), Paper::flat);
        let new = Look { paper: paper.cloned(), turn, flat, image };
        let here = self.chat == chat;
        self.chat = chat;
        match &mut self.now {
            Some(old) if here && old.paper == new.paper && old.turn == turn && old.flat == flat => {
                // The same in another size takes its place at once.
                if new.image.is_some() && old.image != new.image {
                    if old.image.is_none() {
                        self.was = Some((old.clone(), Instant::now()));
                    }
                    old.image = new.image;
                }
            }
            // The old one stays until the new one is made: rotateComplexGradientBackground.
            Some(old) if here && sized && new.image.is_none() && old.image.is_some() => {}
            Some(old) if here => {
                self.was = Some((old.clone(), Instant::now()));
                self.now = Some(new);
            }
            _ => {
                self.was = None;
                self.now = Some(new);
            }
        }
        let span = crate::kit::anim::span(FADE).as_secs_f32();
        let shown = self.was.as_ref().map(|(_, since)| since.elapsed().as_secs_f32() / span);
        if shown.is_some_and(|shown| shown >= 1.) {
            self.was = None;
        }
        let was = self.was.as_ref().map(|(old, _)| old.clone()).zip(shown);
        (self.now.clone().expect("set above"), was)
    }
}

/// Makes a wallpaper with a picture for a place, on another thread.
fn make_later(place: SharedString, paper: Paper, turn: u32, size: (u32, u32), lines: Lines, window: &Window, cx: &mut App) {
    let (svg, handle) = (cx.svg_renderer(), window.window_handle());
    let work = cx.background_executor().spawn({
        let paper = paper.clone();
        async move { compose(&paper, turn, size, lines, &svg) }
    });
    cx.spawn(async move |cx| {
        let composed = work.await;
        cx.update(|cx| {
            let (image, mean) = match composed {
                Ok((image, mean)) => (Some(crate::media::motion::opaque_bgra(image)), mean),
                Err(error) => {
                    eprintln!("wallpaper: {error:#}");
                    (None, None)
                }
            };
            keep(Made { paper, turn, size, lines, image, mean });
            PLACES.with_borrow_mut(|places| {
                if let Some(place) = places.get_mut(&place) {
                    place.busy = false;
                }
            });
            let _ = handle.update(cx, |_, window, _| window.refresh());
        });
    })
    .detach();
}

/// The colour of service messages over what a place shows: msgServiceBg with
/// the hue of the wallpaper, or as the theme has it over no wallpaper
pub fn service_at(place: &str) -> Hsla {
    let mean = PLACES.with_borrow(|places| {
        let place = places.get(place)?;
        let (paper, turn) = place.now.as_ref().and_then(|look| Some((look.paper.as_ref()?, look.turn)))?;
        mean(&paper.colors).or_else(|| made(paper, turn, place.size, place.lines, |made| made.mean).flatten())
    });
    mean.map_or_else(|| c("msgServiceBg"), |mean| adjusted(c("msgServiceBg"), mean))
}

/// Fills what it is put into with a wallpaper, or with `chatBg` without one,
/// under everything that comes after it. `place` names where that is: what
/// changes there while `chat` stays appears over the old look in 200 ms. With
/// `tint` service messages that are laid out after it take its colour.
pub fn layer(place: impl Into<SharedString>, chat: i64, paper: Option<&Paper>, turn: u32, tint: bool, lines: Lines) -> Div {
    let place: SharedString = place.into();
    // Only free gradients turn, and after sixteen messages they are where they were.
    let turn = if paper.is_some_and(|paper| paper.colors.len() > 2) { turn % 16 } else { 0 };
    let (now, was) = PLACES.with_borrow_mut(|places| {
        places.entry(place.clone()).or_default().show(chat, paper, turn)
    });
    let look = |look: &Look| {
        // Colours alone are a small picture with an edge to hide: `plain`.
        let small = look.paper.as_ref().is_some_and(|paper| paper.picture.is_none());
        let (edge, whole) = if small { (-1. / PLAIN as f32, 1. + 2. / PLAIN as f32) } else { (0., 1.) };
        let picture = look.image.clone().map(|image| {
            img(image)
                .absolute()
                .left(gpui::relative(edge))
                .top(gpui::relative(edge))
                .w(gpui::relative(whole))
                .h(gpui::relative(whole))
                .object_fit(ObjectFit::Fill)
        });
        div().absolute().inset_0().overflow_hidden().bg(look.flat).children(picture)
    };
    let plate = (tint && paper.is_some()).then(|| service_at(&place));
    let wanted = paper.filter(|paper| paper.picture.is_some()).cloned();
    let measure = canvas(
        move |bounds, window, cx| {
            let scale = window.scale_factor();
            let side = |points: gpui::Pixels| (points.as_f32() * scale).round().max(0.) as u32;
            let size = (side(bounds.size.width), side(bounds.size.height));
            let lines = match lines {
                Lines::Tall(points) => Lines::Tall((points as f32 * scale).round() as u32),
                lines => lines,
            };
            let fading = PLACES.with_borrow_mut(|places| {
                let Some(at) = places.get_mut(&place) else { return false };
                (at.size, at.lines) = (size, lines);
                let missing = wanted
                    .filter(|paper| size.0 * size.1 > 0 && made(paper, turn, size, lines, |_| ()).is_none());
                if let Some(paper) = missing.filter(|_| !at.busy) {
                    at.busy = true;
                    make_later(place.clone(), paper, turn, size, lines, window, cx);
                }
                at.was.is_some()
            });
            if fading {
                window.request_animation_frame();
            }
            // Rows of a list are made while it is laid out, after this.
            PLATE.set(plate);
        },
        |_, _, _, _| PLATE.set(None),
    );
    div()
        .absolute()
        .inset_0()
        .overflow_hidden()
        .children(was.as_ref().map(|(old, _)| look(old)))
        .child(look(&now).opacity(was.map_or(1., |(_, shown)| shown.clamp(0., 1.))))
        .child(measure.absolute().size_full())
}

/// msgServiceBg, adjusted to the wallpaper that the messages lie on
pub fn service_bg() -> Hsla {
    PLATE.get().unwrap_or_else(|| c("msgServiceBg"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn papers_are_written_down() {
        let dark = Paper { id: 7, colors: vec![0x1e3557, 0x151a36], angle: 315, ..Paper::default() };
        let own = Paper {
            picture: Some(Picture::File("background-17.jpg".into())),
            blurred: true,
            dim: 40,
            ..Paper::default()
        };
        let lines = Paper { pattern: Some(-40), ..Paper::usual() };
        for paper in [Paper::usual(), dark, own, lines] {
            assert_eq!(Paper::parse(&paper.text()), Some(paper));
        }
        // As versions before the wallpapers of Telegram wrote it
        assert_eq!(Paper::parse("3").unwrap().colors, [0x223a52, 0x15191f]);
        assert!(Paper::parse("background-17.jpg").unwrap().kept().is_some());
        for text in ["", "0", "6", "photo.jpg", "picture:background-../../a.jpg", "picture:background-1.exe"] {
            assert_eq!(Paper::parse(text), None, "{text}");
        }
        for text in ["colors:1,2,3,4,5", "colors:zz", "pattern:50 colors:ffffff", "id:5", "what:1"] {
            assert_eq!(Paper::parse(text), None, "{text}");
        }
    }

    #[test]
    fn every_colour_has_its_corner() {
        let colors = [0xff0000, 0x00ff00, 0x0000ff, 0xffffff];
        let still = fill(&colors, 0, 0);
        // The first point of the phase 0 is (0.8, 1 - 0.1): red at the right of the bottom.
        let [r, g, b] = still.get_pixel(54, 58).0;
        assert!(r > 200. && g < 90. && b < 90., "{r} {g} {b}");
        // A sent message moves the colours half a step, the next one the other half.
        assert_eq!((stand(0), stand(1), stand(2), stand(3)), ((0, 1.), (315, 0.5), (315, 1.), (270, 0.5)));
        assert_ne!(fill(&colors, 0, 1), still);
        assert_eq!(fill(&colors, 0, 16), still);
        // Two colours run from the top to the bottom, or as the angle says.
        let down = fill(&[0x000000, 0xffffff], 0, 0);
        assert!(down.get_pixel(0, 0).0[0] < 5. && down.get_pixel(63, 63).0[0] > 250.);
        assert_eq!(down.get_pixel(0, 30), down.get_pixel(63, 30));
        let left = fill(&[0x000000, 0xffffff], 90, 0);
        assert!(left.get_pixel(63, 0).0[0] < 5. && left.get_pixel(0, 63).0[0] > 250.);
        assert_eq!(fill(&[0x123456], 0, 0).dimensions(), (1, 1));
        // On the screen the edge is there twice, and the grain leaves no bands.
        let night = Paper { colors: vec![0x17212b, 0x0e1621], ..Paper::default() };
        let seen = plain(&night, 0);
        assert_eq!(seen.dimensions(), (PLAIN + 2, PLAIN + 2));
        let row = |y| (1..=PLAIN).map(|x| seen.get_pixel(x, y).0[2]).collect::<Vec<u8>>();
        // Where a row lies between two steps of brightness, it has both.
        let mixed = (1..=PLAIN).filter(|y| row(*y).iter().any(|red| *red != row(*y)[0])).count();
        assert!(mixed > 100, "{mixed}");
        assert!(row(1).iter().all(|red| (0x16..=0x18).contains(red)) && row(PLAIN).iter().all(|red| (0x0d..=0x0f).contains(red)));
        assert!((-0.5..0.5).contains(&grain(7, 9)) && grain(7, 9) != grain(8, 9));
    }

    #[test]
    fn patterns_lie_softly_on_the_colours() {
        // A black line darkens and a white one lightens; neither changes black or white.
        assert!(soft(0.5, 1., false) < 0.5 && soft(0.5, 1., true) > 0.5);
        assert_eq!((soft(0.5, 0., false), soft(0., 1., true), soft(1., 1., false)), (0.5, 0., 1.));
        assert!((soft(0.25, 1., true) - 0.5).abs() < 1e-6);
        let gray = Rgb32FImage::from_pixel(1, 1, Rgb([128.; 3]));
        let lines = GrayImage::from_fn(4, 8, |x, _| Luma([if x == 0 { 255 } else { 0 }]));
        let paper = |pattern| Paper { colors: vec![0x808080], pattern: Some(pattern), ..Paper::default() };
        // Three columns of four around the middle of a place that is ten wide: the lines are at 3 and 7.
        let seen = patterned(&gray, &lines, (10, 8), 0, &paper(50));
        let column = |x| seen.get_pixel(x, 0).0[0] as i32;
        // The grain is less than one step.
        assert!([0, 4, 9].into_iter().all(|x| (column(x) - 128).abs() <= 1));
        assert!((column(3) - 96).abs() <= 1 && (column(7) - 96).abs() <= 1);
        // Below zero only the lines have the colour, and it is that much weaker.
        let dark = patterned(&gray, &lines, (10, 8), 0, &paper(-50));
        assert_eq!((dark.get_pixel(0, 0).0, dark.get_pixel(3, 0).0), ([0, 0, 0, 255], [64, 64, 64, 255]));
        // Dark colours get light lines.
        assert!(Paper { colors: vec![0x101010], pattern: Some(40), ..Paper::default() }.light_lines());
        assert!(!Paper::usual().light_lines());
    }

    #[test]
    fn the_usual_pattern_is_drawn() {
        let svg = SvgRenderer::new(Arc::new(()));
        let lines = mask(PATTERN, &svg).unwrap();
        assert_eq!(lines.dimensions(), (1440, 2960));
        let dark = lines.pixels().filter(|pixel| pixel.0[0] > 128).count();
        assert!(dark > 100_000 && dark < 1440 * 2960 / 2, "{dark}");
        assert!(!only_draws("<svg><image href=\"C:/secret.png\"/></svg>"));
        assert!(!only_draws("<svg><script>1</script></svg>") && only_draws("<svg><g><path d=\"\"/></g></svg>"));
        assert!(mask(b"<svg><text>a</text></svg>", &svg).is_err());
    }

    #[test]
    fn pictures_fill_the_place() {
        let photo = RgbImage::from_fn(4, 2, |x, _| Rgb([x as u8 * 60, 0, 0]));
        let paper = Paper { dim: 50, ..Paper::default() };
        // The middle of a wide picture for a high place, half as light
        let seen = pictured(&photo, (2, 4), &paper);
        assert_eq!(seen.dimensions(), (2, 4));
        assert!(seen.pixels().all(|pixel| pixel.0[2] >= 30 && pixel.0[2] <= 60 && pixel.0[3] == 255));
        let tiled = pictured(&photo, (6, 3), &Paper { tile: true, ..Paper::default() });
        assert_eq!((tiled.get_pixel(5, 2).0[2], tiled.get_pixel(3, 0).0[2]), (60, 180));
        let blue = adjusted(gpui::hsla(0.3, 0.3, 0.4, 0.5), [0, 0, 255]);
        assert!((blue.h - 2. / 3.).abs() < 1e-4 && (blue.s, blue.l, blue.a) == (1., 0.4, 0.5));
    }
}
