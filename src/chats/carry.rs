//! What the mouse carries over the list: chats to a folder, a folder to its
//! place among the others, and files and messages to a chat.

use crate::kit::lang::t;
use crate::{
    app::carry_out::{self, Load},
    chats::{
        moving::{Shift, give_way},
        rows::photo_of,
    },
    kit::anim,
    kit::theme::c,
    media::attach::Source,
    messages::{batch::transcript, forward::Parcel},
    telegram::model::{ALL, Folder, MediaKind, Message},
    ui::{RowContext, Rustgram, badge},
};
use gpui::{
    AnyElement, Bounds, Canvas, Context, CursorStyle, Div, DragMoveEvent, Empty, ExternalPaths, MouseButton,
    MouseDownEvent, MouseUpEvent, Pixels, PlatformInput, Point, Stateful, Task, Window, anchored, canvas, deferred, div, point, prelude::*, px,
};
use std::{cell::RefCell, collections::{BTreeSet, HashMap}, rc::Rc, time::Duration};
use tdlib_rs::functions;

/// kStartDragToFilterThresholdX, and kStartDragToFilterThresholdY for a pinned
/// chat, which changes places with the others before
const START: (f32, f32) = (30., 75.);
/// The search field among the spots of the folders: a chat that is dropped
/// there is searched in.
const FIELD: i32 = i32::MIN;
/// startDragDistance: so far a folder is pulled before it moves
const LIFT: f32 = 10.;
/// ChoosePeerByDragTimeout: files rest so long over a chat before it opens
const REST: Duration = Duration::from_millis(1000);

/// A folder that was pressed and may be moved among the others
struct Lifted {
    id: i32,
    /// The folders stand in a row and not in a column.
    across: bool,
    /// Where the pointer is, and where it holds the folder in its place
    mouse: f32,
    held: f32,
    /// The folders that it can change places with, and how large they are.
    /// There are none until it moves.
    order: Vec<(i64, f32)>,
}

/// Messages on their way out of the open chat: setMimeForwardIds
pub struct Pulled(Rc<BTreeSet<i64>>);

/// Lets the mouse pull `ids` by an element of a message: HistoryInner::prepareDrag.
pub fn pulls(el: Stateful<Div>, ids: Rc<BTreeSet<i64>>, row: &RowContext) -> Stateful<Div> {
    let (view, held) = (row.view.clone(), row.view.clone());
    el.on_mouse_up(MouseButton::Left, move |event, window, cx| {
        // startDragDistance: for GPUI two pixels are a drag already, and a click
        // that has slid so far would do nothing.
        let from = held.update(cx, |this, _| this.chat_list.carry.from.take()).ok().flatten();
        if cx.has_active_drag() && from.is_some_and(|from| (event.position - from).magnitude() < LIFT.into()) {
            let &MouseUpEvent { button, position, modifiers, .. } = event;
            window.defer(cx, move |window, cx| {
                let down = MouseDownEvent { button, position, modifiers, click_count: 1, first_mouse: false };
                window.dispatch_event(PlatformInput::MouseDown(down), cx);
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, modifiers, click_count: 1 }), cx);
            });
        }
    })
    .on_drag(Pulled(ids), move |pulled, _, window, cx| {
        let from = window.mouse_position();
        let free = view.update(cx, |this, cx| this.pull_begins(&pulled.0, from, cx)).unwrap_or(false);
        window.defer(cx, move |window, cx| {
            match free {
                true => cx.set_active_drag_cursor_style(CursorStyle::OperationNotAllowed, window),
                false => cx.stop_active_drag(window),
            };
        });
        // Telegram Desktop gives such a drag no picture.
        cx.new(|_| Empty)
    })
}

