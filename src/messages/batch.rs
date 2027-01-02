//! Several messages chosen at once, to forward, delete or copy them together.

use crate::kit::lang::{say, word};
use crate::{
    kit::anim,
    kit::boxes::Dialog,
    messages::forward::Parcel,
    kit::icons::icon,
    telegram::model::{self, Message},
    kit::{lang::t, theme::c},
    ui::{Row, Rustgram, RowContext, menu_item},
};
use gpui::{
    AnyElement, Bounds, Canvas, ClickEvent, Context, FontWeight, HitboxBehavior, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, Point, Stateful, Task, Window, canvas, div, point, prelude::*, px,
};
use std::{collections::BTreeSet, ops::RangeInclusive, rc::Rc, time::Duration};
use tdlib_rs::{enums::MessageProperties, functions};

/// Telegram forwards no more than this at once.
const MOST: usize = 100;
/// QApplication::startDragDistance
const DRAG: f32 = 10.;
/// DraggingScrollManager: how often the chat is scrolled under a drag that is
/// held at its edge, in milliseconds, and how far at most
const PULL_EVERY: u64 = 15;
const PULL_MOST: i32 = 37;

/// A drag that is held over or under the chat and scrolls it. It goes on for
/// as long as this lives.
pub struct Pull {
    at: Point<Pixels>,
    _task: Task<()>,
}

#[derive(Clone, Default)]
pub struct Chosen {
    /// In the order of the chat
    pub ids: BTreeSet<i64>,
    /// Where a click with Shift begins
    last: i64,
    /// The message over whose row the left button went down, the height of
    /// its bubble, how far below the top of the bubble the pointer was, and
    /// whether it was inside. The chat may be scrolled since.
    press: Option<(i64, f32, f32, bool)>,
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

/// What a drag over these rows takes or, with `false`, gives back: the first
/// and the last message, and whether the first one that it has come to was
/// not `chosen` yet.
fn swept(rows: &[Row], over: RangeInclusive<usize>, down: bool, chosen: &BTreeSet<i64>) -> Option<(i64, i64, bool)> {
    // Some may have gone since the rows were drawn.
    let ids: BTreeSet<i64> = rows.get(over)?.iter().flat_map(ids_of).collect();
    let first = if down { ids.first() } else { ids.last() };
    Some((*ids.first()?, *ids.last()?, !chosen.contains(first?)))
}

/// The messages that a row stands for, when they can be chosen.
fn ids_of(row: &Row) -> Vec<i64> {
    match row {
        Row::Message { message, album, .. } if may_choose(message) => {
            let mut ids: Vec<i64> = album.iter().map(|part| part.id).chain([message.id]).collect();
            ids.sort_unstable();
            ids.dedup();
            ids
        }
        _ => Vec::new(),
    }
}

/// The messages among the rows that can be chosen. Those that are `gone` are
/// only fading away, and the first rows of a `thread` may be from outside it.
fn known(rows: &[Row], gone: &[i64], thread: Option<i64>) -> Vec<i64> {
    let inside = |row: &&Row| {
        matches!(row, Row::Message { message, .. } if thread.is_none_or(|thread| message.thread == thread))
    };
    rows.iter().filter(inside).flat_map(ids_of).filter(|id| !gone.contains(id)).collect()
}

/// What "Select up to this message" adds: everything from the nearest chosen
/// message to `item`. Nothing when it is not offered: none is chosen, `item`
/// is chosen itself, the nearest one is not among the rows, or there would be
/// too many.
fn up_to(rows: &[Row], chosen: &BTreeSet<i64>, item: i64) -> Option<Vec<i64>> {
    let rows: Vec<Vec<i64>> = rows.iter().map(ids_of).collect();
    let to = *rows.iter().find(|ids| ids.contains(&item))?.first()?;
    let nearest = *chosen.iter().min_by_key(|id| (*id - to).abs())?;
    if nearest == to || !rows.iter().flatten().any(|id| *id == nearest) {
        return None;
    }
    let way = nearest.min(to)..=nearest.max(to);
    let count = rows.iter().flatten().filter(|id| way.contains(id)).count();
    // Telegram Desktop counts the nearest one twice on the way down.
    if count > (MOST + usize::from(nearest > to)).saturating_sub(chosen.len()) {
        return None;
    }
    // Pictures shown as one are chosen as one.
    let taken = rows.into_iter().filter(|ids| ids.iter().any(|id| way.contains(id)));
    let taken: Vec<i64> = taken.flatten().filter(|id| !chosen.contains(id)).collect();
    (chosen.len() + taken.len() <= MOST).then_some(taken)
}

/// DraggingScrollManager: how far the chat is scrolled at a time while a drag
/// is held at `pointer`, over or under the list.
fn pull(pointer: f32, top: f32, bottom: f32) -> f32 {
    let over = match pointer {
        y if y < top => y - top,
        y if y >= bottom => y - bottom + 1.,
        _ => return 0.,
    };
    ((over.abs() as i32 * 3 / 20 + 1).min(PULL_MOST) as f32).copysign(over)
}

/// What may be done with one message.
#[derive(Clone, Copy)]
pub struct Rights {
    alone: bool,
    all: bool,
    pub forward: bool,
    pub copy: bool,
    pub save: bool,
}

/// Whether to delete for everyone, and whether that is for the user to choose.
/// Nothing if the messages cannot be deleted in the same way.
fn erasure(rights: &[Rights]) -> Option<(bool, bool)> {
    let alone = rights.iter().all(|right| right.alone);
    let all = rights.iter().all(|right| right.all);
    (alone || all).then_some((!alone, alone && all))
}

/// The messages as text, with their authors when there are several.
pub fn transcript(messages: &[Message]) -> String {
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

/// Whether any of these messages may not be copied.
fn kept<'a>(protected: bool, mut messages: impl Iterator<Item = &'a Message>) -> bool {
    protected || messages.any(|message| message.kept)
}

/// HistoryInner::hasCopyRestriction: whether a message or its whole chat is
/// protected.
fn kept_in(chat: &model::Chat, id: i64) -> bool {
    kept(chat.protected, chat.messages.iter().filter(|message| message.id == id))
}

/// Whether the file of a message may not be saved: of one that is protected, and
/// of one that disappears. The words under the latter may be copied.
pub fn file_kept(protected: bool, message: &Message) -> bool {
    protected || message.kept || message.vanishes
}

/// HistoryItem::canBeSelected: not what only tells of an event, and not what
/// Telegram does not have yet.
pub fn may_choose(message: &Message) -> bool {
    message.service.is_none() && message.way == model::Way::Sent
}

impl Chosen {
    /// HistoryInner::itemRemoved: what is deleted is not chosen any more.
    /// Whether the left button is held in the bubble where it went down
    pub fn held_inside(&self) -> bool {
        self.press.is_some_and(|(.., inside)| inside)
    }

