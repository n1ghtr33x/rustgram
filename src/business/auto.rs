//! What is answered without the user: the greeting and the message for when
//! nobody is there. settings_greeting.cpp and settings_away_message.cpp

use super::{Area, Ask, Draft, Form, pick, recipients::Who, replies::Kind};
use crate::{
    kit::{boxes::Dialog, lang::{t, tn}, theme::c},
    settings::window::{Page, choice, gap, head, note, row, toggle},
    telegram::model,
    ui::Rustgram,
};
use gpui::{AnyElement, Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{enums::BusinessAwayMessageSchedule as Schedule, types};

/// After how many days without a word somebody is greeted again
const DAYS: [i32; 4] = [7, 14, 21, 28];
/// How far ahead a schedule may begin and end
const YEAR: i64 = 365 * 86400;

/// When the message about being away is sent
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum When {
    Always,
    Outside,
    Custom,
}

/// GreetingSettings and AwaySettings
#[derive(Clone, Debug, PartialEq)]
pub struct Auto {
    /// The one about being away, and not the greeting
    pub away: bool,
    pub on: bool,
    pub who: Who,
    pub days: i32,
    pub when: When,
    /// From when to when with `When::Custom`
    pub custom: (i32, i32),
    pub offline: bool,
    /// The quick reply with the messages, or 0. It may be called anything.
    pub shortcut: i32,
}

impl Auto {
    /// What the page begins with when nothing is sent yet
    fn new(away: bool) -> Self {
        let now = model::now() as i32;
        let custom = (now, now + 86400);
        Self { away, on: false, who: Who::everybody(), days: DAYS[0], when: When::Always, custom, offline: false, shortcut: 0 }
    }

    pub fn greeting(from: Option<&types::BusinessGreetingMessageSettings>) -> Self {
        let Some(from) = from else { return Self::new(false) };
        let (who, shortcut) = (Who::read(&from.recipients), from.shortcut_id);
        Self { on: true, who, days: from.inactivity_days, shortcut, ..Self::new(false) }
    }

    pub fn away(from: Option<&types::BusinessAwayMessageSettings>) -> Self {
        let Some(from) = from else { return Self::new(true) };
        let new = Self::new(true);
        let (when, custom) = match &from.schedule {
            Schedule::Always => (When::Always, new.custom),
            Schedule::OutsideOfOpeningHours => (When::Outside, new.custom),
            Schedule::Custom(at) => (When::Custom, (at.start_date, at.end_date)),
        };
        let (who, shortcut) = (Who::read(&from.recipients), from.shortcut_id);
        Self { on: true, who, when, custom, offline: from.offline_only, shortcut, ..new }
    }

    /// What is chosen here on top of what was changed on another device since `first`
    pub fn joined(&self, first: &Self, other: &Self) -> Self {
        Self {
            away: self.away,
            on: pick(&self.on, &first.on, &other.on),
            who: self.who.joined(&first.who, &other.who),
            days: pick(&self.days, &first.days, &other.days),
            when: pick(&self.when, &first.when, &other.when),
            custom: pick(&self.custom, &first.custom, &other.custom),
            offline: pick(&self.offline, &first.offline, &other.offline),
            shortcut: other.shortcut,
        }
    }

    /// Nothing at all when it is switched off
    pub fn greeting_wire(&self) -> Option<types::BusinessGreetingMessageSettings> {
        (self.on && !self.away).then(|| types::BusinessGreetingMessageSettings {
            shortcut_id: self.shortcut,
            recipients: self.who.wire(false),
            inactivity_days: self.days,
        })
    }

    pub fn away_wire(&self) -> Option<types::BusinessAwayMessageSettings> {
        let (start_date, end_date) = self.custom;
        (self.on && self.away).then(|| types::BusinessAwayMessageSettings {
            shortcut_id: self.shortcut,
            recipients: self.who.wire(false),
            schedule: match self.when {
                When::Always => Schedule::Always,
                When::Outside => Schedule::OutsideOfOpeningHours,
                When::Custom => Schedule::Custom(types::BusinessAwayMessageScheduleCustom { start_date, end_date }),
            },
            offline_only: self.offline,
        })
    }

    pub fn same(&self, other: &Self) -> bool {
        let wire = |auto: &Self| (auto.greeting_wire(), auto.away_wire());
        self.away == other.away && wire(self) == wire(other)
    }

    pub fn kind(&self) -> Kind {
        if self.away { Kind::Away } else { Kind::Hello }
    }

    /// Why this cannot be saved; `messages` is how many there are to send.
    pub fn wrong(&self, messages: i32) -> Option<&'static str> {
        match () {
            () if !self.on => None,
            () if messages == 0 => Some(t("own_business_no_messages")),
            () if self.who.is_nobody() => Some(t("lng_greeting_recipients_empty")),
            () if self.when == When::Custom && self.custom.0 >= self.custom.1 => Some(t("own_business_away_order")),
            () => None,
        }
    }
}

