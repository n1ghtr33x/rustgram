//! A text field: wrapping, selection, undo, clipboard and IME support.

#[path = "input_clip.rs"]
mod clip;
#[path = "input_history.rs"]
mod history;
#[path = "input_menu.rs"]
mod menu;
#[path = "input_replaces.rs"]
mod replaces;
#[path = "input_words.rs"]
mod words;

use crate::{
    kit::anim, kit::emoji, messages::format,
    messages::rich::{self, Entity as Part, Kind, Link},
    kit::theme::c,
    telegram::written::{self, Written},
};
use gpui::{
    Action, App, AvailableSpace, Bounds, ClipboardEntry, Context, CursorStyle, DispatchPhase,
    Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, GlobalElementId, InspectorElementId, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle,
    SharedString, Style, TextAlign, TextRun, UTF16Selection, Window, WrappedLine, actions, div,
    fill, point, prelude::*, px, relative, size,
};
use history::{History, Step};
use smallvec::SmallVec;
use std::{
    ops::Range,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
use unicode_segmentation::UnicodeSegmentation;
use windows::Win32::UI::WindowsAndMessaging::GetCaretBlinkTime;

actions!(
    field,
    [
        Backspace, Delete, Left, Right, Up, Down, SelectLeft, SelectRight, SelectAll, Home, End,
        Paste, Cut, Copy, Submit, Newline, Bold, Italic, Underline, Strike, Code, Spoiler,
        MakeLink, Plain, Quote, CodeBlock, Send, Undo, Redo, WordLeft, WordRight, SelectWordLeft,
        SelectWordRight, DeleteWordLeft, DeleteWordRight, SelectUp, SelectDown, SelectHome,
        SelectEnd, TextStart, TextEnd, SelectTextStart, SelectTextEnd, PageUp, PageDown,
        SelectPageUp, SelectPageDown, PastePlain, SendNow, ShowMenu
    ]
);

/// Whether only Ctrl+Enter sends and Enter starts a new line.
pub static CTRL_ENTER: AtomicBool = AtomicBool::new(false);

/// Where the keys of a field work; `app/keys.rs` has the keys themselves.
pub const CONTEXT: &str = "TextInput";

/// The keys of a field that `app/keys.rs` does not name yet: it binds them in
/// the context of the field beside its own rows.
pub fn keys() -> Vec<(&'static str, Box<dyn Action>)> {
    fn row(keys: &'static str, action: impl Action) -> (&'static str, Box<dyn Action>) {
        (keys, Box::new(action))
    }
    vec![
        row("ctrl-z", Undo),
        row("ctrl-y", Redo),
        row("ctrl-shift-z", Redo),
        row("ctrl-left", WordLeft),
        row("ctrl-right", WordRight),
        row("ctrl-shift-left", SelectWordLeft),
        row("ctrl-shift-right", SelectWordRight),
        row("ctrl-backspace", DeleteWordLeft),
        row("ctrl-delete", DeleteWordRight),
        row("shift-backspace", Backspace),
        row("shift-up", SelectUp),
        row("shift-down", SelectDown),
        row("shift-home", SelectHome),
        row("shift-end", SelectEnd),
        row("ctrl-home", TextStart),
        row("ctrl-end", TextEnd),
        row("ctrl-shift-home", SelectTextStart),
        row("ctrl-shift-end", SelectTextEnd),
        row("pageup", PageUp),
        row("pagedown", PageDown),
        row("shift-pageup", SelectPageUp),
        row("shift-pagedown", SelectPageDown),
        row("ctrl-insert", Copy),
        row("shift-insert", Paste),
        row("shift-delete", Cut),
        row("ctrl-shift-v", PastePlain),
        row("ctrl-shift-enter", SendNow),
        row("shift-f10", ShowMenu),
    ]
}

/// For how long the cursor is shown and then hidden, as Windows has it set;
/// nothing when it does not blink.
fn blink_time() -> Option<Duration> {
    static TIME: LazyLock<u32> = LazyLock::new(|| unsafe { GetCaretBlinkTime() });
    match *TIME {
        0 => Some(Duration::from_millis(530)),
        u32::MAX => None,
        time => Some(Duration::from_millis(time.into())),
    }
}

pub enum InputEvent {
    Changed,
    Submitted,
    /// Paste was pressed while the clipboard had pictures or files, not text.
    PastedFiles,
    /// The field shows its menu by itself now; `ui/mod.rs` still names this.
    #[allow(dead_code)]
    Menu(Point<Pixels>),
    /// The user wants to make a link.
    Link,
    /// The user wants to make a block of code.
    Code,
}

type Lines = SmallVec<[WrappedLine; 1]>;

/// What the pressed button of the mouse is doing.
enum Press {
    /// Selecting by signs, words or paragraphs, as many clicks have said,
    /// from the part that the press took
    Select(usize, Range<usize>),
    /// The selection may be dragged: where it was pressed, and where in the
    /// text it would land now
    Drag(Point<Pixels>, Option<usize>),
}

pub struct TextInput {
    focus: FocusHandle,
    content: String,
    /// Formatting, only used when `rich` is set
    entities: Vec<Part>,
    rich: bool,
    placeholder: SharedString,
    multiline: bool,
    masked: bool,
    selected: Range<usize>,
    reversed: bool,
    /// Where the text is wrapped the cursor is at the end of a row, unless it
    /// was put at the start of the row below.
    low: bool,
    marked: Option<Range<usize>>,
    /// The text and the cursor from before the marked text came
    composing: Option<(Written, usize)>,
    history: History,
    /// The last replacement made while typing: where it stands and what was typed
    replaced: Option<(Range<usize>, String)>,
    /// An address from the clipboard, for the box that makes a link
    offered: String,
    lines: Lines,
    /// Ends of the emoji glyphs and what to paint there.
    emoji: Vec<(usize, u16)>,
    /// Pictures of the custom emoji, given from outside
    pub own: Vec<emoji::Own>,
    bounds: Option<Bounds<Pixels>>,
    line_height: Pixels,
    press: Option<Press>,
    /// The window around a field that is taller than its place
    scroll: ScrollHandle,
    /// The cursor has moved and may be out of sight.
    reveal: bool,
    /// When the cursor last moved; it blinks from then on.
    moved: Instant,
    /// Whether the timer of the blinking cursor runs
    blinking: bool,
    /// Whether the field had the focus when it was last painted, and when that was
    focused: bool,
    painted: Instant,
    /// Whether the placeholder is hidden, and since when it leaves or comes back
    hidden: bool,
    hiding: Option<Instant>,
    menu: Option<menu::Menu>,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Where a part of the text is after another part was replaced by `grown`
/// bytes; nowhere if the change has touched it.
fn follow(range: Range<usize>, part: &Range<usize>, grown: usize) -> Option<Range<usize>> {
    if part.start >= range.end {
        Some(range)
    } else if part.end <= range.start {
        let moved = |at: usize| at + grown - part.len();
        Some(moved(range.start)..moved(range.end))
    } else {
        None
    }
}

/// Whether a place is in code, where nothing is replaced: formatted so, or
/// after an open backquote of Markdown.
fn in_code(text: &str, entities: &[Part], at: usize) -> bool {
    let code = |entity: &Part| {
        matches!(entity.kind, Kind::Code | Kind::Pre(_))
            && entity.range.start < at
            && entity.range.end >= at
    };
    // One backquote ends with its line, three of them go on.
    let line = text[words::paragraph(text, at).start..at].replace("```", "");
    entities.iter().any(code)
        || line.matches('`').count() % 2 == 1
        || text[..at].matches("```").count() % 2 == 1
}

/// Where the rows of a wrapped paragraph begin, after the first one.
fn wraps(line: &WrappedLine) -> impl Iterator<Item = usize> + '_ {
    line.wrap_boundaries().iter().map(|wrap| line.runs()[wrap.run_ix].glyphs[wrap.glyph_ix].index)
}

impl TextInput {
    pub fn new(
        placeholder: impl Into<SharedString>,
        cx: &mut Context<Self>,
    ) -> Self {
        Self {
            focus: cx.focus_handle(),
            content: String::new(),
            entities: Vec::new(),
            rich: false,
            placeholder: placeholder.into(),
            multiline: false,
            masked: false,
            selected: 0..0,
            reversed: false,
            low: false,
            marked: None,
            composing: None,
            history: History::default(),
            replaced: None,
            offered: String::new(),
            lines: Lines::new(),
            emoji: Vec::new(),
            own: Vec::new(),
            bounds: None,
            line_height: px(18.),
            press: None,
            scroll: ScrollHandle::new(),
            reveal: false,
            moved: Instant::now(),
            blinking: false,
            focused: false,
            painted: Instant::now(),
            hidden: false,
            hiding: None,
            menu: None,
        }
    }

    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    /// Lets the user format the text.
    pub fn rich(mut self) -> Self {
        self.rich = true;
        self
    }

    pub fn masked(mut self) -> Self {
        self.masked = true;
        self
    }

    pub fn text(&self) -> &str {
        &self.content
    }

    pub fn entities(&self) -> &[Part] {
        &self.entities
    }

    pub fn written(&self) -> Written {
        Written { text: self.content.clone(), entities: self.entities.clone() }
    }

    /// What follows the field when it is put into something that scrolls.
    pub fn scroll(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// Replaces everything; the cursor goes to the end.
    pub fn set(&mut self, text: &str, cx: &mut Context<Self>) {
        self.put(&text.to_string().into(), cx);
    }

    /// What is put from outside starts anew, as a draft does in Telegram
    /// Desktop: no step leads back from it.
    pub fn put(&mut self, new: &Written, cx: &mut Context<Self>) {
        let entities = if self.rich { new.entities.clone() } else { Vec::new() };
        self.history.clear();
        self.reset(Written { text: new.text.clone(), entities }, new.text.len(), cx);
    }

    /// Empties the field and returns what was in it.
    pub fn take(&mut self, cx: &mut Context<Self>) -> String {
        let text = std::mem::take(&mut self.content);
        self.history.clear();
        self.reset(Written::default(), 0, cx);
        text
    }

    /// Makes the field hold a text. The history does not hear of it.
    fn reset(&mut self, new: Written, cursor: usize, cx: &mut Context<Self>) {
        (self.content, self.entities) = (new.text, new.entities);
        (self.marked, self.composing, self.replaced) = (None, None, None);
        // The placeholder does not move for what was not typed.
        (self.hidden, self.hiding) = (!self.content.is_empty(), None);
        cx.emit(InputEvent::Changed);
        self.move_to(self.floor_boundary(cursor), cx);
    }

    /// Where the cursor is, unless something is selected or being composed.
    pub fn cursor_alone(&self) -> Option<usize> {
        (self.selected.is_empty() && self.marked.is_none()).then(|| self.cursor())
    }

    /// Puts a suggestion and a space in place of what was typed. The name of
    /// a person without a username becomes a link to them.
    pub fn complete(
        &mut self,
        part: Range<usize>,
        text: &str,
        user: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        if self.content.get(part.clone()).is_none() {
            return;
        }
        let link = |user| Part { range: 0..text.len(), kind: Kind::Link(Link::User(user)) };
        let new = Written { text: format!("{text} "), entities: user.map(link).into_iter().collect() };
        self.edit(part, &new, Step::Alone, cx);
    }

    pub fn has_selection(&self) -> bool {
        !self.selected.is_empty()
    }

    /// Changes the formatting as a step that can be taken back.
    fn restyle(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<Part>)) {
        let cursor = self.selected.end;
        self.note(cursor, cursor, Step::Alone);
        change(&mut self.entities);
        self.menu = None;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    /// Puts formatting on the selection or takes it off.
    pub fn format(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if !self.rich {
            return;
        }
        let part = if format::is_block(&kind) {
            written::lines(&self.content, &self.selected)
        } else {
            self.selected.clone()
        };
        if !part.is_empty() {
            self.restyle(cx, |entities| format::toggle(entities, &part, kind));
        }
    }

    pub fn ask_code(&mut self, cx: &mut Context<Self>) {
        if self.rich {
            cx.emit(InputEvent::Code);
        }
    }

    /// The lines that would become a block of code, and its present language.
    pub fn code_here(&self) -> Option<(Range<usize>, String)> {
        let part = written::lines(&self.content, &self.selected);
        let old = self.entities.iter().find_map(|entity| match &entity.kind {
            Kind::Pre(language)
                if entity.range.start <= part.start && entity.range.end >= part.end =>
            {
                Some((entity.range.clone(), language.clone()))
            }
            _ => None,
        });
        old.or(Some((part, String::new()))).filter(|(part, _)| !part.is_empty())
    }

    pub fn put_code(&mut self, part: Range<usize>, language: String, cx: &mut Context<Self>) {
        // The box was over the field, so nothing has changed there.
        if self.content.get(part.clone()).is_none() {
            return;
        }
        self.restyle(cx, |entities| {
            written::remove(entities, &part, |_| true);
            written::add(entities, &part, Kind::Pre(language));
        });
    }

    pub fn clear_format(&mut self, cx: &mut Context<Self>) {
        if self.rich {
            let part = self.selected.clone();
            let lines = written::lines(&self.content, &part);
            self.restyle(cx, |entities| {
                let formatting =
                    |kind: &Kind| !matches!(kind, Kind::Custom(_)) && !format::is_block(kind);
                written::remove(entities, &part, formatting);
                written::remove(entities, &lines, format::is_block);
            });
        }
    }

    pub fn ask_link(&mut self, cx: &mut Context<Self>) {
        if self.rich {
            // Telegram Desktop starts the box with an address from the clipboard.
            let offered = cx.read_from_clipboard().and_then(|item| clip::link(&item));
            self.offered = offered.unwrap_or_default();
            cx.emit(InputEvent::Link);
        }
    }

    /// The link that all of the selection is in: its part of the text and its address.
    fn linked(&self) -> Option<(Range<usize>, &str)> {
        let part = &self.selected;
        self.entities.iter().find_map(|entity| match &entity.kind {
            Kind::Link(Link::Hidden(address))
                if entity.range.start <= part.start && entity.range.end >= part.end =>
            {
                Some((entity.range.clone(), address.as_str()))
            }
            _ => None,
        })
    }

    /// The part a link would be made of, its text and the present address.
    pub fn link_here(&self) -> (Range<usize>, String, String) {
        let (part, url) = match self.linked() {
            // The cursor alone means the whole link.
            Some((whole, address)) if self.selected.is_empty() => (whole, address),
            Some((_, address)) => (self.selected.clone(), address),
            None => (self.selected.clone(), self.offered.as_str()),
        };
        let text = self.content[part.clone()].to_string();
        (part, text, url.to_string())
    }

    pub fn put_link(&mut self, part: Range<usize>, text: &str, url: String, cx: &mut Context<Self>) {
        // The box was over the field, so nothing has changed there.
        if self.content.get(part.clone()).is_none() {
            return;
        }
        let new = format::linked(&self.written(), part.clone(), text, url);
        let cursor = part.start + text.len();
        self.note(part.start, cursor, Step::Alone);
        self.reset(new, cursor, cx);
    }

    /// What is drawn. Masking keeps byte offsets simple by using one-byte dots.
    fn display(&self) -> SharedString {
        if self.masked {
            "*".repeat(self.content.len()).into()
        } else {
            self.content.clone().into()
        }
    }

    fn shape(&self, width: Option<Pixels>, window: &Window) -> Lines {
        let style = window.text_style();
        let prepared = emoji::prepare(&self.display());
        let run = TextRun {
            len: prepared.text.len(),
            font: style.font(),
            color: style.color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if self.entities.is_empty() {
            prepared.runs(run)
        } else {
            rich::field_runs(&prepared, &self.entities, &rich::Look {
                text: style.color,
                link: c("historyLinkInFg"),
                mono: c("msgInMonoFg"),
                bar: c("windowBgOver"),
                selection: c("msgInBgSelected"),
            })
        };
        let wrap = if self.multiline { width } else { None };
        window
            .text_system()
            .shape_text(
                prepared.text.clone().into(),
                style.font_size.to_pixels(window.rem_size()),
                &runs,
                wrap,
                None,
            )
            .unwrap_or_default()
    }

    fn cursor(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    /// The cursor is shown for a moment after every move, the view follows
    /// it, and the menu has nothing to act on any more.
    fn touched(&mut self, cx: &mut Context<Self>) {
        self.moved = Instant::now();
        self.reveal = true;
        self.menu = None;
        cx.notify();
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        self.low = false;
        self.touched(cx);
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
        self.low = false;
        self.touched(cx);
    }

    /// Moves the cursor, or the end of the selection when Shift is held.
    fn go(&mut self, offset: usize, select: bool, cx: &mut Context<Self>) {
        if select {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.move_to(0, cx);
        self.select_to(self.content.len(), cx);
    }

    fn previous(&self, offset: usize) -> usize {
        self.content[..offset].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    fn next(&self, offset: usize) -> usize {
        self.content[offset..].graphemes(true).next().map_or(offset, |g| offset + g.len())
    }

    /// Where Ctrl with an arrow takes the cursor. A password does not show its words.
    fn word_before(&self) -> usize {
        if self.masked { 0 } else { words::before(&self.content, self.cursor()) }
    }

    fn word_after(&self) -> usize {
        if self.masked { self.content.len() } else { words::after(&self.content, self.cursor()) }
    }

    /// What clicks of the mouse take at a place: nothing, a word or a paragraph.
    fn taken(&self, clicks: usize, at: usize) -> Range<usize> {
        match clicks {
            1 => at..at,
            2 if !self.masked => words::word(&self.content, at),
            _ => words::paragraph(&self.content, at),
        }
    }

    /// Position of a byte offset relative to the top left of the text.
    fn position(&self, offset: usize) -> Point<Pixels> {
        let (mut start, mut y) = (0, px(0.));
        for (i, line) in self.lines.iter().enumerate() {
            if offset <= start + line.len() || i + 1 == self.lines.len() {
                let inner = (offset - start.min(offset)).min(line.len());
                let at = line.position_for_index(inner, self.line_height).unwrap_or_default();
                return point(at.x, y + at.y);
            }
            start += line.len() + 1;
            y += line.size(self.line_height).height;
        }
        Point::default()
    }

    /// Where the cursor is drawn.
    fn caret(&self) -> Point<Pixels> {
        let at = self.position(self.cursor());
        if self.low { point(px(0.), at.y + self.line_height) } else { at }
    }

    /// The row of the laid out text that the cursor is in.
    fn row(&self) -> Range<usize> {
        let cursor = self.cursor();
        // The rows are those of the last frame; the text may be shorter by now.
        let safe = |row: Range<usize>| self.floor_boundary(row.start)..self.floor_boundary(row.end);
        let mut start = 0;
        for line in &self.lines {
            let end = start + line.len();
            if cursor <= end {
                let (inner, mut from) = (cursor - start.min(cursor), 0);
                for wrap in wraps(line) {
                    if inner < wrap || (inner == wrap && !self.low) {
                        return safe(start + from..start + wrap);
                    }
                    from = wrap;
                }
                return safe(start + from..end);
            }
            start = end + 1;
        }
        cursor..cursor
    }

    /// The place in the text at a point, and whether it is the start of a row
    /// that the text was wrapped to.
    fn offset_at(&self, at: Point<Pixels>) -> (usize, bool) {
        if self.content.is_empty() || at.y < px(0.) {
            return (0, false);
        }
        let (mut start, mut y) = (0, px(0.));
        for line in &self.lines {
            let height = line.size(self.line_height).height;
            if at.y < y + height {
                let inner = line
                    .closest_index_for_position(point(at.x.max(px(0.)), at.y - y), self.line_height)
                    .unwrap_or_else(|nearest| nearest);
                let row = ((at.y - y) / self.line_height) as usize;
                let low = row > 0 && wraps(line).nth(row - 1) == Some(inner);
                return (self.floor_boundary(start + inner), low);
            }
            start += line.len() + 1;
            y += height;
        }
        (self.content.len(), false)
    }

    fn floor_boundary(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.content.len());
        while !self.content.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn offset_for_mouse(&self, position: Point<Pixels>) -> (usize, bool) {
        self.bounds.map_or((0, false), |b| self.offset_at(position - b.origin))
    }

    /// How many rows are seen at once.
    fn page(&self) -> f32 {
        let around = self.scroll.bounds().size.height;
        let own = self.bounds.map_or(self.line_height, |bounds| bounds.size.height);
        let seen = if around > px(0.) { around } else { own };
        (seen / self.line_height).floor().max(1.)
    }

    /// Moves the cursor by rows, as the arrows and the page keys do. From the
    /// first row it goes to the start of the text and from the last one to
    /// its end; where it cannot move at all, the key is left to the window.
    fn vertical(&mut self, rows: f32, select: bool, cx: &mut Context<Self>) {
        let at = self.caret();
        let (offset, low) = self.offset_at(point(at.x, at.y + self.line_height * (rows + 0.5)));
        if offset != self.cursor() {
            self.go(offset, select, cx);
            self.low = low;
        } else if select || !self.leave_block(rows < 0., cx) {
            cx.propagate();
        }
    }

    /// Makes an empty line above a quote or a block of code that the text
    /// begins with, or below one that it ends with, and puts the cursor
    /// there. Returns whether the cursor was in such a block.
    fn leave_block(&mut self, up: bool, cx: &mut Context<Self>) -> bool {
        let cursor = self.cursor();
        let around = |entity: &Part| {
            format::is_block(&entity.kind) && (entity.range.start..=entity.range.end).contains(&cursor)
        };
        if !self.selected.is_empty() || !self.entities.iter().any(around) {
            return false;
        }
        let at = if up { 0 } else { self.content.len() };
        self.edit(at..at, &"\n".to_string().into(), Step::Alone, cx);
        if up {
            self.move_to(0, cx);
        }
        true
    }

    fn home(&mut self, select: bool, cx: &mut Context<Self>) {
        let start = self.row().start;
        self.go(start, select, cx);
        // The start of a row that the text was wrapped to
        self.low = start > 0 && !self.content[..start].ends_with('\n');
    }

    fn from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (i, ch) in self.content.char_indices() {
            if units >= offset {
                return i;
            }
            units += ch.len_utf16();
        }
        self.content.len()
    }

    fn to_utf16(&self, offset: usize) -> usize {
        self.content[..offset].encode_utf16().count()
    }

    fn range_from_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.from_utf16(r.start)..self.from_utf16(r.end)
    }

    fn range_to_utf16(&self, r: &Range<usize>) -> Range<usize> {
        self.to_utf16(r.start)..self.to_utf16(r.end)
    }

    pub fn deselect(&mut self, cx: &mut Context<Self>) {
        self.move_to(self.cursor(), cx);
    }

    /// Tells the history about a change that is about to be made at `at`,
    /// after which the cursor will stand at `forth`.
    fn note(&mut self, at: usize, forth: usize, step: Step) {
        // A password is not kept, as in Telegram Desktop.
        if !self.masked {
            let before = || Written { text: self.content.clone(), entities: self.entities.clone() };
            self.history.record(before, self.selected.end, at, forth, step);
        }
    }

    /// Puts `new` in place of a part of the text and the cursor after it. The
    /// history does not hear of it.
    fn change(&mut self, part: &Range<usize>, new: &Written, cx: &mut Context<Self>) {
        self.content.replace_range(part.clone(), &new.text);
        written::replace(&mut self.entities, part, new.text.len());
        if self.rich {
            written::insert(&mut self.entities, part.start, &new.entities);
        }
        // What was replaced while typing is found again after other changes.
        let grown = new.text.len();
        let followed = |(range, what): (Range<usize>, String)| Some((follow(range, part, grown)?, what));
        self.replaced = self.replaced.take().and_then(followed);
        self.marked = None;
        cx.emit(InputEvent::Changed);
        self.move_to(part.start + grown, cx);
    }

    /// The same as a step that can be taken back.
    fn edit(&mut self, part: Range<usize>, new: &Written, step: Step, cx: &mut Context<Self>) {
        self.note(part.start, part.start + new.text.len(), step);
        self.change(&part, new, cx);
    }

    fn erase(&mut self, part: Range<usize>, cx: &mut Context<Self>) {
        if !part.is_empty() {
            self.edit(part, &Written::default(), Step::Alone, cx);
        }
    }

    pub fn insert(&mut self, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(self.selected.clone(), &text.to_string().into(), Step::Alone, cx);
    }

    /// What the keyboard has written in place of a part of the text.
    fn typed(&mut self, part: Range<usize>, text: &str, cx: &mut Context<Self>) {
        if part.is_empty() && text.is_empty() {
            self.composing = None;
            return;
        }
        let new = Written::from(text.to_string());
        match self.composing.take() {
            // Composed letters are one piece of typing from before they came.
            Some((before, back)) => {
                if !self.masked {
                    let forth = part.start + text.len();
                    self.history.record(|| before, back, part.start, forth, Step::Typed);
                }
                self.change(&part, &new, cx);
            }
            None => {
                // Typing over a selection and a space start a step that the
                // next letters join; a new line stands alone.
                let step = if text.is_empty() || text.contains('\n') {
                    Step::Alone
                } else if !part.is_empty() || text == " " {
                    Step::Opening
                } else {
                    Step::Typed
                };
                self.edit(part, &new, step, cx);
            }
        }
        self.replace_typed(text, cx);
    }

    /// Puts a sign or an emoji in place of what has just been typed, as
    /// Telegram Desktop does in the fields for messages.
    fn replace_typed(&mut self, typed: &str, cx: &mut Context<Self>) {
        let mut signs = typed.chars();
        let (Some(last), None) = (signs.next(), signs.next()) else { return };
        let end = self.selected.end;
        if !self.rich || !self.selected.is_empty() || !self.content[..end].ends_with(last) {
            return;
        }
        let before = &self.content[..end - last.len_utf8()];
        let Some((gone, with)) = replaces::find(before, last) else { return };
        let part = before.len() - gone..end;
        if in_code(&self.content, &self.entities, end) {
            return;
        }
        let what = self.content[part.clone()].to_string();
        self.edit(part.clone(), &with.to_string().into(), Step::Alone, cx);
        self.replaced = Some((part.start..part.start + with.len(), what));
    }

    fn backspace(&mut self, cx: &mut Context<Self>) {
        let cursor = self.cursor();
        if !self.selected.is_empty() {
            return self.erase(self.selected.clone(), cx);
        }
        // What was put in place of the typed signs gives them back.
        if let Some((range, what)) = self.replaced.take_if(|(range, _)| range.end == cursor) {
            return self.edit(range, &what.into(), Step::Alone, cx);
        }
        // From the start of a quote or of a block of code the cursor only leaves it.
        let block = |entity: &Part| format::is_block(&entity.kind) && entity.range.start == cursor;
        if self.content[..cursor].ends_with('\n') && self.entities.iter().any(block) {
            return self.move_to(cursor - 1, cx);
        }
        if cursor == 0 {
            // Nothing to delete: the key is left to the window.
            return cx.propagate();
        }
        self.erase(self.previous(cursor)..cursor, cx);
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if self.marked.is_none()
            && let Some((text, cursor)) = self.history.undo(&self.written())
        {
            self.reset(text, cursor, cx);
        }
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if self.marked.is_none()
            && let Some((text, cursor)) = self.history.redo(&self.written())
        {
            self.reset(text, cursor, cx);
        }
    }

    pub fn paste(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.paste_as(false, cx);
    }

    /// Puts in what is in the clipboard, with its formatting unless only the
    /// plain text is asked for.
    fn paste_as(&mut self, plain: bool, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let text: String = item
            .entries()
            .iter()
            .filter_map(|entry| match entry {
                ClipboardEntry::String(text) => Some(text.text.as_str()),
                _ => None,
            })
            .collect();
        if text.is_empty() {
            cx.emit(InputEvent::PastedFiles);
            return;
        }
        let formatted = if self.rich && !plain { clip::read(&item) } else { None };
        let mut new = formatted.unwrap_or_else(|| text.replace("\r\n", "\n").into());
        if !self.multiline {
            // One byte for another: the formatting stays in its place.
            new.text = new.text.replace('\n', " ");
        }
        self.edit(self.selected.clone(), &new, Step::Alone, cx);
    }

    pub fn cut(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_selection() && !self.masked {
            self.copy_selection(cx);
            self.erase(self.selected.clone(), cx);
        }
    }

    pub fn copy_selection(&self, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && !self.masked {
            let copied = self.written().part(&self.selected);
            crate::app::hidden::copy(cx, clip::item(&copied));
        }
    }

    fn newline(&mut self, cx: &mut Context<Self>) {
        self.edit(self.selected.clone(), &"\n".to_string().into(), Step::Alone, cx);
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let (offset, low) = self.offset_for_mouse(e.position);
        if e.modifiers.shift {
            self.select_to(offset, cx);
            let anchor = if self.reversed { self.selected.end } else { self.selected.start };
            self.press = Some(Press::Select(1, anchor..anchor));
        } else if e.click_count == 1 && !self.masked && self.selected.contains(&offset) {
            // A press on the selection may begin to drag it.
            self.press = Some(Press::Drag(e.position, None));
            self.touched(cx);
        } else {
            let part = self.taken(e.click_count, offset);
            self.select(part.start, part.end, cx);
            self.low = low && part.is_empty();
            self.press = Some(Press::Select(e.click_count, part));
        }
    }

    fn select(&mut self, anchor: usize, head: usize, cx: &mut Context<Self>) {
        self.selected = anchor.min(head)..anchor.max(head);
        self.reversed = head < anchor;
        self.low = false;
        self.touched(cx);
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, cx: &mut Context<Self>) {
        if e.pressed_button != Some(MouseButton::Left) {
            // The button was released where the window could not hear it.
            self.press = None;
            return cx.notify();
        }
        let (offset, _) = self.offset_for_mouse(e.position);
        match &mut self.press {
            Some(Press::Select(clicks, origin)) => {
                // Whole words and paragraphs join what the press took.
                let (clicks, origin) = (*clicks, origin.clone());
                let part = self.taken(clicks, offset);
                if part.start < origin.start {
                    self.select(origin.end, part.start, cx);
                } else {
                    self.select(origin.start, part.end.max(origin.end), cx);
                }
            }
            Some(Press::Drag(from, to)) => {
                // Qt takes ten pixels for the start of a drag.
                let far = (e.position.x - from.x).abs().max((e.position.y - from.y).abs()) > px(10.);
                if (to.is_some() || far) && *to != Some(offset) {
                    *to = Some(offset);
                    cx.notify();
                }
            }
            None => {}
        }
    }

    fn mouse_up(&mut self, e: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        match self.press.take() {
            // A click on the selection that dragged nothing puts the cursor there.
            Some(Press::Drag(from, None)) => {
                let (offset, low) = self.offset_for_mouse(from);
                self.move_to(offset, cx);
                self.low = low;
            }
            Some(Press::Drag(_, Some(to))) => self.drop_selection(to, e.modifiers.control, cx),
            _ => {}
        }
    }

    /// Moves the selected text to another place of the field, or leaves a
    /// copy of it there when Ctrl is held.
    fn drop_selection(&mut self, to: usize, copy: bool, cx: &mut Context<Self>) {
        let part = self.selected.clone();
        if part.is_empty() || (part.start..=part.end).contains(&to) {
            return cx.notify();
        }
        let moved = self.written().part(&part);
        let to = if copy || to < part.start { to } else { to - part.len() };
        self.note(to, to + moved.text.len(), Step::Alone);
        if !copy {
            self.change(&part, &Written::default(), cx);
        }
        self.change(&(to..to), &moved, cx);
        self.select(to, to + moved.text.len(), cx);
    }

    fn show_menu(&mut self, cx: &mut Context<Self>) {
        let below = self.caret() + point(px(0.), self.line_height);
        let at = self.bounds.map_or(below, |bounds| bounds.origin + below);
        self.open_menu(at, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let alone = !event.keystroke.modifiers.modified();
        match event.keystroke.key.as_str() {
            "escape" if self.menu.take().is_some() => cx.notify(),
            "menu" if alone => self.show_menu(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Lets the cursor blink while the field has the focus and is seen.
    fn blink(&mut self, cx: &mut Context<Self>) {
        let Some(time) = blink_time().filter(|_| !self.blinking) else { return };
        self.blinking = true;
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(time).await;
                let seen = this.update(cx, |this, cx| {
                    cx.notify();
                    this.focused && this.painted.elapsed() < time * 3
                });
                if !matches!(seen, Ok(true)) {
                    break;
                }
            }
            let _ = this.update(cx, |this, _| this.blinking = false);
        })
        .detach();
    }

    /// Scrolls what is around the field so that the cursor is seen. Returns
    /// whether it had to.
    fn show_cursor(&mut self) -> bool {
        let seen = self.scroll.bounds().size.height.as_f32();
        if !std::mem::take(&mut self.reveal) || seen <= 0. {
            return false;
        }
        let offset = self.scroll.offset();
        let (top, height) = (self.caret().y.as_f32(), self.line_height.as_f32());
        let above = (-offset.y.as_f32()).max(top + height - seen).min(top);
        if above == -offset.y.as_f32() {
            return false;
        }
        self.scroll.set_offset(point(offset.x, px(-above)));
        true
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        actual: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range);
        actual.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected),
            reversed: self.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.marked = None;
        // What was composed stays as it is: one step for all of it.
        if let Some((before, back)) = self.composing.take()
            && !self.masked
            && before.text != self.content
        {
            let cursor = self.selected.end;
            self.history.record(|| before, back, cursor, cursor, Step::Alone);
        }
    }

    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let range = range
            .map(|r| self.range_from_utf16(&r))
            .or(self.marked.take())
            .unwrap_or(self.selected.clone());
        self.typed(range, text, cx);
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let part = range
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone());
        if self.composing.is_none() {
            self.composing = Some((self.written(), self.selected.end));
        }
        self.change(&part, &text.to_string().into(), cx);
        if text.is_empty() {
            return self.unmark_text(window, cx);
        }
        self.marked = Some(part.start..part.start + text.len());
        if let Some(selected) = selected {
            let base = self.to_utf16(part.start);
            self.selected =
                self.range_from_utf16(&(base + selected.start..base + selected.end));
        }
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let at = self.position(self.from_utf16(range.start));
        Some(Bounds::new(bounds.origin + at, size(px(1.), self.line_height)))
    }

    fn character_index_for_point(
        &mut self,
        at: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.to_utf16(self.offset_for_mouse(at).0))
    }
}

