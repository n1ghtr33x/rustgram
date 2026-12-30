//! Statistics of a channel, a large group or one post, with charts.
//! info/statistics/*.cpp.

use super::{
    chart::{self, ABOVE, BELOW, Chart, FOOT, Grip, HEIGHT, Kind, SIDE, View, date, spaced},
    sheet::{Cell as Field, Sheet, book},
};
use crate::{
    kit::{
        anim,
        boxes::Dialog,
        emoji,
        lang::{t, tf, tn},
        theme::c,
    },
    messages::interact::short_count,
    settings::window::{Glyph, gap, person_row, plain_row, row},
    telegram::{model, td::content_text},
    ui::Rustgram,
};
use gpui::{
    AnyElement, Bounds, Context, Div, ElementId, FontWeight, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathBuilder, Pixels, Window, canvas, div, point, prelude::*, px,
};
use std::{cell::Cell, path::PathBuf, rc::Rc};
use tdlib_rs::{
    enums::{self, ChatStatistics, ChatStatisticsObjectType, StatisticalGraph},
    functions, types,
};

/// boxWideWidth, and what statisticsLayerMargins leave of it
pub const WIDTH: f32 = 400.;
const SIDES: f32 = 20.;
const INNER: f32 = WIDTH - 2. * SIDES;
/// kFirstPage and kPerPage of the posts, and kPerPage of the people
const FIRST: usize = 10;
const MORE: usize = 30;
const PEOPLE: usize = 40;

#[derive(Clone, Debug, Default)]
struct Post {
    /// Zero for a story
    id: i64,
    text: String,
    date: i64,
    views: i32,
    shares: i32,
    reactions: i32,
}

/// The key of a name, its value now and before, and the change in percent
#[derive(Clone, Copy, Debug)]
struct Number {
    name: &'static str,
    now: f64,
    before: f64,
    rate: f64,
}

/// A chart, and the one of a single day in its place with that day
#[derive(Clone)]
struct Spot {
    view: View,
    day: Option<(View, String)>,
    /// How often a closer look was asked for: only the last answer counts.
    asked: u64,
}

/// People with what is said of them, and how many are shown
#[derive(Clone)]
struct List {
    title: &'static str,
    people: Vec<(i64, String)>,
    shown: usize,
}

/// What the mouse holds in a chart
#[derive(Clone, Copy, PartialEq)]
enum Held {
    /// The point whose numbers are shown
    Point,
    /// The range, and how far from its side
    Range(Grip, f32),
}

#[derive(Clone, Default)]
pub struct Stats {
    chat: i64,
    /// Only about this post
    message: Option<i64>,
    ready: bool,
    failed: Option<String>,
    period: Option<(i64, i64)>,
    numbers: Vec<Number>,
    charts: Vec<Spot>,
    /// The chart that is held, and its left side in the window
    held: Option<(usize, Held, f32)>,
    /// The name of a line that must stay, with the number of its last shake
    kept: Option<(usize, usize, u64)>,
    posts: Vec<Post>,
    posts_shown: usize,
    /// Public channels that passed the post on: the chat, the message or zero
    /// for a story, and how many have seen it there
    copies: Vec<(i64, i64, i32)>,
    lists: Vec<List>,
    number: u64,
    /// How high the list may be in this window
    high: f32,
}

impl Spot {
    fn new(view: View) -> Self {
        Self { view, day: None, asked: 0 }
    }

    fn shown(&self) -> &View {
        self.day.as_ref().map_or(&self.view, |(day, _)| day)
    }

    fn shown_mut(&mut self) -> &mut View {
        self.day.as_mut().map_or(&mut self.view, |(day, _)| day)
    }
}

