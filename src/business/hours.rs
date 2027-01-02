//! When a company is open: settings_working_hours.cpp, and how the hours of a
//! week are cut into days: data_business_common.cpp.
//!
//! Everything here is in minutes from the beginning of Monday on the clocks of
//! the company. Nothing is ever moved to the time zone of this computer: what
//! was written for nine in the morning stays nine in the morning when the
//! clocks are turned, and it is Telegram that knows what this means elsewhere.

use super::{Ask, Draft, Form, explained, pick};
use crate::{
    kit::{
        boxes::Dialog,
        lang::{t, tf},
        theme::c,
    },
    settings::window::{Wheel, choice, gap, note, plain_row, row, split_row, toggle, wheels},
    telegram::model,
    ui::{Rustgram, list_room},
};
use gpui::{AnyElement, Context, Div, ScrollHandle, Window, div, prelude::*, px};
use tdlib_rs::{enums, functions, types};

pub const DAY: i32 = 24 * 60;
const WEEK: i32 = 7 * DAY;
/// kInNextDayMax: what ends so late still belongs to the evening before.
const NEXT: i32 = 6 * 60;

/// From when to when
pub type Span = (i32, i32);

const DAYS: [&str; 7] = [
    "lng_hours_monday", "lng_hours_tuesday", "lng_hours_wednesday", "lng_hours_thursday", "lng_hours_friday",
    "lng_hours_saturday", "lng_hours_sunday",
];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Hours {
    pub shown: bool,
    pub zone: String,
    pub week: Vec<Span>,
}

impl Hours {
    pub fn read(from: Option<&types::BusinessOpeningHours>) -> Self {
        let Some(from) = from else { return Self::default() };
        let week = normal(from.opening_hours.iter().map(|span| (span.start_minute, span.end_minute)).collect());
        Self { shown: !week.is_empty(), zone: from.time_zone_id.clone(), week }
    }

    /// What is chosen here on top of what was changed on another device since `first`
    // ponytail: the week is one thing; days that were changed in both places
    // would have to be told apart to keep both.
    pub fn joined(&self, first: &Self, other: &Self) -> Self {
        Self {
            shown: pick(&self.shown, &first.shown, &other.shown),
            zone: pick(&self.zone, &first.zone, &other.zone),
            week: pick(&self.week, &first.week, &other.week),
        }
    }

    /// What Telegram is given. Hours that are not shown, or a week without any,
    /// are no hours at all.
    pub fn wire(&self) -> Option<types::BusinessOpeningHours> {
        let span = |(start_minute, end_minute): &Span| types::BusinessOpeningHoursInterval {
            start_minute: *start_minute,
            end_minute: *end_minute,
        };
        (self.shown && !self.week.is_empty()).then(|| types::BusinessOpeningHours {
            time_zone_id: self.zone.clone(),
            opening_hours: normal(self.week.clone()).iter().map(span).collect(),
        })
    }
}

/// What two spans share
fn both(a: Span, b: Span) -> Option<Span> {
    let shared = (a.0.max(b.0), a.1.min(b.1));
    (shared.0 < shared.1).then_some(shared)
}

fn moved((start, end): Span, by: i32) -> Span {
    (start + by, end + by)
}

/// SortAndMerge: spans that touch are one.
fn merged(mut all: Vec<Span>) -> Vec<Span> {
    all.retain(|(start, end)| start < end);
    all.sort_unstable();
    let mut list: Vec<Span> = Vec::new();
    for span in all {
        match list.last_mut() {
            Some(last) if span.0 <= last.1 => last.1 = last.1.max(span.1),
            _ => list.push(span),
        }
    }
    list
}

/// WorkingIntervals::normalized. The night from Sunday to Monday is the
/// beginning of the week.
pub fn normal(all: Vec<Span>) -> Vec<Span> {
    let mut list = merged(all);
    while let Some(last) = list.last_mut() {
        let Some(tail) = both(*last, (WEEK, WEEK + DAY)) else { break };
        last.1 = tail.0;
        if last.0 >= last.1 {
            list.pop();
        }
        list.insert(0, moved(tail, -WEEK));
    }
    merged(list)
}

