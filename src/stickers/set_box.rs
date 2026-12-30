//! The box with a sticker set: what is in it, adding and removing it, its link,
//! and the order and the cover of a set that the user has made: StickerSetBox.

use super::{
    ask::{Ask, Change},
    panel::held,
    preview::Look,
    sets::{Menu, Pack, Sign, entry},
};
use crate::{
    kit::{boxes::Dialog, emoji, lang::{t, tf}, scroll::scrolled, theme::c},
    telegram::model::{StickerItem, demo_stickers},
    ui::{Rustgram, menu_item},
};
use gpui::{Context, Div, FontWeight, MouseButton, SharedString, Stateful, Window, div, img, prelude::*, px};
use tdlib_rs::{
    enums::{InputFile, Message, MessageContent, StickerFullType, StickerSet},
    functions, types,
};

/// A sticker set in its box
#[derive(Clone, Debug)]
pub struct Set {
    pub id: i64,
    pub title: String,
    /// The short name, as in links
    pub name: String,
    pub pack: Pack,
    pub installed: bool,
    pub items: Vec<StickerItem>,
    /// Made by the user, who may take stickers out
    pub owned: bool,
    /// One of Telegram, which is not removed from here
    pub official: bool,
    /// The stickers are being put in another order, and which one is held
    pub order: Option<Option<i32>>,
}

impl Set {
    /// A set of the made-up chats
    pub fn made_up(id: i64, title: &str, pack: Pack, installed: bool, owned: bool) -> Self {
        let name = format!("primer_{id}");
        Self { id, title: title.into(), name, pack, installed, items: demo_stickers(), owned, official: false, order: None }
    }

    /// Puts a sticker in the place of another one. Returns whether it moved.
    fn shift(&mut self, file: i32, to: usize) -> bool {
        let Some(at) = self.items.iter().position(|item| item.file == file) else { return false };
        let item = self.items.remove(at);
        let to = to.min(self.items.len());
        self.items.insert(to, item);
        at != to
    }
}

