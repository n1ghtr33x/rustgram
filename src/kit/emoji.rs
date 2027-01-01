//! Emoji as pictures, from the same sprite sheets as Telegram Desktop.
//!
//! Text is laid out with an empty glyph where an emoji belongs. The stand-in
//! takes exactly as many bytes as the emoji, so offsets into the original text
//! stay valid, and the picture is painted over it.

use crate::media::motion::Motions;
use gpui::{
    AnyElement, App, Bounds, Corners, FontWeight, HighlightStyle, Img, Pixels, Point, RenderImage, StyledText,
    TextAlign, TextLayout, TextRun, Window, canvas, combine_highlights, div, img, point, prelude::*, px, size,
};
use image::{Frame, RgbaImage, imageops::FilterType};
use smallvec::SmallVec;
use std::{
    collections::HashMap,
    ops::Range,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
};
use unicode_segmentation::UnicodeSegmentation;

pub const FAMILY: &str = "Rustgram Emoji";
pub const HOLDER: &str = "\u{E000}";
/// Zero-width in our font.
const FILLER: &str = "a";
const CELL: u32 = 72;
const COLUMNS: u32 = 32;
const PER_SHEET: usize = 512;

static SHEETS: [&[u8]; 8] = [
    include_bytes!("../../assets/emoji/emoji_1.webp"),
    include_bytes!("../../assets/emoji/emoji_2.webp"),
    include_bytes!("../../assets/emoji/emoji_3.webp"),
    include_bytes!("../../assets/emoji/emoji_4.webp"),
    include_bytes!("../../assets/emoji/emoji_5.webp"),
    include_bytes!("../../assets/emoji/emoji_6.webp"),
    include_bytes!("../../assets/emoji/emoji_7.webp"),
    include_bytes!("../../assets/emoji/emoji_8.webp"),
];

struct Table {
    list: Vec<&'static str>,
    /// Picker contents; the last category joins symbols and flags.
    categories: [Vec<u16>; 7],
    /// Keys have no variation selectors.
    index: HashMap<String, u16>,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut table = Table {
            list: Vec::new(),
            categories: Default::default(),
            index: HashMap::new(),
        };
        for (i, line) in include_str!("../../assets/emoji/list.txt").lines().enumerate() {
            let (tag, emoji) = line.split_once('\t').expect("generated list");
            if let Ok(category) = tag.parse::<usize>() {
                table.categories[category.min(6)].push(i as u16);
            }
            table.index.insert(emoji.replace('\u{FE0F}', ""), i as u16);
            table.list.push(emoji);
        }
        table
    })
}

pub fn categories() -> &'static [Vec<u16>; 7] {
    &table().categories
}

pub fn symbol(index: u16) -> &'static str {
    table().list[index as usize]
}

/// Whether an emoji has one of the five tones of skin
fn toned(index: usize) -> bool {
    table().list.get(index).is_some_and(|emoji| emoji.contains(|ch| ('\u{1F3FB}'..='\u{1F3FF}').contains(&ch)))
}

/// The same emoji without its tone: nonColoredId
pub fn plain(index: u16) -> u16 {
    // The ones with a tone follow it.
    (0..=index).rev().find(|index| !toned(*index as usize)).unwrap_or(index)
}

/// An emoji without a tone and the same in the five tones, if it can have
/// them: One::variant
pub fn tones(plain: u16) -> Option<[u16; 6]> {
    let first = plain as usize;
    if toned(first) {
        return None;
    }
    let step = match (first + 1..).take_while(|index| toned(*index)).count() {
        0 => return None,
        // Two people come in every pair of tones; here both have the same one.
        25 => 6,
        _ => 1,
    };
    Some(std::array::from_fn(|tone| plain + if tone == 0 { 0 } else { 1 + (tone as u16 - 1) * step }))
}

fn find(grapheme: &str) -> Option<u16> {
    // Digits, "©" and "™" are emoji only with an explicit selector.
    if grapheme.len() < HOLDER.len() || grapheme == "™" {
        return None;
    }
    let index = &table().index;
    if grapheme.contains('\u{FE0F}') {
        index.get(&grapheme.replace('\u{FE0F}', "")).copied()
    } else {
        index.get(grapheme).copied()
    }
}

/// Text with stand-ins, and the emoji by their byte offsets.
pub struct Prepared {
    pub text: String,
    pub emoji: Vec<(Range<usize>, u16)>,
}

