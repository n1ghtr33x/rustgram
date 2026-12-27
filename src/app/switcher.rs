//! The switcher of chats. Ctrl+Tab shows the chats that were opened last in
//! the middle of the window, Tab and the arrows go through them while Ctrl is
//! held, and letting Ctrl go opens the chosen one: HandlePossibleChatSwitch of
//! core/shortcuts.cpp and window_chat_switch_process.cpp.

use crate::{
    app::keys::Keys,
    chats::rows::Special,
    kit::anim,
    kit::emoji,
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnimationExt, AnyElement, App, Context, Focusable, Keystroke, MouseButton, Window, div,
    prelude::*, px,
};

/// kMaxRememberedOpenChats
const REMEMBERED: usize = 32;
/// chatSwitchSize
const CELL: (f32, f32) = (72., 104.);
/// chatSwitchMargins and chatSwitchPadding
const MARGIN: f32 = 16.;
const PADDING: f32 = 12.;
/// chatSwitchUserpic
const PHOTO: f32 = 56.;

#[derive(Default)]
pub struct Switcher {
    /// The account whose chats were opened
    account: u32,
    /// The chats that were opened, the last one first
    opened: Vec<i64>,
    /// The chats on offer while Ctrl is held; none when the switcher is closed
    list: Vec<i64>,
    /// The one that letting Ctrl go will open
    selected: Option<usize>,
}

impl Switcher {
    /// Whether the chats are on offer: no other keys are heard then.
    pub fn is_open(&self) -> bool {
        !self.list.is_empty()
    }
}

/// Where the keys can take the choice
#[derive(Clone, Copy, Debug)]
enum Way {
    Next,
    Previous,
    Up,
    Down,
}

/// How many chats stand in a row and how many rows there are, in a window of
/// this width: ChatSwitchProcess::layout. Nothing fits a single chat.
fn grid(count: usize, width: f32) -> (usize, usize) {
    let can_per_row = ((width - 2. * MARGIN - 2. * PADDING) / CELL.0).max(0.) as usize;
    if can_per_row < 1 || count < 2 {
        return (0, 0);
    }
    let can_rows = match can_per_row {
        15.. => 1,
        13.. => 2,
        _ => 3,
    };
    let mut rows = can_rows.min(count.div_ceil(can_per_row));
    let mut per_row = (count / rows).min(can_per_row);
    if rows > 2 {
        if per_row * 2 > rows * 4 {
            rows = 2;
        } else if per_row > 4 {
            per_row = 4;
        }
    }
    if rows > 1 {
        if per_row > rows * 7 {
            rows = 1;
        } else if per_row > 7 {
            per_row = 7;
        }
    }
    (per_row, rows)
}

/// The place that a key takes the choice to, among `shown` chats in rows of
/// `per_row`: ChatSwitchProcess::process. The rows and the columns go round.
fn step(selected: Option<usize>, way: Way, per_row: usize, shown: usize) -> usize {
    match (way, selected) {
        (Way::Next, Some(at)) if at + 1 < shown => at + 1,
        (Way::Next, _) => 0,
        (Way::Previous, Some(at)) if at > 0 => at - 1,
        (Way::Previous, _) => shown - 1,
        (Way::Up, at) => (at.unwrap_or(0) + shown - per_row) % shown,
        (Way::Down, at) => (at.unwrap_or(0) + per_row) % shown,
    }
}

impl Rustgram {
    /// Remembers the chat that is open: chatOpenPush. Called with every frame.
    pub fn switcher_note_chat(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        let switcher = &cx.global::<Keys>().switcher;
        if switcher.account == self.number && switcher.opened.first() == Some(&id) {
            return;
        }
        let switcher = &mut cx.global_mut::<Keys>().switcher;
        // ponytail: one past for the window; another account begins it anew.
        if switcher.account != self.number {
            (switcher.account, switcher.opened) = (self.number, Vec::new());
        }
        switcher.opened.retain(|other| *other != id);
        switcher.opened.insert(0, id);
        switcher.opened.truncate(REMEMBERED);
    }

    /// The chats that the switcher offers, the open one first.
    fn switcher_chats(&self, cx: &App) -> Vec<i64> {
        let switcher = &cx.global::<Keys>().switcher;
        let known = |id: &i64| self.chat(*id).is_some();
        let mut list: Vec<i64> = match switcher.account == self.number {
            true => switcher.opened.iter().copied().filter(known).collect(),
            false => Vec::new(),
        };
        // The made-up chats have no past: the first ones stand in for it.
        if self.td.is_none() && list.len() < 2 {
            let more: Vec<i64> = self.chats.iter().map(|chat| chat.id).filter(|id| !list.contains(id)).collect();
            list.extend(more.into_iter().take(8));
        }
        if let Some(open) = self.selected {
            list.retain(|id| *id != open);
            list.insert(0, open);
        }
        list
    }

