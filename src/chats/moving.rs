//! Where the rows of the list of chats stand, and what moves them: the list
//! glides back to its top, a chat that goes into the archive folds up, and the
//! pinned chats make way for the one that is dragged.

use crate::{
    kit::anim,
    telegram::model::{ALL, ARCHIVE},
    ui::Rustgram,
};
use gpui::{Context, Pixels, Point, point, px};
use std::{
    collections::HashMap,
    ops::Range,
    time::Instant,
};

/// stickersRowDuration: the rows beside a dragged one change places
const SHIFT: u64 = 200;
/// kStartReorderThreshold: so far a pinned chat is pulled before it moves
const START: f32 = 30.;

/// A row of the list, from the top of the first one
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub id: i64,
    pub top: f32,
    pub height: f32,
    pub pinned: bool,
}

/// The rows as the last frame had them
#[derive(Default)]
pub struct Drawn {
    pub folder: i32,
    /// They are the chats of the folder, and nothing that was looked for.
    pub plain: bool,
    /// Which child of the list holds them
    pub child: usize,
    pub rows: Vec<Place>,
}

/// Stacks rows of an id, a height and whether they are pinned. A row that
/// folds up takes its room where it was: it is told by its old top and by
/// what is left of its height. Returns the rows, the tops of those that fold
/// up, and the height of all.
pub fn stack(
    rows: impl Iterator<Item = (i64, f32, bool)>,
    folding: &[(f32, f32)],
) -> (Vec<Place>, Vec<f32>, f32) {
    let mut tops = vec![None; folding.len()];
    // Without the rows that fold up, and with them
    let (mut plain, mut top) = (0., 0.);
    let mut places = Vec::with_capacity(rows.size_hint().0);
    let mut room = |plain: f32, top: &mut f32, end: bool| {
        for ((old, left), place) in folding.iter().zip(&mut tops) {
            if place.is_none() && (end || plain >= old - 0.5) {
                *place = Some(*top);
                *top += left;
            }
        }
    };
    for (id, height, pinned) in rows {
        room(plain, &mut top, false);
        places.push(Place { id, top, height, pinned });
        plain += height;
        top += height;
    }
    room(plain, &mut top, true);
    (places, tops.into_iter().flatten().collect(), top)
}

/// The rows that lie between two heights. They are in their order.
pub fn within(rows: &[Place], from: f32, to: f32) -> Range<usize> {
    let first = rows.partition_point(|row| row.top + row.height <= from);
    let last = rows.partition_point(|row| row.top < to);
    first..last.max(first)
}

/// The list on its way to a place: scrollToDefault, in slideDuration
struct Glide {
    from: f32,
    to: f32,
    /// Where it has put the list
    at: f32,
    start: Instant,
}

impl Glide {
    /// From further away than the list is high it starts one height before
    /// the end.
    fn new(top: f32, to: f32, view: f32, now: Instant) -> Self {
        let from = top.clamp(to - view.max(0.), to + view.max(0.));
        Self { from, to, at: from, start: now }
    }

    fn step(&mut self) -> bool {
        let passed = anim::progress(self.start, anim::SLIDE_DURATION);
        self.at = self.from + (self.to - self.from) * anim::sine_in_out(passed);
        passed < 1.
    }
}

/// A row that has gone to the archive or come from there, while it folds up:
/// RemovedRowSlide
#[derive(Clone, Copy)]
pub struct Folding {
    pub id: i64,
    /// Where it was
    top: f32,
    pub height: f32,
    start: Instant,
}

impl Folding {
    /// What is left of its height
    fn left(&self) -> f32 {
        self.height * (1. - anim::ease(anim::progress(self.start, anim::SLIDE_WRAP_DURATION)))
    }
}

/// How far a row stands from its place while it comes there
#[derive(Clone, Copy)]
pub struct Shift {
    from: f32,
    start: Instant,
}

impl Shift {
    pub fn begin(from: f32) -> Self {
        Self { from, start: Instant::now() }
    }

    pub fn now(&self) -> f32 {
        self.from * (1. - anim::sine_in_out(anim::progress(self.start, SHIFT)))
    }
}

/// A pinned chat that was pressed and may be dragged
struct Drag {
    id: i64,
    folder: i32,
    /// Where the pointer is in the window
    mouse: f32,
    /// Where in the list the pointer holds it when it is in its place
    held: f32,
    /// The pinned chats in their new order, with their heights, once it moves
    order: Vec<(i64, f32)>,
    start: Option<Instant>,
    rolled: Instant,
}

