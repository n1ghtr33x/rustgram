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
    stars::sheet::{Verdict, verdict},
    telegram::{
        model::{Chat, ChatKind, Message, Way},
        requests,
        written::Written,
    },
    ui::{Row, Rustgram, menu_item, popup},
};
use futures::future::join_all;
use gpui::{AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, Pixels, Point, Stateful, div, prelude::*, px};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    hash::{DefaultHasher, Hash, Hasher},
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::FormattedText,
    functions,
    types::Error,
};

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
    /// The last answers were lost, or Telegram has asked to wait: nothing is
    /// sent before this moment. And how many times in a row that was so
    rest: Option<Instant>,
    tries: u32,
    /// The channels that pay with their boosts for a translation: there it
    /// takes no Premium.
    auto: HashSet<i64>,
    /// The language of each message that was looked at, and a mark of its words
    told: RefCell<HashMap<(i64, i64), Told>>,
    pub menu: Option<Menu>,
}

type Told = (u64, Option<String>);

/// A message in another language
struct Done {
    to: String,
    /// What it has said, and where its links led, for it may be edited
    of: Written,
    /// Nothing if Telegram could not do it
    words: Option<Written>,
}

#[derive(Clone, Copy)]
pub struct Menu {
    at: Point<Pixels>,
    /// It has the languages to choose from.
    tongues: bool,
}

impl Done {
    fn is_of(&self, to: &str, message: &Message) -> bool {
        self.to == to && self.of.text == message.text && self.of.entities == message.entities
    }
}

/// Whether the same may well be answered a little later
fn passes(error: &Error) -> bool {
    error.code == 429 || verdict(error, true) == Verdict::Unknown
}

/// How long nothing is asked after the answers were lost once more. Telegram
/// may name a longer time: "Too Many Requests: retry after 14".
fn pause(error: &Error, tries: u32) -> Duration {
    let named = error.message.rsplit(' ').next().filter(|_| error.code == 429).and_then(|word| word.parse().ok());
    Duration::from_secs((5 << tries.min(6)).max(named.unwrap_or(0)))
}

impl State {
    /// Whether a channel has paid for the translation itself
    pub fn note_auto(&mut self, chat: i64, on: bool) {
        match on {
            true => self.auto.insert(chat),
            false => self.auto.remove(&chat),
        };
    }

    /// What stands in place of the text of a message
    fn words(&self, chat: i64, message: &Message) -> Option<&Written> {
        let to = self.shown.get(&chat)?;
        self.done.get(&(chat, message.id)).filter(|done| done.is_of(to, message))?.words.as_ref()
    }

    /// Whether a message still has to go to Telegram. It never does in a chat
    /// where nothing was pressed.
    fn wants(&self, chat: i64, message: &Message) -> bool {
        let Some(to) = self.shown.get(&chat) else { return false };
        let done = self.done.get(&(chat, message.id));
        self.may_go(chat, message)
            && done.is_none_or(|done| !done.is_of(to, message))
            && self.tongue(chat, message).as_ref() != Some(to)
    }

    fn tongue(&self, chat: i64, message: &Message) -> Option<String> {
        let mut mark = DefaultHasher::new();
        message.text.hash(&mut mark);
        let (mut told, mark) = (self.told.borrow_mut(), mark.finish());
        let entry = told.entry((chat, message.id)).or_insert_with(|| (mark, tongue::of(&message.text)));
        if entry.0 != mark {
            *entry = (mark, tongue::of(&message.text));
        }
        entry.1.clone()
    }

    /// TranslateTracker::add: what may leave this computer to be translated.
    /// What disappears keeps its words, also if the timer of the chat is off
    /// by now.
    fn may_go(&self, chat: i64, message: &Message) -> bool {
        (!message.out || self.auto.contains(&chat))
            && !message.vanishes
            && !message.deletes
            && message.service.is_none()
            && message.way == Way::Sent
            && message.text.chars().filter(|letter| letter.is_alphabetic()).count() > 1
    }