pub fn prepare(text: &str) -> Prepared {
    let mut prepared = Prepared { text: String::with_capacity(text.len()), emoji: Vec::new() };
    // Everything below the punctuation blocks can only start a keycap or "©".
    if !text.chars().any(|ch| ch >= '\u{200D}') {
        prepared.text.push_str(text);
        return prepared;
    }
    for grapheme in text.graphemes(true) {
        let start = prepared.text.len();
        match find(grapheme) {
            Some(index) => {
                prepared.text.push_str(HOLDER);
                for _ in HOLDER.len()..grapheme.len() {
                    prepared.text.push_str(FILLER);
                }
                prepared.emoji.push((start..prepared.text.len(), index));
            }
            None => prepared.text.push_str(grapheme),
        }
    }
    prepared
}

impl Prepared {
    /// Splits one style into runs that use the emoji font where needed.
    pub fn runs(&self, base: TextRun) -> Vec<TextRun> {
        let mut runs = Vec::new();
        let mut at = 0;
        for (range, _) in &self.emoji {
            if range.start > at {
                runs.push(TextRun { len: range.start - at, ..base.clone() });
            }
            let mut run = TextRun { len: range.len(), ..base.clone() };
            run.font = gpui::font(FAMILY);
            runs.push(run);
            at = range.end;
        }
        if at < self.text.len() || runs.is_empty() {
            runs.push(TextRun { len: self.text.len() - at, ..base });
        }
        runs
    }
}

/// Every emoji in a text, in order
pub fn all(text: &str) -> Vec<String> {
    text.graphemes(true).filter(|part| find(part).is_some()).map(String::from).collect()
}

/// The emoji of a message that has nothing else, if there are at most three.
pub fn isolated(text: &str) -> Option<Vec<u16>> {
    let found: Option<Vec<u16>> = text.trim().graphemes(true).take(4).map(find).collect();
    found.filter(|found| (1..=3).contains(&found.len()))
}

/// Paints an emoji whose stand-in ends at `end`, the top right of its glyph.
/// The end is used because the start of a wrapped line is ambiguous.
pub fn paint(
    index: u16,
    end: Point<Pixels>,
    font_size: Pixels,
    line_height: Pixels,
    window: &mut Window,
) {
    let side = place(end, font_size, line_height).size.width.as_f32();
    let picture = sprite(index, side, window.scale_factor());
    paint_own(picture, end, font_size, line_height, window);
}

/// Paints another picture in the same place.
pub fn paint_own(
    picture: Arc<RenderImage>,
    end: Point<Pixels>,
    font_size: Pixels,
    line_height: Pixels,
    window: &mut Window,
) {
    let bounds = place(end, font_size, line_height);
    let _ = window.paint_image(bounds, bounds, Corners::default(), picture, 0, false);
}

pub fn place(end: Point<Pixels>, font_size: Pixels, line_height: Pixels) -> Bounds<Pixels> {
    let unit = font_size.as_f32() / 13.;
    let side = (18. * unit).round();
    let origin = point(
        px((end.x.as_f32() - 19. * unit).round()),
        end.y + px(((line_height.as_f32() - side) / 2.).round()),
    );
    Bounds::new(origin, size(px(side), px(side)))
}

/// A custom emoji in a line: where it stands and what is played there.
#[derive(Clone)]
pub struct Own {
    pub range: Range<usize>,
    pub file: i32,
    pub path: PathBuf,
    pub motions: Motions,
}

/// Text in the inherited style with emoji pictures.
pub fn text(content: &str) -> AnyElement {
    text_with(content, Vec::new())
}

/// The same, where some of the emoji are custom ones.
pub fn text_with(content: &str, own: Vec<Own>) -> AnyElement {
    laid(prepare(content), Vec::new(), own)
}

/// The words of a language where those between two pairs of stars are bold: tr::rich
pub fn rich(content: &str) -> AnyElement {
    let (all, strong) = marked(content);
    laid(all, strong, Vec::new())
}

fn marked(content: &str) -> (Prepared, Vec<Range<usize>>) {
    let (mut all, mut strong) = (Prepared { text: String::new(), emoji: Vec::new() }, Vec::new());
    for (i, part) in content.split("**").enumerate() {
        let Prepared { text, emoji } = prepare(part);
        let from = all.text.len();
        all.text += &text;
        all.emoji.extend(emoji.into_iter().map(|(range, index)| (range.start + from..range.end + from, index)));
        if i % 2 == 1 {
            strong.push(from..all.text.len());
        }
    }
    (all, strong)
}

