//! The dates of the open chat. Each stands over its day; the one of the day
//! at the top stays there while the chat is scrolled, and fades after a while.

use crate::{
    chats::tabs::{dashes, topic_begins},
    kit::anim::Run,
    messages::history::Spots,
    ui::{Row, Rustgram, service},
};
use gpui::{AnyElement, Bounds, Canvas, Context, Pixels, canvas, div, point, prelude::*, px, size};
use std::{
    cell::Cell,
    collections::BTreeMap,
    rc::Rc,
    time::{Duration, Instant},
};

/// historyDateFadeDuration
const FADE: u64 = 200;
/// kScrollDateHideTimeout
const HIDE: u64 = 1000;
/// kScrollDateHideOnDayCrossingTimeout
const HIDE_CROSSED: u64 = 3000;
/// msgServiceMargin.top
const ABOVE: f32 = 10.;
/// The height of a plate: msgServicePadding around a line of msgServiceFont
const PLATE: f32 = 25.;
/// What the row of a date takes in the list: msgServiceMargin above and below
pub const ROW: f32 = ABOVE + PLATE + 2.;

pub struct Dates {
    /// Whether the date at the top is wanted
    shown: bool,
    /// How solid it is, from 0 to 1
    solid: Rc<Cell<Run>>,
    /// Where the chat was scrolled to at the last look: the row at its top
    /// and how far into it
    top: Option<(usize, f32)>,
    /// The day at the top then
    day: Option<String>,
    /// Another day came to the top on the way down, which shows the date
    crossed: bool,
    /// When the date is to go, and whether something waits for that moment
    hide: Option<Instant>,
    waiting: bool,
}

impl Default for Dates {
    fn default() -> Self {
        let solid = Rc::new(Cell::new(Run::at(0.)));
        Self { shown: false, solid, top: None, day: None, crossed: false, hide: None, waiting: false }
    }
}

impl Dates {
    /// The chat was scrolled: HistoryInner::scrollDateCheck on the way up
    /// and scrollDateCheckDownward on the way down. Returns in how many
    /// milliseconds the date is to go, zero for at once.
    /// Nothing when it stays as it was.
    fn scrolled(&mut self, top: (usize, f32), day: Option<String>) -> Option<u64> {
        let before = self.top;
        let crossed = self.day.is_some() && day.is_some() && self.day != day;
        self.drawn(top, day);
        // The first look only remembers where the chat is.
        let up = top < before?;
        if up {
            (self.shown, self.crossed) = (true, false);
            Some(HIDE)
        } else if crossed {
            (self.shown, self.crossed) = (true, true);
            Some(HIDE_CROSSED)
        } else {
            (!self.crossed).then_some(0)
        }
    }

    /// The chat is drawn at this place, whatever has brought it there: the
    /// next scroll begins here, also the very first one.
    fn drawn(&mut self, top: (usize, f32), day: Option<String>) {
        (self.top, self.day) = (Some(top), day);
    }

    /// The rows have got other numbers, so the last place says nothing.
    pub fn moved(&mut self) {
        self.top = None;
    }
}

/// Where the dates stand: the row of each, the top of its plate, and whether
/// it floats over the messages of its day. HistoryInner::enumerateDates.
/// `spots` are the rows that are drawn and `top` is the upper edge of the list.
fn placed(rows: &[Row], spots: &BTreeMap<usize, Bounds<Pixels>>, top: f32) -> Vec<(usize, f32, bool)> {
    let is_day = |ix: usize| matches!(rows.get(ix), Some(Row::Day(_)));
    plates_at(rows, spots, (top, 0.), is_day)
}

