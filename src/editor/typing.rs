//! Words are typed right on the photo. A field of the program that nobody
//! sees holds them, their cursor and their history; the words themselves are
//! drawn as they will be sent. scene_text_editing.cpp of Telegram Desktop.

use super::{
    Editor, Hold,
    draw,
    frame::{Pt, View},
    scene::{Body, Item, Text, Thing},
    words,
};
use crate::kit::{
    anim,
    input::{InputEvent, TextInput},
    lang::t,
};
use gpui::{
    Context, Div, Entity, EntityInputHandler, Focusable, Hsla, PathBuilder, Subscription, Window, div, point, prelude::*,
    px, rgb,
};
use std::{ops::Range, time::Instant};

pub struct Typing {
    input: Entity<TextInput>,
    _heard: Subscription,
    /// Lines are not wider than this, in the points of the photo.
    most: f32,
    /// Where long words were cut
    cuts: Vec<usize>,
    /// When the cursor has moved: it blinks from then on.
    moved: Instant,
}

impl Typing {
    pub fn is_focused(&self, window: &Window, cx: &gpui::App) -> bool {
        self.input.focus_handle(cx).is_focused(window)
    }

    pub fn focus(&self, window: &mut Window, cx: &mut gpui::App) {
        window.focus(&self.input.focus_handle(cx), cx);
    }

    /// A place in what was typed, and the same place on the photo
    fn shown(&self, at: usize) -> usize {
        at + self.cuts.iter().filter(|cut| **cut <= at).count()
    }

    fn typed(&self, shown: usize) -> usize {
        let before = self.cuts.iter().enumerate().take_while(|(number, cut)| *cut + number < shown).count();
        shown - before
    }
}

fn words_of(thing: &mut Thing) -> Option<&mut Text> {
    if let Body::Text(text) = &mut thing.body { Some(text) } else { None }
}

/// The word around a place
fn word(text: &str, at: usize) -> Range<usize> {
    let part = |sign: char| sign.is_alphanumeric() || sign == '_';
    let start = text[..at].trim_end_matches(part).len();
    start..text.len() - text[at..].trim_start_matches(part).len()
}

impl Editor {
    fn short_side(&self) -> f32 {
        self.size.0.min(self.size.1)
    }

    /// createAtCenter
    pub(super) fn words_new(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.words_done(true, cx);
        self.armed = None;
        self.scene.settle();
        self.scene.hold();
        let ratio = self.brushes.words.size;
        let text = Text { size: (self.short_side() * ratio).max(1.), ..self.brushes.words.clone() };
        let thing = Thing {
            center: self.canvas().center(),
            size: (1., 1.),
            angle: -90. * self.turn.quarters as f32,
            flip: self.turn.flip,
            faint: true,
            body: Body::Text(text),
        };
        self.scene.items.push(Item::Thing(thing));
        self.scene.chosen = Some(self.scene.items.len() - 1);
        self.words_begin(0., window, cx);
    }

