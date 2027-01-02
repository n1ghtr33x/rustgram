//! The bar that offers to translate a whole chat, and the messages of such a
//! chat in the other language. Nothing is given to Telegram for that before
//! the user has pressed the bar of this very chat.
//! history/view/history_view_translate_bar.cpp, history_view_translate_tracker.cpp

use super::{tongue, translate};
use crate::{
    kit::{
        anim,
        icons::icon,
        lang::{t, tf},
        theme::c,
    },
    settings::account::explain,
    telegram::{
        model::{Chat, ChatKind, Message, Way},
        requests,
        written::Written,
    },
    ui::{Row, Rustgram, menu_item, popup},
};
use futures::future::join_all;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, Pixels, Point, Stateful, div, prelude::*, px};
use std::{cell::RefCell, collections::HashMap};
use tdlib_rs::{enums::FormattedText, functions};

pub const HEIGHT: f32 = 36.; // historyTranslateBarHeight
/// kEnoughForRecognition, kEnoughForTranslation and kMaxCheckInBunch
const ENOUGH: usize = 10;
const LEAST: usize = 6;
const LOOK: usize = 100;
/// How many messages are on their way at once: TDLib takes them one by one.
const AT_ONCE: usize = 8;

#[derive(Default)]
pub struct State {
    /// The language a chat is shown in since the user has pressed its bar
    shown: HashMap<i64, String>,
    done: HashMap<(i64, i64), Done>,
    busy: bool,
    /// The language of each message that was looked at, and how long it was
    told: RefCell<HashMap<(i64, i64), Told>>,
    pub menu: Option<Menu>,
}

type Told = (usize, Option<String>);

/// A message in another language
struct Done {
    to: String,
    /// What it has said, for it may be edited
    of: String,
    /// Nothing if Telegram could not do it
    words: Option<Written>,
}

#[derive(Clone, Copy)]
pub struct Menu {
    at: Point<Pixels>,
    /// It has the languages to choose from.
    tongues: bool,
}

impl State {
    /// What stands in place of the text of a message
    fn words(&self, chat: i64, message: &Message) -> Option<&Written> {
        let to = self.shown.get(&chat)?;
        self.done.get(&(chat, message.id)).filter(|done| done.to == *to && done.of == message.text)?.words.as_ref()
    }

    /// Whether a message still has to go to Telegram. It never does in a chat
    /// where nothing was pressed.
    fn wants(&self, chat: i64, message: &Message) -> bool {
        let Some(to) = self.shown.get(&chat) else { return false };
        let done = self.done.get(&(chat, message.id));
        may_go(message)
            && done.is_none_or(|done| done.to != *to || done.of != message.text)
            && self.tongue(chat, message).as_ref() != Some(to)
    }

    fn tongue(&self, chat: i64, message: &Message) -> Option<String> {
        let (mut told, length) = (self.told.borrow_mut(), message.text.len());
        let entry = told.entry((chat, message.id)).or_insert_with(|| (length, tongue::of(&message.text)));
        if entry.0 != length {
            *entry = (length, tongue::of(&message.text));
        }
        entry.1.clone()
    }

    /// The answers that came for a language. The user may have gone back to
    /// the original since, or to another one.
    fn take(&mut self, chat: i64, to: &str, answers: Vec<(i64, String, Option<Written>)>) {
        self.busy = false;
        if self.shown.get(&chat).is_some_and(|now| now == to) {
            let done = answers.into_iter().map(|(id, of, words)| ((chat, id), Done { to: to.into(), of, words }));
            self.done.extend(done);
        }
    }
}

/// TranslateTracker::add: what may leave this computer to be translated.
/// Pictures that disappear keep what is written under them.
fn may_go(message: &Message) -> bool {
    !message.out
        && !message.vanishes
        && message.service.is_none()
        && message.way == Way::Sent
        && message.text.chars().filter(|letter| letter.is_alphabetic()).count() > 1
}

/// TranslateTracker::checkRecognized: the language most of the messages are
/// in, if enough of them are in one that the user does not read
fn offered(told: &[Option<String>], skip: &[String], whole: bool) -> Option<String> {
    let count = told.len();
    let wanted = match () {
        _ if count > ENOUGH => count * LEAST / ENOUGH,
        _ if whole => count.min(LEAST),
        _ => LEAST,
    };
    let foreign: Vec<&String> = told.iter().flatten().filter(|code| !skip.contains(code)).collect();
    if count < LEAST || foreign.len() < wanted {
        return None;
    }
    let most = |code: &&&String| foreign.iter().filter(|one| one == code).count();
    foreign.iter().max_by_key(most).map(|code| code.to_string())
}

