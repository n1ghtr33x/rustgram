//! What somebody sees who opens an empty chat with the company: a title, a
//! text and a sticker. settings_chat_intro.cpp and AboutView of
//! history_view_about_view.cpp

use super::{Draft, Form, pick, stickers::For};
use crate::{
    kit::{field::field, lang::{say, t}, theme::c},
    messages::reactions::pixels,
    settings::window::{gap, note, plain_row},
    telegram::{model::StickerItem, td::sticker_items},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, div, prelude::*, px};
use tdlib_rs::{enums::InputFile, types};

/// ChatIntro
#[derive(Clone, Debug, Default)]
pub struct Intro {
    pub title: String,
    pub message: String,
    /// Without one everybody sees another one of those of Telegram.
    pub sticker: Option<StickerItem>,
}

impl Intro {
    pub fn read(from: Option<&types::BusinessStartPage>) -> Self {
        let Some(from) = from else { return Self::default() };
        let sticker = from.sticker.as_ref().and_then(|sticker| sticker_items(std::slice::from_ref(sticker)).pop());
        Self { title: from.title.clone(), message: from.message.clone(), sticker }
    }

    /// What is chosen here on top of what was changed on another device since `first`
    pub fn joined(&self, first: &Self, other: &Self) -> Self {
        let file = |intro: &Self| intro.sticker.as_ref().map(|sticker| sticker.file);
        Self {
            title: pick(&self.title, &first.title, &other.title),
            message: pick(&self.message, &first.message, &other.message),
            sticker: if file(self) == file(first) { other } else { self }.sticker.clone(),
        }
    }

    fn is_usual(&self) -> bool {
        self.title.trim().is_empty() && self.message.trim().is_empty() && self.sticker.is_none()
    }

    /// Nothing at all brings the usual words back.
    pub fn wire(&self) -> Option<types::InputBusinessStartPage> {
        let file = |sticker: &StickerItem| InputFile::Id(types::InputFileId { id: sticker.file });
        (!self.is_usual()).then(|| types::InputBusinessStartPage {
            title: self.title.trim().into(),
            message: self.message.trim().into(),
            sticker: self.sticker.as_ref().map(file),
        })
    }

    /// The words as they are seen: the usual ones only when there are none at all
    pub fn words(&self) -> (&str, &str) {
        match self.title.is_empty() && self.message.is_empty() {
            true => (t("lng_chat_intro_default_title"), t("lng_chat_intro_default_message")),
            false => (&self.title, &self.message),
        }
    }

    /// The longest title and the longest text are `most`.
    pub fn wrong(&self, most: (i64, i64)) -> Option<String> {
        let long = |text: &str, most: i64| text.trim().chars().count() as i64 > most;
        match () {
            () if long(&self.title, most.0) => Some(say("own_business_too_long", &[("count", &most.0)])),
            () if long(&self.message, most.1) => Some(say("own_business_too_long", &[("count", &most.1)])),
            () => None,
        }
    }
}

impl Rustgram {
    /// How long the title and the text may be
    pub fn business_intro_most(&self) -> (i64, i64) {
        let most = |option: &str, usual| self.business_most(option, usual);
        (most("business_start_page_title_length_max", 32), most("business_start_page_message_length_max", 70))
    }

    pub fn business_intro_page(&self, draft: &Draft, intro: &Intro, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let [title, message] = draft.fields.as_slice() else { return Vec::new() };
        let scale = pixels();
        let (head, words) = intro.words();
        let shown = intro.sticker.as_ref().or(self.greeting.of(self.me));
        let picture = shown.and_then(|item| self.greeting_picture(item, scale));
        let preview = div()
            .relative()
            .w_full()
            .flex()
            .justify_center()
            .py(px(18.))
            .child(self.business_wall())
            .child(
                self.greeting_plate(head, words, picture)
                    .relative()
                    .cursor_default()
                    .bg(crate::kit::backdrop::service_at(&self.business_wall_place())),
            );
        let (long, longer) = self.business_intro_most();
        let wrong = |text: &str, most: i64| text.trim().chars().count() as i64 > most;
        let small = intro.sticker.as_ref().and_then(|item| {
            crate::stickers::custom::thing_picture(item, 28., scale, &self.files, &self.motions)
        });
        let random = intro.sticker.is_none();
        let sticker = plain_row("business-intro-sticker")
            .child(t("lng_chat_intro_choose_sticker"))
            .child(match small {
                Some(picture) => div().size(px(28.)).flex().items_center().justify_center().child(picture),
                None if random => div().text_color(c("windowActiveTextFg")).child(t("lng_chat_intro_random_sticker")),
                None => div(),
            })
            .on_click(cx.listener(|this, _, window, cx| this.business_ask_sticker(For::Intro, window, cx)));
        let mut rows = vec![
            preview.into_any_element(),
            div().px(px(20.)).pt(px(14.)).child(field(title).wrong(wrong(&intro.title, long))).into_any_element(),
            div().px(px(20.)).py(px(10.)).child(field(message).wrong(wrong(&intro.message, longer))).into_any_element(),
            sticker.into_any_element(),
        ];
        if !random {
            rows.push(
                plain_row("business-intro-random")
                    .child(t("own_business_random_sticker"))
                    .on_click(cx.listener(|this, _, _, cx| this.business_intro_sticker(None, cx)))
                    .into_any_element(),
            );
        }
        rows.push(note(t("lng_chat_intro_about")).pt(px(8.)).into_any_element());
        if !intro.is_usual() {
            rows.push(gap().into_any_element());
            rows.push(
                plain_row("business-intro-reset")
                    .text_color(c("attentionButtonFg"))
                    .child(t("lng_chat_intro_reset"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.business_intro_sticker(None, cx);
                        this.business_field(0, "", cx);
                        this.business_field(1, "", cx);
                    }))
                    .into_any_element(),
            );
        }
        rows
    }

    pub fn business_intro_sticker(&mut self, sticker: Option<StickerItem>, cx: &mut Context<Self>) {
        self.business_edit(cx, |form| {
            if let Form::Intro(intro) = form {
                intro.sticker = sticker;
            }
        });
        self.business_intro_files(cx);
    }

    /// The sticker that the preview shows
    pub fn business_intro_files(&mut self, cx: &mut Context<Self>) {
        let Some(Draft { now: Form::Intro(intro), .. }) = &self.business.draft else { return };
        let shown = intro.sticker.as_ref().or(self.greeting.of(self.me));
        if let Some(files) = shown.map(|item| [item.file, item.thumbnail]) {
            self.want_files(&files, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::demo_stickers;

    #[test]
    fn nothing_at_all_is_the_usual_page() {
        let mut intro = Intro { title: " ".into(), ..Intro::default() };
        assert!(intro.wire().is_none());
        assert_eq!(Intro::default().words().0, t("lng_chat_intro_default_title"));
        intro.sticker = demo_stickers().pop();
        let sent = intro.wire().unwrap();
        assert!(sent.title.is_empty() && sent.sticker.is_some());
        // One line alone stays alone: the usual ones are not put beside it.
        let intro = Intro { message: "one".into(), ..Intro::default() };
        assert_eq!(intro.words(), ("", "one"));
    }

    #[test]
    fn long_words_are_not_sent() {
        let intro = Intro { title: "я".repeat(32), message: "я".repeat(70), sticker: None };
        assert_eq!(intro.wrong((32, 70)), None);
        assert!(intro.wrong((31, 70)).is_some() && intro.wrong((32, 69)).is_some());
    }
}
