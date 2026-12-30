//! Boosts of a channel or group, and what companies tell about themselves.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::lang::{t, tf, tn},
    kit::theme::c,
    messages::later::small,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px, relative};
use tdlib_rs::{
    enums::{ChatBoostLink, ChatBoostSlots, ChatBoostStatus},
    functions, types,
};

#[derive(Clone, Default)]
pub struct Boosts {
    pub chat: i64,
    status: Option<types::ChatBoostStatus>,
    /// Boosts of the user that can be given to this chat
    free: Vec<i32>,
    link: String,
    failed: Option<String>,
    busy: bool,
}

/// The boosts that are not in use, then those that may be taken from other chats.
fn free(slots: &[types::ChatBoostSlot], chat: i64, now: i64) -> Vec<i32> {
    let fits = |slot: &&types::ChatBoostSlot| {
        let other = slot.currently_boosted_chat_id;
        other == 0 || other != chat && slot.cooldown_until_date as i64 <= now
    };
    let mut slots: Vec<_> = slots.iter().filter(fits).collect();
    slots.sort_by_key(|slot| slot.currently_boosted_chat_id != 0);
    slots.into_iter().map(|slot| slot.slot_id).collect()
}

/// How far the chat is from one level to the next, from 0 to 1
fn way(status: &types::ChatBoostStatus) -> f32 {
    let (from, to) = (status.current_level_boost_count, status.next_level_boost_count);
    if to <= from {
        return 1.;
    }
    ((status.boost_count - from) as f32 / (to - from) as f32).clamp(0., 1.)
}

fn time(minutes: i32) -> String {
    let minutes = minutes.rem_euclid(1440);
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}

/// `Пн-Пт 09:00-18:00`, one line for days that are the same. Minutes count from Monday.
pub fn hours(intervals: &[types::BusinessOpeningHoursInterval]) -> String {
    const DAY: i32 = 1440;
    let name = |day: usize| {
        t([
            "lng_weekday1", "lng_weekday2", "lng_weekday3", "lng_weekday4", "lng_weekday5", "lng_weekday6",
            "lng_weekday7",
        ][day])
    };
    let mut days = vec![Vec::new(); 7];
    for interval in intervals {
        let (mut start, end) = (interval.start_minute.max(0), interval.end_minute);
        while start < end {
            let day = start / DAY;
            // A night goes to the day it begins on; only longer times are cut.
            let stop = if end - start <= DAY { end } else { (day + 1) * DAY };
            if let Some(day) = days.get_mut(day as usize) {
                day.push((start % DAY, stop - start));
            }
            start = stop;
        }
    }
    let words = |day: &Vec<(i32, i32)>| -> String {
        if day.is_empty() {
            return t("lng_info_hours_closed").into();
        }
        if day.iter().any(|(_, long)| *long >= DAY) {
            return t("lng_info_hours_open_full").into();
        }
        let parts = day.iter().map(|(start, long)| format!("{}-{}", time(*start), time(start + long)));
        parts.collect::<Vec<_>>().join(", ")
    };
    let mut lines: Vec<String> = Vec::new();
    let mut from = 0;
    for day in 0..7 {
        if day == 6 || days[day + 1] != days[from] {
            let name = match day - from {
                0 => name(day).to_string(),
                _ => format!("{}-{}", name(from), name(day)),
            };
            lines.push(format!("{name}: {}", words(&days[from])));
            from = day + 1;
        }
    }
    lines.join("\n")
}

/// Lines for the profile of a company
pub fn company(info: &types::BusinessInfo) -> Vec<(String, &'static str)> {
    let mut lines = Vec::new();
    if let Some(place) = info.location.as_ref().filter(|place| !place.address.is_empty()) {
        lines.push((place.address.clone(), t("lng_info_location_label")));
    }
    let open = info.local_opening_hours.as_ref().or(info.opening_hours.as_ref());
    if let Some(open) = open.filter(|open| !open.opening_hours.is_empty()) {
        let now = if info.next_close_in > 0 { "lng_info_work_open" } else { "lng_info_work_closed" };
        lines.push((format!("{}\n{}", t(now), hours(&open.opening_hours)), t("lng_info_hours_label")));
    }
    lines
}

impl Rustgram {
    fn boosts(&mut self, chat: i64) -> Option<&mut Boosts> {
        self.open_box(|dialog| match dialog {
            Dialog::Boosts(boosts) if boosts.chat == chat => Some(boosts),
            _ => None,
        })
    }

