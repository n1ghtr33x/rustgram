//! One chart of the statistics: how it is read, which part of it is shown and
//! how it is drawn. statistics/chart_widget.cpp and statistics/view/*.cpp.

use crate::{
    kit::{lang::{t, tf}, theme::c},
    messages::interact::short_count,
    telegram::model,
};
use gpui::{Bounds, ContentMask, Hsla, PathBuilder, Pixels, Window, fill, point, px, size};
use serde_json::Value;
use std::{collections::BTreeSet, f64::consts::PI, rc::Rc};

/// statisticsChartHeight, and what the numbers above and the dates below take
/// of it: chartAreaRect
pub const HEIGHT: f32 = 200.;
pub const ABOVE: f32 = 18.;
pub const BELOW: f32 = 22.;
/// statisticsChartFooterHeight, statisticsChartFooterSideWidth and
/// statisticsChartFooterBetweenSide
pub const FOOT: f32 = 42.;
pub const SIDE: f32 = 10.;
const BETWEEN: f32 = 5.;
const DAY: i64 = 86_400_000;
/// kCircleSizeRatio and statisticsPieChartPartOffset
const CIRCLE: f32 = 0.42;
const APART: f32 = 8.;
/// kLimitLength: how many points are around the one that is stepped into
const AROUND: usize = 8;

/// ChartViewType
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Lines,
    /// Two lines whose numbers have little in common, each with its own scale
    Double,
    /// A line that goes in steps
    Steps,
    /// One on top of the other
    Bars,
    /// Parts of the whole
    Shares,
}

#[derive(Debug)]
pub struct Line {
    pub name: String,
    pub color: &'static str,
    pub values: Vec<f64>,
}

#[derive(Debug)]
pub struct Chart {
    /// The key of its name
    pub title: &'static str,
    pub kind: Kind,
    /// Milliseconds of Unix time, or hours and days of the week
    pub times: Vec<i64>,
    pub lines: Vec<Line>,
    /// A point is a whole week.
    pub week: bool,
    /// Whether a part of it can be chosen
    pub foot: bool,
    /// What is asked with to see what is inside of a point
    pub token: String,
}

/// A chart and what the user looks at in it
#[derive(Clone)]
pub struct View {
    pub chart: Rc<Chart>,
    /// The part that is chosen under the chart, from 0 to 1
    pub range: (f32, f32),
    /// Lines that are switched off
    pub hidden: BTreeSet<usize>,
    /// The point whose numbers are shown, or the line in a pie
    pub picked: Option<usize>,
    /// The points among which the range is while the shares are a pie, and the
    /// range there was before
    pub pie: Option<((usize, usize), (f32, f32))>,
}

/// What is under the mouse in the bar with the range
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grip {
    Left,
    Right,
    Middle,
}

fn color(text: &str) -> &'static str {
    match text.split('#').next().unwrap_or_default().to_lowercase().as_str() {
        "blue" => "statisticsChartLineBlue",
        "green" => "statisticsChartLineGreen",
        "red" => "statisticsChartLineRed",
        "golden" => "statisticsChartLineGolden",
        "lightblue" => "statisticsChartLineLightblue",
        "lightgreen" => "statisticsChartLineLightgreen",
        "orange" => "statisticsChartLineOrange",
        "indigo" => "statisticsChartLineIndigo",
        "purple" => "statisticsChartLinePurple",
        "cyan" => "statisticsChartLineCyan",
        _ => "windowActiveTextFg",
    }
}