/// Everything about a chat, with its charts by their names
type Parts = (Stats, Vec<(&'static str, Kind, StatisticalGraph)>);

fn number(name: &'static str, value: &types::StatisticalValue) -> Number {
    Number { name, now: value.value, before: value.previous_value, rate: value.growth_rate_percentage }
}

fn alone(name: &'static str, now: f64) -> Number {
    Number { name, now, before: 0., rate: 0. }
}

/// The name of the only number that is a part of something
const NOTIFIED: &str = "lng_stats_overview_enabled_notifications";

/// FormatText: what there is more than nothing of
fn deeds(counts: &[(i32, &'static str)]) -> String {
    let words = counts.iter().filter(|(count, _)| *count > 0).map(|(count, key)| tn(key, *count as i64, &[]));
    words.collect::<Vec<_>>().join(", ")
}

fn list(title: &'static str, people: Vec<(i64, String)>) -> List {
    List { title, people, shown: PEOPLE }
}

fn parts(found: ChatStatistics) -> Parts {
    let mut stats = Stats::default();
    let charts = match found {
        ChatStatistics::Channel(s) => {
            stats.period = Some((s.period.start_date as i64, s.period.end_date as i64));
            // FillOverview, both of them, with two in a line
            stats.numbers = vec![
                number("lng_stats_overview_member_count", &s.member_count),
                alone(NOTIFIED, s.enabled_notifications_percentage),
                number("lng_stats_overview_mean_view_count", &s.mean_message_view_count),
                number("lng_stats_overview_mean_story_view_count", &s.mean_story_view_count),
                number("lng_stats_overview_mean_share_count", &s.mean_message_share_count),
                number("lng_stats_overview_mean_story_share_count", &s.mean_story_share_count),
                number("lng_stats_overview_mean_reactions_count", &s.mean_message_reaction_count),
                number("lng_stats_overview_mean_story_reactions_count", &s.mean_story_reaction_count),
            ];
            if s.mean_message_reaction_count.value == 0. && s.mean_message_reaction_count.previous_value == 0. {
                stats.numbers.remove(6);
            }
            stats.posts = s
                .recent_interactions
                .iter()
                .map(|post| Post {
                    id: match &post.object_type {
                        ChatStatisticsObjectType::Message(message) => message.message_id,
                        ChatStatisticsObjectType::Story(_) => 0,
                    },
                    views: post.view_count,
                    shares: post.forward_count,
                    reactions: post.reaction_count,
                    ..Post::default()
                })
                .collect();
            vec![
                ("lng_chart_title_member_count", Kind::Lines, s.member_count_graph),
                ("lng_chart_title_join", Kind::Lines, s.join_graph),
                ("lng_chart_title_mute", Kind::Lines, s.mute_graph),
                ("lng_chart_title_view_count_by_hour", Kind::Lines, s.view_count_by_hour_graph),
                ("lng_chart_title_view_count_by_source", Kind::Bars, s.view_count_by_source_graph),
                ("lng_chart_title_join_by_source", Kind::Bars, s.join_by_source_graph),
                ("lng_chart_title_language", Kind::Shares, s.language_graph),
                ("lng_chart_title_message_interaction", Kind::Double, s.message_interaction_graph),
                ("lng_chart_title_instant_view_interaction", Kind::Double, s.instant_view_interaction_graph),
                ("lng_chart_title_reactions_by_emotion", Kind::Steps, s.message_reaction_graph),
                ("lng_chart_title_story_interactions", Kind::Double, s.story_interaction_graph),
                ("lng_chart_title_story_reactions_by_emotion", Kind::Steps, s.story_reaction_graph),
            ]
        }
        ChatStatistics::Supergroup(s) => {
            stats.period = Some((s.period.start_date as i64, s.period.end_date as i64));
            stats.numbers = vec![
                number("lng_manage_peer_members", &s.member_count),
                number("lng_stats_overview_messages", &s.message_count),
                number("lng_stats_overview_group_mean_view_count", &s.viewer_count),
                number("lng_stats_overview_group_mean_post_count", &s.sender_count),
            ];
            let senders = s.top_senders.iter().map(|who| {
                let counts = [
                    (who.sent_message_count, "lng_stats_member_messages"),
                    (who.average_character_count, "lng_stats_member_characters"),
                ];
                (who.user_id, deeds(&counts))
            });
            let admins = s.top_administrators.iter().map(|who| {
                let counts = [
                    (who.deleted_message_count, "lng_stats_member_deletions"),
                    (who.banned_user_count, "lng_stats_member_bans"),
                    (who.restricted_user_count, "lng_stats_member_restrictions"),
                ];
                (who.user_id, deeds(&counts))
            });
            let inviters = s.top_inviters.iter().map(|who| {
                (who.user_id, deeds(&[(who.added_member_count, "lng_stats_member_invitations")]))
            });
            stats.lists = vec![
                list("lng_stats_members_title", senders.collect()),
                list("lng_stats_admins_title", admins.collect()),
                list("lng_stats_inviters_title", inviters.collect()),
            ];
            vec![
                ("lng_chart_title_member_count", Kind::Lines, s.member_count_graph),
                ("lng_chart_title_group_join", Kind::Lines, s.join_graph),
                ("lng_chart_title_group_join_by_source", Kind::Bars, s.join_by_source_graph),
                ("lng_chart_title_group_language", Kind::Shares, s.language_graph),
                ("lng_chart_title_group_message_content", Kind::Bars, s.message_content_graph),
                ("lng_chart_title_group_action", Kind::Double, s.action_graph),
                ("lng_chart_title_group_day", Kind::Lines, s.day_graph),
                ("lng_chart_title_group_week", Kind::Shares, s.week_graph),
            ]
        }
    };
    (stats, charts)
}

/// Made up, for the demonstration: `count` points that end with today
fn made_up(kind: Kind, names: &[(&str, &str)], count: i64, value: &dyn Fn(usize, i64) -> i64) -> String {
    let today = model::now().div_euclid(86_400) * 86_400_000;
    let step = if count == 24 { 3_600_000 } else { 86_400_000 };
    let times: Vec<_> = (0..count).map(|at| today - (count - at) * step).collect();
    let mut columns = vec![serde_json::json!(["x"])];
    columns[0].as_array_mut().unwrap().extend(times.iter().map(|time| (*time).into()));
    let (mut called, mut colors) = (serde_json::Map::new(), serde_json::Map::new());
    for (n, (name, color)) in names.iter().enumerate() {
        let mut column = vec![serde_json::Value::from(format!("y{n}"))];
        column.extend((0..count).map(|at| value(n, at).into()));
        columns.push(column.into());
        called.insert(format!("y{n}"), (*name).into());
        colors.insert(format!("y{n}"), format!("{color}#000000").into());
    }
    // As on the server, the last days are chosen at first, but not in shares.
    let zoom = match kind {
        Kind::Shares => None,
        _ => times.get(times.len() - 14).zip(times.last()).filter(|_| count > 24),
    };
    let zoom = zoom.map(|(from, to)| vec![*from, *to]).unwrap_or_default();
    let shown = serde_json::json!({ "show": count > 24, "defaultZoom": zoom });
    serde_json::json!({ "columns": columns, "names": called, "colors": colors, "subchart": shown }).to_string()
}

fn demo(message: bool, group: bool) -> Stats {
    let wave = |i: i64, k: usize| (i * k as i64 * 7 + i * i) % 23;
    let spot = |title, kind, names: &[(&str, &str)], value: &dyn Fn(usize, i64) -> i64| {
        chart::read(title, kind, &made_up(kind, names, 60, value), "demo".into()).map(Spot::new)
    };
    let views = spot(
        "lng_chart_title_message_interaction",
        Kind::Double,
        &[("Просмотры", "BLUE"), ("Пересылки", "GOLDEN")],
        &|n, i| if n == 0 { 900 + wave(i, 3) * 40 } else { 8 + wave(i, 5) },
    );
    let mut stats = Stats { ready: true, posts_shown: FIRST, ..Stats::default() };
    if message {
        stats.numbers = vec![
            alone("lng_stats_overview_message_views", 12_480.),
            alone("lng_stats_overview_message_public_shares", 2.),
            alone("lng_manage_peer_reactions", 310.),
            alone("lng_stats_overview_message_private_shares", 94.),
        ];
        stats.charts.extend(views);
        stats.copies = vec![(101, 0, 5200), (102, 0, 310)];
        return stats;
    }
    let growth = spot("lng_chart_title_member_count", Kind::Lines, &[("Подписчики", "BLUE")], &|_, i| {
        4200 + i * 31 + wave(i, 2) * 4
    });
    let joined = spot(
        "lng_chart_title_join_by_source",
        Kind::Bars,
        &[("По ссылке", "GREEN"), ("Из поиска", "ORANGE"), ("Из каналов", "PURPLE")],
        &|n, i| 4 + wave(i, n + 2),
    );
    let tongues = spot(
        "lng_chart_title_language",
        Kind::Shares,
        &[("Русский", "BLUE"), ("Английский", "GREEN"), ("Другие", "GOLDEN")],
        &|n, i| [700, 220, 80][n] + wave(i, n + 1) * 5,
    );
    let reactions = spot(
        "lng_chart_title_reactions_by_emotion",
        Kind::Steps,
        &[("Положительные", "GREEN"), ("Прочие", "GOLDEN")],
        &|n, i| [60, 15][n] + wave(i, n + 4),
    );
    let now = model::now();
    stats.period = Some((now - 60 * 86_400, now));
    let grown = |name, now, before, rate| Number { name, now, before, rate };
    stats.charts = [growth, joined, tongues, views, reactions].into_iter().flatten().collect();
    if group {
        stats.numbers = vec![
            grown("lng_manage_peer_members", 5130., 4200., 22.1),
            grown("lng_stats_overview_messages", 18_400., 20_050., -8.2),
            grown("lng_stats_overview_group_mean_view_count", 1480., 1410., 5.),
            grown("lng_stats_overview_group_mean_post_count", 212., 212., 0.),
        ];
        let said = |messages, letters| {
            deeds(&[(messages, "lng_stats_member_messages"), (letters, "lng_stats_member_characters")])
        };
        let order = |deleted, banned, limited| {
            deeds(&[
                (deleted, "lng_stats_member_deletions"),
                (banned, "lng_stats_member_bans"),
                (limited, "lng_stats_member_restrictions"),
            ])
        };
        let called = |count| deeds(&[(count, "lng_stats_member_invitations")]);
        stats.lists = vec![
            list("lng_stats_members_title", vec![(21, said(412, 63)), (33, said(290, 41)), (47, said(101, 12))]),
            list("lng_stats_admins_title", vec![(21, order(34, 5, 0)), (33, order(2, 0, 1))]),
            list("lng_stats_inviters_title", vec![(33, called(21)), (47, called(2))]),
        ];
        return stats;
    }
    stats.numbers = vec![
        grown("lng_stats_overview_member_count", 5130., 4200., 22.1),
        alone(NOTIFIED, 61.4),
        grown("lng_stats_overview_mean_view_count", 1480., 1610., -8.1),
        grown("lng_stats_overview_mean_story_view_count", 640., 0., 0.),
        grown("lng_stats_overview_mean_share_count", 18., 15., 20.),
        grown("lng_stats_overview_mean_story_share_count", 3., 0., 0.),
        grown("lng_stats_overview_mean_reactions_count", 74., 74., 0.),
        grown("lng_stats_overview_mean_story_reactions_count", 12., 0., 0.),
    ];
    let post = |id: i64, text: &str, views| {
        let date = now - id * 90_000;
        Post { id, text: text.into(), date, views, shares: 24 / (id as i32 + 1), reactions: 96 / (id as i32 + 1) }
    };
    stats.posts = vec![post(1, "Первая запись канала 🎉", 1890), post(0, t("own_statistics_story"), 640)];
    stats.posts.extend((2..14).map(|id| post(id, "Ещё одна запись канала", 1500 - id as i32 * 60)));
    stats
}

/// The numbers of the box as tables: Statistic::Sheets
fn sheets(stats: &Stats) -> Vec<Sheet> {
    let header = |text: &str| Field::Header(text.into());
    let mut rows = vec![vec![Field::Empty, header("Value"), header("Previous")]];
    rows.extend(stats.numbers.iter().map(|number| {
        let mut row = vec![Field::Text(t(number.name).into()), Field::Number(number.now)];
        // What has nothing to be compared with
        if stats.message.is_none() && number.name != NOTIFIED {
            row.push(Field::Number(number.before));
        }
        row
    }));
    let table = |chart: &Chart| {
        let hours = chart.times[0] < 86_400_000;
        let whole = chart.times.get(1).is_none_or(|next| next - chart.times[0] >= 86_400_000);
        let names = chart.lines.iter().map(|line| header(&line.name));
        let mut rows = vec![[header(if hours { "Hour" } else { "Date" })].into_iter().chain(names).collect()];
        rows.extend(chart.times.iter().enumerate().map(|(at, &time)| {
            let time = match (hours, whole) {
                (true, _) => Field::Number(time as f64),
                (_, true) => Field::Date(time),
                _ => Field::DateTime(time),
            };
            [time].into_iter().chain(chart.lines.iter().map(|line| Field::Number(line.values[at]))).collect()
        }));
        Sheet { name: t(chart.title).into(), rows }
    };
    let mut sheets = vec![Sheet { name: t("lng_stats_overview_title").into(), rows }];
    sheets.extend(stats.charts.iter().map(|spot| table(&spot.view.chart)));
    sheets
}

/// SuggestedName
fn file_name(name: &str, message: Option<i64>, today: i64) -> String {
    let words = name.split_whitespace().collect::<Vec<_>>().join(" ");
    let allowed = |letter: char| if letter.is_control() || "\\/:*?\"<>|".contains(letter) { '_' } else { letter };
    let short: String = words.chars().map(allowed).take(48).collect();
    let post = message.map(|id| format!("_{}", id >> 20)).unwrap_or_default();
    let (year, month, day) = model::civil(today);
    format!("{}{post}_{year}-{month:02}-{day:02}.xlsx", short.trim())
}

impl Rustgram {
    fn stats(&mut self, number: u64) -> Option<&mut Stats> {
        self.open_box(|dialog| match dialog {
            Dialog::Stats(stats) if stats.number == number => Some(stats),
            _ => None,
        })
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
        let (number, high) = (self.play_number, crate::groups::manage::high(window));
        let Some(client) = self.client() else {
            let stats = Stats { chat, message, number, high, ..demo(message.is_some(), !self.is_channel(chat)) };
            return self.ask(Dialog::Stats(stats), window, cx);
        };
        self.ask(Dialog::Stats(Stats { chat, message, number, high, ..Stats::default() }), window, cx);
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
            let open = this.update(cx, |this, cx| {
                cx.notify();
                let people = stats.lists.iter().flat_map(|list| &list.people);
                let photos = people.filter_map(|(id, _)| this.people.get(id)).map(|person| person.photo);
                let photos: Vec<i32> = photos.filter(|photo| *photo != 0).collect();
                this.want_files(&photos, cx);
                this.stats(number).map(|open| {
                    *open = Stats { chat, message, number, high, ready: true, posts_shown: FIRST, ..stats };
                })
            });
            if !matches!(open, Ok(Some(()))) {
                return;
            }
            for (title, kind, graph) in charts {
                // The larger ones have to be asked for one by one.
                let graph = match graph {
                    StatisticalGraph::Async(later) => {
                        functions::get_statistical_graph(chat, later.token, 0, client).await
                    }
                    graph => Ok(graph),
                };
                let Ok(StatisticalGraph::Data(data)) = graph else { continue };
                let Some(view) = chart::read(title, kind, &data.json_data, data.zoom_token) else { continue };
                let open = this.update(cx, |this, cx| {
                    cx.notify();
                    this.stats(number).map(|open| open.charts.push(Spot::new(view)))
                });
                if !matches!(open, Ok(Some(()))) {
                    return;
                }
            }
            for (at, id) in posts.into_iter().enumerate() {
                let (text, date) = match id {
                    0 => (t("own_statistics_story").to_string(), 0),
                    id => match functions::get_message(chat, id, client).await {
                        Ok(enums::Message::Message(message)) => (content_text(&message.content), message.date as i64),
                        Err(_) => (String::new(), 0),
                    },
                };
                let _ = this.update(cx, |this, cx| {
                    if let Some(post) = this.stats(number).and_then(|open| open.posts.get_mut(at)) {
                        post.text = match text.split_whitespace().collect::<Vec<_>>().join(" ") {
                            text if text.is_empty() => t("own_statistics_post").into(),
                            text => text,
                        };
                        post.date = date;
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

    /// Steps into the point whose numbers are shown: ChartWidget::setZoomedChartData
    /// and processLocalZoom.
    fn stats_zoom(&mut self, number: u64, at: usize, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(stats) = self.stats(number) else { return };
        let (chat, Some(spot)) = (stats.chat, stats.charts.get_mut(at)) else { return };
        let (chart, Some(picked)) = (spot.view.chart.clone(), spot.view.picked.filter(|_| spot.day.is_none())) else {
            return;
        };
        cx.notify();
        if chart.kind == Kind::Shares {
            return spot.view.open_pie(picked);
        }
        let day = chart.dates(picked, picked);
        spot.asked += 1;
        let asked = spot.asked;
        let Some(client) = client else {
            let names: Vec<_> = chart.lines.iter().map(|line| (line.name.as_str(), "")).collect();
            let value = |line: usize, hour: i64| {
                chart.lines[line].values[picked] as i64 / 24 + (hour * 5 + line as i64 * 3) % 11
            };
            let json = made_up(chart.kind, &names, 24, &value);
            let mut view = chart::read(chart.title, chart.kind, &json, String::new());
            if let Some(hours) = view.as_mut().and_then(|view| Rc::get_mut(&mut view.chart)) {
                // The colours of the lines are known by their names no more.
                hours.lines.iter_mut().zip(&chart.lines).for_each(|(hour, line)| hour.color = line.color);
            }
            spot.view.picked = None;
            spot.day = view.map(|view| (view, day));
            return;
        };
        cx.spawn(async move |this, cx| {
            let token = chart.token.clone();
            let found = functions::get_statistical_graph(chat, token, chart.times[picked], client).await;
            let _ = this.update(cx, |this, cx| {
                let spot = this.stats(number).and_then(|stats| stats.charts.get_mut(at));
                let Some(spot) = spot.filter(|spot| spot.asked == asked) else { return };
                let view = match found {
                    Ok(StatisticalGraph::Data(data)) => {
                        chart::read(chart.title, chart.kind, &data.json_data, String::new())
                    }
                    Ok(StatisticalGraph::Error(error)) => return this.notify_user(error.error_message, cx),
                    Ok(StatisticalGraph::Async(_)) => None,
                    Err(error) => return this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
                };
                if let Some(view) = view {
                    spot.view.picked = None;
                    spot.day = Some((view, day));
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The mouse goes on with what it holds.
    fn stats_drag(&mut self, number: u64, x: f32, cx: &mut Context<Self>) {
        let Some(stats) = self.stats(number) else { return };
        let Some((at, held, left)) = stats.held else { return };
        let Some(view) = stats.charts.get_mut(at).map(Spot::shown_mut) else { return };
        let x = x - left;
        match held {
            Held::Point => view.picked = Some(view.nearest(x / INNER)),
            Held::Range(grip, from) => view.drag(grip, x - from, INNER),
        }
        cx.notify();
    }

    /// Writes the numbers to a file for Excel: ExportToFile.
    fn stats_export(&mut self, number: u64, cx: &mut Context<Self>) {
        let Some(stats) = self.stats(number) else { return };
        let (chat, message, tables) = (stats.chat, stats.message, sheets(stats));
        let name = file_name(&self.name_seen(chat), message, model::day(model::now()));
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let folder = crate::media::save::downloads().unwrap_or(home);
        let answer = cx.prompt_for_new_path(&folder, Some(&name));
        cx.spawn(async move |this, cx| {
            let (path, done) = match answer.await {
                Ok(Ok(Some(path))) => {
                    let to = path.clone();
                    let written = cx.background_executor().spawn(async move { std::fs::write(to, book(&tables)) });
                    (path, written.await.map_err(|error| error.to_string()))
                }
                Ok(Err(error)) => (PathBuf::new(), Err(error.to_string())),
                // The user has changed their mind.
                _ => return,
            };
            let text = match done {
                Ok(()) => {
                    let file = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
                    tf("lng_stats_export_done", &[("file", &file)])
                }
                Err(error) => {
                    eprintln!("statistics: {error}");
                    t("lng_stats_export_error").into()
                }
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        })
        .detach();
    }

    pub fn stats_box(
        &self,
        stats: &Stats,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str) {
        let state = match &stats.failed {
            Some(error) => Some((tf("own_did_not_work", &[("reason", error)]), "")),
            None if !stats.ready => Some((t("lng_stats_loading").into(), t("lng_stats_loading_subtext"))),
            _ => None,
        };
        let body = div().id("stats").h(px(stats.high)).overflow_y_scroll();
        let body = match state {
            Some((words, about)) => body.flex().flex_col().justify_center().text_center().px(px(24.)).child(
                div()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(words))
                    .child(div().pt(px(8.)).text_color(c("windowSubTextFg")).child(about)),
            ),
            None => body
                .child(self.stats_overview(stats, cx))
                .children(stats.charts.iter().enumerate().map(|(at, spot)| {
                    div().child(gap()).child(self.stats_chart(stats, at, spot, cx))
                }))
                .children(self.stats_posts(stats, cx))
                .children(stats.lists.iter().enumerate().filter_map(|(at, list)| self.stats_list(stats, at, list, cx)))
                .children(self.stats_copies(stats, cx)),
        };
        let body = div().mx(px(-24.)).child(crate::kit::scroll::scrolled(("stats-scroll", stats.number), body, |bar| bar.solid().edges()));
        match stats.message {
            Some(message) if crate::stories::story::number(message).is_some() => (t("lng_stats_story_title"), body, ""),
            Some(_) => (t("lng_stats_message_title"), body, t("lng_context_to_msg")),
            None => (t("lng_stats_title"), body, ""),
        }
    }

    fn stats_overview(&self, stats: &Stats, cx: &mut Context<Self>) -> Div {
        let numbers = stats.numbers.iter().map(|number| {
            let whole = |value: f64| {
                if value >= 10_000. { short_count(value.min(i32::MAX as f64) as i32) } else { spaced(value) }
            };
            let share = number.name == NOTIFIED;
            let text = if share { format!("{:.1}%", number.now).replace('.', ",") } else { whole(number.now) };
            let change = (number.now - number.before).round();
            let known = change != 0. && number.before != 0.;
            let (sign, color) = if change > 0. { ("+", "settingsIconBg2") } else { ("−", "attentionButtonFg") };
            let changed = change.abs();
            let changed = if changed > 1_000_000. { whole(changed) } else { format!("{changed}") };
            let rate = number.rate.abs();
            let rate = if rate.fract() == 0. { format!("{rate}") } else { format!("{rate:.1}").replace('.', ",") };
            div()
                .w(px(INNER / 2.))
                .h(px(50.)) // statisticsOverviewMidSkip
                .pr(px(6.))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(5.))
                        .child(div().text_size(px(14.)).child(text))
                        .when(known, |el| {
                            let changed = format!("{sign}{changed} ({rate}%)");
                            el.child(div().text_size(px(11.)).text_color(c(color)).child(changed))
                        }),
                )
                .child(div().text_size(px(11.)).line_height(px(14.)).text_color(c("windowSubTextFg")).child(t(number.name)))
        });
        let numbers: Vec<_> = numbers.collect();
        let number = stats.number;
        let export = small_link("stats-export", t("lng_stats_export"))
            .on_click(cx.listener(move |this, _, _, cx| this.stats_export(number, cx)));
        let period = stats.period.map(|(from, to)| format!("{} — {}", date(from), date(to))).unwrap_or_default();
        // statisticsLayerOverviewMargins
        div()
            .px(px(SIDES))
            .pt(px(17.))
            .child(title(t("lng_stats_overview_title"), period, Some(export.into_any_element())))
            .child(div().pt(px(8.)).flex().flex_wrap().children(numbers))
    }

    fn stats_posts(&self, stats: &Stats, cx: &mut Context<Self>) -> Option<Div> {
        let (chat, number, dim) = (stats.chat, stats.number, c("windowSubTextFg"));
        let posts: Vec<_> = stats
            .posts
            .iter()
            .take(stats.posts_shown)
            .enumerate()
            .map(|(i, post)| {
                let id = post.id;
                let small = |name, count: i32| {
                    let icon = Glyph(name, "windowSubTextFg", 1.);
                    div().flex().items_center().gap(px(3.)).child(icon).child(short_count(count))
                };
                let time = if post.date > 0 { crate::media::viewer::when(post.date) } else { String::new() };
                let line = || div().flex().gap(px(8.)).justify_between();
                div()
                    .id(("stats-post", i))
                    .px(px(SIDES))
                    .py(px(8.)) // statisticsRecentPostButton is 56 px high
                    .child(
                        line().child(div().min_w_0().truncate().child(emoji::text(&post.text))).child(
                            div().flex_none().child(tn("lng_stats_recent_messages_views", post.views as i64, &[])),
                        ),
                    )
                    .child(
                        line().text_color(dim).child(time).child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .when(post.shares > 0, |el| el.child(small("statistics_mini_stats_share", post.shares)))
                                .when(post.reactions > 0, |el| {
                                    el.child(small("statistics_mini_stats_like", post.reactions))
                                }),
                        ),
                    )
                    .when(id != 0, |el| {
                        el.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))).on_click(cx.listener(
                            move |this, _, window, cx| this.ask_stats(chat, Some(id), window, cx),
                        ))
                    })
            })
            .collect();
        let more = (posts.len() < stats.posts.len()).then(|| {
            more("stats-more-posts").on_click(cx.listener(move |this, _, _, cx| {
                if let Some(stats) = this.stats(number) {
                    stats.posts_shown += MORE;
                }
                cx.notify();
            }))
        });
        let period = stats.period.map(|(from, to)| format!("{} — {}", date(from), date(to))).unwrap_or_default();
        let head = title(t("lng_stats_recent_messages_title"), period, None).mx(px(SIDES)).mt(px(13.)).mb(px(6.));
        (!posts.is_empty()).then(|| div().pb(px(8.)).child(gap()).child(head).children(posts).children(more))
    }

    /// AddMembersList
    fn stats_list(&self, stats: &Stats, at: usize, list: &List, cx: &mut Context<Self>) -> Option<Div> {
        let number = stats.number;
        let people: Vec<_> = list
            .people
            .iter()
            .take(list.shown)
            .map(|(who, about)| {
                let who = *who;
                let id = format!("stats-person-{at}-{who}");
                person_row(id, self.speaker_face(who, 42.), &self.name_seen(who), about.clone()).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.close_boxes(window, cx);
                        this.open_profile(who, cx);
                    }),
                )
            })
            .collect();
        let more = (people.len() < list.people.len()).then(|| {
            more(format!("stats-more-people-{at}")).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(list) = this.stats(number).and_then(|stats| stats.lists.get_mut(at)) {
                    list.shown += PEOPLE;
                }
                cx.notify();
            }))
        });
        let head = crate::settings::window::head(t(list.title));
        (!people.is_empty()).then(|| div().pb(px(8.)).child(gap()).child(head).children(people).children(more))
    }

    /// AddPublicForwards
    fn stats_copies(&self, stats: &Stats, cx: &mut Context<Self>) -> Option<Div> {
        let copies = stats.copies.iter().enumerate().map(|(at, &(chat, message, seen))| {
            let views = match seen {
                0 => t("lng_stories_no_views").into(),
                seen => tn("lng_stats_recent_messages_views", seen as i64, &[]),
            };
            row(format!("stats-copy-{at}"), self.name_seen(chat), views).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_boxes(window, cx);
                    this.section_forward();
                    match message {
                        0 => this.open_far(chat, window, cx),
                        message => this.show_message(chat, message, window, cx),
                    }
                },
            ))
        });
        let copies: Vec<_> = copies.collect();
        let head = crate::settings::window::head(t("lng_stats_overview_message_public_shares"));
        (!copies.is_empty()).then(|| div().pb(px(8.)).child(gap()).child(head).children(copies))
    }

    fn stats_chart(&self, stats: &Stats, at: usize, spot: &Spot, cx: &mut Context<Self>) -> Div {
        let (number, view) = (stats.number, spot.shown());
        let (chart, (from, to)) = (view.chart.clone(), view.ends());
        let deep = spot.day.is_some() || view.pie.is_some();
        let dates = match &spot.day {
            Some((_, day)) => day.clone(),
            None => chart.dates(from, to),
        };
        let out = small_link(("stats-zoom-out", at), t("lng_stats_zoom_out")).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(spot) = this.stats(number).and_then(|stats| stats.charts.get_mut(at)) {
                spot.day = None;
                spot.view.close_pie();
            }
            cx.notify();
        }));
        // statisticsChartEntryPadding, statisticsChartHeaderPadding
        let entry = div().pt(px(13.)).pb(px(2.)).px(px(SIDES));
        let entry = entry.child(title(t(chart.title), dates, deep.then(|| out.into_any_element())));
        let entry = entry.child(self.stats_area(stats, at, spot, cx));
        let entry = entry.when(chart.foot, |el| el.child(self.stats_range(stats, at, view, cx)));
        entry.child(self.stats_lines(stats, at, view, cx))
    }

    /// The chart itself with its numbers
    fn stats_area(&self, stats: &Stats, at: usize, spot: &Spot, cx: &mut Context<Self>) -> AnyElement {
        let (number, view, pie) = (stats.number, spot.shown().clone(), spot.shown().pie.is_some());
        let dim = c("windowSubTextFg");
        let area = Rc::new(Cell::new(Bounds::<Pixels>::default()));
        let high = HEIGHT - ABOVE - BELOW;
        let drawn = {
            let (view, area) = (view.clone(), area.clone());
            move |el: Div, look: [f32; 4]| {
                let (painted, place) = (view.clone(), area.clone());
                let picture = canvas(
                    move |bounds, _, _| place.set(bounds),
                    move |bounds, _, window, _| painted.paint(look, bounds, false, window),
                );
                let picture = picture.absolute().left_0().top(px(ABOVE)).w_full().h(px(high));
                if view.pie.is_some() {
                    // paintPieText
                    let words = view.slices(INNER).into_iter().map(|(x, y, size, text)| {
                        div()
                            .absolute()
                            .left(px(INNER / 2. + x - 40.))
                            .top(px(ABOVE + high / 2. + y - 15.))
                            .w(px(80.))
                            .h(px(30.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_size(px(size))
                            .text_color(c("premiumButtonFg"))
                            .child(text)
                    });
                    return el.child(picture).children(words);
                }
                let scale = view.scale(look);
                let rulers: Vec<_> = scale.iter().map(|(place, ..)| *place).collect();
                let double = view.chart.kind == Kind::Double;
                let captions = scale.into_iter().flat_map(|(place, left, right)| {
                    let caption = |text: String, line: usize| {
                        // statisticsChartRulerCaptionSkip above the line
                        let text = div().absolute().top(px(ABOVE + high * place - 16.)).child(text);
                        text.text_color(if double { c(view.chart.lines[line].color) } else { dim })
                    };
                    [left.map(|text| caption(text, 0).left_0()), right.map(|text| caption(text, 1).right_0())]
                });
                let captions: Vec<_> = captions.flatten().collect();
                // The hours are narrower than the days.
                let widest = if view.chart.label(0).contains(':') { 28. } else { 40. };
                let dates = view.dates(look, INNER, widest).into_iter().map(|(place, text, seen)| {
                    div()
                        .absolute()
                        .left(px(place - 30.))
                        .top(px(HEIGHT - 16.))
                        .w(px(60.))
                        .flex()
                        .justify_center()
                        .text_color(dim)
                        .opacity(seen)
                        .child(text)
                });
                let above = view.chart.kind == Kind::Bars;
                el.when(!above, |el| el.children(ruler_all(&rulers, ABOVE, high)))
                    .child(picture)
                    .when(above, |el| el.children(ruler_all(&rulers, ABOVE, high)))
                    .children(captions)
                    .children(dates)
            }
        };
        let body = div().absolute().inset_0().text_size(px(10.)).line_height(px(13.));
        // A pie and a day are not grown out of the chart that was there.
        let id = (ElementId::from(("stats-look", number * 100 + at as u64)), format!("{pie}{}", spot.day.is_some()));
        let picture = anim::follow(id, view.look(), 200, body, drawn);
        let held = stats.held.filter(|(chart, ..)| *chart == at);
        let popup = view.picked.map(|picked| self.stats_point(stats, at, spot, picked, cx));
        let places = area.clone();
        div()
            .id(("stats-chart", at))
            .relative()
            .h(px(HEIGHT))
            .child(picture)
            .children(popup)
            .children(held.map(|_| self.stats_watch(number, cx)))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let left = places.get().left().as_f32();
                    let Some(stats) = this.stats(number) else { return };
                    let Some(view) = stats.charts.get_mut(at).map(Spot::shown_mut) else { return };
                    if view.pie.is_some() {
                        return;
                    }
                    let point = view.nearest((event.position.x.as_f32() - left) / INNER);
                    // A second press takes the numbers away.
                    if view.picked == Some(point) {
                        view.picked = None;
                    } else {
                        view.picked = Some(point);
                        stats.held = Some((at, Held::Point, left));
                    }
                    cx.notify();
                }),
            )
            .when(pie, |el| {
                el.on_mouse_move(cx.listener(move |this, event: &MouseMoveEvent, _, cx| {
                    let from = event.position - area.get().center();
                    let Some(spot) = this.stats(number).and_then(|stats| stats.charts.get_mut(at)) else { return };
                    let over = spot.view.slice(from.x.as_f32(), from.y.as_f32(), INNER);
                    if spot.view.pie.is_some() && spot.view.picked != over {
                        spot.view.picked = over;
                        cx.notify();
                    }
                }))
                .on_hover(cx.listener(move |this, over: &bool, _, cx| {
                    let Some(spot) = this.stats(number).and_then(|stats| stats.charts.get_mut(at)) else { return };
                    if !over && spot.view.pie.is_some() {
                        spot.view.picked = None;
                        cx.notify();
                    }
                }))
            })
            .into_any_element()
    }

    /// The mouse may leave the chart while it holds something.
    fn stats_watch(&self, number: u64, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.weak_entity();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let moved = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    if phase.bubble() {
                        let _ = moved.update(cx, |this, cx| this.stats_drag(number, event.position.x.as_f32(), cx));
                    }
                });
                window.on_mouse_event(move |_: &MouseUpEvent, phase, _, cx| {
                    if phase.capture() {
                        let _ = view.update(cx, |this, cx| {
                            if let Some(stats) = this.stats(number) {
                                stats.held = None;
                            }
                            cx.notify();
                        });
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    /// The numbers of a point: PointDetailsWidget, and PaintDetails in a pie
    fn stats_point(&self, stats: &Stats, at: usize, spot: &Spot, picked: usize, cx: &mut Context<Self>) -> Div {
        let (number, view) = (stats.number, spot.shown());
        let line = |name: &str, part: Option<String>, value: f64, color: &'static str| {
            div()
                .flex()
                .gap(px(6.))
                .pt(px(4.))
                .children(part.map(|part| div().w(px(30.)).child(part)))
                .child(div().flex_1().child(name.to_string()))
                .child(div().flex_none().text_color(c(color)).child(spaced(value)))
        };
        // statisticsDetailsPopupPadding and statisticsDetailsPopupMargins
        let popup = div()
            .id(("stats-point", at))
            .m(px(6.))
            .px(px(12.))
            .pt(px(8.))
            .pb(px(11.))
            .rounded(px(8.))
            .bg(c("boxBg"))
            .shadow(crate::kit::shadow::menu())
            .whitespace_nowrap()
            .text_size(px(12.))
            .line_height(px(16.));
        let place = div().absolute().top_0();
        if view.pie.is_some() {
            let (from, to) = view.ends();
            let one = &view.chart.lines[picked];
            let value = view.parts(from, to)[picked].1;
            return place.right_0().child(popup.pt(px(4.)).child(line(&one.name, None, value, one.color)));
        }
        let numbers = view.numbers(picked);
        // Nothing is inside of a point where there is nothing.
        let deeper = spot.day.is_none()
            && (view.chart.kind == Kind::Shares || !view.chart.token.is_empty())
            && numbers.iter().any(|(.., value)| *value > 0.);
        let color = c("windowSubTextFg");
        let arrow = canvas(
            |_, _, _| (),
            move |bounds, _, window, _| {
                // statisticsDetailsArrowShift and statisticsDetailsArrowStroke
                let mut path = PathBuilder::stroke(px(1.5));
                let from = bounds.origin + point(px(1.), bounds.size.height / 2. - px(3.));
                path.move_to(from);
                path.line_to(from + point(px(3.), px(3.)));
                path.line_to(from + point(px(0.), px(6.)));
                if let Ok(path) = path.build() {
                    window.paint_path(path, color);
                }
            },
        );
        let head = div()
            .flex()
            .gap(px(6.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(div().flex_1().child(view.chart.moment(picked)))
            .when(deeper, |el| el.child(arrow.w(px(6.)).h(px(16.))));
        let rows = numbers.into_iter().map(|(one, part, value)| line(&one.name, part, value, one.color));
        let popup = popup.child(head).children(rows).when(deeper, |el| {
            el.cursor_pointer().on_click(cx.listener(move |this, _, _, cx| this.stats_zoom(number, at, cx)))
        });
        // The chart does not hear a press on it.
        let popup = popup.on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        let x = view.place(picked, view.look(), INNER).clamp(0., INNER);
        // Where there is more room
        if x > INNER / 2. { place.right(px(INNER - x)).child(popup) } else { place.left(px(x)).child(popup) }
    }

    /// The bar below the chart with the part that is shown: ChartWidget::Footer
    fn stats_range(&self, stats: &Stats, at: usize, view: &View, cx: &mut Context<Self>) -> Div {
        let number = stats.number;
        let held = stats.held.is_some_and(|(chart, held, _)| chart == at && held != Held::Point);
        let picture = {
            let view = view.clone();
            // The lines that are switched off sink here too.
            anim::follow(("stats-whole", at), view.whole(), 200, div().absolute().inset_0().py(px(1.)), move |el, look| {
                el.child(canvas(|_, _, _| (), move |bounds, _, window, _| view.paint(look, bounds, true, window)).size_full())
            })
        };
        // statisticsChartFooterSideRadius
        let corners = div().absolute().inset(px(-6.)).border_6().border_color(c("boxBg")).rounded(px(12.));
        let over = div().absolute().inset_0();
        let ms = if held { 1 } else { 150 };
        let over = anim::follow(("stats-range", at), [view.range.0, view.range.1], ms, over, move |el, [from, to]| {
            let free = INNER - 2. * SIDE;
            let (left, right) = (from * free, to * free + SIDE);
            let (active, still) = (c("statisticsChartActive"), c("statisticsChartInactive"));
            let side = |x: f32| {
                // statisticsChartFooterArrowHeight and statisticsChartLineWidth
                let mark = div().w(px(2.)).h(px(10.)).rounded(px(1.)).bg(c("premiumButtonFg"));
                div()
                    .absolute()
                    .left(px(x))
                    .top_0()
                    .w(px(SIDE))
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(active)
                    .child(mark)
            };
            let line = || div().absolute().left(px(left + SIDE)).w(px(right - left - SIDE)).h(px(1.)).bg(active);
            let rest = |x: f32, w: f32| div().absolute().left(px(x)).w(px(w.max(0.))).top(px(1.)).bottom(px(1.)).bg(still);
            el.child(rest(0., left).rounded_l(px(6.)))
                .child(rest(right + SIDE, INNER - right - SIDE).rounded_r(px(6.)))
                .child(side(left).rounded_l(px(6.)))
                .child(side(right).rounded_r(px(6.)))
                .child(line().top_0())
                .child(line().bottom_0())
        });
        let area = Rc::new(Cell::new(0f32));
        let place = area.clone();
        let measure = canvas(move |bounds, _, _| place.set(bounds.left().as_f32()), |_, _, _, _| ()).absolute().size_full();
        // statisticsChartFooterSkip
        div().relative().mt(px(11.)).h(px(FOOT)).child(measure).child(picture).child(corners).child(over).child(
            div().id(("stats-foot", at)).absolute().inset_0().on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    let left = area.get();
                    let Some(stats) = this.stats(number) else { return };
                    let Some(view) = stats.charts.get_mut(at).map(Spot::shown_mut) else { return };
                    let x = event.position.x.as_f32() - left;
                    match view.grip(x, INNER) {
                        Some((grip, from)) => stats.held = Some((at, Held::Range(grip, from), left)),
                        None => view.center(x, INNER),
                    }
                    cx.notify();
                }),
            ),
        )
    }

    /// The names of the lines, which switch them on and off: ChartLinesFilterWidget
    fn stats_lines(&self, stats: &Stats, at: usize, view: &View, cx: &mut Context<Self>) -> Div {
        let (number, chart) = (stats.number, &view.chart);
        let names = chart.lines.iter().enumerate().filter(|_| chart.lines.len() > 1).map(|(line, one)| {
            let (on, color) = (!view.hidden.contains(&line), c(one.color));
            let (name, white) = (one.name.clone(), c("premiumButtonFg"));
            // FlatCheckbox: the check comes in the second half of the way.
            let chip = div()
                .h(px(24.))
                .rounded(px(12.))
                .border_2()
                .border_color(color)
                .flex()
                .items_center()
                .whitespace_nowrap()
                .text_size(px(12.));
            let chip = anim::follow(("stats-chip", at * 100 + line), [f32::from(on)], 300, chip, move |el, [on]| {
                let filled = (on * 2.).min(1.);
                let check = ((on - 0.5) * 2.).max(0.);
                let mark = canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let mut path = PathBuilder::stroke(px(2.));
                        let from = bounds.origin + point(px(4.), bounds.size.height / 2. + px(4.));
                        path.move_to(from - point(px(3.), px(3.)) * check);
                        path.line_to(from);
                        path.line_to(from + point(px(6.), px(-6.)) * check);
                        if check > 0.
                            && let Ok(path) = path.build()
                        {
                            window.paint_path(path, white);
                        }
                    },
                );
                el.px(px(16. - 5. * on))
                    .bg(color.opacity(filled))
                    .text_color(if filled > 0.5 { white } else { color })
                    .child(mark.w(px(15. * on)).h_full())
                    .child(name)
            });
            let shaken = stats.kept.filter(|(chart, kept, _)| (*chart, *kept) == (at, line)).map(|(.., times)| times);
            let chip = match shaken {
                Some(times) => {
                    let id = (ElementId::from(("stats-shake", at * 100 + line)), times.to_string());
                    let moved = |el: Div, t: f32| el.relative().left(px(anim::shake(t)));
                    anim::show_as(id, 300, |t| t, div().child(chip), moved).into_any_element()
                }
                None => chip.into_any_element(),
            };
            div().id(("stats-line", at * 100 + line)).cursor_pointer().child(chip).on_click(cx.listener(
                move |this, _, _, cx| {
                    let Some(stats) = this.stats(number) else { return };
                    let Some(view) = stats.charts.get_mut(at).map(Spot::shown_mut) else { return };
                    if view.seen() == [line] {
                        // One of them has to stay.
                        stats.kept = Some((at, line, stats.kept.map_or(0, |(.., times)| times + 1)));
                    } else {
                        if !view.hidden.remove(&line) {
                            view.hidden.insert(line);
                        }
                        view.picked = None;
                    }
                    cx.notify();
                },
            ))
        });
        let names: Vec<_> = names.collect();
        // statisticsFilterButtonsPadding with the margins of the buttons
        div().pt(px(15.)).pb(px(13.)).flex().flex_wrap().gap(px(8.)).children(names)
    }
}

