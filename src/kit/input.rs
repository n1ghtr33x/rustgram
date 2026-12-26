//! A text field: wrapping, selection, clipboard and IME support.

use crate::{
    kit::emoji, messages::format,
    messages::rich::{self, Entity as Part, Kind, Link},
    kit::theme::c,
    telegram::written::{self, Written},
};
use gpui::{
    App, AvailableSpace, Bounds, ClipboardItem, Context, CursorStyle, Element, ElementId,
    ElementInputHandler, Entity, EntityInputHandler, EventEmitter, FocusHandle, Focusable,
    GlobalElementId, InspectorElementId, KeyBinding, LayoutId, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, Style, TextAlign, TextRun,
    UTF16Selection, Window, WrappedLine, actions, div, fill, point, prelude::*, px, relative, size,
};
use smallvec::SmallVec;
use std::{
    ops::Range,
    sync::atomic::{AtomicBool, Ordering},
};
use unicode_segmentation::UnicodeSegmentation;

actions!(
    field,
    [
        Backspace, Delete, Left, Right, Up, Down, SelectLeft, SelectRight, SelectAll, Home, End,
        Paste, Cut, Copy, Submit, Newline, Bold, Italic, Underline, Strike, Code, Spoiler,
        MakeLink, Plain, Quote, CodeBlock, Send
    ]
);

/// Whether only Ctrl+Enter sends and Enter starts a new line.
pub static CTRL_ENTER: AtomicBool = AtomicBool::new(false);

pub fn bind_keys(cx: &mut App) {
    let k = Some("TextInput");
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, k),
        KeyBinding::new("delete", Delete, k),
        KeyBinding::new("left", Left, k),
        KeyBinding::new("right", Right, k),
        KeyBinding::new("up", Up, k),
        KeyBinding::new("down", Down, k),
        KeyBinding::new("shift-left", SelectLeft, k),
        KeyBinding::new("shift-right", SelectRight, k),
        KeyBinding::new("ctrl-a", SelectAll, k),
        KeyBinding::new("ctrl-v", Paste, k),
        KeyBinding::new("ctrl-c", Copy, k),
        // For text selected in messages when no field has the focus
        KeyBinding::new("ctrl-c", Copy, None),
        KeyBinding::new("ctrl-x", Cut, k),
        KeyBinding::new("ctrl-b", Bold, k),
        KeyBinding::new("ctrl-i", Italic, k),
        KeyBinding::new("ctrl-u", Underline, k),
        KeyBinding::new("ctrl-shift-x", Strike, k),
        KeyBinding::new("ctrl-shift-m", Code, k),
        KeyBinding::new("ctrl-shift-p", Spoiler, k),
        KeyBinding::new("ctrl-k", MakeLink, k),
        KeyBinding::new("ctrl-shift-n", Plain, k),
        // Windows may already have made another sign of the point.
        KeyBinding::new("ctrl-shift-.", Quote, k),
        KeyBinding::new("ctrl->", Quote, k),
        KeyBinding::new("ctrl-shift-k", CodeBlock, k),
        KeyBinding::new("home", Home, k),
        KeyBinding::new("end", End, k),
        KeyBinding::new("enter", Submit, k),
        KeyBinding::new("ctrl-enter", Send, k),
        KeyBinding::new("shift-enter", Newline, k),
    ]);
}

pub enum InputEvent {
    Changed,
    Submitted,
    /// Paste was pressed while the clipboard had pictures or files, not text.
    PastedFiles,
    /// The right button was pressed in a field with formatting.
    Menu(Point<Pixels>),
    /// The user wants to make a link.
    Link,
    /// The user wants to make a block of code.
    Code,
}

type Lines = SmallVec<[WrappedLine; 1]>;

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
    marked: Option<Range<usize>>,
    lines: Lines,
    /// Ends of the emoji glyphs and what to paint there.
    emoji: Vec<(usize, u16)>,
    /// Pictures of the custom emoji, given from outside
    pub own: Vec<emoji::Own>,
    bounds: Option<Bounds<Pixels>>,
    line_height: Pixels,
    selecting: bool,
}

