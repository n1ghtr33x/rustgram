//! Sending without a sound or at another time, the messages that wait for
//! theirs, and turning notifications off for a while.

use crate::kit::lang::say;
use crate::{
    kit::boxes::Dialog,
    kit::field::field,
    chats::rows::veiled_text,
    kit::icons::icon,
    kit::input::TextInput,
    kit::lang::t,
    messages::dates::{Page, date_name},
    settings::window::Glyph,
    telegram::model::{self, Message},
    kit::theme::c,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, App, Context, Div, Entity, Focusable, FontWeight, Pixels, Point, ScrollEvent, Stateful,
    WeakEntity, Window, div, prelude::*, px,
};
use std::rc::Rc;
use tdlib_rs::{
    enums::{MessageSchedulingState as State, Messages},
    functions, types,
};

/// Telegram takes messages for up to a year ahead.
const LONGEST: i64 = 365 * 86400;
/// It delivers those for the next seconds at once.
const SOONEST: i64 = 60;

/// How the next message is sent.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct How {
    /// Without a sound. Nothing for what is usual in the chat: SendOptions::silent
    pub quiet: Option<bool>,
    /// Unix time
    pub at: Option<i64>,
    /// Zero for none
    pub effect: i64,
    /// What the user has agreed to pay for one message
    pub stars: i64,
    /// What is offered for it as for a post of the channel
    pub offer: Option<crate::suggest::Terms>,
}

impl How {
    /// The options of a request belong to all its messages, and so do the stars.
    pub fn times(self, count: usize) -> Self {
        Self { stars: crate::stars::amount::total(self.stars, count).unwrap_or(0), ..self }
    }

    pub fn options(self) -> Option<types::MessageSendOptions> {
        (self != Self::default()).then(|| types::MessageSendOptions {
            disable_notification: self.quiet == Some(true),
            scheduling_state: self.at.map(state),
            effect_id: self.effect,
            paid_message_star_count: self.stars,
            suggested_post_info: self.offer.map(crate::suggest::Terms::write),
            ..Default::default()
        })
    }
}

fn state(at: i64) -> State {
    State::SendAtDate(types::MessageSchedulingStateSendAtDate {
        send_date: at as i32,
        repeat_period: 0,
    })
}

/// Choosing a time: for what is in the composer, or for a waiting message.
#[derive(Clone)]
pub struct When {
    chat: i64,
    message: Option<i64>,
    pub day: Entity<TextInput>,
    pub time: Entity<TextInput>,
    /// The month that the calendar shows, while it is open
    pub month: Option<(i64, u32)>,
    /// What else gets the time, with the title of the box
    then: Option<(&'static str, Then)>,
    /// So many seconds ahead it may be
    pub longest: i64,
    /// Why it is asked for once more
    about: Option<String>,
}

pub type Then = Rc<dyn Fn(&mut Rustgram, i64, &mut Window, &mut Context<Rustgram>)>;

impl When {
    pub fn title(&self) -> &'static str {
        self.then.as_ref().map_or(t("own_when_to_send"), |(title, _)| title)
    }
}

fn numbers(text: &str, split: char) -> Option<Vec<i64>> {
    text.trim().split(split).map(|part| part.trim().parse().ok()).collect()
}

/// Reads `24.12.2026` or `24.12`.
fn day_of(day: &str, now: i64) -> Result<i64, &'static str> {
    let bad_day = t("own_a_date_is_written");
    let (d, m, y) = match numbers(day, '.').as_deref() {
        Some([d, m]) => (*d, *m, model::civil(model::day(now)).0),
        Some([d, m, y]) if (2000..2200).contains(y) => (*d, *m, *y),
        _ => return Err(bad_day),
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return Err(bad_day);
    }
    let days = model::days(y, m as u32, d as u32);
    if model::civil(days) != (y, m as u32, d as u32) {
        return Err(t("own_there_is_no_such"));
    }
    Ok(days)
}

/// Reads a day, and a time like `18:30`.
fn moment(day: &str, time: &str, now: i64) -> Result<i64, &'static str> {
    let days = day_of(day, now)?;
    let (hours, minutes) = match numbers(time, ':').as_deref() {
        Some([h, m]) if (0..24).contains(h) && (0..60).contains(m) => (*h, *m),
        _ => return Err(t("own_time_is_written_like")),
    };
    let at = model::from_local(days * 86400 + hours * 3600 + minutes * 60);
    match at - now {
        ..SOONEST => Err(t("own_this_time_has_already")),
        SOONEST..=LONGEST => Ok(at),
        _ => Err(t("own_you_can_schedule_no")),
    }
}

