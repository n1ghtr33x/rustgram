//! A sticker to say hello with in an empty chat, and what Telegram itself has to say.

use crate::kit::lang::{say, t};
use crate::{
    business::Intro,
    kit::boxes::Dialog,
    kit::emoji,
    telegram::model::{Chat, ChatKind, StickerItem, demo_stickers, fit, list_date},
    telegram::td,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, Img, Stateful, div, img, prelude::*, px};
use tdlib_rs::{
    enums::{MessageContent, ReactionNotificationSource as Source, Stickers},
    functions, types,
};

const SIDE: f32 = 160.;

#[derive(Default)]
pub struct Greeting {
    asked: bool,
    stickers: Vec<StickerItem>,
    /// What companies say in an empty chat; nothing of their own for the others
    pages: std::collections::HashMap<i64, Intro>,
}

impl Greeting {
    /// Every chat keeps its own sticker.
    pub fn of(&self, chat: i64) -> Option<&StickerItem> {
        let count = self.stickers.len() as i64;
        self.stickers.get(chat.checked_rem_euclid(count)? as usize)
    }
}

/// Whether there is nothing in the chat at all, and not just nothing loaded.
pub fn is_empty(chat: &Chat) -> bool {
    chat.kind == ChatKind::Private
        && chat.secret.is_none()
        && chat.last.is_none()
        && chat.messages.is_empty()
        && !chat.loading
}

pub fn source_name(source: &Source) -> &'static str {
    match source {
        Source::None => t("own_off"),
        Source::Contacts => t("own_from_contacts"),
        Source::All => t("lng_notification_reactions_from_all"),
    }
}

fn next(source: &Source) -> Source {
    match source {
        Source::None => Source::Contacts,
        Source::Contacts => Source::All,
        Source::All => Source::None,
    }
}

fn frozen_words(until: i32, link: &str) -> String {
    let mut text = String::from(t("own_telegram_has_frozen_this"));
    if until > 0 {
        text += &say("own_if_you_do_not", &[("value", &(list_date(until as i64)))]);
    }
    if !link.is_empty() {
        text += &say("own_appeal", &[("link", &link)]);
    }
    text
}

