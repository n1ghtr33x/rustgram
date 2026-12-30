//! The menu of a text field: what Qt offers in every field, and Telegram
//! Desktop's list of formatting beside it. The mouse or the arrows with
//! Enter choose in it.

use super::TextInput;
use crate::{
    kit::anim,
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    messages::rich::Kind,
};
use gpui::{
    Anchor, AnyElement, Bounds, Context, Div, ElementId, FontWeight, MouseButton, Pixels, Point,
    SharedString, Stateful, Window, anchored, canvas, deferred, div, point, prelude::*, px,
};
use std::{cell::Cell, rc::Rc};

pub struct Menu {
    at: Point<Pixels>,
    /// Whether the list of formatting is open beside the menu
    formatting: bool,
    /// A press outside a list closes the menu, unless it was in the other list.
    closing: bool,
    /// Where the row of the formatting was drawn, for the list beside it
    place: Rc<Cell<Bounds<Pixels>>>,
    /// The rows that the arrows have chosen in the menu and in the list beside it
    picked: Option<usize>,
    picked_beside: Option<usize>,
}

/// A key that an open menu takes for itself.
#[derive(Clone, Copy, PartialEq)]
pub enum MenuKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
}

type Act = fn(&mut TextInput, &mut Window, &mut Context<TextInput>);

enum Row {
    /// A line between rows
    Line,
    /// Its words, its keys, whether it can be chosen and what it does
    Item(&'static str, &'static str, bool, Act),
    /// The row that opens the list of formatting
    More,
    /// A word in place of the wrong one, by its place among those offered
    Fix(SharedString, usize),
}

impl Row {
    fn open(&self) -> bool {
        matches!(self, Row::Item(_, _, true, _) | Row::More | Row::Fix(..))
    }
}

/// The row that an arrow goes to: the next one that can be chosen, around
/// the ends of the list, as in `Menu::handleKeyPress` of Telegram Desktop.
fn step(rows: &[Row], from: Option<usize>, down: bool) -> Option<usize> {
    let count = rows.len();
    if count == 0 {
        return None;
    }
    let start = from.filter(|at| *at < count).unwrap_or(if down { count - 1 } else { 0 });
    let mut at = start;
    loop {
        at = if down { (at + 1) % count } else { (at + count - 1) % count };
        if rows[at].open() {
            return Some(at);
        } else if at == start {
            return from;
        }
    }
}