/// The lines of the scale
fn ruler_all(places: &[f32], top: f32, high: f32) -> Vec<Div> {
    // kRulerLineAlpha
    let line = |place: &f32| {
        let line = div().absolute().left_0().top(px(top + high * place)).w_full().h(px(1.));
        line.bg(c("boxTextFg").opacity(0.06))
    };
    places.iter().map(line).collect()
}

/// The name of a chart with the dates below it: Statistic::Header
fn title(name: &'static str, dates: String, beside: Option<AnyElement>) -> Div {
    // statisticsChartHeaderHeight, statisticsChartHeaderPadding
    div()
        .min_h(px(if dates.is_empty() { 20. } else { 36. }))
        .mb(px(10.))
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(14.))
                        .text_color(c("windowActiveTextFg"))
                        .child(name),
                )
                .when(!dates.is_empty(), |el| {
                    el.child(div().text_size(px(11.)).line_height(px(16.)).text_color(c("windowSubTextFg")).child(dates))
                }),
        )
        .children(beside)
}

/// statisticsHeaderButton
fn small_link(id: impl Into<ElementId>, label: &'static str) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .h(px(20.))
        .px(px(7.))
        .rounded(px(4.))
        .flex()
        .items_center()
        .cursor_pointer()
        .hover(|s| s.bg(c("lightButtonBgOver")))
        .font_weight(FontWeight::SEMIBOLD)
        .text_size(px(11.))
        .text_color(c("lightButtonFg"))
        .child(label)
}