    pub fn ask_boosts(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let status = types::ChatBoostStatus {
                level: 2,
                boost_count: 7,
                current_level_boost_count: 4,
                next_level_boost_count: 10,
                ..Default::default()
            };
            let link = "https://t.me/example?boost".into();
            let boosts = Boosts { chat, status: Some(status), free: vec![1], link, ..Boosts::default() };
            return self.ask(Dialog::Boosts(boosts), window, cx);
        };
        self.ask(Dialog::Boosts(Boosts { chat, ..Boosts::default() }), window, cx);
        self.load_boosts(chat, client, cx);
    }

    fn load_boosts(&mut self, chat: i64, client: i32, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let status = functions::get_chat_boost_status(chat, client).await;
            // People without Premium have none, that is not an error.
            let slots = match functions::get_available_chat_boost_slots(client).await {
                Ok(ChatBoostSlots::ChatBoostSlots(found)) => found.slots,
                Err(_) => Vec::new(),
            };
            let link = match functions::get_chat_boost_link(chat, client).await {
                Ok(ChatBoostLink::ChatBoostLink(found)) => found.link,
                Err(_) => String::new(),
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(boosts) = this.boosts(chat) {
                    match status {
                        Ok(ChatBoostStatus::ChatBoostStatus(status)) => boosts.status = Some(status),
                        Err(error) => boosts.failed = Some(error.message),
                    }
                    boosts.free = free(&slots, chat, crate::telegram::model::now());
                    boosts.link = link;
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Gives one boost of the user to the chat.
    pub fn boost(&mut self, chat: i64, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        let Some(boosts) = self.boosts(chat).filter(|boosts| !boosts.busy) else { return };
        let Some(slot) = boosts.free.first().copied() else { return };
        let Some(client) = client else {
            boosts.free.clear();
            if let Some(status) = &mut boosts.status {
                status.boost_count += 1;
            }
            cx.notify();
            return;
        };
        boosts.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let done = functions::boost_chat(chat, vec![slot], client).await;
            let _ = this.update(cx, |this, cx| {
                if let Some(boosts) = this.boosts(chat) {
                    boosts.busy = false;
                }
                match done {
                    Ok(_) => {
                        let words = tf("lng_boost_channel_you_title", &[("channel", &this.chat_name(chat))]);
                        this.notify_user(words, cx);
                        this.load_boosts(chat, client, cx);
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                    }
                }
            });
        })
        .detach();
    }

    pub fn boosts_box(&self, boosts: &Boosts, cx: &mut Context<Self>) -> (Div, &'static str) {
        let quiet = |text: String| div().text_color(c("windowSubTextFg")).child(text);
        if let Some(error) = &boosts.failed {
            return (quiet(tf("own_did_not_work", &[("reason", error)])), "");
        }
        let Some(status) = &boosts.status else { return (quiet(t("lng_contacts_loading").into()), "") };
        let count = |n: i32| tn("lng_boosts_list_title", n as i64, &[]);
        let left = status.next_level_boost_count - status.boost_count;
        let next = if left > 0 {
            format!("{}: {left}", t("lng_boosts_next_level"))
        } else {
            t("lng_boost_channel_title_max").into()
        };
        let link = boosts.link.clone();
        let own = boosts.free.is_empty();
        let channel = self.is_channel(boosts.chat);
        let words = t("own_with_levels_come_stories").to_string();
        let body = div()
            .child(
                div()
                    .flex()
                    .justify_between()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(tn("lng_boost_level", status.level as i64, &[]))
                    .child(count(status.boost_count)),
            )
            .child(
                div().mt(px(10.)).h(px(8.)).rounded(px(4.)).bg(c("windowBgOver")).child(
                    div()
                        .h_full()
                        .w(relative(way(status)))
                        .rounded(px(4.))
                        .bg(c("windowBgActive")),
                ),
            )
            .child(quiet(next).mt(px(10.)))
            .child(quiet(words).mt(px(10.)))
            .when(own, |el| {
                let words = if channel { "lng_boost_channel_ask" } else { "lng_boost_group_ask" };
                el.child(div().mt(px(10.)).text_color(c("windowSubTextFg")).child(emoji::rich(t(words))))
            })
            .when(!link.is_empty(), |el| {
                el.child(
                    small("boost-link", t("lng_boost_channel_ask_button"), "windowActiveTextFg")
                        .mt(px(14.))
                        .on_click(cx.listener(move |this, _, _, cx| this.copy_text(link.clone(), cx))),
                )
            });
        let action = match (own, boosts.busy) {
            (true, _) => "",
            (_, true) => t("own_intro_wait"),
            _ if channel => t("lng_boost_channel_button"),
            _ => t("lng_boost_group_button"),
        };
        (body, action)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn open(list: &[(i32, i32)]) -> String {
        let interval = |(start, end): &(i32, i32)| types::BusinessOpeningHoursInterval {
            start_minute: *start,
            end_minute: *end,
        };
        hours(&list.iter().map(interval).collect::<Vec<_>>())
    }

    #[test]
    fn days_with_the_same_hours_share_a_line() {
        let day = |day: i32, from: i32, to: i32| (day * 1440 + from * 60, day * 1440 + to * 60);
        let week: Vec<_> = (0..5).map(|d| day(d, 9, 18)).collect();
        assert_eq!(open(&week), "Пн-Пт: 09:00-18:00\nСб-Вс: закрыто");
        // A bar that closes at two in the night
        assert_eq!(open(&[day(6, 20, 26)]), "Пн-Сб: закрыто\nВс: 20:00-02:00");
        assert_eq!(open(&[day(0, 9, 13), day(0, 14, 18)]), "Пн: 09:00-13:00, 14:00-18:00\nВт-Вс: закрыто");
        assert_eq!(open(&[(0, 7 * 1440)]), "Пн-Вс: круглосуточно");
    }

    #[test]
    fn unused_boosts_go_first() {
        let slot = |slot_id, chat, until| types::ChatBoostSlot {
            slot_id,
            currently_boosted_chat_id: chat,
            cooldown_until_date: until,
            ..Default::default()
        };
        let slots = [slot(1, 5, 0), slot(2, 7, 0), slot(3, 0, 0), slot(4, 8, 900)];
        assert_eq!(free(&slots, 5, 100), [3, 2]);
    }

    #[test]
    fn progress_stays_inside() {
        let status = |count, from, to| types::ChatBoostStatus {
            boost_count: count,
            current_level_boost_count: from,
            next_level_boost_count: to,
            ..Default::default()
        };
        assert_eq!(way(&status(7, 4, 10)), 0.5);
        assert_eq!(way(&status(20, 20, 0)), 1.);
    }
}