impl Rustgram {
    /// Shows the set that the sticker of a message belongs to.
    pub fn show_set(&mut self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(client) = self.client() else {
            let set = Set::made_up(1, "Котики", Pack::Stickers, false, false);
            return self.ask(Dialog::Stickers(set), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let answer = async {
                let Message::Message(message) = functions::get_message(chat, message, client).await?;
                let set = match message.content {
                    MessageContent::MessageSticker(m) => m.sticker.set_id,
                    _ => 0,
                };
                if set == 0 {
                    return Ok(None);
                }
                let StickerSet::StickerSet(set) = functions::get_sticker_set(set, client).await?;
                Ok::<_, types::Error>(Some(set))
            };
            let answer = answer.await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(Some(set)) => this.present_set(set, window, cx),
                Ok(None) => this.notify_user("Этот стикер не входит в набор".into(), cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user("Не удалось открыть набор".into(), cx);
                }
            });
        })
        .detach();
    }

    /// The main button of the box: the order is done, or the set is added to
    /// the user's own ones. Before it is removed there is a question.
    pub fn keep_set(&mut self, set: Set, cx: &mut Context<Self>) {
        if set.order.is_none() && !set.installed {
            self.change_sets(vec![set.id], Change::Add, cx);
        }
    }

    fn set_shown(&mut self) -> Option<&mut Set> {
        match &mut self.dialog {
            Some(Dialog::Stickers(set)) => Some(set),
            _ => None,
        }
    }

    /// The held sticker comes over another place.
    fn set_shift(&mut self, to: usize, cx: &mut Context<Self>) {
        if let Some(set) = self.set_shown()
            && let Some(Some(file)) = set.order
            && set.shift(file, to)
        {
            cx.notify();
        }
    }

    /// The held sticker stays where it is now.
    fn set_shifted(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(set) = self.set_shown() else { return };
        let Some(file) = set.order.as_mut().and_then(Option::take) else { return };
        let at = set.items.iter().position(|item| item.file == file);
        cx.notify();
        if let (Some(at), Some(client)) = (at, client) {
            let file = InputFile::Id(types::InputFileId { id: file });
            self.change_own_set(functions::set_sticker_position_in_set(file, at as i32, client), cx);
        }
    }

    /// A sticker of the user's own set becomes the picture of it.
    fn set_cover(&mut self, set: &Set, file: i32, cx: &mut Context<Self>) {
        self.sets.menu = None;
        let Some(client) = self.client() else {
            return self.notify_user(t("lng_sticker_cover_updated").into(), cx);
        };
        let (id, name, me) = (set.id, set.name.clone(), self.me);
        cx.spawn(async move |this, cx| {
            let done = async {
                let StickerSet::StickerSet(set) = functions::get_sticker_set(id, client).await?;
                let Some(sticker) = set.stickers.into_iter().find(|sticker| sticker.sticker.id == file) else {
                    return Err(types::Error { code: 404, message: t("lng_stickers_not_found").into() });
                };
                if let StickerFullType::CustomEmoji(kind) = &sticker.full_type {
                    let emoji = kind.custom_emoji_id;
                    return functions::set_custom_emoji_sticker_set_thumbnail(name, emoji, client).await;
                }
                let file = InputFile::Id(types::InputFileId { id: file });
                functions::set_sticker_set_thumbnail(me, name, Some(file), Some(sticker.format), client).await
            };
            let done = done.await;
            let _ = this.update(cx, |this, cx| {
                let text = match done {
                    Ok(()) => t("lng_sticker_cover_updated").to_string(),
                    Err(error) => tf("own_did_not_work", &[("reason", &error.message)]),
                };
                this.notify_user(text, cx);
                this.reload_stickers(cx);
                this.refresh_sets(cx);
            });
        })
        .detach();
    }

    /// What can be done with the set in the box, or with the sticker at this
    /// place of it if the user has made the set
    pub fn set_box_menu(&self, at: Option<usize>, scale: f32, cx: &mut Context<Self>) -> Option<Vec<Stateful<Div>>> {
        let Some(Dialog::Stickers(set)) = &self.dialog else { return None };
        let mut items = Vec::new();
        if let Some(at) = at {
            let file = set.items.get(at)?.file;
            let own = set.clone();
            items.push(entry("box-cover", "menu_image", "lng_sticker_cover_use", scale).on_click(cx.listener(
                move |this, _, _, cx| this.set_cover(&own, file, cx),
            )));
            let words = if set.pack == Pack::Emoji { "lng_emoji_context_delete" } else { "lng_stickers_context_delete" };
            items.push(
                menu_item("box-drop", "menu_delete", t(words), scale).text_color(c("attentionButtonFg")).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.sets.menu = None;
                        this.ask_drop_sticker(file, window, cx)
                    }),
                ),
            );
            return Some(items);
        }
        let (pack, name) = (set.pack, set.name.clone());
        items.push(entry("box-link", "menu_copy", "lng_context_copy_link", scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.sets.menu = None;
                this.copy_set_link(pack, &name, cx);
            },
        )));
        let link = pack.link(&set.name);
        items.push(entry("box-share", "menu_share", "lng_chat_link_share", scale).on_click(cx.listener(
            move |this, _, window, cx| this.share_sets(vec![link.clone()], window, cx),
        )));
        if set.owned && set.items.len() > 1 {
            items.push(
                entry("box-order", "menu_reorder", "lng_stickers_context_reorder", scale).on_click(
                    cx.listener(|this, _, _, cx| {
                        this.sets.menu = None;
                        if let Some(set) = this.set_shown() {
                            set.order = Some(None);
                        }
                        cx.notify();
                    }),
                ),
            );
        }
        if set.installed && pack != Pack::Emoji {
            let id = set.id;
            items.push(entry("box-archive", "menu_archive", "lng_archived_add", scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.sets.menu = None;
                    this.close_dialog(window, cx);
                    this.change_sets(vec![id], Change::Archive, cx);
                },
            )));
        }
        Some(items)
    }

    /// The title of the box, what is in it, its main button and the colour of it
    pub fn set_box(&self, set: &Set, cx: &mut Context<Self>) -> (&'static str, Div, &'static str, &'static str) {
        const SIDE: f32 = 68.;
        let write = self.can_write() && set.pack == Pack::Stickers;
        let order = set.order;
        let view = cx.weak_entity();
        let cells = set.items.iter().enumerate().map(|(at, item)| {
            let scale = (SIDE - 8.) / item.width.max(item.height).max(1.);
            let picture = self.files.get(&item.thumbnail).map(|path| {
                img(path.clone()).w(px(item.width * scale)).h(px(item.height * scale))
            });
            let (sticker, file) = (item.clone(), item.file);
            let cell = div()
                .id(("set-sticker", at))
                .flex_none()
                .size(px(SIDE))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .map(|el| match picture {
                    Some(picture) => el.child(picture),
                    // Until the picture is there
                    None => el.text_size(px(26.)).child(emoji::text(&item.emoji)),
                });
            if let Some(moving) = order {
                return cell
                    .cursor_pointer()
                    .when(moving == Some(file), |el| el.bg(c("windowBgOver")))
                    .on_mouse_down(MouseButton::Left, cx.listener(move |this, _, _, cx| {
                        if let Some(set) = this.set_shown() {
                            set.order = Some(Some(file));
                        }
                        cx.notify();
                    }))
                    .on_mouse_move(cx.listener(move |this, _, _, cx| this.set_shift(at, cx)));
            }
            held(cell, Look::sticker(item), &view)
                .when(set.owned, |el| {
                    el.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.sets.menu = Some((Menu::Sticker(at), event.position));
                            cx.notify();
                        }),
                    )
                })
                .when(write, |el| el.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if !this.panel_looked() && write {
                        this.close_dialog(window, cx);
                        this.send_sticker(&sticker, cx);
                    }
                }))
        });
        let note = match (order, set.owned, write) {
            (Some(_), ..) => t("own_set_order_about"),
            (_, true, _) => t("own_set_own_about"),
            (_, _, true) => "Нажмите на стикер, чтобы отправить его.",
            _ => "",
        };
        let more = div()
            .id("set-more")
            .flex_none()
            .cursor_pointer()
            .child(Sign("title_menu_dots", c("menuIconFg")))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| {
                this.sets.menu = Some((Menu::Box, event.position()));
                cx.notify();
            }));
        let head = div()
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&set.title)))
            .children(order.is_none().then_some(more));
        let list = div()
            .id("set-stickers")
            .mt(px(8.))
            .max_h(px(340.))
            .overflow_y_scroll()
            .flex()
            .flex_wrap()
            .children(cells)
            .capture_any_mouse_up(cx.listener(|this, _, _, cx| {
                this.panel_release(cx);
                this.set_shifted(cx);
            }))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| {
                this.panel_release(cx);
                this.set_shifted(cx);
            }));
        let body = div()
            .child(head)
            .child(div().text_color(c("windowSubTextFg")).child(set.pack.count(set.items.len() as i32)))
            .when(!note.is_empty(), |el| {
                el.child(div().text_color(c("windowSubTextFg")).child(SharedString::from(note)))
            })
            .child(scrolled("set-scroll", list, |bar| bar.solid().edges()));
        let (title, add, remove) = match set.pack {
            Pack::Stickers => ("own_set_stickers", "lng_stickers_add_pack", "lng_stickers_remove_pack_button"),
            Pack::Emoji => ("own_set_emoji", "lng_stickers_add_emoji", "lng_custom_emoji_remove_pack_button"),
            Pack::Masks => ("own_set_masks", "lng_stickers_add_masks", "lng_masks_remove_pack_button"),
        };
        match (order, set.installed) {
            (Some(_), _) => (t(title), body, t("lng_box_done"), "lightButtonFg"),
            (_, true) if set.official => (t(title), body, t("lng_about_done"), "lightButtonFg"),
            (_, true) => (t(title), body, t(remove), "attentionButtonFg"),
            (_, false) => (t(title), body, t(add), "lightButtonFg"),
        }
    }
}