/// Whether the text of a chat may go to Telegram to be translated at all.
/// Secret chats and those whose messages disappear never do.
fn may_offer(chat: &Chat) -> bool {
    chat.secret.is_none() && chat.timer == 0
}

impl Rustgram {
    /// TranslateTracker::trackingLanguage
    fn translates(&self, chat: &Chat) -> bool {
        self.may_have_status() && !self.layout.no_translate_chat && may_offer(chat)
    }

    /// The language that a chat is offered to be translated from
    fn translate_from(&self, chat: &Chat) -> Option<String> {
        let messages = chat.messages.iter().rev().filter(|message| may_go(message)).take(LOOK);
        let told: Vec<_> = messages.map(|message| self.talks.tongue(chat.id, message)).collect();
        offered(&told, &translate::skipped(&self.layout), chat.complete)
    }

    /// The message as it is shown
    pub fn translated_message(&self, chat: &Chat, message: &Message) -> Message {
        let mut message = message.clone();
        if let Some(Written { text, entities }) = self.talks.words(chat.id, &message).filter(|_| chat.translatable && self.translates(chat)) {
            (message.text, message.entities) = (text.clone(), entities.clone());
        }
        message
    }

    /// The bar above a chat in another language
    pub fn translate_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let chat = self.chat(self.selected?).filter(|chat| chat.translatable && self.translates(chat))?;
        let id = chat.id;
        let shown = self.talks.shown.get(&id);
        let label = match shown {
            Some(_) => t("lng_translate_show_original").to_string(),
            None => tf("lng_translate_bar_to", &[("name", &tongue::name(&self.translate_target(chat)?))]),
        };
        if shown.is_some() && !self.talks.busy {
            let view = cx.weak_entity();
            // The rows write down where they are while they are drawn.
            cx.defer(move |cx| drop(view.update(cx, |this, cx| this.translate_rows(id, cx))));
        }
        let color = c("windowActiveTextFg");
        let settings = div()
            .id("translate-settings")
            .relative()
            .flex_none()
            .w(px(46.)) // historyTranslateSettings
            .h_full()
            .flex()
            .items_center()
            .justify_center()
            .child(anim::ripple_of("ripple", anim::Shape::Circle(16.), "lightButtonBgOver"))
            .child(icon("menu_customize", color, scale))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                this.talks.menu = Some(Menu { at: event.position(), tongues: false });
                cx.notify();
            }));
        Some(
            div()
                .id("translate-bar")
                .flex_none()
                .h(px(HEIGHT))
                .flex()
                .items_center()
                .bg(c("historyComposeButtonBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .cursor_pointer()
                .child(div().flex_none().w(px(46.)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_color(color)
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(icon("menu_translate", color, scale))
                        .child(div().truncate().child(label)),
                )
                .child(settings)
                .on_click(cx.listener(move |this, _, _, cx| this.translate_switch(id, cx))),
        )
    }

    /// ChooseTranslateTo
    fn translate_target(&self, chat: &Chat) -> Option<String> {
        let from = self.translate_from(chat)?;
        Some(translate::into(Some(&from), translate::target(&self.layout), &translate::skipped(&self.layout)))
    }

    /// The press on the bar: the other language, or the original again
    fn translate_switch(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.talks.shown.remove(&id).is_none()
            && let Some(to) = self.chat(id).and_then(|chat| self.translate_target(chat))
        {
            self.talks.shown.insert(id, to);
        }
        self.refresh();
        cx.notify();
    }

    /// Asks Telegram for the messages in sight, the newest first.
    fn translate_rows(&mut self, id: i64, cx: &mut Context<Self>) {
        let (Some(to), false) = (self.talks.shown.get(&id).cloned(), self.talks.busy) else { return };
        let Some(chat) = self.chat(id).filter(|chat| self.selected == Some(id) && chat.translatable && self.translates(chat)) else {
            return;
        };
        let spots = self.bar.shown.spots.borrow();
        let seen = spots.keys().rev().filter_map(|at| self.rows.get(*at)).flat_map(|row| match row {
            Row::Message { message, album, .. } if album.is_empty() => vec![message.id],
            Row::Message { album, .. } => album.iter().map(|message| message.id).collect(),
            _ => Vec::new(),
        });
        let messages = seen.filter_map(|id| chat.messages.iter().find(|message| message.id == id));
        let wanted = messages.filter(|message| self.talks.wants(id, message)).take(AT_ONCE);
        let wanted: Vec<(i64, String)> = wanted.map(|message| (message.id, message.text.clone())).collect();
        drop(spots);
        if wanted.is_empty() {
            return;
        }
        self.talks.busy = true;
        let Some(client) = self.client() else {
            let name = tongue::name(&to);
            let words = crate::kit::lang::say("own_the_translation_by_telegram", &[("value", &name)]);
            let answers = wanted.into_iter().map(|(id, of)| (id, of, Some(words.clone().into()))).collect();
            self.talks.take(id, &to, answers);
            self.refresh();
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            let asked = wanted.iter().map(|(message, _)| functions::translate_message_text(id, *message, to.clone(), client));
            let (mut failed, mut answers) = (None, Vec::new());
            for ((message, of), answer) in wanted.iter().zip(join_all(asked).await) {
                let words = match answer {
                    Ok(FormattedText::FormattedText(text)) => Some(Written { entities: requests::entities(&text), text: text.text }),
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        failed = Some(error);
                        None
                    }
                };
                answers.push((*message, of.clone(), words));
            }
            let _ = this.update(cx, |this, cx| {
                this.talks.take(id, &to, answers);
                if let Some(error) = failed.filter(|_| this.talks.shown.contains_key(&id)) {
                    // Too many at once: the next ones would only be refused too.
                    if error.code == 429 {
                        this.talks.shown.remove(&id);
                    }
                    let why = explain(&error.message);
                    this.notify_user(crate::kit::lang::say("own_could_not_translate", &[("message", &why)]), cx);
                }
                this.refresh();
                cx.notify();
            });
        })
        .detach();
    }

    /// TranslateBar::showMenu
    pub fn translate_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let menu = self.talks.menu?;
        let chat = self.chat(self.selected?)?;
        let (id, from) = (chat.id, self.translate_from(chat));
        let to = self.talks.shown.get(&id).cloned().or_else(|| self.translate_target(chat))?;
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.talks.menu = None;
            cx.notify();
        });
        if menu.tongues {
            let tongues = tongue::ALL.into_iter().filter(|code| Some(*code) != from.as_deref());
            let items = tongues.map(|code| {
                let sign = if code == to { "menu_select" } else { "menu_translate" };
                menu_item(code, sign, tongue::name(code), scale)
                    .on_click(cx.listener(move |this, _, _, cx| this.translate_to(id, code, cx)))
            });
            return Some(popup(menu.at, items.collect(), close));
        }
        let words = t("lng_translate_menu_to");
        let into = menu_item("translate-into", "menu_translate", words, scale)
            .child(div().text_size(px(12.)).text_color(c("windowSubTextFg")).child(tongue::name(&to)))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.talks.menu = Some(Menu { tongues: true, ..menu });
                cx.notify();
            }));
        let never = from.map(|from| {
            let words = tf("lng_translate_menu_dont", &[("name", &tongue::name(&from))]);
            menu_item("translate-never", "menu_block", words, scale).on_click(cx.listener(move |this, _, _, cx| {
                let mut skip = translate::skipped(&this.layout);
                if !skip.contains(&from) {
                    skip.push(from.clone());
                }
                this.change_layout(|layout| layout.translate_skip = skip, cx);
                let name = tongue::name(&from);
                this.translate_hide(id, tf("lng_translate_dont_added", &[("name", &name)]), cx);
            }))
        });
        let hidden = match chat.kind {
            ChatKind::Private => "lng_translate_hidden_user",
            ChatKind::Channel => "lng_translate_hidden_channel",
            ChatKind::Group => "lng_translate_hidden_group",
        };
        let words = t("lng_translate_menu_hide");
        let hide = menu_item("translate-hide", "menu_cancel", words, scale)
            .on_click(cx.listener(move |this, _, _, cx| this.translate_hide(id, t(hidden).into(), cx)));
        Some(popup(menu.at, std::iter::once(into).chain(never).chain([hide]).collect(), close))
    }

    /// ChooseTranslateToBox: it is taken for other chats too.
    fn translate_to(&mut self, id: i64, to: &'static str, cx: &mut Context<Self>) {
        self.talks.menu = None;
        self.change_layout(|layout| layout.translate_to = to.into(), cx);
        if let Some(shown) = self.talks.shown.get_mut(&id) {
            *shown = to.into();
        }
        self.refresh();
        cx.notify();
    }

    /// saveTranslationDisabled: the menu of the chat brings the bar back.
    fn translate_hide(&mut self, id: i64, told: String, cx: &mut Context<Self>) {
        self.talks.menu = None;
        self.talks.shown.remove(&id);
        self.translate_offer(id, false, cx);
        self.notify_user(told.replace("**", ""), cx);
    }

    /// Whether the menu of a chat has the entry that brings the bar back
    pub fn translate_hidden(&self, chat: &Chat) -> bool {
        !chat.translatable && self.translates(chat) && self.translate_from(chat).is_some()
    }

    pub fn translate_offer(&mut self, id: i64, on: bool, cx: &mut Context<Self>) {
        self.on_translatable(id, on, cx);
        if let Some(client) = self.client() {
            self.attempt(t("own_could_not_hide_it"), cx, functions::toggle_chat_is_translatable(id, on, client));
        }
    }

    pub fn on_translatable(&mut self, id: i64, on: bool, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat_mut(id) {
            chat.translatable = on;
        }
        if self.selected == Some(id) {
            self.refresh();
            cx.notify();
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    fn message(id: i64, text: &str) -> Message {
        Message { id, text: text.into(), ..Message::default() }
    }

    #[test]
    fn a_chat_in_another_language_is_offered() {
        let skip = ["ru".to_string()];
        let told = |codes: &str| -> Vec<Option<String>> {
            codes.split(' ').map(|code| Some(code.to_string()).filter(|code| code != "-")).collect()
        };
        assert_eq!(offered(&told("en en en de en en"), &skip, false), Some("en".into()));
        // Too few of them, or too many that the user reads
        assert_eq!(offered(&told("en en en en en"), &skip, true), None);
        assert_eq!(offered(&told("en en en en ru - ru"), &skip, true), None);
        assert_eq!(offered(&told("ru ru ru ru ru ru en"), &skip, false), None);
        // kEnoughForRecognition: six of ten in a long chat
        assert_eq!(offered(&told("en en en en en en en ru ru ru ru ru"), &skip, false), Some("en".into()));
        assert_eq!(offered(&told("en en en en en en ru ru ru ru ru ru"), &skip, false), None);
    }

    #[test]
    fn nothing_goes_out_before_the_bar_is_pressed() {
        let mut state = State::default();
        let english = message(1, "How are you doing today, my friend?");
        assert!(!state.wants(7, &english));
        state.shown.insert(7, "ru".into());
        assert!(state.wants(7, &english) && !state.wants(8, &english));
        // What disappears, what the user has written, and what is no text stay.
        for other in [
            Message { vanishes: true, ..english.clone() },
            Message { out: true, ..english.clone() },
            Message { service: Some(0), ..english.clone() },
            message(1, "👍 2027"),
        ] {
            assert!(!state.wants(7, &other), "{other:?}");
        }
        let mut chat = Chat::new(7, ChatKind::Private, "");
        assert!(may_offer(&chat));
        chat.timer = 86_400;
        assert!(!may_offer(&chat));
        (chat.timer, chat.secret) = (0, Some(Default::default()));
        assert!(!may_offer(&chat));
    }

    #[test]
    fn a_late_translation_does_not_come_back() {
        let mut state = State::default();
        let english = message(1, "How are you doing today, my friend?");
        let answer = |to: &str| vec![(1, english.text.clone(), Some(to.to_string().into()))];
        state.shown.insert(7, "ru".into());
        state.take(7, "ru", answer("ru"));
        assert_eq!(state.words(7, &english).unwrap().text, "ru");
        assert!(!state.wants(7, &english));
        // It was edited, so the old words are not its own.
        let edited = message(1, "How are you doing today, my friends?");
        assert!(state.words(7, &edited).is_none() && state.wants(7, &edited));
        // Another language was chosen while the answer was on its way.
        state.shown.insert(7, "de".into());
        state.take(7, "ru", answer("ru"));
        assert!(state.words(7, &english).is_none() && state.wants(7, &english));
        // The original again
        state.shown.remove(&7);
        state.take(7, "de", answer("de"));
        assert!(state.words(7, &english).is_none());
    }
}