/// Reads a chart as Telegram's servers describe it: StatisticalChartFromJSON.
pub fn read(title: &'static str, kind: Kind, json: &str, token: String) -> Option<View> {
    let json: Value = serde_json::from_str(json).ok()?;
    let (mut times, mut lines) = (Vec::new(), Vec::new());
    let mut hidden = BTreeSet::new();
    for column in json["columns"].as_array()? {
        let column = column.as_array()?;
        let key = column.first()?.as_str()?;
        let values = column[1..].iter().map(|value| value.as_f64().unwrap_or(0.));
        if key == "x" {
            times = values.map(|value| value as i64).collect();
            continue;
        }
        if json["hidden"].as_array().is_some_and(|hidden| hidden.iter().any(|one| one == key)) {
            hidden.insert(lines.len());
        }
        lines.push(Line {
            name: json["names"][key].as_str().unwrap_or_default().replace('-', "—"),
            color: color(json["colors"][key].as_str().unwrap_or_default()),
            values: values.map(f64::round).collect(),
        });
    }
    let whole = !times.is_empty() && lines.iter().all(|line| line.values.len() == times.len());
    if lines.is_empty() || !whole {
        return None;
    }
    // One of its lines is always seen.
    if hidden.len() == lines.len() {
        hidden.clear();
    }
    let week = json["xTooltipFormatter"].as_str().is_some_and(|format| format.contains("'week'"));
    let foot = json["subchart"]["show"].as_bool().unwrap_or(true) && times.len() > 1;
    // With one line there is nothing to compare.
    let kind = if kind == Kind::Double && lines.len() != 2 { Kind::Lines } else { kind };
    let chart = Chart { title, kind, times, lines, week, foot, token };
    let zoom = json["subchart"]["defaultZoom"].as_array().filter(|_| foot);
    let end = |value: Option<&Value>, or: f32| {
        let time = value.and_then(Value::as_f64)? as i64;
        chart.times.iter().position(|one| *one == time).map(|at| chart.across(at) as f32).or(Some(or))
    };
    let from = zoom.and_then(|zoom| end(zoom.first(), 0.)).unwrap_or(0.);
    let to = zoom.and_then(|zoom| end(zoom.last(), 1.)).unwrap_or(1.);
    let range = if from < to { (from, to) } else { (0., 1.) };
    Some(View { chart: Rc::new(chart), range, hidden, picked: None, pie: None })
}

fn day_month(days: i64) -> String {
    let (_, month, day) = model::civil(days);
    tf("lng_stats_day_month", &[("days_count", &day.to_string()), ("month", month_small(month))])
}

fn month_small(month: u32) -> &'static str {
    const KEYS: [&str; 12] = [
        "lng_month1_small", "lng_month2_small", "lng_month3_small", "lng_month4_small", "lng_month5_small",
        "lng_month6_small", "lng_month7_small", "lng_month8_small", "lng_month9_small", "lng_month10_small",
        "lng_month11_small", "lng_month12_small",
    ];
    t(KEYS[month as usize - 1])
}

/// LangDayMonthYear. The days of the servers are those of Greenwich.
pub fn date(seconds: i64) -> String {
    let (year, month, day) = model::civil(seconds.div_euclid(86_400));
    let (day, year) = (day.to_string(), year.to_string());
    tf("lng_stats_day_month_year", &[("days_count", &day), ("month", month_small(month)), ("year", &year)])
}

/// 12 345
pub fn spaced(value: f64) -> String {
    let digits = (value.round() as i64).to_string();
    let mut text = String::new();
    for (i, digit) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push('\u{a0}');
        }
        text.push(digit);
    }
    text
}

/// Where the lines of the scale are: ChartRulersData.
fn rulers(low: f64, high: f64) -> Vec<f64> {
    let span = high - low;
    let (count, step) = if span <= 0. {
        return vec![low - 1., low, low + 1.];
    } else if span < 6. {
        (span as i64 + 1, 1.)
    } else if span < 12. {
        (span as i64 / 2 + span as i64 % 2 + 1, 2.)
    } else {
        (6, span / 5.)
    };
    (0..count.max(2)).map(|at| low + (at as f64 * step).floor()).collect()
}

fn mix(from: f32, to: f32, part: f32) -> f32 {
    from + (to - from) * part
}

impl Chart {
    fn step(&self) -> i64 {
        self.times.get(1).map_or(DAY, |next| (next - self.times[0]).max(1))
    }

    /// Where a point is, from 0 to 1
    fn across(&self, at: usize) -> f64 {
        let (first, last) = (self.times[0], self.times[self.times.len() - 1]);
        if first == last { 1. } else { (self.times[at] - first) as f64 / (last - first) as f64 }
    }

    /// StatisticalChart::getDayString
    pub fn label(&self, at: usize) -> String {
        let (time, step) = (self.times[at], self.step());
        if step == 1 {
            return format!("{time:02}:00");
        }
        if step < DAY {
            let minutes = time.div_euclid(60_000).rem_euclid(1440);
            return format!("{:02}:{:02}", minutes / 60, minutes % 60);
        }
        day_month(time.div_euclid(DAY))
    }

