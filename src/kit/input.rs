//! A text field: wrapping, selection, undo, clipboard and IME support.

#[path = "input_body.rs"]
mod body;
#[path = "input_clip.rs"]
mod clip;
#[path = "input_history.rs"]
mod history;
#[path = "input_menu.rs"]
mod menu;
#[path = "input_replaces.rs"]
pub mod replaces;
#[path = "input_words.rs"]
pub mod words;

use crate::{
    kit::anim, kit::emoji, kit::spelling::{self, Spelled}, messages::format,
    messages::rich::{self, Entity as Part, Kind, Link},
    kit::theme::c,
    telegram::written::{self, Written},
};
use body::{Body, Did};
use gpui::{
    Action, App, AvailableSpace, Bounds, ClipboardEntry, ContentMask, Context, CursorStyle, DispatchPhase,
    Element, ElementId, ElementInputHandler, Entity, EntityInputHandler, EventEmitter,
    FocusHandle, Focusable, GlobalElementId, InspectorElementId, KeyDownEvent, LayoutId,
    MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, ScrollHandle,
    SharedString, Style, TextAlign, TextRun, UTF16Selection, Window, WrappedLine, actions, div,
    fill, point, prelude::*, px, relative, size,
};
use history::Step;
use menu::MenuKey;
use smallvec::SmallVec;
use std::{
    ops::Range,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration, Instant},
};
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

/// Text goes into the clipboard with its formatting.
pub fn copy_written(text: &Written, cx: &App) {
    crate::app::hidden::copy_with(cx, clip::item(text), clip::desktop_copy(text));
}

pub enum InputEvent {
    Changed,
    Submitted,
    /// Paste was pressed while the clipboard had pictures or files, not text.
    PastedFiles,
    /// The user wants to make a link.
    Link,
    /// The user wants to make a block of code.
    Code,
}

type Lines = SmallVec<[WrappedLine; 1]>;

