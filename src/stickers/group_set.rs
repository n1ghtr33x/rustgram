//! The sticker set of a group: choosing it, and showing it in the panel.

use crate::{
    groups::manage::Page,
    telegram::model::ChatKind,
    settings::window::choice,
    telegram::td::{CHANNELS, sticker_items},
    kit::{scroll::scrolled, theme::c},
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{enums::StickerSet, functions};

const TITLE: &str = "Стикеры группы";

impl Rustgram {
    fn group_set(&self, chat: i64) -> i64 {
        self.known.get(&chat).map_or(0, |known| known.extra.stickers)
    }

    /// What the row about it says
    pub fn group_set_word(&self, chat: i64) -> String {
        match self.group_set(chat) {
            0 => "Нет".into(),
            set => self.sets.title_of(set).unwrap_or_else(|| "Есть".into()),
        }
    }

    pub fn group_sets_page(&self, chat: i64, cx: &mut Context<Self>) -> Div {
        let now = self.group_set(chat);
        let note = "Участники увидят эти стикеры в своей панели, пока открыта группа. \
                    Выбрать можно из ваших наборов.";
        let none = (0, "Без набора".to_string());
        let rows = std::iter::once(none).chain(self.sets.titles()).map(|(set, title)| {
            choice(format!("group-set-{set}"), title, set == now).on_click(cx.listener(
                move |this, _, window, cx| this.choose_group_set(chat, set, window, cx),
            ))
        });
        let list = div().id("group-sets").mt(px(8.)).mx(px(-24.)).max_h(px(330.)).overflow_y_scroll();
        div()
            .child(div().text_color(c("windowSubTextFg")).child(note))
            .child(scrolled("group-sets-scroll", list.children(rows), |bar| bar.solid().edges()))
    }

    fn choose_group_set(&mut self, chat: i64, set: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            if let Some(known) = self.known.get_mut(&chat) {
                known.extra.stickers = set;
            }
            return self.ask_manage(chat, Page::Main, window, cx);
        };
        self.act("Сохранено", Some(Page::Main), window, cx, async move {
            functions::set_supergroup_sticker_set(CHANNELS - chat, set, client).await?;
            Ok(chat)
        });
    }

    /// Puts the set of the open group at the top of the panel.
    pub fn show_group_set(&mut self, cx: &mut Context<Self>) {
        self.panel.set_group(TITLE, &[]);
        let group = |chat: &&crate::telegram::model::Chat| chat.kind == ChatKind::Group && chat.id < CHANNELS;
        let Some(chat) = self.selected.and_then(|id| self.chat(id)).filter(group) else { return };
        let (chat, Some(client)) = (chat.id, self.client()) else { return };
        cx.spawn(async move |this, cx| {
            let id = CHANNELS - chat;
            let Ok(tdlib_rs::enums::SupergroupFullInfo::SupergroupFullInfo(full)) =
                functions::get_supergroup_full_info(id, client).await
            else {
                return;
            };
            if full.sticker_set_id == 0 {
                return;
            }
            match functions::get_sticker_set(full.sticker_set_id, client).await {
                Ok(StickerSet::StickerSet(set)) => {
                    let _ = this.update(cx, |this, cx| {
                        if this.selected == Some(chat) {
                            this.panel.set_group(TITLE, &sticker_items(&set.stickers));
                            cx.notify();
                        }
                    });
                }
                Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
            }
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use crate::stickers::panel::{add_rows, swap_top};

    #[test]
    fn the_set_of_a_group_is_replaced() {
        let items = crate::telegram::model::demo_stickers();
        let mut rows = Vec::new();
        add_rows(&mut rows, "Недавние".into(), &items);
        let before = rows.len();
        let top = swap_top(&mut rows, 0, super::TITLE, &items);
        assert_eq!((top, rows.len()), (before, before * 2));
        let top = swap_top(&mut rows, top, super::TITLE, &items[..1]);
        assert_eq!((top, rows.len()), (2, before + 2));
        assert_eq!(swap_top(&mut rows, top, super::TITLE, &[]), 0);
        assert_eq!(rows.len(), before);
    }
}