fn laid(Prepared { text, emoji }: Prepared, strong: Vec<Range<usize>>, own: Vec<Own>) -> AnyElement {
    let bold = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..HighlightStyle::default() };
    let strong = strong.into_iter().map(|range| (range, bold));
    if emoji.is_empty() {
        return StyledText::new(text).with_highlights(strong).into_any_element();
    }
    let plain = emoji.iter().map(|(range, _)| (range.clone(), HighlightStyle::default()));
    let styled = StyledText::new(text)
        .with_highlights(combine_highlights(plain, strong))
        .with_font_family_overrides(emoji.iter().map(|(r, _)| (r.clone(), FAMILY.into())));
    let layout = styled.layout().clone();
    let pictures = canvas(
        |_, _, _| (),
        move |_, _, window: &mut Window, _: &mut App| {
            let style = window.text_style();
            let font_size = style.font_size.to_pixels(window.rem_size());
            let shown = layout.text();
            for (range, index) in &emoji {
                let glyph = range.start..range.start + HOLDER.len();
                // Truncated text ends before the emoji that did not fit.
                if shown.get(glyph.clone()) == Some(HOLDER)
                    && let Some(mut end) = layout.position_for_index(glyph.end)
                {
                    end.x += aligned(&layout, &shown, glyph.end, style.text_align);
                    let height = layout.line_height();
                    let bounds = place(end, font_size, height);
                    // Long lists are drawn whole; only what is seen is played.
                    let seen = window.content_mask().bounds.intersects(&bounds);
                    let side = bounds.size.width.as_f32() * window.scale_factor();
                    let own = own.iter().filter(|_| seen).find(|own| own.range.contains(&range.start));
                    match own.and_then(|own| own.motions.show(own.file, &own.path, (side, side))) {
                        Some(frame) => paint_own(frame, end, font_size, height, window),
                        None => paint(*index, end, font_size, height, window),
                    }
                }
            }
        },
    );
    div().relative().child(styled).child(pictures.absolute().size_0()).into_any_element()
}

/// How far the row with a byte of the text is moved by the alignment, which
/// `position_for_index` knows nothing about.
fn aligned(layout: &TextLayout, text: &str, at: usize, align: TextAlign) -> Pixels {
    let part = match align {
        TextAlign::Left => return px(0.),
        TextAlign::Center => 0.5,
        TextAlign::Right => 1.,
    };
    let Some(line) = layout.line_layout_for_index(at) else { return px(0.) };
    let at = at - text[..at].rfind('\n').map_or(0, |end| end + 1);
    let breaks = line.wrap_boundaries.iter().map(|wrap| {
        let glyph = &line.unwrapped_layout.runs[wrap.run_ix].glyphs[wrap.glyph_ix];
        (glyph.index, glyph.position.x)
    });
    let row = row_width(breaks, line.unwrapped_layout.width, at);
    (layout.bounds().size.width - row) * part
}

/// The width of the row with a byte in it. `breaks` are the first bytes of the
/// next rows and where they stand in the line before it is wrapped.
fn row_width(breaks: impl Iterator<Item = (usize, Pixels)>, width: Pixels, at: usize) -> Pixels {
    let mut from = px(0.);
    for (index, x) in breaks {
        if at <= index {
            return x - from;
        }
        from = x;
    }
    width - from
}

/// One emoji as an element.
pub fn picture(index: u16, side: f32, scale: f32) -> Img {
    img(sprite(index, side, scale)).flex_none().w(px(side)).h(px(side))
}

type Sheet = Arc<OnceLock<Vec<Arc<RenderImage>>>>;

/// Sheets cut into sprites, by sheet number and sprite size in device pixels.
static CUT: Mutex<Option<HashMap<(usize, u32), Sheet>>> = Mutex::new(None);

pub fn sprite(index: u16, side: f32, scale: f32) -> Arc<RenderImage> {
    let (sheet, cell) = (index as usize / PER_SHEET, index as usize % PER_SHEET);
    sprites(sheet, (side * scale).round().max(1.) as u32)[cell].clone()
}

fn sprites(sheet: usize, side: u32) -> Vec<Arc<RenderImage>> {
    let slot = {
        let mut cut = CUT.lock().unwrap_or_else(|e| e.into_inner());
        cut.get_or_insert_default().entry((sheet, side)).or_default().clone()
    };
    slot.get_or_init(|| cut_sheet(sheet, side)).clone()
}

