//! The tip that comes up when the pointer rests on something: tooltip.cpp and
//! defaultTooltip of Telegram Desktop.

use crate::{
    kit::lang::tf,
    kit::theme::c,
    telegram::model::{self, Message},
    ui::{FONT, LINE},
};
use gpui::{
    App, AvailableSpace, Bounds, MouseDownEvent, MouseMoveEvent, ParentElement, Pixels, Point, SharedString,
    Size, Task, Window, canvas, div, point, prelude::*, px, size,
};
use std::{
    cell::RefCell,
    ptr::null,
    rc::Rc,
    time::{Duration, Instant},
};
use windows::Win32::Foundation::SYSTEMTIME;

/// Tooltip::Show(1000, ...): how long the pointer waits for a tip
const DELAY: Duration = Duration::from_millis(1000);

/// InstallTooltip: the tip of an element. It comes a second after the pointer
/// has come, without any motion, and goes when the pointer moves on.
pub fn tip<E: ParentElement>(element: E, text: impl Into<SharedString>) -> E {
    let text = text.into();
    element.child(watch(move |_, _, _, _| Some(text.clone()), false))
}

/// The tip of something in the messages: HistoryInner asks for it with every
/// move of the pointer, so it comes back after each second of rest.
pub fn tip_at_rest<E: ParentElement>(element: E, text: impl Into<SharedString>) -> E {
    let text = text.into();
    tip_where(element, move |_, _, _, _| Some(text.clone()))
}

/// The same where only a part of the element has a tip: `what` gets the bounds
/// of the element and where the pointer is.
pub fn tip_where<E: ParentElement>(
    element: E,
    what: impl Fn(Bounds<Pixels>, Point<Pixels>, &Window, &App) -> Option<SharedString> + 'static,
) -> E {
    element.child(watch(what, true))
}

/// DateTooltipText: when a message was sent, changed and first written.
pub fn date_text(message: &Message) -> String {
    let mut text = long_date(message.date);
    let mut more = |key, date| text += &format!("\n{}", tf(key, &[("date", &long_date(date))]));
    if message.edited != 0 {
        more("lng_edited_date", message.edited);
    }
    if let Some((first, passed)) = message.written.filter(|_| message.story.is_none()) {
        more("lng_forwarded_date", first);
        if ![0, first, message.date].contains(&passed) {
            more("lng_forwarded_forwarded_date", passed);
        }
    }
    text
}

#[link(name = "kernel32")]
unsafe extern "system" {
    fn GetDateFormatEx(
        locale: *const u16,
        flags: u32,
        date: *const SYSTEMTIME,
        format: *const u16,
        text: *mut u16,
        length: i32,
        calendar: *const u16,
    ) -> i32;
    fn GetTimeFormatEx(
        locale: *const u16,
        flags: u32,
        time: *const SYSTEMTIME,
        format: *const u16,
        text: *mut u16,
        length: i32,
    ) -> i32;
}

/// QLocale::LongFormat: a day and a time in the words that Windows has for them.
pub fn long_date(date: i64) -> String {
    const LONG: u32 = 2; // DATE_LONGDATE
    let (year, month, day) = model::civil(model::day(date));
    let second = (date + model::utc_offset(date)).rem_euclid(86400);
    let when = SYSTEMTIME {
        wYear: year as u16,
        wMonth: month as u16,
        wDay: day as u16,
        wHour: (second / 3600) as u16,
        wMinute: (second / 60 % 60) as u16,
        wSecond: (second % 60) as u16,
        ..Default::default()
    };
    let (mut date, mut time) = ([0u16; 128], [0u16; 64]);
    // SAFETY: no name of a locale means that of the user, the lengths are those of the arrays.
    let (long, short) = unsafe {
        (
            GetDateFormatEx(null(), LONG, &when, null(), date.as_mut_ptr(), date.len() as i32, null()),
            GetTimeFormatEx(null(), 0, &when, null(), time.as_mut_ptr(), time.len() as i32),
        )
    };
    let said = |text: &[u16], length: i32| String::from_utf16_lossy(&text[..(length.max(1) - 1) as usize]);
    format!("{} {}", said(&date, long), said(&time, short))
}