#[derive(Default)]
pub struct Moving {
    glide: Option<Glide>,
    folding: Vec<Folding>,
    /// The chat that the user has just sent to the archive or taken from it
    sent: Option<i64>,
    drag: Option<Drag>,
    shifts: HashMap<i64, Shift>,
    /// The row that was dragged last lies over the others.
    above: Option<i64>,
    /// The press that is being let go has dragged a row and is no click.
    dragged: bool,
}

/// crossThreshold: so far a dragged row goes to change places with one of
/// `height`
fn cross(dragged: f32, height: f32) -> f32 {
    (dragged / 2.).max(height - dragged / 2.)
}

/// Lets the row `id`, which is `by` away from its place, change places with
/// those that it has come to. Returns the ones that made way and how far each
/// stands from its new place now; `by` counts from the new place of the row.
pub fn give_way(order: &mut [(i64, f32)], id: i64, by: &mut f32) -> Vec<(i64, f32)> {
    let mut passed = Vec::new();
    let Some(mut at) = order.iter().position(|(other, _)| *other == id) else { return passed };
    let own = order[at].1;
    while at + 1 < order.len() && *by > cross(own, order[at + 1].1) {
        *by -= order[at + 1].1;
        passed.push((order[at + 1].0, own));
        order.swap(at, at + 1);
        at += 1;
    }
    while at > 0 && *by < -cross(own, order[at - 1].1) {
        *by += order[at - 1].1;
        passed.push((order[at - 1].0, -own));
        order.swap(at, at - 1);
        at -= 1;
    }
    passed
}

/// How far the list rolls in `ms` while a row is held `over` its edge:
/// DraggingScrollManager, which does a step every 15 ms.
pub fn roll(over: f32, ms: f32) -> f32 {
    let step = match over {
        over if over > 0. => (over * 3. / 20. + 1.).min(37.),
        over if over < 0. => (over * 3. / 20. - 1.).max(-37.),
        _ => 0.,
    };
    step * ms / 15.
}

impl Moving {
    pub fn dragging(&self) -> bool {
        self.drag.as_ref().is_some_and(|drag| drag.start.is_some())
    }

    pub fn gliding(&self) -> bool {
        self.glide.is_some()
    }

    /// The rows that fold up, with where each was and what is left of it
    pub fn folding(&self) -> Vec<(Folding, (f32, f32))> {
        self.folding.iter().map(|row| (*row, (row.top, row.left()))).collect()
    }

    /// The order that the pinned chats have while one is dragged
    pub fn order(&self) -> Option<Vec<i64>> {
        let drag = self.drag.as_ref().filter(|drag| drag.start.is_some())?;
        Some(drag.order.iter().map(|(id, _)| *id).collect())
    }

    /// How far a row stands from its place
    pub fn shift(&self, id: i64) -> f32 {
        self.shifts.get(&id).map_or(0., Shift::now)
    }

    /// The row that is drawn over the others
    pub fn above(&self) -> Option<i64> {
        self.above
    }

    /// Whether the click that comes now only ends a drag
    pub fn was_dragged(&self) -> bool {
        self.dragged
    }

    /// `archive_chat` tells which chat leaves its list.
    pub fn send(&mut self, id: i64) {
        self.sent = Some(id);
    }
}

impl Rustgram {
    /// Where in the list its rows begin
    fn rows_begin(&self) -> f32 {
        let scroll = &self.chat_list.scroll;
        let held = scroll.bounds_for_item(self.chat_list.rows.borrow().child);
        held.map_or(0., |held| (held.top() - scroll.bounds().top()).as_f32())
    }

    /// The place in the list, from the top of its first row, that lies at `y`
    /// of the window
    pub fn rows_at(&self, y: f32) -> f32 {
        let scroll = &self.chat_list.scroll;
        y - scroll.bounds().top().as_f32() - scroll.offset().y.as_f32() - self.rows_begin()
    }

    /// The chat whose row lies there
    pub fn row_under(&self, at: Point<Pixels>) -> Option<i64> {
        let y = self.rows_at(at.y.as_f32());
        let drawn = self.chat_list.rows.borrow();
        let row = drawn.rows.get(within(&drawn.rows, y, y + 0.01).start)?;
        (y >= row.top).then_some(row.id)
    }

    /// Where a row of the list is drawn: its middle in the window
    pub fn row_middle(&self, id: i64) -> Option<f32> {
        let drawn = self.chat_list.rows.borrow();
        let row = drawn.rows.iter().find(|row| row.id == id)?;
        let scroll = &self.chat_list.scroll;
        let top = scroll.bounds().top().as_f32() + scroll.offset().y.as_f32();
        Some(top + self.rows_begin() + row.top + row.height / 2.)
    }