struct TextElement(Entity<TextInput>);

impl Element for TextElement {
    type RequestLayoutState = ();
    type PrepaintState = Lines;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        _: &mut App,
    ) -> (LayoutId, ()) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let input = self.0.clone();
        // Text style is only on the stack now, not while measuring.
        let text_style = window.text_style();
        let line_height = window.line_height();
        let id = window.request_measured_layout(style, move |known, available, window, cx| {
            let width = known.width.or(match available.width {
                AvailableSpace::Definite(w) => Some(w),
                _ => None,
            });
            let refinement = gpui::TextStyleRefinement {
                font_family: Some(text_style.font_family.clone()),
                font_size: Some(text_style.font_size),
                ..Default::default()
            };
            let lines = window
                .with_text_style(Some(refinement), |window| input.read(cx).shape(width, window));
            let height =
                lines.iter().fold(px(0.), |h, line| h + line.size(line_height).height);
            size(width.unwrap_or_default(), height.max(line_height))
        });
        (id, ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) -> Lines {
        self.0.read(cx).shape(Some(bounds.size.width), window)
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        lines: &mut Lines,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus = self.0.read(cx).focus.clone();
        window.handle_input(&focus, ElementInputHandler::new(bounds, self.0.clone()), cx);
        let line_height = window.line_height();
        let lines = std::mem::take(lines);
        let focused = focus.is_focused(window);
        let now = Instant::now();
        let (scrolled, pressed) = self.0.update(cx, |input, cx| {
            input.lines = lines;
            input.emoji = emoji::prepare(&input.display())
                .emoji
                .into_iter()
                .map(|(range, index)| (range.start + '\u{E000}'.len_utf8(), index))
                .collect();
            input.bounds = Some(bounds);
            input.line_height = line_height;
            (input.focused, input.painted) = (focused, now);
            if focused {
                input.blink(cx);
            }
            // The placeholder leaves when the first sign comes, and comes
            // back after the last one has gone.
            let hidden = !input.content.is_empty();
            if std::mem::replace(&mut input.hidden, hidden) != hidden {
                input.hiding = Some(now);
            }
            (input.show_cursor(), input.press.is_some())
        });
        if scrolled {
            window.request_animation_frame();
        }
        if pressed {
            // The mouse goes on selecting when it has left the field.
            let input = self.0.clone();
            window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    input.update(cx, |input, cx| input.mouse_move(event, cx));
                }
            });
        }

        // historyComposeField: the placeholder moves 50px aside and fades in 100ms.
        let (placeholder, gone, moving) = {
            let input = self.0.read(cx);
            let turn = input.hiding.map_or(1., |since| {
                (since.elapsed().as_secs_f32() / anim::span(100).as_secs_f32()).min(1.)
            });
            let gone = if input.hidden { turn } else { 1. - turn };
            (input.placeholder.clone(), gone, turn < 1.)
        };
        if moving {
            window.request_animation_frame();
        }
        if gone < 1. && !placeholder.is_empty() {
            let style = window.text_style();
            let name = if focused { "placeholderFgActive" } else { "placeholderFg" };
            let run = TextRun {
                len: placeholder.len(),
                font: style.font(),
                color: c(name).opacity(1. - gone),
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let font_size = style.font_size.to_pixels(window.rem_size());
            let line = window.text_system().shape_line(placeholder, font_size, &[run], None);
            let origin = bounds.origin + point(px(50. * gone), px(0.));
            let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
        }

        let input = self.0.read(cx);
        let color = window.text_style().color;
        let caret = |at: Point<Pixels>| fill(Bounds::new(bounds.origin + at, size(px(1.), line_height)), color);
        let mut quads = Vec::new();
        if focused {
            let from = input.position(input.selected.start);
            let to = input.position(input.selected.end);
            if input.selected.is_empty() {
                // Shown and hidden in turns since it last moved.
                let turns = |time: Duration| input.moved.elapsed().as_millis() / time.as_millis().max(1);
                if blink_time().is_none_or(|time| turns(time) % 2 == 0) {
                    quads.push(caret(input.caret()));
                }
            } else {
                let mut y = from.y;
                while y <= to.y {
                    let left = if y == from.y { from.x } else { px(0.) };
                    let right = if y == to.y { to.x } else { bounds.size.width };
                    quads.push(fill(
                        Bounds::new(
                            bounds.origin + point(left, y),
                            size(right - left, line_height),
                        ),
                        c("msgInBgSelected"),
                    ));
                    y += line_height;
                }
            }
        }
        // Where the dragged selection would land
        if let Some(Press::Drag(_, Some(to))) = input.press {
            quads.push(caret(input.position(to)));
        }
        for quad in quads {
            window.paint_quad(quad);
        }

        let lines = self.0.update(cx, |input, _| std::mem::take(&mut input.lines));
        let mut origin = bounds.origin;
        for line in &lines {
            let _ = line.paint_background(origin, line_height, TextAlign::Left, None, window, cx);
            let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
            origin.y += line.size(line_height).height;
        }
        let pictures: Vec<_> = self.0.update(cx, |input, _| {
            input.lines = lines;
            let find = |end: usize| {
                let entity = input.entities.iter().find(|entity| {
                    matches!(entity.kind, Kind::Custom(_)) && entity.range.contains(&(end - 1))
                })?;
                // The pictures were found for the text as it was drawn before.
                input.own.iter().find(|own| own.range == entity.range).cloned()
            };
            let place = |(end, index): &(usize, u16)| (input.position(*end), *index, find(*end));
            input.emoji.iter().map(place).collect()
        });
        let font_size = window.text_style().font_size.to_pixels(window.rem_size());
        for (end, index, own) in pictures {
            let end = bounds.origin + end;
            let side = emoji::place(end, font_size, line_height).size.width.as_f32();
            let side = side * window.scale_factor();
            match own.and_then(|own| own.motions.show(own.file, &own.path, (side, side))) {
                Some(frame) => emoji::paint_own(frame, end, font_size, line_height, window),
                None => emoji::paint(index, end, font_size, line_height, window),
            }
        }
    }
}

