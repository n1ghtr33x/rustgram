//! Files: asking for them, their progress and what to do once they have come.

use super::*;
use crate::{media::download_bar, ui::Rustgram};
use gpui::{Context};
use std::rc::Rc;
use tdlib_rs::{
    enums::{
        File, StickerSet, StickerSets, StickerType, Stickers,
    },
    functions, types,
};

impl Rustgram {
    /// Loads recent stickers and the installed sets, once.
    pub fn load_stickers(&mut self, cx: &mut Context<Self>) {
        let Some(td) = &mut self.td else { return };
        if std::mem::replace(&mut td.stickers_asked, true) {
            return;
        }
        let client = td.client;
        cx.spawn(async move |this, cx| {
            if let Ok(Stickers::Stickers(kept)) = functions::get_favorite_stickers(client).await {
                let _ = this.update(cx, |this, cx| {
                    this.panel.add_stickers("Избранные".into(), &sticker_items(&kept.stickers));
                    cx.notify();
                });
            }
            if let Ok(Stickers::Stickers(recent)) =
                functions::get_recent_stickers(false, client).await
            {
                let _ = this.update(cx, |this, cx| {
                    this.panel.add_stickers("Недавние".into(), &sticker_items(&recent.stickers));
                    cx.notify();
                });
            }
            let sets = match functions::get_installed_sticker_sets(StickerType::Regular, client).await {
                Ok(StickerSets::StickerSets(sets)) => sets.sets,
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    // Try again the next time the panel opens.
                    let _ = this.update(cx, |this, _| {
                        this.panel.clear_stickers();
                        if let Some(td) = &mut this.td {
                            td.stickers_asked = false;
                        }
                    });
                    return;
                }
            };
            for info in sets {
                let Ok(StickerSet::StickerSet(set)) =
                    functions::get_sticker_set(info.id, client).await
                else {
                    continue;
                };
                let shown = this.update(cx, |this, cx| {
                    this.panel.add_stickers(set.title.clone(), &sticker_items(&set.stickers));
                    cx.notify();
                });
                if shown.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    /// Downloads files that are about to be shown, each at most once.
    pub fn want_files(&mut self, ids: &[i32], cx: &mut Context<Self>) {
        for &id in ids {
            if id != 0 && self.td.as_mut().is_some_and(|td| td.wanted.insert(id)) {
                self.download(id, cx);
            }
        }
    }

    /// Downloads a file on request, and then plays the message it belongs to, if any.
    pub fn download_and(&mut self, id: i32, play: Option<(i64, i64)>, cx: &mut Context<Self>) {
        self.play_later(id, play);
        self.download(id, cx);
    }

    /// The message that is played once this file is here
    pub fn play_later(&mut self, id: i32, play: Option<(i64, i64)>) {
        if let (Some(td), Some(message)) = (&mut self.td, play) {
            td.to_play.insert(id, message);
        }
    }

    /// The user has gone from what was to be played.
    pub fn play_nothing_later(&mut self) {
        if let Some(td) = &mut self.td {
            td.to_play.clear();
        }
    }

    /// Downloads a file of a message as one of the list of downloads. The list
    /// alone does it: a `download_file` beside it would go on while the user
    /// holds the file there.
    pub fn download_to_list(&mut self, id: i32, (chat, message): (i64, i64), cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let mut result = functions::add_file_to_downloads(id, chat, message, 1, client).await;
            if let Err(error) = &result {
                // The list does not take the files of every message.
                eprintln!("downloads: {} {}", error.code, error.message);
                result = functions::download_file(id, 1, 0, 0, false, client).await;
            }
            let _ = this.update(cx, |this, cx| this.download_begun(id, result, cx));
        })
        .detach();
    }

    /// Stops a download, and forgets why the file was wanted.
    pub fn stop_download(&mut self, id: i32, cx: &mut Context<Self>) {
        self.bar_drop(id, cx);
        Rc::make_mut(&mut self.progress).remove(&id);
        cx.notify();
        let Some(td) = &mut self.td else { return };
        td.to_play.remove(&id);
        let client = td.client;
        self.request(cx, functions::cancel_download_file(id, false, client));
    }

    pub fn cancel_download(&mut self, id: i32, cx: &mut Context<Self>) {
        let asked = download_bar::asked(cx.entity_id(), id);
        self.stop_download(id, cx);
        // The list of downloads goes on by itself otherwise.
        if let Some(client) = self.client().filter(|_| asked) {
            self.request(cx, functions::remove_file_from_downloads(id, false, client));
        }
    }

    /// Downloads a file unless TDLib already has it.
    pub fn fetch(&mut self, file: &types::File, cx: &mut Context<Self>) {
        if !self.have(file, cx) {
            self.download(file.id, cx);
        }
    }

    /// Takes note of a file that is on the disk: the copy that the user has
    /// asked for comes before the one of TDLib. False when there is none.
    pub fn have(&mut self, file: &types::File, cx: &mut Context<Self>) -> bool {
        let copy = crate::media::save::copy_of(file).map(|copy| copy.to_string_lossy().into_owned());
        let own = || file.local.is_downloading_completed.then(|| file.local.path.clone());
        let Some(path) = copy.or_else(own) else { return false };
        self.file_ready(file.id, &path, cx);
        true
    }

    pub fn download(&mut self, id: i32, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let result = functions::download_file(id, 1, 0, 0, false, client).await;
            let _ = this.update(cx, |this, cx| this.download_begun(id, result, cx));
        })
        .detach();
    }

    fn download_begun(&mut self, id: i32, result: Result<File, types::Error>, cx: &mut Context<Self>) {
        match result {
            // The file may have been completed since the message was sent to us,
            // and then there is no further update about it.
            Ok(File::File(file)) if file.local.is_downloading_completed => _ = self.have(&file, cx),
            Ok(_) => {}
            Err(error) => {
                eprintln!("TDLib: {} {}", error.code, error.message);
                let asked = download_bar::asked(cx.entity_id(), id);
                self.bar_drop(id, cx);
                let played = self.td.as_mut().and_then(|td| td.to_play.remove(&id)).is_some();
                if asked || played {
                    self.notify_user("Не удалось скачать файл".into(), cx);
                }
            }
        }
        cx.notify();
    }

    pub fn file_ready(&mut self, id: i32, path: &str, cx: &mut Context<Self>) {
        let chat = self.td.as_mut().and_then(|td| td.photos.remove(&id));
        if let Some(chat) = chat.and_then(|id| self.chat_mut(id)) {
            chat.photo = Some(path.into());
        }
        Rc::make_mut(&mut self.files).insert(id, path.into());
        self.download_done(id, cx);
        self.cache_grows(cx);
        if self.td.as_ref().is_some_and(|td| td.faces.contains(&id)) {
            self.refresh();
        }
        if let Some((chat, message)) = self.td.as_mut().and_then(|td| td.to_play.remove(&id)) {
            // Only if it is still in front of the user.
            let wanted = match (&self.story, &self.viewer) {
                (Some(story), _) => story.shows(chat, message),
                (None, Some(viewer)) => viewer.shows(chat, message),
                (None, None) => self.selected == Some(chat),
            };
            if wanted && self.shown && !crate::app::lock::on() {
                self.start_playing(chat, message, id, cx);
            }
        }
    }

    pub fn want_photo(&mut self, chat: i64, photo: Option<types::ChatPhotoInfo>, cx: &mut Context<Self>) {
        let Some(photo) = photo else {
            if let Some(chat) = self.chat_mut(chat) {
                chat.photo = None;
            }
            return;
        };
        if let Some(td) = &mut self.td {
            td.photos.insert(photo.small.id, chat);
            td.wanted.insert(photo.small.id);
        }
        self.fetch(&photo.small, cx);
    }
}