    /// Takes the list to a place in slideDuration.
    pub fn list_glide(&mut self, to: f32) {
        let scroll = &self.chat_list.scroll;
        let (top, view) = (-scroll.offset().y.as_f32(), scroll.bounds().size.height.as_f32());
        let to = to.clamp(0., scroll.max_offset().y.as_f32());

        self.chat_list.moving.glide = Some(Glide::new(top, to, view, Instant::now()));
    }

    /// Scrolls so far that the row of a chat is seen, at once: scrollToY,
    /// which the keys ask for.
    pub fn list_reveal(&mut self, id: i64) {
        self.chat_list.moving.glide = None;
        let begin = self.rows_begin();
        let scroll = &self.chat_list.scroll;
        let view = scroll.bounds().size.height.as_f32();
        let now = -scroll.offset().y.as_f32();
        let drawn = self.chat_list.rows.borrow();
        let Some(at) = drawn.rows.iter().position(|row| row.id == id) else { return };
        let top = begin + drawn.rows[at].top;
        let bottom = top + drawn.rows[at].height;
        let to = match at {
            // What stands before the first chat is seen with it.
            0 if bottom <= view => 0.,
            _ if top < now => top,
            _ if bottom > now + view => bottom - view,
            _ => return,
        };
        scroll.set_offset(point(px(0.), px(-to.clamp(0., scroll.max_offset().y.as_f32()))));
    }

    /// Moves everything that is on its way. `drawn` tells whether the rows
    /// were there in the last frame, which `rows` is then about. Returns
    /// whether it goes on.
    pub fn list_step(&mut self, drawn: bool) -> bool {
        let now = Instant::now();
        if !drawn {
            self.chat_list.moving = Moving::default();
            return false;
        }
        self.list_note_folding(now);
        let dragged = self.pins_step(now);
        let scroll = self.chat_list.scroll.clone();
        let moving = &mut self.chat_list.moving;
        moving.folding.retain(|row| row.left() > 0.);
        moving.shifts.retain(|_, shift| anim::progress(shift.start, SHIFT) < 1.);
        if !moving.dragging() && moving.above.is_some_and(|id| !moving.shifts.contains_key(&id)) {
            moving.above = None;
        }
        let top = -scroll.offset().y.as_f32();
        let mut gliding = false;
        if let Some(glide) = &mut moving.glide {
            // Someone else has scrolled, or the list has become shorter.
            let first = glide.at == glide.from;
            if first || (top - glide.at).abs() <= 0.5 {
                gliding = glide.step();
                scroll.set_offset(point(px(0.), px(-glide.at)));
            }
        }
        if !gliding {
            moving.glide = None;
        }
        dragged || gliding || !moving.folding.is_empty() || !moving.shifts.is_empty()
    }

    /// Looks for rows that were seen in the last frame and have gone to the
    /// other of the two lists since. A chat that is deleted leaves at once.
    fn list_note_folding(&mut self, now: Instant) {
        let other = match self.folder {
            ALL => ARCHIVE,
            ARCHIVE => ALL,
            _ => return,
        };
        let (folder, sent) = (self.folder, self.chat_list.moving.sent);
        if self.chat_list.moving.dragging() {
            return;
        }
        let from = -self.chat_list.scroll.offset().y.as_f32() - self.rows_begin();
        let view = self.chat_list.scroll.bounds().size.height.as_f32();
        let mut gone = Vec::new();
        {
            let drawn = self.chat_list.rows.borrow();
            if !drawn.plain || drawn.folder != folder {
                return;
            }
            for row in &drawn.rows[within(&drawn.rows, from, from + view)] {
                let Some(chat) = self.chat(row.id).filter(|chat| !chat.lists.contains_key(&folder)) else { continue };
                // TDLib may tell first that it left and then where it went.
                let there = chat.lists.get(&other).map(|(_, pinned)| *pinned);
                let there = there.or((sent == Some(row.id)).then_some(false));
                if there == Some(row.pinned) {
                    gone.push(Folding { id: row.id, top: row.top, height: row.height, start: now });
                }
            }
        }
        if gone.iter().any(|row| sent == Some(row.id)) {
            self.chat_list.moving.sent = None;
        }
        self.chat_list.moving.folding.extend(gone);
    }

    // The pinned chats