    /// Ctrl+Tab and Ctrl+Shift+Tab: the switcher opens, or goes on to the
    /// next chat. Returns whether the keys were its own.
    pub fn switcher_tab(&mut self, forward: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The suggestions over the field take Tab first, whatever is held with it.
        if self.composer.focus_handle(cx).is_focused(window) && self.take_hint(true, cx) {
            return true;
        }
        if cx.global::<Keys>().switcher.list.is_empty() {
            if self.keys_covered(cx) {
                return false;
            }
            let list = self.switcher_chats(cx);
            // With one chat there is nothing to choose from, and the keys do nothing.
            if list.len() < 2 {
                return true;
            }
            // The open chat is the first one, so the first step leads away from it.
            let selected = self.selected.map(|_| 0);
            let switcher = &mut cx.global_mut::<Keys>().switcher;
            (switcher.list, switcher.selected) = (list, selected);
        }
        self.switcher_move(if forward { Way::Next } else { Way::Previous }, window, cx);
        true
    }

    fn close_switcher(&mut self, cx: &mut Context<Self>) {
        let switcher = &mut cx.global_mut::<Keys>().switcher;
        (switcher.list, switcher.selected) = (Vec::new(), None);
        cx.notify();
    }

    fn switcher_move(&mut self, way: Way, window: &mut Window, cx: &mut Context<Self>) {
        let width = window.viewport_size().width.as_f32();
        let switcher = &mut cx.global_mut::<Keys>().switcher;
        let (per_row, rows) = grid(switcher.list.len(), width);
        let shown = per_row * rows;
        if shown == 0 {
            return self.close_switcher(cx);
        }
        // A chat that the window has no room for cannot be the chosen one.
        let selected = switcher.selected.filter(|at| *at < shown);
        switcher.selected = Some(step(selected, way, per_row, shown));
        cx.notify();
    }

