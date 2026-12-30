//! Statistics of a channel, a large group or one post, with charts.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    messages::interact::short_count,
    telegram::model,
    settings::window::{head, row},
    telegram::td::content_text,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{
    Bounds, Context, Div, FontWeight, Hsla, MouseMoveEvent, PathBuilder, Pixels, Stateful, Window,
    canvas, div, fill, point, prelude::*, px, size,
};
use serde_json::Value;
use std::{cell::Cell, collections::BTreeSet, rc::Rc};
use tdlib_rs::{
    enums::{self, ChatStatistics, ChatStatisticsObjectType, StatisticalGraph},
    functions, types,
};

/// boxWideWidth, and what the padding of the box leaves of it
pub const WIDTH: f32 = 400.;
const INNER: f32 = WIDTH - 48.;
/// statisticsChartHeight and the dates below
const HEIGHT: f32 = 200.;
const DATES: f32 = 21.;
const STEPS: usize = 4;
const TIP: f32 = 168.;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Kind {
    Lines,
    /// One on top of the other
    Bars,
    /// Parts of the whole
    Shares,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Ticks {
    Day,
    Week,
    Hour,
}

#[derive(Debug)]
struct Line {
    name: String,
    color: Hsla,
    values: Vec<f64>,
}

#[derive(Debug)]
struct Chart {
    title: &'static str,
    kind: Kind,
    ticks: Ticks,
    /// Two lines whose numbers have little in common, each with its own scale
    apart: bool,
    /// Milliseconds of Unix time
    times: Vec<i64>,
    lines: Vec<Line>,
}

#[derive(Clone, Debug, Default)]
struct Post {
    /// Zero for a story
    id: i64,
    text: String,
    views: i32,
    shares: i32,
    reactions: i32,
}

/// Now, before, and the change in percent
type Number = (&'static str, f64, f64, f64);

#[derive(Clone, Default)]
pub struct Stats {
    chat: i64,
    /// Only about this post
    message: Option<i64>,
    ready: bool,
    failed: Option<String>,
    period: Option<(i64, i64)>,
    /// The part of the members with notifications, in percent
    notified: Option<f64>,
    numbers: Vec<Number>,
    charts: Vec<Rc<Chart>>,
    /// Lines that were switched off, by chart
    hidden: BTreeSet<(usize, usize)>,
    /// The chart and its point under the mouse
    hover: Option<(usize, usize)>,
    posts: Vec<Post>,
    /// Public channels that passed the post on: the chat, the message or zero
    /// for a story, and how many have seen it there
    copies: Vec<(i64, i64, i32)>,
    /// The most active members with the number of their messages
    people: Vec<(i64, i32)>,
    number: u64,
}

fn color(text: &str) -> Hsla {
    let name = match text.split('#').next().unwrap_or_default().to_lowercase().as_str() {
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
    };
    c(name)
}

/// Reads a chart as Telegram's servers describe it.
fn read(title: &'static str, json: &str) -> Option<Chart> {
    let json: Value = serde_json::from_str(json).ok()?;
    let mut times = Vec::new();
    let mut lines = Vec::new();
    let mut kind = Kind::Lines;
    for column in json["columns"].as_array()? {
        let column = column.as_array()?;
        let key = column.first()?.as_str()?;
        let values = column[1..].iter().map(|value| value.as_f64().unwrap_or(0.));
        match json["types"][key].as_str()? {
            "x" => times = values.map(|value| value as i64).collect(),
            shape => {
                kind = match shape {
                    "bar" => Kind::Bars,
                    "area" => Kind::Shares,
                    _ => Kind::Lines,
                };
                lines.push(Line {
                    name: json["names"][key].as_str().unwrap_or_default().to_string(),
                    color: color(json["colors"][key].as_str().unwrap_or_default()),
                    values: values.collect(),
                });
            }
        }
    }
    let whole = !times.is_empty() && lines.iter().all(|line| line.values.len() == times.len());
    if lines.is_empty() || !whole {
        return None;
    }
    let format = json["xTickFormatter"].as_str().unwrap_or_default();
    let ticks = match format {
        format if format.contains("hour") => Ticks::Hour,
        format if format.contains("week") => Ticks::Week,
        _ => Ticks::Day,
    };
    let apart = json["y_scaled"].as_bool().unwrap_or(false) && lines.len() == 2;
    Some(Chart { title, kind, ticks, apart, times, lines })
}

/// A round number that is not below, and that the grid divides well.
fn ceiling(most: f64) -> f64 {
    let part = (most / STEPS as f64).max(1.);
    let unit = 10f64.powf(part.log10().floor());
    let round = [1., 2., 2.5, 5., 10.].map(|m| m * unit);
    let whole = |step: &&f64| **step >= part && step.fract() == 0.;
    round.iter().find(whole).copied().unwrap_or(10. * unit) * STEPS as f64
}

fn when(time: i64, ticks: Ticks) -> String {
    const MONTHS: [&str; 12] =
        ["янв", "фев", "мар", "апр", "мая", "июн", "июл", "авг", "сен", "окт", "ноя", "дек"];
    let seconds = time.div_euclid(1000);
    if ticks == Ticks::Hour {
        let minutes = seconds.rem_euclid(86400) / 60;
        return format!("{:02}:{:02}", minutes / 60, minutes % 60);
    }
    // The days of the servers are those of Greenwich.
    let (_, month, day) = model::civil(seconds.div_euclid(86400));
    format!("{day} {}", MONTHS[month as usize - 1])
}

/// 12 345
fn spaced(value: f64) -> String {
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

impl Chart {
    fn seen(&self, chart: usize, hidden: &BTreeSet<(usize, usize)>) -> Vec<usize> {
        (0..self.lines.len()).filter(|line| !hidden.contains(&(chart, *line))).collect()
    }

    fn total(&self, seen: &[usize], at: usize) -> f64 {
        seen.iter().map(|&line| self.lines[line].values[at]).sum()
    }

    /// The top of the scale of a line
    fn top(&self, seen: &[usize], line: usize) -> f64 {
        let most = |line: usize| self.lines[line].values.iter().copied().fold(0., f64::max);
        ceiling(match self.kind {
            Kind::Shares => return 100.,
            Kind::Bars => (0..self.times.len()).map(|at| self.total(seen, at)).fold(0., f64::max),
            Kind::Lines if self.apart => most(line),
            Kind::Lines => seen.iter().map(|&line| most(line)).fold(0., f64::max),
        })
    }

    /// Where the middle of a point is, from 0 to 1
    fn across(&self, at: usize) -> f32 {
        let count = self.times.len();
        match self.kind {
            Kind::Bars => (at as f32 + 0.5) / count as f32,
            _ => at as f32 / (count - 1).max(1) as f32,
        }
    }

    fn nearest(&self, x: f32) -> usize {
        let count = self.times.len();
        let at = match self.kind {
            Kind::Bars => (x * count as f32).floor(),
            _ => (x * (count - 1) as f32).round(),
        };
        (at.max(0.) as usize).min(count - 1)
    }

    fn paint(&self, seen: &[usize], hover: Option<usize>, area: Bounds<Pixels>, window: &mut Window) {
        let (w, h) = (area.size.width, area.size.height);
        let place = |at: usize, part: f64| {
            point(area.origin.x + w * self.across(at), area.origin.y + h * (1. - part as f32))
        };
        for step in 0..=STEPS {
            let y = area.origin.y + h * (step as f32 / STEPS as f32);
            let line = Bounds::new(point(area.origin.x, y), size(w, px(1.)));
            window.paint_quad(fill(line, c("windowSubTextFg").opacity(0.18)));
        }
        let count = self.times.len();
        match self.kind {
            Kind::Lines => {
                for &line in seen {
                    let Line { color, values, .. } = &self.lines[line];
                    let top = self.top(seen, line);
                    let mut path = PathBuilder::stroke(px(2.)); // statisticsChartLineWidth
                    for (at, value) in values.iter().enumerate() {
                        let to = place(at, value / top);
                        if at == 0 { path.move_to(to) } else { path.line_to(to) }
                    }
                    if count > 1
                        && let Ok(path) = path.build()
                    {
                        window.paint_path(path, *color);
                    }
                }
            }
            Kind::Bars => {
                let top = seen.first().map_or(1., |&line| self.top(seen, line));
                let width = w / count as f32;
                for at in 0..count {
                    let mut below = 0.;
                    let faded = hover.is_some_and(|hover| hover != at);
                    for &line in seen {
                        let value = self.lines[line].values[at] / top;
                        let corner = place(at, below + value);
                        let gap = if width > px(4.) { px(1.) } else { px(0.) };
                        let origin = point(area.origin.x + width * at as f32, corner.y);
                        let bar = Bounds::new(origin, size(width - gap, h * value as f32));
                        let color = self.lines[line].color;
                        window.paint_quad(fill(bar, color.opacity(if faded { 0.5 } else { 1. })));
                        below += value;
                    }
                }
            }
            Kind::Shares => {
                let part = |at: usize, lines: &[usize]| {
                    self.total(lines, at) / self.total(seen, at).max(f64::MIN_POSITIVE)
                };
                for (i, &line) in seen.iter().enumerate() {
                    let mut path = PathBuilder::fill();
                    path.move_to(place(0, part(0, &seen[..i])));
                    for at in 0..count {
                        path.line_to(place(at, part(at, &seen[..=i])));
                    }
                    for at in (0..count).rev() {
                        path.line_to(place(at, part(at, &seen[..i])));
                    }
                    path.close();
                    if count > 1
                        && let Ok(path) = path.build()
                    {
                        window.paint_path(path, self.lines[line].color);
                    }
                }
            }
        }
        let Some(at) = hover.filter(|_| self.kind != Kind::Bars) else { return };
        let x = area.origin.x + w * self.across(at);
        let line = Bounds::new(point(x, area.origin.y), size(px(1.), h));
        window.paint_quad(fill(line, c("windowSubTextFg").opacity(0.5)));
        for &line in seen.iter().filter(|_| self.kind == Kind::Lines) {
            let Line { color, values, .. } = &self.lines[line];
            let to = place(at, values[at] / self.top(seen, line));
            for (side, color) in [(10., c("boxBg")), (7., *color)] {
                let half = px(side / 2.);
                let dot = Bounds::new(to - point(half, half), size(px(side), px(side)));
                window.paint_quad(fill(dot, color).corner_radii(half));
            }
        }
    }
}

/// Everything about a chat, with its charts by their names
type Parts = (Stats, Vec<(&'static str, StatisticalGraph)>);

fn number(name: &'static str, value: &types::StatisticalValue) -> Number {
    (name, value.value, value.previous_value, value.growth_rate_percentage)
}

fn parts(found: ChatStatistics) -> Parts {
    let mut stats = Stats::default();
    let charts = match found {
        ChatStatistics::Channel(s) => {
            stats.period = Some((s.period.start_date as i64, s.period.end_date as i64));
            stats.notified = Some(s.enabled_notifications_percentage);
            stats.numbers = vec![
                number("Подписчики", &s.member_count),
                number("Просмотров на запись", &s.mean_message_view_count),
                number("Пересылок на запись", &s.mean_message_share_count),
                number("Реакций на запись", &s.mean_message_reaction_count),
                number("Просмотров на историю", &s.mean_story_view_count),
                number("Пересылок на историю", &s.mean_story_share_count),
                number("Реакций на историю", &s.mean_story_reaction_count),
            ];
            stats.posts = s
                .recent_interactions
                .iter()
                .map(|post| Post {
                    id: match &post.object_type {
                        ChatStatisticsObjectType::Message(message) => message.message_id,
                        ChatStatisticsObjectType::Story(_) => 0,
                    },
                    text: String::new(),
                    views: post.view_count,
                    shares: post.forward_count,
                    reactions: post.reaction_count,
                })
                .collect();
            vec![
                ("Рост", s.member_count_graph),
                ("Подписчики", s.join_graph),
                ("Уведомления", s.mute_graph),
                ("Просмотры по часам", s.view_count_by_hour_graph),
                ("Источники просмотров", s.view_count_by_source_graph),
                ("Источники подписчиков", s.join_by_source_graph),
                ("Языки", s.language_graph),
                ("Взаимодействия", s.message_interaction_graph),
                ("Реакции", s.message_reaction_graph),
                ("Взаимодействия с историями", s.story_interaction_graph),
                ("Реакции на истории", s.story_reaction_graph),
                ("Быстрый просмотр", s.instant_view_interaction_graph),
            ]
        }
        ChatStatistics::Supergroup(s) => {
            stats.period = Some((s.period.start_date as i64, s.period.end_date as i64));
            stats.numbers = vec![
                number("Участники", &s.member_count),
                number("Сообщения", &s.message_count),
                number("Читатели", &s.viewer_count),
                number("Авторы", &s.sender_count),
            ];
            let senders = s.top_senders.iter();
            stats.people = senders.map(|who| (who.user_id, who.sent_message_count)).collect();
            vec![
                ("Рост", s.member_count_graph),
                ("Новые участники", s.join_graph),
                ("Источники участников", s.join_by_source_graph),
                ("Языки", s.language_graph),
                ("Сообщения", s.message_content_graph),
                ("Действия", s.action_graph),
                ("Активность по часам", s.day_graph),
                ("Активность по дням недели", s.week_graph),
            ]
        }
    };
    // Those of a chat without stories, for example
    stats.numbers.retain(|(_, now, before, _)| *now != 0. || *before != 0.);
    (stats, charts)
}

/// Made up, for the demonstration
fn demo(message: bool) -> Stats {
    let day = model::day(model::now()) * 86_400_000;
    let json = |types: &str, more: &str, names: &[(&str, &str)], value: &dyn Fn(usize, usize) -> i64| {
        let mut columns = vec![format!(
            "[\"x\",{}]",
            (0..30).map(|i| (day - (30 - i) * 86_400_000).to_string()).collect::<Vec<_>>().join(",")
        )];
        let mut kinds = vec!["\"x\":\"x\"".to_string()];
        let (mut called, mut colors) = (Vec::new(), Vec::new());
        for (n, (name, color)) in names.iter().enumerate() {
            let values: Vec<_> = (0..30).map(|i| value(n, i).to_string()).collect();
            columns.push(format!("[\"y{n}\",{}]", values.join(",")));
            kinds.push(format!("\"y{n}\":\"{types}\""));
            called.push(format!("\"y{n}\":\"{name}\""));
            colors.push(format!("\"y{n}\":\"{color}#000000\""));
        }
        format!(
            "{{\"columns\":[{}],\"types\":{{{}}},\"names\":{{{}}},\"colors\":{{{}}}{more}}}",
            columns.join(","),
            kinds.join(","),
            called.join(","),
            colors.join(",")
        )
    };
    let wave = |i: usize, k: usize| ((i * k * 7 + i * i) % 23) as i64;
    let views = json(
        "line",
        ",\"y_scaled\":true",
        &[("Просмотры", "BLUE"), ("Пересылки", "GOLDEN")],
        &|n, i| if n == 0 { 900 + wave(i, 3) * 40 } else { 8 + wave(i, 5) },
    );
    let mut stats = Stats { ready: true, ..Stats::default() };
    if message {
        stats.numbers = vec![
            ("Просмотры", 12_480., 0., 0.),
            ("Пересылки", 96., 0., 0.),
            ("Реакции", 310., 0., 0.),
        ];
        stats.charts.extend(read("Взаимодействия", &views).map(Rc::new));
        stats.copies = vec![(101, 0, 5200), (102, 0, 310)];
        return stats;
    }
    let growth =
        json("line", "", &[("Подписчики", "BLUE")], &|_, i| 4200 + i as i64 * 31 + wave(i, 2) * 4);
    let joined = json(
        "bar",
        ",\"stacked\":true",
        &[("По ссылке", "GREEN"), ("Из поиска", "ORANGE"), ("Из каналов", "PURPLE")],
        &|n, i| 4 + wave(i, n + 2),
    );
    let tongues = json(
        "area",
        ",\"percentage\":true",
        &[("Русский", "BLUE"), ("Английский", "GREEN"), ("Другие", "GOLDEN")],
        &|n, i| [700, 220, 80][n] + wave(i, n + 1) * 5,
    );
    let now = model::now();
    stats.period = Some((now - 30 * 86400, now));
    stats.notified = Some(61.4);
    stats.numbers = vec![
        ("Подписчики", 5130., 4200., 22.1),
        ("Просмотров на запись", 1480., 1610., -8.1),
        ("Пересылок на запись", 18., 15., 20.),
        ("Реакций на запись", 74., 74., 0.),
    ];
    let charts = [
        ("Рост", growth),
        ("Источники подписчиков", joined),
        ("Языки", tongues),
        ("Взаимодействия", views),
    ];
    stats.charts = charts.iter().filter_map(|(title, json)| Some(Rc::new(read(title, json)?))).collect();
    stats.posts = vec![
        Post { id: 1, text: "Первая запись канала 🎉".into(), views: 1890, shares: 24, reactions: 96 },
        Post { id: 0, text: "История".into(), views: 640, shares: 3, reactions: 12 },
    ];
    stats
}

impl Rustgram {
    fn stats(&mut self, number: u64) -> Option<&mut Stats> {
        match &mut self.dialog {
            Some(Dialog::Stats(stats)) if stats.number == number => Some(stats),
            _ => None,
        }
    }

    /// Whether Telegram tells the user about a chat.
    pub fn has_stats(&self, chat: i64) -> bool {
        self.counted.contains(&chat) || self.td.is_none() && self.may_manage(chat)
    }

    /// Opens what is known about a chat, or about one of its posts.
    pub fn ask_stats(
        &mut self,
        chat: i64,
        message: Option<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat_menu = None;
        self.menu = None;
        self.play_number += 1;
        let number = self.play_number;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let stats = Stats { chat, message, number, ..demo(message.is_some()) };
            return self.ask(Dialog::Stats(stats), window, cx);
        };
        self.ask(Dialog::Stats(Stats { chat, message, number, ..Stats::default() }), window, cx);
        cx.spawn(async move |this, cx| {
            let found = match message {
                Some(message) => about_post(chat, message, client).await,
                None => functions::get_chat_statistics(chat, true, client).await.map(parts),
            };
            let (stats, charts) = match found {
                Ok(found) => found,
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    let _ = this.update(cx, |this, cx| {
                        if let Some(stats) = this.stats(number) {
                            stats.failed = Some(error.message);
                        }
                        cx.notify();
                    });
                    return;
                }
            };
            let posts: Vec<i64> = stats.posts.iter().map(|post| post.id).collect();
            let copies = match message {
                Some(message) => copies_of(chat, message, client).await,
                None => Vec::new(),
            };
            let stats = Stats { copies, ..stats };
            let open = this.update(cx, |this, cx| {
                cx.notify();
                this.stats(number).map(|open| {
                    *open = Stats { chat, message, number, ready: true, ..stats };
                })
            });
            if !matches!(open, Ok(Some(()))) {
                return;
            }
            for (title, graph) in charts {
                // The larger ones have to be asked for one by one.
                let graph = match graph {
                    StatisticalGraph::Async(later) => {
                        functions::get_statistical_graph(chat, later.token, 0, client).await
                    }
                    graph => Ok(graph),
                };
                let Ok(StatisticalGraph::Data(data)) = graph else { continue };
                let Some(chart) = read(title, &data.json_data) else { continue };
                let open = this.update(cx, |this, cx| {
                    cx.notify();
                    this.stats(number).map(|open| open.charts.push(Rc::new(chart)))
                });
                if !matches!(open, Ok(Some(()))) {
                    return;
                }
            }
            for (at, id) in posts.into_iter().enumerate() {
                let text = match functions::get_message(chat, id, client).await {
                    Ok(enums::Message::Message(message)) if id != 0 => content_text(&message.content),
                    _ => String::new(),
                };
                let _ = this.update(cx, |this, cx| {
                    if let Some(post) = this.stats(number).and_then(|open| open.posts.get_mut(at)) {
                        post.text = match text.split_whitespace().collect::<Vec<_>>().join(" ") {
                            _ if id == 0 => "История".into(),
                            text if text.is_empty() => "Запись".into(),
                            text => text,
                        };
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// The main button, which exists only for a post
    pub fn leave_stats(&mut self, stats: &Stats, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(message) = stats.message.filter(|message| crate::stories::story::number(*message).is_none()) {
            self.section_forward();
            self.show_message(stats.chat, message, window, cx);
        }
    }

    pub fn stats_box(
        &self,
        stats: &Stats,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str) {
        let dim = c("windowSubTextFg");
        let state = match &stats.failed {
            Some(error) => Some(format!("Не получилось загрузить: {error}")),
            None if !stats.ready => Some("Загрузка...".into()),
            _ => None,
        };
        let title = |text: &'static str| head(text).px(px(24.));
        let notified = stats.notified.map(|part| ("С уведомлениями", part, 0., 0.));
        let numbers = stats.numbers.iter().copied().chain(notified).map(|(name, now, before, rate)| {
            let share = name == "С уведомлениями";
            let text = if share { format!("{now:.1}%").replace('.', ",") } else { spaced(now) };
            let change = (now - before).round();
            let known = change != 0. && before != 0.;
            let sign = if change > 0. { "+" } else { "−" };
            let color = if change > 0. { "boxTextFgGood" } else { "attentionButtonFg" };
            let changed = format!("{sign}{} ({:.1}%)", spaced(change.abs()), rate.abs());
            div()
                .w(px(INNER / 2.))
                .pb(px(12.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(5.))
                        .child(div().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(text))
                        .when(known, |el| {
                            let changed = changed.replace('.', ",");
                            el.child(div().text_size(px(11.)).text_color(c(color)).child(changed))
                        }),
                )
                .child(div().text_size(px(12.)).text_color(dim).child(name))
        });
        let numbers: Vec<_> = numbers.collect();
        let charts: Vec<_> = stats
            .charts
            .iter()
            .enumerate()
            .map(|(at, chart)| self.chart(stats, at, chart, cx))
            .collect();
        let chat = stats.chat;
        let posts: Vec<_> = stats
            .posts
            .iter()
            .enumerate()
            .map(|(i, post)| {
                let id = post.id;
                let counts = format!(
                    "{} просм. · {} перес. · {} реакц.",
                    short_count(post.views),
                    short_count(post.shares),
                    short_count(post.reactions)
                );
                div()
                    .id(("stats-post", i))
                    .px(px(24.))
                    .py(px(7.))
                    .child(div().truncate().child(emoji::text(&post.text)))
                    .child(div().text_size(px(12.)).text_color(dim).child(counts))
                    .when(id != 0, |el| {
                        el.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))).on_click(cx.listener(
                            move |this, _, window, cx| this.ask_stats(chat, Some(id), window, cx),
                        ))
                    })
            })
            .collect();
        let people: Vec<_> = stats
            .people
            .iter()
            .map(|&(who, count)| {
                let word = model::plural(count, ["сообщение", "сообщения", "сообщений"]);
                let name = match self.name_seen(who) {
                    name if name.is_empty() => "Участник".to_string(),
                    name => name,
                };
                row(format!("stats-person-{who}"), name, format!("{count} {word}")).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.close_boxes(window, cx);
                        this.open_profile(who, cx);
                    }),
                )
            })
            .collect();
        let copies = stats.copies.iter().enumerate().map(|(at, &(chat, message, seen))| {
            let name = match self.name_seen(chat) {
                name if name.is_empty() => "Канал".to_string(),
                name => name,
            };
            row(format!("stats-copy-{at}"), name, format!("{} просм.", short_count(seen))).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.close_boxes(window, cx);
                    this.section_forward();
                    match message {
                        0 => this.open_far(chat, window, cx),
                        message => this.show_message(chat, message, window, cx),
                    }
                }),
            )
        });
        let copies: Vec<_> = copies.collect();
        let period = stats.period.map(|(from, to)| {
            let day = |at: i64| when(at * 1000, Ticks::Day);
            div()
                .px(px(24.))
                .pb(px(10.))
                .text_size(px(12.))
                .text_color(dim)
                .child(format!("{} – {}", day(from), day(to)))
        });
        let body = div()
            .id("stats")
            .mx(px(-24.))
            .h(px(520.))
            .overflow_y_scroll()
            .children(state.map(|text| div().px(px(24.)).text_color(dim).child(text)))
            .children(period)
            .child(div().px(px(24.)).flex().flex_wrap().children(numbers))
            .children(charts)
            .when(!posts.is_empty(), |el| el.child(title("Последние записи")).children(posts))
            .when(!people.is_empty(), |el| el.child(title("Самые активные")).children(people))
            .when(!copies.is_empty(), |el| el.child(title("Кто поделился")).children(copies));
        match stats.message {
            Some(message) if crate::stories::story::number(message).is_some() => {
                (crate::kit::lang::t("lng_stats_story_title"), div().child(body), "")
            }
            Some(_) => ("Статистика записи", div().child(body), "К записи"),
            None => ("Статистика", div().child(body), ""),
        }
    }

    fn chart(&self, stats: &Stats, at: usize, chart: &Rc<Chart>, cx: &mut Context<Self>) -> Div {
        let dim = c("windowSubTextFg");
        let number = stats.number;
        let seen = chart.seen(at, &stats.hidden);
        let hover = stats.hover.filter(|(over, _)| *over == at).map(|(_, point)| point);
        let area = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let picture = {
            let (chart, seen, area) = (chart.clone(), seen.clone(), area.clone());
            canvas(
                move |bounds, _, _| area.set(bounds),
                move |bounds, _, window, _| chart.paint(&seen, hover, bounds, window),
            )
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(HEIGHT))
        };
        // The scales, the second one on the right
        let scale = |line: usize, right: bool| {
            let top = chart.top(&seen, line);
            let color = if chart.apart { chart.lines[line].color } else { dim };
            (0..STEPS).map(move |step| {
                let value = top * (STEPS - step) as f64 / STEPS as f64;
                let text = match chart.kind {
                    Kind::Shares => format!("{value:.0}%"),
                    _ => short_count(value.min(i32::MAX as f64) as i32),
                };
                div()
                    .absolute()
                    .top(px(HEIGHT * step as f32 / STEPS as f32 + 1.))
                    .map(|el| if right { el.right_0() } else { el.left_0() })
                    .text_size(px(11.))
                    .line_height(px(14.))
                    .text_color(color)
                    // The parts reach the top and would hide their numbers.
                    .when(chart.kind == Kind::Shares, |el| el.text_color(c("windowFg")))
                    .child(text)
            })
        };
        let left = seen.first().filter(|line| !chart.apart || **line == 0);
        let left: Vec<_> = left.into_iter().flat_map(|&line| scale(line, false)).collect();
        let right = seen.last().filter(|line| chart.apart && **line == 1);
        let right: Vec<_> = right.into_iter().flat_map(|&line| scale(line, true)).collect();
        let count = chart.times.len();
        let marks = 5.min(count);
        let dates = (0..marks).map(|i| (count - 1) * i / (marks - 1).max(1)).map(|point| {
            div().child(when(chart.times[point], chart.ticks))
        });
        let dates = div()
            .absolute()
            .left_0()
            .right_0()
            .top(px(HEIGHT + 6.))
            .flex()
            .justify_between()
            .text_size(px(11.))
            .line_height(px(14.))
            .text_color(dim)
            .children(dates);
        let tip = hover.filter(|_| !seen.is_empty()).map(|point| {
            let x = INNER * chart.across(point);
            let left = if x > INNER / 2. { x - TIP - 10. } else { x + 10. };
            let total = chart.total(&seen, point);
            let rows = seen.iter().map(|&line| {
                let Line { name, color, values } = &chart.lines[line];
                let value = match chart.kind {
                    Kind::Shares if total > 0. => format!("{:.0}%", values[point] / total * 100.),
                    _ => spaced(values[point]),
                };
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().flex_none().size(px(7.)).rounded(px(4.)).bg(*color))
                    .child(div().flex_1().min_w_0().truncate().child(name.clone()))
                    .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(value))
            });
            let date = when(chart.times[point], chart.ticks);
            div()
                .absolute()
                .left(px(left.clamp(0., INNER - TIP)))
                .top(px(8.))
                .w(px(TIP))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(6.))
                .bg(c("windowBgOver"))
                .shadow_md()
                .text_size(px(12.))
                .line_height(px(17.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(date))
                .children(rows)
        });
        let names: Vec<Stateful<Div>> = chart
            .lines
            .iter()
            .enumerate()
            .filter(|_| chart.lines.len() > 1)
            .map(|(line, Line { name, color, .. })| {
                let on = seen.contains(&line);
                let last = on && seen.len() == 1;
                div()
                    .id(("stats-line", at * 100 + line))
                    .h(px(24.))
                    .px(px(10.))
                    .rounded(px(12.))
                    .border_1()
                    .border_color(*color)
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(!on, |el| el.opacity(0.5))
                    .child(div().size(px(7.)).rounded(px(4.)).bg(*color))
                    .child(name.clone())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let Some(stats) = this.stats(number).filter(|_| !last) else { return };
                        if !stats.hidden.remove(&(at, line)) {
                            stats.hidden.insert((at, line));
                        }
                        cx.notify();
                    }))
            })
            .collect();
        let moved = chart.clone();
        div()
            .child(head(chart.title).px(px(24.)))
            .child(
                div()
                    .id(("stats-chart", at))
                    .relative()
                    .mx(px(24.))
                    .h(px(HEIGHT + DATES))
                    .child(picture)
                    .children(left)
                    .children(right)
                    .child(dates)
                    .children(tip)
                    .on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                        let area = area.get();
                        if area.size.width <= px(0.) {
                            return;
                        }
                        let point = moved.nearest((event.position.x - area.origin.x) / area.size.width);
                        let Some(stats) = this.stats(number) else { return };
                        if stats.hover != Some((at, point)) {
                            stats.hover = Some((at, point));
                            cx.notify();
                        }
                    }))
                    .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                        let Some(stats) = this.stats(number).filter(|_| !over) else { return };
                        if stats.hover.is_some_and(|(chart, _)| chart == at) {
                            stats.hover = None;
                            cx.notify();
                        }
                    })),
            )
            .child(div().mx(px(24.)).mt(px(10.)).mb(px(6.)).flex().flex_wrap().gap(px(6.)).children(names))
    }
}