/// ExtractDayIntervals: the hours of one day, in minutes of that day. A night
/// that ends before six belongs to the day before, and goes on past `DAY`.
pub fn day_of(week: &[Span], day: i32) -> Vec<Span> {
    let mut list = Vec::new();
    for span in week {
        // The same week, the next one and the one before
        for from in [day, day + 7, day - 7] {
            let around = ((from - 1) * DAY, (from + 2) * DAY);
            list.extend(both(*span, around).map(|part| moved(part, -from * DAY)));
        }
    }
    let mut list = normal(list);
    list.retain(|(start, end)| *end > 0 && *start < DAY);
    if let Some(last) = list.last_mut() {
        if last.0 <= 0 && last.1 >= DAY {
            *last = (0, DAY);
        } else if last.1 > DAY + NEXT {
            last.1 = DAY;
        }
    }
    if let Some(first) = list.first().copied().filter(|first| first.0 <= 0) {
        let yesterday = first.0 < 0 && first.1 <= NEXT && first.0 > -DAY;
        match both(first, (0, DAY)).filter(|_| !yesterday) {
            Some(today) => list[0] = today,
            None => drop(list.remove(0)),
        }
    }
    list
}

/// IsFullOpen: 00:00-23:59 is the whole day too.
fn is_full(day: &[Span]) -> bool {
    matches!(day.first(), Some((0, end)) if *end == DAY - 1 || *end == DAY)
}

/// RemoveDayIntervals: the week without this day. What a day shows is what goes
/// with it: its own night up to six in the morning, and not the one before.
/// Telegram Desktop leaves that night to the next morning, and forgets
/// everything after the day when the hours around it have no break.
fn without(week: &[Span], day: i32) -> Vec<Span> {
    let mut week = normal(week.to_vec());
    // The night from Sunday is whole again.
    let night = week.first().copied().filter(|first| first.0 == 0 && first.1 <= NEXT);
    if let (Some(night), Some(last)) = (night, week.last_mut())
        && last.1 == WEEK
        && last.0 > WEEK - DAY
    {
        last.1 += night.1;
        week.remove(0);
    }
    let (start, end) = (day * DAY, (day + 1) * DAY);
    let mut list = Vec::new();
    for span in week {
        let outside = span.1 <= start || span.0 >= end;
        let last_night = span.0 > start - DAY && span.0 < start && span.1 <= start + NEXT;
        if outside || last_night {
            list.push(span);
            continue;
        }
        let own_night = span.0 > start && span.1 <= end + NEXT;
        list.extend(both(span, (0, start)));
        list.extend(both(span, (end, WEEK + DAY)).filter(|_| !own_night));
    }
    normal(list)
}

/// ReplaceDayIntervals
pub fn replaced(week: &[Span], day: i32, by: &[Span]) -> Vec<Span> {
    let mut week = without(week, day);
    week.extend(by.iter().map(|span| moved(*span, day * DAY)));
    normal(week)
}

