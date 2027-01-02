//! The notifications of a chat or of a topic: for how long they are off, and
//! whether they sound. menu_mute.cpp

use crate::{
    chats::{chat_menu::info_words, secret::Ask},
    kit::{
        boxes::Dialog,
        input::TextInput,
        lang::{t, tf, tn},
        theme::c,
    },
    messages::later::FOREVER,
    settings::tunes::{USUAL, Whose},
    ui::{Rustgram, menu_item, menu_more, popup},
};
use gpui::{AnyElement, Context, Div, Entity, Focusable, FontWeight, Pixels, Point, ScrollEvent, Stateful, Window, div, prelude::*, px};
use std::collections::HashSet;
use tdlib_rs::functions;

const HOUR: i32 = 3600;
const DAY: i32 = 24 * HOUR;
const WEEK: i32 = 7 * DAY;
const MONTH: i32 = 31 * DAY;

/// DefaultTimePickerValues
const SPANS: [i32; 16] = [
    HOUR / 4,
    HOUR / 2,
    HOUR,
    2 * HOUR,
    3 * HOUR,
    4 * HOUR,
    8 * HOUR,
    12 * HOUR,
    DAY,
    2 * DAY,
    3 * DAY,
    WEEK,
    2 * WEEK,
    MONTH,
    2 * MONTH,
    3 * MONTH,
];
/// historyMessagesTTLPickerHeight, historyMessagesTTLPickerItemHeight
const WHEEL: (f32, f32) = (200., 40.);

/// A chat or one of its topics
pub type Thread = (i64, Option<i32>);

/// The boxes about the notifications of a chat
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    /// PickMuteBox
    Pick(Thread),
    /// MuteBox: any time
    Own(Thread),
}

#[derive(Default)]
pub struct Quiet {
    /// The span at the middle of the wheel, and how far it is on the way to
    /// the next one
    span: usize,
    turned: f32,
    /// The days, hours and minutes of the user's own span
    own: Option<[Entity<TextInput>; 3]>,
    /// What has no sound in `--demo`, where Telegram does not tell it
    silent: HashSet<i64>,
    /// The menu that `mute_menu` has taken the place of: whose, and where
    menu: Option<(Thread, Point<Pixels>)>,
    /// Whether it is an entry of that menu that has opened it
    inner: bool,
}

/// SessionSettings::addMutePeriod: the last two spans, the shorter one first
fn remembered(kept: &[i32], new: i32) -> Vec<i32> {
    match kept.last() {
        None => vec![new],
        Some(last) if *last == new => kept.to_vec(),
        Some(last) => vec![new.min(*last), new.max(*last)],
    }
}

/// The count of the largest unit that a span has, and which unit it is:
/// FormatMuteFor and FormatMuteForTiny
fn measure(seconds: i32) -> (i32, &'static str) {
    let units = [(MONTH, "months"), (WEEK, "weeks"), (DAY, "days"), (HOUR, "hours")];
    let (unit, name) = units.into_iter().find(|(unit, _)| seconds >= *unit).unwrap_or((60, "minutes"));
    (seconds / unit, name)
}

fn span(seconds: i32) -> String {
    let (count, unit) = measure(seconds);
    tn(&format!("lng_{unit}"), count as i64, &[])
}

/// The seconds of so many days, hours and minutes. What Telegram does not
/// take as a time means forever for it, so it is cut here.
fn seconds(parts: [&str; 3]) -> i32 {
    let units = [(31, DAY), (23, HOUR), (59, 60)];
    parts.iter().zip(units).map(|(text, (most, unit))| text.trim().parse::<i32>().unwrap_or(0).clamp(0, most) * unit).sum()
}

impl Rustgram {
    fn mute_thread(&mut self, (chat, topic): Thread, seconds: i32, cx: &mut Context<Self>) {
        match topic {
            Some(topic) => self.mute_topic(chat, topic, seconds, cx),
            None => self.mute_for(chat, seconds, cx),
        }
        cx.notify();
    }

    fn mute_on(&self, (chat, topic): Thread) -> bool {
        let own = topic.and_then(|id| self.forums.topic(chat, id)?.muted);
        own.unwrap_or_else(|| self.chat(chat).is_some_and(|chat| chat.muted))
    }