    fn forget(&mut self, gone: &[i64]) {
        self.ids.retain(|id| !gone.contains(id));
        if gone.contains(&self.last) {
            self.last = 0;
        }
    }

    /// Adds or removes a message with the rest of its `group`; with Shift,
    /// adds everything on the way to it.
    fn press(&mut self, id: i64, group: &[i64], shift: bool, known: &[i64]) {
        let range = self.last.min(id)..=self.last.max(id);
        if shift && self.ids.contains(&self.last) && known.contains(&self.last) {
            self.ids.extend(known.iter().filter(|id| range.contains(id)));
        } else if group.iter().all(|id| self.ids.contains(id)) {
            self.ids.retain(|id| !group.contains(id));
            self.last = id;
            return;
        }
        self.ids.extend(group);
        self.last = id;
    }
}

impl Rustgram {
    /// What was chosen in the chat or in its shared media is passed on or gone.
    pub fn chosen_done(&mut self) {
        self.chosen = Default::default();
        if let Some(profile) = &mut self.profile {
            profile.media.chosen.clear();
        }
    }

    /// HistoryInner::hasSelectRestriction: what may not be passed on is not
    /// chosen either, but by those who may delete it.
    pub fn may_select(&self) -> bool {
        let chat = self.selected.and_then(|id| self.chat(id));
        chat.is_some_and(|chat| !chat.protected || chat.kind != model::ChatKind::Private && chat.power.erase)
    }

    /// The chat does not let its messages be passed on any more, or does again.
    pub fn on_protected(&mut self, id: i64, protected: bool, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat_mut(id) {
            chat.protected = protected;
        }
        if !protected {
            self.ask_kept(id, cx);
        } else if self.selected == Some(id) {
            // An open menu still offers to copy.
            self.menu = None;
            cx.notify();
        }
        if self.selected == Some(id) && !self.may_select() {
            self.chosen_cancel(cx);
            self.chosen = Default::default();
        }
    }

