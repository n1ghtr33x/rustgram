//! What takes place on the disk.

use super::*;
use crate::{
    kit::boxes::Dialog,
    kit::lang::t,
    media::{
        boxes::About,
        options,
        save::{self, Place},
    },
    telegram::model::{self},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{
    AnyElement, Context, div, px,
};
use tdlib_rs::{
    enums::{
        self, FileType,
    },
    functions,
};

/// Files that Telegram keeps and that can be downloaded again.
pub fn heavy() -> Vec<FileType> {
    vec![
        FileType::Animation,
        FileType::Audio,
        FileType::Document,
        FileType::Photo,
        FileType::Video,
        FileType::VideoNote,
        FileType::VoiceNote,
    ]
}

impl Rustgram {
    pub fn load_storage(&mut self, cx: &mut Context<Self>) {
        crate::media::boxes::forget();
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.change_settings(|settings| settings.storage = Some(734_003_200), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_storage_statistics_fast(client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(enums::StorageStatisticsFast::StorageStatisticsFast(found)) => {
                    this.change_settings(|settings| settings.storage = Some(found.files_size), cx)
                }
                Err(error) => this.settings_failed(error, cx),
            });
        })
        .detach();
    }

    pub fn clear_storage(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.change_settings(|settings| settings.storage = Some(0), cx);
            return;
        };
        self.change_settings(|settings| settings.clearing = true, cx);
        cx.spawn(async move |this, cx| {
            let none = Vec::new;
            let result = functions::optimize_storage(
                0, 0, 0, 0, heavy(), none(), none(), false, 0, client,
            )
            .await;
            let _ = this.update(cx, |this, cx| {
                this.change_settings(|settings| settings.clearing = false, cx);
                match result {
                    Ok(_) => this.notify_user("Загруженные файлы удалены".into(), cx),
                    Err(error) => this.settings_failed(error, cx),
                }
                this.forget_missing_files(cx);
                this.load_storage(cx);
            });
        })
        .detach();
    }

    /// Pictures of the open chat are downloaded again, the rest when needed.
    pub fn forget_missing_files(&mut self, cx: &mut Context<Self>) {
        let gone: Vec<i32> =
            self.files.iter().filter(|(_, path)| !path.exists()).map(|(id, _)| *id).collect();
        let files = std::rc::Rc::make_mut(&mut self.files);
        for id in &gone {
            files.remove(id);
        }
        if let Some(td) = &mut self.td {
            td.wanted.retain(|id| !gone.contains(id));
        }
        let open = self.selected.and_then(|id| self.chat(id));
        if let Some(open) = open.filter(|chat| self.comes_alone(chat.kind, options::Kind::Photo, 0)) {
            let shown = Some(open).into_iter().flat_map(|chat| &chat.messages);
            let shown: Vec<i32> = shown
                .filter_map(|message| Some(message.media.as_ref()?.file))
                .filter(|file| gone.contains(file))
                .collect();
            self.want_files(&shown, cx);
        }
        cx.notify();
    }

    pub fn data_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let layout = &self.layout;
        let size = match (settings.clearing, settings.storage) {
            (true, _) => "Удаляем...".to_string(),
            (_, None) => "Считаем...".to_string(),
            (_, Some(size)) => model::file_size(size),
        };
        let place = match save::place() {
            Place::Usual => t("lng_download_path_default").to_string(),
            Place::Cache => t("lng_download_path_temp").to_string(),
            Place::Own(folder) => folder.to_string_lossy().into_owned(),
        };
        let may_clear = !settings.clearing && settings.storage.is_some_and(|size| size > 0);
        vec![
            head(t("lng_media_auto_settings")).into_any_element(),
            self.auto_row(0, "lng_media_auto_in_private", cx),
            self.auto_row(1, "lng_media_auto_in_groups", cx),
            self.auto_row(2, "lng_media_auto_in_channels", cx),
            toggle("load-voices", "Голосовые сообщения", !layout.no_voices)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.change_layout(|layout| layout.no_voices = !layout.no_voices, cx)
                }))
                .into_any_element(),
            gap().into_any_element(),
            head(t("lng_downloads_section")).into_any_element(),
            // It is of no use while every file is asked about.
            div()
                .flex_none()
                .children((!save::asks()).then(|| {
                    row("downloads-place", t("lng_download_path"), place)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_media_box(About::Folder(save::place()), window, cx)
                        }))
                }))
                .into_any_element(),
            toggle("downloads-ask", t("lng_download_path_ask"), save::asks())
                .on_click(cx.listener(|this, _, _, cx| this.set_ask_place(!save::asks(), cx)))
                .into_any_element(),
            row("downloads", t("lng_downloads_section"), String::new())
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Downloads, window, cx)))
                .into_any_element(),
            gap().into_any_element(),
            head("Память").into_any_element(),
            div()
                .flex_none()
                .px(px(22.))
                .py(px(8.))
                .flex()
                .justify_between()
                .child("Загруженные файлы")
                .child(div().text_color(c("windowSubTextFg")).child(size))
                .into_any_element(),
            danger("clear-storage", "Удалить загруженные файлы")
                .when(!may_clear, |el| el.opacity(0.5))
                .when(may_clear, |el| {
                    el.on_click(cx.listener(|this, _, window, cx| {
                        this.ask(Dialog::ClearStorage, window, cx)
                    }))
                })
                .into_any_element(),
            note("Они останутся в Telegram, их можно загрузить снова.").into_any_element(),
            gap().into_any_element(),
            head("Соединение").into_any_element(),
            row("proxies", "Прокси", String::new())
                .on_click(cx.listener(|this, _, window, cx| this.ask_proxies(window, cx)))
                .into_any_element(),
            div().children(self.media_box(cx)).into_any_element(),
        ]
    }

    /// A kind of chats: the row opens its box, and the switch at its end turns
    /// everything in it on or off (AddSeparatedToggle).
    fn auto_row(&self, source: usize, name: &'static str, cx: &mut Context<Self>) -> AnyElement {
        let limits = options::limits(&self.layout)[source];
        let on = limits.iter().any(|limit| *limit > 0);
        let toggle = div()
            .id(name)
            .flex_none()
            .h(px(40.))
            .pl(px(16.))
            .pr(px(22.))
            .flex()
            .items_center()
            .border_l_1()
            .border_color(c("windowBgOver"))
            .cursor_pointer()
            .child(switch(format!("{name}-switch"), on))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.set_limits(source, if on { [0; 5] } else { options::USUAL[source] }, cx)
            }));
        plain_row(format!("{name}-row"))
            .py(px(0.))
            .pr(px(0.))
            .child(div().min_w_0().truncate().child(t(name)))
            .child(toggle)
            .on_click(cx.listener(move |this, _, window, cx| {
                this.open_media_box(About::Auto(source, limits), window, cx)
            }))
            .into_any_element()
    }
}