fn digits(minutes: i32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// FormatDayTime: `midnight` says whether the end of the day is the next one.
fn clock(at: i32, midnight: bool) -> String {
    match at - DAY {
        0 if !midnight => digits(0),
        late if late >= 0 => tf("lng_hours_next_day", &[("time", &digits(late))]),
        _ => digits(at),
    }
}

/// What the row of a day says
fn day_words(day: &[Span]) -> String {
    if day.is_empty() {
        return t("lng_hours_closed").into();
    }
    if is_full(day) {
        return t("lng_hours_open_full").into();
    }
    let span = |(start, end): &Span| format!("{} - {}", clock(*start, false), clock(*end, false));
    day.iter().map(span).collect::<Vec<_>>().join(", ")
}

/// Where the next hours of a day may begin, and until when they last at first
fn next_hours(day: &[Span]) -> Option<Span> {
    let Some((_, last)) = day.last() else { return Some((8 * 60, 20 * 60)) };
    let from = (last + 30).min(DAY - 30).max(last + 1);
    (last + 1 < DAY).then_some((from, from + 4 * 60))
}

/// Between what the beginning or the end of the hours `at` can be: after the
/// ones before and ahead of the ones after
fn limits(day: &[Span], at: usize, end: bool) -> Span {
    let least = if at == 0 { 0 } else { day[at - 1].1 + 1 };
    let most = day.get(at + 1).map_or(DAY + NEXT, |next| next.0 - 1);
    match end {
        false => (least, least.max(day[at].1 - 1)),
        true => (most.min(day[at].0 + 1), most),
    }
}

/// EditTimeBox: an hour and a minute, of which only those between `low` and
/// `high` are there
#[derive(Clone)]
pub struct Time {
    /// Which hours of the day it is about, and whether it is their end
    at: usize,
    end: bool,
    low: i32,
    high: i32,
    /// The first minute that the second wheel has
    first: i32,
    wheels: [Wheel; 2],
}

impl Time {
    fn new(day: &[Span], at: usize, end: bool) -> Self {
        let (low, high) = limits(day, at, end);
        let now = if end { day[at].1 } else { day[at].0 }.clamp(low, high);
        let (first, last) = Self::minutes(low, high, now / 60);
        let hours = Wheel::new((high / 60 - low / 60 + 1) as usize, (now / 60 - low / 60) as usize);
        let minutes = Wheel::new((last - first + 1) as usize, (now % 60 - first) as usize);
        Self { at, end, low, high, first, wheels: [hours, minutes] }
    }

    /// The minutes that an hour has between the limits
    fn minutes(low: i32, high: i32, hour: i32) -> Span {
        (if hour == low / 60 { low % 60 } else { 0 }, if hour == high / 60 { high % 60 } else { 59 })
    }

    fn hour(&self) -> i32 {
        self.low / 60 + self.wheels[0].index() as i32
    }

    fn value(&self) -> i32 {
        (self.hour() * 60 + self.first + self.wheels[1].index() as i32).clamp(self.low, self.high)
    }

    pub fn turn(&mut self, which: usize, change: impl FnOnce(&mut Wheel)) {
        let was = self.first + self.wheels[1].index() as i32;
        change(&mut self.wheels[which]);
        let (first, last) = Self::minutes(self.low, self.high, self.hour());
        // The same minute stays in the middle where the hour has it.
        if first != self.first {
            self.wheels[1] = Wheel::new((last - first + 1) as usize, (was - first).max(0) as usize);
            self.first = first;
        } else {
            self.wheels[1].fit((last - first + 1) as usize);
        }
    }
}

/// FormatTimeHour: «Next day 02» for what is past midnight
fn hour_words(hour: i32) -> String {
    let part = |hour: i32| format!("{hour:02}");
    if hour < 24 {
        return part(hour);
    }
    let time = part(hour - 24);
    let words = tf("lng_hours_on_next_day", &[("time", &time)]);
    words.find(&time).map_or(words.clone(), |at| words[..at + time.len()].into())
}

/// TimezoneFullName
fn zone_words(zone: &types::TimeZone) -> String {
    let (away, sign) = (zone.utc_time_offset.abs(), if zone.utc_time_offset < 0 { '-' } else { '+' });
    format!("(UTC{sign}{}:{:02}) {}", away / 3600, away % 3600 / 60, zone.name)
}

/// FindClosestTimezoneId: the zone whose clocks show what those here show now.
/// Half a day round the world is as far as it goes.
fn closest(zones: &[types::TimeZone], offset: i64) -> Option<&types::TimeZone> {
    let far = |zone: &types::TimeZone| {
        let apart = (zone.utc_time_offset as i64 - offset).rem_euclid(86400);
        apart.min(86400 - apart)
    };
    zones.iter().min_by_key(|zone| far(zone))
}

pub fn demo_zones() -> Vec<types::TimeZone> {
    let zone = |id: &str, name: &str, hours: f32| types::TimeZone {
        id: id.into(),
        name: name.into(),
        utc_time_offset: (hours * 3600.) as i32,
    };
    vec![
        zone("America/New_York", "New York", -5.),
        zone("America/Sao_Paulo", "São Paulo", -3.),
        zone("Europe/London", "London", 0.),
        zone("Europe/Berlin", "Berlin", 1.),
        zone("Europe/Madrid", "Madrid", 1.),
        zone("Europe/Kyiv", "Kyiv", 2.),
        zone("Asia/Dubai", "Dubai", 4.),
        zone("Asia/Kolkata", "Kolkata", 5.5),
        zone("Asia/Tokyo", "Tokyo", 9.),
    ]
}

impl Rustgram {
    fn business_hours(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Hours)) {
        self.business_edit(cx, |form| {
            if let Form::Hours(hours) = form {
                change(hours)
            }
        });
    }

    /// The zones that Telegram knows. A company without one is where this
    /// computer is.
    pub fn business_zones(&mut self, cx: &mut Context<Self>) {
        if !self.business.zones.is_empty() {
            return self.business_zone_found(cx);
        }
        let Some(client) = self.client() else {
            self.business.zones = demo_zones();
            return self.business_zone_found(cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_time_zones(client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(enums::TimeZones::TimeZones(mut found)) => {
                    found.time_zones.sort_by(|a, b| (a.utc_time_offset, &a.name).cmp(&(b.utc_time_offset, &b.name)));
                    this.business.zones = found.time_zones;
                    this.business_zone_found(cx);
                }
                Err(error) => this.business_failed(explained(&error), cx),
            });
        })
        .detach();
    }

    fn business_zone_found(&mut self, cx: &mut Context<Self>) {
        let zones = &self.business.zones;
        let here = closest(zones, model::utc_offset(model::now())).map(|zone| zone.id.clone()).unwrap_or_default();
        if let Some(Draft { first: Form::Hours(first), now: Form::Hours(now), .. }) = &mut self.business.draft {
            // It is not the user who has changed it.
            for hours in [first, now] {
                if !zones.iter().any(|zone| zone.id == hours.zone) {
                    hours.zone = here.clone();
                }
            }
        }
        cx.notify();
    }

    pub fn business_hours_page(&self, hours: &Hours, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![note(t("lng_hours_about")).pt(px(14.)).into_any_element()];
        let shown = hours.shown;
        rows.push(
            toggle("business-hours-show", t("lng_hours_show"), shown)
                .on_click(cx.listener(move |this, _, _, cx| this.business_hours(cx, |hours| hours.shown = !shown)))
                .into_any_element(),
        );
        if !shown {
            return rows;
        }
        rows.push(gap().into_any_element());
        const IDS: [&str; 7] = [
            "business-day-1", "business-day-2", "business-day-3", "business-day-4", "business-day-5", "business-day-6",
            "business-day-7",
        ];
        for (day, id) in IDS.into_iter().enumerate() {
            let today = day_of(&hours.week, day as i32);
            let open = !today.is_empty();
            let about = day_words(&today);
            let turn = cx.listener(move |this, _: &gpui::ClickEvent, _, cx| {
                let by: &[Span] = if open { &[] } else { &[(0, DAY)] };
                this.business_hours(cx, |hours| hours.week = replaced(&hours.week, day as i32, by));
            });
            rows.push(
                split_row(id, t(DAYS[day]), about, open, turn)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        let ask = Ask::Day { day, spans: today.clone() };
                        this.ask(Dialog::Business(Box::new(ask)), window, cx)
                    }))
                    .into_any_element(),
            );
        }
        rows.push(gap().into_any_element());
        let zone = self.business.zones.iter().find(|zone| zone.id == hours.zone);
        rows.push(
            row("business-zone", t("lng_hours_time_zone"), zone.map(zone_words).unwrap_or_default())
                .on_click(cx.listener(|this, _, window, cx| {
                    // Without the list there is nothing to choose from yet.
                    if this.business.zones.is_empty() {
                        return this.business_zones(cx);
                    }
                    let scroll = ScrollHandle::new();
                    if let Some(Draft { now: Form::Hours(hours), .. }) = &this.business.draft {
                        let at = this.business.zones.iter().position(|zone| zone.id == hours.zone).unwrap_or(0);
                        // Three rows above it, so that it is not at the very top
                        scroll.scroll_to_top_of_item(at.saturating_sub(3));
                    }
                    this.ask(Dialog::Business(Box::new(Ask::Zone { scroll })), window, cx)
                }))
                .into_any_element(),
        );
        rows
    }

    pub fn business_zone_box(&self, scroll: &ScrollHandle, cx: &mut Context<Self>) -> Div {
        let now = match &self.business.draft {
            Some(Draft { now: Form::Hours(hours), .. }) => hours.zone.as_str(),
            _ => "",
        };
        let rows = self.business.zones.iter().enumerate().map(|(at, zone)| {
            let id = zone.id.clone();
            choice(format!("zone-{at}"), zone_words(zone), id == now).on_click(cx.listener(move |this, _, window, cx| {
                let id = id.clone();
                this.business_hours(cx, |hours| hours.zone = id);
                this.close_dialog(window, cx);
            }))
        });
        div().mx(px(-24.)).relative().child(
            div()
                .id("business-zones")
                .h(px(list_room(160., 364.)))
                .overflow_y_scroll()
                .track_scroll(scroll)
                .children(rows),
        )
        .child(crate::kit::scroll::bar(scroll))
    }

    /// EditDayBox
    pub fn business_day_box(&self, spans: &[Span], cx: &mut Context<Self>) -> Div {
        let mut rows: Vec<AnyElement> = Vec::new();
        for (at, span) in spans.iter().enumerate() {
            let time = |name: &'static str, end: bool, value: i32| {
                let id = format!("business-{}-{at}", if end { "closes" } else { "opens" });
                row(id, t(name), clock(value, true)).on_click(cx.listener(move |this, _, window, cx| {
                    let Some(Ask::Day { spans, .. }) = this.business_ask() else { return };
                    let time = Time::new(spans, at, end);
                    this.ask(Dialog::Business(Box::new(Ask::Time(time))), window, cx)
                }))
            };
            rows.push(time("lng_hours_opening", false, span.0).into_any_element());
            rows.push(time("lng_hours_closing", true, span.1).into_any_element());
            rows.push(
                plain_row(format!("business-drop-{at}"))
                    .text_color(c("attentionButtonFg"))
                    .child(t("lng_hours_remove"))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(Ask::Day { spans, .. }) = this.business_ask() {
                            spans.remove(at);
                        }
                        cx.notify();
                    }))
                    .into_any_element(),
            );
            rows.push(gap().into_any_element());
        }
        rows.extend(next_hours(spans).map(|next| {
            plain_row("business-more-hours")
                .text_color(c("windowActiveTextFg"))
                .child(t("lng_hours_add_button"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Ask::Day { spans, .. }) = this.business_ask() {
                        spans.push(next);
                    }
                    cx.notify();
                }))
                .into_any_element()
        }));
        rows.push(note(t("lng_hours_about_day")).into_any_element());
        let list = div().id("business-day").max_h(px(list_room(160., 420.))).overflow_y_scroll().children(rows);
        div().mx(px(-24.)).child(crate::kit::scroll::scrolled("business-day-scroll", list, |bar| bar.solid().edges()))
    }

    pub fn business_time_box(&self, time: &Time, cx: &mut Context<Self>) -> Div {
        let (from, first) = (time.low / 60, time.first);
        wheels(vec![
            self.wheel(0, 0.5, &time.wheels[0], move |at| hour_words(from + at as i32), cx),
            self.wheel(1, 0.5, &time.wheels[1], move |at| format!("{:02}", first + at as i32), cx),
        ])
    }

    /// The day gets the time that was chosen over it.
    pub fn business_time_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ask::Time(time)) = self.business_ask() else { return };
        let (at, end, value) = (time.at, time.end, time.value());
        self.close_dialog(window, cx);
        if let Some(Ask::Day { spans, .. }) = self.business_ask() {
            if let Some(span) = spans.get_mut(at) {
                *(if end { &mut span.1 } else { &mut span.0 }) = value;
            }
            *spans = merged(std::mem::take(spans));
        }
        cx.notify();
    }

    pub fn business_day_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Ask::Day { day, spans }) = self.business_ask() else { return };
        let (day, spans) = (*day as i32, spans.clone());
        self.business_hours(cx, |hours| hours.week = replaced(&hours.week, day, &spans));
        self.close_dialog(window, cx);
    }
}