    /// Telegram says of a message in a protected chat that it is protected
    /// too. Once the chat is not, it has to be asked which of them still are.
    fn ask_kept(&mut self, chat: i64, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let messages = self.chat(chat).into_iter().flat_map(|chat| &chat.messages);
        let ids: Vec<i64> = messages.filter(|message| message.kept).map(|message| message.id).collect();
        cx.spawn(async move |this, cx| {
            for ids in ids.chunks(MOST) {
                let found = functions::get_messages(chat, ids.to_vec(), client).await;
                let Ok(tdlib_rs::enums::Messages::Messages(found)) = found else { continue };
                let _ = this.update(cx, |this, cx| {
                    let Some(chat) = this.chat_mut(chat) else { return };
                    for found in found.messages.iter().flatten() {
                        if let Some(message) = chat.messages.iter_mut().find(|message| message.id == found.id) {
                            message.kept = crate::telegram::td::is_kept(found);
                        }
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Whether the messages from the nearest chosen one to this are offered.
    pub fn may_choose_up_to(&self, id: i64) -> bool {
        self.chosen_way(id).is_some()
    }

    pub fn choose_up_to(&mut self, id: i64, cx: &mut Context<Self>) {
        // The menu may have been open for long.
        if let Some(taken) = self.chosen_way(id) {
            self.chosen.ids.extend(taken);
            self.chosen.last = id;
            self.selecting.borrow_mut().clear();
        }
        cx.notify();
    }

    /// The messages of the open chat that can be chosen, in its order.
    /// Other parts of it may be known from before a jump: those are not
    /// among the rows, and nobody chooses what they do not see.
    fn chosen_known(&self) -> Vec<i64> {
        if !self.may_select() {
            return Vec::new();
        }
        let gone: Vec<i64> = self.leaving.iter().map(|(message, _)| message.id).collect();
        known(&self.rows, &gone, self.thread.as_ref().map(|thread| thread.root))
    }

    /// What "Select up to this message" adds, if it is offered.
    fn chosen_way(&self, id: i64) -> Option<Vec<i64>> {
        let known = self.chosen_known();
        let way = up_to(&self.rows, &self.chosen.ids, id).filter(|_| known.contains(&id))?;
        Some(way.into_iter().filter(|id| known.contains(id)).collect())
    }

    /// Pictures shown as one are chosen as one: changeSelectionAsGroup.
    pub fn choose_message(&mut self, id: i64, shift: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return };
        let whole = crate::media::album::members(&chat.messages, id);
        self.choose_these(id, whole.into_iter().map(|part| part.id).collect(), shift, cx)
    }

    /// One picture of an album alone: changeSelection
    pub fn choose_part(&mut self, id: i64, cx: &mut Context<Self>) {
        self.choose_these(id, vec![id], false, cx)
    }

    /// The picture of an album under the pointer: PointState::GroupPart
    pub fn part_at(&self, at: Point<Pixels>) -> Option<i64> {
        self.bar.shown.parts.borrow().iter().find(|(_, place)| place.contains(&at)).map(|(id, _)| *id)
    }

    fn choose_these(&mut self, id: i64, mut group: Vec<i64>, shift: bool, cx: &mut Context<Self>) {
        // The drag that has just ended has chosen already.
        if std::mem::take(&mut self.chosen.dragged) {
            return;
        }
        let known = self.chosen_known();
        if !known.contains(&id) {
            return;
        }
        group.retain(|id| known.contains(id));
        let mut chosen = self.chosen.clone();
        chosen.press(id, &group, shift, &known);
        if chosen.ids.len() > MOST {
            self.notify_user(say("own_you_can_choose_up", &[("MOST", &MOST)]), cx);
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
        let touched = self.chosen_touched(at).filter(|_| self.may_select());
        self.chosen.press = touched.and_then(|((row, bubble, y), inside)| match self.rows.get(row) {
            Some(Row::Message { message, .. }) => Some((message.id, bubble.1 - bubble.0, y - bubble.0, inside)),
            _ => None,
        });
    }

    /// The pointer moves with the button down: from one message to another
    /// it takes the messages on its way, or gives them back when the first
    /// of them was chosen. Over or under the chat it scrolls it.
    fn chosen_drag(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        // The button went down on the wave of a voice message or on the ring of
        // a round one, which takes the drag for itself.
        if self.playing.borrow().as_ref().is_some_and(|player| player.seeking.is_some()) {
            self.chosen.press = None;
        }
        let Some((pressed, height, began, began_inside)) = self.chosen.press else { return };
        let from = self.rows.iter().position(|row| matches!(row, Row::Message { message, .. } if message.id == pressed));
        // The button went down on the bar that scrolls the chat, or the
        // message under it is gone: HistoryInner::mouseActionCancel.
        let Some(from) = from.filter(|_| !self.list.is_scrollbar_dragging()) else {
            self.chosen_cancel(cx);
            return;
        };
        // HistoryWidget::clampMousePosition: only what is seen is touched.
        let view = self.list.viewport_bounds();
        let inside = point(at.x, at.y.min(view.bottom() - px(1.)).max(view.top()));
        let over = self.chosen_touched(inside).and_then(|((to, edges, y), still_inside)| {
            // In its own row the pointer has moved as far as in the message.
            let up = if to == from { edges.0 } else { 0. };
            let to = (to, (edges.0 - up, edges.1 - up), y - up);
            let down = from <= to.0;
            let from = (from, (0., height), began);
            Some((swept_rows(from, to, began_inside, still_inside && to.0 == from.0)?, down))
        });
        let selects = over.is_some() || self.selecting.borrow().is_held();
        let swept = over.and_then(|(rows, down)| swept(&self.rows, rows, down, &self.chosen.ids));
        if swept != self.chosen.swept {
            if swept.is_some() {
                // It is messages that are chosen now, not their text.
                self.selecting.borrow_mut().clear();
            }
            self.chosen.swept = swept;
            cx.notify();
        }
        self.pull_chat(at, selects, cx);
    }

    /// Scrolls the chat for as long as a drag that `selects` is held over or
    /// under it: DraggingScrollManager::checkDeltaScroll.
    fn pull_chat(&mut self, at: Point<Pixels>, selects: bool, cx: &mut Context<Self>) {
        let shown = &mut self.bar.shown;
        let view = self.list.viewport_bounds();
        let by = pull(at.y.as_f32(), view.top().as_f32(), view.bottom().as_f32());
        if !selects || by == 0. {
            shown.pull = None;
        } else if let Some(pull) = &mut shown.pull {
            pull.at = at;
        } else {
            let task = cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(Duration::from_millis(PULL_EVERY)).await;
                    if !this.update(cx, |this, cx| this.pulled(cx)).unwrap_or(false) {
                        break;
                    }
                }
            });
            shown.pull = Some(Pull { at, _task: task });
        }
    }

    /// The chat goes a step on under the drag that is held at its edge.
    /// Returns whether the drag still is.
    fn pulled(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(at) = self.bar.shown.pull.as_ref().map(|pull| pull.at) else { return false };
        // Other messages are under the pointer since the last step.
        self.chosen_drag(at, cx);
        if self.bar.shown.pull.is_none() || self.chosen.press.is_none() {
            self.bar.shown.pull = None;
            return false;
        }
        let view = self.list.viewport_bounds();
        let by = pull(at.y.as_f32(), view.top().as_f32(), view.bottom().as_f32());
        let was = self.list.scroll_px_offset_for_scrollbar();
        self.list.set_offset_from_scrollbar(point(was.x, was.y - px(by)));
        // At the end of the chat nothing moves and nothing is drawn.
        if self.list.scroll_px_offset_for_scrollbar() != was {
            let end = self.bar.shown.spots.borrow().keys().next_back().map_or(0, |last| last + 1);
            self.on_scroll(end, cx);
            cx.notify();
        }
        true
    }

    /// HistoryInner::mouseActionCancel: the drag counts for nothing, for its
    /// message is gone or the window has lost it.
    pub fn chosen_cancel(&mut self, cx: &mut Context<Self>) {
        self.chosen.press = None;
        self.bar.shown.pull = None;
        if self.chosen.swept.take().is_some() {
            cx.notify();
        }
    }
    /// The button is up again: what the drag has taken is chosen.
    fn chosen_release(&mut self, cx: &mut Context<Self>) {
        crate::app::carry_out::forget();
        self.chosen.press = None;
        self.bar.shown.pull = None;
        if self.chosen.swept.is_none() {
            return;
        }
        let taken = self.chosen_drawn();
        self.chosen.swept = None;
        match taken {
            Some(ids) if ids.len() > MOST => {
                self.notify_user(say("own_you_can_choose_up", &[("MOST", &MOST)]), cx);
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
                        if phase.capture() {
                            // Another click has begun, wherever it is.
                            crate::app::carry_out::forget();
                            let _ = view.update(cx, |this, _| this.chosen.dragged = false);
                        }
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

    pub fn unchoose_deleted(&mut self, chat: i64, ids: &[i64]) {
        if self.selected == Some(chat) {
            self.chosen.forget(ids);
        }
    }

    /// Whether a message of the open chat may not be copied.
    pub fn is_kept(&self, id: i64) -> bool {
        self.selected.is_some_and(|chat| self.is_kept_in(chat, id))
    }

    /// The same for a message of any chat
    pub fn is_kept_in(&self, chat: i64, id: i64) -> bool {
        self.chat(chat).is_some_and(|chat| kept_in(chat, id))
    }

    /// Whether the file of a message may not be saved. It may be known only
    /// from the shared media.
    pub fn is_file_kept(&self, chat: i64, id: i64) -> bool {
        let shared = self.profile.as_ref().filter(|profile| profile.peer == chat);
        let shared = shared.is_some_and(|profile| profile.shared.iter().any(|m| m.id == id && file_kept(false, m)));
        let loaded = |chat: &model::Chat| chat.messages.iter().any(|m| m.id == id && file_kept(false, m));
        shared || self.chat(chat).is_some_and(|chat| chat.protected || loaded(chat))
    }

    /// Copies code that was clicked in a message, by its chat and number.
    pub fn copy_code(&mut self, key: (i64, i64), code: String, cx: &mut Context<Self>) {
        self.story_pressed(key);
        if self.is_kept_in(key.0, key.1) {
            return self.tell_kept(cx);
        }
        self.copy_text(code, cx);
    }

    /// Whether the chosen messages may be copied and passed on: one that is
    /// protected is enough for none, as in hasCopyRestrictionForSelected and
    /// in SelectedState::canForwardCount.
    pub fn may_share_chosen(&self) -> bool {
        let chat = self.selected.and_then(|id| self.chat(id));
        let chosen = |message: &&Message| self.chosen.ids.contains(&message.id);
        chat.is_none_or(|chat| !kept(chat.protected, chat.messages.iter().filter(chosen)))
    }

    /// HistoryInner::showCopyRestriction
    pub fn tell_kept(&mut self, cx: &mut Context<Self>) {
        let kind = self.selected.and_then(|id| self.chat(id)).map(|chat| chat.kind);
        let words = match kind {
            Some(model::ChatKind::Channel) => t("lng_error_nocopy_channel"),
            Some(model::ChatKind::Group) => t("lng_error_nocopy_group"),
            _ => t("lng_error_nocopy_user"),
        };
        self.notify_user(words.into(), cx);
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
        let messages = self.chosen_messages();
        if messages.is_empty() {
            self.chosen = Chosen::default();
            cx.notify();
            return;
        }
        self.rights_of(messages, window, cx, |this, chat, messages, rights, window, cx| {
            // The user may have changed the choice.
            if messages.iter().all(|message| this.chosen.ids.contains(&message.id)) {
                then(this, chat, messages, rights, window, cx);
            }
        });
    }

    /// The same for some messages of the open chat.
    pub fn rights_of(
        &mut self,
        messages: Vec<Message>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, i64, Vec<Message>, Vec<Rights>, &mut Window, &mut Context<Self>)
        + 'static,
    ) {
        let Some(chat) = self.selected else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let own = self.can_write();
            let forward = self.chat(chat).is_some_and(|chat| chat.secret.is_none());
            let rights = Rights { alone: own, all: own, forward, copy: true, save: forward };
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
                        save: found.can_be_saved,
                    },
                    Err(_) => Rights { alone: false, all: false, forward: false, copy: false, save: false },
                });
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // The user may have gone elsewhere.
                if this.selected == Some(chat) {
                    then(this, chat, messages, rights, window, cx);
                }
            });
        })
        .detach();
    }