    /// The answers that came for a language. The user may have gone back to
    /// the original since, or to another one. What was lost on the way is
    /// asked once more after a pause. Comes with what has to be told.
    fn take(&mut self, chat: i64, to: &str, answers: Vec<(i64, Written, Result<Written, Error>)>) -> Option<Error> {
        self.busy = false;
        let shown = self.shown.get(&chat).is_some_and(|now| now == to);
        let (mut lost, mut refused): (Option<Error>, _) = (None, None);
        for (id, of, answer) in answers {
            let words = match answer {
                Ok(words) => Some(words),
                Err(error) if passes(&error) => {
                    // The longest pause counts that one of them asks for.
                    let longer = |last: &Error| pause(last, self.tries) < pause(&error, self.tries);
                    if lost.as_ref().is_none_or(longer) {
                        lost = Some(error);
                    }
                    continue;
                }
                Err(error) => {
                    refused = Some(error);
                    None
                }
            };
            if shown {
                self.done.insert((chat, id), Done { to: to.into(), of, words });
            }
        }
        self.rest = lost.as_ref().map(|error| Instant::now() + pause(error, self.tries));
        self.tries = if lost.is_some() { self.tries + 1 } else { 0 };
        // The same trouble is told only once.
        lost.filter(|_| self.tries == 1).or(refused).filter(|_| shown)
    }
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
        let may = self.may_have_status() || self.talks.auto.contains(&chat.id);
        may && !self.layout.no_translate_chat && may_offer(chat)
    }

    /// The language that a chat is offered to be translated from
    fn translate_from(&self, chat: &Chat) -> Option<String> {
        let messages = chat.messages.iter().rev().filter(|message| self.talks.may_go(chat.id, message)).take(LOOK);
        let told: Vec<_> = messages.map(|message| self.talks.tongue(chat.id, message)).collect();
        offered(&told, &translate::skipped(&self.layout), chat.complete)
    }

    fn translated_words(&self, chat: &Chat, message: &Message) -> Option<&Written> {
        self.talks.words(chat.id, message).filter(|_| chat.translatable && self.translates(chat))
    }

    /// The message as it is shown
    pub fn translated_message(&self, chat: &Chat, message: &Message) -> Message {
        let mut shown = message.clone();
        if let Some(Written { text, entities }) = self.translated_words(chat, message) {
            (shown.text, shown.entities) = (text.clone(), entities.clone());
        }
        shown
    }

    /// What stands on the screen in place of the text of a message
    pub fn translated_text(&self, chat: i64, message: &Message) -> Option<&str> {
        self.translated_words(self.chat(chat)?, message).map(|words| words.text.as_str())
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
        if self.talks.rest.is_some_and(|rest| Instant::now() < rest) {
            return;
        }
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
        let wanted: Vec<(i64, Written)> = wanted
            .map(|message| (message.id, Written { text: message.text.clone(), entities: message.entities.clone() }))
            .collect();
        drop(spots);
        if wanted.is_empty() {
            return;
        }
        self.talks.busy = true;
        let Some(client) = self.client() else {
            let name = tongue::name(&to);
            let words = crate::kit::lang::say("own_the_translation_by_telegram", &[("value", &name)]);
            let answers = wanted.into_iter().map(|(id, of)| (id, of, Ok(words.clone().into()))).collect();
            self.talks.take(id, &to, answers);
            self.refresh();
            return cx.notify();
        };
        cx.spawn(async move |this, cx| {
            let asked = wanted.iter().map(|(message, _)| functions::translate_message_text(id, *message, to.clone(), client));
            let answers = join_all(asked).await;
            let answers = wanted.into_iter().zip(answers).map(|((message, of), answer)| {
                let words = answer.map(|FormattedText::FormattedText(text)| Written { entities: requests::entities(&text), text: text.text });
                if let Err(error) = &words {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                }
                (message, of, words)
            });
            let answers = answers.collect();
            let rest = this.update(cx, |this, cx| {
                if let Some(error) = this.talks.take(id, &to, answers) {
                    let why = explain(&error.message);
                    this.notify_user(crate::kit::lang::say("own_could_not_translate", &[("message", &why)]), cx);
                }
                this.refresh();
                cx.notify();
                this.talks.rest
            });
            // The bar asks again when it is drawn after the pause.
            if let Ok(Some(rest)) = rest {
                cx.background_executor().timer(rest.saturating_duration_since(Instant::now())).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }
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
            // The timer of the chat was on when it came, and may be off now.
            Message { deletes: true, ..english.clone() },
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
        let answer = |to: &str| vec![(1, english.text.clone().into(), Ok(to.to_string().into()))];
        state.shown.insert(7, "ru".into());
        state.take(7, "ru", answer("ru"));
        assert_eq!(state.words(7, &english).unwrap().text, "ru");
        assert!(!state.wants(7, &english));
        // It was edited, so the old words are not its own.
        let edited = message(1, "How are you doing today, my friends?");
        assert!(state.words(7, &edited).is_none() && state.wants(7, &edited));
        // As long as before, and in another language
        let tongue = |text: &str| state.tongue(7, &message(1, text));
        assert_ne!(tongue("How are you doing today, my friend?"), tongue("Wie geht es dir heute, mein Freund?"));
        // Neither are they if only a link in it leads elsewhere now.
        let linked = |url: &str| {
            let kind = crate::messages::rich::Kind::Link(crate::messages::rich::Link::Hidden(url.into()));
            Message { entities: vec![crate::messages::rich::Entity { range: 0..3, kind }], ..english.clone() }
        };
        let old = linked("https://a.example");
        let of = Written { text: old.text.clone(), entities: old.entities.clone() };
        state.take(7, "ru", vec![(1, of, Ok("ru".to_string().into()))]);
        let edited = linked("https://b.example");
        assert!(state.words(7, &old).is_some() && state.words(7, &edited).is_none() && state.wants(7, &edited));
        // Another language was chosen while the answer was on its way.
        state.shown.insert(7, "de".into());
        state.take(7, "ru", answer("ru"));
        assert!(state.words(7, &english).is_none() && state.wants(7, &english));
        // The original again
        state.shown.remove(&7);
        state.take(7, "de", answer("de"));
        assert!(state.words(7, &english).is_none());
    }

    #[test]
    fn what_was_lost_is_asked_again_after_a_pause() {
        let mut state = State::default();
        let english = message(1, "How are you doing today, my friend?");
        let error = |code, message: &str| Error { code, message: message.into() };
        let answer = |code, message: &str| vec![(1, english.text.clone().into(), Err(error(code, message)))];
        state.shown.insert(7, "ru".into());
        for (at, (code, message)) in [(500, "Request aborted"), (429, "Too Many Requests: retry after 14"), (-503, "Timeout")].into_iter().enumerate() {
            let told = state.take(7, "ru", answer(code, message));
            // Told once, and asked again, but not at once.
            assert_eq!(told.is_some(), at == 0, "{code}");
            assert!(state.wants(7, &english) && state.rest.is_some_and(|rest| rest > Instant::now()), "{code}");
        }
        let seconds = |code, message: &str, tries| pause(&error(code, message), tries).as_secs();
        assert_eq!([seconds(500, "", 0), seconds(500, "", 1), seconds(500, "", 90)], [5, 10, 320]);
        assert_eq!([seconds(429, "Too Many Requests: retry after 14", 0), seconds(429, "Too Many Requests: retry after 14", 2)], [14, 20]);
        // One of several names a longer pause than the others.
        let both = [(429, "Too Many Requests: retry after 900"), (500, "Request aborted")];
        let both = both.map(|(code, message)| (1, english.text.clone().into(), Err(error(code, message))));
        state.take(7, "ru", both.into());
        assert!(state.rest.is_some_and(|rest| rest > Instant::now() + Duration::from_secs(600)));
        // What Telegram refuses for good is not asked again.
        assert!(state.take(7, "ru", answer(400, "MSG_ID_INVALID")).is_some());
        assert!(!state.wants(7, &english) && state.rest.is_none() && state.tries == 0);
    }

    #[test]
    fn a_channel_may_pay_for_the_translation_itself() {
        let mut state = State::default();
        let post = Message { out: true, ..message(1, "How are you doing today, my friend?") };
        state.shown.insert(7, "ru".into());
        assert!(!state.wants(7, &post));
        state.note_auto(7, true);
        assert!(state.auto.contains(&7) && state.wants(7, &post));
        state.note_auto(7, false);
        assert!(state.auto.is_empty());
    }
}
