//! The menu of a text field: what Qt offers in every field, and Telegram
//! Desktop's list of formatting beside it.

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
}

type Act = fn(&mut TextInput, &mut Window, &mut Context<TextInput>);

/// A row of a list: its words, its keys, whether it can be chosen and what it
/// does. Nothing stands for a line between rows.
type Row = Option<(&'static str, &'static str, bool, Act)>;

fn row(label: &'static str, keys: &'static str, enabled: bool, act: Act) -> Row {
    Some((label, keys, enabled, act))
}

/// A row of defaultMenu, still empty
fn item(id: impl Into<ElementId>, enabled: bool) -> Stateful<Div> {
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
        self.menu = Some(Menu { at, formatting: false, closing: false, place: Rc::default() });
        cx.notify();
    }

    /// The rows that Qt gives every field, in the words of Telegram Desktop.
    fn menu_rows(&self) -> Vec<Row> {
        let some = self.has_selection();
        let open = some && !self.masked;
        vec![
            row(t("lng_wnd_menu_undo"), "Ctrl+Z", self.history.can_undo(), |field, _, cx| field.undo(cx)),
            row(t("lng_wnd_menu_redo"), "Ctrl+Y", self.history.can_redo(), |field, _, cx| field.redo(cx)),
            None,
            row(t("lng_mac_menu_cut"), "Ctrl+X", open, |field, window, cx| field.cut(window, cx)),
            row(t("lng_mac_menu_copy"), "Ctrl+C", open, |field, _, cx| field.copy_selection(cx)),
            row(t("lng_mac_menu_paste"), "Ctrl+V", true, |field, window, cx| field.paste(window, cx)),
            row(t("lng_mac_menu_delete"), "", some, |field, _, cx| field.erase(field.selected.clone(), cx)),
            None,
            row(t("lng_mac_menu_select_all"), "Ctrl+A", !self.content.is_empty(), |field, _, cx| {
                field.select_all(cx)
            }),
        ]
    }

    /// The rows of `addMarkdownActions`. The folded quote and the block of
    /// code are Rustgram's own, until the head of a block can be clicked.
    fn format_rows(&self) -> Vec<Row> {
        let some = self.has_selection();
        let any = !self.content.trim().is_empty();
        let part = &self.selected;
        let formatted = |entity: &super::Part| {
            entity.range.start < part.end && entity.range.end > part.start
        };
        let link = match self.linked() {
            Some(_) => t("lng_menu_formatting_link_edit"),
            None => t("lng_menu_formatting_link_create"),
        };
        vec![
            row(t("lng_menu_formatting_bold"), "Ctrl+B", some, |field, _, cx| field.format(Kind::Bold, cx)),
            row(t("lng_menu_formatting_italic"), "Ctrl+I", some, |field, _, cx| field.format(Kind::Italic, cx)),
            row(t("lng_menu_formatting_underline"), "Ctrl+U", some, |field, _, cx| {
                field.format(Kind::Underline, cx)
            }),
            row(t("lng_menu_formatting_strike_out"), "Ctrl+Shift+X", some, |field, _, cx| {
                field.format(Kind::Strike, cx)
            }),
            row(t("lng_menu_formatting_blockquote"), "Ctrl+Shift+.", some, |field, _, cx| {
                field.format(Kind::Quote(false), cx)
            }),
            row(t("lng_menu_formatting_monospace"), "Ctrl+Shift+M", some, |field, _, cx| {
                field.format(Kind::Code, cx)
            }),
            row(t("lng_menu_formatting_spoiler"), "Ctrl+Shift+P", some, |field, _, cx| {
                field.format(Kind::Spoiler, cx)
            }),
            row(t("own_formatting_folded"), "", any, |field, _, cx| field.format(Kind::Quote(true), cx)),
            row(t("own_formatting_code"), "Ctrl+Shift+K", any, |field, _, cx| field.ask_code(cx)),
            None,
            row(link, "Ctrl+K", true, |field, _, cx| field.ask_link(cx)),
            None,
            row(t("lng_menu_formatting_clear"), "Ctrl+Shift+N", some && self.entities.iter().any(formatted), |field, _, cx| {
                field.clear_format(cx)
            }),
        ]
    }

    /// The rows as they are drawn. A row of the menu itself closes the list
    /// that is open beside it when the mouse comes over it.
    fn menu_items(
        &self,
        name: &'static str,
        rows: Vec<Row>,
        main: bool,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let shown = |(number, row): (usize, Row)| {
            let Some((label, keys, enabled, act)) = row else { return line((name, number)) };
            let keys_color = if enabled { "windowSubTextFg" } else { "menuFgDisabled" };
            let shown = item((name, number), enabled)
                .child(label)
                .child(div().text_color(c(keys_color)).child(keys))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    let beside = |menu: &&mut Menu| main && *over && menu.formatting;
                    if let Some(menu) = this.menu.as_mut().filter(beside) {
                        menu.formatting = false;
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

    /// The plate of a list of defaultPopupMenu.
    fn menu_plate(&self, rows: Vec<Stateful<Div>>, cx: &mut Context<Self>) -> Div {
        div()
            .relative()
            .occlude()
            .min_w(px(156.)) // widthMin
            .py(px(8.)) // scrollPadding
            .rounded(px(8.))
            .bg(c("boxBg"))
            .text_color(c("windowFg"))
            .text_size(px(13.))
            .line_height(px(18.))
            .font_weight(FontWeight::NORMAL)
            .whitespace_nowrap()
            .shadow_lg()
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
        let mut rows = self.menu_items("field-menu", self.menu_rows(), true, cx);
        if self.rich {
            let drawn = place.clone();
            let formatting = item("field-menu-formatting", true)
                .when(open, |el| el.bg(c("windowBgOver")))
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
            // Above the line before "Select all", as in Telegram Desktop
            let before = rows.len() - 1;
            rows.insert(before, line("field-menu-formatting-line"));
            rows.insert(before, formatting);
        }
        let id = SharedString::from(format!("field-menu-{}-{}", at.x.as_f32(), at.y.as_f32()));
        let list = anim::show(id, anim::QUICK, self.menu_plate(rows, cx), |el, seen| {
            el.opacity(seen).top(px(-10. * (1. - seen)))
        });
        let list = anchored().position(at).snap_to_window().child(list);
        let mut lists = vec![deferred(list).with_priority(1).into_any_element()];
        if open {
            // Its first row stands beside the row that opens it.
            let rows = self.menu_items("field-format", self.format_rows(), false, cx);
            let beside = anchored()
                .attach(place.get(), Anchor::TopRight)
                .offset(point(px(0.), px(-8.)))
                .child(self.menu_plate(rows, cx));
            lists.push(deferred(beside).with_priority(2).into_any_element());
        }
        lists
    }
}