/// statisticsShowMoreButton
fn more(id: impl Into<gpui::SharedString>) -> gpui::Stateful<Div> {
    plain_row(id).text_color(c("lightButtonFg")).child(t("lng_stories_show_more"))
}

/// Where a post was passed on in public, and how often
async fn copies_of(chat: i64, message: i64, client: i32) -> (i32, Vec<(i64, i64, i32)>) {
    let found = match crate::stories::story::number(message) {
        Some(story) => functions::get_story_public_forwards(chat, story, String::new(), 50, client).await,
        None => functions::get_message_public_forwards(chat, message, String::new(), 50, client).await,
    };
    let found = match found {
        Ok(enums::PublicForwards::PublicForwards(found)) => found,
        Err(error) => {
            eprintln!("TDLib: {} {}", error.code, error.message);
            return (0, Vec::new());
        }
    };
    let copies = found.forwards.into_iter().map(|copy| match copy {
        enums::PublicForward::Message(copy) => {
            let seen = copy.message.interaction_info.map_or(0, |info| info.view_count);
            (copy.message.chat_id, copy.message.id, seen)
        }
        enums::PublicForward::Story(copy) => {
            let seen = copy.story.interaction_info.map_or(0, |info| info.view_count);
            (copy.story.poster_chat_id, 0, seen)
        }
    });
    let copies: Vec<_> = copies.collect();
    (found.total_count.max(copies.len() as i32), copies)
}

