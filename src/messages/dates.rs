//! Going to a day of the open chat, chosen in a calendar, and the calendar
//! itself, which the time of sending is chosen in too.

use crate::kit::lang::t;
use crate::{
    messages::later::small,
    kit::boxes::Dialog,
    messages::history::Place,
    kit::icons::icon,
    telegram::model::{self, ChatKind},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{Message, Messages},
    functions,
};

/// Telegram began in August 2013.
pub const FIRST: (i64, u32) = (2013, 8);
const DAY: i64 = 86400;
/// TDLib shifts the numbers of messages by 20 bits.
const FIRST_ID: i64 = 1 << 20;
const MONTHS: [&str; 12] = [
    "lng_month1", "lng_month2", "lng_month3", "lng_month4", "lng_month5", "lng_month6", "lng_month7", "lng_month8", "lng_month9",
    "lng_month10", "lng_month11", "lng_month12",
];

/// The month that many months away.
fn step((year, month): (i64, u32), by: i64) -> (i64, u32) {
    let all = year * 12 + month as i64 - 1 + by;
    (all.div_euclid(12), all.rem_euclid(12) as u32 + 1)
}

/// The empty places before the first day, the number of that day and how
/// many days there are.
pub fn shape((year, month): (i64, u32)) -> (usize, i64, i64) {
    let first = model::days(year, month, 1);
    let (next_year, next_month) = step((year, month), 1);
    // 1970-01-01 was a Thursday.
    ((first + 3).rem_euclid(7) as usize, first, model::days(next_year, next_month, 1) - first)
}

/// The first and last of the chosen days include this one.
fn within(days: &[i64], day: i64) -> bool {
    matches!((days.first(), days.last()), (Some(from), Some(to)) if (*from..=*to).contains(&day))
}

/// The third day begins a new choice.
fn choose(days: &mut Vec<i64>, day: i64) {
    if days.len() > 1 {
        days.clear();
    }
    if days.first() != Some(&day) {
        days.push(day);
        days.sort_unstable();
    }
}

/// What a calendar lets choose: the month it shows, and the first and the last
/// of its days
pub struct Page {
    pub shown: (i64, u32),
    pub days: (i64, i64),
}

pub fn date_name(day: i64) -> String {
    let (year, month, day) = model::civil(day);
    format!("{day:02}.{month:02}.{year}")
}

/// When the days begin and end, for Telegram
pub fn day_bounds(from: i64, to: i64) -> (i64, i64) {
    let start = |day: i64| model::from_local(day * DAY);
    (start(from), start(to + 1) - 1)
}

impl Rustgram {
    /// Opens the calendar at the month of a message.
    pub fn ask_day(&mut self, date: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected.is_none() {
            return;
        }
        let (year, month, _) = model::civil(model::day(date));
        let day = model::day(date);
        self.ask(Dialog::Dates { year, month, day, pick: None }, window, cx);
    }

