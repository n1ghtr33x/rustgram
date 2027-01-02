//! Translating a message, or the selected part of it. Telegram does it; the
//! answer is shown in a box as in Telegram Desktop.

use crate::kit::lang::say;
use crate::{
    kit::{
        field::search,
        boxes::Dialog,
        emoji,
        input::{InputEvent, TextInput},
        lang::{self, t},
        theme::c,
    },
    messages::tongue,
    ui::Rustgram,
};
use crate::app::layout::Layout;
use gpui::{ClickEvent, Context, Div, Entity, Focusable, FontWeight, WeakEntity, Window, div, prelude::*, px};
use std::cell::RefCell;
use tdlib_rs::{enums::FormattedText, functions, types};

thread_local! {
    /// The languages that are not translated, or nothing if the button is
    /// not wanted at all: `Layout::apply` tells.
    static SKIP: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

/// The language of the interface, which is the one the user reads.
pub fn home() -> &'static str {
    let code = lang::code();
    let short = code.split(['-', '_']).next().unwrap_or(code);
    [code, short].into_iter().find(|code| tongue::ALL.contains(code)).unwrap_or("en")
}

/// Tells the menus what the user has chosen.
pub fn apply(layout: &Layout) {
    SKIP.set((!layout.no_translate).then(|| skipped(layout)));
}

/// skipTranslationLanguages: the languages that the user reads
pub fn skipped(layout: &Layout) -> Vec<String> {
    match layout.translate_skip.is_empty() {
        true => vec![home().into()],
        false => layout.translate_skip.clone(),
    }
}

/// The language that messages are translated into
pub fn target(layout: &Layout) -> &str {
    Some(layout.translate_to.as_str()).filter(|to| tongue::ALL.contains(to)).unwrap_or(home())
}

/// ChooseTranslateTo: another language if the text is in that one already
pub fn into(from: Option<&str>, to: &str, skip: &[String]) -> String {
    let differs = |code: &&str| Some(*code) != from && tongue::ALL.contains(code);
    let others = skip.iter().map(String::as_str).chain([home(), "en", "es"]);
    [to].into_iter().chain(others).find(differs).unwrap_or(to).into()
}

#[derive(Clone, Debug)]
pub struct Translation {
    pub title: &'static str,
    original: String,
    /// Nothing until Telegram has answered
    pub result: Option<Result<String, String>>,
    /// TranslateBox, hasCopyRestriction: the message is protected
    pub kept: bool,
    /// Where a summary has nothing
    way: Option<Way>,
}

/// From which language into which one a text goes
#[derive(Clone, Debug)]
struct Way {
    chat: i64,
    message: i64,
    /// Only the selected part of the message
    part: bool,
    from: Option<String>,
    to: String,
    /// The field over the languages to choose from, while they are shown, and
    /// what is written in it
    find: Option<(Entity<TextInput>, String)>,
    view: WeakEntity<Rustgram>,
}

/// Whether the menu offers to translate a text: SkipTranslate.
pub fn is_foreign(text: &str) -> bool {
    SKIP.with_borrow(|skip| skip.as_ref().is_some_and(|skip| foreign(text, skip)))
}