/// What the pressed button of the mouse is doing. The places are those of
/// the text as it is: a change of the text ends the press.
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
    /// The text, its selection and its history
    body: Body,
    placeholder: SharedString,
    /// `kit::field` draws the placeholder, above the text or in its place.
    outside: bool,
    multiline: bool,
    /// Where the text is wrapped the cursor is at the end of a row, unless it
    /// was put at the start of the row below.
    low: bool,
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
    /// Whether the cursor was shown when the field was last painted: it has
    /// the focus in the window that the user works in. And when that was
    focused: bool,
    painted: Instant,
    /// Whether the placeholder is hidden, and since when it leaves or comes back
    hidden: bool,
    hiding: Option<Instant>,
    menu: Option<menu::Menu>,
    spelled: Spelled,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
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
            // Tab comes to every field.
            focus: cx.focus_handle().tab_stop(true),
            body: Body::default(),
            placeholder: placeholder.into(),
            outside: false,
            multiline: false,
            low: false,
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
            spelled: Spelled::default(),
        }
    }

    pub fn multiline(mut self) -> Self {
        self.multiline = true;
        self
    }

    /// Lets the user format the text.
    pub fn rich(mut self) -> Self {
        self.body.rich = true;
        self
    }

    pub fn masked(mut self) -> Self {
        self.body.masked = true;
        self
    }

    pub fn text(&self) -> &str {
        &self.body.content
    }

    /// What the field says while it is empty. It is told of before the field
    /// is drawn, so nothing has to be drawn again.
    pub fn say(&mut self, placeholder: impl Into<SharedString>) {
        self.placeholder = placeholder.into();
    }

    /// The placeholder for who draws it instead of the input from now on
    pub fn words_outside(&mut self) -> SharedString {
        self.outside = true;
        self.placeholder.clone()
    }

    pub fn entities(&self) -> &[Part] {
        &self.body.entities
    }

    pub fn written(&self) -> Written {
        self.body.written()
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
        let entities = if self.body.rich { new.entities.clone() } else { Vec::new() };
        self.body.history.clear();
        self.body.set(Written { text: new.text.clone(), entities }, new.text.len());
        self.put_done(cx);
    }

    /// Empties the field and returns what was in it.
    pub fn take(&mut self, cx: &mut Context<Self>) -> String {
        let text = std::mem::take(&mut self.body.content);
        self.body.history.clear();
        self.body.set(Written::default(), 0);
        self.put_done(cx);
        text
    }

    /// Writes what was typed in another way, as numbers of phones are. No
    /// step leads back to how it was.
    pub fn rewritten(&mut self, text: &str, cursor: usize, cx: &mut Context<Self>) {
        self.put(&text.to_string().into(), cx);
        self.move_to(cursor, cx);
    }

    /// The placeholder does not move for a text that was put from outside:
    /// `setTextWithTags` of Telegram Desktop ends its animations.
    fn put_done(&mut self, cx: &mut Context<Self>) {
        (self.hidden, self.hiding) = (!self.body.content.is_empty(), None);
        self.changed(cx);
    }

    /// Where the cursor is, unless something is selected or being composed.
    pub fn cursor_alone(&self) -> Option<usize> {
        (self.body.selected.is_empty() && self.body.marked.is_none()).then(|| self.cursor())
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
        if self.body.content.get(part.clone()).is_none() {
            return;
        }
        let link = |user| Part { range: 0..text.len(), kind: Kind::Link(Link::User(user)) };
        let new = Written { text: format!("{text} "), entities: user.map(link).into_iter().collect() };
        self.edit(part, &new, Step::Alone, cx);
    }

    pub fn has_selection(&self) -> bool {
        !self.body.selected.is_empty()
    }

    /// Changes the formatting as a step that can be taken back.
    fn restyle(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Vec<Part>)) {
        if self.body.restyle(change) {
            self.changed(cx);
        }
    }

    /// Puts formatting on the selection or takes it off.
    pub fn format(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if !self.body.rich {
            return;
        }
        let part = if format::is_block(&kind) {
            written::lines(&self.body.content, &self.body.selected)
        } else {
            self.body.selected.clone()
        };
        if !part.is_empty() {
            self.restyle(cx, |entities| format::toggle(entities, &part, kind));
        }
    }

    pub fn ask_code(&mut self, cx: &mut Context<Self>) {
        if self.body.rich {
            cx.emit(InputEvent::Code);
        }
    }

    /// The lines that would become a block of code, and its present language.
    pub fn code_here(&self) -> Option<(Range<usize>, String)> {
        let part = written::lines(&self.body.content, &self.body.selected);
        let old = self.body.entities.iter().find_map(|entity| match &entity.kind {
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
        if self.body.content.get(part.clone()).is_none() {
            return;
        }
        self.restyle(cx, |entities| {
            written::remove(entities, &part, |_| true);
            written::add(entities, &part, Kind::Pre(language));
        });
    }

    pub fn clear_format(&mut self, cx: &mut Context<Self>) {
        if self.body.rich {
            let part = self.body.selected.clone();
            let lines = written::lines(&self.body.content, &part);
            self.restyle(cx, |entities| {
                let formatting =
                    |kind: &Kind| !matches!(kind, Kind::Custom(_)) && !format::is_block(kind);
                written::remove(entities, &part, formatting);
                written::remove(entities, &lines, format::is_block);
            });
        }
    }

    pub fn ask_link(&mut self, cx: &mut Context<Self>) {
        if self.body.rich {
            // Telegram Desktop starts the box with an address from the clipboard.
            let offered = cx.read_from_clipboard().and_then(|item| clip::link(&item));
            self.offered = offered.unwrap_or_default();
            cx.emit(InputEvent::Link);
        }
    }

    /// The link that all of the selection is in: its part of the text and its address.
    fn linked(&self) -> Option<(Range<usize>, &str)> {
        let part = &self.body.selected;
        self.body.entities.iter().find_map(|entity| match &entity.kind {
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
        let selected = self.body.selected.clone();
        let (part, url) = match self.linked() {
            // The cursor alone means the whole link.
            Some((whole, address)) if selected.is_empty() => (whole, address),
            Some((_, address)) => (selected, address),
            None => (selected, self.offered.as_str()),
        };
        let text = self.body.content[part.clone()].to_string();
        (part, text, url.to_string())
    }

    pub fn put_link(&mut self, part: Range<usize>, text: &str, url: String, cx: &mut Context<Self>) {
        // The box was over the field, so nothing has changed there.
        if self.body.content.get(part.clone()).is_none() {
            return;
        }
        let new = format::linked(&self.body.written(), part.clone(), text, url);
        let cursor = part.start + text.len();
        if self.body.rewrite(new, part.start, cursor) {
            self.changed(cx);
        } else {
            self.move_to(cursor, cx);
        }
    }

    /// What is drawn. Masking keeps byte offsets simple by using one-byte dots.
    fn display(&self) -> SharedString {
        if self.body.masked {
            "*".repeat(self.body.content.len()).into()
        } else {
            self.body.content.clone().into()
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
        let runs = if self.body.entities.is_empty() {
            prepared.runs(run)
        } else {
            rich::field_runs(&prepared, &self.body.entities, &rich::Look {
                text: style.color,
                link: c("historyLinkInFg"),
                mono: c("msgInMonoFg"),
                bar: c("windowBgOver"),
                selection: c("msgInBgSelected"),
            })
        };
        let runs = match spelling::on() {
            true => spelling::mark(runs, &self.spelled.wrong, c("attentionButtonFg")),
            false => runs,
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
        self.body.cursor()
    }

    /// The cursor is shown for a moment after every move, the view follows
    /// it, and the menu has nothing to act on any more.
    fn touched(&mut self, cx: &mut Context<Self>) {
        self.moved = Instant::now();
        self.reveal = true;
        self.low = false;
        self.menu = None;
        cx.notify();
    }

    /// After the text has changed: the owner hears of it, and what the mouse
    /// held were places in the old text.
    fn changed(&mut self, cx: &mut Context<Self>) {
        self.press = None;
        self.spell(cx);
        cx.emit(InputEvent::Changed);
        self.touched(cx);
    }

    /// The spelling is checked in the fields for messages, once nothing has
    /// been typed for a moment: SpellingHighlighter.
    fn spell(&mut self, cx: &mut Context<Self>) {
        self.spelled.under = None;
        if !self.body.rich || !spelling::on() {
            self.spelled = Spelled::default();
            return;
        }
        let text = self.body.content.clone();
        self.spelled.follow(&text);
        self.spelled.task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let wrong = spelling::check(text.clone()).await;
            let _ = this.update(cx, |this, cx| {
                // Code and addresses are written as they have to be.
                let entities = &this.body.entities;
                let own = |range: &Range<usize>| {
                    entities.iter().any(|entity| {
                        let exact = matches!(entity.kind, Kind::Code | Kind::Pre(_) | Kind::Link(_));
                        exact && entity.range.start < range.end && entity.range.end > range.start
                    })
                };
                let wrong = wrong.into_iter().filter(|range| !own(range)).collect();
                if this.body.content == text {
                    this.spelled.checked(text, wrong);
                    cx.notify();
                }
            });
        }));
    }

    /// Finds what can be put in place of a wrong word under the menu.
    fn spell_menu(&mut self, at: usize, cx: &mut Context<Self>) {
        self.spelled.under = self.spelled.at(at).filter(|_| spelling::on()).map(|range| (range, Vec::new()));
        let Some((range, _)) = self.spelled.under.clone() else { return };
        let Some(word) = self.body.content.get(range.clone()).map(String::from) else { return };
        cx.spawn(async move |this, cx| {
            let words = spelling::suggest(word).await;
            let _ = this.update(cx, |this, cx| {
                if let Some((under, offered)) = &mut this.spelled.under
                    && *under == range
                {
                    *offered = words;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Puts one of the offered words in place of the wrong one.
    fn spell_fix(&mut self, at: usize, cx: &mut Context<Self>) {
        let Some((range, words)) = self.spelled.under.take() else { return };
        if let Some(word) = words.get(at).filter(|_| self.body.content.get(range.clone()).is_some()) {
            self.edit(range, &word.clone().into(), Step::Alone, cx);
        }
    }

    fn spell_learn(&mut self, keep: bool, cx: &mut Context<Self>) {
        let Some((range, _)) = self.spelled.under.take() else { return };
        let Some(word) = self.body.content.get(range).map(str::to_lowercase) else { return };
        spelling::learn(&word, keep);
        self.spell(cx);
        let content = &self.body.content;
        self.spelled.wrong.retain(|range| content.get(range.clone()).is_none_or(|other| other.to_lowercase() != word));
        cx.notify();
    }

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.body.move_to(offset);
        self.touched(cx);
    }

    fn select_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.body.select_to(offset);
        self.touched(cx);
    }

    fn select(&mut self, anchor: usize, head: usize, cx: &mut Context<Self>) {
        self.body.select(anchor, head);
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

    /// The same for the arrows and for deleting by words. With nothing
    /// selected at the edge of the text, the key is left to the window.
    fn arrow(&mut self, to: usize, select: bool, cx: &mut Context<Self>) {
        if self.body.selected == (to..to) {
            return cx.propagate();
        }
        self.go(to, select, cx);
    }

    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        self.select(0, self.body.content.len(), cx);
    }

    /// What clicks of the mouse take at a place: nothing, a word or a paragraph.
    fn taken(&self, clicks: usize, at: usize) -> Range<usize> {
        match clicks {
            1 => at..at,
            2 if !self.body.masked => words::word(&self.body.content, at),
            _ => words::paragraph(&self.body.content, at),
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

    /// Where a place of the text is in the window
    pub fn spot(&self, offset: usize) -> Option<Point<Pixels>> {
        Some(self.bounds?.origin + self.position(offset))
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
        let safe = |row: Range<usize>| self.body.floor(row.start)..self.body.floor(row.end);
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
        if self.body.content.is_empty() || at.y < px(0.) {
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
                return (self.body.floor(start + inner), low);
            }
            start += line.len() + 1;
            y += height;
        }
        (self.body.content.len(), false)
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
    /// Only an arrow, and not a page key, leads out of a quote there.
    fn vertical(&mut self, rows: f32, select: bool, arrow: bool, cx: &mut Context<Self>) {
        let at = self.caret();
        let (offset, low) = self.offset_at(point(at.x, at.y + self.line_height * (rows + 0.5)));
        if offset != self.cursor() {
            self.go(offset, select, cx);
            self.low = low;
        } else if select || !arrow || !self.leave_block(rows < 0., cx) {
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
        if !self.body.selected.is_empty() || !self.body.entities.iter().any(around) {
            return false;
        }
        self.body.step_out(up);
        self.changed(cx);
        true
    }

    fn home(&mut self, select: bool, cx: &mut Context<Self>) {
        let start = self.row().start;
        self.go(start, select, cx);
        // The start of a row that the text was wrapped to
        self.low = start > 0 && !self.body.content[..start].ends_with('\n');
    }

    fn from_utf16(&self, offset: usize) -> usize {
        let mut units = 0;
        for (i, ch) in self.body.content.char_indices() {
            if units >= offset {
                return i;
            }
            units += ch.len_utf16();
        }
        self.body.content.len()
    }

    fn to_utf16(&self, offset: usize) -> usize {
        self.body.content[..offset].encode_utf16().count()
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

    /// Puts `new` in place of a part of the text, as a step that can be taken back.
    fn edit(&mut self, part: Range<usize>, new: &Written, step: Step, cx: &mut Context<Self>) {
        if self.body.edit(part, new, step) {
            self.changed(cx);
        }
    }

    pub fn erase(&mut self, part: Range<usize>, cx: &mut Context<Self>) {
        self.edit(part, &Written::default(), Step::Alone, cx);
    }

    pub fn insert(&mut self, text: &str, _: &mut Window, cx: &mut Context<Self>) {
        self.edit(self.body.selected.clone(), &text.to_string().into(), Step::Alone, cx);
    }

    pub fn insert_custom(&mut self, emoji: &str, id: i64, cx: &mut Context<Self>) {
        self.edit(self.body.selected.clone(), &Written::custom(emoji, id), Step::Alone, cx);
    }

    /// Backspace, and with `word` Ctrl+Backspace. With nothing to delete the
    /// key is left to the window.
    fn backspace(&mut self, word: bool, cx: &mut Context<Self>) {
        match self.body.backspace(word) {
            Did::Changed => self.changed(cx),
            Did::Moved => self.touched(cx),
            Did::Nothing => cx.propagate(),
        }
    }

    pub fn undo(&mut self, cx: &mut Context<Self>) {
        if self.body.undo() {
            self.changed(cx);
        }
    }

    pub fn redo(&mut self, cx: &mut Context<Self>) {
        if self.body.redo() {
            self.changed(cx);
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
        let formatted = if self.body.rich && !plain { clip::read(&item) } else { None };
        let mut new = formatted.unwrap_or_else(|| text.replace("\r\n", "\n").into());
        if !self.multiline {
            // One byte for another: the formatting stays in its place.
            new.text = new.text.replace('\n', " ");
        }
        self.edit(self.body.selected.clone(), &new, Step::Alone, cx);
    }

    pub fn cut(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if self.has_selection() && !self.body.masked {
            self.copy_selection(cx);
            self.erase(self.body.selected.clone(), cx);
        }
    }

    pub fn copy_selection(&self, cx: &mut Context<Self>) {
        if self.has_selection() && !self.body.masked {
            copy_written(&self.body.written().part(&self.body.selected), cx);
        }
    }

    fn newline(&mut self, cx: &mut Context<Self>) {
        self.body.newline();
        self.changed(cx);
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let (offset, low) = self.offset_for_mouse(e.position);
        if e.modifiers.shift {
            self.select_to(offset, cx);
            let selected = &self.body.selected;
            let anchor = if self.body.reversed { selected.end } else { selected.start };
            self.press = Some(Press::Select(1, anchor..anchor));
        } else if e.click_count == 1 && !self.body.masked && self.body.selected.contains(&offset) {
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
            // The selection goes to where it was dragged, or with Ctrl a copy of it.
            Some(Press::Drag(_, Some(to))) => {
                if self.body.drop_selection(to, e.modifiers.control) {
                    self.changed(cx);
                } else {
                    cx.notify();
                }
            }
            _ => {}
        }
    }

    fn show_menu(&mut self, cx: &mut Context<Self>) {
        let below = self.caret() + point(px(0.), self.line_height);
        let at = self.bounds.map_or(below, |bounds| bounds.origin + below);
        self.spell_menu(self.cursor(), cx);
        self.open_menu(at, cx);
    }

    fn key_down(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let alone = !event.keystroke.modifiers.modified();
        match event.keystroke.key.as_str() {
            "escape" if self.close_menu() => cx.notify(),
            "menu" if alone => self.show_menu(cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Lets the cursor blink while it is shown: each time the timer sleeps
    /// until the cursor turns next, counted from its last move.
    fn blink(&mut self, cx: &mut Context<Self>) {
        let Some(time) = blink_time().filter(|_| !self.blinking) else { return };
        self.blinking = true;
        cx.spawn(async move |this, cx| {
            loop {
                let left = this.update(cx, |this, cx| {
                    cx.notify();
                    let passed = this.moved.elapsed().as_nanos() % time.as_nanos().max(1);
                    let left = time.saturating_sub(Duration::from_nanos(passed as u64));
                    (this.focused && this.painted.elapsed() < time * 3).then_some(left)
                });
                let Ok(Some(left)) = left else { break };
                cx.background_executor().timer(left).await;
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
        Some(self.body.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.body.selected),
            reversed: self.body.reversed,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.body.marked.as_ref().map(|r| self.range_to_utf16(r))
    }

    fn unmark_text(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.body.settle();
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
            .or(self.body.marked.take())
            .unwrap_or(self.body.selected.clone());
        if self.body.typed(range, text) {
            self.changed(cx);
        }
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let part = range
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.body.marked.clone())
            .unwrap_or(self.body.selected.clone());
        self.body.compose(part.clone(), text);
        if let Some(selected) = selected.filter(|_| !text.is_empty()) {
            let base = self.to_utf16(part.start);
            self.body.selected =
                self.range_from_utf16(&(base + selected.start..base + selected.end));
        }
        self.changed(cx);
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
        // The cursor is for the window that the user works in. A hidden
        // window of the checks never is that one, and shows it all the same.
        let active = focused && (window.is_window_active() || crate::app::hidden::on());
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
            (input.focused, input.painted) = (active, now);
            if active {
                input.blink(cx);
            }
            // The placeholder leaves when the first sign comes, and comes
            // back after the last one has gone.
            let hidden = !input.body.content.is_empty();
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
        if gone < 1. && !placeholder.is_empty() && !self.0.read(cx).outside {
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
            // What a bot asks to say may be longer than the field.
            window.with_content_mask(Some(ContentMask { bounds }), |window| {
                let _ = line.paint(origin, line_height, TextAlign::Left, None, window, cx);
            });
        }

        let input = self.0.read(cx);
        let color = window.text_style().color;
        let caret = |at: Point<Pixels>| fill(Bounds::new(bounds.origin + at, size(px(1.), line_height)), color);
        let selected = &input.body.selected;
        let mut quads = Vec::new();
        if active && selected.is_empty() {
            // Shown and hidden in turns since it last moved.
            let turns = |time: Duration| input.moved.elapsed().as_millis() / time.as_millis().max(1);
            if blink_time().is_none_or(|time| turns(time) % 2 == 0) {
                quads.push(caret(input.caret()));
            }
        } else if focused && !selected.is_empty() {
            let from = input.position(selected.start);
            let to = input.position(selected.end);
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
                let entity = input.body.entities.iter().find(|entity| {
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
            .on_action(cx.listener(|this, _: &Backspace, _, cx| this.backspace(false, cx)))
            .on_action(cx.listener(|this, _: &DeleteWordLeft, _, cx| this.backspace(true, cx)))
            .on_action(cx.listener(|this, _: &Delete, _, cx| {
                let cursor = this.cursor();
                let selected = this.body.selected.clone();
                let part = if selected.is_empty() { cursor..this.body.next(cursor) } else { selected };
                this.erase(part, cx);
            }))
            .on_action(cx.listener(|this, _: &DeleteWordRight, _, cx| {
                let selected = this.body.selected.clone();
                let part = if selected.is_empty() { this.cursor()..this.body.word_after() } else { selected };
                this.erase(part, cx);
            }))
            // The arrows and Enter are for the menu of the field while it is open.
            .on_action(cx.listener(|this, _: &Left, window, cx| {
                if this.menu_key(MenuKey::Left, window, cx) {
                    return;
                }
                let selected = this.body.selected.clone();
                let to = if selected.is_empty() { this.body.previous(selected.end) } else { selected.start };
                this.arrow(to, false, cx);
            }))
            .on_action(cx.listener(|this, _: &Right, window, cx| {
                if this.menu_key(MenuKey::Right, window, cx) {
                    return;
                }
                let selected = this.body.selected.clone();
                let to = if selected.is_empty() { this.body.next(selected.end) } else { selected.end };
                this.arrow(to, false, cx);
            }))
            .on_action(cx.listener(|this, _: &Up, window, cx| {
                if !this.menu_key(MenuKey::Up, window, cx) {
                    this.vertical(-1., false, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &Down, window, cx| {
                if !this.menu_key(MenuKey::Down, window, cx) {
                    this.vertical(1., false, true, cx);
                }
            }))
            .on_action(cx.listener(|this, _: &SelectUp, _, cx| this.vertical(-1., true, true, cx)))
            .on_action(cx.listener(|this, _: &SelectDown, _, cx| this.vertical(1., true, true, cx)))
            .on_action(cx.listener(|this, _: &PageUp, _, cx| this.vertical(-this.page(), false, false, cx)))
            .on_action(cx.listener(|this, _: &PageDown, _, cx| this.vertical(this.page(), false, false, cx)))
            .on_action(cx.listener(|this, _: &SelectPageUp, _, cx| {
                this.vertical(-this.page(), true, false, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectPageDown, _, cx| {
                this.vertical(this.page(), true, false, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                this.arrow(this.body.previous(this.cursor()), true, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                this.arrow(this.body.next(this.cursor()), true, cx)
            }))
            .on_action(cx.listener(|this, _: &WordLeft, _, cx| this.arrow(this.body.word_before(), false, cx)))
            .on_action(cx.listener(|this, _: &WordRight, _, cx| this.arrow(this.body.word_after(), false, cx)))
            .on_action(cx.listener(|this, _: &SelectWordLeft, _, cx| {
                this.arrow(this.body.word_before(), true, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectWordRight, _, cx| {
                this.arrow(this.body.word_after(), true, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| this.select_all(cx)))
            .on_action(cx.listener(|this, _: &Home, _, cx| this.home(false, cx)))
            .on_action(cx.listener(|this, _: &SelectHome, _, cx| this.home(true, cx)))
            .on_action(cx.listener(|this, _: &End, _, cx| this.go(this.row().end, false, cx)))
            .on_action(cx.listener(|this, _: &SelectEnd, _, cx| this.go(this.row().end, true, cx)))
            .on_action(cx.listener(|this, _: &TextStart, _, cx| this.go(0, false, cx)))
            .on_action(cx.listener(|this, _: &SelectTextStart, _, cx| this.go(0, true, cx)))
            .on_action(cx.listener(|this, _: &TextEnd, _, cx| {
                this.go(this.body.content.len(), false, cx)
            }))
            .on_action(cx.listener(|this, _: &SelectTextEnd, _, cx| {
                this.go(this.body.content.len(), true, cx)
            }))
            .on_action(cx.listener(|this, _: &Undo, _, cx| this.undo(cx)))
            .on_action(cx.listener(|this, _: &Redo, _, cx| this.redo(cx)))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.paste_as(false, cx)))
            .on_action(cx.listener(|this, _: &PastePlain, _, cx| this.paste_as(true, cx)))
            .on_action(cx.listener(|this, _: &Copy, _, cx| {
                if !this.has_selection() {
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
            .on_action(cx.listener(|this, _: &Submit, window, cx| {
                if this.menu_key(MenuKey::Enter, window, cx) {
                    return;
                }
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
                    let selected = &this.body.selected;
                    if !(selected.start..=selected.end).contains(&at) {
                        this.move_to(at, cx);
                    }
                    this.spell_menu(at, cx);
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
    fn the_new_keys_are_keys_of_their_own() {
        let mut seen = HashSet::new();
        for (keys, _) in keys() {
            let keystroke = Keystroke::parse(keys).expect(keys);
            // As in the table of `app/keys.rs`: a sign is written as its key with Shift.
            let signs = "~!@#$%^&*()_+{}|:\"<>?";
            assert!(!signs.contains(keystroke.key.as_str()), "{keys}: write the key and shift");
            // A letter or a sign alone would be typed, not acted on.
            let named = keystroke.key.chars().count() > 1;
            assert!(named || keystroke.modifiers.control, "{keys} would be typed");
            assert!(seen.insert(keystroke), "{keys} is named twice");
        }
    }
}