#[derive(Default)]
pub struct Carry {
    /// The chat that was pressed, and where
    press: Option<(i64, Point<Pixels>)>,
    /// The chats on their way, the pressed one first, and where the pointer is
    chats: Option<(Vec<i64>, Point<Pixels>)>,
    folder: Option<Lifted>,
    shifts: HashMap<i32, Shift>,
    /// Where the last frame had the folders
    spots: Rc<RefCell<HashMap<i32, Bounds<Pixels>>>>,
    /// The chat that files rest over, where, and what opens it
    over: Option<(i64, Point<Pixels>, Task<()>)>,
    /// Messages are held over the list: `_dragInScroll`
    offered: bool,
    /// Where the drag of them has begun
    from: Option<Point<Pixels>>,
}

/// Whether a pressed chat has gone far enough to be carried away
fn leaves(by: Point<Pixels>, pinned: bool, chosen: bool) -> bool {
    let (dx, dy) = (by.x.as_f32().abs(), by.y.as_f32().abs());
    if chosen {
        // Up and down it chooses the chats on its way.
        return dx >= START.0 && dx > dy;
    }
    dx >= START.0 || dy >= if pinned { START.1 } else { START.0 }
}

/// The folders with those of `group` in its order, at the places that they have
fn arranged(folders: &[i32], group: &[i32]) -> Vec<i32> {
    let mut next = group.iter().copied();
    let place = |id: &i32| if group.contains(id) { next.next().unwrap_or(*id) } else { *id };
    folders.iter().map(place).collect()
}

impl Rustgram {
    /// The left button goes down on the row of a chat.
    pub fn carry_press(&mut self, id: i64, at: Point<Pixels>) {
        self.chat_list.carry.press = Some((id, at));
    }

    /// It goes down on a folder.
    pub fn folder_press(&mut self, id: i32, across: bool, at: Point<Pixels>) {
        let mouse = if across { at.x } else { at.y }.as_f32();
        // The place of all chats is for Premium to change.
        // ponytail: it stays for Premium too, until the account is asked.
        if id != ALL {
            self.chat_list.carry.folder = Some(Lifted { id, across, mouse, held: mouse, order: Vec::new() });
        }
    }

    /// Any button goes down, or Esc: nothing is carried any more.
    pub fn carry_forget(&mut self) -> bool {
        let carry = &mut self.chat_list.carry;
        carry.press = None;
        let folder = carry.folder.take().is_some_and(|folder| !folder.order.is_empty());
        carry.chats.take().is_some() || folder
    }

    /// The pointer moves, and `held` tells whether the button is still down.
    pub fn carry_move(&mut self, at: Point<Pixels>, held: bool, window: &mut Window, cx: &mut Context<Self>) {
        let carry = &self.chat_list.carry;
        if carry.press.is_none() && carry.chats.is_none() && carry.folder.is_none() {
            return;
        }
        if !held {
            return self.carry_release(window, cx);
        }
        self.folder_lift(at, cx);
        if let Some((_, mouse)) = &mut self.chat_list.carry.chats {
            *mouse = at;
            return cx.notify();
        }
        let Some((id, from)) = self.chat_list.carry.press else { return };
        let choosing = self.choosing();
        // While chats are chosen, only those of them go along.
        if choosing && !self.chat_list.choice.holds(id) {
            return;
        }
        let pinned = self.chat(id).and_then(|chat| chat.lists.get(&self.folder)).is_some_and(|(_, pinned)| *pinned);
        let busy = self.chat_list.moving.dragging() || self.chat_list.choice.sweeps();
        if busy || !leaves(at - from, pinned, choosing) {
            return;
        }
        let mut ids: Vec<i64> = self.choice_chats().iter().map(|chat| chat.id).filter(|other| *other != id).collect();
        ids.insert(0, id);
        self.pins_forget();
        self.choice_forget();
        (self.chat_list.hold, self.chat_list.spent) = (None, true);
        let carry = &mut self.chat_list.carry;
        (carry.press, carry.chats) = (None, Some((ids, at)));
        cx.notify();
    }

