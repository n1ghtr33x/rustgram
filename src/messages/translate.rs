//! Translating a message, or the selected part of it, into Russian. Telegram
//! does it; the answer is shown in a box as in Telegram Desktop.

use crate::{kit::boxes::Dialog, kit::emoji, kit::theme::c, ui::Rustgram};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{enums::FormattedText, functions, types};

const LANGUAGE: &str = "ru";

#[derive(Clone, Debug)]
pub struct Translation {
    pub title: &'static str,
    original: String,
    /// Nothing until Telegram has answered
    pub result: Option<Result<String, String>>,
    /// TranslateBox, hasCopyRestriction: the message is protected
    pub kept: bool,
}

/// Whether the text is worth translating: it is not written in Russian.
pub fn is_foreign(text: &str) -> bool {
    let letters = text.chars().filter(|letter| letter.is_alphabetic()).count();
    let russian = |letter: char| matches!(letter.to_ascii_lowercase(), 'а'..='я' | 'А'..='Я' | 'ё' | 'Ё');
    // Ukrainian, Belarusian and others share most of the alphabet.
    let other = |letter: char| "іїєґўјљњћђџІЇЄҐЎЈЉЊЋЂЏ".contains(letter);
    let own = text.chars().filter(|letter| russian(*letter)).count();
    letters > 1 && (own * 2 < letters || text.chars().any(other))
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
        let Some(chat) = self.selected else { return };
        let mut translation = Translation { title: "Перевод", original: text.clone(), result: None, kept: self.is_kept(message) };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            translation.result = Some(Ok("Здесь будет перевод от Telegram.".into()));
            self.ask(Dialog::Translation(translation), window, cx);
            return;
        };
        self.ask(Dialog::Translation(translation), window, cx);
        cx.spawn(async move |this, cx| {
            let answer = if part {
                let text = types::FormattedText { text: text.clone(), entities: Vec::new() };
                functions::translate_text(text, LANGUAGE.into(), client).await
            } else {
                functions::translate_message_text(chat, message, LANGUAGE.into(), client).await
            };
            let result = match answer {
                Ok(FormattedText::FormattedText(found)) => Ok(found.text),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    Err(format!("Не удалось перевести: {}", error.message))
                }
            };
            let _ = this.update(cx, |this, cx| this.translated("Перевод", &text, result, cx));
        })
        .detach();
    }

    fn translated(
        &mut self,
        title: &str,
        text: &str,
        result: Result<String, String>,
        cx: &mut Context<Self>,
    ) {
        // Another text may have been asked for since.
        if let Some(Dialog::Translation(open)) = &mut self.dialog
            && open.original == text
            && open.title == title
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
        const TITLE: &str = "Кратко";
        let Some(chat) = self.selected else { return };
        let client = self.client();
        let result = client.is_none().then(|| Ok("Здесь будет пересказ от Telegram.".to_string()));
        let shown = Translation { title: TITLE, original: text.clone(), result, kept: self.is_kept(message) };
        self.ask(Dialog::Translation(shown), window, cx);
        let Some(client) = client else { return };
        // The summary is in the language of the message otherwise.
        let language = if is_foreign(&text) { LANGUAGE } else { "" };
        cx.spawn(async move |this, cx| {
            let answer = functions::summarize_message(chat, message, language.into(), client).await;
            let result = match answer {
                Ok(FormattedText::FormattedText(found)) => Ok(found.text),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    Err(format!("Не удалось пересказать: {}", error.message))
                }
            };
            let _ = this.update(cx, |this, cx| this.translated(TITLE, &text, result, cx));
        })
        .detach();
    }

    pub fn translation_box(&self, translation: &Translation) -> Div {
        let (text, color) = match &translation.result {
            None => ("Подождите...", "windowSubTextFg"),
            Some(Ok(text)) => (text.as_str(), "boxTextFg"),
            Some(Err(error)) => (error.as_str(), "attentionButtonFg"),
        };
        div()
            .child(
                div()
                    .line_clamp(3)
                    .text_color(c("windowSubTextFg"))
                    .child(emoji::text(&translation.original)),
            )
            .child(div().my(px(12.)).h(px(1.)).bg(c("shadowFg")))
            .child(crate::kit::scroll::scrolled(
                "translation-scroll",
                div()
                    .id("translation")
                    .mx(px(-24.))
                    .px(px(24.))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .text_color(c(color))
                    .child(emoji::text(text)),
                |bar| bar.solid().edges(),
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_other_languages_are_translated() {
        assert!(is_foreign("How are you?"));
        assert!(is_foreign("Як справи? Ходімо їсти"));
        assert!(!is_foreign("Как дела?"));
        assert!(!is_foreign("Поставил Rust 1.95, всё работает"));
        assert!(!is_foreign("👍 2026"));
    }
}