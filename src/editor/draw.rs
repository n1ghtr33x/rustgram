//! Draws what the scene holds, for the window and for the picture that is sent.
//! Both come from the same drawing: the items are written as SVG, and GPUI
//! has a painter for that. It runs outside of the thread of the window.

use super::{
    enhance::enhance,
    frame::{Pt, Rect, Turn},
    scene::{Body, Edits, Face, Item, Line, Seg, Shape, Text, Thing, Tool, curve},
    words::{self, Laid, Row, Run},
};
use crate::kit::emoji;
use anyhow::{Context, Result};
use base64::Engine;
use gpui::{AssetSource, DevicePixels, SharedString, SvgRenderer, SvgSize, SvgTextFont, size};
use image::{ImageBuffer, Pixel, Rgb, RgbImage, Rgba, RgbaImage, imageops};
use std::{
    borrow::Cow,
    fmt::Write,
    io::Cursor,
    sync::{Arc, OnceLock},
};

/// The bundled fonts for the painter. It asks for two files of its own by
/// name, and gets the fonts of the words on a photo in their place.
struct Fonts;

impl AssetSource for Fonts {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        let font: &[u8] = match path.rsplit('/').next() {
            Some("IBMPlexSans-Regular.ttf") => include_bytes!("../../assets/fonts/OpenSans-SemiBold.ttf"),
            Some("Lilex-Regular.ttf") => include_bytes!("../../assets/fonts/OpenSans-SemiBoldItalic.ttf"),
            _ => return Ok(None),
        };
        Ok(Some(Cow::Borrowed(font)))
    }

    fn list(&self, _: &str) -> gpui::Result<Vec<SharedString>> {
        Ok(Vec::new())
    }
}

fn painter() -> &'static SvgRenderer {
    static PAINTER: OnceLock<SvgRenderer> = OnceLock::new();
    PAINTER.get_or_init(|| SvgRenderer::new(Arc::new(Fonts)))
}

/// How wide words are in a font of one point. The first call reads the fonts
/// of Windows, so the editor makes it in the background when it opens.
pub fn wide(words: &str, face: Face) -> f32 {
    let font = SvgTextFont { family: face.family(), size: 100., weight: "600", style: face.style() };
    painter().measure_text_width(words, &font).unwrap_or(0.) / 100.
}

pub fn lay(text: &Text) -> Laid {
    words::lay(text, &wide)
}

/// DominantCanvasBackground: the colours at the top and at the bottom of a
/// canvas that is larger than its photo
pub fn dominant(photo: &RgbImage) -> [[f32; 3]; 2] {
    // kSampleSide: the mean of what one point of a small copy covers
    let (w, h) = photo.dimensions();
    let near = w.max(h) / 480;
    [0.1, 0.9].map(|part| {
        let (x, y) = (w / 2, ((h as f32 * part) as u32).min(h - 1));
        let (mut sum, mut count) = ([0f32; 3], 0.);
        for y in y.saturating_sub(near)..=(y + near).min(h - 1) {
            for x in x.saturating_sub(near)..=(x + near).min(w - 1) {
                let point = photo.get_pixel(x, y).0;
                sum.iter_mut().zip(point).for_each(|(sum, part)| *sum += part as f32);
                count += 1.;
            }
        }
        adapted(sum.map(|sum| sum / count / 255.))
    })
}

/// AdaptColor: a little darker, and neither pale nor glaring
fn adapted(color: [f32; 3]) -> [f32; 3] {
    let value = color.iter().copied().fold(0., f32::max);
    let least = color.iter().copied().fold(1., f32::min);
    let saturation = if value > 0. { (value - least) / value } else { 0. };
    let new_value = (value - 0.05).clamp(0.15, 0.85);
    let new_saturation = match saturation {
        s if s > 0.1 && s <= 0.5 => s + 0.2,
        s if s > 0.8 && s <= 0.95 => s - 0.4,
        s => s,
    };
    color.map(|part| {
        // How far the part is from the largest one, as a share of the saturation
        let far = if saturation > 0. { (value - part) / value / saturation } else { 0. };
        new_value * (1. - far * new_saturation) * 255.
    })
}

fn hex(color: u32) -> String {
    format!("#{:06x}", color & 0xffffff)
}