/// A row of defaultMenu, still empty
fn item(id: impl Into<ElementId>, enabled: bool, picked: bool) -> Stateful<Div> {
    div()
        .id(id)
        .relative()
        .pl(px(17.)) // itemPadding
        .pr(px(17.))
        .pt(px(8.))
        .pb(px(7.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(28.))
        .when(picked, |el| el.bg(c("windowBgOver")))
        .map(|el| {
            if enabled {
                el.cursor_pointer().hover(|style| style.bg(c("windowBgOver")))
            } else {
                el.text_color(c("menuFgDisabled"))
            }
        })
}

/// defaultMenuSeparator
fn line(id: impl Into<ElementId>) -> Stateful<Div> {
    div().id(id).py(px(5.)).child(div().h(px(1.)).bg(c("menuSeparatorFg")))
}

impl TextInput {
    pub(super) fn open_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = Some(Menu {
            at,
            formatting: false,
            closing: false,
            place: Rc::default(),
            picked: None,
            picked_beside: None,
        });
        cx.notify();
    }

    /// Esc closes the list beside the menu, and then the menu. Returns
    /// whether there was anything to close.
    pub(super) fn close_menu(&mut self) -> bool {
        let Some(menu) = &mut self.menu else { return false };
        if menu.formatting {
            (menu.formatting, menu.picked_beside) = (false, None);
        } else {
            self.menu = None;
        }
        true
    }

    /// The rows that Qt gives every field, in the words of Telegram Desktop,
    /// and above the last line the row of its formatting.
    fn menu_rows(&self) -> Vec<Row> {
        let some = self.has_selection();
        let open = some && !self.body.masked;
        let history = &self.body.history;
        // addSpellcheckerActions, above the rest of the menu
        let mut rows = Vec::new();
        if let Some((_, words)) = &self.spelled.under {
            rows.extend(words.iter().enumerate().map(|(at, word)| Row::Fix(word.clone().into(), at)));
            if !words.is_empty() {
                rows.push(Row::Line);
            }
            rows.extend([
                Row::Item(t("lng_spellchecker_add"), "", true, |field, _, cx| field.spell_learn(true, cx)),
                Row::Item(t("lng_spellchecker_ignore"), "", true, |field, _, cx| field.spell_learn(false, cx)),
                Row::Line,
            ]);
        }
        rows.extend([
            Row::Item(t("lng_wnd_menu_undo"), "Ctrl+Z", history.can_undo(), |field, _, cx| field.undo(cx)),
            Row::Item(t("lng_wnd_menu_redo"), "Ctrl+Y", history.can_redo(), |field, _, cx| field.redo(cx)),
            Row::Line,
            Row::Item(t("lng_mac_menu_cut"), "Ctrl+X", open, |field, window, cx| field.cut(window, cx)),
            Row::Item(t("lng_mac_menu_copy"), "Ctrl+C", open, |field, _, cx| field.copy_selection(cx)),
            Row::Item(t("lng_mac_menu_paste"), "Ctrl+V", true, |field, window, cx| field.paste(window, cx)),
            Row::Item(t("lng_mac_menu_delete"), "", some, |field, _, cx| {
                field.erase(field.body.selected.clone(), cx)
            }),
            Row::Line,
        ]);
        if self.body.rich {
            rows.extend([Row::More, Row::Line]);
        }
        let any = !self.body.content.is_empty();
        rows.push(Row::Item(t("lng_mac_menu_select_all"), "Ctrl+A", any, |field, _, cx| field.select_all(cx)));
        rows
    }

    /// The rows of `addMarkdownActions`. The folded quote and the block of
    /// code are Rustgram's own, until the head of a block can be clicked.
    fn format_rows(&self) -> Vec<Row> {
        let some = self.has_selection();
        let any = !self.body.content.trim().is_empty();
        let part = &self.body.selected;
        let formatted = |entity: &super::Part| {
            entity.range.start < part.end && entity.range.end > part.start
        };
        let clear = some && self.body.entities.iter().any(formatted);
        let link = match self.linked() {
            Some(_) => t("lng_menu_formatting_link_edit"),
            None => t("lng_menu_formatting_link_create"),
        };
        vec![
            Row::Item(t("lng_menu_formatting_bold"), "Ctrl+B", some, |field, _, cx| field.format(Kind::Bold, cx)),
            Row::Item(t("lng_menu_formatting_italic"), "Ctrl+I", some, |field, _, cx| {
                field.format(Kind::Italic, cx)
            }),
            Row::Item(t("lng_menu_formatting_underline"), "Ctrl+U", some, |field, _, cx| {
                field.format(Kind::Underline, cx)
            }),
            Row::Item(t("lng_menu_formatting_strike_out"), "Ctrl+Shift+X", some, |field, _, cx| {
                field.format(Kind::Strike, cx)
            }),
            Row::Item(t("lng_menu_formatting_blockquote"), "Ctrl+Shift+.", some, |field, _, cx| {
                field.format(Kind::Quote(false), cx)
            }),
            Row::Item(t("lng_menu_formatting_monospace"), "Ctrl+Shift+M", some, |field, _, cx| {
                field.format(Kind::Code, cx)
            }),
            Row::Item(t("lng_menu_formatting_spoiler"), "Ctrl+Shift+P", some, |field, _, cx| {
                field.format(Kind::Spoiler, cx)
            }),
            Row::Item(t("own_formatting_folded"), "", any, |field, _, cx| field.format(Kind::Quote(true), cx)),
            Row::Item(t("own_formatting_code"), "Ctrl+Shift+K", any, |field, _, cx| field.ask_code(cx)),
            Row::Line,
            Row::Item(link, "Ctrl+K", true, |field, _, cx| field.ask_link(cx)),
            Row::Line,
            Row::Item(t("lng_menu_formatting_clear"), "Ctrl+Shift+N", clear, |field, _, cx| {
                field.clear_format(cx)
            }),
        ]
    }

    /// The keys of an open menu: the arrows choose a row, Enter takes it,
    /// Right opens the list of formatting and Left closes it. Returns
    /// whether the menu was open to take the key.
    pub(super) fn menu_key(&mut self, key: MenuKey, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(menu) = &self.menu else { return false };
        let (mut formatting, mut picked, mut beside) = (menu.formatting, menu.picked, menu.picked_beside);
        let rows = if formatting { self.format_rows() } else { self.menu_rows() };
        let now = if formatting { beside } else { picked };
        let mut act = None;
        let mut fix = None;
        match (key, now.and_then(|at| rows.get(at))) {
            (MenuKey::Up | MenuKey::Down, _) => {
                let next = step(&rows, now, key == MenuKey::Down);
                if formatting { beside = next } else { picked = next }
            }
            // The list opens with its first row chosen.
            (MenuKey::Enter | MenuKey::Right, Some(Row::More)) => {
                (formatting, beside) = (true, step(&self.format_rows(), None, true));
            }
            (MenuKey::Enter, Some(Row::Item(_, _, true, taken))) => act = Some(*taken),
            (MenuKey::Enter, Some(Row::Fix(_, at))) => fix = Some(*at),
            (MenuKey::Left, _) if formatting => (formatting, beside) = (false, None),
            _ => {}
        }
        if let Some(act) = act {
            self.menu = None;
            act(self, window, cx);
        } else if let Some(at) = fix {
            self.menu = None;
            self.spell_fix(at, cx);
        } else if let Some(menu) = &mut self.menu {
            (menu.formatting, menu.picked, menu.picked_beside) = (formatting, picked, beside);
        }
        cx.notify();
        true
    }

    /// The rows as they are drawn; `picked` is the one that the arrows have
    /// chosen. A row of the menu itself closes the list that is open beside
    /// it when the mouse comes over it; `more` draws the row that opens it.
    fn menu_items(
        &self,
        name: &'static str,
        rows: Vec<Row>,
        picked: Option<usize>,
        more: Option<Stateful<Div>>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let main = more.is_some();
        let mut more = more;
        let shown = |(number, row): (usize, Row)| {
            let (label, keys, enabled, act) = match row {
                Row::Line => return line((name, number)),
                Row::More => return more.take().unwrap_or_else(|| line((name, number))),
                Row::Item(label, keys, enabled, act) => (label, keys, enabled, act),
                Row::Fix(word, at) => {
                    let row = item((name, number), true, picked == Some(number)).font_weight(FontWeight::SEMIBOLD);
                    return row.child(word).on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, _, cx| {
                            this.menu = None;
                            this.spell_fix(at, cx);
                        }),
                    );
                }
            };
            let keys_color = if enabled { "windowSubTextFg" } else { "menuFgDisabled" };
            let shown = item((name, number), enabled, picked == Some(number))
                .child(label)
                .child(div().text_color(c(keys_color)).child(keys))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    let beside = |menu: &&mut Menu| main && *over && menu.formatting;
                    if let Some(menu) = this.menu.as_mut().filter(beside) {
                        (menu.formatting, menu.picked_beside) = (false, None);
                        cx.notify();
                    }
                }));
            if !enabled {
                return shown;
            }
            // The press and not the click: by the click the menu may be gone.
            shown.on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _, window, cx| {
                    this.menu = None;
                    act(this, window, cx);
                    cx.notify();
                }),
            )
        };
        rows.into_iter().enumerate().map(shown).collect()
    }

    /// popup_menu.cpp: a list opens from its corner at `at`, as `ui::popup`
    /// does. The plate brings neither a background nor a shadow.
    fn menu_opening(id: impl Into<ElementId>, plate: Div, at: Point<Pixels>) -> anim::Unfold {
        anim::unfold(id, plate, at, c("boxBg"))
    }

    /// The rows of a list of defaultPopupMenu.
    fn menu_plate(&self, rows: Vec<Stateful<Div>>, cx: &mut Context<Self>) -> Div {
        div()
            .relative()
            .occlude()
            .min_w(px(156.)) // widthMin
            .py(px(8.)) // scrollPadding
            .text_color(c("windowFg"))
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(FontWeight::NORMAL)
            .whitespace_nowrap()
            .on_mouse_down_out(cx.listener(|this, _, _, cx| {
                if let Some(menu) = &mut this.menu {
                    menu.closing = true;
                    cx.notify();
                }
            }))
            // What is outside one list may be inside the other one; this is
            // heard after the presses outside.
            .on_any_mouse_down(cx.listener(|this, _, _, cx| {
                if let Some(menu) = &mut this.menu {
                    menu.closing = false;
                }
                cx.stop_propagation();
            }))
            .children(rows)
    }

    pub(super) fn render_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if self.menu.as_ref().is_some_and(|menu| menu.closing) {
            self.menu = None;
        }
        let Some(menu) = &self.menu else { return Vec::new() };
        let (at, open, place) = (menu.at, menu.formatting, menu.place.clone());
        let (picked, beside) = (menu.picked, menu.picked_beside);
        let rows = self.menu_rows();
        let more = rows.iter().position(|row| matches!(row, Row::More));
        let drawn = place.clone();
        let formatting = item("field-menu-formatting", true, open || picked == more)
            .child(t("lng_menu_formatting"))
            .child(icon("menu_submenu_arrow", c("windowBoldFg"), window.scale_factor()))
            .child(canvas(move |bounds, _, _| drawn.set(bounds), |_, _, _, _| {}).absolute().inset_0())
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                let closed = |menu: &&mut Menu| *over && !menu.formatting;
                if let Some(menu) = this.menu.as_mut().filter(closed) {
                    menu.formatting = true;
                    cx.notify();
                }
            }));
        let rows = self.menu_items("field-menu", rows, picked, Some(formatting), cx);
        let id = SharedString::from(format!("field-menu-{}-{}", at.x.as_f32(), at.y.as_f32()));
        // Without room it stands on the other side of the pointer.
        let list = anchored().position(at).child(Self::menu_opening(id, self.menu_plate(rows, cx), at));
        let mut lists = vec![deferred(list).with_priority(1).into_any_element()];
        if open {
            // Its first row stands beside the row that opens it.
            let rows = self.menu_items("field-format", self.format_rows(), beside, None, cx);
            let corner = place.get().corner(Anchor::TopRight);
            let list = anchored()
                .attach(place.get(), Anchor::TopRight)
                .offset(point(px(0.), px(-8.)))
                .child(Self::menu_opening("field-format-in", self.menu_plate(rows, cx), corner));
            lists.push(deferred(list).with_priority(2).into_any_element());
        }
        lists
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nothing(_: &mut TextInput, _: &mut Window, _: &mut Context<TextInput>) {}

    #[test]
    fn the_arrows_go_around_the_rows_that_can_be_chosen() {
        let off = Row::Item("", "", false, nothing);
        let on = || Row::Item("", "", true, nothing);
        let rows = [off, on(), Row::Line, Row::More, Row::Line, on()];
        // The first press of an arrow takes the nearest end of the list.
        assert_eq!(step(&rows, None, true), Some(1));
        assert_eq!(step(&rows, None, false), Some(5));
        assert_eq!(step(&rows, Some(1), true), Some(3));
        assert_eq!(step(&rows, Some(3), true), Some(5));
        assert_eq!(step(&rows, Some(5), true), Some(1));
        assert_eq!(step(&rows, Some(1), false), Some(5));
        assert_eq!(step(&rows, Some(3), false), Some(1));
        // Nothing to choose, nothing chosen
        let rows = [Row::Line, Row::Item("", "", false, nothing)];
        assert_eq!(step(&rows, None, true), None);
        assert_eq!(step(&rows, Some(1), false), Some(1));
        assert_eq!(step(&[], None, true), None);
        assert_eq!(step(&[on()], Some(0), true), Some(0));
    }
}