/// The pointer over an element with a tip
struct Tip {
    over: bool,
    /// Since when the pointer waits
    since: Instant,
    /// Where the pointer was when the tip came
    at: Option<Point<Pixels>>,
    /// It has moved on, and the tip does not come back before it leaves
    gone: bool,
    wake: Option<Task<()>>,
}

impl Tip {
    /// What a move of the pointer does. Returns whether the window is to be
    /// drawn again, and whether to wake it when the wait is over.
    fn moved(&mut self, over: bool, to: Point<Pixels>, rest: bool, now: Instant) -> (bool, bool) {
        if !over {
            return (self.left(), false);
        }
        if !std::mem::replace(&mut self.over, true) {
            self.since = now;
            return (false, true);
        }
        match self.at {
            // Tooltip::eventFilter: farther than what starts a drag
            Some(at) if (to.x - at.x).abs() + (to.y - at.y).abs() > px(10.) => {
                (self.at, self.gone, self.since) = (None, !rest, now);
                (true, rest)
            }
            Some(_) => (false, false),
            None if rest => {
                self.since = now;
                (false, true)
            }
            None => (false, false),
        }
    }
}

impl Tip {
    /// The pointer is over the element no more. Returns whether the tip was there.
    fn left(&mut self) -> bool {
        let shown = self.at.take().is_some();
        (self.over, self.gone, self.wake) = (false, false, None);
        shown
    }

    /// Whether the pointer has waited long enough
    fn due(&self, now: Instant) -> bool {
        self.over && !self.gone && now.duration_since(self.since) >= DELAY
    }
}