async fn about_story(chat: i64, story: i32, client: i32) -> Result<Parts, types::Error> {
    let enums::StoryStatistics::StoryStatistics(found) =
        functions::get_story_statistics(chat, story, true, client).await?;
    let mut stats = Stats::default();
    let (public, copies) = copies_of(chat, crate::stories::story::message(story), client).await;
    if let Ok(enums::Story::Story(story)) = functions::get_story(chat, story, false, client).await
        && let Some(info) = story.interaction_info
    {
        stats.numbers = vec![
            alone("lng_stats_overview_message_views", info.view_count as f64),
            alone("lng_stats_overview_message_public_shares", public as f64),
            alone("lng_manage_peer_reactions", info.reaction_count as f64),
            alone("lng_stats_overview_message_private_shares", (info.forward_count - public).max(0) as f64),
        ];
    }
    stats.copies = copies;
    let charts = vec![
        ("lng_chart_title_message_interaction", Kind::Double, found.story_interaction_graph),
        ("lng_chart_title_reactions_by_emotion", Kind::Steps, found.story_reaction_graph),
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
    let (public, copies) = copies_of(chat, message, client).await;
    if let Ok(enums::Message::Message(post)) = functions::get_message(chat, message, client).await
        && let Some(info) = post.interaction_info
    {
        let reactions = info.reactions.iter().flat_map(|all| &all.reactions);
        let reactions: i32 = reactions.map(|reaction| reaction.total_count).sum();
        stats.numbers = vec![
            alone("lng_stats_overview_message_views", info.view_count as f64),
            alone("lng_stats_overview_message_public_shares", public as f64),
            alone("lng_manage_peer_reactions", reactions as f64),
            alone("lng_stats_overview_message_private_shares", (info.forward_count - public).max(0) as f64),
        ];
    }
    stats.copies = copies;
    let charts = vec![
        ("lng_chart_title_message_interaction", Kind::Double, found.message_interaction_graph),
        ("lng_chart_title_reactions_by_emotion", Kind::Steps, found.message_reaction_graph),
    ];
    Ok((stats, charts))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_demonstration_has_every_kind_of_chart() {
        let kinds: Vec<_> = demo(false, false).charts.iter().map(|spot| spot.view.chart.kind).collect();
        assert_eq!(kinds, [Kind::Lines, Kind::Bars, Kind::Shares, Kind::Double, Kind::Steps]);
        assert!(demo(false, true).lists.iter().all(|list| !list.people.is_empty()));
    }

    #[test]
    fn the_file_has_the_numbers_and_the_charts() {
        let sheets = sheets(&demo(false, false));
        assert_eq!(sheets.len(), 6);
        assert_eq!(sheets[0].rows[1][1..], [Field::Number(5130.), Field::Number(4200.)]);
        // The notifications are not compared.
        assert_eq!(sheets[0].rows[2].len(), 2);
        assert_eq!((sheets[2].rows.len(), sheets[2].rows[0].len()), (61, 4));
        assert!(matches!(sheets[2].rows[1][0], Field::Date(_)));
    }

    #[test]
    fn a_file_is_named_after_its_chat() {
        assert_eq!(file_name(" Мой:  блог ", None, 19_676), "Мой_ блог_2023-11-15.xlsx");
        assert_eq!(file_name("a", Some(5 << 20), 19_676), "a_5_2023-11-15.xlsx");
    }

    #[test]
    fn only_what_was_done_is_told() {
        let counts = [(3, "lng_stats_member_deletions"), (0, "lng_stats_member_bans"), (1, "lng_stats_member_restrictions")];
        assert_eq!(deeds(&counts), "3 удаления, 1 ограничение");
    }
}