    /// The first words of the numbers of a point: PointDetailsWidget::setXIndex
    pub fn moment(&self, at: usize) -> String {
        let time = self.times[at];
        if time < DAY {
            return self.label(at);
        }
        let days = time.div_euclid(DAY);
        if self.week {
            return format!("{} — {}", day_month(days), date(time / 1000 + 7 * 86_400));
        }
        const DAYS: [&str; 7] = [
            "lng_weekday1", "lng_weekday2", "lng_weekday3", "lng_weekday4", "lng_weekday5", "lng_weekday6",
            "lng_weekday7",
        ];
        // The first of January of 1970 was a Thursday.
        let weekday = t(DAYS[(days + 3).rem_euclid(7) as usize]);
        let (year, month, day) = model::civil(days);
        let (day, year) = (day.to_string(), year.to_string());
        let minutes = time.rem_euclid(DAY) / 60_000;
        let words = [("day", weekday), ("days_count", &day), ("month", month_small(month))];
        if minutes == 0 {
            let words: Vec<_> = words.into_iter().chain([("year", year.as_str())]).collect();
            return tf("lng_stats_weekday_day_month_year", &words);
        }
        let time = format!("{:02}:{:02}", minutes / 60, minutes % 60);
        let words: Vec<_> = words.into_iter().chain([("time", time.as_str())]).collect();
        tf("lng_stats_weekday_day_month_time", &words)
    }

    /// The dates under the name of the chart: HeaderSubTitle
    pub fn dates(&self, from: usize, to: usize) -> String {
        if self.times[from] < DAY {
            return String::new();
        }
        let first = date(self.times[from] / 1000);
        if from == to && !self.week {
            return first;
        }
        let more = if self.week { 7 * 86_400 } else { 0 };
        format!("{first} — {}", date(self.times[to] / 1000 + more))
    }

    /// By what the numbers of a line are multiplied to stand on one scale with
    /// the other line: DoubleLineRatios
    fn ratio(&self, line: usize) -> f64 {
        if self.kind != Kind::Double {
            return 1.;
        }
        let most = |line: usize| self.lines[line].values.iter().copied().fold(1., f64::max);
        let (first, second) = (most(0), most(1));
        match line {
            0 if second > first => second / first,
            1 if first > second => first / second,
            _ => 1.,
        }
    }
}

impl View {
    pub fn seen(&self) -> Vec<usize> {
        (0..self.chart.lines.len()).filter(|line| !self.hidden.contains(line)).collect()
    }

    /// The first and the last point of what is shown
    pub fn ends(&self) -> (usize, usize) {
        let last = self.chart.times.len() - 1;
        if let Some(((from, to), _)) = self.pie {
            // FindStackXIndicesFromRawXPercentages: the parts in the bar are as
            // wide as each other.
            let count = (to - from + 1) as f32;
            let first = ((self.range.0 * count) as usize).min(to - from);
            let end = ((self.range.1 * count).ceil() as usize).clamp(first + 1, to - from + 1);
            return (from + first, from + end - 1);
        }
        let (low, high) = (self.range.0 as f64 - 1e-6, self.range.1 as f64 + 1e-6);
        let first = (0..=last).find(|&at| self.chart.across(at) >= low).unwrap_or(last);
        let end = (first..=last).rev().find(|&at| self.chart.across(at) <= high).unwrap_or(first);
        (first, end)
    }

    fn total(&self, seen: &[usize], at: usize) -> f64 {
        seen.iter().map(|&line| self.chart.lines[line].values[at]).sum()
    }

    /// The bottom and the top of the scale between two points
    fn limits(&self, from: usize, to: usize) -> (f64, f64) {
        let (chart, seen) = (&self.chart, self.seen());
        match chart.kind {
            Kind::Shares => (0., 100.),
            Kind::Bars => (0., (from..=to).map(|at| self.total(&seen, at)).fold(1., f64::max)),
            _ => {
                let between = |from: usize, to: usize| {
                    let values = seen.iter().flat_map(|&line| {
                        let ratio = chart.ratio(line);
                        chart.lines[line].values[from..=to].iter().map(move |value| (value * ratio).floor())
                    });
                    values.fold((f64::MAX, 0f64), |(low, high), value| (low.min(value), high.max(value)))
                };
                let (low, high) = between(from, to);
                if low < high {
                    return (low, high);
                }
                match between(0, chart.times.len() - 1) {
                    (low, high) if low < high => (low, high),
                    (_, high) => (0., high.max(1.)),
                }
            }
        }
    }

    /// What is animated: the ends of the range and of the scale
    pub fn look(&self) -> [f32; 4] {
        let (from, to) = self.ends();
        let (low, high) = self.limits(from, to);
        let (left, right) = if self.pie.is_some() { (0., 1.) } else { self.range };
        [left, right, low as f32, high as f32]
    }

