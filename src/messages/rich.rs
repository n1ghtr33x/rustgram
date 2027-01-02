//! The text of a message: formatting, links, spoilers and selecting with the mouse.
//!
//! Every offset counts bytes of the original text. Emoji stand-ins keep them valid.

use crate::kit::lang::t;
use crate::{
    kit::{anim, emoji::{self, Prepared}, input::words::{paragraph, sign}, particles},
    messages::{code, history::Places},
    kit::{icons::icon, tooltip::tip_where},
    ui::{FONT, Rustgram},
};
use gpui::{
    AnyElement, App, Bounds, CursorStyle, DispatchPhase, Div, FontStyle, FontWeight, HitboxBehavior,
    Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, RenderImage,
    StrikethroughStyle, StyledText, TextLayout, TextRun, UnderlineStyle, WeakEntity, Window,
    canvas, div, fill, point, prelude::*, px, size,
};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    ops::Range,
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::Instant,
};

const LINE: f32 = 18.;
const MONO: &str = "Consolas";
/// historyQuoteStyle: outline and padding on the left, padding on the right,
/// padding above and below together, and the space to other text.
const QUOTE_LEFT: f32 = 10.;
const QUOTE_RIGHT: f32 = 20.;
const QUOTE_TALL: f32 = 4.;
const QUOTE_SKIP: f32 = 4.;
const PRE_HEADER: f32 = 20.;
/// Lines of a folded quote
const FOLDED: usize = 3;

/// The size of the text in messages, chosen in the settings
static SIZE: AtomicU32 = AtomicU32::new(13);

pub fn set_size(size: u32) {
    SIZE.store(size, Ordering::Relaxed);
}

fn text_size() -> f32 {
    SIZE.load(Ordering::Relaxed) as f32
}

/// Height of a line of a message
pub fn line_height() -> f32 {
    (text_size() * LINE / 13.).round()
}

#[derive(Clone, Debug, PartialEq)]
pub enum Kind {
    Bold,
    Italic,
    Underline,
    Strike,
    Spoiler,
    Code,
    /// A block of code and its language
    Pre(String),
    /// Whether only its first lines are shown until it is clicked
    Quote(bool),
    Link(Link),
    /// A custom emoji by its id
    Custom(i64),
}

/// What a click on a part of the text does.
#[derive(Clone, Debug, PartialEq)]
pub enum Link {
    /// The address is what the text says.
    Url(String),
    /// The address is hidden behind other words.
    Hidden(String),
    Mention(String),
    User(i64),
    Tag(String),
    Command(String),
    Email(String),
    Phone(String),
    /// A moment of the film or sound, in seconds
    Time(i32),
}

