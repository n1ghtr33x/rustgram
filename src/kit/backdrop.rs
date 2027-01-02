//! What is behind the messages: the colours, the pattern or the picture of a
//! wallpaper, put together as Telegram Desktop does it (ui/chat/chat_theme.cpp).
//! The wallpaper of all chats is kept by this computer, one for the day and
//! one for the night.

use crate::{app::layout::Layout, kit::theme::c, media::attach};
use anyhow::{Context as _, Result, anyhow, bail};
use futures::channel::oneshot;
use gpui::{
    App, DevicePixels, Div, Hsla, ObjectFit, RenderImage, SharedString, SvgRenderer, SvgSize,
    Window, canvas, div, img, prelude::*, rgb, size,
};
use image::{
    GrayImage, ImageBuffer, ImageReader, Luma, Rgb, Rgb32FImage, RgbImage, Rgba, RgbaImage, imageops,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    fs,
    io::{Cursor, Read as _},
    panic::{AssertUnwindSafe, catch_unwind},
    path::{Path, PathBuf},
    sync::{Arc, LazyLock, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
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
/// kReadBytesLimit and kReadMaxArea: what is read of a picture at all
const HEAVIEST: u64 = 64 * 1024 * 1024;
const LARGEST: u64 = 12_032 * 9_024;
/// kMaxSvgElements and kMaxSvgNesting, and how many shapes that are drawn
/// apart from the rest may lie in each other: the rasterizer takes a picture
/// as large as the pattern for each of them.
const ELEMENTS: usize = 100_000;
const NESTING: usize = 100;
const LAYERS: usize = 8;
/// How many shapes of one pattern may be drawn apart at all, one after
/// another: each of them is such a picture again.
const APART: usize = 256;
/// The words with which an element is drawn apart from the rest
const APARTS: [&str; 3] = ["opacity", "blend", "isolat"];
/// How many stops the gradients of a pattern may have in all
const STOPS: usize = 1000;
/// What a pattern is made of. The usual one has only `svg` and `path`.
const SHAPES: [&str; 16] = [
    "g", "path", "rect", "circle", "ellipse", "line", "polygon", "polyline", "title", "desc", "defs", "style",
    "linearGradient", "radialGradient", "stop", "clipPath",
];
/// The stack of the thread that draws patterns
const STACK: usize = 8 * 1024 * 1024;
/// How much is kept of what was made and of the files that were read, in bytes
const KEPT: usize = 48 * 1024 * 1024;
const READ: usize = 64 * 1024 * 1024;
/// kCacheBackgroundFastTimeout: a place has to keep its size for so long
/// before a wallpaper is made anew for it
const WAIT: Duration = Duration::from_millis(200);
const PREFIX: &str = "background-";
/// The folder of the copies, beside the settings
const HOME: &str = "wallpapers";
const PATTERN: &[u8] = include_bytes!("../../assets/wallpapers/pattern.tgv");

/// The gradients this program had before the wallpapers of Telegram: `chat_background = 1` to `5`.
/// They were made for the night.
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

    /// `chat_background` of the versions before the wallpapers of Telegram: a
    /// picture of the user, or one of five gradients from the upper left
    /// corner, which the day showed as light as they are dark.
    pub fn old(text: &str, night: bool) -> Option<Self> {
        if let Some(picture) = file(text) {
            return Some(Self { picture: Some(picture), ..Self::default() });
        }
        let (from, to) = *OLD.get(text.parse::<usize>().ok()?.checked_sub(1)?)?;
        let seen = |value: u32| {
            let color = Hsla::from(rgb(value));
            let color = if night { color } else { Hsla { l: 1. - color.l * 1.4, ..color } };
            let seen = gpui::Rgba::from(color);
            let [r, g, b] = [seen.r, seen.g, seen.b].map(|part| (part * 255.).round() as u8);
            u32::from_be_bytes([0, r, g, b])
        };
        Some(Self { colors: vec![seen(from), seen(to)], angle: 315, ..Self::default() })
    }

    /// A line of `layout.txt`
    pub fn parse(text: &str) -> Option<Self> {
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

    /// Only the lines of the pattern have the colours, on black. Without the
    /// pattern there is black alone: waitingForNegativePattern.
    fn dark_lines(&self) -> bool {
        self.pattern.is_some_and(|intensity| intensity < 0)
    }

    /// What is seen before the picture is there
    fn flat(&self) -> Hsla {
        match mean(&self.colors) {
            _ if self.dark_lines() => gpui::black(),
            Some([r, g, b]) => rgb(u32::from_be_bytes([0, r, g, b])).into(),
            None => c("chatBg"),
        }
    }
}

/// Only a name that this program gave to a copy of its own is taken:
/// `background-`, the time in digits and the kind of the file.
fn file(name: &str) -> Option<Picture> {
    let time = name.strip_prefix(PREFIX)?;
    let time = [".jpg", ".png", ".tgv"].iter().find_map(|kind| time.strip_suffix(*kind))?;
    (!time.is_empty() && time.bytes().all(|digit| digit.is_ascii_digit())).then(|| Picture::File(name.into()))
}

/// Where the copies of the wallpapers of all chats are kept: a folder of
/// their own beside the settings. Nothing outside of it is ever removed.
pub fn home(layout: &Layout) -> PathBuf {
    layout.folder().join(HOME)
}

/// The name of a file, if it is one of the copies in that folder. Every other
/// file belongs to somebody else and has to be copied.
pub fn copied(home: &Path, file_of: &Path) -> Option<PathBuf> {
    let name = file_of.file_name()?.to_str()?;
    (file_of.parent() == Some(home) && file(name).is_some()).then(|| name.into())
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
    // One that is tried lies over what the settings say.
    if let Some(paper) = crate::kit::theme::own::tried_paper(night) {
        return Some(paper);
    }
    let chosen = layout.backdrop[night as usize].clone().map(|mut paper| {
        if let Some(Picture::File(name)) = &mut paper.picture {
            *name = home(layout).join(&*name);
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

/// GenerateGradient for a square, turned by 45 degrees as PreviewPainter of a
/// photo has it
pub fn gradient(colors: &[u32], side: u32) -> RgbImage {
    // A free gradient stands so after that many messages.
    let small = fill(colors, 45, 14);
    let place = |at: u32| (at as f32 + 0.5) / side as f32;
    RgbImage::from_fn(side, side, |x, y| {
        Rgb(stretched(&small, place(x), place(y)).map(|value| (value + grain(x, y)).round().clamp(0., 255.) as u8))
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
#[derive(Debug)]
enum Loaded {
    Mask(GrayImage),
    Photo(RgbImage),
}

/// A file that was read: whether as a pattern, and whether blurred
type Read = (Picture, bool, bool, Arc<Loaded>);

/// The last files that were read
static LOADED: Mutex<Vec<Read>> = Mutex::new(Vec::new());

fn loaded(picture: &Picture, pattern: bool, blurred: bool) -> Option<Arc<Loaded>> {
    let same = |(other, a, b, _): &&Read| (other, *a, *b) == (picture, pattern, blurred);
    LOADED.lock().unwrap().iter().find(same).map(|found| found.3.clone())
}

fn remember(picture: &Picture, pattern: bool, blurred: bool, new: Loaded) -> Arc<Loaded> {
    let bytes = |read: &Read| match &*read.3 {
        Loaded::Mask(mask) => mask.as_raw().len(),
        Loaded::Photo(photo) => photo.as_raw().len(),
    };
    let new = Arc::new(new);
    let mut kept = LOADED.lock().unwrap();
    kept.push((picture.clone(), pattern, blurred, new.clone()));
    while kept.len() > 1 && kept.iter().map(bytes).sum::<usize>() > READ {
        kept.remove(0);
    }
    new
}

/// A pattern may only draw, and not much. SanitizeSvg of Telegram Desktop
/// lets more through; this leaves what the parser and the rasterizer that
/// GPUI has can bear: no entities of its own, nothing from elsewhere, nothing
/// that is drawn through something else but the shapes that cut it, and
/// neither too many shapes nor too many in each other.
fn only_draws(svg: &str) -> bool {
    let lower = svg.to_ascii_lowercase();
    let refused = ["<!doctype", "<!entity", "<![cdata[", "href"];
    // Only what is in the same file: IsAllowedReference
    let own = |rest: &str| rest.trim_start().trim_start_matches(['"', '\'']).trim_start().starts_with('#');
    if lower.split("url").skip(1).any(|rest| rest.trim_start().strip_prefix('(').is_some_and(|rest| !own(rest))) {
        return false;
    }
    // What the rules of a style may lead to, wherever they stand
    let rules = || lower.split("<style").skip(1).map(|rest| rest.split_once("</style").map_or(rest, |(rules, _)| rules));
    if rules().any(|rules| ["filter", "mask", "clip-path", "@", "\\", "&"].iter().any(|word| rules.contains(word))) {
        return false;
    }
    let ruled = rules().any(|rules| APARTS.iter().any(|word| rules.contains(word)));
    // Of the entities only those of XML itself, and numbers of characters
    let known = |rest: &str| ["amp;", "lt;", "gt;", "quot;", "apos;", "#"].iter().any(|name| rest.starts_with(name));
    if refused.iter().any(|word| lower.contains(word)) || !svg.split('&').skip(1).all(known) {
        return false;
    }
    // Whether each open element is drawn apart from the rest and whether it
    // cuts others, and how many there are
    let (mut open, mut elements, mut apart_all) = (Vec::<(bool, bool)>::new(), 0, 0);
    let (mut stops, mut cutters, mut cuts) = (0, 0, 0);
    let mut rest = svg;
    while let Some(at) = rest.find('<') {
        rest = &rest[at + 1..];
        if let Some(comment) = rest.strip_prefix("!--") {
            rest = comment.split_once("-->").map_or("", |(_, after)| after);
            continue;
        }
        // A tag ends where its quotes are closed.
        let mut quote = None;
        let closes = |(_, ch): &(usize, char)| match quote {
            None if *ch == '>' => true,
            None if matches!(ch, '"' | '\'') => {
                quote = Some(*ch);
                false
            }
            Some(open) if open == *ch => {
                quote = None;
                false
            }
            _ => false,
        };
        let Some((end, _)) = rest.char_indices().find(closes) else { return false };
        let tag = &rest[..end];
        rest = &rest[end + 1..];
        if tag.starts_with("?xml") && tag.ends_with('?') {
            continue;
        }
        if tag.starts_with('/') {
            if open.pop().is_none() {
                return false;
            }
            continue;
        }
        let name = tag.split(|ch: char| ch.is_whitespace() || ch == '/').next().unwrap_or_default();
        let words = tag.to_ascii_lowercase();
        let through = ["filter", "mask", "&"].iter().any(|word| words.contains(word));
        let (cut, cutter) = (words.contains("clip-path"), open.iter().any(|(_, cutter)| *cutter));
        // A drawing inside a drawing is cut to its frame, which is a mask as well.
        let fits = if name == "svg" { open.is_empty() } else { SHAPES.contains(&name) };
        let apart = ruled || cut || APARTS.iter().any(|word| words.contains(word));
        let layers = open.iter().filter(|(apart, _)| *apart).count() + apart as usize;
        elements += 1;
        apart_all += apart as usize;
        stops += (name == "stop") as usize;
        cutters += cutter as usize;
        cuts += cut as usize;
        let many = elements > ELEMENTS || apart_all > APART || open.len() >= NESTING || layers > LAYERS;
        // What cuts is not cut itself: each step of that takes many times longer.
        if !fits || through || many || cut && (cutter || name == "clipPath") || stops > STOPS {
            return false;
        }
        if !tag.ends_with('/') {
            open.push((apart, name == "clipPath"));
        }
    }
    // The shapes that cut are drawn anew for each that they cut.
    cutters * cuts <= ELEMENTS
}

/// How opaque the lines of a pattern are, once `only_draws` has let it through
fn drawn(text: &[u8], svg: &SvgRenderer) -> Result<GrayImage> {
    let parsed = svg.parse_svg(text).context("the pattern")?;
    let width = SvgSize::Size(size(DevicePixels(PATTERN_WIDTH), DevicePixels(0)));
    let drawn = svg.render_parsed(&parsed, width).context("the pattern")?;
    let (side, pixels) = (drawn.size(0), drawn.as_bytes(0).context("no pattern")?);
    let (w, h) = (side.width.0 as u32, side.height.0 as u32);
    Ok(GrayImage::from_fn(w, h, |x, y| Luma([pixels[((y * w + x) * 4 + 3) as usize]])))
}

/// A pattern to draw, and where to tell about it. Its file is read by the
/// thread that draws, so that those that wait hold nothing of it.
type Job = (Picture, SvgRenderer, oneshot::Sender<Result<Arc<Loaded>>>);

/// Patterns are drawn one after another by a thread of their own. Its stack is
/// deep enough for every drawing that `only_draws` lets through, whatever
/// the thread that asks has, and a drawing that takes long keeps nothing else
/// waiting.
static PATTERNS: LazyLock<mpsc::Sender<Job>> = LazyLock::new(|| {
    let (jobs, taken) = mpsc::channel::<Job>();
    let work = move || {
        for (picture, svg, reply) in taken {
            // Somebody else may have asked for the same in the meantime.
            let made = loaded(&picture, true, false).map_or_else(
                || {
                    let lines = catch_unwind(AssertUnwindSafe(|| pattern_lines(&picture, &svg)));
                    let lines = lines.unwrap_or_else(|_| Err(anyhow!("the pattern cannot be drawn")))?;
                    Ok(remember(&picture, true, false, Loaded::Mask(middle(lines))))
                },
                Ok,
            );
            let _ = reply.send(made);
        }
    };
    // Without the thread nothing takes the patterns, and each is refused.
    let _ = thread::Builder::new().name("patterns".into()).stack_size(STACK).spawn(work);
    jobs
});

/// PreprocessBackgroundImage: no side is more than forty times the other, the
/// middle is what stays.
fn middle<P: image::Pixel + 'static>(picture: ImageBuffer<P, Vec<P::Subpixel>>) -> ImageBuffer<P, Vec<P::Subpixel>> {
    let (w, h) = picture.dimensions();
    let (kw, kh) = (w.min(h.saturating_mul(40)), h.min(w.saturating_mul(40)));
    if (kw, kh) == (w, h) {
        return picture;
    }
    imageops::crop_imm(&picture, (w - kw) / 2, (h - kh) / 2, kw, kh).to_image()
}

/// The bytes of a file, unless it is too heavy to be read at all: kReadBytesLimit
pub fn file_bytes(path: &Path) -> Result<Vec<u8>> {
    let heavy = fs::metadata(path).with_context(|| path.display().to_string())?.len() > HEAVIEST;
    anyhow::ensure!(!heavy, "{} is too large", path.display());
    Ok(fs::read(path)?)
}

/// Refuses a picture that is too large for the memory, by what its beginning
/// says and before anything of it is decoded: kReadMaxArea.
pub fn fits(bytes: &[u8]) -> Result<()> {
    let (w, h) = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_dimensions()?;
    anyhow::ensure!(w as u64 * h as u64 <= LARGEST, "the picture is too large: {w}x{h}");
    Ok(())
}

/// What the file of a pattern holds: a drawing that only draws, or, in older
/// patterns, a picture of the lines
enum Pattern {
    Drawing(Vec<u8>),
    Lines(GrayImage),
}

/// ReadGzipSvg: the file of a pattern, unpacked and looked through
fn read_pattern(bytes: &[u8]) -> Result<Pattern> {
    let mut unpacked = Vec::new();
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes).take(UNPACKED + 1).read_to_end(&mut unpacked)?;
        anyhow::ensure!(unpacked.len() as u64 <= UNPACKED, "the pattern is too large");
        &unpacked[..]
    } else {
        bytes
    };
    let Ok(text) = std::str::from_utf8(bytes) else {
        fits(bytes)?;
        let picture = image::load_from_memory(bytes)?;
        let clear = picture.color().has_alpha();
        // Only what is larger is made smaller: `thumbnail` would enlarge the small ones.
        let large = picture.width() > LONGEST || picture.height() > LONGEST;
        let picture = if large { picture.thumbnail(LONGEST, LONGEST) } else { picture }.into_rgba8();
        return Ok(Pattern::Lines(GrayImage::from_fn(picture.width(), picture.height(), |x, y| {
            let [r, g, b, a] = picture.get_pixel(x, y).0;
            Luma([if clear { a } else { 255 - ((r as u16 + g as u16 + b as u16) / 3) as u8 }])
        })));
    };
    anyhow::ensure!(only_draws(text), "the pattern does more than draw");
    Ok(Pattern::Drawing(bytes.to_vec()))
}

/// How opaque the lines of a pattern are: its file is read, looked through and drawn.
fn pattern_lines(picture: &Picture, svg: &SvgRenderer) -> Result<GrayImage> {
    let read;
    let bytes = match picture {
        Picture::Usual => PATTERN,
        Picture::File(path) => {
            read = file_bytes(path)?;
            &read[..]
        }
    };
    match read_pattern(bytes)? {
        Pattern::Lines(lines) => Ok(lines),
        Pattern::Drawing(text) => drawn(&text, svg),
    }
}

async fn load(picture: &Picture, pattern: bool, blurred: bool, svg: &SvgRenderer) -> Result<Arc<Loaded>> {
    if let Some(found) = loaded(picture, pattern, blurred) {
        return Ok(found);
    }
    if pattern {
        let (reply, made) = oneshot::channel();
        let sent = PATTERNS.send((picture.clone(), svg.clone(), reply));
        sent.ok().context("nothing draws patterns")?;
        return made.await.context("the pattern was not drawn")?;
    }
    let Picture::File(path) = picture else { bail!("the usual pattern is no picture") };
    let bytes = file_bytes(path)?;
    fits(&bytes)?;
    let side = |w: u32, h: u32| (w.min(LONGEST), h.min(LONGEST));
    let photo = middle(attach::upright(bytes, side)?);
    let photo = Loaded::Photo(if blurred { blur(photo) } else { photo });
    Ok(remember(picture, false, blurred, photo))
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
async fn compose(paper: &Paper, turn: u32, (w, h): (u32, u32), lines: Lines, svg: &SvgRenderer) -> Result<(RgbaImage, Option<Color>)> {
    let Some(picture) = &paper.picture else { bail!("no picture") };
    match &*load(picture, paper.pattern.is_some(), paper.blurred && paper.pattern.is_none(), svg).await? {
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

/// ChatBackground::createCurrentImage: the wallpaper as one picture, for a theme
/// that goes to others. Without a wallpaper it has the colour of the chats.
pub async fn whole(paper: Option<Paper>, chats: u32, svg: SvgRenderer) -> Result<image::RgbImage> {
    /// As large as most screens
    const SIZE: (u32, u32) = (1920, 1440);
    let paper = paper.unwrap_or_else(|| Paper { colors: vec![chats], ..Paper::default() });
    let seen = match (&paper.picture, &paper.colors[..]) {
        (Some(_), _) => compose(&paper, 0, SIZE, Lines::High, &svg).await?.0,
        (None, [_, _, ..]) => {
            let small = plain(&paper, 0);
            let small = imageops::crop_imm(&small, 1, 1, PLAIN, PLAIN).to_image();
            imageops::resize(&small, SIZE.1, SIZE.1, imageops::FilterType::Triangle)
        }
        (None, one) => {
            let [r, g, b] = color(one.first().copied().unwrap_or(chats));
            RgbaImage::from_pixel(512, 512, Rgba([b, g, r, 255]))
        }
    };
    Ok(image::RgbImage::from_fn(seen.width(), seen.height(), |x, y| {
        let [b, g, r, _] = seen.get_pixel(x, y).0;
        image::Rgb([r, g, b])
    }))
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
    /// The picture is one of colours alone, with an edge to hide: `plain`
    small: bool,
    /// The size and the pattern that the picture was made for
    fit: ((u32, u32), Lines),
}

#[derive(Default)]
struct Place {
    chat: i64,
    now: Option<Look>,
    /// What `now` appears over, and since when
    was: Option<(Look, Instant)>,
    /// In the points of the screen, as the last frame laid it out, and when that changed
    size: (u32, u32),
    resized: Option<Instant>,
    lines: Lines,
    /// A picture is being made, and the size is waited for to stay
    busy: bool,
    waits: bool,
    /// Service messages over it take its colour
    tint: bool,
    drawn: Option<Instant>,
}

thread_local! {
    static MADE: RefCell<Vec<Made>> = const { RefCell::new(Vec::new()) };
    static PLACES: RefCell<HashMap<SharedString, Place>> = RefCell::new(HashMap::new());
    /// The colour of service messages over the wallpaper that is being laid out
    static PLATE: Cell<Option<Hsla>> = const { Cell::new(None) };
}

fn made<R>(paper: &Paper, turn: u32, size: (u32, u32), lines: Lines, read: impl FnOnce(&Made) -> R) -> Option<R> {
    let same = |made: &&Made| (made.turn, made.size, made.lines) == (turn, size, lines) && made.paper == *paper;
    MADE.with_borrow(|made| made.iter().find(same).map(read))
}

/// A place keeps what it shows, so the oldest of the others can go.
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
        // Colours alone, if there are several and no pattern is waited for in the dark
        let colours = |paper: &Paper| {
            let alone = Paper { picture: None, pattern: None, ..paper.clone() };
            (paper.colors.len() > 1 && !paper.dark_lines()).then(|| made_now(&alone, turn)).flatten()
        };
        let fit = (self.size, self.lines);
        let (image, small, failed) = match paper {
            Some(paper) if sized => match made(paper, turn, self.size, self.lines, |made| made.image.clone()) {
                Some(Some(image)) => (Some(image), false, false),
                // What cannot be made leaves its colours.
                Some(None) => (colours(paper), true, true),
                None => (None, false, false),
            },
            Some(paper) => (colours(paper), true, false),
            None => (None, false, false),
        };
        let flat = paper.map_or_else(|| c("chatBg"), Paper::flat);
        let new = Look { paper: paper.cloned(), turn, flat, image, small, fit };
        let here = self.chat == chat;
        (self.chat, self.drawn) = (chat, Some(Instant::now()));
        match &mut self.now {
            Some(old) if here && old.paper == new.paper && old.turn == turn && old.flat == flat => {
                // The same in another size takes its place at once.
                if new.image.is_some() && old.image != new.image {
                    if old.image.is_none() {
                        self.was = Some((old.clone(), Instant::now()));
                    }
                    (old.image, old.small, old.fit) = (new.image, new.small, new.fit);
                }
            }
            // The old one stays until the new one is made: rotateComplexGradientBackground.
            Some(old) if here && sized && !failed && new.image.is_none() && old.image.is_some() => {}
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

    /// Whether the picture that is shown is the one for this wallpaper in this size
    fn shows(&self, paper: &Paper, turn: u32) -> bool {
        self.now.as_ref().is_some_and(|look| {
            let same = look.paper.as_ref() == Some(paper) && look.turn == turn;
            same && look.image.is_some() && !look.small && look.fit == (self.size, self.lines)
        })
    }
}

/// Makes a wallpaper with a picture for a place, on another thread.
fn make_later(place: SharedString, paper: Paper, turn: u32, size: (u32, u32), lines: Lines, window: &Window, cx: &mut App) {
    let (svg, handle) = (cx.svg_renderer(), window.window_handle());
    let work = cx.background_executor().spawn({
        let paper = paper.clone();
        async move { compose(&paper, turn, size, lines, &svg).await }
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
                // What was not drawn for a minute, such as a closed gallery, is forgotten.
                let old = |place: &Place| place.drawn.is_some_and(|at| at.elapsed() > Duration::from_secs(60));
                places.retain(|_, place| place.busy || !old(place));
            });
            let _ = handle.update(cx, |_, window, _| window.refresh());
        });
    })
    .detach();
}

/// Draws the window again when a place may have kept its size for long enough.
fn look_later(place: SharedString, window: &Window, cx: &mut App) {
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        cx.background_executor().timer(WAIT).await;
        cx.update(|cx| {
            PLACES.with_borrow_mut(|places| {
                if let Some(place) = places.get_mut(&place) {
                    place.waits = false;
                }
            });
            let _ = handle.update(cx, |_, window, _| window.refresh());
        });
    })
    .detach();
}

/// The colour of service messages over what a place shows: msgServiceBg with
/// the hue of the wallpaper, or as the theme has it where the wallpaper is
/// the theme's own or there is none
pub fn service_at(place: &str) -> Hsla {
    let mean = PLACES.with_borrow(|places| {
        let place = places.get(place).filter(|place| place.tint)?;
        let (paper, turn) = place.now.as_ref().and_then(|look| Some((look.paper.as_ref()?, look.turn)))?;
        mean(&paper.colors).or_else(|| made(paper, turn, place.size, place.lines, |made| made.mean).flatten())
    });
    mean.map_or_else(|| c("msgServiceBg"), |mean| adjusted(c("msgServiceBg"), mean))
}

/// Fills what it is put into with a wallpaper, or with `chatBg` without one,
/// under everything that comes after it. `place` names where that is: what
/// changes there while `chat` stays appears over the old look in 200 ms. With
/// `tint` service messages over it take its colour: `service_at` tells it,
/// and `service_bg` while what comes after is laid out.
pub fn layer(place: impl Into<SharedString>, chat: i64, paper: Option<&Paper>, turn: u32, tint: bool, lines: Lines) -> Div {
    let place: SharedString = place.into();
    // Only free gradients turn, and after sixteen messages they are where they were.
    let turn = if paper.is_some_and(|paper| paper.colors.len() > 2) { turn % 16 } else { 0 };
    let (now, was) = PLACES.with_borrow_mut(|places| {
        let at = places.entry(place.clone()).or_default();
        at.tint = tint && paper.is_some();
        at.show(chat, paper, turn)
    });
    let look = |look: &Look| {
        let (edge, whole) = if look.small { (-1. / PLAIN as f32, 1. + 2. / PLAIN as f32) } else { (0., 1.) };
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
                // The first size is no change of it.
                if at.size != size && at.size != (0, 0) {
                    at.resized = Some(Instant::now());
                }
                (at.size, at.lines) = (size, lines);
                let missing = wanted.filter(|paper| {
                    size.0 * size.1 > 0 && !at.shows(paper, turn) && made(paper, turn, size, lines, |_| ()).is_none()
                });
                // While the window is stretched the old picture is stretched with it.
                let settled = at.resized.is_none_or(|at| at.elapsed() >= WAIT);
                match missing {
                    Some(paper) if !at.busy && settled => {
                        at.busy = true;
                        make_later(place.clone(), paper, turn, size, lines, window, cx);
                    }
                    Some(_) if !at.busy && !at.waits => {
                        at.waits = true;
                        look_later(place.clone(), window, cx);
                    }
                    _ => {}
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

/// Removes the copies of wallpapers that the settings no longer name, in the
/// folder of the copies and nowhere else. Before there was that folder the
/// copies lay beside the settings: those that the settings name move in, and
/// everything else beside the settings stays as it is.
pub fn tidy(folder: &Path, kept: &[Option<Paper>; 2]) {
    let home = folder.join(HOME);
    let names: Vec<&PathBuf> = kept.iter().flatten().filter_map(Paper::kept).collect();
    for name in &names {
        let (old, new) = (folder.join(name), home.join(name));
        if !new.exists() && old.is_file() {
            let moved = fs::create_dir_all(&home)
                .and_then(|_| fs::rename(&old, &new).or_else(|_| fs::copy(&old, &new).map(drop)));
            if let Err(error) = moved {
                eprintln!("wallpaper: {error}");
            }
        }
    }
    for entry in fs::read_dir(home).into_iter().flatten().flatten() {
        let name = entry.file_name();
        let ours = name.to_str().is_some_and(|name| file(name).is_some());
        if ours && !names.iter().any(|kept| kept.as_os_str() == name.as_os_str()) {
            let _ = fs::remove_file(entry.path());
        }
    }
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
        // As versions before the wallpapers of Telegram wrote it: dark for the
        // night and light for the day, from the upper left corner
        let night = Paper::old("3", true).unwrap();
        assert_eq!((night.colors.clone(), night.angle), (vec![0x223a52, 0x15191f], 315));
        let day = Paper::old("3", false).unwrap().colors.iter().map(|value| Hsla::from(rgb(*value)).l).collect::<Vec<f32>>();
        assert!(day.iter().all(|light| *light > 0.6) && day[0] < day[1], "{day:?}");
        assert!(Paper::old("background-17.jpg", false).unwrap().kept().is_some());
        for text in ["", "0", "6", "photo.jpg", "background-../../a.jpg", "background-1.exe"] {
            assert_eq!(Paper::old(text, true), None, "{text}");
        }
        for text in ["", "3", "background-17.jpg", "picture:background-../../a.jpg", "picture:background-1.exe"] {
            assert_eq!(Paper::parse(text), None, "{text}");
        }
        // A file of the user may be called alike, but not with the time in digits alone.
        for name in ["background-family.jpg", "background-.jpg", "background-17.jpg.exe", "background-1a.png"] {
            assert_eq!((Paper::old(name, true), Paper::parse(&format!("picture:{name}"))), (None, None), "{name}");
        }
        // Only a copy in the folder of the copies needs no other copy.
        let home = Path::new("settings").join(HOME);
        assert_eq!(copied(&home, &home.join("background-17.jpg")), Some("background-17.jpg".into()));
        for other in [home.join("background-family.jpg"), home.join("deeper").join("background-17.jpg"), "settings/background-17.jpg".into()] {
            assert_eq!(copied(&home, &other), None, "{}", other.display());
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

    fn packed(text: &str) -> Vec<u8> {
        let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::Write::write_all(&mut packer, text.as_bytes()).unwrap();
        packer.finish().unwrap()
    }

    #[test]
    fn the_usual_pattern_is_drawn() {
        let svg = SvgRenderer::new(Arc::new(()));
        // By the thread for patterns, as the program does it
        let usual = futures::executor::block_on(load(&Picture::Usual, true, false, &svg)).unwrap();
        let Loaded::Mask(lines) = &*usual else { panic!("no lines") };
        assert_eq!(lines.dimensions(), (1440, 2960));
        let dark = lines.pixels().filter(|pixel| pixel.0[0] > 128).count();
        assert!(dark > 100_000 && dark < 1440 * 2960 / 2, "{dark}");
        // What is written like a drawing is one: `&amp;`, a comment, shapes in a group
        let fine = "<?xml version=\"1.0\"?><!-- <g><g> --><svg xmlns=\"http://www.w3.org/2000/svg\" width=\"4\" height=\"8\"><title>a &amp; b &#33;</title>\
                    <g opacity=\".5\"><path fill-rule=\"evenodd\" clip-rule=\"evenodd\" d=\"M0 0h4v4z\"/></g></svg>";
        let Pattern::Drawing(text) = read_pattern(&packed(fine)).unwrap() else { panic!("no drawing") };
        assert_eq!(drawn(&text, &svg).unwrap().dimensions(), (1440, 2880));
    }

    #[test]
    fn a_pattern_that_does_more_than_draw_is_refused() {
        let svg = |inside: &str| format!("<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"1440\" height=\"2960\">{inside}</svg>");
        let nested = |deep: usize, open: &str| svg(&format!("{}<path d=\"M0 0h9v9z\"/>{}", open.repeat(deep), "</g>".repeat(deep)));
        let refused = |text: &str| read_pattern(&packed(text)).is_err();
        // Groups in each other use up the stack of the thread that draws: a
        // thousand of them ended the program. A shape may lie in ninety-nine others.
        assert!(refused(&nested(1000, "<g>")) && refused(&nested(NESTING - 1, "<g>")));
        assert!(!refused(&nested(NESTING - 2, "<g>")));
        // Each group that is drawn apart takes a picture as large as the pattern.
        assert!(refused(&nested(LAYERS + 1, "<g opacity=\".9\">")) && !refused(&nested(LAYERS, "<g opacity=\".9\">")));
        assert!(refused(&svg("<svg><path d=\"M0 0h9v9z\"/></svg>")));
        // And so does each that comes after another: thousands of them keep the thread busy for minutes.
        let apart = |many: usize| svg(&"<g opacity=\".9\"><path d=\"M0 0h1440v2960z\"/></g>".repeat(many));
        assert!(refused(&apart(APART + 1)) && !refused(&apart(APART)));
        // An entity of its own makes a small file large in the memory.
        let entity = format!("<!DOCTYPE svg [<!ENTITY a \"{}\">]>{}", "x".repeat(1000), svg(&format!("<title>{}</title>", "&a;".repeat(1000))));
        assert!(refused(&entity) && refused(&svg("<title>&a;</title>")));
        // Shapes that are cut by shapes that are cut by shapes take seconds for each step.
        let mut cut = String::from("<defs><clipPath id=\"c0\"><rect width=\"1440\" height=\"2960\"/></clipPath>");
        for step in 1..=8 {
            let shape = format!("<rect width=\"1440\" height=\"2960\" clip-path=\"url(#c{})\"/>", step - 1);
            cut += &format!("<clipPath id=\"c{step}\">{}</clipPath>", shape.repeat(4));
        }
        assert!(refused(&svg(&(cut + "</defs><rect width=\"1440\" height=\"2960\" clip-path=\"url(#c8)\"/>"))));
        let stops = format!("<linearGradient id=\"a\">{}</linearGradient>", "<stop offset=\"1\"/>".repeat(50_000));
        assert!(refused(&svg(&(stops + "<rect width=\"9\" height=\"9\" fill=\"url(#a)\"/>"))));
        // Neither another file nor anything that is drawn through something else
        for inside in [
            "<image href=\"C:/secret.png\"/>",
            "<script>1</script>",
            "<text>a</text>",
            "<style>path{mask:url(#a)}</style>",
            "<style>path{clip-path:url(#a)}</style>",
            "<style>path{fill:url(a.svg#a)}</style>",
            "<style>path{o\\70 acity:.5}</style>",
            "<path style=\"&#111;pacity:.5\" d=\"M0 0h9v9z\"/>",
            "<path filter=\"blur(40px)\" d=\"M0 0h9v9z\"/>",
            "<path style=\"mask:none\" d=\"M0 0h9v9z\"/>",
            "<path fill=\"URL (https://example.com/#a)\" d=\"M0 0h9v9z\"/>",
            "<![CDATA[<g>]]>",
            "</g>",
        ] {
            assert!(refused(&svg(inside)), "{inside}");
        }
        assert!(refused(&"<path/>".repeat(ELEMENTS + 1)));
        // Rules, gradients and shapes that cut are drawn as any other shape.
        let gradient = "<defs><style>.a{fill:url(#b);stroke:none}</style><linearGradient id=\"b\"><stop offset=\"0\"/><stop offset=\"1\"/>\
            </linearGradient><clipPath id=\"c\"><rect width=\"720\" height=\"2960\"/></clipPath></defs>";
        let shape = "<g clip-path=\"url(#c)\"><rect class=\"a\" width=\"1440\" height=\"2960\"/></g>";
        let fine = svg(&format!("{gradient}{shape}"));
        // A rule may set every shape apart, so few of them are let through.
        let ruled = |many: usize| svg(&format!("<style>path{{opacity:.5}}</style>{}", "<path d=\"M0 0h9v9z\"/>".repeat(many)));
        assert!(!refused(&ruled(9)) && refused(&ruled(APART)));
        // The whole way: the file is refused, and nothing ends.
        let dir = std::env::temp_dir().join(format!("rustgram-pattern-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("background-1.tgv");
        fs::write(&file, packed(&nested(1000, "<g>"))).unwrap();
        let renderer = SvgRenderer::new(Arc::new(()));
        let loaded = futures::executor::block_on(load(&Picture::File(file), true, false, &renderer));
        assert!(loaded.unwrap_err().to_string().contains("more than draw"));
        // The deepest that is let through is drawn, by the thread with the stack for it.
        let deep = dir.join("background-2.tgv");
        fs::write(&deep, packed(&nested(NESTING - 2, "<g>"))).unwrap();
        let loaded = futures::executor::block_on(load(&Picture::File(deep), true, false, &renderer)).unwrap();
        assert!(matches!(&*loaded, Loaded::Mask(lines) if lines.dimensions() == (1440, 2960)));
        let cut = dir.join("background-3.tgv");
        fs::write(&cut, packed(&fine)).unwrap();
        let loaded = futures::executor::block_on(load(&Picture::File(cut), true, false, &renderer)).unwrap();
        let Loaded::Mask(lines) = &*loaded else { panic!() };
        assert_eq!([700, 740].map(|x| lines.get_pixel(x, 9).0[0]), [255, 0]);
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_picture_too_large_for_the_memory_is_refused() {
        // The beginning of a picture of 60000 by 60000 points, which is all that is read of it
        let mut huge = b"BM".to_vec();
        huge.extend([0u32, 0, 54, 40].iter().flat_map(|number| number.to_le_bytes()));
        huge.extend([60_000i32, 60_000].iter().flat_map(|number| number.to_le_bytes()));
        huge.extend([1u16, 24].iter().flat_map(|number| number.to_le_bytes()));
        huge.extend([0u32; 6].iter().flat_map(|number| number.to_le_bytes()));
        assert!(fits(&huge).unwrap_err().to_string().contains("too large"));
        // As a wallpaper and as an older pattern
        let dir = std::env::temp_dir().join(format!("rustgram-huge-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = Picture::File(dir.join("background-1.jpg"));
        fs::write(dir.join("background-1.jpg"), &huge).unwrap();
        let svg = SvgRenderer::new(Arc::new(()));
        for pattern in [false, true] {
            let loaded = futures::executor::block_on(load(&file, pattern, false, &svg));
            assert!(loaded.unwrap_err().to_string().contains("too large"), "{pattern}");
        }
        fs::remove_dir_all(&dir).unwrap();
        let mut small = Vec::new();
        RgbImage::new(40, 30).write_to(&mut Cursor::new(&mut small), image::ImageFormat::Png).unwrap();
        assert!(fits(&small).is_ok());
        // A small picture of a pattern stays as small as it is.
        assert!(matches!(read_pattern(&small).unwrap(), Pattern::Lines(lines) if lines.dimensions() == (40, 30)));
        // No side is more than forty times the other.
        assert_eq!(middle(GrayImage::new(2, 400)).dimensions(), (2, 80));
        assert_eq!(middle(RgbImage::new(500, 3)).dimensions(), (120, 3));
        assert_eq!(middle(GrayImage::new(30, 40)).dimensions(), (30, 40));
    }

    #[test]
    fn a_place_shows_what_is_made() {
        let two = Paper { colors: vec![0x112233, 0x445566], ..Paper::default() };
        let free = Paper { colors: vec![1, 2, 3], ..Paper::default() };
        let mut place = Place::default();
        // The first look is there at once, and so is that of another chat.
        let (now, was) = place.show(1, Some(&two), 0);
        assert!(now.image.is_some() && now.small && was.is_none());
        assert!(place.show(2, Some(&free), 0).1.is_none());
        // In the same chat another wallpaper and a turn appear over the old look.
        let (now, was) = place.show(2, Some(&two), 0);
        assert!(now.paper.as_ref() == Some(&two) && was.is_some_and(|(old, shown)| old.paper.as_ref() == Some(&free) && shown < 1.));
        place.show(2, Some(&free), 0);
        place.was = None;
        assert!(place.show(2, Some(&free), 1).1.is_some_and(|(old, _)| old.turn == 0));
        // A picture that is not made yet leaves the old look. One that cannot be made does not.
        let photo = Paper { picture: Some(Picture::File("nowhere.jpg".into())), ..Paper::default() };
        place.was = None;
        let (now, was) = place.show(2, Some(&photo), 0);
        assert!(now.paper.as_ref() == Some(&free) && was.is_none() && !place.shows(&photo, 0));
        keep(Made { paper: photo.clone(), turn: 0, size: place.size, lines: place.lines, image: None, mean: None });
        let (now, was) = place.show(2, Some(&photo), 0);
        assert!(now.paper.as_ref() == Some(&photo) && now.image.is_none() && was.is_some());
        // Lines on black wait in the dark; a pattern that cannot be drawn leaves its colours.
        let dark = Paper { pattern: Some(-40), picture: None, ..Paper::usual() };
        let (now, _) = Place::default().show(1, Some(&dark), 0);
        assert!(now.image.is_none() && now.flat == gpui::black());
        let broken = Paper { picture: Some(Picture::File("nowhere.tgv".into())), ..Paper::usual() };
        keep(Made { paper: broken.clone(), turn: 0, size: (0, 0), lines: Lines::High, image: None, mean: None });
        let (now, _) = Place::default().show(1, Some(&broken), 0);
        assert!(now.image.is_some() && now.small);
        // The oldest go when a new one needs their room.
        keep(Made { paper: two, turn: 0, size: (4096, 4096), lines: Lines::High, image: None, mean: None });
        assert_eq!(MADE.with_borrow(|made| made.len()), 1);
    }

    #[test]
    fn copies_that_nobody_names_are_removed() {
        let dir = std::env::temp_dir().join(format!("rustgram-tidy-{}", std::process::id()));
        let home = dir.join(HOME);
        fs::create_dir_all(&home).unwrap();
        // Beside the settings are files of the user and copies of older versions,
        let beside = ["background-1.jpg", "background-2.jpg", "background-family.jpg", "photo.jpg"];
        beside.iter().for_each(|name| fs::write(dir.join(name), b"a").unwrap());
        // and in the folder of the copies there may be something else too.
        let inside = ["background-3.tgv", "background-4.jpg", "background-family.jpg", "notes.txt"];
        inside.iter().for_each(|name| fs::write(home.join(name), b"a").unwrap());
        let named = |name: &str| Some(Paper { picture: Some(Picture::File(name.into())), ..Paper::default() });
        tidy(&dir, &[named("background-1.jpg"), named("background-4.jpg")]);
        let left = |folder: &Path, names: &[&'static str]| {
            names.iter().filter(|name| folder.join(name).exists()).copied().collect::<Vec<_>>()
        };
        // The copy that the settings name has moved in; nothing else beside them is touched.
        assert_eq!(left(&dir, &beside), ["background-2.jpg", "background-family.jpg", "photo.jpg"]);
        assert!(home.join("background-1.jpg").exists());
        // Of the folder only the copy that nobody names is gone.
        assert_eq!(left(&home, &inside), ["background-4.jpg", "background-family.jpg", "notes.txt"]);
        // Without that folder nothing happens.
        fs::remove_dir_all(&home).unwrap();
        tidy(&dir, &[None, None]);
        assert_eq!(left(&dir, &beside), ["background-2.jpg", "background-family.jpg", "photo.jpg"]);
        fs::remove_dir_all(&dir).unwrap();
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
