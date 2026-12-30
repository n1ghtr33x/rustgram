//! What the user has just sent flies to its place in the chat: a text from
//! the field where it was written (message_sending_text_flight.cpp), a
//! sticker from where it was chosen (message_sending_animation_controller.cpp).

use crate::{
    kit::{anim, emoji, theme::c},
    telegram::model::{Media, MediaKind, Message},
    ui::{Row, RowContext, Rustgram},
};
use gpui::{
    AnyElement, App, AvailableSpace, Bounds, Canvas, Element, ElementId, GlobalElementId, InspectorElementId,
    LayoutId, MouseDownEvent, Pixels, Point, Size, Style, Window, canvas, div, img, point, prelude::*, px,
    size,
};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

/// kDuration, kSlideDuration and kFadeDuration
const TEXT: u64 = 280;
const SLIDE: f32 = 160. / TEXT as f32;
const FADE: f32 = 110. / TEXT as f32;
/// kSurroundingProgress: from here on the time of a sticker comes up
const AROUND: f32 = 0.5;
/// stickerPanSize
const CELL: f32 = 64.;
/// historyComposeFieldMaxHeight times kMorphMaxFieldHeights: a higher message does not fly
const HIGHEST: f32 = 224. * 1.5;

/// Something that was seen last, and when
type Seen<T> = Rc<Cell<Option<(T, Instant)>>>;

#[derive(Default)]
pub struct Sending {
    /// The field as it was drawn last with something in it
    field: Seen<Bounds<Pixels>>,
    /// The last press of the mouse
    press: Seen<Point<Pixels>>,
    flights: RefCell<HashMap<i64, Rc<Flight>>>,
}

pub struct Flight {
    /// As in `Rustgram::fresh`: the message gets another number on its way.
    start: Instant,
    from: Bounds<Pixels>,
    sticker: bool,
    /// Where its row was drawn last, and where in it the words or the sticker lie
    row: Cell<Option<Point<Pixels>>>,
    place: Cell<Option<Bounds<Pixels>>>,
    /// It is too high to fly.
    refused: Cell<bool>,
}

pub type Flights = Rc<HashMap<i64, Rc<Flight>>>;

/// RiseProgress: Premium::CubicBezier(0.25, 0.1, 0.25, 1.)
fn rise(t: f32) -> f32 {
    let along = |a: f32, b: f32, s: f32| 3. * a * s * (1. - s).powi(2) + 3. * b * s * s * (1. - s) + s.powi(3);
    let (mut low, mut high) = (0., 1.);
    for _ in 0..20 {
        let middle = (low + high) / 2.;
        if along(0.25, 0.25, middle) < t { low = middle } else { high = middle }
    }
    along(0.1, 1., high)
}

impl Flight {
    fn passed(&self) -> f32 {
        anim::progress(self.start, if self.sticker { anim::ITEM_REVEAL_DURATION } else { TEXT })
    }

    /// Note where the words or the sticker lie in the row.
    pub fn note(self: &Rc<Self>) -> Canvas<()> {
        let flight = self.clone();
        let note = move |bounds: Bounds<Pixels>, _: &mut Window, _: &mut App| {
            if let Some(row) = flight.row.get() {
                flight.place.set(Some(Bounds::new(bounds.origin - row, bounds.size)));
            }
        };
        canvas(note, |_, _, _, _| {}).absolute().inset_0()
    }

    /// How far on their way they are, across and down.
    fn way(&self) -> (f32, f32) {
        let t = self.passed();
        match self.sticker {
            true => (anim::ease_out_quint(anim::ease_out_quint(t)), anim::ease_out_quint(t)),
            false => (anim::ease_out_quint(t / SLIDE), rise(t)),
        }
    }
}

impl Sending {
    /// Under the field while something is written there.
    pub fn field(&self) -> Canvas<()> {
        let field = self.field.clone();
        canvas(move |bounds, _, _| field.set(Some((bounds, Instant::now()))), |_, _, _, _| {}).absolute().inset_0()
    }

    /// Notes where the mouse is pressed: a sticker flies from there.
    pub fn presses(&self) -> Canvas<()> {
        let press = self.press.clone();
        let listen = move |_: Bounds<Pixels>, _: (), window: &mut Window, _: &mut App| {
            window.on_mouse_event(move |event: &MouseDownEvent, phase, _, _| {
                if phase.capture() {
                    press.set(Some((event.position, Instant::now())));
                }
            });
        };
        canvas(|_, _, _| {}, listen).absolute()
    }