/// Lies over its element, watches the pointer there and draws the tip.
fn watch(
    what: impl Fn(Bounds<Pixels>, Point<Pixels>, &Window, &App) -> Option<SharedString> + 'static,
    rest: bool,
) -> impl IntoElement {
    let what = Rc::new(what);
    let found = what.clone();
    canvas(
        move |bounds, window, cx| {
            let hitbox = window.insert_hitbox(bounds, gpui::HitboxBehavior::Normal);
            let now = Instant::now();
            let tip = window.with_global_id("tip".into(), |id, window| {
                window.with_element_state(id, |tip: Option<Rc<RefCell<Tip>>>, _| {
                    let tip = tip.unwrap_or_else(|| {
                        Rc::new(RefCell::new(Tip { over: false, since: now, at: None, gone: false, wake: None }))
                    });
                    (tip.clone(), tip)
                })
            });
            let shown = {
                let mut tip = tip.borrow_mut();
                // What is scrolled away from under a pointer that rests gets
                // no move of the pointer, so each frame looks where it is.
                let seen = bounds.intersect(&window.content_mask().bounds);
                if tip.over && !seen.contains(&window.mouse_position()) {
                    tip.left();
                }
                tip.due(now).then(|| *tip.at.get_or_insert(window.mouse_position()))
            };
            if let Some((at, text)) = shown.and_then(|at| Some((at, what(bounds, at, window, cx)?))) {
                // defaultTooltip
                let mut plate = div()
                    // widthMax, and never more than there is of the window
                    .max_w(px(800.).min(window.viewport_size().width - px(20.)))
                    .px(px(5.)) // textPadding
                    .py(px(2.))
                    .rounded(px(3.)) // roundRadiusSmall
                    .border_1()
                    .border_color(c("tooltipBorderFg"))
                    .bg(c("tooltipBg"))
                    .font_family(FONT)
                    .text_size(px(13.))
                    .line_height(px(LINE))
                    .text_color(c("tooltipFg"))
                    .line_clamp(12) // linesMax
                    .child(text)
                    .into_any_element();
                let whole = size(AvailableSpace::MaxContent, AvailableSpace::MaxContent);
                let taken = plate.layout_as_root(whole, window, cx);
                let place = place(at, taken, window.viewport_size());
                // Above the menus and the toast
                window.defer_draw(plate, place, 4, None);
            }
            (hitbox, tip)
        },
        move |bounds, (hitbox, tip), window, _| {
            window.on_mouse_event({
                let tip = tip.clone();
                move |event: &MouseMoveEvent, phase, window, cx| {
                    if !phase.bubble() {
                        return;
                    }
                    let over = hitbox.is_hovered(window) && found(bounds, event.position, window, cx).is_some();
                    let (draw, wait) = tip.borrow_mut().moved(over, event.position, rest, Instant::now());
                    if draw {
                        window.refresh();
                    }
                    if wait {
                        // Nothing draws the window when the wait is over.
                        tip.borrow_mut().wake = Some(window.spawn(cx, async move |cx| {
                            cx.background_executor().timer(DELAY + Duration::from_millis(10)).await;
                            cx.update(|window, _| window.refresh()).ok();
                        }));
                    }
                }
            });
            // A press takes the tip away.
            window.on_mouse_event(move |_: &MouseDownEvent, phase, window, _| {
                let mut tip = tip.borrow_mut();
                if phase.capture() && tip.over {
                    let shown = tip.at.take().is_some();
                    (tip.gone, tip.wake) = (true, None);
                    if shown {
                        window.refresh();
                    }
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// Tooltip::popup: where the plate of a tip stands, by the pointer and the
/// room of the window. shift is (-20, 20) and skip is 10.
fn place(at: Point<Pixels>, plate: Size<Pixels>, room: Size<Pixels>) -> Point<Pixels> {
    let (shift, skip) = (px(20.), px(10.));
    let (mut left, mut top) = (at.x - shift, at.y + shift);
    if room.width - skip < left + plate.width && left + plate.width > at.x {
        left = (room.width - skip - plate.width).max(at.x - plate.width);
    }
    if skip > left && left < at.x {
        left = at.x.min(skip);
    }
    if room.height - skip < top + plate.height {
        top = at.y - plate.height - skip;
    }
    point(left, top)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_date_has_its_year_and_its_seconds() {
        // 31 December 2023, 12:34:56 by the clock of this computer
        let text = long_date(model::from_local(1_704_026_096));
        assert!(text.contains("2023") && text.contains("34") && text.contains("56"), "{text}");
    }

    #[test]
    fn a_tip_waits_for_the_pointer_to_rest() {
        let start = Instant::now();
        let later = |ms| start + Duration::from_millis(ms);
        let at = |x: f32| point(px(x), px(0.));
        let mut tip = Tip { over: false, since: start, at: None, gone: false, wake: None };
        // The pointer comes: the wait begins. Of a button it is not begun again.
        assert_eq!(tip.moved(true, at(0.), false, later(100)), (false, true));
        assert_eq!(tip.moved(true, at(5.), false, later(500)), (false, false));
        assert_eq!(tip.since, later(100));
        // The tip is there; a small move keeps it, a large one ends it for good.
        tip.at = Some(at(5.));
        assert_eq!(tip.moved(true, at(9.), false, later(1500)), (false, false));
        assert_eq!(tip.moved(true, at(30.), false, later(1600)), (true, false));
        assert!(tip.gone && tip.at.is_none());
        assert_eq!(tip.moved(false, at(300.), false, later(1700)), (false, false));
        assert!(!tip.gone && !tip.over);
        // In the messages every move begins the wait again, also after a tip.
        assert_eq!(tip.moved(true, at(0.), true, later(2000)), (false, true));
        assert_eq!(tip.moved(true, at(3.), true, later(2500)), (false, true));
        assert_eq!(tip.since, later(2500));
        tip.at = Some(at(3.));
        assert_eq!(tip.moved(true, at(40.), true, later(4000)), (true, true));
        assert!(!tip.gone && tip.since == later(4000));
        // The wait is over; what is scrolled away under the pointer has no tip.
        assert!(!tip.due(later(4900)) && tip.due(later(5000)));
        tip.at = Some(at(40.));
        assert!(tip.left() && !tip.left());
        assert!(!tip.due(later(9000)) && tip.at.is_none());
    }

    #[test]
    fn a_tip_stands_below_the_pointer_and_inside_the_window() {
        let (room, plate) = (size(px(800.), px(600.)), size(px(100.), px(22.)));
        let at = |x: f32, y: f32| point(px(x), px(y));
        assert_eq!(place(at(400., 300.), plate, room), at(380., 320.));
        // A narrow one is not moved under the pointer.
        assert_eq!(place(at(400., 300.), size(px(30.), px(22.)), room), at(380., 320.));
        assert_eq!(place(at(780., 300.), plate, room), at(690., 320.));
        assert_eq!(place(at(15., 300.), plate, room), at(10., 320.));
        assert_eq!(place(at(400., 590.), plate, room), at(380., 558.));
    }
}