    /// The folder that the carried chats would go into, or that they would
    /// leave when they are held over all chats: SetupFilterDragAndDrop.
    fn carry_target(&self) -> Option<(i32, bool)> {
        let (ids, at) = self.chat_list.carry.chats.as_ref()?;
        let spots = self.chat_list.carry.spots.borrow();
        let there = |id: i32| self.folders.iter().any(|folder| folder.id == id);
        let id = *spots.iter().find(|(id, spot)| spot.contains(at) && there(**id))?.0;
        let (folder, add) = if id == ALL { (self.folder, false) } else { (id, true) };
        let changes = |id: &i64| self.chat(*id).is_some_and(|chat| chat.lists.contains_key(&folder) != add);
        (folder > ALL && ids.iter().any(changes)).then_some((folder, add))
    }

    /// The folder that looks chosen: the open one, or the one that waits for
    /// what is carried
    pub fn folder_lit(&self) -> i32 {
        self.carry_target().map_or(self.folder, |(folder, _)| folder)
    }

    /// The chat that is held over the search field
    pub fn carry_sought(&self) -> Option<i64> {
        let (ids, at) = self.chat_list.carry.chats.as_ref()?;
        let over = self.chat_list.carry.spots.borrow().get(&FIELD).is_some_and(|spot| spot.contains(at));
        ids.first().copied().filter(|_| over && ids.len() == 1)
    }

    pub fn carry_release(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_drop(cx);
        let (target, sought) = (self.carry_target(), self.carry_sought());
        let carry = &mut self.chat_list.carry;
        carry.press = None;
        let Some((ids, _)) = carry.chats.take() else { return };
        if let Some(chat) = sought {
            self.choice_clear(cx);
            self.search_in_chat(chat, window, cx);
        } else if let Some((folder, add)) = target {
            self.choice_clear(cx);
            self.put_in_folder(ids, folder, add, cx);
        }
        cx.notify();
    }

    /// The photo that goes with the pointer: the pixmap of performDrag
    pub fn carried(&self, scale: f32) -> Option<AnyElement> {
        let (ids, at) = self.chat_list.carry.chats.as_ref()?;
        let photo = photo_of(self.chat(ids[0])?, self.me, 46., scale);
        let count = (ids.len() > 1).then(|| badge(ids.len().to_string(), c("dialogsUnreadBg"), c("dialogsUnreadFg"), 19.));
        let picture = div()
            .relative()
            .size(px(62.))
            .p(px(8.))
            .child(div().opacity(0.7).child(photo))
            .children(count.map(|count| count.px(px(5.)).absolute().right(px(8.)).bottom(px(8.))));
        Some(deferred(anchored().position(*at + point(px(4.), px(4.))).child(picture)).with_priority(3).into_any_element())
    }

    // The folders

    /// The folders in the order that they have while one is moved
    pub fn folders_now(&self) -> Vec<&Folder> {
        let ids: Vec<i32> = self.folders.iter().map(|folder| folder.id).collect();
        let lifted = self.chat_list.carry.folder.as_ref();
        let group: Vec<i32> = lifted.iter().flat_map(|lifted| &lifted.order).map(|(id, _)| *id as i32).collect();
        let find = |id: i32| self.folders.iter().find(|folder| folder.id == id);
        arranged(&ids, &group).into_iter().filter_map(find).collect()
    }

    /// Notes where the search field is.
    pub fn carry_field(&self) -> Canvas<()> {
        self.carry_spot(FIELD)
    }

    fn carry_spot(&self, id: i32) -> Canvas<()> {
        let spots = self.chat_list.carry.spots.clone();
        let note = canvas(
            move |spot, _, _| {
                spots.borrow_mut().insert(id, spot);
            },
            |_, _, _, _| {},
        );
        note.absolute().inset_0()
    }