impl EventEmitter<InputEvent> for TextInput {}

impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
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
            marked: None,
            lines: Lines::new(),
            emoji: Vec::new(),
            own: Vec::new(),
            bounds: None,
            line_height: px(18.),
            selecting: false,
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

    /// Replaces everything; the cursor goes to the end.
    pub fn set(&mut self, text: &str, cx: &mut Context<Self>) {
        self.put(&text.to_string().into(), cx);
    }

    pub fn put(&mut self, new: &Written, cx: &mut Context<Self>) {
        let text = &new.text;
        self.entities = if self.rich { new.entities.clone() } else { Vec::new() };
        self.content = text.to_string();
        self.selected = text.len()..text.len();
        self.reversed = false;
        self.marked = None;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    /// Empties the field and returns what was in it.
    pub fn take(&mut self, cx: &mut Context<Self>) -> String {
        self.selected = 0..0;
        self.reversed = false;
        self.marked = None;
        self.entities.clear();
        cx.emit(InputEvent::Changed);
        cx.notify();
        std::mem::take(&mut self.content)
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
        let mut new = self.written();
        let end = part.start + text.len();
        new.text.replace_range(part.clone(), &format!("{text} "));
        written::replace(&mut new.entities, &part, text.len() + 1);
        if let Some(user) = user {
            written::add(&mut new.entities, &(part.start..end), Kind::Link(Link::User(user)));
        }
        self.put(&new, cx);
        self.move_to(end + 1, cx);
    }

    pub fn has_selection(&self) -> bool {
        !self.selected.is_empty()
    }

    fn formatted(&mut self, cx: &mut Context<Self>) {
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
            format::toggle(&mut self.entities, &part, kind);
            self.formatted(cx);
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
        written::remove(&mut self.entities, &part, |_| true);
        written::add(&mut self.entities, &part, Kind::Pre(language));
        self.formatted(cx);
    }

    pub fn clear_format(&mut self, cx: &mut Context<Self>) {
        if self.rich {
            let formatting = |kind: &Kind| !matches!(kind, Kind::Custom(_)) && !format::is_block(kind);
            written::remove(&mut self.entities, &self.selected, formatting);
            let lines = written::lines(&self.content, &self.selected);
            written::remove(&mut self.entities, &lines, format::is_block);
            self.formatted(cx);
        }
    }

    pub fn ask_link(&mut self, cx: &mut Context<Self>) {
        if self.rich {
            cx.emit(InputEvent::Link);
        }
    }

    /// The part a link would be made of, its text and the present address.
    pub fn link_here(&self) -> (Range<usize>, String, String) {
        let mut part = self.selected.clone();
        let mut url = String::new();
        for entity in &self.entities {
            if let Kind::Link(Link::Hidden(address)) = &entity.kind
                && entity.range.start <= part.start
                && entity.range.end >= part.end
            {
                url = address.clone();
                // The cursor alone means the whole link.
                if part.is_empty() {
                    part = entity.range.clone();
                }
                break;
            }
        }
        let text = self.content[part.clone()].to_string();
        (part, text, url)
    }

    pub fn put_link(&mut self, part: Range<usize>, text: &str, url: String, cx: &mut Context<Self>) {
        // The box was over the field, so nothing has changed there.
        if self.content.get(part.clone()).is_none() {
            return;
        }
        let new = format::linked(&self.written(), part.clone(), text, url);
        self.put(&new, cx);
        self.move_to(part.start + text.len(), cx);
    }

    /// What is drawn. Masking keeps byte offsets simple by using one-byte dots.
    fn display(&self) -> SharedString {
        if self.content.is_empty() {
            self.placeholder.clone()
        } else if self.masked {
            "*".repeat(self.content.len()).into()
        } else {
            self.content.clone().into()
        }
    }

    fn shape(&self, width: Option<Pixels>, window: &Window) -> Lines {
        let style = window.text_style();
        let prepared = emoji::prepare(&self.display());
        let color = if self.content.is_empty() { c("placeholderFg") } else { style.color };
        let run = TextRun {
            len: prepared.text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs = if self.entities.is_empty() {
            prepared.runs(run)
        } else {
            rich::field_runs(&prepared, &self.entities, &rich::Look {
                text: color,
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

    fn move_to(&mut self, offset: usize, cx: &mut Context<Self>) {
        self.selected = offset..offset;
        self.reversed = false;
        cx.notify();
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
        cx.notify();
    }

    fn previous(&self, offset: usize) -> usize {
        self.content[..offset].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    fn next(&self, offset: usize) -> usize {
        self.content[offset..].graphemes(true).next().map_or(offset, |g| offset + g.len())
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

    fn offset_at(&self, at: Point<Pixels>) -> usize {
        if self.content.is_empty() || at.y < px(0.) {
            return 0;
        }
        let (mut start, mut y) = (0, px(0.));
        for line in &self.lines {
            let height = line.size(self.line_height).height;
            if at.y < y + height {
                let inner = line
                    .closest_index_for_position(point(at.x.max(px(0.)), at.y - y), self.line_height)
                    .unwrap_or_else(|nearest| nearest);
                return self.floor_boundary(start + inner);
            }
            start += line.len() + 1;
            y += height;
        }
        self.content.len()
    }

    fn floor_boundary(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.content.len());
        while !self.content.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    fn offset_for_mouse(&self, position: Point<Pixels>) -> usize {
        self.bounds.map_or(0, |b| self.offset_at(position - b.origin))
    }

    fn vertical(&mut self, rows: f32, cx: &mut Context<Self>) {
        let at = self.position(self.cursor());
        let offset = self.offset_at(point(at.x, at.y + self.line_height * (rows + 0.5)));
        self.move_to(offset, cx);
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

    pub fn insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.replace_text_in_range(None, text, window, cx);
    }

    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let Some(text) = item.text().filter(|text| !text.is_empty()) else {
            cx.emit(InputEvent::PastedFiles);
            return;
        };
        let text = text.replace("\r\n", "\n");
        let text = if self.multiline { text } else { text.replace('\n', " ") };
        self.insert(&text, window, cx);
    }

    pub fn cut(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.has_selection() && !self.masked {
            self.copy_selection(cx);
            self.insert("", window, cx);
        }
    }

    pub fn copy_selection(&self, cx: &mut Context<Self>) {
        if !self.selected.is_empty() && !self.masked {
            crate::app::hidden::copy(cx, ClipboardItem::new_string(
                self.content[self.selected.clone()].to_string(),
            ));
        }
    }

    fn mouse_down(&mut self, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        self.selecting = true;
        let offset = self.offset_for_mouse(e.position);
        if e.modifiers.shift {
            self.select_to(offset, cx);
        } else {
            self.move_to(offset, cx);
        }
    }

    fn mouse_move(&mut self, e: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.selecting {
            self.select_to(self.offset_for_mouse(e.position), cx);
        }
    }

    fn mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, _: &mut Context<Self>) {
        self.selecting = false;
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
        self.content.replace_range(range.clone(), text);
        written::replace(&mut self.entities, &range, text.len());
        let end = range.start + text.len();
        self.selected = end..end;
        self.reversed = false;
        self.marked = None;
        cx.emit(InputEvent::Changed);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let start = range
            .as_ref()
            .map(|r| self.range_from_utf16(r))
            .or(self.marked.clone())
            .unwrap_or(self.selected.clone())
            .start;
        self.replace_text_in_range(range, text, window, cx);
        self.marked = (!text.is_empty()).then(|| start..start + text.len());
        if let Some(selected) = selected {
            let base = self.to_utf16(start);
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
        Some(self.to_utf16(self.offset_for_mouse(at)))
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
        self.0.update(cx, |input, _| {
            input.lines = lines;
            input.emoji = emoji::prepare(&input.display())
                .emoji
                .into_iter()
                .map(|(range, index)| (range.start + '\u{E000}'.len_utf8(), index))
                .collect();
            input.bounds = Some(bounds);
            input.line_height = line_height;
        });

        let input = self.0.read(cx);
        let mut quads = Vec::new();
        if focus.is_focused(window) {
            let from = input.position(input.selected.start);
            let to = input.position(input.selected.end);
            if input.selected.is_empty() {
                let color = window.text_style().color;
                quads.push(fill(
                    Bounds::new(bounds.origin + to, size(px(1.), line_height)),
                    color,
                ));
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
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .w_full()
            .key_context("TextInput")
            .track_focus(&self.focus)
            .cursor(CursorStyle::IBeam)
            .on_action(cx.listener(|this, _: &Backspace, window, cx| {
                if this.selected.is_empty() {
                    this.select_to(this.previous(this.cursor()), cx);
                }
                this.insert("", window, cx);
            }))
            .on_action(cx.listener(|this, _: &Delete, window, cx| {
                if this.selected.is_empty() {
                    this.select_to(this.next(this.cursor()), cx);
                }
                this.insert("", window, cx);
            }))
            .on_action(cx.listener(|this, _: &Left, _, cx| {
                let to = if this.selected.is_empty() {
                    this.previous(this.cursor())
                } else {
                    this.selected.start
                };
                this.move_to(to, cx);
            }))
            .on_action(cx.listener(|this, _: &Right, _, cx| {
                let to = if this.selected.is_empty() {
                    this.next(this.cursor())
                } else {
                    this.selected.end
                };
                this.move_to(to, cx);
            }))
            .on_action(cx.listener(|this, _: &Up, _, cx| this.vertical(-1., cx)))
            .on_action(cx.listener(|this, _: &Down, _, cx| this.vertical(1., cx)))
            .on_action(cx.listener(|this, _: &SelectLeft, _, cx| {
                this.select_to(this.previous(this.cursor()), cx)
            }))
            .on_action(cx.listener(|this, _: &SelectRight, _, cx| {
                this.select_to(this.next(this.cursor()), cx)
            }))
            .on_action(cx.listener(|this, _: &SelectAll, _, cx| {
                this.move_to(0, cx);
                this.select_to(this.content.len(), cx);
            }))
            .on_action(cx.listener(|this, _: &Home, _, cx| this.move_to(0, cx)))
            .on_action(cx.listener(|this, _: &End, _, cx| this.move_to(this.content.len(), cx)))
            .on_action(cx.listener(|this, _: &Paste, window, cx| this.paste(window, cx)))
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
            .on_action(cx.listener(|this, _: &Submit, window, cx| {
                if this.multiline && CTRL_ENTER.load(Ordering::Relaxed) {
                    this.insert("\n", window, cx);
                } else {
                    cx.emit(InputEvent::Submitted);
                }
            }))
            .on_action(cx.listener(|_, _: &Send, _, cx| cx.emit(InputEvent::Submitted)))
            .on_action(cx.listener(|this, _: &Newline, window, cx| {
                if this.multiline {
                    this.insert("\n", window, cx);
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::mouse_down))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(|this, event: &MouseDownEvent, window, cx| {
                    if !this.rich {
                        return;
                    }
                    window.focus(&this.focus, cx);
                    let at = this.offset_for_mouse(event.position);
                    if !(this.selected.start..=this.selected.end).contains(&at) {
                        this.move_to(at, cx);
                    }
                    cx.emit(InputEvent::Menu(event.position));
                }),
            )
            .on_mouse_up(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::mouse_up))
            .on_mouse_move(cx.listener(Self::mouse_move))
            .child(TextElement(cx.entity()))
    }
}