    /// The same for the whole chart, in the bar below it
    pub fn whole(&self) -> [f32; 4] {
        let (low, high) = self.limits(0, self.chart.times.len() - 1);
        [0., 1., low as f32, high as f32]
    }

    /// The numbers on the left and on the right with their places from the top
    pub fn scale(&self, [_, _, low, high]: [f32; 4]) -> Vec<(f32, Option<String>, Option<String>)> {
        let chart = &self.chart;
        let (from, to) = self.ends();
        let (bottom, top) = self.limits(from, to);
        let number = |value: f64| {
            if value >= 10_000. { short_count(value.min(i32::MAX as f64) as i32) } else { spaced(value) }
        };
        let lines = rulers(bottom, top).into_iter().map(|value| {
            let place = 1. - (value as f32 - low) / (high - low).max(f32::MIN_POSITIVE);
            let of = |line: usize| {
                let value = value / chart.ratio(line);
                // The smaller line has no half of a person.
                let whole = value.fract() < 0.01 || top - bottom >= 5. * chart.ratio(line);
                (!self.hidden.contains(&line) && whole).then(|| number(value.floor()))
            };
            match chart.kind {
                Kind::Double => (place, of(0), of(1)),
                Kind::Shares => (place, Some(format!("{value:.0}%")), None),
                _ => (place, Some(number(value)), None),
            }
        });
        lines.filter(|(place, ..)| (-0.01..=1.01).contains(place)).collect()
    }

    /// The dates below with their places and how much of them is seen.
    /// `widest` is the width of the widest. ChartWidget::updateBottomDates
    pub fn dates(&self, [left, right, ..]: [f32; 4], width: f32, widest: f32) -> Vec<(f32, String, f32)> {
        let (chart, count) = (&self.chart, self.chart.times.len());
        if count < 2 {
            return vec![(width / 2., chart.label(0), 1.)];
        }
        let whole = width / (right - left).max(0.001);
        let one = chart.step() as f32 / (chart.times[count - 1] - chart.times[0]) as f32;
        let days = (width / (whole * one) / 6.) as usize;
        let step = if days == 0 { 1 } else { days.next_power_of_two() * if days.is_power_of_two() { 2 } else { 1 } };
        let offset = (widest / (width / count as f32).floor().max(1.)) as usize % step;
        let places = (0..count - 1).filter(|at| at % step == offset).map(|at| {
            let place = (chart.across(at) as f32 - left) * whole;
            let edge = place.min(width - place) - widest / 2.;
            (place, chart.label(at), (1. + edge / (widest / 4.)).clamp(0., 1.))
        });
        places.filter(|(.., seen)| *seen > 0.).collect()
    }

    /// The point that is the nearest to a place from 0 to 1
    pub fn nearest(&self, x: f32) -> usize {
        let (chart, (from, to)) = (&self.chart, self.ends());
        let x = mix(self.range.0, self.range.1, x.clamp(0., 1.));
        if matches!(chart.kind, Kind::Bars | Kind::Steps) {
            let (first, width) = self.column(0, [self.range.0, self.range.1, 0., 0.], 1.);
            let place = (x - self.range.0) / (self.range.1 - self.range.0).max(f32::MIN_POSITIVE);
            let at = (from..=to).find(|&at| self.column(at, [self.range.0, self.range.1, 0., 0.], 1.).0 + width > place);
            return if place < first { from } else { at.unwrap_or(to) };
        }
        let far = |at: &usize| (chart.across(*at) as f32 - x).abs();
        (from..=to).min_by(|a, b| far(a).total_cmp(&far(b))).unwrap_or(from)
    }

    /// The left of a bar and its width: ComputeLeftStartAndStep
    fn column(&self, at: usize, [left, right, ..]: [f32; 4], width: f32) -> (f32, f32) {
        let whole = width / (right - left).max(0.001);
        if self.chart.times.len() < 2 {
            return (0., width);
        }
        let one = self.chart.across(1) as f32;
        let free = whole - one * whole;
        (self.chart.across(at) as f32 * free - whole * left, one * free)
    }

    /// Where a point is in the chart, from its left
    pub fn place(&self, at: usize, look: [f32; 4], width: f32) -> f32 {
        if matches!(self.chart.kind, Kind::Bars | Kind::Steps) {
            let (left, one) = self.column(at, look, width);
            return left + one / 2.;
        }
        (self.chart.across(at) as f32 - look[0]) * width / (look[1] - look[0]).max(0.001)
    }