/// The names of the days, for the title of a box
pub fn day_title(day: usize) -> &'static str {
    t(DAYS[day])
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Hours of a day of the week
    fn at(day: i32, from: i32, to: i32) -> Span {
        (day * DAY + from * 60, day * DAY + to * 60)
    }

    #[test]
    fn hours_that_touch_are_one() {
        assert_eq!(normal(vec![at(0, 12, 18), at(0, 9, 12), (5, 5)]), [at(0, 9, 18)]);
        // A night from Sunday to Monday is the beginning of the week, joined
        // with what is there.
        assert_eq!(normal(vec![at(6, 20, 26), at(0, 2, 10)]), [at(0, 0, 10), at(6, 20, 24)]);
    }

    #[test]
    fn a_night_belongs_to_the_evening_before() {
        let week = normal(vec![at(0, 20, 28), at(6, 20, 26)]);
        assert_eq!(day_of(&week, 0), [(20 * 60, 28 * 60)]);
        assert!(day_of(&week, 1).is_empty());
        // Over the end of the week
        assert_eq!(day_of(&week, 6), [(20 * 60, 26 * 60)]);
        // Not when it ends after six
        let week = vec![at(0, 20, 31)];
        assert_eq!(day_of(&week, 0), [(20 * 60, DAY)]);
        assert_eq!(day_of(&week, 1), [(0, 7 * 60)]);
    }

    #[test]
    fn a_week_without_a_break_can_lose_one_day() {
        let week = vec![(0, WEEK)];
        for day in 0..7 {
            assert!(is_full(&day_of(&week, day)), "{day}");
            let left = replaced(&week, day, &[]);
            for other in 0..7 {
                assert_eq!(day_of(&left, other).is_empty(), other == day, "{day} {other}");
            }
        }
        assert!(is_full(&[(0, DAY - 1)]) && !is_full(&[(0, DAY - 2)]) && !is_full(&[]));
    }

    #[test]
    fn another_day_keeps_the_nights_around_it() {
        // Friday and Sunday until two
        let week = normal(vec![at(4, 20, 26), at(5, 10, 16), at(6, 20, 26)]);
        let week = replaced(&week, 5, &[(12 * 60, 14 * 60)]);
        assert_eq!(day_of(&week, 4), [(20 * 60, 26 * 60)]);
        assert_eq!(day_of(&week, 5), [(12 * 60, 14 * 60)]);
        // A closed Monday does not shut the night of Sunday.
        let week = replaced(&week, 0, &[]);
        assert_eq!(day_of(&week, 6), [(20 * 60, 26 * 60)]);
        // A closed Sunday takes its night along.
        let week = replaced(&week, 6, &[]);
        assert!(day_of(&week, 6).is_empty() && day_of(&week, 0).is_empty());
        // So does any other day, and nothing is left for the morning after it.
        let week = replaced(&week, 4, &[(20 * 60, 23 * 60)]);
        assert_eq!(day_of(&week, 4), [(20 * 60, 23 * 60)]);
        assert_eq!(day_of(&week, 5), [(12 * 60, 14 * 60)]);
    }

    #[test]
    fn what_is_sent_comes_back_the_same() {
        let hours = Hours { shown: true, zone: "Europe/Kyiv".into(), week: normal(vec![at(0, 9, 18), at(6, 20, 26)]) };
        let sent = hours.wire().unwrap();
        // Telegram takes them from the beginning of the week to its end.
        assert!(sent.opening_hours.iter().all(|span| span.start_minute >= 0 && span.end_minute <= WEEK));
        assert_eq!(Hours::read(Some(&sent)), hours);
        // Hours that are hidden are not sent, and neither is an empty week.
        assert_eq!(Hours { shown: false, ..hours.clone() }.wire(), None);
        assert_eq!(Hours { week: Vec::new(), ..hours }.wire(), None);
    }

    #[test]
    fn times_are_told_as_people_say_them() {
        assert_eq!(day_words(&[]), "Закрыто");
        assert_eq!(day_words(&[(0, DAY)]), "Круглосуточно");
        assert_eq!(day_words(&[(9 * 60, 13 * 60), (14 * 60, DAY)]), "09:00 - 13:00, 14:00 - 00:00");
        assert!(clock(DAY, true).contains("00:00") && clock(DAY, true) != "00:00");
        assert!(clock(26 * 60, false).contains("02:00") && clock(26 * 60, false) != "02:00");
        assert!(hour_words(23) == "23" && hour_words(25).ends_with("01"));
    }

    #[test]
    fn a_time_stays_between_its_neighbours() {
        let day = [(9 * 60, 13 * 60), (14 * 60 + 30, 18 * 60)];
        assert_eq!(limits(&day, 0, false), (0, 13 * 60 - 1));
        assert_eq!(limits(&day, 0, true), (9 * 60 + 1, 14 * 60 + 29));
        assert_eq!(limits(&day, 1, false), (13 * 60 + 1, 18 * 60 - 1));
        assert_eq!(limits(&day, 1, true), (14 * 60 + 31, DAY + NEXT));
        let mut time = Time::new(&day, 0, true);
        assert_eq!(time.value(), 13 * 60);
        // To the last hour, which has half of its minutes
        time.turn(0, |wheel| wheel.turn(5));
        time.turn(1, |wheel| wheel.turn(59));
        assert_eq!(time.value(), 14 * 60 + 29);
        // And to the first one, which has none before one past nine
        time.turn(0, |wheel| wheel.turn(-9));
        time.turn(1, |wheel| wheel.turn(-59));
        assert_eq!(time.value(), 9 * 60 + 1);
        assert_eq!(next_hours(&day), Some((18 * 60 + 30, 22 * 60 + 30)));
        assert_eq!(next_hours(&[(0, DAY)]), None);
        assert_eq!(next_hours(&[]), Some((8 * 60, 20 * 60)));
    }

    #[test]
    fn the_zone_is_found_by_the_clock_of_today() {
        let mut zones = demo_zones();
        assert_eq!(closest(&zones, 3600).unwrap().id, "Europe/Berlin");
        // In summer Telegram tells of other offsets, and so does Windows.
        for zone in zones.iter_mut().filter(|zone| zone.id.starts_with("Europe")) {
            zone.utc_time_offset += 3600;
        }
        assert_eq!(closest(&zones, 7200).unwrap().id, "Europe/Berlin");
        // Eleven and a half hours behind are twelve and a half ahead.
        assert_eq!(closest(&zones, -11 * 3600 - 1800).unwrap().id, "Asia/Tokyo");
        assert!(closest(&[], 0).is_none());
        assert_eq!(zone_words(&demo_zones()[7]), "(UTC+5:30) Kolkata");
    }
}
