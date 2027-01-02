//! What is asked before a video chat begins, those that are planned for later,
//! and the recording: calls_choose_join_as.cpp, calls_group_scheduled_labels.cpp
//! and calls_group_recording_box.cpp

use crate::{
    calls::{
        group_call::{Info, recording},
        link_call::Step,
    },
    kit::{
        anim,
        boxes::{Dialog, checkbox, label},
        field::field,
        icons::icon,
        input::TextInput,
        lang::{maybe, say, t, tf, tn},
        theme::c,
    },
    settings::window::note_link,
    telegram::model,
    ui::Rustgram,
};
use gpui::{
    Background, Context, Div, Entity, Focusable as _, FontWeight, HighlightStyle, Hsla, SharedString, Stateful, StyledText, div,
    prelude::*, px,
};
use std::time::Duration;
use tdlib_rs::functions;

/// What createVideoChat takes: from ten seconds to eight days
const SOONEST: i64 = 10;
const LATEST: i64 = 8 * 86_400;

/// When it begins, as `<key>_today`, `<key>_tomorrow` or `<key>_date` say it:
/// StartsWhenText
fn when(key: &str, date: i64, now: i64) -> String {
    let time = model::clock(date);
    match model::day(date) - model::day(now) {
        0 => tf(&format!("{key}_today"), &[("time", &time)]),
        1 => tf(&format!("{key}_tomorrow"), &[("time", &time)]),
        _ => tf(&format!("{key}_date"), &[("date", &model::day_label(date)), ("time", &time)]),
    }
}

/// GroupCallScheduledLeft: what is left of the time, and whether it is over
fn left(date: i64, now: i64) -> (String, bool) {
    let seconds = (date - now).abs();
    let text = match (seconds / 86_400, seconds / 3600, seconds / 60 % 60, seconds % 60) {
        (0, 0, m, s) => format!("{m:02}:{s:02}"),
        (0, h, m, s) => format!("{h:02}:{m:02}:{s:02}"),
        (days, ..) => tn("lng_days", days, &[]),
    };
    (text, date < now)
}

/// How long it is until then, in the largest units
fn span(seconds: i64) -> String {
    match (seconds / 86_400, seconds / 3600, seconds / 60) {
        (0, 0, minutes) => tn("lng_minutes", minutes.max(1), &[]),
        (0, hours, _) => tn("lng_hours", hours, &[]),
        (days, ..) => tn("lng_days", days, &[]),
    }
}

/// groupCallForceMutedBar1 at the right end, 2 at seven tenths and 3 at the left
fn shade(at: f32) -> Hsla {
    let [right, middle, end] =
        ["groupCallForceMutedBar1", "groupCallForceMutedBar2", "groupCallForceMutedBar3"].map(c);
    let from = 1. - at;
    if from < 0.7 { anim::mix(right, middle, from / 0.7) } else { anim::mix(middle, end, (from - 0.7) / 0.3) }
}

/// CreateGradientLabel. Every sign has one colour.
fn shaded(text: String) -> StyledText {
    let count = text.chars().count() as f32;
    let colors = text.char_indices().enumerate().map(|(at, (from, sign))| {
        let color = Some(shade((at as f32 + 0.5) / count));
        (from..from + sign.len_utf8(), HighlightStyle { color, ..Default::default() })
    });
    let colors: Vec<_> = colors.collect();
    StyledText::new(SharedString::from(text)).with_highlights(colors)
}

/// The same for what lies under words
fn ground() -> Background {
    gpui::linear_gradient(270., gpui::linear_color_stop(shade(1.), 0.), gpui::linear_color_stop(shade(0.), 1.))
}

impl Rustgram {
    pub fn room_in_channel(&self, chat: i64) -> bool {
        self.chat(chat).is_some_and(|chat| chat.kind == model::ChatKind::Channel)
    }