    /// The left button goes down on the row of a pinned chat.
    pub fn pins_press(&mut self, id: i64, y: Pixels) {
        let mouse = y.as_f32();
        let drag = Drag {
            id,
            folder: self.folder,
            mouse,
            held: self.rows_at(mouse),
            order: Vec::new(),
            start: None,
            rolled: Instant::now(),
        };
        self.chat_list.moving.drag = Some(drag);
    }

    /// Any button goes down: what was dragged before is over.
    pub fn pins_forget(&mut self) {
        (self.chat_list.moving.dragged, self.chat_list.moving.drag) = (false, None);
    }

    /// The pointer moves, and `held` tells whether the button is still down.
    pub fn pins_move(&mut self, y: Pixels, held: bool, cx: &mut Context<Self>) {
        let Some(drag) = &mut self.chat_list.moving.drag else { return };
        if !held {
            return self.pins_release(cx);
        }
        drag.mouse = y.as_f32();
        let (from, moves) = (drag.held, drag.start.is_some());
        if moves || (self.rows_at(y.as_f32()) - from).abs() >= START {
            // startReorderPinned: cancelChatPreview
            self.chat_list.hold = None;
            cx.notify();
        }
    }

    /// updateReorderPinned: the row goes with the pointer, and those that it
    /// comes to change places with it.
    fn pins_step(&mut self, now: Instant) -> bool {
        let Some(drag) = &self.chat_list.moving.drag else { return false };
        let (id, folder, mouse, held) = (drag.id, drag.folder, drag.mouse, drag.held);
        let moves = drag.start.is_some();
        let pinned = self.pinned_here();
        let drawn = self.chat_list.rows.borrow();
        let plain = drawn.plain && drawn.folder == folder && self.folder == folder;
        if !plain || pinned.len() < 2 || !pinned.contains(&id) {
            drop(drawn);
            // It is no longer one of them, or another list is open.
            self.chat_list.moving.drag = None;
            return false;
        }
        if !moves {
            if (self.rows_at(mouse) - held).abs() < START {
                return false;
            }
            let height = |id: &i64| drawn.rows.iter().find(|row| row.id == *id).map_or(62., |row| row.height);
            let order = pinned.iter().map(|id| (*id, height(id))).collect();
            drop(drawn);
            let moving = &mut self.chat_list.moving;
            (moving.dragged, moving.above, moving.glide) = (true, Some(id), None);
            moving.shifts.clear();
            if let Some(drag) = &mut moving.drag {
                (drag.order, drag.start, drag.rolled) = (order, Some(now), now);
            }
        } else {
            drop(drawn);
            let same = |order: &[(i64, f32)]| {
                order.len() == pinned.len() && order.iter().all(|(id, _)| pinned.contains(id))
            };
            if self.chat_list.moving.drag.as_ref().is_some_and(|drag| !same(&drag.order)) {
                // Another chat was pinned meanwhile: the order is no longer known.
                let moving = &mut self.chat_list.moving;
                (moving.drag, moving.above) = (None, None);
                moving.shifts.clear();
                return false;
            }
        }
        // Held over the edge, it rolls the list. In all chats only upwards:
        // its few pinned ones are at the top.
        let scroll = self.chat_list.scroll.clone();
        let (view, top) = (scroll.bounds(), -scroll.offset().y.as_f32());
        let (above, below) = (mouse - view.top().as_f32(), mouse - view.bottom().as_f32());
        let over = above.min(0.) + if folder == ALL { 0. } else { below.max(0.) };
        let moving = &mut self.chat_list.moving;
        let Some(drag) = &mut moving.drag else { return false };
        let ms = now.duration_since(drag.rolled).as_secs_f32() * 1000.;
        drag.rolled = now;
        let rolled = (top + roll(over, ms.min(60.))).clamp(0., scroll.max_offset().y.as_f32());
        if rolled != top {
            scroll.set_offset(point(px(0.), px(-rolled)));
        }
        let y = self.rows_at(mouse);
        let moving = &mut self.chat_list.moving;
        let Some(drag) = &mut moving.drag else { return false };
        let mut by = y - drag.held;
        let passed = give_way(&mut drag.order, id, &mut by);
        drag.held = y - by;
        let settling = drag.start.is_some_and(|start| anim::progress(start, SHIFT) < 1.);
        for (id, from) in passed {
            let from = from + moving.shift(id);
            moving.shifts.insert(id, Shift { from, start: now });
        }
        settling || rolled != top
    }