/// The two texts for a time.
fn texts(at: i64) -> (String, String) {
    let exact = model::exact(at);
    let (day, time) = exact.split_once(' ').unwrap_or_default();
    (day.into(), time.into())
}

/// The wheel over the day or the time: never into the past or past a year.
fn turned(at: i64, by: i64, now: i64, longest: i64) -> i64 {
    // A day later the clock shows the same, also if it was turned meanwhile.
    let to = if by % 86400 == 0 { model::from_local(at + model::utc_offset(at) + by) } else { at + by };
    // The clock shows no seconds, so a minute is to spare.
    to.clamp(now + 2 * SOONEST, now + longest)
}

/// The calendar, where the scale of the screen is not at hand
#[derive(IntoElement)]
struct Calendar(WeakEntity<Rustgram>, (i64, u32), i64, i64);

impl RenderOnce for Calendar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (scale, now) = (window.scale_factor(), model::now());
        let page = Page { shown: self.1, days: (model::day(now), model::day(now + self.3)) };
        self.0.update(cx, |this, cx| this.calendar(page, self.2, None, scale, cx)).unwrap_or_else(|_| div())
    }
}

/// A small text button inside a box.
pub fn small(id: impl Into<gpui::ElementId>, label: &'static str, color: &str) -> Stateful<Div> {
    div()
        .id(id)
        .cursor_pointer()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c(color))
        .hover(|s| s.opacity(0.8))
        .child(label)
}

impl Rustgram {
    /// Sends what is in the composer, or in the box with photos, in some way.
    pub fn send_as(&mut self, how: How, window: &mut Window, cx: &mut Context<Self>) {
        self.send_menu = None;
        // What was recorded waits in the place of the field.
        if self.send_recorded(how, cx) {
            return;
        }
        // Pictures and what is edited go without an effect.
        let effect = if self.photos.is_empty() { self.effects.chosen } else { 0 };
        self.how = How { effect, ..how };
        self.effects.chosen = 0;
        if self.photos.is_empty() {
            self.send(cx);
        } else {
            self.send_photos(window, cx);
        }
        self.how = How::default();
        cx.notify();
    }

