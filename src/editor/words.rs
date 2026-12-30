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
pub struct Row {
    pub top: f32,
    pub left: f32,
    pub runs: Vec<Run>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Laid {
    /// With the room that the plate takes
    pub size: Pt,
    pub lines: Vec<Row>,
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

/// How wide words are in a font of one point
type Wide<'a> = &'a dyn Fn(&str, Face) -> f32;

/// The parts of a line and how wide it is
fn runs(words: &str, size: f32, face: Face, wide: Wide) -> (f32, Vec<Run>) {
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
            x += face.line() * size;
        }
        at = range.end;
    }
    (x, runs)
}

/// PrepareLayout and BuildConnectedBackground: no line is wrapped here.
pub fn lay(text: &Text, wide: Wide) -> Laid {
    let (size, face) = (text.size, text.face);
    let (line, pad) = (face.line() * size, padding(size, text.look));
    let lines: Vec<_> = text.text.split('\n').map(|words| runs(words, size, face, wide)).collect();
    // kMinContentWidth
    let content = lines.iter().map(|(width, _)| width.ceil()).fold(20., f32::max);
    let mut boxes = Vec::new();
    let lines = lines.into_iter().enumerate().map(|(at, (width, mut runs))| {
        let left = pad
            + match text.align {
                Align::Left => 0.,
                Align::Center => (content - width) / 2.,
                Align::Right => content - width,
            };
        let top = pad + line * at as f32;
        for run in &mut runs {
            let (Run::Words(x, _) | Run::Emoji(x, _)) = run;
            *x += left;
        }
        boxes.push([left, top, left + width, top + line]);
        Row { top, left, runs }
    });
    let lines: Vec<Row> = lines.collect();
    let plate = if text.look == Look::Plain { String::new() } else { plates(&boxes, size) };
    let height = (line * lines.len() as f32).ceil();
    Laid { size: (content + pad * 2., height + pad * 2.), lines, plate }
}

/// Breaks the lines that are longer than `most`: a space makes room for the
/// end of its line, and a word that is too long is cut. Returns also where
/// signs were put in, as places in the old text.
pub fn wrapped(text: &str, size: f32, face: Face, most: f32, wide: Wide) -> (String, Vec<usize>) {
    let mut shown = text.to_string();
    let mut cuts = Vec::new();
    let emoji = emoji::prepare(text).emoji;
    let (mut start, mut space) = (0, None);
    for (at, sign) in text.char_indices() {
        if sign == '\n' {
            (start, space) = (at + 1, None);
        } else if sign == ' ' {
            space = Some(at);
        } else if at > start
            && !emoji.iter().any(|(range, _)| range.start < at && at < range.end)
            && {
                let end = emoji.iter().find(|(range, _)| range.start == at).map_or(at + sign.len_utf8(), |(range, _)| range.end);
                runs(&text[start..end], size, face, wide).0 > most
            }
        {
            match space.take() {
                Some(space) => {
                    let place = space + cuts.len();
                    shown.replace_range(place..place + 1, "\n");
                    start = space + 1;
                }
                None => {
                    shown.insert(at + cuts.len(), '\n');
                    cuts.push(at);
                    start = at;
                }
            }
        }
    }
    (shown, cuts)
}

/// Where the caret stands before a sign: its line, and how far to the right
pub fn caret(text: &Text, laid: &Laid, offset: usize, wide: Wide) -> (usize, f32) {
    let before = &text.text[..offset];
    let line = before.matches('\n').count();
    let words = before.rsplit('\n').next().unwrap_or_default();
    (line, laid.lines[line].left + runs(words, text.size, text.face, wide).0)
}

