//! Several messages chosen at once, to forward, delete or copy them together.

use crate::{
    kit::anim,
    kit::boxes::Dialog,
    messages::forward::Parcel,
    kit::icons::icon,
    telegram::model::{self, Message, plural},
    kit::theme::c,
    ui::{Row, Rustgram, RowContext},
};
use gpui::{
    AnyElement, Bounds, Canvas, ClickEvent, Context, FontWeight, HitboxBehavior, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Stateful, Window, canvas, div, prelude::*, px,
};
use std::{collections::BTreeSet, ops::RangeInclusive, rc::Rc};
use tdlib_rs::{enums::MessageProperties, functions};

/// Telegram forwards no more than this at once.
const MOST: usize = 100;
/// QApplication::startDragDistance
const DRAG: f32 = 10.;

#[derive(Clone, Default)]
pub struct Chosen {
    /// In the order of the chat
    pub ids: BTreeSet<i64>,
    /// Where a click with Shift begins
    last: i64,
    /// The message over whose row the left button went down, the edges of its
    /// bubble then, how high the pointer was, and whether it was inside. The
    /// chat may be scrolled since.
    press: Option<(i64, (f32, f32), f32, bool)>,
    /// What a drag over the chat is about to take or, with `false`, to give
    /// back: the first and the last message
    swept: Option<(i64, i64, bool)>,
    /// A drag has just ended, so the click that follows it counts for nothing
    dragged: bool,
}

/// A row that a drag over the chat touches: its number, the upper and lower
/// edge of its bubble, and how high the pointer is there.
type Touched = (usize, (f32, f32), f32);

/// The rows that a drag over the chat takes: HistoryInner::mouseActionUpdate
/// while its mouse action is Selecting. `from` is where the button went down
/// and `to` is where the pointer is. `began_inside` tells whether the button
/// went down in the bubble, `still_inside` whether the pointer has not left it.
fn swept_rows(from: Touched, to: Touched, began_inside: bool, still_inside: bool) -> Option<RangeInclusive<usize>> {
    let ((mut first, bubble, pressed), (mut last, reached, pointer)) = (from, to);
    let same = first == last;
    // In its own bubble the pointer selects text, and beside it a drag
    // begins only after startDragDistance.
    if same && if began_inside { still_inside } else { (pointer - pressed).abs() < DRAG } {
        return None;
    }
    let down = first < last || same && pressed < pointer;
    let step = |row: usize, on: bool| if on { row + 1 } else { row - 1 };
    // A drag that begins under its bubble on the way down, or over it on the
    // way up, leaves that message out.
    if !began_inside && if down { pressed >= bubble.1 } else { pressed < bubble.0 } {
        if same {
            return None;
        }
        first = step(first, down);
    }
    // So does one that has not reached the bubble of the last message.
    if !same && if down { pointer < reached.0 } else { pointer >= reached.1 } {
        if first == last {
            return None;
        }
        last = step(last, !down);
    }
    Some(first.min(last)..=first.max(last))
}

/// What may be done with one message.
#[derive(Clone, Copy)]
struct Rights {
    alone: bool,
    all: bool,
    forward: bool,
    copy: bool,
}

/// Whether to delete for everyone, and whether that is for the user to choose.
/// Nothing if the messages cannot be deleted in the same way.
fn erasure(rights: &[Rights]) -> Option<(bool, bool)> {
    let alone = rights.iter().all(|right| right.alone);
    let all = rights.iter().all(|right| right.all);
    (alone || all).then_some((!alone, alone && all))
}

/// The messages as text, with their authors when there are several.
fn transcript(messages: &[Message]) -> String {
    let body = |message: &Message| {
        if message.text.is_empty() { message.preview() } else { message.text.clone() }
    };
    if let [message] = messages {
        return body(message);
    }
    let parts: Vec<String> = messages
        .iter()
        .map(|message| format!("{}, [{}]\n{}", message.sender, model::exact(message.date), body(message)))
        .collect();
    parts.join("\n\n")
}

/// HistoryItem::canBeSelected: not what only tells of an event, and not what
/// Telegram does not have yet.
pub fn may_choose(message: &Message) -> bool {
    message.service.is_none() && message.way == model::Way::Sent
}

impl Chosen {
    /// Adds or removes a message; with Shift, adds everything on the way to it.
    fn press(&mut self, id: i64, shift: bool, known: &[i64]) {
        let range = self.last.min(id)..=self.last.max(id);
        if shift && self.ids.contains(&self.last) {
            self.ids.extend(known.iter().filter(|id| range.contains(id)));
        } else if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
        self.last = id;
    }
}