    /// The button of a folder at the place where it is on its way, with its
    /// spot noted for what is carried there
    pub fn folder_place(&self, id: i32, across: bool, button: Stateful<Div>, cx: &mut Context<Self>) -> AnyElement {
        let button = button.child(self.carry_spot(id)).on_mouse_down(
            gpui::MouseButton::Left,
            cx.listener(move |this, event: &gpui::MouseDownEvent, _, _| this.folder_press(id, across, event.position)),
        );
        let lifted = self.chat_list.carry.folder.as_ref();
        let lifted = lifted.filter(|lifted| lifted.id == id && !lifted.order.is_empty());
        let by = match lifted {
            Some(lifted) => lifted.mouse - lifted.held,
            None => self.chat_list.carry.shifts.get(&id).map_or(0., Shift::now),
        };
        if lifted.is_none() && by == 0. {
            return button.into_any_element();
        }
        let button = if across { button.left(px(by)) } else { button.top(px(by)) };
        match lifted {
            // Over the others
            Some(_) => deferred(button).into_any_element(),
            None => button.into_any_element(),
        }
    }

    fn folder_lift(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let carry = &mut self.chat_list.carry;
        let Some(lifted) = &mut carry.folder else { return };
        lifted.mouse = if lifted.across { at.x } else { at.y }.as_f32();
        if lifted.order.is_empty() {
            if (lifted.mouse - lifted.held).abs() < LIFT {
                return;
            }
            // All chats divide the folders when they do not come first.
            let mut sides = self.folders.split(|folder| folder.id == ALL);
            let side = sides.find(|side| side.iter().any(|folder| folder.id == lifted.id));
            let spots = carry.spots.borrow();
            let size = |id: i32| {
                let size = spots.get(&id).map(|spot| spot.size).unwrap_or_default();
                if lifted.across { size.width } else { size.height }.as_f32()
            };
            lifted.order = side.into_iter().flatten().map(|folder| (folder.id as i64, size(folder.id))).collect();
            // It is no click.
            self.chat_list.spent = true;
        }
        let mut by = lifted.mouse - lifted.held;
        for (id, from) in give_way(&mut lifted.order, lifted.id as i64, &mut by) {
            let id = id as i32;
            let from = from + carry.shifts.get(&id).map_or(0., Shift::now);
            carry.shifts.insert(id, Shift::begin(from));
        }
        lifted.held = lifted.mouse - by;
        cx.notify();
    }

    /// FiltersMenu::applyReorder
    fn folder_drop(&mut self, cx: &mut Context<Self>) {
        let order: Vec<i32> = self.folders_now().iter().map(|folder| folder.id).collect();
        let Some(lifted) = self.chat_list.carry.folder.take().filter(|lifted| !lifted.order.is_empty()) else { return };
        self.chat_list.carry.shifts.insert(lifted.id, Shift::begin(lifted.mouse - lifted.held));
        cx.notify();
        if self.folders.iter().map(|folder| folder.id).eq(order.iter().copied()) {
            return;
        }
        self.folders.sort_by_key(|folder| order.iter().position(|id| *id == folder.id));
        let Some(client) = self.client() else { return };
        let main = order.iter().position(|id| *id == ALL).unwrap_or(0);
        let order = order.into_iter().filter(|id| *id != ALL).collect();
        let request = functions::reorder_chat_folders(order, main as i32, client);
        self.attempt(t("own_could_not_move_the"), cx, request);
    }

    /// Goes on with the folders that make way. Called with every frame.
    pub fn carry_step(&mut self) -> bool {
        let carry = &mut self.chat_list.carry;
        carry.shifts.retain(|_, shift| shift.now() != 0.);
        !carry.shifts.is_empty()
    }

    // Messages

    /// Whether messages of the open chat may be pulled out of it. A drag that
    /// begins beside the bubble of a chosen message goes on to choose.
    fn pull_begins(&mut self, ids: &BTreeSet<i64>, from: Point<Pixels>, cx: &mut Context<Self>) -> bool {
        if ids.iter().any(|id| self.is_kept(*id)) || !self.chosen.held_inside() {
            return false;
        }
        (self.chat_list.carry.offered, self.chat_list.carry.from) = (false, Some(from));
        self.selecting.borrow_mut().clear();
        self.chosen_cancel(cx);
        true
    }