impl Render for TextInput {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .key_context(CONTEXT)
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(|this, _: &Backspace, _, cx| this.backspace(cx)))
            .on_action(cx.listener(|this, _: &Delete, _, cx| {
                let cursor = this.cursor();
                let part = if this.selected.is_empty() { cursor..this.next(cursor) } else { this.selected.clone() };
                this.erase(part, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteWordLeft, _, cx| {
                let part = if this.selected.is_empty() { this.word_before()..this.cursor() } else { this.selected.clone() };
                this.erase(part, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteWordRight, _, cx| {
                let part = if this.selected.is_empty() { this.cursor()..this.word_after() } else { this.selected.clone() };
                this.erase(part, cx);
            }))
            .on_action(cx.listener(|this, _: &Left, _, cx| {
                let to = if this.selected.is_empty() {
                    this.previous(this.cursor())
                } else {
                    this.selected.start
                };
                if this.selected == (to..to) {
                    // At the edge the key is left to the window.
                    return cx.propagate();
                }
                this.move_to(to, cx);
            }))
            .on_action(cx.listener(|this, _: &Right, _, cx| {
                let to = if this.selected.is_empty() {
                    this.next(this.cursor())
                } else {
                    this.selected.end
                };
                if this.selected == (to..to) {
                    return cx.propagate();
                }
                this.move_to(to, cx);
            }))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.vertical(-1., false, cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.vertical(1., false, cx)))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.vertical(-1., true, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.vertical(1., true, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.vertical(-this.page(), false, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.vertical(this.page(), false, cx)))
            .on_action(cx.listener(|this, _: &SelectPageUp, _, cx| this.vertical(-this.page(), true, cx)))
            .on_action(cx.listener(|this, _: &SelectPageDown, _, cx| this.vertical(this.page(), true, cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                this.select_to(this.previous(this.cursor()), cx)
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                this.select_to(this.next(this.cursor()), cx)
            }))
            .on_action(cx.listener(|this, _: &WordLeft, _, cx| this.go(this.word_before(), false, cx)))
            .on_action(cx.listener(|this, _: &WordRight, _, cx| this.go(this.word_after(), false, cx)))
            .on_action(cx.listener(|this, _: &SelectWordLeft, _, cx| this.go(this.word_before(), true, cx)))
            .on_action(cx.listener(|this, _: &SelectWordRight, _, cx| this.go(this.word_after(), true, cx)))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &Home, _, cx| this.home(false, cx)))
            .on_action(cx.listener(|this, _: &SelectHome, _, cx| this.home(true, cx)))
            .on_action(cx.listener(|this, _: &End, _, cx| this.go(this.row().end, false, cx)))
            .on_action(cx.listener(|this, _: &SelectEnd, _, cx| this.go(this.row().end, true, cx)))
            .on_action(cx.listener(|this, _: &TextStart, _, cx| this.go(0, false, cx)))
            .on_action(cx.listener(|this, _: &SelectTextStart, _, cx| this.go(0, true, cx)))
            .on_action(cx.listener(|this, _: &TextEnd, _, cx| this.go(this.content.len(), false, cx)))
            .on_action(cx.listener(|this, _: &SelectTextEnd, _, cx| this.go(this.content.len(), true, cx)))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_as(false, cx)))
            .on_action(cx.listener(|this, _: &PastePlain, _, cx| this.paste_as(true, cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                if this.selected.is_empty() {
                    cx.propagate();
                }
                this.copy_selection(cx);
            }))
            .on_action(cx.listener(|this, _: &Cut, window, cx| this.cut(window, cx)))
            .on_action(cx.listener(|this, _: &Bold, _, cx| this.format(Kind::Bold, cx)))
            .on_action(cx.listener(|this, _: &Italic, _, cx| this.format(Kind::Italic, cx)))
            .on_action(cx.listener(|this, _: &Underline, _, cx| this.format(Kind::Underline, cx)))
            .on_action(cx.listener(|this, _: &Strike, _, cx| this.format(Kind::Strike, cx)))
            .on_action(cx.listener(|this, _: &Code, _, cx| this.format(Kind::Code, cx)))
            .on_action(cx.listener(|this, _: &Spoiler, _, cx| this.format(Kind::Spoiler, cx)))
            .on_action(cx.listener(|this, _: &MakeLink, _, cx| this.ask_link(cx)))
            .on_action(cx.listener(|this, _: &Quote, _, cx| this.format(Kind::Quote(false), cx)))
            .on_action(cx.listener(|this, _: &CodeBlock, _, cx| this.ask_code(cx)))
            .on_action(cx.listener(|this, _: &Plain, _, cx| this.clear_format(cx)))
            // `ShouldSubmit` of Telegram Desktop: a field of one line sends on
            // every Enter. In a taller one Enter or Ctrl+Enter sends, as the
            // settings say, and the other one starts a new line, as Shift+Enter
            // does; Ctrl+Shift+Enter always sends.
            .on_action(cx.listener(|this, _: &Submit, _, cx| {
                if this.multiline && CTRL_ENTER.load(Ordering::Relaxed) {
                    this.newline(cx);
                } else {
                    cx.emit(InputEvent::Submitted);
                }
            }))
            .on_action(cx.listener(|this, _: &Send, _, cx| {
                if this.multiline && !CTRL_ENTER.load(Ordering::Relaxed) {
                    this.newline(cx);
                } else {
                    cx.emit(InputEvent::Submitted);
                }
            }))
            .on_action(cx.listener(|_, _: &SendNow, _, cx| cx.emit(InputEvent::Submitted)))
            .on_action(cx.listener(|this, _: &Newline, _, cx| {
                if this.multiline {
                    this.newline(cx);
                } else {
                    cx.emit(InputEvent::Submitted);
                }
            }))
            .on_action(cx.listener(|this, _: &ShowMenu, _, cx| this.show_menu(cx)))
            .on_key_down(cx.listener(Self::key_down))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    window.focus(&this.focus, cx);
                    let (at, _) = this.offset_for_mouse(event.position);
                    if !(this.selected.start..=this.selected.end).contains(&at) {
                        this.move_to(at, cx);
                    }
                    this.open_menu(event.position, cx);
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .child(TextElement(cx.entity()))
            .children(self.render_menu(window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::Keystroke;
    use std::collections::HashSet;

    #[test]
    fn a_replacement_is_found_again_after_other_changes() {
        // Typing after it and before it
        assert_eq!(follow(2..5, &(5..5), 3), Some(2..5));
        assert_eq!(follow(2..5, &(0..0), 2), Some(4..7));
        assert_eq!(follow(2..5, &(2..2), 1), Some(3..6));
        assert_eq!(follow(2..5, &(0..2), 0), Some(0..3));
        // What touches it makes it text like any other.
        assert_eq!(follow(2..5, &(3..3), 1), None);
        assert_eq!(follow(2..5, &(4..6), 0), None);
        assert_eq!(follow(2..5, &(1..3), 5), None);
    }

    #[test]
    fn nothing_is_replaced_in_code() {
        let code = [Part { range: 4..8, kind: Kind::Code }];
        assert!(in_code("the code here", &code, 6));
        assert!(in_code("the code here", &code, 8));
        assert!(!in_code("the code here", &code, 4));
        assert!(!in_code("the code here", &code, 10));
        assert!(in_code("say `x --", &[], 9));
        assert!(!in_code("say `x` --", &[], 10));
        // One backquote ends with its line, three of them go on.
        assert!(!in_code("`x\nnext --", &[], 10));
        assert!(in_code("```\nlet a = b --", &[], 16));
        assert!(!in_code("```\ncode\n``` --", &[], 15));
    }

    #[test]
    fn the_new_keys_are_keys_and_come_once() {
        let mut seen = HashSet::new();
        for (keys, _) in keys() {
            let keystroke = Keystroke::parse(keys).expect(keys);
            assert!(seen.insert(keystroke), "{keys} is named twice");
        }
    }
}