    /// Name, share, number and colour of the lines at a point
    pub fn numbers(&self, at: usize) -> Vec<(&Line, Option<String>, f64)> {
        let seen = self.seen();
        let parts = (self.chart.kind == Kind::Shares).then(|| self.parts(at, at));
        let numbers = seen.iter().map(|&line| {
            let part = parts.as_ref().map(|parts| format!("{}%", parts[line].0));
            (&self.chart.lines[line], part, self.chart.lines[line].values[at])
        });
        numbers.collect()
    }

    /// Percents of the lines between two points, which are a hundred together,
    /// and the numbers themselves: PiePartsPercentage
    pub fn parts(&self, from: usize, to: usize) -> Vec<(i32, f64)> {
        let sums: Vec<f64> = (0..self.chart.lines.len())
            .map(|line| match self.hidden.contains(&line) {
                true => 0.,
                false => self.chart.lines[line].values[from..=to].iter().sum(),
            })
            .collect();
        let whole = sums.iter().sum::<f64>().max(f64::MIN_POSITIVE);
        let mut parts: Vec<(i32, f64)> =
            sums.iter().map(|sum| ((sum / whole * 100.).round() as i32, *sum)).collect();
        let rest = 100 - parts.iter().map(|part| part.0).sum::<i32>();
        // What was lost by rounding goes to where it is seen the least.
        if let Some(most) = parts.iter_mut().max_by_key(|part| part.0).filter(|part| part.1 > 0.) {
            most.0 += rest;
        }
        parts
    }

    /// Where the parts of a pie end, in turns from the top
    fn turns(&self) -> Vec<(f64, f64)> {
        let (from, to) = self.ends();
        let mut before = 0.;
        let turns = self.parts(from, to).into_iter().map(|(part, _)| {
            let start = before;
            before += part as f64 / 100.;
            (start, before)
        });
        turns.collect()
    }

    /// The part of the pie at a place from its middle
    pub fn slice(&self, x: f32, y: f32, width: f32) -> Option<usize> {
        if x.hypot(y) > width / 2. * CIRCLE {
            return None;
        }
        let turn = (x.atan2(-y) as f64 / (2. * PI)).rem_euclid(1.);
        self.turns().iter().position(|(from, to)| (*from..*to).contains(&turn))
    }

    /// The percents in the parts of a pie: their middles and how large they are
    pub fn slices(&self, width: f32) -> Vec<(f32, f32, f32, String)> {
        let side = width / 2. * CIRCLE;
        // statisticsPieChartFont is 20 px, and its line about 27.
        let largest = side / 54.;
        let turns = self.turns();
        let slices = turns.iter().enumerate().filter(|(_, (from, to))| to - from > 0.039).map(|(line, (from, to))| {
            let (part, angle) = ((to - from) as f32, (PI * (from + to)) as f32);
            let scale = largest * (0.3 + 0.7 * part);
            let text = format!("{:.0}%", (to - from) * 100.);
            let far = side * (1. - part).sqrt() - text.len() as f32 * 5.5 * (1. - scale);
            let away = if self.picked == Some(line) && turns.len() > 1 { APART } else { 0. };
            let far = if part >= 0.99 { 0. } else { far + away };
            (far * angle.sin(), -far * angle.cos(), 20. * scale, text)
        });
        slices.collect()
    }

    /// Steps into a point of shares: they become a pie of the points around it.
    /// StackLinearChartView::maybeLocalZoom
    pub fn open_pie(&mut self, at: usize) {
        let last = self.chart.times.len() - 1;
        let from = at.saturating_sub(AROUND / 2).min(last.saturating_sub(AROUND));
        let to = (from + AROUND).min(last);
        let count = (to - from + 1) as f32;
        let first = (at - from) as f32;
        self.pie = Some(((from, to), self.range));
        // A quarter of the point is left free on both sides.
        self.range = ((first + 0.25) / count, (first + 0.75) / count);
        self.picked = None;
    }

    pub fn close_pie(&mut self) {
        if let Some((_, range)) = self.pie.take() {
            self.range = range;
            self.picked = None;
        }
    }