    /// Whether the notifications come without a sound
    pub fn mute_silent(&self, (chat, topic): Thread) -> bool {
        let usual = || self.chat(chat).and_then(|chat| self.scope_sound(chat.kind)) == Some(0);
        if let Some(topic) = topic {
            let settings = self.forums.topic(chat, topic).map(|topic| &topic.settings);
            return settings.is_some_and(|own| if own.use_default_sound { usual() } else { own.sound_id == 0 });
        }
        let Some(td) = &self.td else { return self.chat_list.quiet.silent.contains(&chat) };
        td.notify.get(&chat).is_some_and(|own| if own.use_default_sound { usual() } else { own.sound_id == 0 })
    }

    /// The sound of a topic, unless it is the one of its chat
    pub fn topic_tune(&self, chat: i64, id: i32) -> Option<i64> {
        let own = &self.forums.topic(chat, id)?.settings;
        (!own.use_default_sound).then_some(own.sound_id)
    }

    pub fn mute_topic_tune(&mut self, chat: i64, id: i32, sound: Option<i64>, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(topic) = self.forums.topic_mut(chat, id) else { return };
        (topic.settings.use_default_sound, topic.settings.sound_id) = (sound.is_none(), sound.unwrap_or(USUAL));
        let settings = topic.settings.clone();
        let Some(client) = client else { return };
        let request = functions::set_forum_topic_notification_settings(chat, id, settings, client);
        self.attempt(t("own_settings_failed"), cx, request);
    }

    fn mute_sound(&mut self, (chat, topic): Thread, cx: &mut Context<Self>) {
        let sound = if self.mute_silent((chat, topic)) { USUAL } else { 0 };
        cx.notify();
        if let Some(id) = topic {
            return self.mute_topic_tune(chat, id, Some(sound), cx);
        }
        let Some(td) = &mut self.td else {
            let silent = &mut self.chat_list.quiet.silent;
            if !silent.remove(&chat) {
                silent.insert(chat);
            }
            return;
        };
        let Some(settings) = td.notify.get_mut(&chat) else { return };
        (settings.use_default_sound, settings.sound_id) = (false, sound);
        let (settings, client) = (settings.clone(), td.client);
        let request = functions::set_chat_notification_settings(chat, settings, client);
        self.attempt(t("own_settings_failed"), cx, request);
    }

    pub fn mute_open(&mut self, thread: Thread, at: Point<Pixels>, cx: &mut Context<Self>) {
        (self.chat_list.quiet.menu, self.chat_list.quiet.inner) = (Some((thread, at)), false);
        cx.notify();
    }

    /// The entry of the menu of a chat that opens `mute_menu`:
    /// PeerMenuAddMuteSubmenuAction
    pub fn mute_item(
        &self,
        entry: Stateful<Div>,
        thread: Thread,
        at: Point<Pixels>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        menu_more(entry, scale, cx, move |this, cx| {
            this.mute_open(thread, at, cx);
            this.chat_list.quiet.inner = true;
        })
    }

    /// Back to the menu that this one was opened from
    pub fn mute_back(&mut self) -> bool {
        let shown = self.chat_menu.is_some() || self.forums.menu.is_some();
        let inner = self.chat_list.quiet.inner && shown;
        if inner {
            self.mute_forget();
        }
        inner
    }

    /// The next menu of a chat or a topic is the usual one.
    pub fn mute_forget(&mut self) {
        (self.chat_list.quiet.menu, self.chat_list.quiet.inner) = (None, false);
    }

    fn mute_close(&mut self) {
        (self.chat_menu, self.forums.menu) = (None, None);
    }

