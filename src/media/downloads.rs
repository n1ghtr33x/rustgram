//! The list of files the user has downloaded, and the chats whose notifications
//! differ from the rest.

use crate::kit::lang::say;
use crate::{
    kit::emoji,
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::lang::t,
    media::autoplay,
    media::boxes::About,
    media::save::{self, Target},
    telegram::model::{self, Card, CardKind, MediaKind, Message},
    media::download_bar::{self, Going},
    media::playback::Action,
    settings::window::{Page, Settings, danger, gap, note},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{AnyElement, ClickEvent, Context, Entity, EntityId, FontWeight, Window, canvas, div, prelude::*, px};
use std::{cell::RefCell, collections::{HashMap, HashSet}};
use tdlib_rs::{enums, functions, types};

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

/// The file of a message if it belongs in the list. Voices, round videos and
/// GIFs are loaded on their own, so they do not.
fn listed(message: &Message) -> Option<Going> {
    if message.vanishes {
        return None;
    }
    let going = |file, name: &str, size, thumb| Going { file, message: message.id, name: name.into(), size, thumb, ..Going::default() };
    if let Some(Card { file, size, kind }) = &message.card {
        return match kind {
            CardKind::Document { name, .. } => Some(going(*file, name, *size, 0)),
            CardKind::Song { name, cover, .. } => Some(going(*file, name, *size, cover.unwrap_or(0))),
            _ => None,
        };
    }
    // FormatDownloadsName: a film is called «Video» whatever its file is called.
    let media = message.media.as_ref().filter(|media| media.kind == MediaKind::Video)?;
    Some(going(media.clip?.file, &media.label, 0, media.file))
}

/// How many files are asked for at once
const PAGE: usize = 100;

/// What the page of downloads looks for
#[derive(Default)]
struct Found {
    field: Option<Entity<TextInput>>,
    query: String,
    /// Where the next files begin; empty when there are none
    next: String,
    loading: bool,
    /// The number of the last request: older answers are of no use.
    asked: u64,
}

thread_local! {
    static FOUND: RefCell<HashMap<EntityId, Found>> = RefCell::default();
}

/// What an account looks for on its page
fn found<R>(account: EntityId, with: impl FnOnce(&mut Found) -> R) -> R {
    FOUND.with_borrow_mut(|found| with(found.entry(account).or_default()))
}

/// What TDLib knows about files
async fn files_of(ids: impl Iterator<Item = i32>, client: i32) -> Vec<types::File> {
    let mut files = Vec::new();
    for id in ids {
        if let Ok(enums::File::File(file)) = functions::get_file(id, client).await {
            files.push(file);
        }
    }
    files
}

/// All that the list of TDLib has, or only what is on its way or held in it
async fn all_listed(active: bool, client: i32) -> Option<Vec<types::FileDownload>> {
    let (mut list, mut from) = (Vec::new(), String::new());
    loop {
        let page = functions::search_file_downloads(String::new(), active, false, from, PAGE as i32, client).await;
        let page = page.map_err(|error| eprintln!("downloads: {} {}", error.code, error.message)).ok()?;
        let enums::FoundFileDownloads::FoundFileDownloads(page) = page;
        let last = page.next_offset.is_empty() || page.files.is_empty();
        list.extend(page.files);
        from = page.next_offset;
        if last {
            return Some(list);
        }
    }
}

/// The list with what has been found: instead of the old one, or with `more`
/// after it. A file that has moved meanwhile is not there twice.
fn joined(old: Option<Vec<Loaded>>, new: Vec<Loaded>, more: bool) -> Vec<Loaded> {
    let mut list = old.filter(|_| more).unwrap_or_default();
    let known: HashSet<i32> = list.iter().map(|loaded| loaded.file).collect();
    list.extend(new.into_iter().filter(|loaded| !known.contains(&loaded.file)));
    list
}

impl Rustgram {
    /// What is known about a file that is about to be downloaded
    fn going(&self, chat: i64, message: i64, file: i32, cx: &Context<Self>) -> Option<Going> {
        let found = self.found_message(chat, message).and_then(listed).filter(|one| one.file == file);
        // The list has files of chats that have not been opened too.
        let found = found.or_else(|| {
            let list = self.settings.as_ref()?.downloads.as_ref()?;
            let one = list.iter().find(|one| one.file == file)?;
            Some(Going { file, name: one.name.clone(), size: one.size, ..Going::default() })
        })?;
        let size = if found.size > 0 { found.size } else { autoplay::size(cx.entity_id(), file) };
        Some(Going { chat, message, size, ..found })
    }

    /// Downloads a file the user clicked, and puts it in the list if it belongs
    /// there. With `downloads_ask` its place is chosen first, unless the file is
    /// known to go `to` some place.
    pub fn download_listed(
        &mut self,
        (chat, message): (i64, i64),
        file: i32,
        to: Option<Target>,
        cx: &mut Context<Self>,
    ) {
        if save::asks() && to.is_none() {
            return self.download_as((chat, message), file, cx);
        }
        let Some(going) = self.going(chat, message, file, cx) else { return self.download(file, cx) };
        self.begin_download(Going { to, ..going }, cx);
    }

    /// Asks where a file is to go, and downloads it there (Mode::ToNewFile).
    pub fn download_as(&mut self, (chat, message): (i64, i64), file: i32, cx: &mut Context<Self>) {
        let Some(going) = self.going(chat, message, file, cx) else { return self.download(file, cx) };
        let (Some(client), Some(folder)) = (self.client(), save::downloads()) else {
            return self.begin_download(going, cx);
        };
        cx.spawn(async move |this, cx| {
            // The name comes from somebody else: TDLib makes one of it that is safe.
            let place = folder.to_string_lossy().into_owned();
            let name = functions::get_suggested_file_name(file, place, client).await;
            let name = name.ok().map(|enums::Text::Text(name)| name.text);
            let Ok(answer) = this.update(cx, |_, cx| cx.prompt_for_new_path(&folder, name.as_deref())) else { return };
            // Without an answer the user has changed their mind.
            let Ok(Ok(Some(to))) = answer.await else { return };
            // Windows has asked whether a file that is there may go. One that
            // comes there later is not the one that was meant.
            let there = to.exists();
            let to = Some(Target::File(to, there));
            let _ = this.update(cx, |this, cx| this.begin_download(Going { to, ..going }, cx));
        })
        .detach();
    }

    fn begin_download(&mut self, going: Going, cx: &mut Context<Self>) {
        let Going { file, chat, message, thumb, .. } = going;
        download_bar::add(cx.entity_id(), going);
        self.want_files(&[thumb], cx);
        self.download_to_list(file, (chat, message), cx);
        cx.notify();
    }

    /// The list of TDLib goes on by itself after a restart: what comes from it
    /// is waited for, so that it goes where the downloads are kept.
    pub fn follow_downloads(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let Some(active) = all_listed(true, client).await else { return };
            let left = this.update(cx, |this, cx| {
                let going = active.iter().filter_map(|one| {
                    let message = crate::telegram::td::convert(&one.message, &this.chats, &this.people);
                    let going = listed(&message).filter(|going| going.file == one.file_id)?;
                    let size = autoplay::size(cx.entity_id(), one.file_id).max(going.size);
                    Some((Going { chat: one.message.chat_id, size, ..going }, one.is_paused))
                });
                let going: Vec<(Going, bool)> = going.collect();
                let thumbs: Vec<i32> = going.iter().filter(|(_, held)| !held).map(|(one, _)| one.thumb).collect();
                this.want_files(&thumbs, cx);
                cx.notify();
                download_bar::follow(cx.entity_id(), going)
            });
            // They have come, or are not wanted any longer.
            for file in files_of(left.unwrap_or_default().into_iter(), client).await {
                let _ = this.update(cx, |this, cx| {
                    if !this.have(&file, cx) {
                        this.bar_drop(file.id, cx);
                    }
                });
            }
        })
        .detach();
    }

    pub fn open_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.open_settings(window, cx);
        self.turn_to(Page::Downloads, window, cx);
    }

    /// The page has been opened: the list from its beginning, all of it.
    pub fn load_downloads(&mut self, cx: &mut Context<Self>) {
        self.forget_media_box();
        let field = cx.new(|cx| TextInput::new(t("lng_dlg_filter"), cx));
        cx.subscribe(&field, |this, field, event, cx| {
            if matches!(event, InputEvent::Changed) {
                let query = field.read(cx).text().trim().to_string();
                if found(cx.entity_id(), |found| std::mem::replace(&mut found.query, query.clone()) != query) {
                    this.find_downloads(false, cx);
                }
            }
        })
        .detach();
        // The answers for the page that was open before are still old.
        found(cx.entity_id(), |found| *found = Found { field: Some(field), asked: found.asked, ..Found::default() });
        self.find_downloads(false, cx);
    }

    /// Asks for the files that the field of the page tells of: the first ones,
    /// or with `more` those after the ones that are shown.
    fn find_downloads(&mut self, more: bool, cx: &mut Context<Self>) {
        let shown = self.settings.as_ref().and_then(|settings| settings.downloads.as_ref()).map_or(0, Vec::len);
        let (query, from, asked) = found(cx.entity_id(), |found| {
            let from = if more { std::mem::take(&mut found.next) } else { String::new() };
            found.asked += 1;
            found.loading = true;
            (found.query.clone(), from, found.asked)
        });
        let Some(client) = self.client() else {
            found(cx.entity_id(), |found| found.loading = false);
            let of = |chat: &model::Chat| {
                let id = chat.id;
                let loaded = move |m: &Message| {
                    let Going { file, name, size, .. } = listed(m)?;
                    Some(Loaded { file, chat: id, message: m.id, name, size, date: m.date, paused: false })
                };
                chat.messages.iter().filter_map(loaded).collect::<Vec<_>>()
            };
            let mut found: Vec<Loaded> = self.chats.iter().flat_map(of).collect();
            found.retain(|loaded| loaded.name.to_lowercase().contains(&query.to_lowercase()));
            found.sort_by_key(|loaded| -loaded.date);
            self.change_settings(|settings| settings.downloads = Some(found), cx);
            return;
        };
        // What has been shown already does not go when the list changes.
        let count = if more { PAGE } else { shown.clamp(PAGE, 10 * PAGE) };
        cx.spawn(async move |this, cx| {
            let answer = functions::search_file_downloads(query, false, false, from, count as i32, client).await;
            let (found, next) = match answer {
                Ok(enums::FoundFileDownloads::FoundFileDownloads(found)) => (found.files, found.next_offset),
                Err(error) => {
                    eprintln!("downloads: {} {}", error.code, error.message);
                    Default::default()
                }
            };
            let files = files_of(found.iter().map(|one| one.file_id), client).await;
            let _ = this.update(cx, |this, cx| {
                // Something else has been asked for meanwhile.
                let fresh = self::found(cx.entity_id(), |state| {
                    let fresh = state.asked == asked;
                    if fresh {
                        (state.next, state.loading) = (next, false);
                    }
                    fresh
                });
                if !fresh {
                    return;
                }
                let mut list = Vec::new();
                for one in found {
                    let message = crate::telegram::td::convert(&one.message, &this.chats, &this.people);
                    let file = files.iter().find(|file| file.id == one.file_id);
                    let size = file.map_or(0, |file| file.size.max(file.expected_size));
                    let name = listed(&message).map(|going| going.name);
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
                for file in &files {
                    if file.local.is_downloading_completed || save::copy_of(file).is_some() {
                        this.fetch(file, cx);
                    }
                }
                this.change_settings(|settings| settings.downloads = Some(joined(settings.downloads.take(), list, more)), cx);
            });
        })
        .detach();
    }

    fn hold_download(&mut self, file: i32, hold: bool, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let request = functions::toggle_download_is_paused(file, hold, client);
        self.attempt(t("own_could_not_change_the_download"), cx, request);
    }

    /// The list has changed, and it may be on the screen.
    pub fn downloads_changed(&mut self, cx: &mut Context<Self>) {
        self.follow_downloads(cx);
        if self.settings.as_ref().is_some_and(|settings| settings.page() == Page::Downloads) {
            self.find_downloads(false, cx);
        }
    }

    /// Deletes files from the disk, these or with `all` everything that the
    /// list has, and takes them off the list (DownloadManager::deleteFiles).
    /// What is still on its way is stopped.
    pub fn erase_downloads(&mut self, ids: Vec<i32>, all: bool, cx: &mut Context<Self>) {
        let going = if all { download_bar::waited(cx.entity_id()) } else { ids.clone() };
        going.into_iter().for_each(|id| self.stop_download(id, cx));
        self.change_settings(
            |settings| {
                if let Some(list) = &mut settings.downloads {
                    list.retain(|loaded| !all && !ids.contains(&loaded.file));
                }
            },
            cx,
        );
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let ids = match all {
                true => all_listed(false, client).await.into_iter().flatten().map(|one| one.file_id).collect(),
                false => ids,
            };
            let files = files_of(ids.into_iter(), client).await;
            // TDLib deletes its own files, and we the copies.
            for file in &files {
                if let Err(error) = functions::remove_file_from_downloads(file.id, true, client).await {
                    eprintln!("downloads: {} {}", error.code, error.message);
                }
            }
            let _ = this.update(cx, |this, cx| this.erase_copies(files, cx));
        })
        .detach();
    }

    /// Takes a file off the list, or all of them. What has been downloaded
    /// stays, and what is still on its way is stopped.
    fn forget_downloads(&mut self, file: Option<i32>, cx: &mut Context<Self>) {
        let going = file.map_or_else(|| download_bar::waited(cx.entity_id()), |file| vec![file]);
        going.into_iter().for_each(|id| self.stop_download(id, cx));
        self.change_settings(
            |settings| {
                if let Some(list) = &mut settings.downloads {
                    list.retain(|loaded| file.is_some_and(|file| loaded.file != file));
                }
            },
            cx,
        );
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let failure = t("own_could_not_remove_it");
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

    pub fn downloads_page(&self, settings: &Settings, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut body = self.downloads_body(settings, scale, cx);
        // Over the page, whatever it shows
        body.extend(self.media_box(cx));
        body
    }

    fn downloads_body(&self, settings: &Settings, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let empty = |text| vec![note(text).pt(px(14.)).into_any_element()];
        let Some(list) = &settings.downloads else { return empty(t("own_loading")) };
        let (field, query, next) =
            found(cx.entity_id(), |found| (found.field.clone(), found.query.clone(), !found.next.is_empty() && !found.loading));
        if list.is_empty() && query.is_empty() {
            return empty(t("own_videos_music_and_files"));
        }
        let mut body = Vec::new();
        body.extend(field.map(|field| {
            div()
                .flex_none()
                .px(px(22.))
                .py(px(10.))
                .flex()
                .items_center()
                .gap(px(12.))
                .child(icon("top_bar_search", c("menuIconFg"), scale))
                .child(div().flex_1().min_w_0().child(field))
                .into_any_element()
        }));
        if list.is_empty() {
            body.extend(empty(t("lng_media_file_empty_search")));
            return body;
        }
        let missing = || list.iter().filter(|loaded| !self.files.contains_key(&loaded.file));
        let going = missing().any(|loaded| self.progress.contains_key(&loaded.file));
        if going || missing().any(|loaded| loaded.paused) {
            let label = if going { t("own_pause_all_downloads") } else { t("own_resume_all_downloads") };
            body.push(
                crate::settings::window::row("hold-all", label, String::new())
                    .on_click(cx.listener(move |this, _, _, cx| {
                        let Some(client) = this.td.as_ref().map(|td| td.client) else { return };
                        let request = functions::toggle_all_downloads_are_paused(going, client);
                        this.attempt(t("own_could_not_change_the_downloads"), cx, request);
                    }))
                    .into_any_element(),
            );
        }
        for (i, loaded) in list.iter().enumerate() {
            let Loaded { file, chat, message, paused, .. } = *loaded;
            let (transfer, here) = (self.progress.get(&file), self.files.contains_key(&file));
            let (picture, about) = match (transfer, self.files.contains_key(&file)) {
                (Some((done, total)), _) => ("history_file_cancel", model::transferred(*done, *total)),
                (None, false) if paused => ("history_file_download", t("own_paused").to_string()),
                (None, true) => ("history_file_document", t("own_on_the_computer").to_string()),
                (None, false) => ("history_file_download", t("own_not_downloaded").to_string()),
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
                            .child(icon(if here { "menu_delete" } else { "box_button_close" }, c("menuIconFg"), scale))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                if here {
                                    this.open_media_box(About::Erase(vec![file], false), window, cx)
                                } else {
                                    this.forget_downloads(Some(file), cx)
                                }
                            })),
                    )
                    .into_any_element(),
            );
        }
        if next {
            // The next ones are asked for when the end of the list is seen.
            let view = cx.entity().downgrade();
            let end = canvas(
                move |bounds, window, cx| {
                    if window.content_mask().bounds.intersects(&bounds) {
                        cx.defer(move |cx| drop(view.update(cx, |this, cx| this.find_downloads(true, cx))));
                    }
                },
                |_, _, _, _| {},
            );
            body.push(div().flex_none().h(px(1.)).child(end.size_full()).into_any_element());
        }
        if !query.is_empty() {
            return body;
        }
        body.push(gap().into_any_element());
        body.push(
            crate::settings::window::row("forget-downloads", t("own_clear_the_list"), String::new())
                .on_click(cx.listener(|this, _, _, cx| this.forget_downloads(None, cx)))
                .into_any_element(),
        );
        body.push(note(t("own_the_files_themselves_will")).into_any_element());
        body.push(
            danger("erase-downloads", t("lng_context_delete_all_files"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_media_box(About::Erase(Vec::new(), true), window, cx)
                }))
                .into_any_element(),
        );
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
            self.attempt(t("own_could_not_change_the_notifications"), cx, request);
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
                    this.notify_user(say("own_could_not_reset", &[("message", &error.message)]), cx);
                }
                this.load_apart(cx);
            });
        })
        .detach();
    }

    pub fn apart_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let empty = |text| vec![note(text).pt(px(14.)).into_any_element()];
        let Some(apart) = &settings.apart else { return empty(t("own_loading")) };
        let chats: Vec<_> = apart.iter().filter_map(|id| self.chat(*id)).collect();
        if chats.is_empty() {
            return empty(
                t("own_all_chats_have_the"),
            );
        }
        let mut body = Vec::new();
        for chat in chats {
            let id = chat.id;
            let about = if chat.muted { t("own_notifications_are_off") } else { t("own_notifications_are_on") };
            body.push(
                div()
                    .id(("apart", id as u64))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        let at = event.position();
                        this.open_chat_menu(id, at, cx);
                        this.mute_open((id, None), at, cx);
                    }))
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
                            .child(t("lng_background_reset_default"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.follow_scope(id, cx)
                            })),
                    )
                    .into_any_element(),
            );
        }
        body.push(gap().into_any_element());
        body.push(
            danger("reset-notifications", t("own_reset_all_notification_settings"))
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
    fn the_next_files_come_after_the_shown_ones() {
        let list = |files: &[i32]| -> Vec<Loaded> {
            let of = |file| Loaded { file, chat: 1, message: 1, name: String::new(), size: 0, date: 0, paused: false };
            files.iter().map(|file| of(*file)).collect()
        };
        assert_eq!(joined(Some(list(&[1, 2])), list(&[2, 3]), true), list(&[1, 2, 3]));
        assert_eq!(joined(Some(list(&[1, 2])), list(&[2, 3]), false), list(&[2, 3]));
        assert_eq!(joined(None, list(&[4]), true), list(&[4]));
    }

    #[test]
    fn only_what_the_user_asks_for_is_listed() {
        let card = |kind| Message { card: Some(Card { file: 7, size: 9, kind }), ..Message::default() };
        let document = card(CardKind::Document { name: "a.pdf".into(), thumb: None });
        assert_eq!(listed(&document), Some(Going { file: 7, name: "a.pdf".into(), size: 9, ..Going::default() }));
        assert_eq!(listed(&Message { vanishes: true, ..document }), None);
        let contact = CardKind::Contact { user: 1, name: String::new(), phone: String::new() };
        assert_eq!(listed(&card(contact)), None);
        let film = |kind| {
            let mut media = model::demo_media(kind);
            media.clip = Some(model::Clip { file: 5, seconds: 3 });
            listed(&Message { media: Some(media), ..Message::default() }).map(|going| going.file)
        };
        assert_eq!(film(MediaKind::Video), Some(5));
        assert_eq!(film(MediaKind::Circle), None);
        assert_eq!(film(MediaKind::Photo), None);
    }
}
