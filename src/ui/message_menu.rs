//! The menu of a message.

use super::*;
use crate::{
    kit::boxes::Dialog,
    kit::lang::t,
    messages::forward::Parcel,
    messages::reactions,
    telegram::model::{
        self, CardKind, ChatKind, MediaKind,
    },
    messages::rich::{self, Link},
    kit::theme::c,
};
use gpui::{AnyElement, ClipboardItem, Context, div};
use std::path::PathBuf;

impl Menu {
    /// What has the reactions and is pinned: groupLeaderOrSelf
    pub fn speaker(&self) -> &Message {
        self.whole.as_ref().unwrap_or(&self.message)
    }
}

impl Rustgram {
    pub fn show_menu(&mut self, mut menu: Menu, cx: &mut Context<Self>) {
        let key = (self.selected.unwrap_or(0), menu.message.id);
        menu.picked = self.selecting.borrow().picked(key, &menu.message.text);
        let range = self.selecting.borrow().picked_range(key, &menu.message.text);
        let secret = self.chat(key.0).is_some_and(|chat| chat.secret.is_some());
        menu.quoted = range
            .filter(|_| !secret)
            .and_then(|range| crate::messages::quotes::Quoted::new(&menu.message, range));
        menu.secret = secret;
        menu.link = self.selecting.borrow().link(key);
        // Here it tells whether it is hidden still.
        if let Some(media) = menu.message.media.as_mut().filter(|media| media.veiled) {
            media.veiled = self.selecting.borrow().veil(rich::secret(key, media.file)) == 1.;
        }
        menu.may_choose = self.may_select() && crate::messages::batch::may_choose(&menu.message);
        menu.up_to = menu.may_choose && self.may_choose_up_to(menu.message.id);
        menu.choosing = (!self.chosen.ids.is_empty()).then(|| self.chosen.ids.contains(&key.1));
        menu.kept = match menu.choosing {
            Some(true) => !self.may_share_chosen(),
            _ => self.is_kept(key.1),
        };
        if menu.choosing == Some(false) {
            // HistoryInner::showContextMenu while isUponSelected is -2: an
            // answer, the text and the choosing are left.
            menu = Menu {
                edit: None,
                favorite: None,
                seen: Default::default(),
                offered: Vec::new(),
                may_save: false,
                may_link: false,
                may_embed: false,
                may_report: false,
                may_count: false,
                may_pin: false,
                may_forward: false,
                for_self: false,
                for_all: false,
                ..menu
            };
        }
        if menu.for_self || menu.for_all {
            self.dust_look(self.chosen.ids.iter().copied().chain([menu.message.id]));
        }
        let useful = self.can_write()
            || !menu.offered.is_empty()
            || menu.edit.is_some()
            || menu.for_self
            || menu.for_all
            || menu.may_pin
            || menu.may_forward
            || menu.may_choose
            || menu.choosing == Some(true)
            || !menu.message.text.is_empty()
            || menu.seen != Default::default()
            || self.message_file(&menu.message).is_some();
        if useful {
            self.reactions_for_menu(&menu, cx);
            self.want_reacted(&menu, cx);
            self.menu = Some(menu);
            self.corner_mouse(None, false, cx);
            cx.notify();
        }
    }
}