    /// Where a message that has come at `start` flies from, if it does.
    fn from(&self, message: &Message, start: Instant) -> Option<(Bounds<Pixels>, bool)> {
        // kGiveUpTimeout
        let lately = |then: Instant| start.saturating_duration_since(then) < Duration::from_secs(1);
        let plain = message.out && message.origin.is_none() && message.card.is_none() && message.poll.is_none();
        match &message.media {
            _ if !plain => None,
            Some(media) if media.kind == MediaKind::Sticker => {
                let (at, _) = self.press.get().filter(|(_, then)| lately(*then))?;
                Some((Bounds::centered_at(at, size(px(CELL), px(CELL))), true))
            }
            // The words of the field would show what is hidden in them.
            None if !message.text.is_empty() && !message.hides() && emoji::isolated(&message.text).is_none() => {
                Some((self.field.get().filter(|(_, then)| lately(*then))?.0, false))
            }
            _ => None,
        }
    }
}

impl Rustgram {
    /// The messages that are on their way at this moment. `written` tells
    /// that there is something in the field: then nothing has left it.
    pub fn flights_now(&self, written: bool) -> Flights {
        let sending = &self.bar.shown.sending;
        let mut flights = sending.flights.borrow_mut();
        let still = anim::STILL.load(Ordering::Relaxed);
        for (id, start) in self.fresh.iter().filter(|_| !still) {
            let known = flights.iter().find(|(_, flight)| flight.start == *start).map(|(old, _)| *old);
            if let Some(old) = known {
                if let Some(flight) = flights.remove(&old) {
                    flights.insert(*id, flight);
                }
                continue;
            }
            // Not one that has been drawn in its place already
            if start.elapsed() > Duration::from_millis(100) {
                continue;
            }
            let message = self.rows.iter().rev().find_map(|row| match row {
                Row::Message { message, .. } if message.id == *id => Some(message),
                _ => None,
            });
            let from = message.and_then(|message| sending.from(message, *start));
            if let Some((from, sticker)) = from.filter(|(_, sticker)| *sticker || !written) {
                let flight = Flight { start: *start, from, sticker, row: Cell::default(), place: Cell::default(), refused: Cell::default() };
                flights.insert(*id, Rc::new(flight));
            }
        }
        // One whose place could not be measured stays where it belongs.
        flights.retain(|_, flight| {
            let lost = flight.row.get().is_some() && flight.place.get().is_none();
            !still && !lost && !flight.refused.get() && flight.passed() < 1.
        });
        Rc::new(flights.clone())
    }
}

/// The row of a message that flies, in place of what `anim::reveal` does.
pub fn fly(flight: Rc<Flight>, message: &Message, row: AnyElement, context: &RowContext, width: f32) -> Fly {
    let t = flight.passed();
    let known = flight.place.get();
    let (seen, thing) = match &message.media {
        Some(media) => {
            let value = anim::ease_out_quint(t);
            (((value - AROUND) / (1. - AROUND)).max(0.), Some(sticker(&flight, media, context)))
        }
        None => {
            let mix = if known.is_some() { (t / FADE).min(1.) } else { 0. };
            let text = || {
                div()
                    .w(flight.from.size.width)
                    .line_height(px(18.))
                    .text_color(c("historyComposeAreaFg"))
                    .opacity(1. - mix)
                    .child(emoji::text(&message.text))
                    .into_any_element()
            };
            (mix, (mix < 1.).then(text))
        }
    };
    let row = div().w_full().opacity(seen).child(row).into_any_element();
    Fly { flight, row: Some(row), high: px(0.), thing, side: Size::default(), width }
}

fn sticker(flight: &Flight, media: &Media, context: &RowContext) -> AnyElement {
    let place = flight.place.get().map_or(flight.from.size, |place| place.size);
    let (w, h) = (place.width.as_f32(), place.height.as_f32());
    let whole = (w * context.scale, h * context.scale);
    let frame = media.motion.and_then(|file| context.motions.show(file, context.files.get(&file)?, whole));
    let picture = frame.map(img).or_else(|| context.files.get(&media.file).map(|path| img(path.clone())));
    // Content::drawContent: from the height it had where it was chosen
    let least = flight.from.size.height.as_f32() / h;
    let grown = least + (1. - least) * anim::ease_out_quint(flight.passed());
    div().w(px(w * grown)).h(px(h * grown)).children(picture.map(|el| el.size_full())).into_any_element()
}