    /// The words of a broadcast are those of a video chat with `_channel`.
    fn room_words_of(&self, chat: i64, key: &str) -> &'static str {
        let channel = self.room_in_channel(chat).then(|| maybe(&format!("{key}_channel")));
        channel.unwrap_or_else(|| maybe(key)).unwrap_or_default()
    }

    /// Whether to begin a video chat, with the ways to do it later or from
    /// another program
    pub fn start_box(&self, chat: i64, cx: &mut Context<Self>) -> (&'static str, Div, &'static str, &'static str) {
        let link = self.room_words_of(chat, "lng_group_call_schedule");
        let later = note_link(
            "room-later",
            tf("lng_group_call_or_schedule", &[("link", link)]),
            link,
            cx.listener(move |this, _, window, cx| {
                this.close_dialog(window, cx);
                this.plan_room(chat, cx)
            }),
        );
        let link = self.room_words_of(chat, "lng_menu_start_group_call_with");
        let stream = note_link(
            "room-stream",
            link.into(),
            link,
            cx.listener(move |this, _, window, cx| {
                this.close_dialog(window, cx);
                this.ask_stream(chat, 0, false, cx)
            }),
        );
        let body = label(self.room_words_of(chat, "lng_group_call_create_sure"))
            .child(later.px_0().pt(px(12.)).pb_0())
            .child(stream.px_0().pb_0());
        ("", body, t("lng_create_group_create"), "lightButtonFg")
    }

    /// ScheduleGroupCallBox
    pub fn plan_room(&mut self, chat: i64, cx: &mut Context<Self>) {
        let title = self.room_words_of(chat, "lng_group_call_schedule_title");
        self.call_with(
            move |this, window, cx| {
                this.ask_when_then(
                    title,
                    move |this, date, _, cx| {
                        let wait = (date - model::now()).clamp(SOONEST, LATEST);
                        this.make_room(chat, model::now() + wait, false, cx);
                        let key = if this.room_in_channel(chat) { "channel" } else { "group" };
                        let key = format!("lng_group_call_schedule_notified_{key}");
                        this.notify_user(tf(&key, &[("duration", &span(wait + 30))]), cx);
                    },
                    window,
                    cx,
                );
                if let Some(Dialog::When(when)) = &mut this.dialog {
                    when.longest = LATEST;
                }
            },
            cx,
        );
    }

    /// Draws once more in a second, as long as the time that is left is seen.
    fn room_ticks(&self, cx: &mut Context<Self>) {
        let ticks = self.calling.ticks.clone();
        if ticks.replace(true) {
            return;
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            ticks.set(false);
            let _ = this.update(cx, |_, cx| cx.notify());
        })
        .detach();
    }

    /// The strip under the head of the chat: what it says of a planned video
    /// chat, and its button with the time that is left
    pub fn room_planned(&self, chat: i64, info: &Info, cx: &mut Context<Self>) -> (String, String, Stateful<Div>) {
        self.room_ticks(cx);
        let key = if self.room_in_channel(chat) { "lng_group_call_starts_channel" } else { "lng_group_call_starts" };
        let about = tf(key, &[("when", &when("lng_group_call_starts", info.start, model::now()))]);
        let (text, late) = left(info.start, model::now());
        let text = if late { format!("−{text}") } else { text };
        let button = div().id("room-planned").bg(ground()).child(text.to_uppercase());
        (self.room_words_of(chat, "lng_group_call_scheduled_title").into(), about, button)
    }

    /// setupScheduledLabels: in place of the members, what the time is until it begins
    pub fn planned_body(&self, info: &Info, cx: &mut Context<Self>) -> Div {
        self.room_ticks(cx);
        let (text, late) = left(info.start, model::now());
        // groupCallStartsIn, groupCallCountdownFont and groupCallStartsWhen
        let line = |text: String| div().h(px(28.)).text_size(px(20.)).font_weight(FontWeight::SEMIBOLD).child(text);
        div().flex_1().min_h_0().flex().items_center().justify_center().child(
            div()
                .h(px(200.)) // groupCallScheduledBodyHeight
                .pt(px(10.))
                .flex()
                .flex_col()
                .items_center()
                .child(line(t(if late { "lng_group_call_late_by" } else { "lng_group_call_starts_in" }).into()))
                .child(
                    div()
                        .mt(px(14.))
                        .h(px(94.))
                        .text_size(px(64.))
                        .line_height(px(84.))
                        .whitespace_nowrap()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(shaded(text)),
                )
                .child(line(when("lng_group_call_starts_short", info.start, model::now()))),
        )
    }

    /// The words of the large button of a planned video chat
    pub fn planned_button(info: &Info) -> &'static str {
        match (info.manages, info.remind) {
            (true, _) => t("lng_group_call_start_now"),
            (_, true) => t("lng_group_call_cancel_reminder"),
            _ => t("lng_group_call_set_reminder"),
        }
    }

    pub fn press_planned(&mut self, cx: &mut Context<Self>) {
        let Some((room, chat)) = self.group.as_ref().map(|group| (group.room, group.chat)) else { return };
        if !self.rooms.get(&room).is_some_and(|info| info.manages) {
            return self.await_room(room, cx);
        }
        let words = self.room_words_of(chat, "lng_group_call_start_now_sure").into();
        self.call_sure("", words, t("lng_group_call_start_now"), "lightButtonFg", move |this, cx| {
            this.await_room(room, cx)
        }, cx);
    }

    /// Whoever may cancel it is asked whether to, the others only close the panel.
    pub fn leave_planned(&mut self, cx: &mut Context<Self>) {
        self.close_room_menus();
        let Some(room) = self.group.as_ref().map(|group| group.room) else { return };
        if !self.rooms.get(&room).is_some_and(|info| info.manages) {
            return self.leave_room(None, cx);
        }
        let step = Step::Close { room, also: false };
        self.call_with(|this, window, cx| this.ask(Dialog::LinkCall(step), window, cx), cx);
    }

    /// LeaveBox
    pub fn close_planned_box(
        &self,
        room: i32,
        also: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str, &'static str) {
        let chat = self.group.as_ref().filter(|group| group.room == room).map_or(0, |group| group.chat);
        let words = self.room_words_of(chat, "lng_group_call_also_cancel").into();
        let body = label(self.room_words_of(chat, "lng_group_call_close_sure")).child(
            checkbox("room-also", words, also, scale).on_click(cx.listener(|this, _, _, cx| {
                if let Some(Dialog::LinkCall(Step::Close { also, .. })) = &mut this.dialog {
                    *also = !*also;
                }
                cx.notify();
            })),
        );
        ("", body, t("lng_group_call_close"), "lightButtonFg")
    }

    // ---- Recording ----

    /// The item of the menu: asks what to record, or whether to stop.
    pub fn ask_record(&mut self, room: i32, cx: &mut Context<Self>) {
        self.close_room_menus();
        if self.rooms.get(&room).is_some_and(|info| info.recorded) {
            let words = t("lng_group_call_recording_stop_sure").into();
            return self.call_sure("", words, t("lng_group_call_recording_stop"), "lightButtonFg", move |this, cx| {
                this.record_room(room, None, cx)
            }, cx);
        }
        let step = Step::Record { room, filmed: false, upright: false };
        self.call_with(|this, window, cx| this.ask(Dialog::LinkCall(step), window, cx), cx);
    }

    /// AddTitleGroupCallRecordingBox
    pub fn ask_record_name(&mut self, room: i32, filmed: bool, upright: bool, cx: &mut Context<Self>) {
        self.call_with(
            move |this, window, cx| {
                let title = this.rooms.get(&room).map_or(String::new(), |info| info.title.clone());
                let name = this.box_field(t("lng_group_call_recording_start_field"), &title, window, cx);
                let focus = name.focus_handle(cx);
                this.ask(Dialog::LinkCall(Step::RecordName { room, filmed, upright, name }), window, cx);
                window.focus(&focus, cx);
            },
            cx,
        );
    }

    /// Begins a recording with a name, a picture or not and that upright or
    /// not, or ends it.
    pub fn record_room(&mut self, room: i32, begin: Option<(String, bool, bool)>, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let (on, filmed) = (begin.is_some(), begin.is_some_and(|(_, filmed, _)| filmed));
            if let Some(info) = self.rooms.get_mut(&room) {
                (info.recorded, info.filmed) = (on, filmed);
            }
            let channel = self.group.as_ref().is_some_and(|group| self.room_in_channel(group.chat));
            return self.notify_user(t(recording(on, filmed, channel)).into(), cx);
        };
        self.attempt(t("own_could_not_change_the_setting"), cx, async move {
            match begin {
                Some((title, filmed, upright)) => {
                    functions::start_group_call_recording(room, title, filmed, upright, client).await
                }
                None => functions::end_group_call_recording(room, client).await,
            }
        });
    }

    /// StartGroupCallRecordingBox: the sound, or with it a picture that lies or stands
    pub fn record_box(
        &self,
        filmed: bool,
        upright: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str, &'static str) {
        let set = |to: fn(&mut bool, &mut bool)| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _, cx| {
                if let Some(Dialog::LinkCall(Step::Record { filmed, upright, .. })) = &mut this.dialog {
                    to(filmed, upright);
                }
                cx.notify();
            })
        };
        let about = match filmed {
            true => t("lng_group_call_recording_start_video_subtitle"),
            false => t("lng_group_call_recording_start_audio_subtitle"),
        };
        let shape = |id, on: bool, (width, height): (f32, f32)| {
            div()
                .id(id)
                .size(px(96.))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(
                    div()
                        .w(px(width))
                        .h(px(height))
                        .rounded(px(6.))
                        .border_2()
                        .border_color(c(if on { "windowActiveTextFg" } else { "windowSubTextFg" }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("calls_video_mini_video", c(if on { "windowActiveTextFg" } else { "windowSubTextFg" }), scale)),
                )
        };
        let shapes = filmed.then(|| {
            div()
                .mt(px(12.))
                .flex()
                .justify_center()
                .gap(px(16.))
                .child(shape("record-wide", !upright, (76., 46.)).on_click(set(|_, upright| *upright = false)))
                .child(shape("record-tall", upright, (46., 76.)).on_click(set(|_, upright| *upright = true)))
        });
        let body = label(t("lng_group_call_recording_start_sure"))
            .child(
                checkbox("record-film", t("lng_group_call_recording_start_checkbox").into(), filmed, scale)
                    .on_click(set(|filmed, _| *filmed = !*filmed)),
            )
            .child(div().mt(px(14.)).text_color(c("windowSubTextFg")).child(about))
            .children(shapes);
        (t("lng_group_call_recording_start"), body, t("lng_continue"), "lightButtonFg")
    }

    pub fn record_name_box(&self, name: &Entity<TextInput>) -> (&'static str, Div, &'static str, &'static str) {
        let title = t("lng_group_call_recording_start_title");
        (title, div().child(field(name)), t("lng_group_call_recording_start_button"), "lightButtonFg")
    }

    /// What a title that has changed is told with
    pub fn room_renamed(&mut self, chat: i64, title: &str, cx: &mut Context<Self>) {
        let title = if title.is_empty() { self.chat_name(chat) } else { title.into() };
        let key = if self.room_in_channel(chat) { "lng_group_call_title_changed_channel" } else { "lng_group_call_title_changed" };
        self.notify_user(tf(key, &[("title", &title)]), cx);
    }

    /// Why a video chat could not be made, now or for later
    pub fn room_not_made(&mut self, chat: i64, message: &str, cx: &mut Context<Self>) {
        let word = self.room_word(chat);
        self.notify_user(say("own_could_not_start", &[("word", &word), ("message", &message)]), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_time_runs_down_and_over() {
        assert_eq!(left(1000, 1000 - 65), ("01:05".into(), false));
        assert_eq!(left(1000, 1003), ("00:03".into(), true));
        assert_eq!(left(10_000, 0), ("02:46:40".into(), false));
        assert_eq!(left(3 * 86_400 + 5, 0), ("3 дня".into(), false));
        assert_eq!([30, 3600, 90_000].map(span), ["1 минуту", "1 час", "1 день"]);
    }

    #[test]
    fn a_day_is_named() {
        let now = model::now();
        let passed = model::clock(now).split(':').fold(0, |sum, part| sum * 60 + part.parse::<i64>().unwrap());
        let noon = now - passed * 60 + 43_200;
        let names = [0, 1, 5].map(|days| when("lng_group_call_starts", noon + days * 86_400, noon));
        assert!(names[0].starts_with("сегодня в "), "{}", names[0]);
        assert!(names[1].starts_with("завтра в "), "{}", names[1]);
        assert!(!names[2].starts_with("сегодня") && !names[2].starts_with("завтра"));
    }

    #[test]
    fn the_shade_goes_from_the_right() {
        let near = |at, name: &str| (shade(at).l - c(name).l).abs() + (shade(at).s - c(name).s).abs() < 0.001;
        assert!(near(1., "groupCallForceMutedBar1") && near(0., "groupCallForceMutedBar3"));
        assert!(near(0.3, "groupCallForceMutedBar2"));
    }
}
