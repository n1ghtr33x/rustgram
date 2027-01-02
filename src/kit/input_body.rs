//! The text of a field and its changes, apart from the window: the selection,
//! the steps that can be taken back, what is being composed and what is
//! replaced while typing.

use super::{
    history::{History, Step},
    replaces, words,
};
use crate::{
    messages::format::is_block,
    messages::rich::{Entity, Kind},
    telegram::written::{self, Written},
};
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// What a key has done.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Did {
    Nothing,
    /// Only the cursor has moved.
    Moved,
    Changed,
}

#[derive(Default)]
pub struct Body {
    pub content: String,
    /// Formatting, only used when `rich` is set
    pub entities: Vec<Entity>,
    pub rich: bool,
    pub masked: bool,
    pub selected: Range<usize>,
    pub reversed: bool,
    pub marked: Option<Range<usize>>,
    /// The text and the cursor from before the marked text came
    composing: Option<(Written, usize)>,
    pub history: History,
    /// The replacements made while typing: where they stand and what was typed
    replaced: Vec<(Range<usize>, String)>,
}

/// How typed text joins the steps before it: over a selection and for a
/// space it starts a step that the next letters join, a new line stands
/// alone, and other letters go on with the typing before them.
fn typing_step(part: &Range<usize>, text: &str) -> Step {
    if text.is_empty() || text.contains('\n') {
        Step::Alone
    } else if !part.is_empty() || text == " " {
        Step::Opening
    } else {
        Step::Typed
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
fn in_code(text: &str, entities: &[Entity], at: usize) -> bool {
    let code = |entity: &Entity| {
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

impl Body {
    pub fn written(&self) -> Written {
        Written { text: self.content.clone(), entities: self.entities.clone() }
    }

    pub fn cursor(&self) -> usize {
        if self.reversed { self.selected.start } else { self.selected.end }
    }

    /// The nearest place at an offset or before it that is in the text and
    /// between two signs.
    pub fn floor(&self, offset: usize) -> usize {
        let mut offset = offset.min(self.content.len());
        while !self.content.is_char_boundary(offset) {
            offset -= 1;
        }
        offset
    }

    pub fn move_to(&mut self, offset: usize) {
        let offset = self.floor(offset);
        self.selected = offset..offset;
        self.reversed = false;
    }

    pub fn select_to(&mut self, offset: usize) {
        let offset = self.floor(offset);
        if self.reversed {
            self.selected.start = offset;
        } else {
            self.selected.end = offset;
        }
        if self.selected.end < self.selected.start {
            self.reversed = !self.reversed;
            self.selected = self.selected.end..self.selected.start;
        }
    }

    pub fn select(&mut self, anchor: usize, head: usize) {
        let (anchor, head) = (self.floor(anchor), self.floor(head));
        self.selected = anchor.min(head)..anchor.max(head);
        self.reversed = head < anchor;
    }

    pub fn previous(&self, offset: usize) -> usize {
        self.content[..offset].grapheme_indices(true).next_back().map_or(0, |(i, _)| i)
    }

    pub fn next(&self, offset: usize) -> usize {
        self.content[offset..].graphemes(true).next().map_or(offset, |g| offset + g.len())
    }

    /// Where Ctrl with an arrow takes the cursor. A password does not show its words.
    pub fn word_before(&self) -> usize {
        if self.masked { 0 } else { words::before(&self.content, self.cursor()) }
    }

    pub fn word_after(&self) -> usize {
        if self.masked { self.content.len() } else { words::after(&self.content, self.cursor()) }
    }

    /// Makes the body hold a text. The history does not hear of it.
    pub fn set(&mut self, new: Written, cursor: usize) {
        (self.content, self.entities) = (new.text, new.entities);
        (self.marked, self.composing) = (None, None);
        self.replaced.clear();
        self.move_to(cursor);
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

    /// Tells it about a change that was made already, unless nothing is
    /// different from `before`.
    fn noted(&mut self, before: Written, back: usize, at: usize, step: Step) {
        if !self.masked && (before.text != self.content || before.entities != self.entities) {
            self.history.record(|| before, back, at, self.selected.end, step);
        }
    }

    /// Puts `new` in place of a part of the text and the cursor after it. The
    /// history does not hear of it.
    fn change(&mut self, part: &Range<usize>, new: &Written) {
        // What is written at an edge of a quote or of a block of code belongs
        // to it, as the rest of its line does.
        let around = |entity: &Entity| {
            let Range { start, end } = entity.range;
            is_block(&entity.kind) && start <= part.start && part.end <= end && entity.range != *part
        };
        let mixed = new.entities.iter().any(|entity| is_block(&entity.kind));
        let block = self.entities.iter().position(around).filter(|_| self.rich && !mixed);
        let block = block.map(|at| (at, self.entities.remove(at)));
        self.content.replace_range(part.clone(), &new.text);
        written::replace(&mut self.entities, part, new.text.len());
        if let Some((at, mut block)) = block {
            block.range.end = block.range.end - part.len() + new.text.len();
            self.entities.insert(at.min(self.entities.len()), block);
        }
        if self.rich {
            written::insert(&mut self.entities, part.start, &new.entities);
        }
        // What was replaced while typing is found again after other changes.
        let grown = new.text.len();
        let followed =
            |(range, what): (Range<usize>, String)| Some((follow(range, part, grown)?, what));
        self.replaced = std::mem::take(&mut self.replaced).into_iter().filter_map(followed).collect();
        self.marked = None;
        self.move_to(part.start + grown);
    }

    /// The same as a step that can be taken back. Returns whether there was
    /// anything to change.
    pub fn edit(&mut self, part: Range<usize>, new: &Written, step: Step) -> bool {
        if part.is_empty() && new.text.is_empty() {
            return false;
        }
        self.note(part.start, part.start + new.text.len(), step);
        self.change(&part, new);
        true
    }

    /// Enter. In a quote or a block of code the new line belongs to it, and
    /// the third empty one at its beginning or at its end leads out of it:
    /// trippleEnterExitBlock.
    pub fn newline(&mut self) {
        self.edit(self.selected.clone(), &"\n".to_string().into(), Step::Alone);
        let at = self.cursor();
        let block = |entity: &&mut Entity| {
            let Range { start, end } = entity.range;
            is_block(&entity.kind) && end - start > 3 && (at == start + 3 || at == end)
        };
        let empty = self.content[..at].ends_with("\n\n\n");
        let Some(block) = self.entities.iter_mut().find(block).filter(|_| empty) else { return };
        // One line is left of the three, and it is outside.
        let first = at == block.range.start + 3;
        if first {
            block.range.start = at;
        } else {
            block.range.end = at - 3;
        }
        let entities = self.entities.clone();
        self.change(&(at - 2..at), &Written::default());
        self.entities = entities;
        let moved = |place: usize| if place >= at { place - 2 } else { place.min(at - 2) };
        for entity in &mut self.entities {
            entity.range = moved(entity.range.start)..moved(entity.range.end);
        }
        self.entities.retain(|entity| !entity.range.is_empty());
        self.move_to(if first { at - 3 } else { at - 2 });
    }

    /// Makes an empty line above a quote or a block of code that the text
    /// begins with, or below one that it ends with, and goes there.
    pub fn step_out(&mut self, up: bool) {
        let at = if up { 0 } else { self.content.len() };
        let mut entities = self.entities.clone();
        self.edit(at..at, &"\n".to_string().into(), Step::Alone);
        for entity in entities.iter_mut().filter(|_| up) {
            entity.range = entity.range.start + 1..entity.range.end + 1;
        }
        self.entities = entities;
        if up {
            self.move_to(0);
        }
    }

    pub fn erase(&mut self, part: Range<usize>) -> bool {
        self.edit(part, &Written::default(), Step::Alone)
    }

    /// What the keyboard has written in place of a part of the text.
    pub fn typed(&mut self, part: Range<usize>, text: &str) -> bool {
        if part.is_empty() && text.is_empty() {
            self.settle();
            return false;
        }
        let new = Written::from(text.to_string());
        match self.composing.take() {
            // Composed letters are one piece of typing from before they came.
            Some((before, back)) => {
                self.change(&part, &new);
                self.noted(before, back, part.start, Step::Typed);
            }
            None => {
                let step = typing_step(&part, text);
                self.edit(part, &new, step);
            }
        }
        self.replace_typed(text);
        true
    }

    /// Puts a sign or an emoji in place of what has just been typed, as
    /// Telegram Desktop does in the fields for messages.
    fn replace_typed(&mut self, typed: &str) {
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
        self.edit(part.clone(), &with.to_string().into(), Step::Alone);
        self.replaced.push((part.start..part.start + with.len(), what));
    }

    /// Puts text that is still being composed in place of a part. It stays
    /// marked, and the history hears of it when it is done.
    pub fn compose(&mut self, part: Range<usize>, text: &str) {
        if self.composing.is_none() {
            self.composing = Some((self.written(), self.selected.end));
        }
        self.change(&part, &text.to_string().into());
        if text.is_empty() {
            self.settle();
        } else {
            self.marked = Some(part.start..part.start + text.len());
        }
    }

    /// What was composed stays as it is: one step for all of it, if it has
    /// changed anything.
    pub fn settle(&mut self) {
        self.marked = None;
        if let Some((before, back)) = self.composing.take() {
            self.noted(before, back, self.selected.end, Step::Alone);
        }
    }

    /// Backspace, and with `word` Ctrl+Backspace.
    pub fn backspace(&mut self, word: bool) -> Did {
        let cursor = self.cursor();
        if !self.selected.is_empty() {
            self.erase(self.selected.clone());
            return Did::Changed;
        }
        // What was put in place of the typed signs gives them back.
        let given = self.replaced.iter().position(|(range, _)| range.end == cursor && !word);
        if let Some(at) = given {
            let (range, what) = self.replaced.remove(at);
            self.edit(range, &what.into(), Step::Alone);
            return Did::Changed;
        }
        // From the start of a quote or of a block of code the cursor only leaves it.
        let block = |entity: &Entity| is_block(&entity.kind) && entity.range.start == cursor;
        if self.content[..cursor].ends_with('\n') && self.entities.iter().any(block) {
            self.move_to(cursor - 1);
            return Did::Moved;
        }
        let start = if word { self.word_before() } else { self.previous(cursor) };
        if self.erase(start..cursor) { Did::Changed } else { Did::Nothing }
    }

    pub fn undo(&mut self) -> bool {
        if self.marked.is_some() {
            return false;
        }
        let Some((text, cursor)) = self.history.undo(&self.written()) else { return false };
        self.set(text, cursor);
        true
    }

    pub fn redo(&mut self) -> bool {
        if self.marked.is_some() {
            return false;
        }
        let Some((text, cursor)) = self.history.redo(&self.written()) else { return false };
        self.set(text, cursor);
        true
    }

    /// Changes the formatting as a step that can be taken back, if the change
    /// changes anything.
    pub fn restyle(&mut self, change: impl FnOnce(&mut Vec<Entity>)) -> bool {
        let mut new = self.entities.clone();
        change(&mut new);
        if new == self.entities {
            return false;
        }
        let cursor = self.selected.end;
        self.note(cursor, cursor, Step::Alone);
        self.entities = new;
        true
    }

    /// Makes the body hold another text as a step that can be taken back.
    pub fn rewrite(&mut self, new: Written, at: usize, cursor: usize) -> bool {
        let same = new.text == self.content && new.entities == self.entities;
        if !same {
            self.note(at, cursor, Step::Alone);
            self.set(new, cursor);
        }
        !same
    }

    /// Moves the selected text to another place, or leaves a copy of it
    /// there. What was dropped is selected.
    pub fn drop_selection(&mut self, to: usize, copy: bool) -> bool {
        let part = self.selected.clone();
        if part.is_empty() || (part.start..=part.end).contains(&to) {
            return false;
        }
        let moved = self.written().part(&part);
        let to = if copy || to < part.start { to } else { to - part.len() };
        self.note(to, to + moved.text.len(), Step::Alone);
        if !copy {
            self.change(&part, &Written::default());
        }
        self.change(&(to..to), &moved);
        self.select(to, to + moved.text.len());
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rich() -> Body {
        Body { rich: true, ..Body::default() }
    }

    /// Types at the cursor sign by sign, as the keyboard does.
    fn key(body: &mut Body, text: &str) {
        for sign in text.chars() {
            body.typed(body.selected.clone(), &sign.to_string());
        }
    }

    fn bold(range: Range<usize>) -> Entity {
        Entity { range, kind: Kind::Bold }
    }

    fn undone(body: &mut Body) -> String {
        assert!(body.undo());
        body.content.clone()
    }

    #[test]
    fn the_field_chooses_the_steps_of_typing() {
        assert_eq!(typing_step(&(3..3), "a"), Step::Typed);
        assert_eq!(typing_step(&(3..3), " "), Step::Opening);
        assert_eq!(typing_step(&(1..3), "a"), Step::Opening);
        assert_eq!(typing_step(&(3..3), "\n"), Step::Alone);
        assert_eq!(typing_step(&(1..3), ""), Step::Alone);
        // Typed for real: words go back one by one, each with the space before it.
        let mut body = Body::default();
        key(&mut body, "привет мир снова");
        assert_eq!(undone(&mut body), "привет мир");
        assert_eq!(body.selected, 19..19);
        assert_eq!(undone(&mut body), "привет");
        assert_eq!(undone(&mut body), "");
        assert!(!body.undo());
        assert!(body.redo() && body.redo() && body.redo() && !body.redo());
        assert_eq!((body.content.as_str(), body.selected.clone()), ("привет мир снова", 30..30));
    }

    #[test]
    fn a_quote_goes_on_until_the_third_empty_line() {
        let quote = |range| Entity { range, kind: Kind::Quote(false) };
        let mut body = rich();
        body.set(Written { text: "one".into(), entities: vec![quote(0..3)] }, 3);
        key(&mut body, "s");
        body.newline();
        key(&mut body, "two");
        assert_eq!((body.content.as_str(), body.entities.clone()), ("ones\ntwo", vec![quote(0..8)]));
        for _ in 0..3 {
            body.newline();
        }
        assert_eq!((body.content.as_str(), body.cursor()), ("ones\ntwo\n", 9));
        assert_eq!(body.entities, [quote(0..8)]);
        key(&mut body, "out");
        assert_eq!(body.entities, [quote(0..8)]);
        // At its beginning too, and what is written there belongs to it
        body.move_to(0);
        key(&mut body, "a");
        assert_eq!(body.entities, [quote(0..9)]);
        body.move_to(0);
        for _ in 0..3 {
            body.newline();
        }
        assert_eq!((body.content.as_str(), body.cursor()), ("\naones\ntwo\nout", 0));
        assert_eq!(body.entities, [quote(1..10)]);
        // The arrows lead out of it at both ends of the text.
        body.set(Written { text: "one".into(), entities: vec![quote(0..3)] }, 3);
        body.step_out(false);
        body.step_out(true);
        assert_eq!((body.content.as_str(), body.cursor()), ("\none\n", 0));
        assert_eq!(body.entities, [quote(1..4)]);
    }

    #[test]
    fn typing_over_a_selection_is_one_step_with_what_follows() {
        let mut body = Body::default();
        body.set("abcdef".to_string().into(), 6);
        body.select(1, 4);
        key(&mut body, "xy");
        assert_eq!(body.content, "axyef");
        // The cursor comes back to the end of what was selected.
        assert_eq!(undone(&mut body), "abcdef");
        assert_eq!(body.selected, 4..4);
        assert!(!body.undo());
    }

    #[test]
    fn deleting_goes_back_key_by_key() {
        let mut body = Body::default();
        key(&mut body, "раз два");
        assert_eq!(body.backspace(false), Did::Changed);
        assert_eq!(body.backspace(true), Did::Changed);
        assert_eq!(body.content, "раз ");
        assert_eq!(undone(&mut body), "раз дв");
        assert_eq!(undone(&mut body), "раз два");
        // At the start there is nothing to delete, and nothing to take back.
        let mut body = Body::default();
        assert_eq!(body.backspace(false), Did::Nothing);
        assert_eq!(body.backspace(true), Did::Nothing);
        assert!(!body.undo());
    }

    #[test]
    fn signs_are_replaced_and_given_back() {
        let mut body = rich();
        key(&mut body, "a--");
        assert_eq!(body.content, "a\u{2014}");
        // Backspace gives the typed signs back, and each of it is a step.
        assert_eq!(body.backspace(false), Did::Changed);
        assert_eq!(body.content, "a--");
        assert_eq!(undone(&mut body), "a\u{2014}");
        assert_eq!(undone(&mut body), "a--");
        assert_eq!(undone(&mut body), "");
        // Typed on after the dash, it is still given back from its end.
        let mut body = rich();
        key(&mut body, "--b");
        body.move_to("\u{2014}".len());
        assert_eq!(body.backspace(false), Did::Changed);
        assert_eq!(body.content, "--b");
        // An emoji by its name, but not in code and not in a plain field.
        let mut body = rich();
        key(&mut body, "ok :grinning:");
        assert_eq!(body.content, "ok \u{1F600}");
        let mut body = rich();
        key(&mut body, "`:grinning:");
        assert_eq!(body.content, "`:grinning:");
        let mut body = Body::default();
        key(&mut body, "a--");
        assert_eq!(body.content, "a--");
    }

    #[test]
    fn formatting_goes_back_with_the_text() {
        let mut body = rich();
        let pasted = Written { text: "жирный".into(), entities: vec![bold(0..12)] };
        assert!(body.edit(0..0, &pasted, Step::Alone));
        key(&mut body, " текст");
        assert_eq!(body.entities, [bold(0..12)]);
        // Put inside the bold words, the pasted ones are bold too.
        assert!(body.edit(2..2, &"!".to_string().into(), Step::Alone));
        assert_eq!(body.entities, [bold(0..13)]);
        assert!(body.restyle(|entities| entities.clear()));
        assert!(body.entities.is_empty());
        // Nothing changes, so nothing is taken back for it.
        assert!(!body.restyle(|_| {}));
        assert_eq!(undone(&mut body), "ж!ирный текст");
        assert_eq!(body.entities, [bold(0..13)]);
        assert_eq!(undone(&mut body), "жирный текст");
        assert_eq!(body.entities, [bold(0..12)]);
        assert_eq!(undone(&mut body), "жирный");
        assert_eq!(undone(&mut body), "");
        assert!(body.entities.is_empty());
        assert!(body.redo());
        assert_eq!((body.content.as_str(), body.entities.as_slice()), ("жирный", &[bold(0..12)][..]));
        // A plain field takes the words without the formatting.
        let mut body = Body::default();
        body.edit(0..0, &pasted, Step::Alone);
        assert!(body.entities.is_empty());
    }

    #[test]
    fn the_selection_is_dragged_and_dropped() {
        let mut body = rich();
        body.set(Written { text: "one two".into(), entities: vec![bold(0..3)] }, 0);
        body.select(0, 4);
        assert!(body.drop_selection(7, false));
        assert_eq!((body.content.as_str(), body.selected.clone()), ("twoone ", 3..7));
        assert_eq!(body.entities, [bold(3..6)]);
        // Onto itself it does not move.
        assert!(!body.drop_selection(5, false));
        assert_eq!(undone(&mut body), "one two");
        assert_eq!(body.entities, [bold(0..3)]);
        // With Ctrl a copy is left, and the text before it stays.
        body.select(4, 7);
        assert!(body.drop_selection(0, true));
        assert_eq!((body.content.as_str(), body.selected.clone()), ("twoone two", 0..3));
        assert_eq!(undone(&mut body), "one two");
    }

    #[test]
    fn composed_text_is_one_step() {
        let mut body = Body::default();
        key(&mut body, "a");
        body.compose(1..1, "に");
        body.compose(body.marked.clone().unwrap(), "にほ");
        assert_eq!((body.content.as_str(), body.marked.clone()), ("aにほ", Some(1..7)));
        // Nothing is taken back in the middle of it.
        assert!(!body.undo());
        assert!(body.typed(body.marked.clone().unwrap(), "日本"));
        assert_eq!((body.content.as_str(), body.marked.clone()), ("a日本", None));
        // It went on with the letter before it.
        assert_eq!(undone(&mut body), "");
        // Given up, it leaves no step.
        let mut body = Body::default();
        body.compose(0..0, "a");
        body.compose(0..1, "");
        assert_eq!((body.content.as_str(), body.marked.clone()), ("", None));
        assert!(!body.undo());
    }

    #[test]
    fn a_password_is_not_kept() {
        let mut body = Body { masked: true, ..Body::default() };
        key(&mut body, "secret word");
        assert_eq!((body.word_before(), body.backspace(true)), (0, Did::Changed));
        assert_eq!(body.content, "");
        assert!(!body.undo());
    }

    #[test]
    fn places_stay_in_the_text() {
        let mut body = Body::default();
        body.set("да".to_string().into(), 99);
        assert_eq!(body.selected, 4..4);
        // What the mouse held may be from a longer text.
        body.select(1, 99);
        assert_eq!((body.selected.clone(), body.reversed), (0..4, false));
        body.select_to(3);
        assert_eq!(body.selected, 0..2);
    }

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
        let code = [Entity { range: 4..8, kind: Kind::Code }];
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
}