/// It takes its room in the chat step by step and is drawn over everything,
/// for it begins outside of the list.
pub struct Fly {
    flight: Rc<Flight>,
    row: Option<AnyElement>,
    high: Pixels,
    /// What is seen from the beginning: the words of the field or the sticker
    thing: Option<AnyElement>,
    side: Size<Pixels>,
    width: f32,
}

impl Element for Fly {
    type RequestLayoutState = ();
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, ()) {
        let room = size(AvailableSpace::Definite(px(self.width)), AvailableSpace::MinContent);
        self.high = self.row.as_mut().map_or(px(0.), |row| row.layout_as_root(room, window, cx).height);
        self.side = self.thing.as_mut().map(|thing| thing.layout_as_root(AvailableSpace::min_size(), window, cx)).unwrap_or_default();
        window.request_animation_frame();
        if !self.flight.sticker && self.high > px(HIGHEST) {
            self.flight.refused.set(true);
        }
        // RevealHeight, and st::itemRevealDuration with easeOutCirc
        let t = self.flight.passed();
        let share = if self.flight.sticker { anim::ease_out_circ(t) } else { rise(t) };
        let mut style = Style::default();
        style.size.width = px(self.width).into();
        style.size.height = (self.high * share).into();
        style.flex_shrink = 0.;
        (window.request_layout(style, [], cx), ())
    }

    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut (),
        window: &mut Window,
        _: &mut App,
    ) {
        let flight = &self.flight;
        // Where it comes to rest: the chat above it still moves up.
        let rest = point(bounds.left(), bounds.bottom() - self.high);
        let (across, down) = flight.way();
        let on = |from: Point<Pixels>, to: Point<Pixels>| {
            point(from.x + (to.x - from.x) * across, from.y + (to.y - from.y) * down)
        };
        let (row, thing) = match flight.place.get() {
            None if flight.sticker => (rest, flight.from.center() - self.half()),
            None => (rest, flight.from.origin),
            Some(place) if flight.sticker => {
                let to = rest + place.center();
                let at = on(flight.from.center(), to);
                (rest + (at - to), at - self.half())
            }
            Some(place) => {
                let to = rest + place.origin;
                let at = on(flight.from.origin, to);
                (rest + (at - to), at)
            }
        };
        flight.row.set(Some(row));
        for (element, at) in [(self.row.take(), row), (self.thing.take(), thing)] {
            if let Some(element) = element {
                window.defer_draw(element, at, 0, None);
            }
        }
    }

    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut (),
        _: &mut (),
        _: &mut Window,
        _: &mut App,
    ) {
    }
}

impl Fly {
    fn half(&self) -> Point<Pixels> {
        point(self.side.width / 2., self.side.height / 2.)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::messages::rich::{Entity, Kind};

    #[test]
    fn a_text_rises_as_the_curve_of_telegram_does() {
        let near = |a: f32, b: f32| (a - b).abs() < 0.01;
        assert!(near(rise(0.), 0.) && near(rise(1.), 1.));
        // cubic-bezier(0.25, 0.1, 0.25, 1), the `ease` of the web
        assert!(near(rise(0.5), 0.8024) && near(rise(0.25), 0.4085));
    }

    #[test]
    fn only_what_was_written_or_pressed_lately_flies() {
        let sending = Sending::default();
        let now = Instant::now();
        let text = Message { out: true, text: "Привет".into(), ..Message::default() };
        assert!(sending.from(&text, now).is_none());
        sending.field.set(Some((Bounds::default(), now)));
        assert!(sending.from(&text, now).is_some());
        assert!(sending.from(&text, now + Duration::from_secs(2)).is_none());
        assert!(sending.from(&Message { out: false, ..text.clone() }, now).is_none());
        assert!(sending.from(&Message { text: "😀".into(), ..text.clone() }, now).is_none());
        // Its words would be read on their way.
        let hidden = Entity { range: 0..text.text.len(), kind: Kind::Spoiler };
        assert!(sending.from(&Message { entities: vec![hidden], ..text }, now).is_none());
    }
}