impl Rustgram {
    fn business_auto(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Auto)) {
        self.business_edit(cx, |form| {
            if let Form::Auto(auto) = form {
                change(auto)
            }
        });
    }

    pub fn business_auto_page(&self, auto: &Auto, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let (kind, on) = (auto.kind(), auto.on);
        let words = |hello: &'static str, away: &'static str| t(if auto.away { away } else { hello });
        let mut rows = vec![note(words("lng_greeting_about", "lng_away_about")).pt(px(14.)).into_any_element()];
        rows.push(
            toggle("business-auto", words("lng_greeting_enable", "lng_away_enable"), on)
                .on_click(cx.listener(move |this, _, _, cx| {
                    // The messages are a quick reply of their own.
                    if !on && !this.business_has_room(kind) {
                        let full = match kind {
                            Kind::Away => "lng_away_limit_reached",
                            _ => "lng_greeting_limit_reached",
                        };
                        return this.notify_user(t(full).into(), cx);
                    }
                    this.business_auto(cx, |auto| auto.on = !on)
                }))
                .into_any_element(),
        );
        if !on {
            return rows;
        }
        rows.push(gap().into_any_element());
        let messages = self.business_reply_count(kind);
        let label = match messages {
            0 => words("lng_greeting_create", "lng_away_create"),
            _ => t("lng_business_edit_messages"),
        };
        let count = if messages > 0 { tn("lng_forum_messages", messages as i64, &[]) } else { String::new() };
        rows.push(
            row("business-auto-messages", label, count)
                .text_color(c("windowActiveTextFg"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.turn_to(Page::Business(Area::Reply(kind)), window, cx)
                }))
                .into_any_element(),
        );
        rows.push(gap().into_any_element());
        if auto.away {
            rows.extend(self.business_schedule(auto, cx));
            rows.push(gap().into_any_element());
        }
        let title = words("lng_greeting_recipients", "lng_away_recipients");
        rows.extend(self.business_who_rows(&auto.who, false, title, cx));
        if !auto.away {
            rows.push(gap().into_any_element());
            rows.push(
                row("business-days", t("lng_greeting_period_title"), tn("lng_days", auto.days as i64, &[]))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask(Dialog::Business(Box::new(Ask::Period)), window, cx)
                    }))
                    .into_any_element(),
            );
            rows.push(note(t("lng_greeting_period_about")).into_any_element());
        }
        rows
    }

    /// AddAwayScheduleSelector, and «Only if Offline»
    fn business_schedule(&self, auto: &Auto, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut rows = vec![head(t("lng_away_schedule")).into_any_element()];
        for (id, when, label) in [
            ("business-away-always", When::Always, "lng_away_schedule_always"),
            ("business-away-outside", When::Outside, "lng_away_schedule_outside"),
            ("business-away-custom", When::Custom, "lng_away_schedule_custom"),
        ] {
            rows.push(
                choice(id, t(label), auto.when == when)
                    .on_click(cx.listener(move |this, _, _, cx| this.business_auto(cx, |auto| auto.when = when)))
                    .into_any_element(),
            );
        }
        if auto.when == When::Custom {
            rows.push(gap().into_any_element());
            let ends = [
                ("business-away-start", "lng_away_custom_start", auto.custom.0, false),
                ("business-away-end", "lng_away_custom_end", auto.custom.1, true),
            ];
            for (id, label, at, end) in ends {
                rows.push(
                    row(id, t(label), model::exact(at as i64))
                        .on_click(cx.listener(move |this, _, window, cx| this.business_ask_date(end, window, cx)))
                        .into_any_element(),
                );
            }
        }
        let offline = auto.offline;
        rows.push(gap().into_any_element());
        rows.push(
            toggle("business-offline", t("lng_away_offline_only"), offline)
                .on_click(cx.listener(move |this, _, _, cx| this.business_auto(cx, |auto| auto.offline = !offline)))
                .into_any_element(),
        );
        rows.push(note(t("lng_away_offline_only_about")).into_any_element());
        rows
    }

    /// The day and the time are those of this computer, as everywhere where a
    /// date is chosen.
    fn business_ask_date(&mut self, end: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Draft { now: Form::Auto(auto), .. }) = &self.business.draft else { return };
        let (title, now) = match end {
            false => (t("lng_away_custom_start"), auto.custom.0),
            true => (t("lng_away_custom_end"), auto.custom.1),
        };
        // What is over is not offered again.
        let at = (now as i64).max(model::now() + 60);
        let taken = move |this: &mut Self, at: i64, _: &mut Window, cx: &mut Context<Self>| {
            this.business_auto(cx, |auto| *(if end { &mut auto.custom.1 } else { &mut auto.custom.0 }) = at as i32)
        };
        self.ask_when_near(title, (at, YEAR), taken, window, cx);
    }

    /// EditPeriodBox
    pub fn business_period_box(&self, cx: &mut Context<Self>) -> Div {
        let now = match &self.business.draft {
            Some(Draft { now: Form::Auto(auto), .. }) => auto.days,
            _ => 0,
        };
        let mut days = DAYS.to_vec();
        // Telegram may have taken another one.
        if now > 0 && !days.contains(&now) {
            days.push(now);
            days.sort_unstable();
        }
        div().mx(px(-24.)).children(days.into_iter().map(|days| {
            choice(format!("business-days-{days}"), tn("lng_days", days as i64, &[]), days == now).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.business_auto(cx, |auto| auto.days = days);
                    this.close_dialog(window, cx);
                },
            ))
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::business::recipients::Chats;

    #[test]
    fn nothing_is_sent_by_what_is_off() {
        let (hello, away) = (Auto::greeting(None), Auto::away(None));
        assert!(!hello.on && !away.on);
        assert!(hello.greeting_wire().is_none() && away.away_wire().is_none());
        // Each has a request of its own.
        let (hello, away) = (Auto { on: true, ..hello }, Auto { on: true, ..away });
        assert!(hello.greeting_wire().is_some() && hello.away_wire().is_none());
        assert!(away.away_wire().is_some() && away.greeting_wire().is_none());
        assert!(!hello.same(&Auto::greeting(None)) && !hello.same(&away));
    }

    #[test]
    fn what_is_chosen_comes_back() {
        let who = Who { all_but: true, excluded: Chats { users: vec![7], ..Chats::default() }, ..Who::default() };
        let hello = Auto { on: true, who: who.clone(), days: 21, shortcut: 5, ..Auto::new(false) };
        let sent = hello.greeting_wire().unwrap();
        assert!(sent.recipients.exclude_selected && sent.recipients.chat_ids == [7] && sent.shortcut_id == 5);
        assert!(Auto::greeting(Some(&sent)).same(&hello));
        // Its messages are found by the number, whatever they are called.
        assert_eq!(Auto::greeting(Some(&sent)).shortcut, 5);
        for when in [When::Always, When::Outside, When::Custom] {
            let away = Auto { on: true, who: who.clone(), when, custom: (100, 200), offline: true, ..Auto::new(true) };
            assert!(Auto::away(away.away_wire().as_ref()).same(&away), "{when:?}");
        }
    }

    #[test]
    fn what_was_not_touched_is_taken_from_elsewhere() {
        let first = Auto { on: true, ..Auto::new(true) };
        let now = Auto { when: When::Outside, ..first.clone() };
        // There it was switched off, and for those who are online too.
        let other = Auto { on: false, offline: true, shortcut: 8, ..first.clone() };
        let joined = now.joined(&first, &other);
        assert!(!joined.on && joined.offline && joined.when == When::Outside && joined.shortcut == 8);
    }

    #[test]
    fn what_makes_no_sense_is_not_saved() {
        let away = Auto { on: true, ..Auto::new(true) };
        assert_eq!(away.wrong(1), None);
        assert!(away.wrong(0).is_some());
        assert!(Auto { who: Who::default(), ..away.clone() }.wrong(1).is_some());
        assert!(Auto { when: When::Custom, custom: (200, 200), ..away.clone() }.wrong(1).is_some());
        // The dates do not matter for the others, and nothing matters when it is off.
        assert_eq!(Auto { custom: (200, 200), ..away.clone() }.wrong(1), None);
        assert_eq!(Auto { on: false, who: Who::default(), ..away }.wrong(0), None);
    }
}