impl Rustgram {
    /// The messages of the open chat that can be chosen, in its order.
    fn chosen_known(&self) -> Vec<i64> {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return Vec::new() };
        let thread = self.thread.as_ref().map(|thread| thread.root);
        chat.messages
            .iter()
            .filter(|message| thread.is_none_or(|thread| message.thread == thread))
            .filter(|message| may_choose(message))
            .map(|message| message.id)
            .collect()
    }

    pub fn choose_message(&mut self, id: i64, shift: bool, cx: &mut Context<Self>) {
        // The drag that has just ended has chosen already.
        if std::mem::take(&mut self.chosen.dragged) {
            return;
        }
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return };
        let known = self.chosen_known();
        if !known.contains(&id) {
            return;
        }
        let mut chosen = self.chosen.clone();
        chosen.press(id, shift, &known);
        // Pictures shown as one are chosen as one.
        let whole = |id: i64| crate::media::album::members(&chat.messages, id).into_iter().map(|m| m.id);
        if chosen.ids.contains(&id) {
            chosen.ids = chosen.ids.iter().flat_map(|id| whole(*id)).collect();
        } else {
            whole(id).for_each(|part| {
                chosen.ids.remove(&part);
            });
        }
        if chosen.ids.len() > MOST {
            self.notify_user(format!("За раз можно выбрать до {MOST} сообщений"), cx);
            return;
        }
        self.selecting.borrow_mut().clear();
        self.chosen = chosen;
        cx.notify();
    }

    /// The messages that are drawn as chosen: those that are, with what a
    /// drag over the chat is about to change.
    pub fn chosen_drawn(&self) -> Option<Rc<BTreeSet<i64>>> {
        let mut ids = self.chosen.ids.clone();
        if let Some((first, last, taking)) = self.chosen.swept {
            for id in self.chosen_known().into_iter().filter(|id| (first..=last).contains(id)) {
                if taking {
                    ids.insert(id);
                } else {
                    ids.remove(&id);
                }
            }
        }
        (!ids.is_empty()).then(|| Rc::new(ids))
    }

    /// The row that a point of the window is over, or the nearest one that
    /// is drawn, with the edges of its bubble: a row that has none is one.
    fn chosen_touched(&self, at: Point<Pixels>) -> Option<(Touched, bool)> {
        let shown = &self.bar.shown;
        let spots = shown.spots.borrow();
        let reaches = |(_, spot): &(&usize, &Bounds<Pixels>)| spot.bottom() > at.y;
        let (row, spot) = spots.iter().find(reaches).or(spots.iter().next_back())?;
        let bubble = match self.rows.get(*row) {
            Some(Row::Message { message, .. }) => shown.bodies.borrow().get(&message.id).copied(),
            _ => None,
        };
        let bubble = bubble.unwrap_or(*spot);
        let edges = (bubble.top().as_f32(), bubble.bottom().as_f32());
        Some(((*row, edges, at.y.as_f32()), bubble.contains(&at)))
    }

    /// The left button went down over the rows of the chat.
    fn chosen_press(&mut self, at: Point<Pixels>) {
        self.chosen.dragged = false;
        self.chosen.press = self.chosen_touched(at).and_then(|((row, bubble, y), inside)| match self.rows.get(row) {
            Some(Row::Message { message, .. }) => Some((message.id, bubble, y, inside)),
            _ => None,
        });
    }

    /// The pointer moves with the button down: from one message to another
    /// it takes the messages on its way, or gives them back when the first
    /// of them was chosen.
    fn chosen_drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((pressed, bubble, began, began_inside)) = self.chosen.press else { return };
        // The button went down on the bar that scrolls the chat.
        if self.list.is_scrollbar_dragging() {
            self.chosen.press = None;
            return;
        }
        let from = self.rows.iter().position(|row| matches!(row, Row::Message { message, .. } if message.id == pressed));
        let swept = from.zip(self.chosen_touched(at)).and_then(|(from, (to, still_inside))| {
            let from = (from, bubble, began);
            let rows = swept_rows(from, to, began_inside, still_inside && to.0 == from.0)?;
            // Some may have gone since the rows were drawn.
            let ids = self.rows.get(rows)?.iter().flat_map(|row| match row {
                Row::Message { message, album, .. } if may_choose(message) => {
                    album.iter().map(|part| part.id).chain([message.id]).collect()
                }
                _ => Vec::new(),
            });
            let ids: BTreeSet<i64> = ids.collect();
            let first = if from.0 <= to.0 { ids.first() } else { ids.last() };
            Some((*ids.first()?, *ids.last()?, !self.chosen.ids.contains(first?)))
        });
        if swept == self.chosen.swept {
            return;
        }
        if swept.is_some() {
            // It is messages that are chosen now, not their text.
            self.selecting.borrow_mut().clear();
        }
        self.chosen.swept = swept;
        cx.notify();
    }

    /// The button is up again: what the drag has taken is chosen.
    fn chosen_release(&mut self, cx: &mut Context<Self>) {
        self.chosen.press = None;
        if self.chosen.swept.is_none() {
            return;
        }
        let taken = self.chosen_drawn();
        self.chosen.swept = None;
        match taken {
            Some(ids) if ids.len() > MOST => {
                self.notify_user(format!("За раз можно выбрать до {MOST} сообщений"), cx);
            }
            ids => self.chosen.ids = ids.map(|ids| (*ids).clone()).unwrap_or_default(),
        }
        self.chosen.dragged = true;
        cx.notify();
    }

    /// Listens to the mouse over the rows of the open chat for drags that
    /// choose messages. It lies over the rows and under everything else;
    /// `covered` tells that a panel or a list lies over the rows, whose
    /// drags are its own.
    pub fn chosen_sweeper(&self, covered: bool, cx: &mut Context<Self>) -> Canvas<gpui::Hitbox> {
        let view = cx.weak_entity();
        canvas(
            |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                window.on_mouse_event({
                    let view = view.clone();
                    move |event: &MouseDownEvent, phase, window, cx| {
                        // What covers the window keeps its clicks to itself.
                        let here = event.button == MouseButton::Left && hitbox.is_hovered(window) && !covered;
                        if phase.capture() && here {
                            let _ = view.update(cx, |this, _| this.chosen_press(event.position));
                        }
                    }
                });
                window.on_mouse_event({
                    let view = view.clone();
                    move |event: &MouseMoveEvent, phase, _, cx| {
                        if !phase.bubble() {
                            return;
                        }
                        let held = event.pressed_button == Some(MouseButton::Left);
                        let _ = view.update(cx, |this, cx| match held {
                            true => this.chosen_drag(event.position, cx),
                            // The button came up somewhere else.
                            false => this.chosen_release(cx),
                        });
                    }
                });
                window.on_mouse_event(move |event: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() && event.button == MouseButton::Left {
                        let _ = view.update(cx, |this, cx| this.chosen_release(cx));
                    }
                });
            },
        )
        .absolute()
        .inset_0()
    }

    /// HistoryInner::itemRemoved: what is deleted is not chosen any more.
    pub fn unchoose_deleted(&mut self, chat: i64, ids: &[i64]) {
        if self.selected == Some(chat) {
            self.chosen.ids.retain(|id| !ids.contains(id));
        }
    }

    /// Those of the chosen messages that still exist.
    fn chosen_messages(&self) -> Vec<Message> {
        let chat = self.selected.and_then(|id| self.chat(id));
        let messages = chat.into_iter().flat_map(|chat| &chat.messages);
        messages.filter(|message| self.chosen.ids.contains(&message.id)).cloned().collect()
    }

    /// Asks what may be done with the chosen messages and goes on with that.
    fn with_rights(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, i64, Vec<Message>, Vec<Rights>, &mut Window, &mut Context<Self>)
        + 'static,
    ) {
        let (Some(chat), messages) = (self.selected, self.chosen_messages()) else { return };
        if messages.is_empty() {
            self.chosen = Chosen::default();
            cx.notify();
            return;
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let own = self.can_write();
            let forward = self.chat(chat).is_some_and(|chat| chat.secret.is_none());
            let rights = Rights { alone: own, all: own, forward, copy: true };
            let rights = vec![rights; messages.len()];
            then(self, chat, messages, rights, window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let mut rights = Vec::new();
            for message in &messages {
                let found = functions::get_message_properties(chat, message.id, client).await;
                rights.push(match found {
                    Ok(MessageProperties::MessageProperties(found)) => Rights {
                        alone: found.can_be_deleted_only_for_self,
                        all: found.can_be_deleted_for_all_users,
                        forward: found.can_be_forwarded,
                        copy: found.can_be_copied,
                    },
                    Err(_) => Rights { alone: false, all: false, forward: false, copy: false },
                });
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // The user may have gone elsewhere or changed the choice.
                let same = messages.iter().all(|m| this.chosen.ids.contains(&m.id));
                if this.selected == Some(chat) && same {
                    then(this, chat, messages, rights, window, cx);
                }
            });
        })
        .detach();
    }

    fn forward_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_rights(window, cx, |this, from, messages, rights, window, cx| {
            if rights.iter().any(|right| !right.forward) {
                this.notify_user("Среди выбранных есть то, что нельзя переслать".into(), cx);
                return;
            }
            let may_hide = rights.iter().all(|right| right.copy);
            let parcel = Parcel { from, messages, nameless: false, may_hide };
            this.ask_forward(parcel, window, cx);
        });
    }

    pub fn delete_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_rights(window, cx, |this, chat, messages, rights, window, cx| {
            let Some((revoke, choice)) = erasure(&rights) else {
                this.notify_user("Среди выбранных есть то, что нельзя удалить".into(), cx);
                return;
            };
            let messages = messages.iter().map(|message| message.id).collect();
            this.ask(Dialog::Delete { chat, messages, revoke, choice }, window, cx);
        });
    }

    pub fn copy_chosen(&mut self, cx: &mut Context<Self>) {
        let text = transcript(&self.chosen_messages());
        self.chosen = Chosen::default();
        self.copy_text(text, cx);
    }

    /// Takes the place of the top bar while messages are chosen, and for the
    /// moment in which it leaves: it shows the last number then.
    pub fn chosen_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<gpui::Div> {
        let picked = &self.bar.shown.picked;
        let count = match self.chosen_messages().len() {
            0 => picked.get(),
            count => count,
        };
        picked.set(count);
        if count == 0 {
            return None;
        }
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex_none()
                .h(px(34.))
                .px(px(14.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .whitespace_nowrap()
                .font_weight(FontWeight::SEMIBOLD)
                .bg(c("activeButtonBg"))
                .text_color(c("activeButtonFg"))
                .hover(|s| s.bg(c("activeButtonBgOver")))
                .child(label)
                .child(count.to_string())
        };
        let small = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .flex_none()
                .size(px(40.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(icon(name, c("menuIconFg"), scale))
        };
        Some(
            div()
                .size_full()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .child(button("forward-chosen", "ПЕРЕСЛАТЬ").on_click(
                    cx.listener(|this, _, window, cx| this.forward_chosen(window, cx)),
                ))
                .child(button("delete-chosen", "УДАЛИТЬ").on_click(
                    cx.listener(|this, _, window, cx| this.delete_chosen(window, cx)),
                ))
                .child(
                    small("copy-chosen", "menu_copy")
                        .on_click(cx.listener(|this, _, _, cx| this.copy_chosen(cx))),
                )
                .child(div().flex_1())
                .child(small("drop-chosen", "info_close").on_click(cx.listener(|this, _, _, cx| {
                    this.chosen = Chosen::default();
                    cx.notify();
                }))),
        )
    }
}

/// Lies over a message while the user chooses, so that a click anywhere counts.
pub fn cover(id: i64, row: &RowContext) -> Option<Stateful<gpui::Div>> {
    row.chosen.as_ref()?;
    let view = row.view.clone();
    Some(
        div()
            .id(("choose", id as u64))
            .absolute()
            .inset_0()
            .block_mouse_except_scroll()
            .cursor_pointer()
            .on_click(move |event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let shift = event.modifiers().shift;
                let _ = view.update(cx, |this, cx| this.choose_message(id, shift, cx));
            }),
    )
}

