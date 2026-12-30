//! Words on a photo: where their lines are, and the plate behind them.
//! scene_item_text.cpp of Telegram Desktop. How wide words are is asked from
//! outside, for a font of one point.

use super::scene::{Align, Face, Look, Text};
use crate::{editor::frame::Pt, kit::emoji};
use std::fmt::Write;

/// A part of a line: words or one emoji, and where it begins
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    Words(f32, String),
    Emoji(f32, u16),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laid {
    /// With the room that the plate takes
    pub size: Pt,
    /// The top of every line and its parts
    pub lines: Vec<(f32, Vec<Run>)>,
    /// The outline of the plate, as SVG writes it
    pub plate: String,
}

impl Face {
    pub const ALL: [Self; 5] = [Self::Default, Self::Italic, Self::Serif, Self::Condensed, Self::Monospace];

    /// The families that Windows gives for these kinds
    pub fn family(self) -> &'static str {
        match self {
            Self::Serif => "Times New Roman",
            Self::Monospace => "Courier New",
            _ => "Open Sans",
        }
    }

    pub fn style(self) -> &'static str {
        if self == Self::Italic { "italic" } else { "normal" }
    }

    /// kCondensedStretch
    pub fn stretch(self) -> f32 {
        if self == Self::Condensed { 0.78 } else { 1. }
    }

    /// How far a line goes over its base and under it, for a font of one point
    pub fn rise(self) -> (f32, f32) {
        match self {
            Self::Serif => (0.891, 0.216),
            Self::Monospace => (0.833, 0.3),
            _ => (1.069, 0.293),
        }
    }

    pub fn line(self) -> f32 {
        self.rise().0 + self.rise().1
    }
}

/// ComputeBrightness
fn brightness(color: u32) -> f32 {
    let [_, r, g, b] = color.to_be_bytes().map(f32::from);
    (r * 0.2126 + g * 0.7152 + b * 0.0722) / 255.
}

/// TextBackgroundColor: the colour of the plate and how solid it is
pub fn plate_color(color: u32, look: Look) -> Option<(u32, f32)> {
    let far = if brightness(color) >= 0.25 { 0 } else { 0xffffff };
    match look {
        Look::Plain => None,
        Look::Framed => Some((color, 1.)),
        Look::SemiTransparent => Some((far, 0.6)),
        Look::Opaque => Some((far, 1.)),
    }
}

/// EffectiveTextColor
pub fn text_color(color: u32, look: Look) -> u32 {
    match look {
        Look::Framed if brightness(color) >= 0.721 => 0,
        Look::Framed => 0xffffff,
        _ => color,
    }
}

/// kPaddingFactor
pub fn padding(size: f32, look: Look) -> f32 {
    if look == Look::Plain { 0. } else { (size * 0.4).floor() }
}

/// PrepareLayout and BuildConnectedBackground: no line is wrapped.
pub fn lay(text: &Text, wide: &dyn Fn(&str, Face) -> f32) -> Laid {
    let (size, face) = (text.size, text.face);
    let (line, pad) = (face.line() * size, padding(size, text.look));
    let mut lines: Vec<(f32, Vec<Run>)> = text
        .text
        .split('\n')
        .map(|words| {
            let (mut x, mut at, mut runs) = (0., 0, Vec::new());
            let found = emoji::prepare(words).emoji.into_iter().map(|(range, index)| (range, Some(index)));
            for (range, index) in found.chain([(words.len()..words.len(), None)]) {
                let part = &words[at..range.start];
                if !part.is_empty() {
                    runs.push(Run::Words(x, part.to_string()));
                    x += wide(part, face) * size * face.stretch();
                }
                // An emoji takes a square as high as the line.
                if let Some(index) = index {
                    runs.push(Run::Emoji(x, index));
                    x += line;
                }
                at = range.end;
            }
            (x, runs)
        })
        .collect();
    // kMinContentWidth
    let content = lines.iter().map(|(width, _)| width.ceil()).fold(20., f32::max);
    let mut boxes = Vec::new();
    for (at, (width, runs)) in lines.iter_mut().enumerate() {
        let left = pad
            + match text.align {
                Align::Left => 0.,
                Align::Center => (content - *width) / 2.,
                Align::Right => content - *width,
            };
        let top = pad + line * at as f32;
        for run in runs {
            let (Run::Words(x, _) | Run::Emoji(x, _)) = run;
            *x += left;
        }
        boxes.push([left, top, left + *width, top + line]);
        *width = top;
    }
    let plate = if text.look == Look::Plain { String::new() } else { plates(&boxes, size) };
    let height = (line * lines.len() as f32).ceil();
    Laid { size: (content + pad * 2., height + pad * 2.), lines, plate }
}