impl Rustgram {
    /// Gets the sticker for an empty chat that was just opened.
    pub fn want_greeting(&mut self, chat: i64, cx: &mut Context<Self>) {
        if !self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Private && chat.last.is_none()) {
            return;
        }
        self.want_start_page(chat, cx);
        if let Some(sticker) = self.greeting.of(chat).cloned() {
            return self.want_files(&[sticker.file, sticker.thumbnail], cx);
        }
        self.want_greeting_stickers(cx);
    }

    /// Asks for those of Telegram, once.
    pub fn want_greeting_stickers(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.greeting.asked, true) {
            return;
        }
        let Some(client) = self.client() else {
            self.greeting.stickers = demo_stickers();
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_greeting_stickers(client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(Stickers::Stickers(found)) => {
                    this.greeting.stickers = td::sticker_items(&found.stickers);
                    if let Some(open) = this.selected.filter(|_| !this.greeting.stickers.is_empty()) {
                        this.want_greeting(open, cx);
                    }
                    this.business_intro_files(cx);
                    cx.notify();
                }
                Err(error) => {
                    this.greeting.asked = false;
                    eprintln!("greeting: {} {}", error.code, error.message);
                }
            });
        })
        .detach();
    }

    fn want_start_page(&mut self, chat: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client().filter(|_| !self.greeting.pages.contains_key(&chat)) else {
            return;
        };
        let Some(user) = self.chat(chat).map(|chat| chat.peer) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(tdlib_rs::enums::UserFullInfo::UserFullInfo(full)) =
                functions::get_user_full_info(user, client).await
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| this.business_full_told(user, &full, cx));
        })
        .detach();
    }

    /// What a company shows in an empty chat with it
    pub fn greeting_told(&mut self, chat: i64, page: Intro, cx: &mut Context<Self>) {
        if let Some(sticker) = page.sticker.as_ref().filter(|_| self.selected == Some(chat)) {
            self.want_files(&[sticker.file, sticker.thumbnail], cx);
        }
        self.greeting.pages.insert(chat, page);
        cx.notify();
    }

    pub fn render_greeting(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let id = self.selected.filter(|_| self.thread.is_none() && self.can_write())?;
        let chat = self.chat(id).filter(|chat| chat.peer != self.me && is_empty(chat))?;
        if self.people.get(&chat.peer).is_some_and(|person| person.bot) {
            return None;
        }
        let usual = Intro::default();
        let page = self.greeting.pages.get(&id).unwrap_or(&usual);
        // The one of the company, or one of those of Telegram
        let sticker = page.sticker.as_ref().or(self.greeting.of(id));
        let picture = sticker.and_then(|item| self.greeting_picture(item, scale));
        let sent = sticker.cloned();
        let (title, words) = page.words();
        let plate = self.greeting_plate(title, words, picture).on_click(cx.listener(move |this, _, _, cx| {
            if let Some(sticker) = &sent {
                this.send_sticker(sticker, cx);
            }
        }));
        Some(div().absolute().inset_0().flex().items_center().justify_center().child(plate))
    }

    pub fn greeting_picture(&self, item: &StickerItem, scale: f32) -> Option<Img> {
        let (w, h) = fit(item.width, item.height, SIDE, SIDE);
        let moving = self.files.get(&item.file).filter(|_| item.animated);
        let frame = moving
            .and_then(|path| self.motions.of(crate::media::power::STICKERS_CHAT).show(item.file, path, (w * scale, h * scale)))
            .map(img);
        let still = || self.files.get(&item.thumbnail).map(|path| img(path.clone()));
        Some(frame.or_else(still)?.w(px(w)).h(px(h)))
    }

    /// AboutView::makeIntro
    pub fn greeting_plate(&self, title: &str, words: &str, picture: Option<Img>) -> Stateful<Div> {
        let line = |words: &str| (!words.is_empty()).then(|| div().text_center().child(emoji::text(words)));
        div()
            .id("greeting")
            .w(px(240.))
            .px(px(18.))
            .py(px(14.))
            .rounded(px(14.))
            .bg(crate::kit::backdrop::service_at(&self.room_wall()))
            .text_color(c("msgServiceFg"))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .cursor_pointer()
            .children(line(title).map(|el| el.font_weight(FontWeight::SEMIBOLD)))
            .children(line(words))
            .child(div().size(px(SIDE)).flex().items_center().justify_center().children(picture))
    }

    /// Shows a box unless something else is open.
    fn tell(&mut self, text: String, cx: &mut Context<Self>) {
        if self.dialog.is_some() {
            return self.notify_user(text, cx);
        }
        self.dialog = Some(Dialog::Notice(text));
        cx.notify();
    }

    pub fn on_service(&mut self, update: types::UpdateServiceNotification, cx: &mut Context<Self>) {
        if let MessageContent::MessageText(message) = update.content {
            self.tell(message.text.text, cx);
        }
    }

    pub fn on_freeze(&mut self, update: types::UpdateFreezeState, cx: &mut Context<Self>) {
        if update.is_frozen {
            self.tell(frozen_words(update.deletion_date, &update.appeal_link), cx);
        }
    }

    pub fn on_terms(&mut self, update: types::UpdateTermsOfService, cx: &mut Context<Self>) {
        if self.dialog.is_none() {
            let (id, terms) = (update.terms_of_service_id, update.terms_of_service);
            let what = crate::app::safety::What::Terms { id, text: terms.text.text, age: terms.min_user_age, agreed: false };
            self.dialog = Some(Dialog::Safety(Box::new(self.safety_new(what, Vec::new()))));
            cx.notify();
        }
    }

    pub fn accept_terms(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        self.attempt(t("own_could_not_accept_the"), cx, functions::accept_terms_of_service(id, client));
    }

    /// Whose reactions one hears about; `story` for those to stories.
    pub fn turn_reactions(&mut self, story: bool, cx: &mut Context<Self>) {
        let Some(now) = &mut self.reaction_alerts else { return };
        let old = now.clone();
        let source =
            if story { &mut now.story_reaction_source } else { &mut now.message_reaction_source };
        *source = next(source);
        let wanted = now.clone();
        cx.notify();
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let result = functions::set_reaction_notification_settings(wanted, client).await;
            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| {
                    this.reaction_alerts = Some(old);
                    this.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
                });
            }
        })
        .detach();
    }

    /// A chat that begins in the example.
    pub fn begin_demo_chat(&mut self, user: i64) -> Option<i64> {
        let person = self.people.get(&user)?;
        let mut chat = Chat::new(user, ChatKind::Private, person.name.clone());
        (chat.peer, chat.online, chat.status) = (user, person.online, person.status.clone());
        (chat.loaded, chat.complete) = (true, true);
        self.chats.push(chat);
        Some(user)
    }
}

pub fn demo_alerts() -> types::ReactionNotificationSettings {
    types::ReactionNotificationSettings {
        message_reaction_source: Source::Contacts,
        story_reaction_source: Source::None,
        sound_id: 0,
        show_preview: true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_really_empty_chats_are_greeted() {
        let mut chat = Chat::new(5, ChatKind::Private, "a");
        chat.loading = false;
        assert!(is_empty(&chat));
        chat.last = Some(Default::default());
        assert!(!is_empty(&chat));
        assert!(!is_empty(&Chat::new(5, ChatKind::Group, "a")));
    }

    #[test]
    fn a_chat_keeps_its_sticker() {
        let mut greeting = Greeting::default();
        assert!(greeting.of(5).is_none());
        greeting.stickers = demo_stickers();
        assert_eq!(greeting.of(7).unwrap().file, greeting.of(7).unwrap().file);
        assert!(greeting.of(-7).is_some());
    }

    #[test]
    fn sources_go_round() {
        let all = next(&next(&Source::None));
        assert_eq!(all, Source::All);
        assert_eq!(next(&all), Source::None);
    }
}