impl Link {
    /// What is worth copying.
    pub fn address(&self) -> Option<String> {
        match self {
            Self::User(_) | Self::Time(_) => None,
            Self::Url(text) | Self::Hidden(text) | Self::Mention(text) | Self::Tag(text)
            | Self::Command(text) | Self::Email(text) | Self::Phone(text) => Some(text.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Entity {
    pub range: Range<usize>,
    pub kind: Kind,
}

/// How much a step of the mouse takes: TextSelectType.
#[derive(Clone, Copy, Default, Debug, PartialEq)]
enum Unit {
    #[default]
    Letters,
    Words,
    Paragraphs,
}

impl Unit {
    /// What is taken with an offset: String::adjustSelection.
    fn around(self, text: &str, entities: &[Entity], at: usize) -> Range<usize> {
        match self {
            Self::Letters => at..at,
            Self::Words => word(text, at),
            // Full selection of monospace entity
            Self::Paragraphs => entities
                .iter()
                .filter(|entity| matches!(entity.kind, Kind::Code | Kind::Pre(_)) && entity.range.contains(&at))
                .map(|entity| entity.range.clone())
                .find(|range| text.get(range.clone()).is_some())
                .unwrap_or_else(|| paragraph(text, at)),
        }
    }
}

/// The selection and what else depends on the mouse, shared with the rows of the chat.
#[derive(Default)]
pub struct Selecting {
    /// Chat and message
    key: (i64, i64),
    anchor: usize,
    head: usize,
    pressed: bool,
    moved: bool,
    /// What the press took; dragging on never makes it smaller
    word: Range<usize>,
    unit: Unit,
    /// The spoilers that have been opened, and when
    revealed: HashMap<Secret, Instant>,
    /// Folded quotes that have been opened, by message and place
    opened: HashSet<((i64, i64), usize)>,
    /// The middle button has gone down on a text, and not only up: a chat
    /// keeps its press to scroll by itself.
    middle: bool,
    /// The link under the last right click
    link: Option<((i64, i64), Link)>,
    /// Where the button went down on what is selected: MouseAction::PrepareDrag
    lifted: Option<Point<Pixels>>,
}

/// startDragDistance: so far selected words are pulled before they leave
const LIFT: f64 = 10.;

pub type Selected = Rc<RefCell<Selecting>>;

/// What a message hides: another text or another photo in it is another
/// secret, so what comes with an edit is closed again.
pub type Secret = ((i64, i64), u64);

pub fn secret(key: (i64, i64), what: impl Hash) -> Secret {
    let mut print = DefaultHasher::new();
    what.hash(&mut print);
    (key, print.finish())
}

impl Selecting {
    fn range(&self) -> Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }

    pub fn clear(&mut self) {
        (self.anchor, self.head, self.pressed) = (0, 0, false);
    }

    /// Whether the left button is held on a text that it selects.
    pub fn is_held(&self) -> bool {
        self.pressed && self.moved
    }

    /// Selects as far as `caret`. Returns whether that is something new.
    fn reach(&mut self, text: &str, entities: &[Entity], caret: usize) -> bool {
        let ends = extend(&self.word, &self.unit.around(text, entities, caret));
        if (self.anchor, self.head) == ends {
            return false;
        }
        (self.anchor, self.head) = ends;
        self.moved = true;
        true
    }

    /// An arrow, Home or End with Shift moves the end that was dragged:
    /// KeyboardTextSelection::extend. Returns whether anything is selected.
    pub fn stretch(&mut self, text: &str, key: &str, by_word: bool) -> bool {
        if self.pressed || text.get(self.range()).is_none_or(str::is_empty) {
            return false;
        }
        self.head = match key {
            "home" => 0,
            "end" => text.len(),
            _ => step(text, self.head, key == "right", by_word),
        };
        true
    }

    /// The selected part of a message.
    pub fn picked(&self, key: (i64, i64), text: &str) -> Option<String> {
        self.picked_range(key, text).map(|range| text[range].to_string())
    }

    pub fn picked_range(&self, key: (i64, i64), text: &str) -> Option<Range<usize>> {
        if self.key != key {
            return None;
        }
        // The message may have been edited since.
        text.get(self.range()).filter(|part| !part.is_empty()).map(|_| self.range())
    }

    pub fn key(&self) -> (i64, i64) {
        self.key
    }

    pub fn reveal(&mut self, secret: Secret) {
        self.revealed.entry(secret).or_insert_with(Instant::now);
    }

    /// How much of the particles over a spoiler is left: they fade in
    /// fadeWrapDuration, and what is under them comes up as they do.
    pub fn veil(&self, secret: Secret) -> f32 {
        self.revealed.get(&secret).map_or(1., |since| 1. - anim::progress(*since, 200))
    }

    pub fn is_open(&self, key: (i64, i64), quote: usize) -> bool {
        self.opened.contains(&(key, quote))
    }

    fn fold(&mut self, key: (i64, i64), quote: usize) {
        if !self.opened.remove(&(key, quote)) {
            self.opened.insert((key, quote));
        }
    }

    pub fn link(&self, key: (i64, i64)) -> Option<Link> {
        self.link.as_ref().filter(|(at, _)| *at == key).map(|(_, link)| link.clone())
    }
}

#[derive(Clone, Copy)]
pub struct Look {
    pub text: Hsla,
    pub link: Hsla,
    pub mono: Hsla,
    /// The line beside quotes
    pub bar: Hsla,
    pub selection: Hsla,
}

#[derive(Clone, Debug, PartialEq)]
enum Shape {
    Plain,
    Quote(bool),
    Pre(String),
}

/// Splits a text into paragraphs, quotes and blocks of code. The line breaks
/// around the latter are part of their look.
fn blocks(text: &str, entities: &[Entity]) -> Vec<(Range<usize>, Shape)> {
    let mut special: Vec<(Range<usize>, Shape)> = entities
        .iter()
        .filter_map(|entity| {
            let shape = match &entity.kind {
                Kind::Quote(folded) => Shape::Quote(*folded),
                Kind::Pre(language) => Shape::Pre(language.clone()),
                _ => return None,
            };
            let inside = text.get(entity.range.clone())?;
            let start = entity.range.start;
            Some((start..start + inside.trim_end_matches('\n').len(), shape))
        })
        .filter(|(range, _)| !range.is_empty())
        .collect();
    special.sort_by_key(|(range, _)| range.start);
    let mut found = Vec::new();
    let mut at = 0;
    let plain = |from: usize, to: usize, last: bool, found: &mut Vec<_>| {
        let mut range = from..to;
        if from > 0 && text[range.clone()].starts_with('\n') {
            range.start += 1;
        }
        if !last && text[range.clone()].ends_with('\n') {
            range.end -= 1;
        }
        if !range.is_empty() {
            found.push((range, Shape::Plain));
        }
    };
    for (range, shape) in special {
        if range.start < at {
            continue;
        }
        plain(at, range.start, false, &mut found);
        at = range.end;
        found.push((range, shape));
    }
    plain(at, text.len(), true, &mut found);
    found
}

/// The style of every part of a block.
fn runs(
    prepared: &Prepared,
    start: usize,
    entities: &[Entity],
    look: &Look,
    shape: &Shape,
    // How much of the particles is over the spoilers
    veil: f32,
) -> Vec<TextRun> {
    let len = prepared.text.len();
    let mut cuts = vec![0, len];
    for entity in entities {
        cuts.extend([entity.range.start, entity.range.end].map(|at| at.saturating_sub(start).min(len)));
    }
    cuts.extend(prepared.emoji.iter().flat_map(|(range, _)| [range.start, range.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let tokens = match shape {
        Shape::Pre(language) => code::tokens(&prepared.text, language),
        _ => Vec::new(),
    };
    cuts.extend(tokens.iter().flat_map(|(range, _)| [range.start, range.end]));
    cuts.sort_unstable();
    cuts.dedup();
    let line = |color| Some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: false });
    let run = |cut: &[usize]| {
        let (from, to) = (cut[0], cut[1]);
        let mut run = TextRun {
            len: to - from,
            font: gpui::font(FONT),
            color: look.text,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        if matches!(shape, Shape::Pre(_)) {
            run.font = gpui::font(MONO);
            run.color = match tokens.iter().find(|(range, _)| range.contains(&from)) {
                Some((_, token)) => token.color(look.text),
                None if tokens.is_empty() => look.mono,
                None => look.text,
            };
        }
        let mut covered = 0.;
        let here = entities
            .iter()
            .filter(|entity| entity.range.start <= start + from && entity.range.end >= start + to);
        for entity in here {
            match &entity.kind {
                Kind::Bold => run.font.weight = FontWeight::SEMIBOLD,
                Kind::Italic => run.font.style = FontStyle::Italic,
                Kind::Underline => run.underline = line(run.color),
                Kind::Strike => {
                    run.strikethrough =
                        Some(StrikethroughStyle { thickness: px(1.), color: Some(run.color) })
                }
                Kind::Spoiler => covered = veil,
                Kind::Code => {
                    run.font.family = MONO.into();
                    run.color = look.mono;
                }
                Kind::Link(_) => run.color = look.link,
                Kind::Pre(_) | Kind::Quote(_) | Kind::Custom(_) => {}
            }
        }
        if prepared.emoji.iter().any(|(range, _)| range.contains(&from)) {
            run.font = gpui::font(emoji::FAMILY);
        }
        if covered == 1. {
            (run.underline, run.strikethrough) = (None, None);
        }
        if covered > 0. {
            let clear = move |color: Hsla| color.opacity(1. - covered);
            run.color = run.color.opacity(1. - covered);
            run.underline = run.underline.map(|line| UnderlineStyle { color: line.color.map(clear), ..line });
            run.strikethrough = run.strikethrough.map(|line| StrikethroughStyle { color: line.color.map(clear), ..line });
        }
        run
    };
    cuts.windows(2).map(run).collect()
}

/// The style of a text that is being written. Nothing is hidden there.
pub fn field_runs(prepared: &Prepared, entities: &[Entity], look: &Look) -> Vec<TextRun> {
    let shown: Vec<Entity> = entities
        .iter()
        .map(|entity| match entity.kind {
            Kind::Pre(_) => Entity { range: entity.range.clone(), kind: Kind::Code },
            _ => entity.clone(),
        })
        .collect();
    let mut runs = runs(prepared, 0, &shown, look, &Shape::Plain, 0.);
    let mut at = 0;
    for run in &mut runs {
        let plate = entities.iter().any(|entity| {
            matches!(entity.kind, Kind::Spoiler | Kind::Quote(_)) && entity.range.contains(&at)
        });
        run.background_color = plate.then_some(look.bar);
        at += run.len;
    }
    runs
}

/// How much room a text takes.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Room {
    pub widest: f32,
    /// Width of the last line, or infinity when nothing may follow it
    pub last: f32,
    pub lines: usize,
    /// Height of everything besides the lines
    pub extra: f32,
    /// Where the folded quotes start that have more lines than are shown
    pub long: Vec<usize>,
}

pub fn measure(
    key: (i64, i64),
    text: &str,
    entities: &[Entity],
    max: f32,
    selected: &Selected,
    window: &Window,
) -> Room {
    let black = gpui::black();
    let look = Look { text: black, link: black, mono: black, bar: black, selection: black };
    let blocks = blocks(text, entities);
    let mut room = Room::default();
    for (i, (range, shape)) in blocks.iter().enumerate() {
        let side = if *shape == Shape::Plain { 0. } else { QUOTE_LEFT + QUOTE_RIGHT };
        let prepared = emoji::prepare(&text[range.clone()]);
        let runs = runs(&prepared, range.start, entities, &look, shape, 0.);
        let lines = window
            .text_system()
            .shape_text(prepared.text.clone().into(), px(text_size()), &runs, Some(px(max - side)), None)
            .unwrap_or_default();
        let widest = lines.iter().fold(0f32, |w, line| w.max(line.width().as_f32()));
        room.widest = room.widest.max(widest.ceil() + side);
        let count = lines.iter().map(|line| line.wrap_boundaries().len() + 1).sum::<usize>();
        let long = *shape == Shape::Quote(true) && count > FOLDED;
        if long {
            room.long.push(range.start);
        }
        let closed = long && !selected.borrow().is_open(key, range.start);
        room.lines += if closed { FOLDED } else { count };
        room.last = lines
            .last()
            .and_then(|line| line.position_for_index(line.len(), px(line_height())))
            .map_or(0., |at| at.x.as_f32().ceil());
        if *shape != Shape::Plain {
            room.last = f32::INFINITY;
            room.extra += QUOTE_TALL;
        }
        if matches!(shape, Shape::Pre(_)) {
            room.extra += PRE_HEADER;
        }
        if i > 0 {
            room.extra += QUOTE_SKIP;
        }
    }
    room
}

/// A laid out block: its place in the text and its emoji.
struct Laid {
    range: Range<usize>,
    layout: TextLayout,
    emoji: Vec<(Range<usize>, u16)>,
    /// Only the first lines are shown
    closed: bool,
}

/// The rectangles over a part of a text that is drawn, one for each line down
/// to `bottom`.
pub fn rects(layout: &TextLayout, part: Range<usize>, bottom: Pixels) -> Vec<Bounds<Pixels>> {
    let (from, to) = (part.start, part.end);
    let (area, line) = (layout.bounds(), layout.line_height());
    let text = layout.text();
    // A part that was found in what the text was before an edit
    if !text.is_char_boundary(from) || !text.is_char_boundary(to) {
        return Vec::new();
    }
    let (Some(mut first), Some(last)) =
        (layout.position_for_index(from), layout.position_for_index(to))
    else {
        return Vec::new();
    };
    // The end of a line and the start of the next one are the same offset.
    let next = from + text[from..].chars().next().map_or(0, char::len_utf8);
    if let Some(next) = layout.position_for_index(next)
        && next.y > first.y + line / 2.
        && !text[from..].starts_with('\n')
    {
        first = point(area.left(), next.y);
    }
    let mut found = Vec::new();
    let mut y = first.y;
    while y < last.y + line / 2. && y < bottom - line / 2. {
        let left = if y == first.y { first.x } else { area.left() };
        let right = if y > last.y - line / 2. { last.x } else { area.right() };
        if right > left {
            found.push(Bounds::new(point(left, y), size(right - left, line)));
        }
        y += line;
    }
    found
}

impl Laid {
    fn bottom(&self) -> Pixels {
        let area = self.layout.bounds();
        if self.closed { area.top() + self.layout.line_height() * FOLDED as f32 } else { area.bottom() }
    }

    /// The rectangles that cover a part of the block, given in the whole text.
    fn cover(&self, part: &Range<usize>) -> Vec<Bounds<Pixels>> {
        let from = part.start.max(self.range.start);
        let to = part.end.min(self.range.end);
        if from >= to {
            return Vec::new();
        }
        rects(&self.layout, from - self.range.start..to - self.range.start, self.bottom())
    }

    /// The nearest place for a cursor, and the character under the mouse, if any.
    fn at(&self, mouse: Point<Pixels>) -> (usize, Option<usize>) {
        let len = self.range.len();
        let mouse_on_line = |index: usize| {
            self.layout.position_for_index(index).map_or(px(0.), |at| at.x)
        };
        let (index, hit) = match self.layout.index_for_position(mouse) {
            Ok(index) => (index.min(len), true),
            Err(index) => (index.min(len), false),
        };
        let text = self.layout.text();
        let mut index = index;
        while !text.is_char_boundary(index) {
            index -= 1;
        }
        let emoji = self.emoji.iter().find(|(range, _)| range.contains(&index));
        let (start, glyph, end) = match emoji {
            Some((range, _)) => (range.start, range.start + emoji::HOLDER.len(), range.end),
            None => {
                let end = index + text[index..].chars().next().map_or(0, char::len_utf8);
                (index, end, end)
            }
        };
        if !hit {
            // Past the end of a line, or before its start.
            let caret = if emoji.is_some() && index > start { end } else { start };
            return (self.range.start + caret, None);
        }
        let (left, right) = (mouse_on_line(start), mouse_on_line(glyph));
        let caret = if right > left && mouse.x > (left + right) / 2. { end } else { start };
        (self.range.start + caret, Some(self.range.start + start))
    }
}

fn find(laid: &[Laid], mouse: Point<Pixels>) -> (usize, Option<usize>) {
    let block = laid.iter().find(|laid| mouse.y <= laid.bottom()).or(laid.last());
    block.map_or((0, None), |block| block.at(mouse))
}

/// HistoryWidget::clampMousePosition: a pointer that has left what is seen of
/// the chat selects as far as its edge.
fn within(mouse: Point<Pixels>, view: Bounds<Pixels>) -> Point<Pixels> {
    point(mouse.x, mouse.y.min(view.bottom() - px(1.)).max(view.top()))
}

fn part(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// One sign further or back, or over what parts words and then a word.
fn step(text: &str, at: usize, forward: bool, by_word: bool) -> usize {
    match (forward, by_word) {
        (_, false) => sign(text, at, forward),
        (true, true) => text.len() - text[at..].trim_start_matches(|ch| !part(ch)).trim_start_matches(part).len(),
        (false, true) => text[..at].trim_end_matches(|ch| !part(ch)).trim_end_matches(part).len(),
    }
}

/// The word around an offset.
fn word(text: &str, at: usize) -> Range<usize> {
    let (before, after) = text.split_at(at);
    let start = before.char_indices().rev().take_while(|(_, ch)| part(*ch)).last().map_or(at, |(i, _)| i);
    let end = after.char_indices().find(|(_, ch)| !part(*ch)).map_or(text.len(), |(i, _)| at + i);
    if start < end {
        return start..end;
    }
    // Something else, such as an emoji: take it alone.
    let next = emoji::prepare(text).emoji.into_iter().find(|(range, _)| range.contains(&at));
    next.map_or_else(
        || at..at + after.chars().next().map_or(0, char::len_utf8),
        |(range, _)| range,
    )
}

/// The ends of a selection dragged from one word to another, or to an empty one.
fn extend(word: &Range<usize>, to: &Range<usize>) -> (usize, usize) {
    if to.start < word.start { (word.end, to.start) } else { (word.start, to.end.max(word.end)) }
}

fn link_at(entities: &[Entity], at: usize) -> Option<&Link> {
    entities.iter().find_map(|entity| match &entity.kind {
        Kind::Link(link) if entity.range.contains(&at) => Some(link),
        _ => None,
    })
}

/// Everything a click may do at an offset.
fn has_action(entities: &[Entity], at: usize, hidden: bool) -> bool {
    link_at(entities, at).is_some()
        || entities.iter().any(|entity| {
            entity.range.contains(&at)
                && (entity.kind == Kind::Code || hidden && entity.kind == Kind::Spoiler)
        })
}

/// Draws a text that can be selected and clicked.
#[allow(clippy::too_many_arguments)]
pub fn draw(
    key: (i64, i64),
    text: &str,
    entities: &[Entity],
    // Custom emoji and what is drawn in their place
    pictures: Vec<(Range<usize>, Arc<RenderImage>)>,
    marks: Vec<Range<usize>>,
    // The part that an answer quotes; where its lines lie is written down
    quoted: Option<(Range<usize>, Places)>,
    // The quotes that can be folded, as measured
    long: &[usize],
    look: Look,
    scale: f32,
    selected: &Selected,
    view: &WeakEntity<Rustgram>,
) -> Div {
    let secrets: Vec<Range<usize>> =
        entities.iter().filter(|entity| entity.kind == Kind::Spoiler).map(|entity| entity.range.clone()).collect();
    let own = secret(key, (text, &secrets));
    let veil = if secrets.is_empty() { 0. } else { selected.borrow().veil(own) };
    let hidden = veil == 1.;
    let mut laid = Vec::new();
    let mut parts: Vec<AnyElement> = Vec::new();
    for (i, (range, shape)) in blocks(text, entities).into_iter().enumerate() {
        let prepared = emoji::prepare(&text[range.clone()]);
        let runs = runs(&prepared, range.start, entities, &look, &shape, veil);
        let styled = StyledText::new(prepared.text).with_runs(runs);
        let folds = shape == Shape::Quote(true) && long.contains(&range.start);
        let closed = folds && !selected.borrow().is_open(key, range.start);
        laid.push(Laid { range: range.clone(), layout: styled.layout().clone(), emoji: prepared.emoji, closed });
        let quote = || {
            div()
                .relative()
                .rounded(px(5.))
                .overflow_hidden()
                .bg(look.bar.opacity(0.12))
                .pl(px(QUOTE_LEFT))
                .pr(px(QUOTE_RIGHT))
                .py(px(QUOTE_TALL / 2.))
                .child(div().absolute().left_0().top_0().h_full().w(px(3.)).bg(look.bar))
        };
        let part = match shape {
            Shape::Plain => div().child(styled),
            Shape::Quote(_) => {
                let (selected, start) = (selected.clone(), range.start);
                quote()
                    .when(closed, |el| el.h(px(line_height() * FOLDED as f32 + QUOTE_TALL)))
                    .child(styled)
                    .when(folds, |el| {
                        let name = if closed { "menu_expand" } else { "menu_collapse" };
                        let arrow = icon(name, look.bar, scale).size(px(16.));
                        let arrow = div()
                            .id(("fold-quote", i))
                            .absolute()
                            .right(px(1.))
                            .bottom(px(1.))
                            .cursor_pointer()
                            .child(arrow);
                        el.child(arrow.on_click(move |_, window, _| {
                            selected.borrow_mut().fold(key, start);
                            window.refresh();
                        }))
                    })
            }
            Shape::Pre(language) => {
                let code = text[range].to_string();
                let view = view.clone();
                let label = if language.is_empty() { t("own_code").to_string() } else { language };
                quote()
                    .child(
                        div()
                            .id(("copy-code", i))
                            .h(px(PRE_HEADER))
                            .ml(px(-QUOTE_LEFT + 3.))
                            .mr(px(-QUOTE_RIGHT))
                            .pl(px(QUOTE_LEFT - 3.))
                            .pr(px(4.))
                            .flex()
                            .justify_between()
                            .cursor_pointer()
                            .text_color(look.bar)
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(div().min_w_0().truncate().child(label))
                            .child(icon("chat_mini_copy", look.bar, scale))
                            .on_click(move |_, _, cx| {
                                let _ = view.update(cx, |this, cx| this.copy_code(key, code.clone(), cx));
                            }),
                    )
                    .child(styled)
            }
        };
        parts.push(part.when(i > 0, |el| el.mt(px(QUOTE_SKIP))).into_any_element());
    }
    let laid = Rc::new(laid);
    // ClickHandler::tooltip: the address behind other words, and the name of
    // somebody who is called by another one.
    let told = entities.iter().any(|entity| matches!(entity.kind, Kind::Link(Link::Hidden(_) | Link::User(_)))).then(|| {
        let (laid, entities, view, text) = (laid.clone(), entities.to_vec(), view.clone(), text.to_string());
        let place = div().id(("link-tip", own.1)).absolute().inset_0();
        tip_where(place, move |_, mouse, _, cx| {
            let at = find(&laid, mouse).1?;
            if hidden && entities.iter().any(|entity| entity.kind == Kind::Spoiler && entity.range.contains(&at)) {
                return None;
            }
            let entity = entities.iter().find(|entity| matches!(entity.kind, Kind::Link(_)) && entity.range.contains(&at))?;
            match &entity.kind {
                Kind::Link(Link::Hidden(url)) => Some(url.clone().into()),
                Kind::Link(Link::User(id)) => {
                    let name = view.upgrade()?.read(cx).people.get(id)?.name.clone();
                    (name != text[entity.range.clone()]).then(|| name.into())
                }
                _ => None,
            }
        })
    });
    let behind = {
        let (laid, selected) = (laid.clone(), selected.clone());
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                // What the user searches for
                for bounds in marks.iter().flat_map(|part| laid.iter().flat_map(|l| l.cover(part))) {
                    window.paint_quad(fill(bounds, look.bar.opacity(0.4)).corner_radii(px(3.)));
                }
                let selected = selected.borrow();
                if selected.key != key {
                    return;
                }
                let range = selected.range();
                for bounds in laid.iter().flat_map(|laid| laid.cover(&range)) {
                    window.paint_quad(fill(bounds, look.selection));
                }
            },
        )
    };
    // The colour of the particles is the one that the element around has for
    // its words, as spoilerFg is that of the time.
    let mist = (veil > 0.).then(|| {
        let (laid, secrets) = (laid.clone(), secrets.clone());
        let paint = move |bounds: Bounds<Pixels>, _, window: &mut Window, cx: &mut App| {
            let places: Vec<_> = secrets.iter().flat_map(|part| laid.iter().flat_map(|laid| laid.cover(part))).collect();
            let color = window.text_style().color;
            particles::cover(&places, bounds.origin, Default::default(), Some(color), window, cx);
        };
        // The opacity counts for what is inside of an element.
        div().absolute().inset_0().opacity(veil).child(canvas(|_, _, _| (), paint).size_full())
    });
    let (text, entities): (Rc<str>, _) = (text.into(), Rc::new(entities.to_vec()));
    let front = canvas(
        {
            let (laid, selected) = (laid.clone(), selected.clone());
            let (text, entities) = (text.clone(), entities.clone());
            move |bounds, window: &mut Window, _| {
                if let Some((part, places)) = &quoted {
                    *places.borrow_mut() = laid.iter().flat_map(|laid| laid.cover(part)).collect();
                }
                // While its text is being selected the chat may be scrolled.
                let mut state = selected.borrow_mut();
                if state.pressed && state.moved && state.key == key {
                    let (caret, _) = find(&laid, within(window.mouse_position(), window.content_mask().bounds));
                    state.reach(&text, &entities, caret);
                }
                window.insert_hitbox(bounds, HitboxBehavior::Normal)
            }
        },
        {
            let (selected, view) = (selected.clone(), view.clone());
            let long = long.to_vec();
            move |_, hitbox: gpui::Hitbox, window, _| {
                paint_emoji(&laid, if hidden { &secrets } else { &[] }, &pictures, window);
                if veil > 0. && !hidden {
                    window.request_animation_frame();
                }

                let mouse = window.mouse_position();
                let active = |mouse: Point<Pixels>, laid: &[Laid], entities: &[Entity]| {
                    find(laid, mouse).1.is_some_and(|at| has_action(entities, at, hidden))
                };
                // With Alt the text is there to be selected: LookupLink is not asked.
                let over = hitbox.is_hovered(window) && !window.modifiers().alt && active(mouse, &laid, &entities);
                let cursor = if over { CursorStyle::PointingHand } else { CursorStyle::IBeam };
                window.set_cursor_style(cursor, &hitbox);

                window.on_mouse_event({
                    let (hitbox, laid, entities) = (hitbox.clone(), laid.clone(), entities.clone());
                    let (selected, view, text) = (selected.clone(), view.clone(), text.clone());
                    move |event: &MouseDownEvent, phase, window: &mut Window, cx: &mut App| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let inside = hitbox.is_hovered(window);
                        let mut state = selected.borrow_mut();
                        if !inside {
                            // A click elsewhere ends the selection.
                            if event.button == MouseButton::Left
                                && state.key == key
                                && !state.range().is_empty()
                            {
                                state.clear();
                                window.refresh();
                            }
                            return;
                        }
                        let (caret, hit) = find(&laid, event.position);
                        if event.button == MouseButton::Right {
                            state.link = hit
                                .and_then(|at| link_at(&entities, at))
                                .map(|link| (key, link.clone()));
                        }
                        state.middle = event.button == MouseButton::Middle;
                        if event.button != MouseButton::Left {
                            return;
                        }
                        // isPressInSelectedText: what is selected is there to be pulled.
                        let held = state.key == key && hit.is_some_and(|at| state.range().contains(&at));
                        if held && event.click_count < 2 && !event.modifiers.alt {
                            state.lifted = Some(event.position);
                            return;
                        }
                        state.key = key;
                        state.pressed = true;
                        // MouseTextSelectType: with Alt it takes words from
                        // the first press, and that is no click on a link.
                        state.unit = match event.click_count {
                            0 | 1 if event.modifiers.alt => Unit::Words,
                            0 | 1 => Unit::Letters,
                            2 => Unit::Words,
                            _ => Unit::Paragraphs,
                        };
                        state.moved = state.unit != Unit::Letters;
                        if event.click_count > 1 {
                            // Otherwise a double click would answer the message.
                            cx.stop_propagation();
                        }
                        let at = if state.moved { hit.unwrap_or(caret) } else { caret };
                        state.word = state.unit.around(&text, &entities, at);
                        (state.anchor, state.head) = (state.word.start, state.word.end);
                        drop(state);
                        let _ = view.update(cx, |this, cx| {
                            this.composer.update(cx, |input, cx| input.deselect(cx));
                        });
                        window.refresh();
                    }
                });
                window.on_mouse_event({
                    let (hitbox, laid, entities) = (hitbox.clone(), laid.clone(), entities.clone());
                    let (selected, text, rustgram) = (selected.clone(), text.clone(), view.clone());
                    let view = window.content_mask().bounds;
                    move |event: &MouseMoveEvent, phase, window: &mut Window, cx: &mut App| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        let mut state = selected.borrow_mut();
                        if let Some(from) = state.lifted.filter(|_| state.key == key) {
                            let held = event.pressed_button == Some(MouseButton::Left);
                            let far = (event.position - from).magnitude() >= LIFT;
                            if !held || far {
                                state.lifted = None;
                            }
                            drop(state);
                            if held && far {
                                let _ = rustgram.update(cx, |this, cx| this.words_leave(window, cx));
                            }
                            return;
                        }
                        if state.pressed && state.key == key {
                            if event.pressed_button != Some(MouseButton::Left) {
                                state.pressed = false;
                                return;
                            }
                            let (caret, _) = find(&laid, within(event.position, view));
                            if state.reach(&text, &entities, caret) {
                                window.refresh();
                            }
                        } else {
                            let now = hitbox.is_hovered(window)
                                && find(&laid, event.position)
                                    .1
                                    .is_some_and(|at| has_action(&entities, at, hidden));
                            if now != over {
                                window.refresh();
                            }
                        }
                    }
                });
                window.on_mouse_event({
                    let (selected, view) = (selected.clone(), view.clone());
                    let text = text.clone();
                    let long = long.clone();
                    move |event: &MouseUpEvent, phase, window: &mut Window, cx: &mut App| {
                        if phase != DispatchPhase::Bubble {
                            return;
                        }
                        // isActivation: the middle button opens links too.
                        let middle = event.button == MouseButton::Middle && hitbox.is_hovered(window);
                        if middle && std::mem::take(&mut selected.borrow_mut().middle) {
                            let at = find(&laid, event.position).1.filter(|_| !hidden);
                            let link = at.and_then(|at| link_at(&entities, at)).cloned();
                            if let Some(link) = link {
                                let _ = view.update(cx, |this, cx| this.follow_of(key.0, link, window, cx));
                            }
                        }
                        if event.button != MouseButton::Left {
                            return;
                        }
                        let mut state = selected.borrow_mut();
                        if state.key == key && state.lifted.take().is_some() {
                            // It was a click after all, and that selects nothing.
                            state.clear();
                            (state.pressed, state.moved) = (true, false);
                            window.refresh();
                        }
                        if !state.pressed || state.key != key {
                            return;
                        }
                        state.pressed = false;
                        if state.moved || !hitbox.is_hovered(window) {
                            return;
                        }
                        let Some(at) = find(&laid, event.position).1 else { return };
                        let within = |kind: &Kind| {
                            entities.iter().find(|e| e.kind == *kind && e.range.contains(&at))
                        };
                        if hidden && within(&Kind::Spoiler).is_some() {
                            state.reveal(own);
                            drop(state);
                            let _ = view.update(cx, |this, _| this.story_pressed(key));
                            window.refresh();
                            return;
                        }
                        drop(state);
                        if let Some(link) = link_at(&entities, at).cloned() {
                            let _ = view.update(cx, |this, cx| this.follow_of(key.0, link, window, cx));
                        } else if let Some(code) = within(&Kind::Code) {
                            let code = text.get(code.range.clone()).unwrap_or_default().to_string();
                            let _ = view.update(cx, |this, cx| this.copy_code(key, code, cx));
                        } else if let Some(start) = laid
                            .iter()
                            .map(|laid| &laid.range)
                            .find(|range| range.contains(&at) && long.contains(&range.start))
                            .map(|range| range.start)
                        {
                            selected.borrow_mut().fold(key, start);
                            window.refresh();
                        }
                    }
                });
            }
        },
    );
    div()
        .relative()
        .flex()
        .flex_col()
        .text_size(px(text_size()))
        .line_height(px(line_height()))
        .child(behind.absolute().inset_0())
        .children(parts)
        .children(mist)
        .child(front.absolute().inset_0())
        .children(told)
}

fn paint_emoji(
    laid: &[Laid],
    covered: &[Range<usize>],
    pictures: &[(Range<usize>, Arc<RenderImage>)],
    window: &mut Window,
) {
    for block in laid {
        for (range, index) in &block.emoji {
            let start = block.range.start + range.start;
            if covered.iter().any(|part| part.contains(&start)) {
                continue;
            }
            let end = range.start + emoji::HOLDER.len();
            if let Some(end) = block.layout.position_for_index(end) {
                let height = block.layout.line_height();
                if end.y > block.bottom() - height / 2. {
                    continue;
                }
                let size = px(text_size());
                match pictures.iter().find(|(range, _)| range.contains(&start)) {
                    Some((_, own)) => emoji::paint_own(own.clone(), end, size, height, window),
                    None => emoji::paint(*index, end, size, height, window),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(range: Range<usize>, kind: Kind) -> Entity {
        Entity { range, kind }
    }

    #[test]
    fn blocks_drop_the_breaks_around_quotes() {
        let text = "one\ntwo\nthree";
        let found = blocks(text, &[entity(4..7, Kind::Quote(false))]);
        let parts: Vec<&str> = found.iter().map(|(range, _)| &text[range.clone()]).collect();
        assert_eq!(parts, ["one", "two", "three"]);
        assert_eq!(found[1].1, Shape::Quote(false));
        // A quote on its own, and one that includes its line break
        assert_eq!(blocks("two", &[entity(0..3, Kind::Quote(true))]).len(), 1);
        let found = blocks("two\nthree", &[entity(0..4, Kind::Quote(false))]);
        assert_eq!(found[0].0, 0..3);
        assert_eq!(found[1].0, 4..9);
        // Empty lines that belong to the text stay.
        assert_eq!(blocks("a\n\nb", &[]), [(0..4, Shape::Plain)]);
    }

    #[test]
    fn runs_cover_the_whole_block() {
        let text = "да 😀 нет";
        let white = gpui::white();
        let look = Look { text: white, link: white, mono: white, bar: white, selection: white };
        let entities = [entity(0..4, Kind::Bold), entity(2..9, Kind::Spoiler), entity(3..99, Kind::Italic)];
        let prepared = emoji::prepare(text);
        for hidden in [false, true] {
            let veil = if hidden { 1. } else { 0. };
            let runs = runs(&prepared, 0, &entities, &look, &Shape::Plain, veil);
            assert_eq!(runs.iter().map(|run| run.len).sum::<usize>(), text.len());
            assert_eq!(runs.iter().any(|run| run.color.a == 0.), hidden);
            assert_eq!(runs[0].font.weight, FontWeight::SEMIBOLD);
        }
    }

    #[test]
    fn double_clicks_take_words() {
        let text = "Привет, мир_1! 😀";
        assert_eq!(&text[word(text, 4)], "Привет");
        assert_eq!(&text[word(text, 0)], "Привет");
        assert_eq!(&text[word(text, text.find('и').unwrap())], "Привет");
        assert_eq!(&text[word(text, text.find('_').unwrap())], "мир_1");
        assert_eq!(&text[word(text, text.find('😀').unwrap())], "😀");
        assert!(word(text, text.len()).is_empty() || text.get(word(text, text.len())).is_some());
    }

    #[test]
    fn dragging_moves_one_end() {
        let extend = |word: Range<usize>, at: usize| extend(&word, &(at..at));
        assert_eq!(extend(5..5, 9), (5, 9));
        assert_eq!(extend(5..5, 7), (5, 7));
        assert_eq!(extend(5..5, 2), (5, 2));
        // The word stays whole.
        assert_eq!(extend(5..8, 6), (5, 8));
        assert_eq!(extend(5..8, 2), (8, 2));
    }

    #[test]
    fn words_and_paragraphs_are_taken_whole() {
        let text = "one two\nthree four\nfn main()";
        let code = [entity(19..28, Kind::Code)];
        let dragged = |unit: Unit, from: usize, to: usize| {
            let mut state = Selecting { unit, word: unit.around(text, &code, from), ..Selecting::default() };
            state.reach(text, &code, to);
            &text[state.range()]
        };
        assert_eq!(dragged(Unit::Letters, 1, 5), "ne t");
        assert_eq!(dragged(Unit::Words, 1, 5), "one two");
        assert_eq!(dragged(Unit::Words, 10, 5), "two\nthree");
        assert_eq!(dragged(Unit::Paragraphs, 10, 10), "three four");
        assert_eq!(dragged(Unit::Paragraphs, 10, 2), "one two\nthree four");
        assert_eq!(dragged(Unit::Paragraphs, 24, 24), "fn main()");
    }

    #[test]
    fn the_arrows_move_the_end_that_was_dragged() {
        let text = "Да, мир! 👨‍👩‍👧 ок";
        let mut state = Selecting { anchor: 6, head: 0, ..Selecting::default() };
        let mut go = |key: &str, by_word: bool| {
            assert!(state.stretch(text, key, by_word));
            text[state.range()].to_string()
        };
        assert_eq!(go("right", false), "а, ");
        assert_eq!(go("end", false), "мир! 👨‍👩‍👧 ок");
        assert_eq!(go("left", true), "мир! 👨‍👩‍👧 ");
        assert_eq!(go("left", false), "мир! 👨‍👩‍👧");
        // A sign made of several is one step.
        assert_eq!(go("left", false), "мир! ");
        assert_eq!(go("left", true).as_str(), "");
        // Nothing is selected any more, so the keys are those of the field.
        assert!(!state.stretch(text, "right", false));
    }

    #[test]
    fn an_edit_closes_a_spoiler() {
        let mut state = Selecting::default();
        let hidden = |text: &'static str, range: Range<usize>| secret((1, 2), (text, [range]));
        state.reveal(hidden("да нет", 3..6));
        assert!(state.veil(hidden("да нет", 3..6)) <= 1. && state.revealed.contains_key(&hidden("да нет", 3..6)));
        for other in [hidden("да или", 3..6), hidden("да нет", 0..6), secret((1, 3), ("да нет", [3..6])), secret((1, 2), 7)] {
            assert_eq!(state.veil(other), 1.);
        }
    }

    #[test]
    fn selections_survive_edits() {
        let mut state = Selecting { key: (1, 2), anchor: 6, head: 2, ..Selecting::default() };
        assert_eq!(state.picked((1, 2), "привет").as_deref(), Some("ри"));
        assert_eq!(state.picked((1, 3), "привет"), None);
        assert_eq!(state.picked((1, 2), "abc"), None);
        state.head = 3;
        assert_eq!(state.picked((1, 2), "привет"), None);
    }
}