/// The context menu of a message.
pub fn message_menu(
    menu: &Menu,
    kind: ChatKind,
    can_reply: bool,
    file: Option<PathBuf>,
    picture: Option<PathBuf>,
    scale: f32,
    cx: &mut Context<Rustgram>,
) -> AnyElement {
    let message = &menu.message;
    let close = cx.listener(|this: &mut Rustgram, event: &gpui::MouseDownEvent, _, cx| {
        // The strip of reactions is a part of the menu that lies beside it.
        if reactions::on_strip(event.position) {
            return;
        }
        this.menu = None;
        cx.notify();
    });
    if menu.choosing == Some(true) {
        return popup(menu.at, crate::messages::batch::chosen_menu(!menu.kept, scale, cx), close);
    }
    // Photo::textState, Gif::textState: under the mouse is the spoiler and not
    // the photo or the film, so what is done with them is not in the menu.
    let veiled = message.media.as_ref().is_some_and(|media| media.veiled);
    let (file, picture) = (file.filter(|_| !veiled), picture.filter(|_| !veiled));
    // The sender chooses the name, so only films may be opened from here.
    let film = file.clone().filter(|path| crate::media::video::is_video(path));
    let mut items = Vec::new();
    if let Some(picked) = menu.picked.clone().filter(|_| !menu.kept) {
        let item = menu_item("copy-picked", "menu_copy", "Копировать выделенное", scale);
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.copy_text(picked.clone(), cx);
        })));
    }
    if let Some(link) = menu.link.as_ref().and_then(Link::address) {
        let item = menu_item("copy-link", "menu_copy", "Копировать ссылку", scale);
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.copy_text(link.clone(), cx);
        })));
    }
    if let Some(quoted) = menu.quoted.clone().filter(|_| can_reply) {
        let message = message.clone();
        items.push(menu_item("quote", "menu_quote", "Цитировать", scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                this.start_quote(message.clone(), quoted.clone(), window, cx);
            },
        )));
    }
    if message.way == model::Way::Failed {
        let id = message.id;
        items.push(menu_item("again", "menu_restore", "Отправить ещё раз", scale).on_click(
            cx.listener(move |this, _, _, cx| {
                this.menu = None;
                if let Some(chat) = this.selected {
                    this.retry_message(chat, id, cx);
                }
            }),
        ));
    }
    let spoken = message.card.as_ref().is_some_and(|card| matches!(card.kind, CardKind::Voice { .. }))
        || message.media.as_ref().is_some_and(|media| media.kind == MediaKind::Circle);
    if spoken && !message.vanishes && message.way == model::Way::Sent {
        let id = message.id;
        items.push(menu_item("speech", "menu_edit", "Расшифровать", scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                this.recognize(id, window, cx);
            },
        )));
    }
    if can_reply {
        let message = message.clone();
        items.push(menu_item("reply", "menu_reply", "Ответить", scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                this.start_reply(message.clone(), window, cx);
            },
        )));
    }
    if let Some(text) = menu.edit.clone() {
        let message = message.clone();
        items.push(menu_item("edit", "menu_edit", "Изменить", scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                this.start_edit(message.clone(), &text, window, cx);
            },
        )));
    }
    // HistoryInner: what only tells of an event is not copied.
    if !message.text.is_empty() && message.service.is_none() && !menu.kept {
        let text = message.text.clone();
        items.push(menu_item("copy", "menu_copy", "Копировать текст", scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                crate::app::hidden::copy(cx, ClipboardItem::new_string(text.clone()));
                cx.notify();
            },
        )));
    }
    let part = menu.picked.clone();
    let whole = Some(&message.text).filter(|_| message.service.is_none()).cloned();
    let foreign = part.clone().or(whole).filter(|_| !menu.secret);
    let foreign = foreign.filter(|text| crate::messages::translate::is_foreign(text));
    if let Some(text) = foreign {
        let (id, part) = (message.id, part.is_some());
        items.push(menu_item("translate", "menu_translate", "Перевести", scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                this.translate(id, text.clone(), part, window, cx);
            },
        )));
    }
    let sticker = message.media.as_ref().is_some_and(|media| media.kind == MediaKind::Sticker);
    let saved = file.clone().filter(|_| !sticker).or(picture.clone()).filter(|_| menu.may_save);
    if let Some(path) = picture.filter(|_| menu.may_save) {
        let item = menu_item("copy-picture", "menu_copy", "Копировать изображение", scale);
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.copy_picture(path.clone(), cx);
            cx.notify();
        })));
    }
    if let Some(path) = saved {
        let item = menu_item("save-as", "menu_download", "Сохранить как...", scale);
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.save_as(path.clone(), cx);
            cx.notify();
        })));
    }
    items.extend(crate::messages::about::entries(menu, scale, cx));
    if menu.may_pin {
        let pin = if message.pinned { message } else { menu.speaker() };
        let (id, pinned) = (pin.id, pin.pinned);
        let (name, label) =
            if pinned { ("menu_unpin", "Открепить") } else { ("menu_pin", "Закрепить") };
        items.push(menu_item("pin", name, label, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                let Some(chat) = this.selected else { return };
                let dialog = if pinned {
                    Dialog::Unpin { chat, message: id }
                } else {
                    Dialog::Pin { chat, message: id, more: false }
                };
                this.ask(dialog, window, cx);
            },
        )));
    }
    if menu.may_forward {
        let (message, may_hide, part) = (message.clone(), menu.may_copy, menu.whole.is_some());
        items.push(menu_item("forward", "menu_forward", "Переслать", scale).on_click(cx.listener(
            move |this, _, window, cx| {
                let Some(from) = this.selected else { return };
                let whole = this.chat(from).map(|chat| crate::media::album::members(&chat.messages, message.id));
                let messages = whole.filter(|m| !m.is_empty() && !part).unwrap_or(vec![message.clone()]);
                let parcel = Parcel { from, messages, nameless: false, may_hide };
                this.ask_forward(parcel, window, cx);
            },
        )));
    }
    if let Some(poll) = message.poll.as_ref().filter(|poll| !poll.closed) {
        let id = message.id;
        // The answer to a quiz is final.
        if poll.shows_results() && poll.quiz.is_none() {
            items.push(menu_item("unvote", "menu_retract_vote", "Отменить голос", scale).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    let Some(chat) = this.selected else { return };
                    this.take_vote_back(chat, id, cx);
                }),
            ));
        }
        if message.out {
            items.push(menu_item("end-poll", "menu_cancel", "Остановить опрос", scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    let Some(chat) = this.selected else { return };
                    this.ask(Dialog::StopPoll { chat, message: id }, window, cx);
                }),
            ));
        }
    }
    if let Some(gif) = message.media.clone().filter(|media| media.kind == MediaKind::Gif && !veiled) {
        items.push(menu_item("save-gif", "menu_gif", "Сохранить GIF", scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                this.save_gif(&gif, cx);
            },
        )));
    }
    if let Some(path) = film {
        items.push(menu_item("open", "menu_expand", "Открыть в плеере", scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                this.stop_playing(cx);
                cx.open_with_system(&path);
                cx.notify();
            },
        )));
    }
    if let Some(path) = file {
        items.push(
            menu_item("reveal", "menu_show_in_folder", "Показать в папке", scale).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    cx.reveal_path(&path);
                    cx.notify();
                }),
            ),
        );
    }
    if menu.for_self || menu.for_all {
        let (id, for_self, for_all) = (message.id, menu.for_self, menu.for_all);
        let part = menu.whole.is_some();
        items.push(
            menu_item("delete", "menu_delete", "Удалить", scale)
                .text_color(c("attentionButtonFg"))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let Some(chat) = this.selected else { return };
                    let choice = for_self && for_all;
                    let whole = this.chat(chat).map(|chat| crate::media::album::members(&chat.messages, id));
                    let whole = whole.unwrap_or_default().iter().map(|m| m.id).collect::<Vec<_>>();
                    let messages = if whole.is_empty() || part { vec![id] } else { whole };
                    let dialog = Dialog::Delete { chat, messages, revoke: !for_self, choice };
                    this.ask(dialog, window, cx);
                })),
        );
    }
    let id = message.id;
    if menu.may_choose {
        let words = t("lng_context_select_msg");
        items.push(menu_item("choose", "menu_select", words, scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                this.choose_message(id, false, cx);
            },
        )));
    }
    if menu.up_to {
        let words = t("lng_context_select_msg_bulk");
        items.push(menu_item("choose-up-to", "menu_select", words, scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                this.choose_up_to(id, cx);
            },
        )));
    }
    let reacted = crate::messages::reacted::entry(menu, scale, cx).filter(|_| kind == ChatKind::Group);
    items.extend(reacted.or_else(|| crate::messages::seen::entry(menu, scale, cx)));
    if menu.offered.is_empty() {
        return popup(menu.at, items, close);
    }
    let at = reactions::menu_corner(menu, items.len());
    let ([top, bottom], strip) = reactions::strip(menu, cx);
    let items = [top].into_iter().chain(items.into_iter().map(menu_stop)).chain([bottom]);
    div().child(popup_of(at, items.collect(), close)).child(strip).into_any_element()
}