    /// The menu of the button that sends.
    pub fn open_send_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        if self.editing.is_none() {
            self.send_menu = Some(at);
        self.effects.chosen = 0;
        self.want_effects(self.effects.offered.clone(), cx);
            cx.notify();
        }
    }

    pub fn render_send_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let at = self.send_menu?;
        let mut items = Vec::new();
        let recorded = self.recordings.current.is_some();
        if !recorded {
            items.extend(self.effect_items(scale, cx));
        }
        if self.effects.chosen != 0 && !recorded {
            let words = t("lng_effect_send");
            items.push(menu_item("send-effect", "menu_send", words, scale).on_click(
                cx.listener(|this, _, window, cx| this.send_as(How::default(), window, cx)),
            ));
        }
        let own = self.selected == Some(self.me);
        if !own {
            // AddAlternateSendAction: what is not usual here
            let quiet = !self.selected.is_some_and(|chat| self.goes_quietly(chat));
            let (name, label) = match quiet {
                true => ("menu_silent", t("lng_send_silent_message")),
                false => ("menu_send", t("lng_shortcuts_just_send")),
            };
            items.push(menu_item("send-quiet", name, label, scale).on_click(cx.listener(
                move |this, _, window, cx| this.send_as(How { quiet: Some(quiet), ..How::default() }, window, cx),
            )));
        }
        let label = if own { t("own_remind_me") } else { t("lng_schedule_message") };
        // The server cannot keep what it cannot read.
        let secret = self.selected.and_then(|id| self.chat(id)).is_some_and(|c| c.secret.is_some());
        let later = (!secret).then(|| menu_item("send-later", "menu_calendar", label, scale).on_click(cx.listener(
            |this, _, window, cx| {
                this.send_menu = None;
                if let Some(chat) = this.selected {
                    this.ask_when(chat, None, model::now() + 3600, window, cx);
                }
            },
        )));
        items.extend(later);
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.send_menu = None;
                cx.notify();
            }),
        ))
    }

    pub fn ask_when(
        &mut self,
        chat: i64,
        message: Option<i64>,
        at: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (day, time) = texts(at);
        let day = self.box_field(t("lng_date_input_day"), &day, window, cx);
        let time = self.box_field(t("own_time"), &time, window, cx);
        self.ask(Dialog::When(When { chat, message, day, time, month: None, then: None, longest: LONGEST, about: None }), window, cx);
    }

    /// Asks for a time for something else, an hour from now at first.
    pub fn ask_when_then(
        &mut self,
        title: &'static str,
        then: impl Fn(&mut Self, i64, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask_when_near(title, (model::now() + 3600, LONGEST), then, window, cx);
    }

    /// The same, with the time that is there at first and how many seconds
    /// ahead it may be
    pub fn ask_when_near(
        &mut self,
        title: &'static str,
        (at, longest): (i64, i64),
        then: impl Fn(&mut Self, i64, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.ask_when(0, None, at, window, cx);
        if let Some(Dialog::When(when)) = &mut self.dialog {
            when.then = Some((title, Rc::new(then)));
            when.longest = longest;
        }
    }

    /// Tells in the box that has just been opened why it is there.
    pub fn when_about(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(Dialog::When(when)) = &mut self.dialog {
            when.about = Some(text);
            cx.notify();
        }
    }

    /// A day of the calendar: it closes, and the time is next.
    pub fn when_day(&mut self, day: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::When(when)) = &mut self.dialog else { return };
        when.month = None;
        let time = when.time.clone();
        when.day.clone().update(cx, |field, cx| field.set(&date_name(day), cx));
        window.focus(&time.focus_handle(cx), cx);
        cx.notify();
    }

    /// Esc takes only the calendar away, which is a box of its own there.
    pub fn when_shut(&mut self) -> bool {
        match &mut self.dialog {
            Some(Dialog::When(when)) => when.month.take().is_some(),
            _ => false,
        }
    }

    fn when_calendar(&mut self, cx: &mut Context<Self>) {
        let Some(Dialog::When(when)) = &mut self.dialog else { return };
        when.month = match when.month {
            Some(_) => None,
            None => {
                let now = model::now();
                let (first, last) = (model::day(now), model::day(now + when.longest));
                let day = day_of(when.day.read(cx).text(), now).unwrap_or(first);
                let (year, month, _) = model::civil(day.clamp(first, last));
                Some((year, month))
            }
        };
        cx.notify();
    }

    fn when_wheel(&mut self, step: i64, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(Dialog::When(when)) = &self.dialog else { return };
        let (day, time, now, longest) = (when.day.clone(), when.time.clone(), model::now(), when.longest);
        let by = event.delta.pixel_delta(px(1.)).y.as_f32();
        let Ok(at) = moment(day.read(cx).text(), time.read(cx).text(), now) else { return };
        if by == 0. {
            return;
        }
        let texts = texts(turned(at, step * by.signum() as i64, now, longest));
        day.update(cx, |field, cx| field.set(&texts.0, cx));
        time.update(cx, |field, cx| field.set(&texts.1, cx));
        cx.stop_propagation();
        cx.notify();
    }

    pub fn when_box(&self, when: &When, cx: &mut Context<Self>) -> Div {
        let field = |input: &Entity<TextInput>| div().relative().flex_1().min_w_0().child(field(input).slim());
        let day = field(&when.day)
            .child(div().id("when-calendar").absolute().right_0().top_0().cursor_pointer().child(Glyph("menu_calendar", "menuIconFg", 1.)).on_click(cx.listener(
                |this, _, _, cx| this.when_calendar(cx),
            )))
            .on_scroll(cx.listener(|this, event, _, cx| this.when_wheel(86400, event, cx)));
        // ponytail: the hours have no wheel of their own, so ten minutes go on
        // into the next hour.
        let time = field(&when.time).on_scroll(cx.listener(|this, event, _, cx| this.when_wheel(600, event, cx)));
        let calendar = when.month.map(|month| {
            let day = day_of(when.day.read(cx).text(), model::now()).unwrap_or_default();
            div().mt(px(12.)).flex().justify_center().child(Calendar(cx.weak_entity(), month, day, when.longest))
        });
        let now = model::now();
        // Nine in the morning by the clock here
        let morning = model::from_local((model::day(now) + 1) * 86400 + 9 * 3600);
        let quick = [
            ("in-hour", t("own_in_an_hour"), now + 3600),
            ("in-three", t("own_in_3_hours"), now + 3 * 3600),
            ("in-morning", t("own_tomorrow_at_9_00"), morning),
        ];
        div()
            .children(when.about.as_ref().map(|text| div().mb(px(12.)).text_color(c("windowSubTextFg")).child(text.clone())))
            .child(div().flex().gap(px(16.)).child(day).child(time))
            // The two do not fit into the least window.
            .children(when.month.is_none().then(|| div().mt(px(14.)).flex().flex_wrap().gap(px(14.)).children(quick.map(
                |(id, label, at)| {
                    small(id, label, "windowActiveTextFg").on_click(cx.listener(
                        move |this, _, _, cx| {
                            let Some(Dialog::When(when)) = &this.dialog else { return };
                            let (day, time) = texts(at);
                            when.day.clone().update(cx, |field, cx| field.set(&day, cx));
                            when.time.clone().update(cx, |field, cx| field.set(&time, cx));
                            cx.notify();
                        },
                    ))
                },
            ))))
            .children(calendar)
    }

    /// The main button of the box with a time.
    pub fn use_time(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::When(when)) = self.dialog.clone() else { return };
        let (day, time) = (when.day.read(cx).text(), when.time.read(cx).text());
        let at = match moment(day, time, model::now()) {
            Ok(at) if at - model::now() > when.longest => {
                let days = (when.longest / 86400).to_string();
                return self.notify_user(say("own_you_can_plan_no_more", &[("count", &days)]), cx);
            }
            Ok(at) => at,
            Err(text) => return self.notify_user(text.into(), cx),
        };
        self.close_dialog(window, cx);
        if let Some((_, then)) = &when.then {
            return then(self, at, window, cx);
        }
        // DefaultScheduleSend: with Ctrl it goes without a sound.
        let how = How { quiet: window.modifiers().control.then_some(true), at: Some(at), ..How::default() };
        if matches!(self.dialog, Some(Dialog::Forward { .. })) {
            // Whatever keeps it back is told in place of this.
            self.notify_user(say("own_will_be_sent", &[("value", &model::exact(at))]), cx);
            return self.passing_submit(how, window, cx);
        }
        let Some(message) = when.message else {
            if self.selected == Some(when.chat) {
                self.notify_user(say("own_will_be_sent", &[("value", &model::exact(at))]), cx);
                self.send_as(how, window, cx);
            }
            return;
        };
        if self.td.is_none() {
            let waiting = self.later.entry(when.chat).or_default();
            if let Some(message) = waiting.iter_mut().find(|m| m.id == message) {
                message.date = at;
            }
            waiting.sort_by_key(|message| message.date);
        }
        self.reschedule(when.chat, message, Some(at), cx);
        self.ask(Dialog::Later { chat: when.chat }, window, cx);
    }

    /// Another time for a waiting message, or right now.
    fn reschedule(&mut self, chat: i64, message: i64, at: Option<i64>, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let state = at.map(state);
            let done = functions::edit_message_scheduling_state(chat, message, state, client).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = done {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_could_not_change_it", &[("message", &error.message)]), cx);
                }
                this.load_later(chat, cx);
            });
        })
        .detach();
    }

    /// Asks which messages of a chat wait for their time.
    pub fn load_later(&mut self, chat: i64, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(Messages::Messages(found)) =
                functions::get_chat_scheduled_messages(chat, client).await
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let mut waiting: Vec<Message> = found
                    .messages
                    .iter()
                    .flatten()
                    .map(|raw| {
                        let mut message = crate::telegram::td::convert(raw, &this.chats, &this.people);
                        // Zero means as soon as the other person is online.
                        message.date = match &raw.scheduling_state {
                            Some(State::SendAtDate(state)) => state.send_date as i64,
                            _ => 0,
                        };
                        message
                    })
                    .collect();
                waiting.sort_by_key(|message| message.date);
                this.later.insert(chat, waiting);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn waits(&self, chat: i64) -> usize {
        self.later.get(&chat).map_or(0, Vec::len)
    }

    fn send_waiting(&mut self, chat: i64, id: i64, cx: &mut Context<Self>) {
        if self.td.is_some() {
            self.reschedule(chat, id, None, cx);
            return;
        }
        let waiting = self.later.entry(chat).or_default();
        let Some(at) = waiting.iter().position(|message| message.id == id) else { return };
        let mut message = waiting.remove(at);
        if let Some(chat) = self.chat_mut(chat) {
            message.date = model::now();
            message.id = chat.messages.last().map_or(1, |last| last.id + 1);
            chat.last = Some(message.clone());
            chat.messages.push(message);
        }
        self.rebuild();
        cx.notify();
    }

    fn drop_waiting(&mut self, chat: i64, id: i64, cx: &mut Context<Self>) {
        self.later.entry(chat).or_default().retain(|message| message.id != id);
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::delete_messages(chat, vec![id], true, client);
            self.attempt(t("own_could_not_delete"), cx, request);
        }
        cx.notify();
    }

    /// The messages of a chat that wait for their time.
    pub fn later_box(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let waiting = self.later.get(&chat).map(Vec::as_slice).unwrap_or_default();
        let rows: Vec<_> = waiting
            .iter()
            .map(|message| {
                let (id, date) = (message.id, message.date);
                let when = match date {
                    0 => t("own_when_the_other_side").to_string(),
                    date => model::exact(date),
                };
                let act = |name: &'static str, label: &'static str, color: &str| {
                    small((name, id as u64), label, color)
                };
                div()
                    .px(px(24.))
                    .py(px(9.))
                    .child(div().text_color(c("windowSubTextFg")).child(when))
                    .child(div().line_clamp(3).child(veiled_text(&message.covered(), Vec::new())))
                    .child(
                        div()
                            .mt(px(5.))
                            .flex()
                            .gap(px(16.))
                            .child(act("later-now", t("lng_about_random_send"), "windowActiveTextFg").on_click(
                                cx.listener(move |this, _, _, cx| this.send_waiting(chat, id, cx)),
                            ))
                            .child(act("later-time", t("own_time"), "windowActiveTextFg").on_click(
                                cx.listener(move |this, _, window, cx| {
                                    let at = date.max(model::now() + 300);
                                    this.ask_when(chat, Some(id), at, window, cx)
                                }),
                            ))
                            .child(act("later-drop", t("lng_box_delete"), "attentionButtonFg").on_click(
                                cx.listener(move |this, _, _, cx| this.drop_waiting(chat, id, cx)),
                            )),
                    )
            })
            .collect();
        let empty = rows.is_empty();
        let list = div().id("later").mx(px(-24.)).max_h(px(360.)).overflow_y_scroll().children(rows);
        div()
            .child(crate::kit::scroll::scrolled("later-scroll", list, |bar| bar.solid().edges()))
            .when(empty, |el| {
                el.child(div().text_color(c("windowSubTextFg")).child(t("own_nothing_here_yet")))
            })
    }

    /// The button beside the composer while something waits.
    pub fn later_button(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let chat = self.selected.filter(|_| self.thread.is_none())?;
        (self.waits(chat) > 0).then(|| {
            div()
                .id("later-button")
                .flex_none()
                .w(px(40.))
                .h(px(46.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon("chat_input_scheduled", c("historyComposeIconFg"), scale))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ask(Dialog::Later { chat }, window, cx)
                }))
        })
    }
}