/// The question before something about stickers and emoji is done, and its
/// button
pub fn ask_words(ask: &Ask) -> (String, &'static str) {
    match ask {
        Ask::ResetRecent => (t("lng_emoji_reset_recent_sure").into(), t("lng_emoji_reset_recent_button")),
        Ask::Change { title: Some(title), change: Change::Remove, .. } => {
            (tf("lng_stickers_remove_pack", &[("sticker_pack", title)]), t("lng_box_remove"))
        }
        Ask::Change { ids, change, .. } => {
            let (words, button) = match change {
                Change::Remove => ("lng_settings_remove_packs_sure", "lng_box_remove"),
                _ => ("lng_settings_archive_packs_sure", "lng_archived_add"),
            };
            (crate::kit::lang::tn(words, ids.len() as i64, &[]), t(button))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sticker_goes_to_another_place_of_its_set() {
        let mut set = Set::made_up(1, "Котики", Pack::Stickers, true, true);
        let files = |set: &Set| set.items.iter().map(|item| item.file).collect::<Vec<_>>();
        assert_eq!(files(&set), [2, 3, 4]);
        assert!(set.shift(2, 2) && !set.shift(2, 2) && !set.shift(9, 0));
        assert_eq!(files(&set), [3, 4, 2]);
        assert!(set.shift(4, 0));
        assert_eq!(files(&set), [4, 3, 2]);
    }

    #[test]
    fn a_question_names_one_set_and_counts_many() {
        let ask = |ids: &[i64], title: Option<&str>, change| {
            ask_words(&Ask::Change { ids: ids.into(), title: title.map(Into::into), change })
        };
        assert_eq!(ask(&[1], Some("Котики"), Change::Remove).0, "Удалить «Котики»?");
        assert_eq!(ask(&[1, 2], None, Change::Remove).0, "Удалить 2 выбранных набора?");
        assert_eq!(ask(&[1, 2], None, Change::Archive), ("Архивировать 2 выбранных набора?".into(), "Архивировать"));
    }
}