/// BuildTextBackgroundPath: neighbouring lines have one plate, and an empty
/// line parts them.
fn plates(lines: &[[f32; 4]], size: f32) -> String {
    let mut path = String::new();
    for group in lines.split(|[left, _, right, _]| right - left < 1.) {
        if !group.is_empty() {
            plate(group, size, &mut path);
        }
    }
    path
}

/// BuildGroupBackgroundPath
fn plate(lines: &[[f32; 4]], size: f32, path: &mut String) {
    // kLinePadHFactor, kCornerRadiusFactor and kMergeRadiusFactor
    let round = size / 3.;
    let merge = round * 1.5;
    let mut rects: Vec<[f32; 4]> = lines.iter().map(|[l, t, r, b]| [l - round, *t, r + round, *b]).collect();
    // Edges that nearly meet become one, back through all the lines above.
    let join = |rects: &mut Vec<[f32; 4]>, at: usize| {
        let mut joined = false;
        for (side, pick) in [(0, f32::min as fn(f32, f32) -> f32), (2, f32::max)] {
            let (a, b) = (rects[at - 1][side], rects[at][side]);
            if (a - b).abs() < merge {
                rects[at - 1][side] = pick(a, b);
                rects[at][side] = pick(a, b);
                joined = true;
            }
        }
        joined
    };
    for at in 1..rects.len() {
        if join(&mut rects, at) {
            for back in (1..=at).rev() {
                join(&mut rects, back);
            }
        }
    }
    let (first, last) = (rects[0], rects[rects.len() - 1]);
    let mut corners = vec![(first[0], first[1]), (first[2], first[1])];
    for pair in rects.windows(2) {
        if (pair[1][2] - pair[0][2]).abs() > 0.5 {
            corners.extend([(pair[0][2], pair[1][1]), (pair[1][2], pair[1][1])]);
        }
    }
    corners.extend([(last[2], last[3]), (last[0], last[3])]);
    for pair in rects.windows(2).rev() {
        if (pair[1][0] - pair[0][0]).abs() > 0.5 {
            corners.extend([(pair[1][0], pair[1][1]), (pair[0][0], pair[1][1])]);
        }
    }
    let count = corners.len();
    for at in 0..count {
        let (before, now, after) = (corners[(at + count - 1) % count], corners[at], corners[(at + 1) % count]);
        let (come, go) = ((now.0 - before.0, now.1 - before.1), (after.0 - now.0, after.1 - now.1));
        let (came, goes) = (come.0.hypot(come.1).max(0.1), go.0.hypot(go.1).max(0.1));
        let r = round.min(came / 2.).min(goes / 2.);
        let _ = write!(
            path,
            "{}{:.2} {:.2}Q{:.2} {:.2} {:.2} {:.2}",
            if at == 0 { 'M' } else { 'L' },
            now.0 - come.0 / came * r,
            now.1 - come.1 / came * r,
            now.0,
            now.1,
            now.0 + go.0 / goes * r,
            now.1 + go.1 / goes * r,
        );
    }
    path.push('Z');
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(words: &str, look: Look, align: Align) -> Text {
        Text { text: words.into(), color: 0xffffff, size: 30., look, face: Face::Monospace, align }
    }

    #[test]
    fn lines_are_laid_out() {
        let wide = |words: &str, _: Face| words.chars().count() as f32 * 0.4;
        let line = Face::Monospace.line() * 30.;
        let laid = lay(&text("ab\nabcd😀", Look::Plain, Align::Right), &wide);
        assert_eq!(laid.size, ((48. + line).ceil(), (line * 2.).ceil()));
        assert_eq!(laid.lines[0], (0., vec![Run::Words(laid.size.0 - 24., "ab".into())]));
        let [Run::Words(left, _), Run::Emoji(after, _)] = laid.lines[1].1[..] else { panic!() };
        assert!((after - left - 48.).abs() < 0.01 && laid.plate.is_empty());
        // The plate adds room around: 0.4 of the font on every side.
        let framed = lay(&text("ab", Look::Framed, Align::Center), &wide);
        assert_eq!((framed.size, framed.lines[0].0), ((24. + 24., line.ceil() + 24.), 12.));
        assert_eq!(framed.plate.matches('Q').count(), 4);
        // Lines of other widths have one outline, an empty line parts it.
        let corners = |words: &str| lay(&text(words, Look::Opaque, Align::Left), &wide).plate.matches('Q').count();
        assert_eq!((corners("a\naaaaaa"), corners("aaaaaa\naaaaaaa"), corners("a\n\na")), (6, 4, 8));
    }

    #[test]
    fn words_are_seen_on_their_plate() {
        assert_eq!((text_color(0xffffff, Look::Framed), text_color(0x3051e3, Look::Framed)), (0, 0xffffff));
        assert_eq!((plate_color(0xffffff, Look::Opaque), plate_color(0, Look::Opaque)), (Some((0, 1.)), Some((0xffffff, 1.))));
        assert_eq!((plate_color(1, Look::Plain), text_color(1, Look::Plain)), (None, 1));
    }
}