/// As long as Telegram allows: a little over a year means forever.
pub const FOREVER: i32 = 367 * 86400;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_are_read_and_written_alike() {
        let now = 1_800_000_000 / 60 * 60;
        for ahead in [120, 3600, 200 * 86400] {
            let (day, time) = texts(now + ahead);
            assert_eq!(moment(&day, &time, now), Ok(now + ahead));
        }
        let (day, time) = texts(now + 7200);
        assert_eq!(moment(day.rsplit_once('.').unwrap().0, &time, now), Ok(now + 7200));
    }

    #[test]
    fn the_wheel_stays_within_a_year() {
        let now = 1_800_000_000;
        assert_eq!(turned(now + 3600, 600, now, LONGEST), now + 4200);
        for by in [-86400, 400 * 86400] {
            let (day, time) = texts(turned(now + 3600, by, now, LONGEST));
            assert!(moment(&day, &time, now).is_ok());
        }
    }

    #[test]
    fn impossible_times_are_refused() {
        let now = 1_800_000_000;
        let (day, time) = texts(now - 3600);
        assert_eq!(moment(&day, &time, now), Err("Это время уже прошло"));
        let (day, _) = texts(now + 400 * 86400);
        assert!(moment(&day, "12:00", now).is_err());
        assert_eq!(moment("31.02.2027", "12:00", now), Err("Такой даты нет"));
        for (day, time) in [("завтра", "12:00"), ("1.1.2027", "25:00"), ("", ""), ("1.13", "1:00")] {
            assert!(moment(day, time, now).is_err());
        }
    }

    #[test]
    fn usual_messages_have_no_options() {
        assert!(How::default().options().is_none());
        let stars = |how: How| how.options().map(|options| options.paid_message_star_count);
        assert_eq!(stars(How { stars: 25, ..How::default() }.times(3)), Some(75));
        assert_eq!((stars(How::default().times(3)), stars(How { stars: i64::MAX, ..How::default() }.times(3))), (None, None));
        assert!(How { quiet: Some(true), ..How::default() }.options().unwrap().disable_notification);
        let later = How { at: Some(77), ..How::default() }.options().unwrap();
        assert_eq!(later.scheduling_state, Some(state(77)));
    }
}
