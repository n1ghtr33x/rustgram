//! What companies tell about themselves.

use crate::kit::lang::t;
use tdlib_rs::types;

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
}