/// The same for everything with a plate in its first row, `down` below the
/// place of the dates. A plate goes no lower than the last message it is for.
fn plates_at(
    rows: &[Row],
    spots: &BTreeMap<usize, Bounds<Pixels>>,
    (top, down): (f32, f32),
    begins: impl Fn(usize) -> bool,
) -> Vec<(usize, f32, bool)> {
    // The date of the next message stands above it already.
    let edge = |ix: usize| {
        let more = (0..ix).rev().take_while(|at| !matches!(rows[*at], Row::Message { .. }));
        let first = more.last().unwrap_or(ix);
        spots.get(&first).map_or(f32::INFINITY, |spot| spot.top().as_f32())
    };
    let reaches = |(_, spot): &(&usize, &Bounds<Pixels>)| spot.bottom().as_f32() > top;
    let Some(first) = spots.iter().find(reaches).map(|(ix, _)| *ix) else { return Vec::new() };
    let Some(own) = (0..=first).rev().find(|ix| begins(*ix)) else { return Vec::new() };
    let later = spots.range(own + 1..).filter(|(ix, _)| begins(**ix));
    let later: Vec<(usize, f32)> = later.map(|(ix, spot)| (*ix, spot.top().as_f32())).collect();
    let natural = spots.get(&own).map(|spot| spot.top().as_f32() + ABOVE);
    let sticky = top + down + ABOVE;
    let mut found = Vec::new();
    match natural {
        Some(natural) if natural >= sticky => found.push((own, natural, false)),
        _ => {
            // It does not go below the last message of its day.
            let limit = later.first().map_or(f32::INFINITY, |(next, _)| edge(*next) - 2. - PLATE);
            let y = sticky.min(limit);
            // dateInPlace: it has not left its own place by its height yet.
            let floats = natural.is_none_or(|natural| y >= natural + PLATE);
            found.push((own, y, floats));
        }
    }
    found.extend(later.into_iter().map(|(ix, y)| (ix, y + ABOVE, false)));
    found
}

impl Rustgram {
    /// Where the chat is scrolled to: the row at its top, how far into it,
    /// and the day of that row.
    fn dates_place(&self) -> ((usize, f32), Option<String>) {
        let top = self.list.logical_scroll_top();
        let last = self.rows.len().saturating_sub(1);
        let day = self.rows[..self.rows.len().min(top.item_ix + 1)].iter().rev().find_map(|row| match row {
            Row::Day(label) => Some(label.clone()),
            _ => None,
        });
        // At its end the list names the row after the last one.
        ((top.item_ix.min(last + 1), top.offset_in_item.as_f32()), day)
    }

    /// Remembers where the chat is drawn, for the scroll that comes next.
    pub fn dates_drawn(&mut self) {
        let (top, day) = self.dates_place();
        self.bar.shown.dates.drawn(top, day);
    }

    /// Takes note of where the chat is scrolled to: on the way up the date at
    /// the top shows itself for a second, on the way down for three when
    /// another day comes to the top.
    pub fn dates_scrolled(&mut self, cx: &mut Context<Self>) {
        let (top, day) = self.dates_place();
        let dates = &mut self.bar.shown.dates;
        let was = dates.shown;
        match dates.scrolled(top, day) {
            Some(0) => (dates.shown, dates.hide) = (false, None),
            Some(ms) => self.dates_hide_in(ms, cx),
            None => {}
        }
        if self.bar.shown.dates.shown != was {
            cx.notify();
        }
    }

    /// keepScrollDateForNow: the pointer moves over the chat, so the date
    /// that is there stays for another second.
    pub fn dates_keep(&mut self, cx: &mut Context<Self>) {
        let dates = &mut self.bar.shown.dates;
        if dates.shown {
            self.dates_hide_in(HIDE, cx);
        }
    }