    fn forward_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_rights(window, cx, |this, from, messages, rights, window, cx| {
            if rights.iter().any(|right| !right.forward) {
                this.notify_user(t("own_some_of_the_chosen").into(), cx);
                return;
            }
            let may_hide = rights.iter().all(|right| right.copy);
            let parcel = Parcel { from, messages, nameless: false, may_hide, at: None };
            this.ask_forward(parcel, window, cx);
        });
    }

    pub fn delete_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_rights(window, cx, |this, chat, messages, rights, window, cx| {
            let Some((revoke, choice)) = erasure(&rights) else {
                this.notify_user(t("own_some_of_the_chosen_messages").into(), cx);
                return;
            };
            let messages: Vec<i64> = messages.iter().map(|message| message.id).collect();
            this.dust_look(messages.clone());
            this.ask(Dialog::Delete { chat, messages, revoke, choice }, window, cx);
        });
    }

    pub fn copy_chosen(&mut self, cx: &mut Context<Self>) {
        if !self.may_share_chosen() {
            return self.tell_kept(cx);
        }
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
        // While the bar leaves nothing is chosen, and it keeps what it had.
        let share = match self.chosen.ids.is_empty() {
            true => self.bar.shown.shares.get(),
            false => self.may_share_chosen(),
        };
        self.bar.shown.shares.set(share);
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
                .children(share.then(|| {
                    button("forward-chosen", t("own_forward_2"))
                        .on_click(cx.listener(|this, _, window, cx| this.forward_chosen(window, cx)))
                }))
                .child(button("delete-chosen", t("own_delete_2")).on_click(
                    cx.listener(|this, _, window, cx| this.delete_chosen(window, cx)),
                ))
                .children(share.then(|| {
                    small("copy-chosen", "menu_copy")
                        .on_click(cx.listener(|this, _, _, cx| this.copy_chosen(cx)))
                }))
                .child(div().flex_1())
                .child(small("drop-chosen", "info_close").on_click(cx.listener(|this, _, _, cx| {
                    this.chosen = Chosen::default();
                    cx.notify();
                }))),
        )
    }
}