/// msgSelectionCheck: the round check mark at the right of a message while
/// messages are chosen. `choosing` tells how far the choosing has come in:
/// Message::draw moves the mark in from the edge and lets it appear with it.
/// The mark itself is drawn as RoundCheckbox draws its frames, in 160 ms: a
/// ring that fills towards its middle in the first three quarters of that
/// time, while the check comes out from the left. It is there, unseen, with
/// every message, so that the first one that is chosen fills its mark too.
pub fn check(id: i64, on: bool, choosing: f32, scale: f32) -> AnyElement {
    // The circle of 20 lies 5 above the bubble, which is 2 above the row;
    // its outline of 2 goes 1 beyond it.
    let place = div()
        .absolute()
        .right(px(15. * choosing - 3.))
        .bottom(px(6.))
        .size(px(22.))
        .opacity(choosing);
    let duration = 160;
    anim::follow(("check", id as u64), [f32::from(on)], duration, place, move |el, [t]| {
        let disc = |side: f32, hole: f32, color| {
            let ring = div().absolute().left(px(11. - side / 2.)).top(px(11. - side / 2.)).size(px(side));
            let ring = ring.rounded_full();
            match hole > 0. {
                true => ring.border(px(((side - hole) / 2.).max(0.))).border_color(color),
                false => ring.bg(color),
            }
        };
        if choosing <= 0. {
            return el;
        }
        let border = c("windowBg");
        // What every message has: the outline around msgServiceBg.
        let el = el.child(disc(22., 18., border).bg(crate::kit::backdrop::service_bg()));
        if t <= 0. {
            return el;
        }
        // bgDuration 0.75 and fgDuration 1
        let round = (t / 0.75).min(1.);
        let hole = 20. * (1. - round);
        let outer = 22. * (round + (1. - round) * 0.9);
        // ponytail: the hole in the middle hides the check only up to its
        // own left edge; a mask of the frame would be exact for 30 ms.
        let seen = if round < 1. { (10. * round).min(20. * t) } else { 20. * t };
        el.child(disc(outer, hole, border))
            .children((hole < 18.).then(|| disc(18., hole, c("boxTextFgGood"))))
            .child(
                // defaultPeerListCheckIcon stands at (3, 6) of the circle.
                div().absolute().left(px(4.)).top(px(7.)).h(px(10.)).w(px((seen - 3.).clamp(0., 14.))).overflow_hidden().child(
                    icon("default_checkbox_check", c("overviewCheckFgActive"), scale),
                ),
            )
    })
    .into_any_element()
}