    /// FillMuteMenu
    // ponytail: it takes the place of the menu that it is opened from; it is a
    // second menu beside it once a menu here can have one.
    pub fn mute_menu(
        &self,
        thread: Thread,
        at: Point<Pixels>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        // The menu of a chat or a topic asks this first. One that is opened
        // anew is at another place.
        self.chat_list.quiet.menu.filter(|menu| *menu == (thread, at))?;
        let mut items = Vec::new();
        // ExceptionsController::rowContextMenu: over the settings this is the
        // menu of an exception, and it has no other to come from.
        let (id, listed) = (thread.0, self.settings.is_some());
        if let Some(chat) = self.chat(id).filter(|_| listed) {
            let (look, words) = info_words(chat.kind);
            let line = div().absolute().left_0().right_0().bottom(px(-6.)).h(px(1.)).bg(c("menuSeparatorFg"));
            let item = menu_item("mute-info", look, words, scale).mb(px(11.)).child(line);
            items.push(item.on_click(cx.listener(move |this, _, window, cx| {
                this.mute_close();
                this.close_settings(window, cx);
                this.open_profile(id, cx);
            })));
        }
        let words = t("lng_mute_menu_sound_select");
        items.push(menu_item("mute-tune", "menu_sound_select", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.mute_close();
                let (chat, topic) = thread;
                this.ask_tune(topic.map_or(Whose::Chat(chat), |id| Whose::Topic(chat, id)), window, cx);
            },
        )));
        let (name, words) = if self.mute_silent(thread) {
            ("menu_sound_enable", t("lng_mute_menu_sound_on"))
        } else {
            ("menu_sound_disable", t("lng_mute_menu_sound_off"))
        };
        items.push(menu_item("mute-sound", name, words, scale).on_click(cx.listener(move |this, _, _, cx| {
            this.mute_close();
            this.mute_sound(thread, cx);
        })));
        for (i, &period) in self.layout.mute_periods.iter().enumerate() {
            let words = tf("lng_mute_menu_duration_any", &[("duration", &span(period))]);
            let (count, unit) = measure(period);
            // menuIconMuteForAnyTextPosition, menuIconMuteForAnyTextFont
            let tiny = div()
                .absolute()
                .left(px(29.))
                .top(px(5.))
                .text_size(px(8.))
                .line_height(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("menuIconFg"))
                .child(tn(&format!("lng_{unit}_tiny"), count as i64, &[]));
            let item = menu_item(("mute-period", i), "menu_mute_for_plain", words, scale).child(tiny);
            items.push(item.on_click(cx.listener(move |this, _, _, cx| {
                this.mute_close();
                this.mute_thread(thread, period, cx);
            })));
        }
        let words = t("lng_mute_menu_duration");
        items.push(menu_item("mute-pick", "menu_mute_for", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.mute_close();
                (this.chat_list.quiet.span, this.chat_list.quiet.turned) = (0, 0.);
                this.ask(Dialog::Secret(Ask::Mute(Page::Pick(thread))), window, cx);
            },
        )));
        // MuteItem
        let (name, words, color, seconds) = match self.mute_on(thread) {
            true => ("menu_unmute", t("lng_mute_menu_duration_unmute"), "boxTextFgGood", 0),
            false => ("menu_mute", t("lng_mute_menu_duration_forever"), "attentionButtonFg", FOREVER),
        };
        let item = menu_item("mute-forever", name, words, scale).text_color(c(color));
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.mute_close();
            this.mute_thread(thread, seconds, cx);
        })));
        Some(popup(at, items, cx.listener(|this, _, _, cx| {
            this.mute_close();
            cx.notify();
        })))
    }

    /// The seconds that the open box is about to choose
    fn mute_chosen(&self, page: Page, cx: &Context<Self>) -> i32 {
        let quiet = &self.chat_list.quiet;
        match (page, &quiet.own) {
            (Page::Pick(_), _) => SPANS[quiet.span],
            (Page::Own(_), Some(own)) => seconds(own.each_ref().map(|field| field.read(cx).text())),
            (Page::Own(_), None) => 0,
        }
    }

    /// The text and the main button of a box
    pub fn mute_page(&self, page: Page, cx: &mut Context<Self>) -> (Div, &'static str) {
        let body = match page {
            Page::Pick(thread) => div().child(self.mute_wheel(cx)).child(
                div()
                    .id("mute-own")
                    .mt(px(12.))
                    .cursor_pointer()
                    .text_color(c("windowActiveTextFg"))
                    .hover(|el| el.underline())
                    .child(t("lng_manage_messages_ttl_after_custom"))
                    .on_click(cx.listener(move |this, _, window, cx| this.mute_own(thread, window, cx))),
            ),
            Page::Own(_) => {
                let fields = self.chat_list.quiet.own.iter().flatten().zip(["lng_days", "lng_hours", "lng_minutes"]);
                div().flex().gap(px(16.)).children(fields.map(|(field, unit)| {
                    let count = field.read(cx).text().trim().parse().unwrap_or(0);
                    // The unit without its number
                    let words = tn(unit, count, &[]).replacen(&count.to_string(), "", 1);
                    div()
                        .flex_1()
                        .flex()
                        .gap(px(6.))
                        .pb(px(6.))
                        .border_b_1()
                        .border_color(c("shadowFg"))
                        .child(div().w(px(24.)).child(field.clone()))
                        .child(div().flex_none().text_color(c("windowSubTextFg")).child(words.trim().to_string()))
                }))
            }
        };
        let none = self.mute_chosen(page, cx) == 0;
        (body, t(if none { "lng_mute_menu_unmute" } else { "lng_mute_menu_mute" }))
    }

    /// VerticalDrumPicker of time_picker_box.cpp
    // ponytail: the spans go by whole rows and do not slide.
    fn mute_wheel(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let (height, item) = WHEEL;
        let middle = (height - item) / 2.;
        let now = self.chat_list.quiet.span as i32;
        let rows = SPANS.iter().enumerate().filter_map(|(i, seconds)| {
            let far = i as i32 - now;
            (far.abs() <= 2).then(|| {
                div()
                    .id(("mute-span", i))
                    .absolute()
                    .left_0().right_0()
                    .top(px(middle + far as f32 * item))
                    .h(px(item))
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .opacity(1. - far.abs() as f32 * 0.35)
                    .child(span(*seconds))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.chat_list.quiet.span = i;
                        cx.notify();
                    }))
            })
        });
        let rows: Vec<_> = rows.collect();
        let line = |top: f32| div().absolute().left_0().right_0().top(px(top)).h(px(2.)).bg(c("activeLineFg"));
        div()
            .id("mute-wheel")
            .relative()
            .h(px(height))
            .overflow_hidden()
            .children(rows)
            .child(line(middle))
            .child(line(middle + item))
            .on_scroll(cx.listener(|this, event: &ScrollEvent, window, cx| {
                cx.stop_propagation();
                let quiet = &mut this.chat_list.quiet;
                let lines = event.delta.pixel_delta(window.line_height()).y / window.line_height();
                // A notch of the wheel is three lines.
                quiet.turned -= lines / 3.;
                let steps = quiet.turned.trunc();
                quiet.turned -= steps;
                quiet.span = quiet.span.saturating_add_signed(steps as isize).min(SPANS.len() - 1);
                cx.notify();
            }))
    }

    fn mute_own(&mut self, thread: Thread, window: &mut Window, cx: &mut Context<Self>) {
        // kMuteDurSecondsDefault: eight hours
        let own = ["0", "8", "0"].map(|text| self.box_field("0", text, window, cx));
        let focus = own[1].focus_handle(cx);
        self.chat_list.quiet.own = Some(own);
        self.close_dialog(window, cx);
        self.ask(Dialog::Secret(Ask::Mute(Page::Own(thread))), window, cx);
        window.focus(&focus, cx);
    }

    /// The main button of a box was pressed.
    pub fn mute_agreed(&mut self, page: Page, cx: &mut Context<Self>) {
        let chosen = self.mute_chosen(page, cx);
        let (Page::Pick(thread) | Page::Own(thread)) = page;
        if let Page::Pick(_) = page {
            let periods = remembered(&self.layout.mute_periods, chosen);
            self.change_layout(|layout| layout.mute_periods = periods, cx);
        }
        self.chat_list.quiet.own = None;
        self.mute_thread(thread, chosen, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_two_spans_are_kept_in_order() {
        assert_eq!(remembered(&[], HOUR), [HOUR]);
        assert_eq!(remembered(&[HOUR], HOUR), [HOUR]);
        assert_eq!(remembered(&[HOUR], 60), [60, HOUR]);
        // The one that was last in the list stays, not the newer one.
        assert_eq!(remembered(&[HOUR, DAY], 2 * DAY), [DAY, 2 * DAY]);
    }

    #[test]
    fn spans_are_counted_in_their_own_units() {
        let units = SPANS.map(measure);
        assert_eq!(units[..3], [(15, "minutes"), (30, "minutes"), (1, "hours")]);
        assert_eq!(units[8..], [
            (1, "days"),
            (2, "days"),
            (3, "days"),
            (1, "weeks"),
            (2, "weeks"),
            (1, "months"),
            (2, "months"),
            (3, "months"),
        ]);
        assert_eq!(seconds(["1", "", " 5"]), DAY + 300);
        assert_eq!(seconds(["99", "-4", "x"]), 31 * DAY);
    }
}