/// Whether the text is in none of the languages that the user reads
fn foreign(text: &str, skip: &[String]) -> bool {
    let letters = text.chars().filter(|letter| letter.is_alphabetic()).count();
    if letters < 2 {
        return false;
    }
    match tongue::of(text) {
        Some(from) => !skip.contains(&from),
        // Of a few words only the letters tell something.
        None => !skip.iter().any(|home| {
            let own = |letter: &char| match home.as_str() {
                "en" => letter.is_ascii_alphabetic(),
                "ru" => matches!(letter, 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё'),
                _ => false,
            };
            text.chars().filter(own).count() * 2 >= letters
        }),
    }
}

impl Rustgram {
    /// `part` is the selected text, if only that is wanted.
    pub fn translate(
        &mut self,
        message: i64,
        text: String,
        part: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // What is written in a secret chat is not told to the server.
        let secret = |id: &i64| self.chat(*id).is_some_and(|chat| chat.secret.is_some());
        let Some(chat) = self.selected.filter(|id| !secret(id)) else { return };
        // Neither is what disappears, now or by the timer of the chat.
        if self.message(chat, message).is_some_and(|message| message.vanishes || message.deletes) {
            return;
        }
        let from = tongue::of(&text);
        let to = into(from.as_deref(), target(&self.layout), &skipped(&self.layout));
        let view = cx.weak_entity();
        let way = Way { chat, message, part, from, to, find: None, view };
        let kept = self.is_kept(message);
        let translation = Translation { title: t("lng_passport_translation"), original: text, result: None, kept, way: Some(way) };
        self.ask(Dialog::Translation(translation), window, cx);
        self.translate_go(cx);
    }

    /// Asks for what the open box shows.
    fn translate_go(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(Dialog::Translation(open)) = &mut self.dialog else { return };
        let Some(Way { chat, message, part, to, .. }) = open.way.clone() else { return };
        let Some(client) = client else {
            open.result = Some(Ok(say("own_the_translation_by_telegram", &[("value", &tongue::name(&to))])));
            return cx.notify();
        };
        open.result = None;
        let text = open.original.clone();
        cx.notify();
        cx.spawn(async move |this, cx| {
            let answer = if part {
                let text = types::FormattedText { text: text.clone(), entities: Vec::new() };
                functions::translate_text(text, to.clone(), client).await
            } else {
                functions::translate_message_text(chat, message, to.clone(), client).await
            };
            let result = match answer {
                Ok(FormattedText::FormattedText(found)) => Ok(found.text),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    Err(say("own_could_not_translate", &[("message", &error.message)]))
                }
            };
            let _ = this.update(cx, |this, cx| this.translated(t("lng_passport_translation"), &text, Some((chat, message, &to)), result, cx));
        })
        .detach();
    }

    /// Another language, which is taken for the next messages too.
    fn translate_into(&mut self, to: &'static str, cx: &mut Context<Self>) {
        let Some(Dialog::Translation(Translation { way: Some(way), .. })) = &mut self.dialog else { return };
        (way.to, way.find) = (to.into(), None);
        self.layout.translate_to = to.into();
        self.layout.save();
        self.translate_go(cx);
    }

    fn translated(
        &mut self,
        title: &str,
        text: &str,
        of: Option<(i64, i64, &str)>,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        // Another text may have been asked for since.
        if let Some(Dialog::Translation(open)) = &mut self.dialog
            && open.original == text
            && open.title == title
            && open.way.as_ref().map(|way| (way.chat, way.message, way.to.as_str())) == of
        {
            open.result = Some(result);
            cx.notify();
        }
    }

    /// Asks Telegram to tell in short what a long message says.
    pub fn summarize(
        &mut self,
        message: i64,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        const TITLE: &str = "own_summary";
        let Some(chat) = self.selected else { return };
        let client = self.client();
        let result = client.is_none().then(|| Ok(t("own_the_summary_by_telegram").to_string()));
        let shown = Translation { title: t(TITLE), original: text.clone(), result, kept: self.is_kept(message), way: None };
        self.ask(Dialog::Translation(shown), window, cx);
        let Some(client) = client else { return };
        // The summary is in the language of the message otherwise.
        let language = if foreign(&text, &skipped(&self.layout)) { home() } else { "" };
        cx.spawn(async move |this, cx| {
            let answer = functions::summarize_message(chat, message, language.into(), client).await;
            let result = match answer {
                Ok(FormattedText::FormattedText(found)) => Ok(found.text),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    Err(say("own_could_not_summarize", &[("message", &error.message)]))
                }
            };
            let _ = this.update(cx, |this, cx| this.translated(t(TITLE), &text, None, result, cx));
        })
        .detach();
    }

    /// Shows the languages to choose from, or the text again.
    fn translate_choose(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Translation(Translation { way: Some(way), .. })) = &mut self.dialog else { return };
        cx.notify();
        if way.find.take().is_some() {
            return window.focus(&self.dialog_focus, cx);
        }
        let field = cx.new(|cx| TextInput::new(t("lng_country_ph"), cx));
        cx.subscribe(&field, |this, field, event, cx| {
            if let Some(Dialog::Translation(Translation { way: Some(Way { find: Some((_, query)), .. }), .. })) = &mut this.dialog
                && matches!(event, InputEvent::Changed)
            {
                *query = field.read(cx).text().to_string();
                cx.notify();
            }
        })
        .detach();
        window.focus(&field.focus_handle(cx), cx);
        way.find = Some((field, String::new()));
    }

    pub fn translation_box(&self, translation: &Translation) -> Div {
        let (text, color) = match &translation.result {
            None => (t("own_intro_wait"), "windowSubTextFg"),
            Some(Ok(text)) => (text.as_str(), "boxTextFg"),
            Some(Err(error)) => (error.as_str(), "attentionButtonFg"),
        };
        let way = translation.way.as_ref();
        let choosing = way.and_then(|way| Some((way, way.find.as_ref()?)));
        let from = way.and_then(|way| way.from.as_ref()).map(|from| {
            let words = format!("{}: {}", t("own_translate_original"), tongue::name(from));
            div().mb(px(4.)).text_color(c("windowSubTextFg")).font_weight(FontWeight::SEMIBOLD).child(words)
        });
        // The language it goes into, and another one instead
        let into = way.map(|way| {
            let view = way.view.clone();
            div()
                .id("translate-to")
                .mb(px(6.))
                .flex()
                .justify_between()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowActiveTextFg"))
                .hover(|s| s.opacity(0.8))
                .child(tongue::name(&way.to))
                .child(t("lng_settings_language"))
                .on_click(move |_: &ClickEvent, window, cx| {
                    let _ = view.update(cx, |this, cx| this.translate_choose(window, cx));
                })
        });
        let languages = choosing.map(|(way, (_, query))| {
            let found: Vec<_> = tongue::ALL.into_iter().filter(|code| tongue::found(query, code)).collect();
            let none = found.is_empty().then(|| {
                div().w_full().p(px(32.)).flex().justify_center().text_color(c("windowSubTextFg")).child(t("lng_languages_none"))
            });
            div().flex().flex_wrap().children(none).children(found.into_iter().map(|code| {
                let view = way.view.clone();
                div()
                    .id(code)
                    .w_1_2()
                    .px(px(8.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .truncate()
                    .cursor_pointer()
                    .text_color(c(if way.to == code { "windowActiveTextFg" } else { "windowFg" }))
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(tongue::name(code))
                    .on_click(move |_: &ClickEvent, _, cx| {
                        let _ = view.update(cx, |this, cx| this.translate_into(code, cx));
                    })
            }))
        });
        div()
            .children(from)
            .child(
                div()
                    .line_clamp(3)
                    .text_color(c("windowSubTextFg"))
                    .child(emoji::text(&translation.original)),
            )
            .child(div().my(px(12.)).h(px(1.)).bg(c("shadowFg")))
            .children(into)
            .children(choosing.map(|(_, (find, _))| div().mx(px(-24.)).child(search(find))))
            .child(crate::kit::scroll::scrolled(
                "translation-scroll",
                div()
                    .id("translation")
                    .mx(px(-24.))
                    .px(px(24.))
                    .max_h(px(300.))
                    .overflow_y_scroll()
                    .text_color(c(color))
                    .map(|el| match languages {
                        Some(languages) => el.child(languages),
                        None => el.child(emoji::text(text)),
                    }),
                |bar| bar.solid().edges(),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_other_languages_are_translated() {
        let foreign = |text, home: &str| foreign(text, &[home.to_string()]);
        assert!(foreign("How are you?", "ru"));
        assert!(foreign("Hello", "ru"));
        assert!(foreign("Як справи? Ходімо їсти", "ru"));
        assert!(!foreign("Как дела?", "ru"));
        assert!(!foreign("Привет", "ru"));
        assert!(!foreign("Поставил Rust 1.95, всё работает", "ru"));
        assert!(!foreign("👍 2026", "ru"));
        assert!(!foreign("How are you doing today, my friend?", "en"));
        assert!(!foreign("Hello", "en"));
        assert!(foreign("Привет", "en"));
    }

    #[test]
    fn languages_of_the_list_are_left_alone() {
        let skip = ["ru".to_string(), "uk".into()];
        assert!(!super::foreign("Як справи? Ходімо їсти", &skip) && !super::foreign("Привет", &skip));
        assert!(super::foreign("How are you doing today, my friend?", &skip));
        // A text is never translated into its own language.
        assert_eq!(into(Some("en"), "ru", &skip), "ru");
        assert_eq!(into(Some("ru"), "ru", &skip), "uk");
        assert_eq!(into(Some("ru"), "ru", &["ru".into()]), "en");
        assert_eq!(into(None, "de", &skip), "de");
        // Without the button nothing is offered.
        let mut layout = Layout::default();
        layout.no_translate = true;
        apply(&layout);
        assert!(!is_foreign("How are you doing today, my friend?"));
        (layout.no_translate, layout.translate_skip) = (false, vec!["de".into()]);
        apply(&layout);
        assert!(is_foreign("How are you doing today, my friend?"));
        assert!(!is_foreign("Ich habe heute leider keine Zeit für dich"));
    }
}