    fn dates_hide_in(&mut self, ms: u64, cx: &mut Context<Self>) {
        let dates = &mut self.bar.shown.dates;
        dates.hide = Some(Instant::now() + Duration::from_millis(ms));
        if std::mem::replace(&mut dates.waiting, true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            loop {
                let left = this.update(cx, |this, cx| {
                    let dates = &mut this.bar.shown.dates;
                    let left = dates.hide.map(|at| at.saturating_duration_since(Instant::now()));
                    if let Some(left) = left.filter(|left| !left.is_zero()) {
                        return Some(left);
                    }
                    // Nothing is left to wait for, or another chat is open.
                    dates.waiting = false;
                    if dates.hide.take().is_some() {
                        (dates.shown, dates.crossed) = (false, false);
                        cx.notify();
                    }
                    None
                });
                let Ok(Some(left)) = left else { break };
                cx.background_executor().timer(left).await;
            }
        })
        .detach();
    }

    /// The dates over the rows of the open chat. It lies over the list and
    /// learns from its rows where they are; a click opens the calendar.
    pub fn dates_layer(&self, cx: &mut Context<Self>) -> Canvas<Vec<AnyElement>> {
        let (rows, spots): (_, Spots) = (self.rows.clone(), self.bar.shown.spots.clone());
        let dates = &self.bar.shown.dates;
        let (wanted, solid) = (dates.shown, dates.solid.clone());
        let most = if self.bar.shown.wide.get() { px(crate::ui::WIDE_LINE) } else { Pixels::MAX };
        let view = cx.weak_entity();
        canvas(
            move |bounds, window, cx| {
                let mut run = solid.get();
                let (floating, moving) = run.step(wanted as u8 as f32, FADE, Instant::now());
                solid.set(run);
                if moving {
                    window.request_animation_frame();
                }
                let places = placed(&rows, &spots.borrow(), bounds.top().as_f32());
                let mut plates: Vec<AnyElement> = Vec::new();
                for (ix, y, floats) in places {
                    let solid = if floats { floating } else { 1. };
                    let Some(Row::Day(label)) = rows.get(ix).filter(|_| solid > 0.) else { continue };
                    // The label belongs to the message below it.
                    let date = rows[ix + 1..].iter().find_map(|row| match row {
                        Row::Message { message, .. } => Some(message.date),
                        _ => None,
                    });
                    let view = view.clone();
                    let plate = service(label.clone()).id(("day-label", ix)).when_some(date, |el, date| {
                        el.cursor_pointer().on_click(move |_, window, cx| {
                            let _ = view.update(cx, |this, cx| this.ask_day(date, window, cx));
                        })
                    });
                    let line = div().w(bounds.size.width.min(most)).flex().justify_center().opacity(solid).child(plate);
                    let mut line = line.into_any_element();
                    let room = size(bounds.size.width, px(PLATE));
                    line.prepaint_as_root(point(bounds.left(), px(y)), room.into(), window, cx);
                    plates.push(line);
                }
                plates
            },
            |_, mut plates, window, cx| {
                for plate in &mut plates {
                    plate.paint(window, cx);
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

impl Rustgram {
    /// The names of the topics over the rows of a chat that has its topics as
    /// tabs: HistoryInner::enumerateForumThreadBars. A click opens the topic.
    pub fn topics_layer(&self, scale: f32, cx: &mut Context<Self>) -> Canvas<Vec<AnyElement>> {
        let (rows, spots): (_, Spots) = (self.rows.clone(), self.bar.shown.spots.clone());
        let dates = &self.bar.shown.dates;
        let (wanted, solid) = (dates.shown, dates.solid.clone());
        let most = if self.bar.shown.wide.get() { px(crate::ui::WIDE_LINE) } else { Pixels::MAX };
        let (view, chat) = (cx.weak_entity(), self.selected.unwrap_or_default());
        canvas(
            move |bounds, window, cx| {
                // They make room for the date while it is there.
                let (floating, _) = solid.get().step(wanted as u8 as f32, FADE, Instant::now());
                let at = (bounds.top().as_f32(), floating * (ABOVE + PLATE));
                let places = plates_at(&rows, &spots.borrow(), at, |ix| topic_begins(&rows, ix).is_some());
                let mut plates: Vec<AnyElement> = Vec::new();
                for (ix, y, floats) in places {
                    let Some(id) = topic_begins(&rows, ix) else { continue };
                    let plate = view.read_with(cx, |this, _| this.topic_plate(id, scale));
                    let Some(plate) = plate.ok().flatten() else { continue };
                    let view = view.clone();
                    let plate = plate.id(("topic-plate", ix)).cursor_pointer().on_click(move |_, window, cx| {
                        let _ = view.update(cx, |this, cx| this.open_topic(chat, id, 0, window, cx));
                    });
                    let side = || div().flex_1().children((!floats).then(dashes));
                    let line = div().w(bounds.size.width.min(most)).flex().items_center();
                    let mut line = line.child(side()).child(plate).child(side()).into_any_element();
                    let room = size(bounds.size.width, px(PLATE));
                    line.prepaint_as_root(point(bounds.left(), px(y)), room.into(), window, cx);
                    plates.push(line);
                }
                plates
            },
            |_, mut plates, window, cx| {
                for plate in &mut plates {
                    plate.paint(window, cx);
                }
            },
        )
        .absolute()
        .inset_0()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::Message;

    fn rows(kinds: &str) -> Vec<Row> {
        let row = |kind| match kind {
            'D' => Row::Day("day".into()),
            _ => Row::Message {
                message: Message::default(),
                first: true,
                last: true,
                read: true,
                face: None,
                album: Vec::new(),
            },
        };
        kinds.chars().map(row).collect()
    }

    fn spots(tops: &[(usize, f32, f32)]) -> BTreeMap<usize, Bounds<Pixels>> {
        let spot = |(ix, top, height): &(usize, f32, f32)| {
            (*ix, Bounds::new(point(px(0.), px(*top)), size(px(300.), px(*height))))
        };
        tops.iter().map(spot).collect()
    }

    #[test]
    fn the_date_of_the_top_day_stays_at_the_top() {
        let rows = rows("DmmmDmm");
        // Nothing is scrolled: every date stands over its day.
        let all = spots(&[(0, 100., ROW), (1, 137., 60.), (2, 197., 60.), (3, 257., 60.), (4, 317., ROW), (5, 354., 60.)]);
        assert_eq!(placed(&rows, &all, 100.), [(0, 110., false), (4, 327., false)]);
        // Its row is half gone: the date keeps its distance from the edge
        // and is still as solid as in its place.
        let part = spots(&[(0, 85., ROW), (1, 122., 60.), (4, 302., ROW)]);
        assert_eq!(placed(&rows, &part, 100.), [(0, 110., false), (4, 312., false)]);
        // The middle of the day: the date floats.
        let middle = spots(&[(2, 60., 60.), (3, 120., 60.), (4, 180., ROW)]);
        assert_eq!(placed(&rows, &middle, 100.), [(0, 110., true), (4, 190., false)]);
        // The next day pushes it out.
        let pushed = spots(&[(3, 50., 60.), (4, 110., ROW), (5, 147., 60.)]);
        assert_eq!(placed(&rows, &pushed, 100.), [(0, 83., true), (4, 120., false)]);
        assert!(placed(&rows, &BTreeMap::new(), 100.).is_empty());
    }

    #[test]
    fn the_date_shows_itself_while_the_chat_is_scrolled() {
        let mut dates = Dates::default();
        let day = |name: &str| Some(name.to_string());
        // The first look only remembers where the chat is.
        assert_eq!(dates.scrolled((9, 0.), day("b")), None);
        assert!(!dates.shown);
        // A chat that has only been drawn shows it with the very first scroll.
        dates = Dates::default();
        dates.drawn((9, 0.), day("b"));
        assert_eq!(dates.scrolled((8, 20.), day("b")), Some(HIDE));
        assert!(dates.shown);
        // Down again: it goes at once.
        assert_eq!(dates.scrolled((8, 40.), day("b")), Some(0));
        // Up into another day and down out of it: that keeps it longer.
        assert_eq!(dates.scrolled((3, 0.), day("a")), Some(HIDE));
        assert_eq!(dates.scrolled((8, 0.), day("b")), Some(HIDE_CROSSED));
        assert_eq!(dates.scrolled((8, 30.), day("b")), None);
        // Older messages have come: the numbers from before say nothing, and
        // the date that is there stays.
        assert_eq!(dates.scrolled((2, 0.), day("a")), Some(HIDE));
        dates.moved();
        assert_eq!(dates.scrolled((31, 0.), day("a")), None);
        assert!(dates.shown);
        assert_eq!(dates.scrolled((30, 0.), day("a")), Some(HIDE));
    }
}
