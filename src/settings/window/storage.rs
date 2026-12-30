//! What takes place on the disk.

use super::*;
use crate::{
    kit::lang::{t, tf},
    media::{
        boxes::About,
        cache, options,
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
    enums,
    functions,
};

#[cfg(test)]
pub use crate::media::cache::heavy;

impl Rustgram {
    pub fn load_storage(&mut self, cx: &mut Context<Self>) {
        crate::media::boxes::forget();
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.change_settings(|settings| settings.storage = Some(cache::made_up()), cx);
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
        self.change_settings(|settings| settings.clearing = true, cx);
        self.clear_cache(cx);
    }

    /// What was chosen in `media/cache.rs` is gone.
    pub fn storage_cleared(&mut self, cx: &mut Context<Self>) {
        self.change_settings(|settings| settings.clearing = false, cx);
        self.forget_missing_files(cx);
        self.load_storage(cx);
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
        if let Some(open) = open.filter(|chat| self.comes_alone((chat.id, chat.kind), options::Kind::Photo, 0)) {
            let shown = Some(open).into_iter().flat_map(|chat| &chat.messages);
            let shown: Vec<i32> = shown
                .filter_map(|message| Some(message.media.as_ref()?.file))
                .filter(|file| gone.contains(file))
                .collect();
            self.want_files(&shown, cx);
        }
        // Everything else comes with the messages when their chat is opened next.
        if !gone.is_empty() {
            // Old messages stay where they are read: the newest would take their place.
            let open = self.selected;
            for chat in self.chats.iter_mut().filter(|chat| Some(chat.id) != open || chat.end == i64::MAX) {
                chat.loaded = false;
            }
            if let Some(open) = open.filter(|id| self.chat(*id).is_some_and(|chat| !chat.loaded)) {
                self.load_history(open, cx);
            }
        }
        cx.notify();
    }

    pub fn data_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let layout = &self.layout;
        let size = match (settings.clearing, settings.storage) {
            (true, _) => t("own_deleting_2").to_string(),
            (_, None) => t("own_counting").to_string(),
            (_, Some(size)) => model::file_size(size),
        };
        let place = match save::place() {
            Place::Usual => t("lng_download_path_default").to_string(),
            Place::Cache => t("lng_download_path_temp").to_string(),
            Place::Own(folder) => folder.to_string_lossy().into_owned(),
        };
        vec![
            head(t("lng_media_auto_settings")).into_any_element(),
            self.auto_row(0, "lng_media_auto_in_private", cx),
            self.auto_row(1, "lng_media_auto_in_groups", cx),
            self.auto_row(2, "lng_media_auto_in_channels", cx),
            toggle("load-voices", t("lng_export_option_voice_messages"), !layout.no_voices)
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
            row("cache", t("lng_local_storage_title"), size)
                .when(!settings.clearing, |el| {
                    el.on_click(cx.listener(|this, _, window, cx| this.open_cache_box(window, cx)))
                })
                .into_any_element(),
            row("power", t("lng_settings_power_menu"), String::new())
                .on_click(cx.listener(|this, _, window, cx| this.open_power_box(window, cx)))
                .into_any_element(),
            gap().into_any_element(),
            head(t("lng_settings_network_proxy")).into_any_element(),
            row("proxies", t("lng_settings_connection_type"), self.connection_type())
                .on_click(cx.listener(|this, _, window, cx| this.ask_proxies(window, cx)))
                .into_any_element(),
            div().children(self.media_box(cx)).into_any_element(),
        ]
    }

    /// The state of the connection, as setupConnectionType has it: TDLib only
    /// has the transport over TCP.
    pub(super) fn connection_type(&self) -> String {
        match (self.chat_list.proxy, self.link.is_some()) {
            (true, true) => t("lng_connection_proxy_connecting").into(),
            (true, false) => tf("lng_connection_proxy", &[("transport", "TCP")]),
            (false, true) => t("lng_connection_auto_connecting").into(),
            (false, false) => tf("lng_connection_auto", &[("transport", "TCP")]),
        }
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
        let id = gpui::SharedString::from(format!("{name}-row"));
        // For the search of the settings
        tell(&id, &t(name).into());
        plain_row(id)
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