    /// How far the dragged row stands from its place. It catches up with the
    /// pointer at first.
    pub fn pins_dragged(&self) -> Option<(i64, f32)> {
        let drag = self.chat_list.moving.drag.as_ref()?;
        let caught = anim::sine_in_out(anim::progress(drag.start?, SHIFT));
        Some((drag.id, (self.rows_at(drag.mouse) - drag.held) * caught))
    }

    /// The button is let go: the row goes to its new place, and the order is
    /// told to Telegram.
    pub fn pins_release(&mut self, cx: &mut Context<Self>) {
        let shown = self.pins_dragged();
        let Some(drag) = self.chat_list.moving.drag.take() else { return };
        let Some((id, from)) = shown else { return };
        self.chat_list.moving.shifts.insert(id, Shift { from, start: Instant::now() });
        let order = drag.order.into_iter().map(|(id, _)| id).collect();
        self.set_pinned_order(drag.folder, order, cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn places(count: i64) -> Vec<Place> {
        stack((0..count).map(|id| (id, 62., false)), &[]).0
    }

    #[test]
    fn only_rows_in_sight_are_found() {
        let rows = places(5000);
        assert_eq!(within(&rows, 0., 620.), 0..10);
        assert_eq!(within(&rows, 31., 651.), 0..11);
        assert_eq!(within(&rows, 62. * 4990., 1e9), 4990..5000);
        // Above the first and below the last one there is nothing.
        assert!(within(&rows, -500., -1.).is_empty() && within(&rows, 1e8, 2e8).is_empty());
        assert!(within(&[], 0., 600.).is_empty());
    }

    #[test]
    fn a_row_folds_up_where_it_was() {
        let rows = [(1, 62., true), (3, 72., false)];
        // The second of three rows has gone, and half of it is left.
        let (places, folding, height) = stack(rows.into_iter(), &[(62., 31.)]);
        assert_eq!((places[0].top, places[1].top, height), (0., 93., 165.));
        assert_eq!(folding, [62.]);
        // It was the last one, or everything behind it is gone as well.
        let (places, folding, height) = stack(rows.into_iter(), &[(134., 10.), (500., 5.)]);
        assert_eq!((places[1].top, folding, height), (62., vec![134., 144.], 149.));
        let (places, folding, height) = stack(std::iter::empty(), &[(62., 31.)]);
        assert_eq!((places.len(), folding, height), (0, vec![0.], 31.));
    }

    #[test]
    fn neighbours_make_way_for_a_dragged_row() {
        let start = [(1, 62.), (2, 62.), (3, 80.), (4, 62.)];
        let ids = |order: &[(i64, f32)]| order.iter().map(|(id, _)| *id).collect::<Vec<_>>();
        // Less than half of its height changes nothing.
        let (mut order, mut by) = (start.to_vec(), 31.);
        assert!(give_way(&mut order, 1, &mut by).is_empty() && by == 31.);
        // Over the next one, which goes up by the height of the dragged row
        by = 40.;
        assert_eq!(give_way(&mut order, 1, &mut by), [(2, 62.)]);
        assert_eq!((ids(&order), by), (vec![2, 1, 3, 4], -22.));
        // A higher row needs more: 80 less half of 62.
        by = 48.;
        assert!(give_way(&mut order, 1, &mut by).is_empty());
        by = 50.;
        assert_eq!(give_way(&mut order, 1, &mut by), [(3, 62.)]);
        // Far up at once: every row on the way makes room.
        let (mut order, mut by) = (start.to_vec(), -1000.);
        assert_eq!(give_way(&mut order, 4, &mut by), [(3, -62.), (2, -62.), (1, -62.)]);
        assert_eq!((ids(&order), by), (vec![4, 1, 2, 3], -1000. + 204.));
        // A chat that is not pinned moves nothing.
        assert!(give_way(&mut order, 9, &mut by).is_empty());
    }

    #[test]
    fn the_list_rolls_faster_further_out() {
        assert_eq!((roll(0., 15.), roll(20., 15.), roll(-20., 15.)), (0., 4., -4.));
        assert_eq!((roll(900., 15.), roll(-900., 30.)), (37., -74.));
    }

    #[test]
    fn a_glide_begins_at_most_one_height_away() {
        let now = Instant::now();
        assert_eq!(Glide::new(300., 0., 700., now).from, 300.);
        assert_eq!(Glide::new(90_000., 0., 700., now).from, 700.);
        assert_eq!(Glide::new(0., 90_000., 700., now).from, 89_300.);
        let mut glide = Glide::new(300., 0., 700., now - Duration::from_secs(60));
        assert!(!glide.step() && glide.at == 0.);
    }
}