    /// startEditing: the words of the chosen thing
    pub(super) fn words_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Thing { body: Body::Text(_), size, .. }) = self.scene.thing() else { return };
        let floor = size.0;
        self.scene.settle();
        self.scene.hold();
        self.words_begin(floor, window, cx);
    }

    fn words_begin(&mut self, floor: f32, window: &mut Window, cx: &mut Context<Self>) {
        let short = self.short_side();
        let Some(Thing { body: Body::Text(text), .. }) = self.scene.thing() else { return };
        // kMaxWidthFactor and kIdealWidthExtra
        let most = (short * 0.8 - words::padding(text.size, text.look) * 2.).max(floor + 2.);
        let before = text.text.clone();
        let input = cx.new(|cx| TextInput::new("", cx).multiline());
        input.update(cx, |input, cx| {
            input.set(&before, cx);
            input.select_all(cx);
        });
        let heard = cx.subscribe_in(&input, window, |this, input, event: &InputEvent, window, cx| match event {
            InputEvent::Changed => this.words_changed(cx),
            // Enter begins a line here, whatever it does in the messages.
            InputEvent::Submitted => input.update(cx, |input, cx| input.insert("\n", window, cx)),
            _ => {}
        });
        window.focus(&input.focus_handle(cx), cx);
        self.typing = Some(Typing { input, _heard: heard, most, cuts: Vec::new(), moved: Instant::now() });
        self.words_changed(cx);
    }

    /// Lays the words out anew: applyAutoShrink and adjustProxyWidth
    fn words_changed(&mut self, cx: &mut Context<Self>) {
        let (short, typed) = (self.short_side(), self.typing.as_ref().map(|typing| typing.input.read(cx).text().to_string()));
        let (Some(typing), Some(mut typed), Some(thing)) = (&mut self.typing, typed, self.scene.thing_mut()) else { return };
        typing.moved = Instant::now();
        thing.faint = typed.is_empty();
        if thing.faint {
            typed = t("lng_photo_editor_text_placeholder").into();
        }
        let faint = thing.faint;
        let Some(text) = words_of(thing) else { return };
        loop {
            (text.text, typing.cuts) = words::wrapped(&typed, text.size, text.face, typing.most, &draw::wide);
            let high = text.face.line() * text.size * (text.text.matches('\n').count() + 1) as f32;
            // kAutoShrinkHeightFactor, kAutoShrinkStep and kMinFontSizeFactor
            let least = (short / 50.).max(1.);
            if faint || high <= short / 3. || text.size <= least {
                break;
            }
            text.size = (text.size * 0.9).max(least);
        }
        thing.size = draw::lay(text).size;
        cx.notify();
    }

    /// finishEditing: words that are empty go away.
    pub(super) fn words_done(&mut self, save: bool, cx: &mut Context<Self>) {
        if self.typing.take().is_none() {
            return;
        }
        cx.notify();
        let empty = self.scene.thing().is_none_or(|thing| match &thing.body {
            Body::Text(text) => thing.faint || text.text.trim().is_empty(),
            _ => true,
        });
        if !save {
            return self.scene.drop_held();
        }
        if empty {
            if let Some(at) = self.scene.chosen.take() {
                self.scene.items.remove(at);
            }
        } else if let Some(thing) = self.scene.thing_mut()
            && let Some(text) = words_of(thing)
        {
            text.text = text.text.trim().into();
            thing.size = draw::lay(text).size;
        }
        self.scene.settle();
    }

    /// The four looks, the fonts and the sides: they are the first choice for
    /// the next words too. notifyPrefsUsed
    pub(super) fn restyle(&mut self, change: impl FnOnce(&mut Text)) {
        let short = self.short_side();
        self.scene.hold();
        if let Some(thing) = self.scene.thing_mut()
            && let Some(text) = words_of(thing)
        {
            change(text);
            let kept = Text { text: String::new(), size: text.size / short, ..text.clone() };
            thing.size = draw::lay(text).size;
            self.brushes.words = kept;
        }
        self.scene.settle();
    }

    /// The place in the words under the mouse
    fn words_under(&self, at: Pt) -> Option<usize> {
        let (view, typing, thing) = (self.view?, self.typing.as_ref()?, self.scene.thing()?);
        let Body::Text(text) = &thing.body else { return None };
        if thing.faint {
            return Some(0);
        }
        let (x, y) = thing.inside(view.back(at));
        let x = if thing.flip { -x } else { x };
        let at = (x + thing.size.0 / 2., y + thing.size.1 / 2.);
        Some(typing.typed(words::offset(text, &draw::lay(text), at, &draw::wide)))
    }

    /// A press on the words that are typed. The others end the typing.
    pub(super) fn words_press(&mut self, at: Pt, clicks: usize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(typing) = &self.typing else { return false };
        let on = self.view.is_some_and(|view| self.scene.thing().is_some_and(|thing| thing.has(view.back(at))));
        if !on {
            self.words_done(true, cx);
            return false;
        }
        typing.focus(window, cx);
        let Some(place) = self.words_under(at) else { return true };
        let taken = match clicks {
            1 => place..place,
            2 => word(typing.input.read(cx).text(), place),
            _ => 0..typing.input.read(cx).text().len(),
        };
        self.words_select(taken, window, cx);
        self.hold = Some(Hold::Words(place));
        true
    }

    pub(super) fn words_drag(&mut self, from: usize, at: Pt, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(to) = self.words_under(at).filter(|to| *to != from) {
            self.words_select(from.min(to)..from.max(to), window, cx);
        }
    }

    /// The field has no way to be told what to choose but the one that an
    /// input method takes: the same text again, with its selection.
    fn words_select(&mut self, part: Range<usize>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(typing) = &self.typing else { return };
        typing.input.update(cx, |input, cx| {
            let text = input.text().to_string();
            let wide = |at: usize| text[..at].encode_utf16().count();
            let selected = wide(part.start)..wide(part.end);
            input.replace_and_mark_text_in_range(Some(0..wide(text.len())), &text, Some(selected), window, cx);
            input.unmark_text(window, cx);
        });
    }

    pub(super) fn words_insert(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(typing) = &self.typing {
            typing.input.update(cx, |input, cx| input.insert(text, window, cx));
            typing.focus(window, cx);
        }
    }

    /// The cursor and what is chosen, over the words of the layer
    pub(super) fn words_over(&self, view: View, window: &mut Window, cx: &mut Context<Self>) -> impl FnOnce(&mut Window) + use<> {
        let found = self.typing.as_ref().zip(self.scene.thing()).and_then(|(typing, thing)| {
            let Body::Text(text) = &thing.body else { return None };
            let (typed, chosen) = typing.input.update(cx, |input, cx| {
                (input.text().to_string(), input.selected_text_range(true, window, cx))
            });
            let chosen = chosen?;
            let narrow = |at: usize| {
                let mut wide = 0;
                let sign = |sign: &char| {
                    wide += sign.len_utf16();
                    wide <= at
                };
                typed.chars().take_while(sign).map(char::len_utf8).sum::<usize>()
            };
            let laid = draw::lay(text);
            let line = text.face.line() * text.size;
            let mut parts = Vec::new();
            let middle = (thing.size.0 / 2., thing.size.1 / 2.);
            let caret = if thing.faint {
                (0, match text.align {
                    super::scene::Align::Left => laid.lines[0].left,
                    super::scene::Align::Center => middle.0,
                    super::scene::Align::Right => middle.0 * 2. - laid.lines[0].left,
                })
            } else {
                let (from, to) = (typing.shown(narrow(chosen.range.start)), typing.shown(narrow(chosen.range.end)));
                let mut start = 0;
                for (row, words) in text.text.split('\n').enumerate() {
                    let (a, b) = (from.max(start), to.min(start + words.len()));
                    if a < b {
                        let x = |at| words::caret(text, &laid, at, &draw::wide).1;
                        parts.push((laid.lines[row].top, x(a), x(b)));
                    }
                    start += words.len() + 1;
                }
                let end = if chosen.reversed { from } else { to };
                words::caret(text, &laid, end, &draw::wide)
            };
            let blinks = anim::since(typing.moved) % 1060. < 530. && typing.is_focused(window, cx);
            let caret = blinks.then(|| (laid.lines[caret.0].top, caret.1));
            let color = Hsla::from(rgb(words::text_color(text.color, text.look)));
            Some((thing.clone(), parts, caret, line, middle, color))
        });
        move |window| {
            let Some((thing, parts, caret, line, middle, color)) = found else { return };
            let mut paint = |top: f32, left: f32, right: f32, color: Hsla| {
                let mut path = PathBuilder::fill();
                let corners = [(left, top), (right, top), (right, top + line), (left, top + line)];
                for (number, (x, y)) in corners.into_iter().enumerate() {
                    let x = if thing.flip { middle.0 - x } else { x - middle.0 };
                    let (x, y) = view.map(thing.outside((x, y - middle.1)));
                    let to = point(px(x), px(y));
                    if number == 0 { path.move_to(to) } else { path.line_to(to) }
                }
                path.close();
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            };
            for (top, left, right) in parts {
                paint(top, left, right, color.opacity(0.35));
            }
            if let Some((top, x)) = caret {
                let half = 0.75 / view.scale;
                paint(top, x - half, x + half, color);
            }
        }
    }

    /// The field itself: it hears the keys and tells the input method where
    /// the words are, but nothing of it is seen.
    pub(super) fn words_field(&self, view: View) -> Option<Div> {
        let (typing, thing) = (self.typing.as_ref()?, self.scene.thing()?);
        let Body::Text(text) = &thing.body else { return None };
        let place = view.map_rect(thing.bounds());
        // As wide as the words may be, so that the lines are the same for the
        // keys that go up and down.
        let field = div()
            .absolute()
            .w(px(typing.most * view.scale))
            .text_size(px(text.size * view.scale))
            .line_height(px(text.face.line() * text.size * view.scale))
            .font_family(text.face.family())
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(typing.input.clone());
        let window = div().absolute().left(px(place.x)).top(px(place.y)).size(px(1.)).overflow_hidden().opacity(0.);
        Some(window.child(field))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_double_click_takes_a_word() {
        assert_eq!((word("ab cd_1, e", 4), word("ab cd", 2), word("ab, cd", 3)), (3..7, 0..2, 3..3));
        assert_eq!((word("", 0), word("\u{43f}\u{440}\u{438}", 2)), (0..0, 0..6));
    }
}