    /// The arrows and the keys for pages turn the months, and Home and End go
    /// to the first and to the last one: CalendarBox::keyPressEvent.
    pub fn dates_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(Dialog::Dates { year, month, .. }) = &mut self.dialog else { return false };
        let (this_year, this_month, _) = model::civil(model::day(model::now()));
        let last = (this_year, this_month);
        let to = match key {
            "left" | "up" | "pageup" => step((*year, *month), -1),
            "right" | "down" | "pagedown" => step((*year, *month), 1),
            "home" => FIRST,
            "end" => last,
            _ => return false,
        };
        (*year, *month) = to.clamp(FIRST, last);
        cx.notify();
        true
    }

    /// Another month in the calendar of the open box
    fn dates_turn(&mut self, to: (i64, u32), cx: &mut Context<Self>) {
        match &mut self.dialog {
            Some(Dialog::Dates { year, month, .. }) => (*year, *month) = to,
            Some(Dialog::When(when)) => when.month = Some(to),
            Some(Dialog::Export) => self.export.month = to,
            _ => {}
        }
        cx.notify();
    }

    /// A click on a day
    fn dates_take(&mut self, day: i64, window: &mut Window, cx: &mut Context<Self>) {
        match &mut self.dialog {
            Some(Dialog::Dates { pick: Some(days), .. }) => {
                choose(days, day);
                cx.notify();
            }
            Some(Dialog::When(_)) => self.when_day(day, window, cx),
            Some(Dialog::Export) => self.export_day(Some(day), cx),
            _ => {
                self.close_dialog(window, cx);
                self.go_to_day(day, cx);
            }
        }
    }

    /// The date of the message at the top of what is visible.
    pub fn date_in_view(&self) -> i64 {
        let top = self.list.logical_scroll_top().item_ix;
        let dates = self.rows.iter().enumerate().filter_map(|(at, row)| match row {
            crate::ui::Row::Message { message, .. } => Some((at, message.date)),
            _ => None,
        });
        let mut last = model::now();
        for (at, date) in dates {
            last = date;
            if at >= top {
                break;
            }
        }
        last
    }

    pub fn dates_box(
        &self,
        year: i64,
        month: u32,
        chosen: i64,
        pick: Option<&[i64]>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let (year_first, month_first) = FIRST;
        let days = (model::days(year_first, month_first, 1), model::day(model::now()));
        self.calendar(Page { shown: (year, month), days }, chosen, pick, scale, cx)
            .children(self.drop_days_row(pick, cx))
    }

    pub fn calendar(
        &self,
        Page { shown, days }: Page,
        chosen: i64,
        pick: Option<&[i64]>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let (year, month) = shown;
        let today = model::day(model::now());
        let [earliest, last] = [days.0, days.1].map(|day| {
            let (year, month, _) = model::civil(day);
            (year, month)
        });
        let arrow = |id: &'static str, by: i64, turned: bool, cx: &mut Context<Self>| {
            // A year is never more than what there is.
            let to = step(shown, by).clamp(earliest, last);
            let on = to != shown;
            let color = c("menuIconFg");
            let name = if turned { "history_down_arrow" } else { "history_up_arrow" };
            div()
                .id(id)
                .size(px(36.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .child(icon(name, if on { color } else { color.opacity(0.35) }, scale))
                .when(on, |el| {
                    el.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))).on_click(cx.listener(
                        move |this, _, _, cx| this.dates_turn(to, cx),
                    ))
                })
        };
        let year_link = |id: &'static str, by: i64, cx: &mut Context<Self>| {
            let to = step(shown, by).clamp(earliest, last);
            let label = (year + by.signum()).to_string();
            let there = to.0 != year;
            div()
                .id(id)
                .w(px(44.))
                .text_center()
                .text_color(c("windowActiveTextFg"))
                .when(there, |el| {
                    el.cursor_pointer().hover(|s| s.opacity(0.8)).child(label).on_click(cx.listener(
                        move |this, _, _, cx| this.dates_turn(to, cx),
                    ))
                })
        };
        let cell = || div().w(px(38.)).h(px(38.)).flex().items_center().justify_center();
        let (skip, first, count) = shape(shown);
        let weekdays = [t("lng_weekday1"), t("lng_weekday2"), t("lng_weekday3"), t("lng_weekday4"), t("lng_weekday5"), t("lng_weekday6"), t("lng_weekday7")]
            .map(|name| cell().h(px(28.)).text_color(c("windowSubTextFg")).child(name));
        let mut grid = div().flex().flex_wrap().w(px(7. * 38.));
        for _ in 0..skip {
            grid = grid.child(cell());
        }
        for number in 0..count {
            let day = first + number;
            let on = (days.0..=days.1).contains(&day);
            let picked = match pick {
                Some(days) => days.contains(&day),
                None => day == chosen,
            };
            let between = pick.is_some_and(|days| within(days, day)) && !picked;
            grid = grid.child(
                cell().child(
                    div()
                        .id(("day", number as u64))
                        .size(px(34.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child((number + 1).to_string())
                        .when(day == today, |el| el.font_weight(FontWeight::BOLD))
                        .when(picked, |el| {
                            el.bg(c("windowBgActive")).text_color(c("windowFgActive"))
                        })
                        .when(between, |el| el.bg(c("windowBgOver")))
                        .when(!on, |el| el.text_color(c("windowSubTextFg")).opacity(0.5))
                        .when(on, |el| {
                            el.cursor_pointer()
                                .when(!picked, |el| el.hover(|s| s.bg(c("windowBgOver"))))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.dates_take(day, window, cx)
                                }))
                        }),
                ),
            );
        }
        div()
            .flex()
            .flex_col()
            .items_center()
            // The same height for every month
            .h(px(36. + 28. + 6. * 38. + 8. + 28.))
            .child(
                div()
                    .w_full()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(year_link("year-before", -12, cx))
                    .child(arrow("month-before", -1, false, cx))
                    .child(
                        div()
                            .w(px(110.))
                            .text_center()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(format!("{} {year}", t(MONTHS[month as usize - 1]))),
                    )
                    .child(arrow("month-after", 1, true, cx))
                    .child(year_link("year-after", 12, cx)),
            )
            .child(div().mt(px(8.)).flex().w(px(7. * 38.)).children(weekdays))
            .child(grid)
    }

    /// Telegram deletes by date only among people and in small groups.
    fn may_drop_days(&self) -> bool {
        let chat = self.selected.and_then(|id| self.chat(id));
        self.thread.is_none()
            && chat.is_some_and(|chat| {
                let small = chat.kind == ChatKind::Group && chat.id > crate::telegram::td::CHANNELS;
                chat.secret.is_none() && (chat.kind == ChatKind::Private || small)
            })
    }

    /// The links below the calendar
    fn drop_days_row(&self, pick: Option<&[i64]>, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.selected.filter(|_| self.may_drop_days())?;
        let row = div().w_full().flex().justify_between().mt(px(6.));
        let Some(days) = pick else {
            return Some(row.child(
                small("pick-days", t("own_delete_by_days_2"), "windowActiveTextFg").on_click(cx.listener(
                    |this, _, _, cx| {
                        if let Some(Dialog::Dates { pick, .. }) = &mut this.dialog {
                            *pick = Some(Vec::new());
                        }
                        cx.notify();
                    },
                )),
            ));
        };
        let (Some(from), Some(to)) = (days.first().copied(), days.last().copied()) else {
            let hint = t("own_press_the_first_and");
            return Some(row.text_color(c("windowSubTextFg")).child(hint));
        };
        let label = if from == to { date_name(from) } else { format!("{} - {}", date_name(from), date_name(to)) };
        Some(row.child(label).child(
            small("drop-days", t("lng_box_delete"), "attentionButtonFg").on_click(cx.listener(
                move |this, _, window, cx| {
                    let sure = crate::groups::manage::Sure::Days { chat, from, to, revoke: false };
                    this.ask(Dialog::Sure(sure), window, cx)
                },
            )),
        ))
    }

    /// Shows the first message of a day, or else the next one after it.
    pub fn go_to_day(&mut self, day: i64, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        let place = self.thread.as_ref().map(Place::of);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let Some(chat) = self.chat(id) else { return };
            let root = self.thread.as_ref().map(|thread| thread.root);
            let here = || chat.messages.iter().filter(|m| root.is_none_or(|root| m.thread == root));
            let after = here().find(|m| model::day(m.date) >= day);
            if let Some(found) = after.or(here().last()).map(|m| m.id) {
                self.jump_to(found, cx);
            }
            return;
        };
        let start = model::from_local(day * DAY);
        if let Some(place) = place {
            self.go_to_thread_day(place, start, client, cx);
            return;
        }
        cx.spawn(async move |this, cx| {
            let by_date = |date: i64| functions::get_chat_message_by_date(id, date as i32, client);
            let mut target = None;
            if let Ok(Message::Message(before)) = by_date(start - 1).await {
                // The wanted message is the one after the last of the days before.
                target = Some(before.id);
                for _ in 0..3 {
                    let page =
                        functions::get_chat_history(id, before.id, -10, 11, false, client).await;
                    let Ok(Messages::Messages(page)) = page else { break };
                    let ids = page.messages.iter().flatten().map(|m| m.id);
                    if let Some(next) = ids.filter(|id| *id > before.id).min() {
                        target = Some(next);
                        break;
                    }
                }
            } else {
                // The chat began later, so look further and further ahead.
                let now = model::now();
                let mut span = DAY;
                while target.is_none() {
                    let until = (start + span - 1).min(now);
                    if let Ok(Message::Message(found)) = by_date(until).await {
                        target = Some(found.id);
                    }
                    if until == now {
                        break;
                    }
                    span *= 2;
                }
            }
            let _ = this.update(cx, |this, cx| {
                if this.selected != Some(id) || this.thread.is_some() {
                    return;
                }
                match target {
                    Some(message) => this.jump_to(message, cx),
                    None => this.notify_user(t("own_could_not_find_messages").into(), cx),
                }
            });
        })
        .detach();
    }

    /// The same for a topic or for comments. `start` is when the day begins.
    fn go_to_thread_day(&mut self, place: Place, start: i64, client: i32, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            // Messages of the whole group are numbered in order, so the last one
            // before the day tells where to look in the topic.
            let date = (start - 1) as i32;
            let before = match functions::get_chat_message_by_date(place.chat, date, client).await {
                Ok(Message::Message(before)) => before.id,
                Err(_) => FIRST_ID,
            };
            let ids = |page: Messages| {
                let Messages::Messages(page) = page;
                page.messages.into_iter().flatten().map(|m| m.id).collect::<Vec<_>>()
            };
            let near = place.around(before, -10, 11, client).await.map(ids);
            let next = near.map(|ids| ids.into_iter().filter(|id| *id > before).min());
            let target = match next {
                // Nothing came later, so the newest one is the nearest.
                Ok(None) => place.around(0, 0, 1, client).await.map(|page| ids(page).first().copied()),
                next => next,
            };
            let _ = this.update(cx, |this, cx| {
                if this.thread_at(place).is_none() {
                    return;
                }
                match target {
                    Ok(Some(message)) => this.jump_to(message, cx),
                    Ok(None) => this.notify_user(t("own_no_messages_here_yet").into(), cx),
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(t("own_could_not_find_messages").into(), cx);
                    }
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_are_chosen_in_any_order() {
        let mut days = Vec::new();
        choose(&mut days, 9);
        choose(&mut days, 5);
        assert_eq!(days, [5, 9]);
        assert!(within(&days, 7) && !within(&days, 10) && !within(&[], 7));
        choose(&mut days, 6);
        choose(&mut days, 6);
        assert_eq!(days, [6]);
        let (start, end) = day_bounds(6, 6);
        assert_eq!((model::day(start), model::day(end), end - start), (6, 6, DAY - 1));
    }

    #[test]
    fn months_follow_each_other_over_years() {
        assert_eq!(step((2026, 12), 1), (2027, 1));
        assert_eq!(step((2026, 1), -1), (2025, 12));
        assert_eq!(step((2026, 5), -12), (2025, 5));
        assert_eq!(step((2014, 2), -12).clamp(FIRST, (2026, 12)), FIRST);
    }

    #[test]
    fn a_month_begins_on_the_right_weekday() {
        // The first of December 2026 is a Tuesday.
        let (skip, first, count) = shape((2026, 12));
        assert_eq!((skip, count), (1, 31));
        assert_eq!(model::civil(first), (2026, 12, 1));
        assert_eq!(shape((2024, 2)).2, 29);
        assert_eq!(shape((2027, 2)).2, 28);
        // Six rows are always enough.
        assert!((1..=12).all(|month| shape((2026, month)).0 + 31 <= 42));
    }
}
