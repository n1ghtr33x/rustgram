//! After how long the messages of new chats delete themselves:
//! settings/sections/settings_global_ttl.cpp.

use crate::kit::lang::t;
use super::{wheel::Wheel, *};
use crate::{
    kit::lang::{tf, tn},
    settings::account::{Purpose, Step},
};
use gpui::{AnyElement, px};
use tdlib_rs::functions;

const DAY: i32 = 86400;
const WEEK: i32 = 7 * DAY;
const MONTH: i32 = 31 * DAY;

/// TTLBox of menu_ttl.cpp
pub const PERIODS: [i32; 16] = [
    DAY,
    2 * DAY,
    3 * DAY,
    4 * DAY,
    5 * DAY,
    6 * DAY,
    WEEK,
    2 * WEEK,
    3 * WEEK,
    MONTH,
    2 * MONTH,
    3 * MONTH,
    4 * MONTH,
    5 * MONTH,
    6 * MONTH,
    365 * DAY,
];

/// Hours, days and the like in words: the number and the name of the unit
fn units(seconds: i32) -> (&'static str, i64) {
    let whole = |unit: i32| (seconds / unit) as i64;
    match seconds {
        ..82801 => ("hours", whole(3600)),
        82801..518401 => ("days", whole(DAY)),
        518401..1814401 => ("weeks", whole(WEEK)),
        1814401..29462401 => ("months", whole(MONTH)),
        _ => ("years", (seconds as f64 / (365 * DAY) as f64).round() as i64),
    }
}

/// FormatTTL of ui/text/format_values.cpp
pub fn period(seconds: i32) -> String {
    let (unit, count) = units(seconds);
    tn(&format!("lng_{unit}"), count, &[])
}

/// FormatTTLAfter: the same in the case that "after" needs
pub fn after(seconds: i32) -> String {
    let (unit, count) = units(seconds);
    tn(&format!("lng_settings_ttl_after_{unit}"), count, &[])
}

impl Rustgram {
    pub fn timer_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(now) = settings.idle.get(&Idle::Messages).copied() else {
            return vec![note(t("own_loading")).pt(px(14.)).into_any_element()];
        };
        let mut times = vec![0, DAY, WEEK, MONTH];
        if !times.contains(&now) {
            times.push(now);
            times.sort();
        }
        let mut body = vec![head(t("lng_settings_ttl_after_subtitle")).into_any_element()];
        body.extend(times.into_iter().map(|time| {
            let name = if time == 0 { t("lng_settings_ttl_after_off").into() } else { after(time) };
            choice(format!("timer-{time}"), name, time == now)
                .on_click(cx.listener(move |this, _, window, cx| this.ask_timer(time, window, cx)))
                .into_any_element()
        }));
        body.push(
            row("timer-custom", t("lng_settings_ttl_after_custom"), String::new())
                .on_click(cx.listener(move |this, _, window, cx| {
                    let at = PERIODS.iter().position(|time| *time >= now).unwrap_or(PERIODS.len() - 1);
                    this.ask_form(Step::Period { wheel: Wheel::new(PERIODS.len(), at) }, window, cx)
                }))
                .into_any_element(),
        );
        let link = t("lng_settings_ttl_after_about_link");
        let about = note_link(
            "timer-apply",
            tf("lng_settings_ttl_after_about", &[("link", link)]),
            link,
            cx.listener(|this, _, window, cx| this.choose_people(Purpose::Timer, Exceptions::default(), window, cx)),
        );
        body.push(about.into_any_element());
        body
    }

    /// A timer for new chats is asked about once: when there was none.
    pub fn ask_timer(&mut self, seconds: i32, window: &mut Window, cx: &mut Context<Self>) {
        let now = self.settings.as_ref().and_then(|settings| settings.idle.get(&Idle::Messages).copied());
        match now {
            Some(now) if now == seconds => {}
            Some(0) => self.ask_form(Step::Timer { seconds }, window, cx),
            _ => self.start_timer(seconds, cx),
        }
    }

    pub fn start_timer(&mut self, seconds: i32, cx: &mut Context<Self>) {
        self.set_idle(Idle::Messages, seconds, cx);
        if seconds > 0 {
            self.notify_user(tf("lng_settings_ttl_after_toast", &[("after_duration", &after(seconds))]), cx);
        }
    }

    /// Gives the timer of new chats to those that are there already.
    pub fn time_chats(&mut self, chats: Vec<i64>, cx: &mut Context<Self>) {
        let now = self.settings.as_ref().and_then(|settings| settings.idle.get(&Idle::Messages).copied());
        let Some(seconds) = now.filter(|_| !chats.is_empty()) else { return };
        let Some(client) = self.client() else {
            for chat in &chats {
                if let Some(chat) = self.chat_mut(*chat) {
                    chat.timer = seconds;
                }
            }
            return self.told_timed(chats.len(), seconds, cx);
        };
        cx.spawn(async move |this, cx| {
            let (mut done, mut wrong) = (0, None);
            for chat in chats {
                match functions::set_chat_message_auto_delete_time(chat, seconds, client).await {
                    Ok(()) => done += 1,
                    Err(error) => wrong = Some(error),
                }
            }
            let _ = this.update(cx, |this, cx| match wrong {
                Some(error) => this.settings_failed(error, cx),
                None => this.told_timed(done, seconds, cx),
            });
        })
        .detach();
    }

    fn told_timed(&mut self, count: usize, seconds: i32, cx: &mut Context<Self>) {
        let count = count as i64;
        let text = match seconds {
            0 => tn("lng_settings_ttl_select_chats_disabled_toast", count, &[]),
            _ => tn("lng_settings_ttl_select_chats_toast", count, &[("duration", &period(seconds))]),
        };
        self.notify_user(text, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn periods_have_names() {
        assert_eq!(units(3600), ("hours", 1));
        let days = PERIODS.map(units);
        assert_eq!(days[..6], [1, 2, 3, 4, 5, 6].map(|n| ("days", n)));
        assert_eq!(days[6..9], [1, 2, 3].map(|n| ("weeks", n)));
        assert_eq!(days[9..15], [1, 2, 3, 4, 5, 6].map(|n| ("months", n)));
        assert_eq!(days[15], ("years", 1));
        for time in PERIODS {
            assert!(!period(time).is_empty() && !after(time).is_empty());
        }
    }
}