    /// Notes whether messages are held over the list of the chats.
    pub fn watches_messages(&self, list: Div, cx: &mut Context<Self>) -> Div {
        list.on_drag_move(cx.listener(|this, event: &DragMoveEvent<Pulled>, window, cx| {
            let over = event.bounds.contains(&event.event.position);
            if over != this.chat_list.carry.offered {
                this.chat_list.carry.offered = over;
                cx.set_active_drag_cursor_style(CursorStyle::OperationNotAllowed, window);
                cx.notify();
            }
        }))
    }

    /// The messages are pulled out of the window: other programs get their files
    /// or, if one of them has none, their words.
    pub fn messages_leave(&mut self, event: &DragMoveEvent<Pulled>, window: &mut Window, cx: &mut Context<Self>) {
        if Bounds::new(Point::default(), window.viewport_size()).contains(&event.event.position) {
            return;
        }
        let ids = event.drag(cx).0.clone();
        self.chat_list.carry.offered = false;
        window.defer(cx, |window, cx| _ = cx.stop_active_drag(window));
        let Some(from) = self.selected.and_then(|id| self.chat(id)) else { return };
        // Of what is protected or disappears not even the words go out.
        if ids.iter().any(|id| self.is_file_kept(from.id, *id)) {
            return;
        }
        let messages = from.messages.iter().filter(|one| ids.contains(&one.id)).cloned().collect();
        // By the time of the answer the button may be up, or down for something else.
        let gesture = carry_out::gesture();
        self.rights_of(messages, window, cx, move |this, chat, messages, rights, window, _| {
            let files = messages.iter().zip(&rights).map(|(message, rights)| {
                this.file_outside(message).filter(|_| rights.save)
            });
            let files = files.collect::<Option<Vec<_>>>().filter(|files| !files.is_empty());
            let words = || Some(transcript(&messages)).filter(|words| !words.is_empty() && rights.iter().all(|right| right.copy));
            if let Some(load) = files.map(Load::Files).or_else(|| words().map(Load::Words)) {
                carry_out::begin(window, load, carry_out::From { account: this.number, chat, ids }, gesture);
            }
        });
    }

    /// The file of a message for other programs. What is under a spoiler stays here.
    fn file_outside(&self, message: &Message) -> Option<std::path::PathBuf> {
        let media = message.media.as_ref();
        let stays = media.is_some_and(|media| media.veiled || media.kind == MediaKind::Sticker);
        self.message_file(message).or_else(|| self.picture_file(message)).filter(|_| !stays)
    }

