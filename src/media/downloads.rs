//! The list of files the user has downloaded, and the chats whose notifications
//! differ from the rest.

use crate::{
    kit::emoji,
    kit::icons::icon,
    telegram::model::{self, Card, CardKind, MediaKind, Message},
    media::playback::Action,
    settings::window::{Page, Settings, danger, gap, note},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{AnyElement, Context, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{enums, functions};

/// A file in the list of downloads
#[derive(Clone, Debug, PartialEq)]
pub struct Loaded {
    pub file: i32,
    chat: i64,
    message: i64,
    name: String,
    size: i64,
    date: i64,
    paused: bool,
}

/// The file of a message that belongs in the list: its number, name and size.
/// Voices, round videos and GIFs are loaded on their own, so they do not.
fn listed(message: &Message) -> Option<(i32, String, i64)> {
    if message.vanishes {
        return None;
    }
    if let Some(Card { file, size, kind }) = &message.card {
        return match kind {
            CardKind::Document { name } | CardKind::Song { name, .. } => {
                Some((*file, name.clone(), *size))
            }
            _ => None,
        };
    }
    let media = message.media.as_ref().filter(|media| media.kind == MediaKind::Video)?;
    Some((media.clip?.file, media.label.clone(), 0))
}

impl Rustgram {
    /// Downloads a file the user clicked, and puts it in the list if it belongs there.
    pub fn download_listed(
        &mut self,
        chat: i64,
        message: i64,
        file: i32,
        play: bool,
        cx: &mut Context<Self>,
    ) {
        let mut messages = self.chat(chat).into_iter().flat_map(|chat| &chat.messages);
        let found = messages.find(|m| m.id == message);
        let lists = found.and_then(listed).is_some_and(|(id, ..)| id == file);
        let client = self.td.as_ref().map(|td| td.client);
        self.download_and(file, play.then_some((chat, message)), cx);
        if let Some(client) = client.filter(|_| lists) {
            cx.spawn(async move |_, _| {
                let added = functions::add_file_to_downloads(file, chat, message, 1, client).await;
                if let Err(error) = added {
                    eprintln!("downloads: {} {}", error.code, error.message);
                }
            })
            .detach();
        }
    }

    pub fn open_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(window, cx);
        self.turn_to(Page::Downloads, window, cx);
    }

    pub fn load_downloads(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let of = |chat: &model::Chat| {
                let id = chat.id;
                let loaded = move |m: &Message| {
                    let (file, name, size) = listed(m)?;
                    Some(Loaded { file, chat: id, message: m.id, name, size, date: m.date, paused: false })
                };
                chat.messages.iter().filter_map(loaded).collect::<Vec<_>>()
            };
            let mut found: Vec<Loaded> = self.chats.iter().flat_map(of).collect();
            found.sort_by_key(|loaded| -loaded.date);
            self.change_settings(|settings| settings.downloads = Some(found), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let answer =
                functions::search_file_downloads(String::new(), false, false, String::new(), 100, client);
            let found = match answer.await {
                Ok(enums::FoundFileDownloads::FoundFileDownloads(found)) => found.files,
                Err(error) => {
                    eprintln!("downloads: {} {}", error.code, error.message);
                    Vec::new()
                }
            };
            let mut files = Vec::new();
            for one in &found {
                if let Ok(enums::File::File(file)) = functions::get_file(one.file_id, client).await {
                    files.push(file);
                }
            }
            let _ = this.update(cx, |this, cx| {
                let mut list = Vec::new();
                for one in found {
                    let message = crate::telegram::td::convert(&one.message, &this.chats, &this.people);
                    let file = files.iter().find(|file| file.id == one.file_id);
                    let size = file.map_or(0, |file| file.size.max(file.expected_size));
                    let name = listed(&message).map(|(_, name, _)| name);
                    list.push(Loaded {
                        file: one.file_id,
                        chat: one.message.chat_id,
                        message: one.message.id,
                        name: name.unwrap_or_else(|| message.preview()),
                        size,
                        date: one.add_date as i64,
                        paused: one.is_paused,
                    });
                }
                for file in files.iter().filter(|file| file.local.is_downloading_completed) {
                    this.fetch(file, cx);
                }
                this.change_settings(|settings| settings.downloads = Some(list), cx);
            });
        })
        .detach();
    }

    fn hold_download(&mut self, file: i32, hold: bool, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let request = functions::toggle_download_is_paused(file, hold, client);
        self.attempt("Не удалось изменить загрузку", cx, request);
    }

    /// The list has changed while it may be on the screen.
    pub fn downloads_changed(&mut self, cx: &mut Context<Self>) {
        if self.settings.as_ref().is_some_and(|settings| settings.page() == Page::Downloads) {
            self.load_downloads(cx);
        }
    }

    /// Takes a file off the list, or all of them. What has been downloaded stays.
    fn forget_downloads(&mut self, file: Option<i32>, cx: &mut Context<Self>) {
        self.change_settings(
            |settings| {
                if let Some(list) = &mut settings.downloads {
                    list.retain(|loaded| file.is_some_and(|file| loaded.file != file));
                }
            },
            cx,
        );
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let failure = "Не удалось убрать из списка";
        match file {
            Some(file) => {
                let request = functions::remove_file_from_downloads(file, false, client);
                self.attempt(failure, cx, request);
            }
            None => {
                let request = functions::remove_all_files_from_downloads(false, false, false, client);
                self.attempt(failure, cx, request);
            }
        }
    }

    pub fn downloads_page(
        &self,
        settings: &Settings,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let empty = |text| vec![note(text).pt(px(14.)).into_any_element()];
        let Some(list) = &settings.downloads else { return empty("Загружаем...") };
        if list.is_empty() {
            return empty("Здесь появятся видео, музыка и файлы, которые вы скачаете из чатов.");
        }
        let mut body = Vec::new();
        let missing = || list.iter().filter(|loaded| !self.files.contains_key(&loaded.file));
        let going = missing().any(|loaded| self.progress.contains_key(&loaded.file));
        if going || missing().any(|loaded| loaded.paused) {
            let label = if going { "Приостановить все загрузки" } else { "Продолжить все загрузки" };
            body.push(
                crate::settings::window::row("hold-all", label, String::new())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let Some(client) = this.td.as_ref().map(|td| td.client) else { return };
                        let request = functions::toggle_all_downloads_are_paused(going, client);
                        this.attempt("Не удалось изменить загрузки", cx, request);
                    }))
                    .into_any_element(),
            );
        }
        for (i, loaded) in list.iter().enumerate() {
            let Loaded { file, chat, message, paused, .. } = *loaded;
            let transfer = self.progress.get(&file);
            let (picture, about) = match (transfer, self.files.contains_key(&file)) {
                (Some((done, total)), _) => ("history_file_cancel", model::transferred(*done, *total)),
                (None, false) if paused => ("history_file_download", "На паузе".to_string()),
                (None, true) => ("history_file_document", "На компьютере".to_string()),
                (None, false) => ("history_file_download", "Не загружен".to_string()),
            };
            let mut about = vec![about];
            if transfer.is_none() && loaded.size > 0 {
                about.insert(0, model::file_size(loaded.size));
            }
            about.push(self.chat_name(chat));
            let line = || div().truncate();
            body.push(
                div()
                    .flex_none()
                    .px(px(22.))
                    .py(px(6.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        div()
                            .id(("load-again", i))
                            .flex_none()
                            .size(px(44.))
                            .rounded_full()
                            .bg(c("msgFileInBg"))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .child(icon(picture, c("historyFileInIconFg"), scale))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if paused && !this.files.contains_key(&file) {
                                    this.hold_download(file, false, cx);
                                } else {
                                    this.press(chat, message, file, Action::Reveal, cx)
                                }
                            })),
                    )
                    .child(
                        div()
                            .id(("load-show", i))
                            .flex_1()
                            .min_w_0()
                            .cursor_pointer()
                            .child(
                                line()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&loaded.name)),
                            )
                            .child(
                                line()
                                    .text_color(c("windowSubTextFg"))
                                    .child(emoji::text(&about.join(" · "))),
                            )
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.close_settings(window, cx);
                                this.section_forward();
                                this.show_message(chat, message, window, cx);
                            })),
                    )
                    .children(transfer.map(|_| {
                        div()
                            .id(("load-hold", i))
                            .flex_none()
                            .size(px(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(c("windowBgOver")))
                            .child(icon("history_file_pause", c("menuIconFg"), scale))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.hold_download(file, true, cx)
                            }))
                    }))
                    .child(
                        div()
                            .id(("load-forget", i))
                            .flex_none()
                            .size(px(32.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .hover(|s| s.bg(c("windowBgOver")))
                            .child(icon("box_button_close", c("menuIconFg"), scale))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.forget_downloads(Some(file), cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        body.push(gap().into_any_element());
        body.push(
            danger("forget-downloads", "Очистить список")
                .on_click(cx.listener(|this, _, _, cx| this.forget_downloads(None, cx)))
                .into_any_element(),
        );
        body.push(note("Сами файлы останутся на компьютере и в чатах.").into_any_element());
        body
    }

    // Notifications of single chats

    pub fn load_apart(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let muted = self.chats.iter().filter(|chat| chat.muted).map(|chat| chat.id).collect();
            self.change_settings(|settings| settings.apart = Some(muted), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let found =
                functions::get_chat_notification_settings_exceptions(None, false, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(enums::Chats::Chats(found)) => {
                    this.change_settings(|settings| settings.apart = Some(found.chat_ids), cx)
                }
                Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
            });
        })
        .detach();
    }

    /// The chat follows the settings of its kind again.
    fn follow_scope(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(td) = &self.td {
            let Some(mut settings) = td.notify.get(&id).cloned() else { return };
            settings.use_default_mute_for = true;
            let request = functions::set_chat_notification_settings(id, settings, td.client);
            self.attempt("Не удалось изменить уведомления", cx, request);
        } else if let Some(chat) = self.chat_mut(id) {
            chat.muted = false;
        }
        self.change_settings(
            |settings| {
                if let Some(apart) = &mut settings.apart {
                    apart.retain(|other| *other != id);
                }
            },
            cx,
        );
    }

    /// Every chat follows the usual settings again, and those are on.
    pub fn reset_notifications(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.chats.iter_mut().for_each(|chat| chat.muted = false);
            self.change_settings(|settings| settings.apart = Some(Vec::new()), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = functions::reset_all_notification_settings(client).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = done {
                    this.notify_user(format!("Не удалось сбросить: {}", error.message), cx);
                }
                this.load_apart(cx);
            });
        })
        .detach();
    }

    pub fn apart_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let empty = |text| vec![note(text).pt(px(14.)).into_any_element()];
        let Some(apart) = &settings.apart else { return empty("Загружаем...") };
        let chats: Vec<_> = apart.iter().filter_map(|id| self.chat(*id)).collect();
        if chats.is_empty() {
            return empty(
                "У всех чатов обычные настройки. Чтобы изменить их для одного чата, нажмите на него \
                 правой кнопкой в списке.",
            );
        }
        let mut body = Vec::new();
        for chat in chats {
            let id = chat.id;
            let about = if chat.muted { "Уведомления выключены" } else { "Уведомления включены" };
            body.push(
                div()
                    .flex_none()
                    .h(px(56.))
                    .px(px(22.))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(avatar(chat.peer, &chat.title, chat.photo.as_ref(), 40.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&chat.title)),
                            )
                            .child(
                                div().truncate().text_color(c("windowSubTextFg")).child(about),
                            ),
                    )
                    .child(
                        div()
                            .id(("follow-scope", id as u64))
                            .flex_none()
                            .cursor_pointer()
                            .text_color(c("windowActiveTextFg"))
                            .child("Сбросить")
                            .on_click(cx.listener(move |this, _, _, cx| this.follow_scope(id, cx))),
                    )
                    .into_any_element(),
            );
        }
        body.push(gap().into_any_element());
        body.push(
            danger("reset-notifications", "Сбросить все настройки уведомлений")
                .on_click(cx.listener(|this, _, window, cx| {
                    this.ask(crate::kit::boxes::Dialog::ResetNotifications, window, cx)
                }))
                .into_any_element(),
        );
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_the_user_asks_for_is_listed() {
        let card = |kind| Message { card: Some(Card { file: 7, size: 9, kind }), ..Message::default() };
        let document = card(CardKind::Document { name: "a.pdf".into() });
        assert_eq!(listed(&document), Some((7, "a.pdf".into(), 9)));
        assert_eq!(listed(&Message { vanishes: true, ..document }), None);
        let contact = CardKind::Contact { user: 1, name: String::new(), phone: String::new() };
        assert_eq!(listed(&card(contact)), None);
        let film = |kind| {
            let mut media = model::demo_media(kind);
            media.clip = Some(model::Clip { file: 5, seconds: 3 });
            listed(&Message { media: Some(media), ..Message::default() }).map(|(file, ..)| file)
        };
        assert_eq!(film(MediaKind::Video), Some(5));
        assert_eq!(film(MediaKind::Circle), None);
        assert_eq!(film(MediaKind::Photo), None);
    }
}