/// Where a post was passed on in public
async fn copies_of(chat: i64, message: i64, client: i32) -> Vec<(i64, i64, i32)> {
    let found = match crate::stories::story::number(message) {
        Some(story) => functions::get_story_public_forwards(chat, story, String::new(), 50, client).await,
        None => functions::get_message_public_forwards(chat, message, String::new(), 50, client).await,
    };
    let found = match found {
        Ok(enums::PublicForwards::PublicForwards(found)) => found.forwards,
        Err(error) => {
            eprintln!("TDLib: {} {}", error.code, error.message);
            return Vec::new();
        }
    };
    let copies = found.into_iter().map(|copy| match copy {
        enums::PublicForward::Message(copy) => {
            let seen = copy.message.interaction_info.map_or(0, |info| info.view_count);
            (copy.message.chat_id, copy.message.id, seen)
        }
        enums::PublicForward::Story(copy) => {
            let seen = copy.story.interaction_info.map_or(0, |info| info.view_count);
            (copy.story.poster_chat_id, 0, seen)
        }
    });
    copies.collect()
}

async fn about_story(chat: i64, story: i32, client: i32) -> Result<Parts, types::Error> {
    let enums::StoryStatistics::StoryStatistics(found) =
        functions::get_story_statistics(chat, story, true, client).await?;
    let mut stats = Stats::default();
    if let Ok(enums::Story::Story(story)) = functions::get_story(chat, story, false, client).await
        && let Some(info) = story.interaction_info
    {
        stats.numbers = vec![
            ("Просмотры", info.view_count as f64, 0., 0.),
            ("Пересылки", info.forward_count as f64, 0., 0.),
            ("Реакции", info.reaction_count as f64, 0., 0.),
        ];
    }
    let charts = vec![
        ("Взаимодействия", found.story_interaction_graph),
        ("Реакции", found.story_reaction_graph),
    ];
    Ok((stats, charts))
}