    /// The selected words are pulled out of their message.
    pub fn words_leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chosen_cancel(cx);
        // The words may be of another chat than the open one.
        let (chat, message) = self.selecting.borrow().key();
        let kept = self.is_file_kept(chat, message);
        if let Some(words) = self.selected_text().filter(|_| !kept) {
            carry_out::begin(window, Load::Words(words), Default::default(), carry_out::gesture());
        }
    }

    /// Messages can be dropped on the row of a chat or, with `topic`, of a
    /// topic in it.
    pub fn takes_messages(&self, id: i64, topic: i32, row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        row.drag_over::<Pulled>(|el, _, window, cx| {
            // The rows of the list are drawn anew while the mouse moves.
            window.defer(cx, |window, cx| {
                if cx.active_drag_cursor_style() != Some(CursorStyle::DragCopy) {
                    cx.set_active_drag_cursor_style(CursorStyle::DragCopy, window);
                }
            });
            el.bg(c("dialogsBgOver"))
        })
        .on_drop(cx.listener(move |this, pulled: &Pulled, window, cx| {
            cx.stop_propagation();
            this.drop_messages(&pulled.0, (id, topic), window, cx);
        }))
    }

    /// MainWidget::setForwardDraft
    fn drop_messages(&mut self, ids: &BTreeSet<i64>, to: (i64, i32), window: &mut Window, cx: &mut Context<Self>) {
        cx.notify();
        let Some(from) = self.selected.and_then(|id| self.chat(id)) else { return };
        let messages: Vec<Message> = from.messages.iter().filter(|one| ids.contains(&one.id)).cloned().collect();
        if messages.is_empty() {
            return;
        }
        self.rights_of(messages, window, cx, move |this, from, messages, rights, window, cx| {
            if rights.iter().any(|right| !right.forward) {
                return;
            }
            if !this.chat(to.0).is_some_and(|chat| this.is_target(chat)) || this.topic_shut(to.0, to.1) {
                return this.notify_user(t("lng_forward_cant").into(), cx);
            }
            let may_hide = rights.iter().all(|right| right.copy);
            this.ask_forward(Parcel { from, messages, nameless: false, may_hide, at: None }, window, cx);
            match to.1 {
                0 => this.passing_choose(to.0, window, cx),
                topic => this.passing_put(to.0, topic, window, cx),
            }
        });
    }

    /// Window::HistoryHider while messages are held over the list
    pub fn offered_hint(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        (self.chat_list.carry.offered && cx.has_active_drag()).then(|| {
            let plate = div()
                // historyForwardChooseMargins and historyForwardChooseFont
                .px(px(30.))
                .py(px(10.))
                .rounded(px(8.))
                .bg(c("historyForwardChooseBg"))
                .text_color(c("historyForwardChooseFg"))
                .text_size(px(16.))
                .child(t("lng_forward_choose"));
            let layer = div().absolute().inset_0().flex().items_center().justify_center().bg(c("layerBg")).child(plate);
            anim::show("offered", 200, layer, |el, t| el.opacity(t)).into_any_element()
        })
    }

    // Files

    /// Files can be dropped on the row of a chat, and open it when they rest
    /// there: Widget::dragMoveEvent.
    // ponytail: text is not taken, because GPUI for Windows asks only for
    // files (CF_HDROP) of what is dragged into a window.
    pub fn takes_files(&self, id: i64, row: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        row.drag_over::<ExternalPaths>(|el, _, _, _| el.bg(c("dialogsBgOver")))
            .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<ExternalPaths>, window, cx| {
                let at = event.event.position;
                // _dragForward: messages wait for the drop and open nothing.
                if carry_out::own() {
                    return;
                }
                let over = &mut this.chat_list.carry.over;
                let same = over.as_ref().is_some_and(|(chat, ..)| *chat == id);
                if !event.bounds.contains(&at) {
                    if same {
                        *over = None;
                    }
                    return;
                }
                if same && over.as_ref().is_some_and(|(_, was, _)| *was == at) {
                    return;
                }
                let wait = cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(REST).await;
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.chat_list.carry.over = None;
                        if cx.has_active_drag() {
                            this.open(id, window, cx);
                        }
                    });
                });
                *over = Some((id, at, wait));
            }))
            .on_drop(cx.listener(move |this, paths: &ExternalPaths, window, cx| {
                cx.stop_propagation();
                this.chat_list.carry.over = None;
                if carry_out::own() {
                    if let Some(ids) = carry_out::dropped(this.number, this.selected) {
                        this.drop_messages(&ids, (id, 0), window, cx);
                    }
                    return;
                }
                this.open(id, window, cx);
                this.attach_there(id, paths.paths().iter().cloned().map(Source::File).collect(), window, cx);
                cx.notify();
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_leaves_the_list_when_it_is_pulled_far_enough() {
        let by = |x: f32, y: f32| point(px(x), px(y));
        assert!(leaves(by(-30., 0.), true, false) && leaves(by(0., 30.), false, false));
        // A pinned one changes places with the others at first.
        assert!(!leaves(by(0., 40.), true, false) && leaves(by(0., 75.), true, false));
        // Among the chosen ones the way down chooses more.
        assert!(!leaves(by(30., 40.), false, true) && leaves(by(41., 40.), false, true));
    }

    #[test]
    fn folders_change_places_around_all_chats() {
        assert_eq!(arranged(&[ALL, 1, 2, 3], &[3, 1, 2]), [ALL, 3, 1, 2]);
        assert_eq!(arranged(&[1, 2, ALL, 3], &[2, 1]), [2, 1, ALL, 3]);
        assert_eq!(arranged(&[ALL, 1], &[]), [ALL, 1]);
    }
}