    /// What is held when the bar of the range is pressed at `x` of `width`, and
    /// how far from its left side
    pub fn grip(&self, x: f32, width: f32) -> Option<(Grip, f32)> {
        let free = width - 2. * SIDE;
        let (left, right) = (self.range.0 * free, self.range.1 * free + SIDE);
        match x {
            x if x < left || x > right + SIDE => None,
            x if x <= left + SIDE => Some((Grip::Left, x - left)),
            x if x >= right => Some((Grip::Right, x - right)),
            _ => Some((Grip::Middle, x - left)),
        }
    }

    /// Moves a side of the range, or all of it: Footer::moveSide and moveCenter
    pub fn drag(&mut self, grip: Grip, x: f32, width: f32) {
        let free = width - 2. * SIDE;
        let (left, right) = (self.range.0 * free, self.range.1 * free);
        self.range = match grip {
            Grip::Left => (x.clamp(0., (right - BETWEEN).max(0.)) / free, right / free),
            Grip::Right => (left / free, (x - SIDE).clamp((left + BETWEEN).min(free), free) / free),
            Grip::Middle => {
                let wide = right - left;
                let left = x.clamp(0., (free - wide).max(0.));
                (left / free, (left + wide) / free)
            }
        };
        self.picked = None;
    }

    /// A press beside the range brings its middle there.
    pub fn center(&mut self, x: f32, width: f32) {
        let half = (self.range.1 - self.range.0) * (width - 2. * SIDE) / 2. + SIDE;
        self.drag(Grip::Middle, x - half, width);
    }

    /// Draws the chart as `look` tells. `foot` is for the bar below.
    pub fn paint(&self, look: [f32; 4], area: Bounds<Pixels>, foot: bool, window: &mut Window) {
        let mask = ContentMask { bounds: area.dilate(px(if foot { 0. } else { 1. })) };
        window.with_content_mask(Some(mask), |window| match self.pie {
            Some(_) if !foot => self.paint_pie(area, window),
            Some(_) => self.paint_columns(area, window),
            None => self.paint_lines(look, area, foot, window),
        });
    }

    fn paint_lines(&self, look: [f32; 4], area: Bounds<Pixels>, foot: bool, window: &mut Window) {
        let (chart, seen) = (&self.chart, self.seen());
        let (w, h) = (area.size.width.as_f32(), area.size.height.as_f32());
        let [left, right, low, high] = look;
        let last = chart.times.len() - 1;
        // Points that are beside what is shown lead the lines out of it.
        let inside = |at: usize| (left..=right).contains(&(chart.across(at) as f32));
        let from = (0..=last).find(|&at| inside(at)).unwrap_or(0).saturating_sub(2);
        let to = ((0..=last).rev().find(|&at| inside(at)).unwrap_or(last) + 2).min(last);
        let y = |value: f64| h * (1. - (value as f32 - low) / (high - low).max(f32::MIN_POSITIVE));
        let at = |x: f32, y: f32| area.origin + point(px(x), px(y));
        let mut stroke = |points: &[(f32, f32)], color: Hsla| {
            // statisticsChartLineWidth
            let mut path = PathBuilder::stroke(px(if foot { 1. } else { 2. }));
            for (i, (x, y)) in points.iter().enumerate() {
                if i == 0 { path.move_to(at(*x, *y)) } else { path.line_to(at(*x, *y)) }
            }
            if points.len() > 1
                && let Ok(path) = path.build()
            {
                window.paint_path(path, color);
            }
        };
        match chart.kind {
            Kind::Lines | Kind::Double => {
                for &line in &seen {
                    let (ratio, values) = (chart.ratio(line), &chart.lines[line].values);
                    let points: Vec<_> =
                        (from..=to).map(|at| (self.place(at, look, w), y(values[at] * ratio))).collect();
                    stroke(&points, c(chart.lines[line].color));
                }
            }
            Kind::Steps => {
                for &line in &seen {
                    let points: Vec<_> = (from..=to)
                        .flat_map(|at| {
                            let (left, one) = self.column(at, look, w);
                            let y = y(chart.lines[line].values[at]);
                            [(left, y), (if at == last { w.max(left + one) } else { left + one }, y)]
                        })
                        .collect();
                    stroke(&points, c(chart.lines[line].color));
                }
            }
            Kind::Bars => {
                for column in from..=to {
                    let (left, one) = self.column(column, look, w);
                    let faded = !foot && self.picked.is_some_and(|picked| picked != column);
                    let mut below = h;
                    for &line in &seen {
                        let tall = h - y(chart.lines[line].values[column]);
                        below -= tall;
                        let bar = Bounds::new(at(left, below), size(px(one), px(tall)));
                        let color = c(chart.lines[line].color);
                        window.paint_quad(fill(bar, color.opacity(if faded { 0.5 } else { 1. })));
                    }
                }
            }
            Kind::Shares => {
                let part = |at: usize, lines: &[usize]| {
                    (self.total(lines, at) / self.total(&seen, at).max(f64::MIN_POSITIVE)) as f32
                };
                for (i, &line) in seen.iter().enumerate() {
                    let mut path = PathBuilder::fill();
                    let edge = |column: usize, lines: &[usize]| {
                        at(self.place(column, look, w), h * (1. - part(column, lines)))
                    };
                    path.move_to(edge(from, &seen[..i]));
                    for column in from..=to {
                        path.line_to(edge(column, &seen[..=i]));
                    }
                    for column in (from..=to).rev() {
                        path.line_to(edge(column, &seen[..i]));
                    }
                    path.close();
                    if from < to
                        && let Ok(path) = path.build()
                    {
                        window.paint_path(path, c(chart.lines[line].color));
                    }
                }
            }
        }
        // paintSelectedXIndex
        let Some(picked) = self.picked.filter(|_| !foot && !matches!(chart.kind, Kind::Bars)) else { return };
        let x = self.place(picked, look, w);
        // kRulerLineAlpha
        let line = Bounds::new(at(x - 0.5, 0.), size(px(1.), px(h)));
        window.paint_quad(fill(line, c("boxTextFg").opacity(0.06)));
        for &line in seen.iter().filter(|_| chart.kind != Kind::Shares) {
            let to = at(x, y(chart.lines[line].values[picked] * chart.ratio(line)));
            // statisticsDetailsDotRadius, with half of the line outside
            for (radius, color) in [(6., c(chart.lines[line].color)), (4., c("boxBg"))] {
                let dot = Bounds::new(to - point(px(radius), px(radius)), size(px(2. * radius), px(2. * radius)));
                window.paint_quad(fill(dot, color).corner_radii(px(radius)));
            }
        }
    }

