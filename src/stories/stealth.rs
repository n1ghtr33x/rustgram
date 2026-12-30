//! Watching stories without being seen: the box that turns it on.
//! media_stories_stealth.cpp

use crate::{
    kit::{icons::icon, lang::{t, tf}, theme::c},
    stories::post::Task,
    telegram::model,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::functions;

/// What Telegram allows: 25 minutes, and again after three hours
const LASTS: i64 = 25 * 60;
const COOLDOWN: i64 = 3 * 3600;

/// Until when the views are hidden, and since when that may be done again
pub type Until = (i64, i64);

/// TimeLeftText
fn clock(left: i64) -> String {
    let (hours, minutes, seconds) = (left / 3600, left / 60 % 60, left % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

impl Rustgram {
    /// "Hide My View" of an author or of the story that is watched:
    /// AddStealthModeMenu
    pub fn story_hide_view(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let left = self.tales.stealth.0 - model::now();
        if left > 0 {
            let words = tf("lng_stealth_mode_already_about", &[("left", &clock(left))]);
            let said = format!("{}\n{words}", t("lng_stealth_mode_already_title"));
            return self.notify_user(said.replace("**", ""), cx);
        }
        self.story_ask_plain(Task::Stealth, window, cx);
        // The button counts the time.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(std::time::Duration::from_millis(250)).await;
                let open = this.update(cx, |this, cx| {
                    cx.notify();
                    this.story_stealth_open()
                });
                if !open.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    /// The button of the box
    pub fn story_stealth(&mut self, cx: &mut Context<Self>) {
        let now = model::now();
        if !self.may_have_status() {
            return self.notify_user(t("lng_stealth_mode_unlock_about").into(), cx);
        }
        if self.tales.stealth.1 > now {
            return self.notify_user(t("lng_stealth_mode_cooldown_tip").replace("**", ""), cx);
        }
        let client = self.client();
        cx.spawn(async move |this, cx| {
            let done = match client {
                Some(client) => functions::activate_story_stealth_mode(client).await,
                None => Ok(()),
            };
            let _ = this.update(cx, |this, cx| {
                let said = match done {
                    Ok(()) => {
                        // Telegram tells the exact time a little later.
                        this.tales.stealth = (now + LASTS, now + COOLDOWN);
                        format!("{}\n{}", t("lng_stealth_mode_enabled_tip_title"), t("lng_stealth_mode_enabled_tip"))
                    }
                    Err(error) => error.message,
                };
                this.notify_user(said.replace("**", ""), cx);
            });
        })
        .detach();
    }

    /// What the button of the box says; nothing while it has to be waited
    pub fn story_stealth_action(&self) -> &'static str {
        match self.may_have_status() {
            true if self.tales.stealth.1 > model::now() => "",
            true => t("lng_stealth_mode_enable"),
            false => t("lng_stealth_mode_unlock"),
        }
    }

    pub fn story_stealth_box(&self, scale: f32, _: &mut Context<Self>) -> Div {
        let feature = |name: &'static str, title: &'static str, about: &'static str| {
            div()
                .mt(px(14.))
                .flex()
                .gap(px(14.))
                .child(div().flex_none().child(icon(name, c("windowActiveTextFg"), scale)))
                .child(
                    div()
                        .min_w_0()
                        .child(div().font_weight(FontWeight::SEMIBOLD).child(title))
                        .child(div().text_color(c("windowSubTextFg")).child(about)),
                )
        };
        let left = self.tales.stealth.1 - model::now();
        let wait = (left > 0 && self.may_have_status()).then(|| {
            let words = tf("lng_stealth_mode_cooldown_in", &[("left", &clock(left))]);
            div().mt(px(18.)).text_center().font_weight(FontWeight::SEMIBOLD).child(words)
        });
        let about = if self.may_have_status() { "lng_stealth_mode_about" } else { "lng_stealth_mode_unlock_about" };
        div()
            .child(
                div().flex().justify_center().child(
                    div()
                        .size(px(76.))
                        .rounded_full()
                        .bg(c("windowBgActive"))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("stories_stealth_logo", c("windowFgActive"), scale)),
                ),
            )
            .child(div().mt(px(12.)).text_center().text_color(c("windowSubTextFg")).child(t(about)))
            .child(feature("stories_stealth_5m", t("lng_stealth_mode_past_title"), t("lng_stealth_mode_past_about")))
            .child(feature("stories_stealth_25m", t("lng_stealth_mode_next_title"), t("lng_stealth_mode_next_about")))
            .children(wait)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_left_has_hours_only_when_needed() {
        assert_eq!((clock(62), clock(3 * 3600), clock(9)), ("1:02".into(), "3:00:00".into(), "0:09".into()));
    }
}