/// How a question names so many messages.
pub fn messages(count: usize) -> String {
    match count {
        1 => "это сообщение".into(),
        n => format!("{n} {}", plural(n as i32, ["сообщение", "сообщения", "сообщений"])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drag_takes_the_messages_on_its_way() {
        // Rows of 60 with bubbles from 6 to 58 of each.
        let row = |ix: usize, y: f32| (ix, (ix as f32 * 60. + 6., ix as f32 * 60. + 58.), y);
        // In its own bubble the pointer selects text.
        assert_eq!(swept_rows(row(2, 130.), row(2, 150.), true, true), None);
        // Out of the bubble, beside it: the message itself.
        assert_eq!(swept_rows(row(2, 130.), row(2, 150.), true, false), Some(2..=2));
        // Down over two more messages, and up over one.
        assert_eq!(swept_rows(row(2, 130.), row(4, 270.), true, false), Some(2..=4));
        assert_eq!(swept_rows(row(2, 130.), row(1, 100.), true, false), Some(1..=2));
        // Beside a bubble a drag needs some way before it begins.
        assert_eq!(swept_rows(row(2, 130.), row(2, 135.), false, false), None);
        assert_eq!(swept_rows(row(2, 130.), row(2, 150.), false, false), Some(2..=2));
        // From under a bubble down, the message above stays out; so does
        // the last one while the pointer is still over its bubble.
        assert_eq!(swept_rows(row(2, 179.), row(4, 270.), false, false), Some(3..=4));
        assert_eq!(swept_rows(row(2, 130.), row(4, 243.), true, false), Some(2..=3));
        assert_eq!(swept_rows(row(2, 179.), row(3, 183.), false, false), None);
    }

    #[test]
    fn only_messages_that_telegram_has_are_chosen() {
        let usual = Message::default();
        assert!(may_choose(&usual));
        // Someone has joined, or the message is still on its way.
        assert!(!may_choose(&Message { service: Some(0), ..usual.clone() }));
        assert!(!may_choose(&Message { way: model::Way::Sending, ..usual.clone() }));
        assert!(!may_choose(&Message { way: model::Way::Failed, ..usual }));
    }

    #[test]
    fn shift_takes_everything_between() {
        let known = [1, 2, 3, 5, 8];
        let ids = |chosen: &Chosen| chosen.ids.iter().copied().collect::<Vec<_>>();
        let mut chosen = Chosen::default();
        // There is nothing to begin from yet.
        chosen.press(5, true, &known);
        assert_eq!(ids(&chosen), [5]);
        chosen.press(2, true, &known);
        assert_eq!(ids(&chosen), [2, 3, 5]);
        chosen.press(3, false, &known);
        assert_eq!(ids(&chosen), [2, 5]);
        // The last one was taken away, so it begins nothing.
        chosen.press(8, true, &known);
        assert_eq!(ids(&chosen), [2, 5, 8]);
    }

    #[test]
    fn all_are_deleted_in_one_way() {
        let right = |alone, all| Rights { alone, all, forward: true, copy: true };
        assert_eq!(erasure(&[right(true, true), right(true, true)]), Some((false, true)));
        assert_eq!(erasure(&[right(true, true), right(true, false)]), Some((false, false)));
        assert_eq!(erasure(&[right(false, true), right(true, true)]), Some((true, false)));
        assert_eq!(erasure(&[right(false, true), right(true, false)]), None);
        assert_eq!(erasure(&[right(false, false)]), None);
    }

    #[test]
    fn questions_count_messages() {
        assert_eq!(messages(1), "это сообщение");
        assert_eq!(messages(3), "3 сообщения");
        assert_eq!(messages(21), "21 сообщение");
    }
}