    fn paint_pie(&self, area: Bounds<Pixels>, window: &mut Window) {
        let side = area.size.width.as_f32() / 2. * CIRCLE;
        for (line, (from, to)) in self.turns().into_iter().enumerate().filter(|(_, (from, to))| from < to) {
            let away = if self.picked == Some(line) && to - from < 0.99 { APART } else { 0. };
            let middle = (PI * (from + to)) as f32;
            let center = area.center() + point(px(away * middle.sin()), px(-away * middle.cos()));
            let mut path = PathBuilder::fill();
            path.move_to(center);
            let steps = ((to - from) * 120.).ceil() as usize + 1;
            for step in 0..=steps {
                let angle = (2. * PI * (from + (to - from) * step as f64 / steps as f64)) as f32;
                path.line_to(center + point(px(side * angle.sin()), px(-side * angle.cos())));
            }
            path.close();
            if let Ok(path) = path.build() {
                window.paint_path(path, c(self.chart.lines[line].color));
            }
        }
    }

    /// The bar below a pie: paintZoomedFooter
    fn paint_columns(&self, area: Bounds<Pixels>, window: &mut Window) {
        let Some(((from, to), _)) = self.pie else { return };
        let (seen, h) = (self.seen(), area.size.height);
        let one = (area.size.width - px(2. * SIDE)) / (to - from + 1) as f32;
        for at in from..=to {
            let whole = self.total(&seen, at).max(f64::MIN_POSITIVE);
            let left = if at == from { px(0.) } else { px(SIDE) + one * (at - from) as f32 };
            let right = if at == to { area.size.width } else { px(SIDE) + one * (at - from + 1) as f32 };
            let mut below = h;
            for &line in &seen {
                let tall = h * (self.chart.lines[line].values[at] / whole) as f32;
                below -= tall;
                let part = Bounds::new(area.origin + point(left, below), size(right - left, tall));
                window.paint_quad(fill(part, c(self.chart.lines[line].color)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(kind: Kind, more: &str) -> View {
        let days: Vec<_> = (0..11).map(|day| (day * DAY + 1_700_006_400_000).to_string()).collect();
        let json = format!(
            r##"{{"columns":[["x",{}],["y0",1,2,3,4,5,6,7,8,9,10,11],["y1",10,20,30,40,50,60,70,80,90,100,110]],
            "names":{{"y0":"Shares","y1":"Views"}},"colors":{{"y0":"GOLDEN#EBA52D","y1":"BLUE#3896E8"}}{more}}}"##,
            days.join(",")
        );
        read("lng_chart_title_member_count", kind, &json, String::new()).unwrap()
    }

    #[test]
    fn charts_are_read_as_telegram_sends_them() {
        let read = |json: &str| read("lng_chart_title_member_count", Kind::Double, json, String::new());
        let whole = view(Kind::Double, "");
        assert_eq!((whole.range, whole.chart.kind, whole.chart.foot), ((0., 1.), Kind::Double, true));
        assert_eq!(whole.chart.lines[1].color, "statisticsChartLineBlue");
        let zoom = format!(r#","subchart":{{"show":true,"defaultZoom":[{},{}]}},"hidden":["y0"]"#,
            1_700_006_400_000 + 5 * DAY, 1_700_006_400_000 + 10 * DAY);
        let part = view(Kind::Double, &zoom);
        assert_eq!((part.range, part.seen(), part.ends()), ((0.5, 1.), vec![1], (5, 10)));
        assert!(read("{}").is_none());
        assert!(read(r#"{"columns":[["x",1],["y0",1,2]]}"#).is_none());
        assert_eq!(read(r#"{"columns":[["x",1],["y0",1]]}"#).unwrap().chart.kind, Kind::Lines);
    }

    #[test]
    fn the_scale_is_that_of_the_chosen_part() {
        let mut view = view(Kind::Double, "");
        assert_eq!(view.look(), [0., 1., 10., 110.]);
        view.drag(Grip::Right, 0.5 * 80. + SIDE, 100.);
        assert_eq!((view.ends(), view.look()), ((0, 5), [0., 0.5, 10., 60.]));
        assert_eq!((view.nearest(0.), view.nearest(0.41), view.nearest(1.)), (0, 2, 5));
        assert_eq!(rulers(10., 110.), [10., 30., 50., 70., 90., 110.]);
        assert_eq!(rulers(0., 3.), [0., 1., 2., 3.]);
        assert_eq!(rulers(0., 9.), [0., 2., 4., 6., 8., 10.]);
        let (_, left, right) = view.scale(view.look()).remove(0);
        assert_eq!((left.as_deref(), right.as_deref()), (Some("1"), Some("10")));
    }

    #[test]
    fn the_range_is_dragged_by_its_sides_and_its_middle() {
        let mut view = view(Kind::Lines, "");
        // 80 are free between the sides.
        assert_eq!(view.grip(5., 100.), Some((Grip::Left, 5.)));
        assert_eq!(view.grip(95., 100.), Some((Grip::Right, 5.)));
        view.drag(Grip::Left, 40., 100.);
        assert_eq!(view.range, (0.5, 1.));
        assert_eq!((view.grip(20., 100.), view.grip(60., 100.)), (None, Some((Grip::Middle, 20.))));
        view.drag(Grip::Middle, -9., 100.);
        assert_eq!(view.range, (0., 0.5));
        view.drag(Grip::Left, 99., 100.);
        assert_eq!(view.range, (35. / 80., 0.5));
        view.center(100., 100.);
        assert_eq!(view.range.1, 1.);
    }

    #[test]
    fn a_point_of_shares_becomes_a_pie() {
        let mut view = view(Kind::Shares, "");
        view.open_pie(10);
        assert_eq!((view.pie, view.ends()), (Some(((2, 10), (0., 1.))), (10, 10)));
        assert_eq!(view.parts(10, 10), [(9, 11.), (91, 110.)]);
        // Right from the top is the first part, and on the left the second.
        assert_eq!((view.slice(5., -30., 360.), view.slice(-30., 0., 360.)), (Some(0), Some(1)));
        assert_eq!(view.slice(0., 90., 360.), None);
        view.close_pie();
        assert_eq!((view.pie, view.range), (None, (0., 1.)));
    }

    #[test]
    fn numbers_and_days_have_their_words() {
        assert_eq!(spaced(1234567.), "1\u{a0}234\u{a0}567");
        assert_eq!(spaced(12.), "12");
        let view = view(Kind::Lines, "");
        assert_eq!(view.chart.label(0), "15 нояб");
        assert_eq!(view.chart.moment(0), "Ср, 15 нояб 2023");
        assert_eq!(view.chart.dates(0, 1), "15 нояб 2023 — 16 нояб 2023");
    }
}