/// The place in the text that is the nearest to a point
pub fn offset(text: &Text, laid: &Laid, (x, y): Pt, wide: Wide) -> usize {
    let line = ((y - laid.lines[0].top) / (text.face.line() * text.size)).max(0.) as usize;
    let line = line.min(laid.lines.len() - 1);
    let start: usize = text.text.split('\n').take(line).map(|words| words.len() + 1).sum();
    let words = text.text[start..].split('\n').next().unwrap_or_default();
    let emoji = emoji::prepare(words).emoji;
    let places = words.char_indices().map(|(at, _)| at).chain([words.len()]);
    let places = places.filter(|at| !emoji.iter().any(|(range, _)| range.start < *at && *at < range.end));
    let far = |at: &usize| (laid.lines[line].left + runs(&words[..*at], text.size, text.face, wide).0 - x).abs();
    start + places.min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or_default()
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
        Text { text: words.into(), typed: String::new(), color: 0xffffff, size: 30., look, face: Face::Monospace, align }
    }

    #[test]
    fn lines_are_laid_out() {
        let wide = |words: &str, _: Face| words.chars().count() as f32 * 0.4;
        let line = Face::Monospace.line() * 30.;
        let laid = lay(&text("ab\nabcd😀", Look::Plain, Align::Right), &wide);
        assert_eq!(laid.size, ((48. + line).ceil(), (line * 2.).ceil()));
        let left = laid.size.0 - 24.;
        assert_eq!(laid.lines[0], Row { top: 0., left, runs: vec![Run::Words(left, "ab".into())] });
        let [Run::Words(left, _), Run::Emoji(after, _)] = laid.lines[1].runs[..] else { panic!() };
        assert!((after - left - 48.).abs() < 0.01 && laid.plate.is_empty());
        // The plate adds room around: 0.4 of the font on every side.
        let framed = lay(&text("ab", Look::Framed, Align::Center), &wide);
        assert_eq!((framed.size, framed.lines[0].top), ((24. + 24., line.ceil() + 24.), 12.));
        assert_eq!(framed.plate.matches('Q').count(), 4);
        // Lines of other widths have one outline, an empty line parts it.
        let corners = |words: &str| lay(&text(words, Look::Opaque, Align::Left), &wide).plate.matches('Q').count();
        assert_eq!((corners("a\naaaaaa"), corners("aaaaaa\naaaaaaa"), corners("a\n\na")), (6, 4, 8));
    }

    #[test]
    fn long_lines_are_broken_and_the_caret_finds_its_place() {
        // Every sign is 12 wide.
        let wide = |words: &str, _: Face| words.chars().count() as f32 * 0.4;
        let broken = |text: &str| wrapped(text, 30., Face::Monospace, 60., &wide);
        assert_eq!(broken("ab cde f\ngh"), ("ab\ncde f\ngh".into(), vec![]));
        assert_eq!(broken("abcdefg hi"), ("abcde\nfg hi".into(), vec![5]));
        assert_eq!(broken("a bcdefghijkl"), ("a\nbcdef\nghijk\nl".into(), vec![7, 12]));
        let text = text("ab\nabcd😀", Look::Plain, Align::Right);
        let laid = lay(&text, &wide);
        for offset_ in [0, 1, 2, 3, 5, 7, 11] {
            let (line, x) = caret(&text, &laid, offset_, &wide);
            assert_eq!(offset(&text, &laid, (x + 1., laid.lines[line].top + 5.), &wide), offset_);
        }
        assert_eq!(caret(&text, &laid, 11, &wide).0, 1);
        assert_eq!(offset(&text, &laid, (-50., 900.), &wide), 3);
    }

    #[test]
    fn words_are_seen_on_their_plate() {
        assert_eq!((text_color(0xffffff, Look::Framed), text_color(0x3051e3, Look::Framed)), (0, 0xffffff));
        assert_eq!((plate_color(0xffffff, Look::Opaque), plate_color(0, Look::Opaque)), (Some((0, 1.)), Some((0xffffff, 1.))));
        assert_eq!((plate_color(1, Look::Plain), text_color(1, Look::Plain)), (None, 1));
    }
}
