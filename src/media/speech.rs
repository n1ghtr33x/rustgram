//! The words of a voice message or a round video. Telegram recognizes them;
//! without Premium it does so a few times a week.

use crate::kit::lang::{say, t};
use crate::{kit::boxes::Dialog, kit::emoji, kit::theme::c, ui::Rustgram};
use gpui::{Context, Div, Window, div, prelude::*, px};
use std::time::Duration;
use tdlib_rs::{
    enums::{self, MessageContent, SpeechRecognitionResult as Heard},
    functions,
};

/// How often to look whether the words are there, and how many times
const PAUSE: Duration = Duration::from_millis(700);
const TRIES: usize = 60;

#[derive(Clone, Debug)]
pub struct Speech {
    key: (i64, i64),
    pub result: Option<Result<String, String>>,
    /// The message is protected, so what it says is not copied
    pub kept: bool,
}

fn heard(content: &MessageContent) -> Option<Result<String, String>> {
    let found = match content {
        MessageContent::MessageVoiceNote(m) => m.voice_note.speech_recognition_result.as_ref(),
        MessageContent::MessageVideoNote(m) => m.video_note.speech_recognition_result.as_ref(),
        _ => None,
    };
    match found? {
        Heard::Text(found) if found.text.trim().is_empty() => Some(Err(t("own_no_words_can_be").into())),
        Heard::Text(found) => Some(Ok(found.text.clone())),
        Heard::Error(found) => Some(Err(explain(&found.error.message))),
        Heard::Pending(_) => None,
    }
}

fn explain(error: &str) -> String {
    match error {
        "MSG_VOICE_TOO_LONG" => t("own_the_message_is_too").into(),
        _ if error.contains("PREMIUM") => {
            t("own_the_free_transcriptions_are").into()
        }
        _ => say("own_could_not_transcribe", &[("error", &error)]),
    }
}

impl Rustgram {
    pub fn recognize(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let key = (chat, message);
        let Some(client) = self.client() else {
            let result = Some(Ok(t("own_the_words_of_the").into()));
            return self.ask(Dialog::Speech(Speech { key, result, kept: self.is_kept(message) }), window, cx);
        };
        self.ask(Dialog::Speech(Speech { key, result: None, kept: self.is_kept(message) }), window, cx);
        cx.spawn(async move |this, cx| {
            let look = async || match functions::get_message(chat, message, client).await {
                Ok(enums::Message::Message(found)) => heard(&found.content),
                Err(error) => Some(Err(explain(&error.message))),
            };
            // It may have been recognized before; an old mistake is tried again.
            let mut result = look().await.filter(Result::is_ok);
            if result.is_none() {
                match functions::recognize_speech(chat, message, client).await {
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        result = Some(Err(explain(&error.message)));
                    }
                    Ok(_) => {
                        for _ in 0..TRIES {
                            cx.background_executor().timer(PAUSE).await;
                            result = look().await;
                            if result.is_some() {
                                break;
                            }
                        }
                    }
                }
            }
            let result = result.unwrap_or_else(|| Err(t("own_telegram_does_not_answer").into()));
            let _ = this.update(cx, |this, cx| {
                if let Some(Dialog::Speech(open)) = &mut this.dialog
                    && open.key == key
                {
                    open.result = Some(result);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub fn speech_box(&self, speech: &Speech) -> Div {
        let (text, color) = match &speech.result {
            None => (t("own_listening"), "windowSubTextFg"),
            Some(Ok(text)) => (text.as_str(), "boxTextFg"),
            Some(Err(error)) => (error.as_str(), "attentionButtonFg"),
        };
        let words = div()
            .id("speech")
            .mx(px(-24.))
            .px(px(24.))
            .max_h(px(360.))
            .overflow_y_scroll()
            .text_color(c(color))
            .child(emoji::text(text));
        div().child(crate::kit::scroll::scrolled("speech-scroll", words, |bar| bar.solid().edges()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdlib_rs::types;

    #[test]
    fn words_are_taken_from_the_message() {
        let voice = |found| {
            let mut m = types::MessageVoiceNote::default();
            m.voice_note.speech_recognition_result = found;
            heard(&MessageContent::MessageVoiceNote(m))
        };
        let text = |text: &str| {
            Some(Heard::Text(types::SpeechRecognitionResultText { text: text.into() }))
        };
        assert_eq!(voice(None), None);
        assert_eq!(voice(text("Буду в семь")), Some(Ok("Буду в семь".into())));
        assert!(voice(text(" ")).is_some_and(|found| found.is_err()));
    }
}