    /// Opens the chosen chat and closes the switcher.
    fn switcher_choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let switcher = &cx.global::<Keys>().switcher;
        let chosen = switcher.selected.and_then(|at| switcher.list.get(at).copied());
        self.close_switcher(cx);
        if let Some(id) = chosen.filter(|id| self.selected != Some(*id)) {
            self.open(id, window, cx);
        }
    }

    /// Ctrl was let go.
    pub fn switcher_release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !cx.global::<Keys>().switcher.list.is_empty() {
            self.switcher_choose(window, cx);
        }
    }

    /// Ctrl+Q takes the chosen chat out of the past: ChatSwitchProcess::remove.
    fn switcher_forget(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let switcher = &cx.global::<Keys>().switcher;
        let Some(at) = switcher.selected.filter(|at| *at < switcher.list.len()) else { return };
        let id = switcher.list[at];
        let goes = move |this: &mut Self, _: &mut Window, cx: &mut Context<Self>| {
            cx.global_mut::<Keys>().switcher.opened.retain(|other| *other != id);
            this.leave_chat(cx);
        };
        if self.selected == Some(id) && self.record_first(window, cx, goes) {
            return self.close_switcher(cx);
        }
        let switcher = &mut cx.global_mut::<Keys>().switcher;
        switcher.list.remove(at);
        switcher.opened.retain(|other| *other != id);
        // The choice goes to the chat before; the first one leaves none.
        switcher.selected = at.checked_sub(1);
        if switcher.list.len() < 2 {
            self.close_switcher(cx);
        }
        // CloseInWindows
        if self.selected == Some(id) {
            self.leave_chat(cx);
        }
        cx.notify();
    }

    /// The keys of the open switcher, with Ctrl or without it:
    /// kChatSwitchSpecialKeys, Enter and Esc. They come here before the table
    /// of keys is asked, because Ctrl+Q would end the program.
    pub fn switcher_key(&mut self, keystroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let held = keystroke.modifiers;
        // Ctrl on its own is no key, and Tab is a row of the table.
        let other = keystroke.is_modifier_key() || keystroke.key == "tab" || held.alt || held.platform;
        if !cx.global::<Keys>().switcher.is_open() || other {
            return false;
        }
        match keystroke.key.as_str() {
            "escape" => self.close_switcher(cx),
            "enter" => self.switcher_choose(window, cx),
            "left" => self.switcher_move(Way::Previous, window, cx),
            "right" => self.switcher_move(Way::Next, window, cx),
            "up" => self.switcher_move(Way::Up, window, cx),
            "down" => self.switcher_move(Way::Down, window, cx),
            // A letter is the same key in every layout.
            "q" => self.switcher_forget(window, cx),
            // HandleEvent: no command is run while the chats are on offer.
            _ => {}
        }
        true
    }

    /// The chats in rows on a plate in the middle of the window. A click
    /// beside the plate closes it.
    pub fn render_switcher(&self, window: &Window, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let switcher = &cx.global::<Keys>().switcher;
        let (list, selected) = (switcher.list.clone(), switcher.selected);
        let (per_row, rows) = grid(list.len(), window.viewport_size().width.as_f32());
        if per_row == 0 {
            return None;
        }
        let cells = list.into_iter().take(per_row * rows).enumerate().map(|(at, id)| {
            let chat = self.chat(id);
            let special = chat.and_then(|chat| Special::of(chat, self.me));
            let name = special.map_or_else(|| self.chat_name(id), |special| special.name().to_string());
            let photo = special.and_then(|special| special.photo(PHOTO, scale)).unwrap_or_else(|| {
                avatar(id, &name, chat.and_then(|chat| chat.photo.as_ref()), PHOTO)
            });
            // st::chatSwitchSelectLine around the cell, in the colour of
            // defaultRoundCheckbox.bgActive
            let frame = div().absolute().inset_0().rounded(px(8.)).border_color(c("windowBgActive"));
            let frame = frame.with_spring(("switch-on", id as u64), anim::spring(selected == Some(at)), |el, p| {
                el.border(px(3. * p.0.clamp(0., 1.)))
            });
            div()
                .id(("switch", id as u64))
                .relative()
                .flex_none()
                .w(px(CELL.0))
                .h(px(CELL.1))
                .cursor_pointer()
                // chatSwitchUserpicTop
                .child(photo.absolute().left(px((CELL.0 - PHOTO) / 2.)).top(px(8.)))
                .child(
                    // chatSwitchNameLabel in the room below the photo: 11px
                    // in the middle, up to three lines
                    div()
                        .absolute()
                        .left(px(6.)) // chatSwitchNameSkip
                        .right(px(6.))
                        .top(px(8. + PHOTO))
                        .bottom_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(
                            div()
                                .max_h(px(36.))
                                .overflow_hidden()
                                .text_center()
                                .text_size(px(11.))
                                .line_height(px(12.))
                                .text_color(c("windowFg"))
                                .child(emoji::text(&name)),
                        ),
                )
                .child(frame)
                .on_mouse_move(cx.listener(move |_, _, _, cx| {
                    if cx.global::<Keys>().switcher.selected != Some(at) {
                        cx.global_mut::<Keys>().switcher.selected = Some(at);
                        cx.notify();
                    }
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.global_mut::<Keys>().switcher.selected = Some(at);
                    this.switcher_choose(window, cx);
                }))
        });
        let plate = div()
            .p(px(PADDING))
            .rounded(px(8.)) // boxRadius
            .bg(c("boxBg"))
            .shadow(crate::kit::shadow::layer())
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(div().w(px(per_row as f32 * CELL.0)).flex().flex_wrap().children(cells));
        let whole = div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.close_switcher(cx)))
            .child(plate);
        Some(anim::show("switcher-in", anim::QUICK, whole, |el, t| el.opacity(t)).into_any_element())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_chats_stand_in_rows_that_fit_the_window() {
        // Nothing to choose from, or no room at all
        assert_eq!(grid(1, 1024.), (0, 0));
        assert_eq!(grid(5, 100.), (0, 0));
        assert_eq!(grid(2, 1024.), (2, 1));
        assert_eq!(grid(5, 1024.), (5, 1));
        // Thirteen fit, but a row has seven at most when there are two rows.
        assert_eq!(grid(32, 1024.), (7, 2));
        // The narrowest window has room for four in a row, and three rows.
        assert_eq!(grid(32, 380.), (4, 3));
        assert_eq!(grid(3, 380.), (3, 1));
        // A very wide one shows a single row.
        assert_eq!(grid(32, 2000.), (27, 1));
    }

    #[test]
    fn the_choice_goes_round() {
        let (per_row, shown) = (4, 12);
        assert_eq!(step(None, Way::Next, per_row, shown), 0);
        assert_eq!(step(Some(0), Way::Next, per_row, shown), 1);
        assert_eq!(step(Some(11), Way::Next, per_row, shown), 0);
        assert_eq!(step(None, Way::Previous, per_row, shown), 11);
        assert_eq!(step(Some(0), Way::Previous, per_row, shown), 11);
        assert_eq!(step(Some(5), Way::Previous, per_row, shown), 4);
        // Up from the first row leads to the last one, in the same column.
        assert_eq!(step(Some(1), Way::Up, per_row, shown), 9);
        assert_eq!(step(Some(9), Way::Down, per_row, shown), 1);
        assert_eq!(step(Some(5), Way::Down, per_row, shown), 9);
        assert_eq!(step(None, Way::Down, per_row, shown), 4);
        assert_eq!(step(None, Way::Up, per_row, shown), 8);
    }
}