/// The menu of a message that is chosen is about all of them:
/// HistoryInner::showContextMenu while isUponSelected is 2.
pub fn chosen_menu(share: bool, scale: f32, cx: &mut Context<Rustgram>) -> Vec<Stateful<gpui::Div>> {
    type Act = fn(&mut Rustgram, &mut Window, &mut Context<Rustgram>);
    let entry = |id: &'static str, name: &'static str, words: &'static str, act: Act, cx: &mut Context<Rustgram>| {
        menu_item(id, name, words, scale).on_click(cx.listener(move |this, _, window, cx| {
            this.menu = None;
            act(this, window, cx);
            cx.notify();
        }))
    };
    let words = t("lng_context_copy_selected_items");
    let copy = entry("copy-all", "menu_copy", words, |this, _, cx| this.copy_chosen(cx), cx);
    let words = t("lng_context_forward_selected");
    let forward = entry("forward-all", "menu_forward", words, |this, window, cx| this.forward_chosen(window, cx), cx);
    let words = t("lng_context_delete_selected");
    let delete = entry("delete-all", "menu_delete", words, |this, window, cx| this.delete_chosen(window, cx), cx);
    let words = t("lng_context_clear_selection");
    let clear = entry("choose-none", "menu_select", words, |this, _, _| this.chosen = Chosen::default(), cx);
    let delete = delete.text_color(c("attentionButtonFg"));
    let shared = share.then_some([copy, forward]).into_iter().flatten();
    shared.chain([delete, clear]).collect()
}

