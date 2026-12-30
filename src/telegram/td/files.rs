//! Files: asking for them, their progress and what to do once they have come.

use super::*;
use crate::ui::Rustgram;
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
        if let (Some(td), Some(message)) = (&mut self.td, play) {
            td.to_play.insert(id, message);
        }
        self.download(id, cx);
    }

    pub fn cancel_download(&mut self, id: i32, cx: &mut Context<Self>) {
        let asked = crate::media::download_bar::asked(id);
        crate::media::download_bar::remove(id);
        let Some(td) = &mut self.td else { return cx.notify() };
        td.to_play.remove(&id);
        let client = td.client;
        self.request(cx, functions::cancel_download_file(id, false, client));
        // The list of downloads goes on by itself otherwise.
        if asked {
            self.request(cx, functions::remove_file_from_downloads(id, false, client));
        }
    }

    /// Downloads a file unless TDLib already has it.
    pub fn fetch(&mut self, file: &types::File, cx: &mut Context<Self>) {
        let id = file.id;
        if let Some(copy) = crate::media::save::copy_of(file) {
            self.file_ready(id, &copy.to_string_lossy(), cx);
        } else if file.local.is_downloading_completed {
            self.file_ready(id, &file.local.path, cx);
        } else {
            self.download(id, cx);
        }
    }

    pub fn download(&mut self, id: i32, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            // The file may have been completed since the message was sent to us,
            // and then there is no further update about it.
            let result = functions::download_file(id, 1, 0, 0, false, client).await;
            let _ = this.update(cx, |this, cx| {
                match result {
                    Ok(File::File(file)) if file.local.is_downloading_completed => {
                        this.file_ready(id, &file.local.path, cx);
                    }
                    Ok(_) => {}
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        if this.td.as_mut().and_then(|td| td.to_play.remove(&id)).is_some() {
                            this.notify_user("Не удалось скачать файл".into(), cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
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
            if wanted {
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