fn path(segs: &[Seg]) -> String {
    let mut path = String::new();
    for seg in segs {
        let _ = match seg {
            Seg::Move((x, y)) => write!(path, "M{x:.2} {y:.2}"),
            Seg::Line((x, y)) => write!(path, "L{x:.2} {y:.2}"),
            Seg::Quad((a, b), (x, y)) => write!(path, "Q{a:.2} {b:.2} {x:.2} {y:.2}"),
        };
    }
    path
}

fn stroke(width: f32, color: &str) -> String {
    format!(r#"fill="none" stroke="{color}" stroke-width="{width:.2}" stroke-linecap="round" stroke-linejoin="round""#)
}

/// A stroke, without what the eraser took
fn write_line(line: &Line, number: usize, svg: &mut String) {
    let color = if line.tool == Tool::Blur { "#000000".into() } else { hex(line.color) };
    // photoEditorMarkerOpacity
    let solid = if line.tool == Tool::Marker { 0.35 } else { 1. };
    let segs = curve(line.tool, line.size, &line.path, true);
    let look = stroke(line.tool.width(line.size), &color);
    let mask = if line.rubbed.is_empty() {
        String::new()
    } else {
        let _ = write!(
            svg,
            r##"<mask id="m{number}" maskUnits="userSpaceOnUse" x="-99999" y="-99999" width="199998" height="199998"><path d="M-99999-99999H99999V99999H-99999Z" fill="#fff"/>"##
        );
        for (size, points) in &line.rubbed {
            let _ = write!(svg, r#"<path d="{}" {}/>"#, path(&curve(Tool::Eraser, *size, points, true)), stroke(*size, "#000"));
        }
        svg.push_str("</mask>");
        format!(r#" mask="url(#m{number})""#)
    };
    let _ = write!(svg, r#"<path d="{}" {look} stroke-opacity="{solid}"{mask}/>"#, path(&segs));
}

/// ItemShape::shapePath, around the middle
fn shape(shape: Shape, (w, h): Pt, line: f32, bend: f32) -> String {
    let (w, h) = ((w - line).max(1.), (h - line).max(1.));
    let (left, top) = (-w / 2., -h / 2.);
    // kRoundingRatio
    let round = |w: f32, h: f32| 0.234 * w.min(h) / 2.;
    match shape {
        Shape::Circle => {
            let (x, y) = (w / 2., h / 2.);
            format!("M{} 0A{x} {y} 0 1 1 {x} 0A{x} {y} 0 1 1 {} 0Z", -x, -x)
        }
        Shape::Rectangle => {
            let r = round(w, h);
            format!(
                "M{:.2} {top:.2}h{:.2}a{r} {r} 0 0 1 {r} {r}v{:.2}a{r} {r} 0 0 1 -{r} {r}h{:.2}a{r} {r} 0 0 1 -{r} -{r}v{:.2}a{r} {r} 0 0 1 {r} -{r}Z",
                left + r,
                w - r * 2.,
                h - r * 2.,
                -(w - r * 2.),
                -(h - r * 2.),
            )
        }
        Shape::Star => {
            // kStarBoxWidth, kStarBoxHeight and kStarInnerRatio
            let outer = (w / 1.902113).min(h / 1.809017);
            let middle = outer - 1.809017 * outer / 2.;
            let points = (0..10).map(|at| {
                let far = if at % 2 == 0 { outer } else { outer * 0.4316 };
                let (sin, cos) = (at as f32 * 36. - 90.).to_radians().sin_cos();
                (far * cos, middle + far * sin)
            });
            let segs: Vec<Seg> = points.enumerate().map(|(at, to)| if at == 0 { Seg::Move(to) } else { Seg::Line(to) }).collect();
            path(&segs) + "Z"
        }
        Shape::Bubble => {
            // kBubbleBodyRatio and kBubbleTailRatio: the tail begins in the
            // middle of the body, and its sides leave the body below.
            let body = h * 2. / 2.25;
            let r = round(w, body);
            let bottom = top + body;
            let tip = (0.75 * w / 2., h / 2.);
            let from = (0., top + body / 2.);
            let way = (tip.0 - from.0, tip.1 - from.1);
            let long = way.0.hypot(way.1);
            let half = w.min(body) / 4.;
            let leaves = |side: f32| {
                let start = (from.0 - way.1 / long * half * side, from.1 + way.0 / long * half * side);
                let part = (bottom - start.1) / (tip.1 - start.1);
                (start.0 + (tip.0 - start.0) * part).clamp(left + r, w / 2. - r)
            };
            let (a, b) = (leaves(1.), leaves(-1.));
            format!(
                "M{:.2} {top:.2}h{:.2}a{r} {r} 0 0 1 {r} {r}v{:.2}a{r} {r} 0 0 1 -{r} {r}L{:.2} {bottom:.2}L{:.2} {:.2}L{:.2} {bottom:.2}L{:.2} {bottom:.2}a{r} {r} 0 0 1 -{r} -{r}v{:.2}a{r} {r} 0 0 1 {r} -{r}Z",
                left + r,
                w - r * 2.,
                body - r * 2.,
                a.max(b),
                tip.0,
                tip.1,
                a.min(b),
                left + r,
                -(body - r * 2.),
            )
        }
        Shape::Arrow => {
            let Arrow { start, control, end, .. } = arrow(w, line, bend);
            path(&[Seg::Move(start), Seg::Quad(control, end)])
        }
    }
}

/// The shaft of an arrow and the length of its head: arrowPoints
pub struct Arrow {
    pub start: Pt,
    pub control: Pt,
    pub end: Pt,
    side: f32,
}

/// `w` is the length without the line itself.
pub fn arrow(w: f32, line: f32, bend: f32) -> Arrow {
    // kArrowHeadRatio, kArrowHeadStrokeFactor and kArrowMaxBendRatio
    let side = (0.16 * w).max(2.5 * line).min(w / 3.);
    let middle = bend * 0.35 * w;
    Arrow { start: (-w / 2., -middle), control: (0., middle * 3.), end: (w / 2. - side / 2., -middle), side }
}

/// updateArrowFrame: how high the frame of an arrow is
pub fn arrow_height(w: f32, line: f32, bend: f32) -> f32 {
    let side = arrow(w, line, 0.).side;
    2. * (bend.abs() * 0.35 * w + side * 0.75 + line)
}

fn write_thing(thing: &Thing, svg: &mut String) {
    let Thing { center: (x, y), size, angle, flip, faint, .. } = thing;
    let mirror = if *flip { -1 } else { 1 };
    let _ = write!(svg, r#"<g transform="translate({x:.2} {y:.2}) rotate({angle:.2}) scale({mirror} 1)">"#);
    let (w, h) = *size;
    match &thing.body {
        Body::Shape { shape: kind, color, line, filled, bend } => {
            let ink = hex(*color);
            let look = stroke(*line, &ink);
            let look = if *filled && *kind != Shape::Arrow { look.replacen("none", &ink, 1) } else { look };
            // kDraftShapeOpacity
            let solid = if *faint { 0.5 } else { 1. };
            let _ = write!(svg, r#"<g opacity="{solid}"><path d="{}" {look}/>"#, shape(*kind, *size, *line, *bend));
            if *kind == Shape::Arrow {
                let Arrow { control, end, side, .. } = arrow((w - line).max(1.), *line, *bend);
                let angle = (end.1 - control.1).atan2(end.0 - control.0);
                let tip = (end.0 + angle.cos() * side / 2., end.1 + angle.sin() * side / 2.);
                // kArrowHeadAngle
                let back = |by: f32| {
                    let (sin, cos) = (angle + by.to_radians()).sin_cos();
                    Seg::Line((tip.0 - cos * side, tip.1 - sin * side))
                };
                let head = path(&[Seg::Move(tip), back(30.), back(-30.)]) + "Z";
                let _ = write!(svg, r#"<path d="{head}" {}/>"#, stroke(*line, &ink).replacen("none", &ink, 1));
            }
            svg.push_str("</g>");
        }
        Body::Picture(png) => write_picture(png, Rect::new(-w / 2., -h / 2., w, h), svg),
        Body::Text(text) => write_text(text, *size, *faint, svg),
    }
    svg.push_str("</g>");
}

fn write_picture(png: &[u8], Rect { x, y, w, h }: Rect, svg: &mut String) {
    let _ = write!(
        svg,
        r#"<image x="{x:.2}" y="{y:.2}" width="{w:.2}" height="{h:.2}" preserveAspectRatio="none" href="data:image/png;base64,{}"/>"#,
        base64::engine::general_purpose::STANDARD.encode(png)
    );
}

fn write_text(text: &Text, (w, h): Pt, faint: bool, svg: &mut String) {
    let laid = lay(text);
    let _ = write!(svg, r#"<g transform="translate({:.2} {:.2})">"#, -w / 2., -h / 2.);
    if let Some((color, solid)) = words::plate_color(text.color, text.look) {
        let _ = write!(svg, r#"<path d="{}" fill="{}" fill-opacity="{solid}"/>"#, laid.plate, hex(color));
    }
    let (face, size) = (text.face, text.size);
    let line = face.line() * size;
    // kPlaceholderOpacity
    let _ = write!(svg, r#"<g opacity="{}">"#, if faint { 0.38 } else { 1. });
    for Row { top, runs, .. } in &laid.lines {
        for run in runs {
            match run {
                Run::Words(x, words) => {
                    let _ = write!(
                        svg,
                        r#"<text xml:space="preserve" transform="translate({x:.2} {:.2}) scale({} 1)" font-family="{}" font-size="{size:.2}" font-weight="600" font-style="{}" fill="{}">"#,
                        top + face.rise().0 * size,
                        face.stretch(),
                        face.family(),
                        face.style(),
                        hex(words::text_color(text.color, text.look)),
                    );
                    escaped(words, svg);
                    svg.push_str("</text>");
                }
                Run::Emoji(x, index) => {
                    // The largest the sheets have: the cell of a sprite
                    write_picture(&emoji_png(*index), Rect::new(*x, *top, line, line), svg);
                }
            }
        }
    }
    svg.push_str("</g></g>");
}

/// An emoji as large as the sheets have it
pub fn emoji_png(index: u16) -> Vec<u8> {
    let sprite = emoji::sprite(index, 72., 1.);
    let mut pixels = sprite.as_bytes(0).unwrap_or_default().to_vec();
    pixels.as_chunks_mut::<4>().0.iter_mut().for_each(|pixel| pixel.swap(0, 2));
    RgbaImage::from_raw(72, 72, pixels).map(|picture| png(&picture)).unwrap_or_default()
}

pub fn png(picture: &RgbaImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    match picture.write_to(&mut Cursor::new(&mut bytes), image::ImageFormat::Png) {
        Ok(()) => bytes,
        Err(_) => Vec::new(),
    }
}

fn escaped(words: &str, svg: &mut String) {
    for sign in words.chars() {
        match sign {
            '&' => svg.push_str("&amp;"),
            '<' => svg.push_str("&lt;"),
            '>' => svg.push_str("&gt;"),
            '\u{0}'..='\u{1f}' | '\u{fffe}' | '\u{ffff}' => svg.push(' '),
            _ => svg.push(sign),
        }
    }
}

/// Draws items as they are seen in `region` of the photo, in the byte order
/// of GPUI: blue, green, red.
fn raster(items: &[Item], region: Rect, (w, h): (u32, u32)) -> Result<RgbaImage> {
    let Rect { x, y, w: wide, h: high } = region;
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="{x} {y} {wide} {high}" preserveAspectRatio="none">"#
    );
    for (number, item) in items.iter().enumerate() {
        match item {
            Item::Line(line) => write_line(line, number, &mut svg),
            Item::Thing(thing) => write_thing(thing, &mut svg),
        }
    }
    svg.push_str("</svg>");
    let parsed = painter().parse_svg(svg.as_bytes())?;
    let place = SvgSize::ExactSize(size(DevicePixels(w as i32), DevicePixels(h as i32)));
    let drawn = painter().render_parsed(&parsed, place)?;
    let side = drawn.size(0);
    let bytes = drawn.as_bytes(0).unwrap_or_default().to_vec();
    let picture = RgbaImage::from_raw(side.width.0 as u32, side.height.0 as u32, bytes).context("no picture")?;
    // The painter makes nothing larger than 8192.
    Ok(if picture.dimensions() == (w, h) { picture } else { imageops::resize(&picture, w, h, imageops::FilterType::Triangle) })
}

/// A part of the photo in the size of the screen, blue first
pub fn part(photo: &RgbImage, region: Rect, (w, h): (u32, u32)) -> RgbaImage {
    let part = imageops::crop_imm(photo, region.x as u32, region.y as u32, region.w as u32, region.h as u32);
    let part = imageops::resize(&*part, w, h, imageops::FilterType::Triangle);
    RgbaImage::from_fn(w, h, |x, y| {
        let [r, g, b] = part.get_pixel(x, y).0;
        Rgba([b, g, r, 255])
    })
}

/// Puts a colour over another one; both have their own transparency.
fn over(under: &mut Rgba<u8>, top: Rgba<u8>) {
    let (a, below) = (top[3] as u32, under[3] as u32);
    if a == 0 {
        return;
    }
    let whole = a * 255 + below * (255 - a);
    for part in 0..3 {
        let mixed = top[part] as u32 * a * 255 + under[part] as u32 * below * (255 - a);
        under[part] = ((mixed + whole / 2) / whole) as u8;
    }
    under[3] = ((whole + 127) / 255) as u8;
}

/// The items of a scene as they are seen in `region`, over nothing. What lies
/// under a stroke of the blur is taken from the photo and from the items below.
/// None is for no items: what could not be drawn is an error, or something
/// that was painted over would be sent as it is.
pub fn layer(items: &[Item], photo: &RgbImage, region: Rect, size: (u32, u32)) -> Result<Option<RgbaImage>> {
    let blurs = |item: &Item| matches!(item, Item::Line(line) if line.tool == Tool::Blur);
    let mut layer: Option<RgbaImage> = None;
    for run in items.chunk_by(|a, b| !blurs(a) && !blurs(b)) {
        let drawn = raster(run, region, size)?;
        if blurs(&run[0]) {
            let under = layer.get_or_insert_with(|| RgbaImage::new(size.0, size.1));
            blur(under, &drawn, photo, region);
            continue;
        }
        match &mut layer {
            Some(under) => under.pixels_mut().zip(drawn.pixels()).for_each(|(under, top)| over(under, *top)),
            None => layer = Some(drawn),
        }
    }
    Ok(layer)
}

fn blur(layer: &mut RgbaImage, mask: &RgbaImage, photo: &RgbImage, region: Rect) {
    let (w, h) = mask.dimensions();
    let scale = w as f32 / region.w;
    // photoEditorBlurRadius of a stack blur
    let sigma = 8.5 * scale;
    let covered = mask.enumerate_pixels().filter(|(_, _, pixel)| pixel[3] > 0);
    let bounds = covered.fold(None, |bounds: Option<[u32; 4]>, (x, y, _)| {
        let [left, top, right, bottom] = bounds.unwrap_or([x, y, x, y]);
        Some([left.min(x), top.min(y), right.max(x), bottom.max(y)])
    });
    let Some([left, top, right, bottom]) = bounds else { return };
    let more = (sigma * 3.) as u32 + 1;
    let (left, top) = (left.saturating_sub(more), top.saturating_sub(more));
    let (right, bottom) = ((right + more).min(w - 1), (bottom + more).min(h - 1));
    let last = (photo.width() as f32 - 1., photo.height() as f32 - 1.);
    let seen = RgbImage::from_fn(right - left + 1, bottom - top + 1, |x, y| {
        let at = (region.x + (left + x) as f32 / scale, region.y + (top + y) as f32 / scale);
        let [r, g, b] = photo.get_pixel(at.0.clamp(0., last.0) as u32, at.1.clamp(0., last.1) as u32).0;
        let mut point = Rgba([b, g, r, 255]);
        over(&mut point, *layer.get_pixel(left + x, top + y));
        Rgb([point[0], point[1], point[2]])
    });
    let seen = imageops::fast_blur(&seen, sigma.max(0.1));
    for (x, y, point) in seen.enumerate_pixels() {
        let [b, g, r] = point.0;
        over(layer.get_pixel_mut(left + x, top + y), Rgba([b, g, r, mask.get_pixel(left + x, top + y)[3]]));
    }
}

/// A picture as it lies after its turn
pub fn turned<P: Pixel + 'static>(picture: ImageBuffer<P, Vec<P::Subpixel>>, turn: Turn) -> ImageBuffer<P, Vec<P::Subpixel>> {
    let mut picture = match turn.quarters {
        0 => picture,
        1 => imageops::rotate90(&picture),
        2 => imageops::rotate180(&picture),
        _ => imageops::rotate270(&picture),
    };
    if turn.flip {
        imageops::flip_horizontal_in_place(&mut picture);
    }
    picture
}

/// ImageModified: the photo with everything that was done to it
pub fn bake(photo: &RgbImage, edits: &Edits) -> Result<RgbImage> {
    let whole = Rect::new(0., 0., photo.width() as f32, photo.height() as f32);
    let region = edits.crop.unwrap_or(whole);
    let (w, h) = (region.w.max(1.) as u32, region.h.max(1.) as u32);
    let [top, bottom] = dominant(photo);
    let photo = &enhance(photo, edits.enhance);
    let half = (w as f32 / 2., h as f32 / 2.);
    let high = edits.turn.size((w as f32, h as f32)).1;
    let mut picture = RgbImage::from_fn(w, h, |x, y| {
        let at = (region.x as i64 + x as i64, region.y as i64 + y as i64);
        let inside = at.0 >= 0 && at.1 >= 0 && at.0 < photo.width() as i64 && at.1 < photo.height() as i64;
        if inside {
            return *photo.get_pixel(at.0 as u32, at.1 as u32);
        }
        // The canvas goes from one colour to the other downwards, as it is
        // seen after the turn: FillCanvasBackground.
        let (_, y) = edits.turn.map((x as f32 + 0.5 - half.0, y as f32 + 0.5 - half.1));
        let part = y / high + 0.5;
        Rgb(std::array::from_fn(|at| (top[at] + (bottom[at] - top[at]) * part).round() as u8))
    });
    if let Some(layer) = layer(&edits.items, photo, region, (w, h))? {
        for (under, top) in picture.pixels_mut().zip(layer.pixels()) {
            let [b, g, r, a] = top.0;
            let mut point = Rgba([under[0], under[1], under[2], 255]);
            over(&mut point, Rgba([r, g, b, a]));
            *under = Rgb([point[0], point[1], point[2]]);
        }
    }
    Ok(turned(picture, edits.turn))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::scene::{Align, Look};

    fn line(tool: Tool, color: u32, size: f32, from: Pt, to: Pt) -> Line {
        Line { tool, color, size, path: vec![from, to].into(), rubbed: Vec::new() }
    }

    fn near(a: Rgb<u8>, b: [u8; 3]) -> bool {
        a.0.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 8)
    }

    #[test]
    fn a_photo_is_not_saved_without_what_was_painted_over_it() {
        // The painter makes nothing longer than 8192, and then this is lower than a point.
        let photo = RgbImage::new(20_000, 2);
        let items = vec![Item::Line(line(Tool::Pen, 0, 10., (0., 1.), (20_000., 1.)))];
        assert!(bake(&photo, &Edits { items, ..Default::default() }).is_err());
        assert!(bake(&photo, &Edits::default()).is_ok());
    }

    #[test]
    fn a_photo_is_cropped_and_turned() {
        // Red to the left, blue to the right
        let photo = RgbImage::from_fn(40, 20, |x, _| if x < 20 { Rgb([255, 0, 0]) } else { Rgb([0, 0, 255]) });
        assert_eq!(bake(&photo, &Edits::default()).unwrap(), photo);
        let crop = Some(Rect::new(10., 0., 30., 10.));
        let turn = Turn { quarters: 1, flip: false };
        let baked = bake(&photo, &Edits { crop, turn, ..Default::default() }).unwrap();
        // The left side is at the top now: 10 red and 20 blue.
        assert_eq!(baked.dimensions(), (10, 30));
        assert_eq!((baked.get_pixel(5, 9).0, baked.get_pixel(5, 10).0), ([255, 0, 0], [0, 0, 255]));
        let mirrored = bake(&photo, &Edits { turn: Turn { quarters: 0, flip: true }, ..Default::default() }).unwrap();
        assert_eq!(mirrored.get_pixel(0, 0).0, [0, 0, 255]);
        // A larger canvas is filled around the photo.
        let grown = bake(&photo, &Edits { crop: Some(Rect::new(-10., -10., 60., 40.)), ..Default::default() }).unwrap();
        assert_eq!((grown.dimensions(), grown.get_pixel(10, 10).0), ((60, 40), [255, 0, 0]));
        assert!(near(*grown.get_pixel(0, 0), [0, 0, 217]), "{:?}", grown.get_pixel(0, 0));
    }

    #[test]
    fn strokes_are_drawn_and_rubbed_out() {
        let photo = RgbImage::from_pixel(100, 60, Rgb([255, 255, 255]));
        let baked = |items: Vec<Item>| bake(&photo, &Edits { items, ..Default::default() }).unwrap();
        let mut pen = line(Tool::Pen, 0xea2739, 10., (10., 30.), (90., 30.));
        let drawn = baked(vec![Item::Line(pen.clone())]);
        assert!(near(*drawn.get_pixel(50, 30), [0xea, 0x27, 0x39]) && near(*drawn.get_pixel(50, 40), [255; 3]));
        // The marker lets the photo through.
        let marker = baked(vec![Item::Line(line(Tool::Marker, 0, 10., (10., 30.), (90., 30.)))]);
        assert!(near(*marker.get_pixel(50, 40), [166; 3]), "{:?}", marker.get_pixel(50, 40));
        pen.rubbed.push((20., vec![(50., 0.), (50., 60.)].into()));
        let rubbed = baked(vec![Item::Line(pen)]);
        assert!(near(*rubbed.get_pixel(50, 30), [255; 3]) && near(*rubbed.get_pixel(20, 30), [0xea, 0x27, 0x39]));
    }

    #[test]
    fn the_blur_mixes_what_is_under_it() {
        let photo = RgbImage::from_fn(120, 60, |x, _| if x < 60 { Rgb([0; 3]) } else { Rgb([255; 3]) });
        let blurred = bake(&photo, &Edits { items: vec![Item::Line(line(Tool::Blur, 0, 10., (10., 30.), (110., 30.)))], ..Default::default() }).unwrap();
        let at = |x, y| blurred.get_pixel(x, y).0[0];
        assert!((60..200).contains(&at(59, 30)), "{}", at(59, 30));
        assert_eq!((at(59, 5), at(61, 5)), (0, 255));
    }

    #[test]
    fn things_and_words_are_drawn() {
        let photo = RgbImage::from_pixel(200, 200, Rgb([255, 255, 255]));
        let thing = |body: Body, size: Pt, flip: bool| Thing { center: (100., 100.), size, angle: 0., flip, faint: false, body };
        let baked = |thing: Thing| bake(&photo, &Edits { items: vec![Item::Thing(thing)], ..Default::default() }).unwrap();
        let form = |shape, filled| Body::Shape { shape, color: 0x3051e3, line: 4., filled, bend: 0. };
        let (blue, white) = ([0x30, 0x51, 0xe3], [255; 3]);
        for shape in [Shape::Circle, Shape::Rectangle, Shape::Star, Shape::Bubble] {
            let full = baked(thing(form(shape, true), (120., 120.), false));
            let empty = baked(thing(form(shape, false), (120., 120.), false));
            assert!(near(*full.get_pixel(100, 100), blue) && near(*empty.get_pixel(100, 100), white), "{shape:?}");
        }
        // The tail of the bubble is to the right, and mirrored to the left.
        let tail = |flip| baked(thing(form(Shape::Bubble, true), (120., 120.), flip));
        assert!(near(*tail(false).get_pixel(141, 154), blue) && near(*tail(true).get_pixel(58, 154), blue));
        // An arrow points to the right.
        let arrow = baked(thing(form(Shape::Arrow, false), (160., 40.), false));
        assert!(near(*arrow.get_pixel(160, 105), blue) && near(*arrow.get_pixel(40, 105), white));
        let mut words = Text { text: "HHHH 😀".into(), typed: String::new(), color: 0, size: 40., look: Look::Framed, face: Face::Default, align: Align::Center };
        let size = lay(&words).size;
        assert!(size.0 > 120. && size.1 > 60., "{size:?}");
        let dark = |picture: &RgbImage| picture.pixels().filter(|point| near(**point, [0; 3])).count();
        let framed = baked(thing(Body::Text(words.clone()), size, false));
        words.look = Look::Plain;
        let plain = baked(thing(Body::Text(words.clone()), lay(&words).size, false));
        assert!(dark(&framed) > dark(&plain) && dark(&plain) > 200, "{} {}", dark(&framed), dark(&plain));
        let yellow = plain.pixels().filter(|point| point[0] > 200 && point[2] < 120).count();
        assert!(yellow > 100, "the emoji is drawn: {yellow}");
    }
}