async fn about_post(chat: i64, message: i64, client: i32) -> Result<Parts, types::Error> {
    if let Some(story) = crate::stories::story::number(message) {
        return about_story(chat, story, client).await;
    }
    let enums::MessageStatistics::MessageStatistics(found) =
        functions::get_message_statistics(chat, message, true, client).await?;
    let mut stats = Stats::default();
    if let Ok(enums::Message::Message(post)) = functions::get_message(chat, message, client).await
        && let Some(info) = post.interaction_info
    {
        let reactions = info.reactions.iter().flat_map(|all| &all.reactions);
        let reactions: i32 = reactions.map(|reaction| reaction.total_count).sum();
        stats.numbers = vec![
            ("Просмотры", info.view_count as f64, 0., 0.),
            ("Пересылки", info.forward_count as f64, 0., 0.),
            ("Реакции", reactions as f64, 0., 0.),
        ];
    }
    let charts = vec![
        ("Взаимодействия", found.message_interaction_graph),
        ("Реакции", found.message_reaction_graph),
    ];
    Ok((stats, charts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn charts_are_read_as_telegram_sends_them() {
        let json = r##"{"columns":[["x",1700000000000,1700086400000],["y0",5,7],["y1",1,0]],
            "types":{"y0":"line","y1":"line","x":"x"},"names":{"y0":"Views","y1":"Shares"},
            "colors":{"y0":"BLUE#3896E8","y1":"GOLDEN#EBA52D"},"y_scaled":true,
            "xTickFormatter":"statsFormat('day')"}"##;
        let chart = read("Рост", json).unwrap();
        assert_eq!((chart.kind, chart.ticks, chart.apart), (Kind::Lines, Ticks::Day, true));
        assert_eq!(chart.lines[0].values, [5., 7.]);
        assert_eq!(chart.top(&[0, 1], 0), 8.);
        assert_eq!(chart.top(&[0, 1], 1), 4.);
        assert_eq!((chart.nearest(-1.), chart.nearest(0.6), chart.nearest(9.)), (0, 1, 1));
        assert!(read("Рост", "{}").is_none());
        assert!(read("Рост", r#"{"columns":[["x",1],["y0",1,2]],"types":{"x":"x","y0":"bar"}}"#).is_none());
    }

    #[test]
    fn scales_end_at_round_numbers() {
        assert_eq!(ceiling(0.), 4.);
        assert_eq!(ceiling(9.), 20.);
        assert_eq!(ceiling(95.), 100.);
        assert_eq!(ceiling(5130.), 8000.);
        assert_eq!(spaced(1234567.), "1\u{a0}234\u{a0}567");
        assert_eq!(spaced(12.), "12");
    }

    #[test]
    fn the_demonstration_has_every_kind_of_chart() {
        let kinds: Vec<_> = demo(false).charts.iter().map(|chart| chart.kind).collect();
        assert_eq!(kinds, [Kind::Lines, Kind::Bars, Kind::Shares, Kind::Lines]);
        let shown = demo(false).charts[3].seen(3, &BTreeSet::from([(3, 0), (1, 1)]));
        assert_eq!(shown, [1]);
    }
}