/// Lies over a message while the user chooses, so that a click anywhere counts.
pub fn cover(message: &Message, row: &RowContext) -> Option<Stateful<gpui::Div>> {
    row.chosen.as_ref()?;
    let (id, view) = (message.id, row.view.clone());
    let (menu, message) = (view.clone(), message.clone());
    // One that is chosen goes to another chat with all the others.
    let pulled = row.chosen.clone().filter(|chosen| chosen.contains(&id));
    Some(
        div()
            .id(("choose", id as u64))
            .absolute()
            .inset_0()
            .block_mouse_except_scroll()
            .cursor_pointer()
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                let _ = menu.update(cx, |this, cx| {
                    let part = this.selected.zip(this.part_at(event.position));
                    let part = part.and_then(|(chat, id)| this.message_mut(chat, id).cloned());
                    this.open_menu(event.position, message.clone(), part, cx)
                });
            })
            .on_click(move |event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let shift = event.modifiers().shift;
                let _ = view.update(cx, |this, cx| match this.part_at(event.position()) {
                    Some(part) if !shift => this.choose_part(part, cx),
                    _ => this.choose_message(id, shift, cx),
                });
            })
            .when_some(pulled, |el, ids| crate::chats::carry::pulls(el, ids, row)),
    )
}

/// msgSelectionCheck: the round check mark at the right of a message while
/// messages are chosen. `choosing` tells how far the choosing has come in:
/// Message::draw moves the mark in from the edge and lets it appear with it.
/// The mark itself is drawn as RoundCheckbox draws its frames, in 160 ms: a
/// ring that fills towards its middle in the first three quarters of that
/// time, while the check comes out from the left. It is there, unseen, with
/// every message, so that the first one that is chosen fills its mark too.
/// `free` is what a wide chat leaves at the right of it.
pub fn check(id: i64, on: bool, choosing: f32, free: f32, scale: f32) -> AnyElement {
    // The circle of 20 lies 5 above the bubble, which is 2 above the row;
    // its outline of 2 goes 1 beyond it.
    let place = div()
        .absolute()
        .right(px(15. * choosing - 3. + free))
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
        1 => t("own_this_message").into(),
        n => format!("{n} {}", word(n as i32, "own_word_messages")),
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

    fn row(id: i64) -> Row {
        let message = Message { id, ..Message::default() };
        Row::Message { message, first: true, last: true, read: true, face: None, album: Vec::new() }
    }

    fn told(id: i64) -> Row {
        let message = Message { id, service: Some(0), ..Message::default() };
        Row::Message { message, first: true, last: true, read: true, face: None, album: Vec::new() }
    }

    fn album(ids: &[i64]) -> Row {
        let part = |id: &i64| Message { id: *id, ..Message::default() };
        let (album, message) = (ids.iter().map(part).collect(), part(&ids[0]));
        Row::Message { message, first: true, last: true, read: true, face: None, album }
    }

    #[test]
    fn a_drag_goes_on_while_the_rows_change() {
        let none = BTreeSet::new();
        let rows = [Row::Day("day".into()), row(10), told(11), row(12), album(&[13, 14])];
        assert_eq!(swept(&rows, 1..=4, true, &none), Some((10, 14, true)));
        // The first message on the way says whether they are taken or given back.
        assert_eq!(swept(&rows, 1..=4, true, &[10].into()), Some((10, 14, false)));
        assert_eq!(swept(&rows, 1..=4, false, &[10].into()), Some((10, 14, true)));
        // Messages were deleted since the rows were drawn: these are not there.
        assert_eq!(swept(&rows[..3], 1..=4, true, &none), None);
        assert_eq!(swept(&[], 0..=0, true, &none), None);
        // Only what cannot be chosen is under it.
        assert_eq!(swept(&rows, 2..=2, true, &none), None);
        assert_eq!(swept(&rows, 0..=0, true, &none), None);
    }

    #[test]
    fn only_what_is_shown_is_chosen() {
        let rows = [told(9), row(10), album(&[11, 12]), Row::Unread, row(20)];
        // 13 to 19 may be known, but the rows do not have them.
        assert_eq!(known(&rows, &[], None), [10, 11, 12, 20]);
        assert_eq!(known(&rows, &[10, 12], None), [11, 20]);
        // The post over its comments is not one of them.
        assert_eq!(known(&rows, &[], Some(7)), [0i64; 0]);
        // Shift does not begin at a message that is not among the rows.
        let mut chosen = Chosen { ids: [5].into(), last: 5, ..Default::default() };
        chosen.press(20, &[20], true, &known(&rows, &[], None));
        assert_eq!(chosen.ids, [5, 20].into());
    }

    #[test]
    fn one_protected_message_is_enough() {
        let usual = Message::default();
        let secret = Message { kept: true, ..Message::default() };
        assert!(!kept(false, [&usual, &usual].into_iter()));
        assert!(kept(false, [&usual, &secret].into_iter()));
        assert!(kept(true, [&usual].into_iter()));
    }

    #[test]
    fn a_protected_chat_keeps_its_messages() {
        let mut chat = model::Chat::new(1, model::ChatKind::Group, "chat");
        chat.messages = vec![Message { id: 1, ..Message::default() }, Message { id: 2, kept: true, ..Message::default() }];
        assert_eq!([1, 2].map(|id| kept_in(&chat, id)), [false, true]);
        assert_eq!([0, 1].map(|at| file_kept(false, &chat.messages[at])), [false, true]);
        // A photo with a timer is not saved either, but its words may be copied.
        let gone = Message { vanishes: true, ..Message::default() };
        assert!(file_kept(false, &gone) && !kept(false, [&gone].into_iter()));
        chat.protected = true;
        assert_eq!([1, 2].map(|id| kept_in(&chat, id)), [true, true]);
    }

    #[test]
    fn deleted_messages_are_not_chosen_any_more() {
        let mut chosen = Chosen { ids: [10, 12, 13].into(), last: 12, ..Default::default() };
        chosen.forget(&[12, 99]);
        assert_eq!(chosen.ids, [10, 13].into());
        // Shift no longer begins at the one that is gone.
        chosen.press(14, &[13, 14], true, &[10, 13, 14, 15]);
        assert_eq!(chosen.ids, [10, 13, 14].into());
        chosen.forget(&[10, 13, 14]);
        assert!(chosen.ids.is_empty());
    }

    #[test]
    fn everything_up_to_a_message_is_chosen() {
        let rows = [row(1), told(2), row(3), album(&[4, 5]), Row::Unread, row(6), row(7)];
        // Down and up from the nearest chosen one.
        assert_eq!(up_to(&rows, &[1].into(), 6), Some(vec![3, 4, 5, 6]));
        assert_eq!(up_to(&rows, &[1, 7].into(), 3), Some(vec![3]));
        assert_eq!(up_to(&rows, &[7].into(), 3), Some(vec![3, 4, 5, 6]));
        // Pictures shown as one are all taken, whichever was clicked.
        assert_eq!(up_to(&rows, &[3].into(), 5), Some(vec![4, 5]));
        // None is chosen, or this one is, or the chosen one is not shown.
        assert_eq!(up_to(&rows, &BTreeSet::new(), 3), None);
        assert_eq!(up_to(&rows, &[3].into(), 3), None);
        assert_eq!(up_to(&rows, &[0].into(), 3), None);
        assert_eq!(up_to(&rows, &[1].into(), 2), None);
        // No more than Telegram forwards at once.
        let many: Vec<Row> = (1..=200).map(row).collect();
        assert_eq!(up_to(&many, &[1].into(), 99).map(|ids| ids.len()), Some(98));
        assert_eq!(up_to(&many, &[1].into(), 100), None);
        assert_eq!(up_to(&many, &[200].into(), 101).map(|ids| ids.len()), Some(99));
        assert_eq!(up_to(&many, &[200].into(), 100), None);
    }

    #[test]
    fn a_drag_at_the_edge_scrolls_faster_farther_out() {
        let by = |y: f32| pull(y, 100., 500.);
        assert_eq!([by(100.), by(300.), by(499.)], [0., 0., 0.]);
        assert_eq!([by(500.), by(539.), by(99.), by(60.)], [1., 7., -1., -7.]);
        assert_eq!([by(2000.), by(-2000.)], [37., -37.]);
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
        chosen.press(5, &[5], true, &known);
        assert_eq!(ids(&chosen), [5]);
        chosen.press(2, &[2], true, &known);
        assert_eq!(ids(&chosen), [2, 3, 5]);
        chosen.press(3, &[3], false, &known);
        assert_eq!(ids(&chosen), [2, 5]);
        // The last one was taken away, so it begins nothing.
        chosen.press(8, &[8], true, &known);
        assert_eq!(ids(&chosen), [2, 5, 8]);
        // One picture of an album, then the whole of it, then nothing of it
        chosen.press(3, &[3], false, &known);
        chosen.press(3, &[1, 2, 3], false, &known);
        assert_eq!(ids(&chosen), [1, 2, 3, 5, 8]);
        chosen.press(3, &[1, 2, 3], false, &known);
        assert_eq!(ids(&chosen), [5, 8]);
    }

    #[test]
    fn all_are_deleted_in_one_way() {
        let right = |alone, all| Rights { alone, all, forward: true, copy: true, save: true };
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