fn cut_sheet(sheet: usize, side: u32) -> Vec<Arc<RenderImage>> {
    let mut image =
        image::load_from_memory(SHEETS[sheet]).expect("bundled emoji sheets are valid").to_rgba8();
    // Premultiplied while resizing, or transparent pixels would darken the edges.
    // GPUI expects BGRA.
    for pixel in image.pixels_mut() {
        let [r, g, b, a] = pixel.0.map(u32::from);
        pixel.0 = [b * a / 255, g * a / 255, r * a / 255, a].map(|v| v as u8);
    }
    let (columns, rows) = (COLUMNS, image.height() / CELL);
    (0..columns * rows)
        .map(|i| {
            let (x, y) = (i % columns * CELL, i / columns * CELL);
            let cell = image::imageops::crop_imm(&image, x, y, CELL, CELL);
            let mut small: RgbaImage = if side == CELL {
                cell.to_image()
            } else {
                image::imageops::resize(&*cell, side, side, FilterType::Triangle)
            };
            for pixel in small.pixels_mut() {
                let [b, g, r, a] = pixel.0.map(u32::from);
                if a > 0 {
                    pixel.0 = [b, g, r, a * a / 255].map(|v| (v * 255 / a).min(255) as u8);
                }
            }
            let frames: SmallVec<[Frame; 1]> = SmallVec::from_elem(Frame::new(small), 1);
            Arc::new(RenderImage::new(frames))
        })
        .collect()
}

/// Cuts the sizes used by text and the picker ahead of time, off the main thread.
pub fn warm_up(scale: f32) {
    std::thread::spawn(move || {
        for side in [18f32, 24.] {
            for sheet in 0..SHEETS.len() {
                sprites(sheet, (side * scale).round() as u32);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stars_make_words_bold() {
        let marked = |text| {
            let (all, strong) = super::marked(text);
            (all.text, all.emoji.len(), strong)
        };
        assert_eq!(marked("Так **исчезло** оно"), ("Так исчезло оно".into(), 0, vec![7..21]));
        assert_eq!(marked("Просто"), ("Просто".into(), 0, vec![]));
        assert_eq!(marked("**🔥** и 🔥").1, 2);
    }

    #[test]
    fn a_wrapped_row_has_its_own_width() {
        let width = |at| row_width([(10, px(50.)), (20, px(90.))].into_iter(), px(100.), at).as_f32();
        // An emoji that ends a row still belongs to it.
        assert_eq!([0, 10, 11, 20, 21].map(width), [50., 50., 40., 40., 10.]);
        assert_eq!(row_width(std::iter::empty(), px(100.), 5), px(100.));
    }

    #[test]
    fn stand_ins_keep_byte_offsets() {
        let source = "Да 👍🏿, 👨\u{200D}👩\u{200D}👧 и ❤️!";
        let prepared = prepare(source);
        assert_eq!(prepared.text.len(), source.len());
        let found: Vec<&str> = prepared.emoji.iter().map(|(r, _)| &source[r.clone()]).collect();
        assert_eq!(found, ["👍🏿", "👨\u{200D}👩\u{200D}👧", "❤️"]);
        assert!(prepared.text.ends_with('!'));
    }

    #[test]
    fn plain_text_is_untouched() {
        for source in ["Привет 123", "© 2026 ™", "«ёлка» — да…"] {
            let prepared = prepare(source);
            assert_eq!(prepared.text, source);
            assert!(prepared.emoji.is_empty());
        }
    }

    #[test]
    fn runs_cover_the_text() {
        let base = TextRun {
            len: 0,
            font: gpui::font("Open Sans"),
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        for source in ["", "а", "😀", "😀😀", "а😀б"] {
            let prepared = prepare(source);
            let total: usize = prepared.runs(base.clone()).iter().map(|run| run.len).sum();
            assert_eq!(total, source.len());
        }
    }

    #[test]
    fn only_short_emoji_messages_are_isolated() {
        assert_eq!(isolated("😀").map(|e| e.len()), Some(1));
        assert_eq!(isolated("😀🔥❤️").map(|e| e.len()), Some(3));
        assert_eq!(isolated("😀🔥❤️👍"), None);
        assert_eq!(isolated("да 😀"), None);
        assert_eq!(isolated(""), None);
    }

    #[test]
    fn hands_and_pairs_have_five_tones() {
        let all = |emoji: &str| tones(find(emoji).unwrap()).map(|tones| tones.map(symbol));
        assert_eq!(all("👋"), Some(["👋", "👋🏻", "👋🏼", "👋🏽", "👋🏾", "👋🏿"]));
        assert_eq!(all("🤝"), Some(["🤝", "🤝🏻", "🤝🏼", "🤝🏽", "🤝🏾", "🤝🏿"]));
        assert_eq!((all("😀"), all("👋🏽")), (None, None));
        assert_eq!(["👋🏽", "👋", "😀"].map(|emoji| symbol(plain(find(emoji).unwrap()))), ["👋", "👋", "😀"]);
    }

    #[test]
    fn every_emoji_has_a_sprite() {
        let last = image::load_from_memory(SHEETS[7]).unwrap();
        let room = 7 * PER_SHEET + (last.height() / CELL * COLUMNS) as usize;
        assert!(table().list.len() <= room);
        assert!(categories().iter().all(|category| !category.is_empty()));
    }
}
