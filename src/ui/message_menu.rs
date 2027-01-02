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
        menu.picked = menu.picked.or_else(|| self.speech_picked());
        let range = self.selecting.borrow().picked_range(key, &menu.message.text);
        let secret = self.chat(key.0).is_some_and(|chat| chat.secret.is_some());
        // selectedQuote: words of a translation are no words of the message.
        let own = self.message(key.0, key.1).is_none_or(|message| self.translated_text(key.0, message).is_none());
        menu.quoted = range
            .filter(|_| !secret && own)
            .and_then(|range| crate::messages::quotes::Quoted::new(&menu.message, range));
        let secret = secret || menu.message.vanishes || menu.message.deletes;
        let whole = Some(&menu.message.text).filter(|_| menu.message.service.is_none());
        menu.foreign = menu.picked.as_ref().or(whole).filter(|_| !secret).cloned();
        menu.foreign = menu.foreign.filter(|text| crate::messages::translate::is_foreign(text));
        menu.link = self.selecting.borrow().link(key);
        // Here it tells whether it is hidden still.
        if let Some(media) = menu.message.media.as_mut().filter(|media| media.veiled) {
            media.veiled = self.selecting.borrow().veil(rich::secret(key, media.file)) == 1.;
        }
        // HistoryItem::allowsEdit for a checklist, which has a box of its own:
        // the usual edit_time_limit is two days, and none in the user's notes.
        let own = menu.message.out && menu.message.origin.is_none() && menu.message.way == model::Way::Sent;
        let young = model::now() - menu.message.date < 2 * 86400 || key.0 == self.me;
        if menu.message.tasks.is_some() && own && young {
            menu.edit = Some(Written::default());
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
                may_offer: false,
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

impl Rustgram {
    /// The menu of the message that the chat has gone to and still marks, or
    /// it closes: PopupAtHighlightedMessage. It opens beside the bubble.
    /// ponytail: how large a menu is, is known only when it is drawn, so its
    /// width is guessed, and it never opens above the bubble.
    pub fn key_marked_menu(&mut self, cx: &mut Context<Self>) -> bool {
        const WIDTH: f32 = 230.;
        // historyFastShareLeft and historyMessageMenuVerticalSkip
        const BESIDE: f32 = 13.;
        const BELOW: f32 = 9.;
        if self.menu.take().is_some() {
            cx.notify();
            return true;
        }
        let (Some(chat), Some((id, start))) = (self.selected, self.flash) else { return false };
        if crate::messages::history::marked(start, self.bar.shown.part.is_some()).0 == 0. {
            return false;
        }
        let shown = &self.bar.shown;
        let body = shown.bodies.borrow().get(&id).or(shown.parts.borrow().get(&id)).copied();
        let (Some(body), Some(message)) = (body, self.message(chat, id).cloned()) else { return false };
        let view = self.list.viewport_bounds();
        let left = (body.left() - px(BESIDE + WIDTH)).max(px(0.));
        let right = body.right() + px(BESIDE);
        let (fits_left, fits_right) = (left > view.left(), right + px(WIDTH) <= view.right());
        let top = body.top().max(view.top());
        let at = match (fits_left, fits_right) {
            (true, right) if !right || message.out => gpui::point(left, top),
            (_, true) => gpui::point(right, top),
            _ => gpui::point(body.center().x - px(WIDTH / 2.), body.bottom() + px(BELOW)),
        };
        // As it is on the screen, which may be a translation
        let message = self.chat(chat).map_or(message.clone(), |chat| self.translated_message(chat, &message));
        self.open_menu(at, message, None, cx);
        true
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
        if reactions::on_strip(cx.entity_id(), event.position) {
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
        let words = t("lng_context_copy_selected");
        let item = menu_item("copy-picked", "menu_copy", words, scale);
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.copy_text(picked.clone(), cx);
        })));
    }
    if let Some(link) = menu.link.as_ref().and_then(Link::address) {
        let words = t("lng_auction_menu_copy_link");
        let item = menu_item("copy-link", "menu_copy", words, scale);
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.copy_text(link.clone(), cx);
        })));
    }
    if let Some(quoted) = menu.quoted.clone().filter(|_| can_reply) {
        let message = message.clone();
        let words = t("own_quote");
        items.push(menu_item("quote", "menu_quote", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                this.start_quote(message.clone(), quoted.clone(), window, cx);
            },
        )));
    }
    if message.way == model::Way::Failed {
        let id = message.id;
        let words = t("own_send_again");
        items.push(menu_item("again", "menu_restore", words, scale).on_click(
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
        let words = t("own_transcribe");
        items.push(menu_item("speech", "menu_edit", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                this.recognize(id, window, cx);
            },
        )));
    }
    if can_reply {
        let message = message.clone();
        let words = t("lng_context_reply_msg");
        items.push(menu_item("reply", "menu_reply", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                // HistoryWidget::replyToMessage: with Ctrl in another chat
                match window.modifiers().control {
                    true => this.passing_answer(message.clone(), window, cx),
                    false => this.start_reply(message.clone(), window, cx),
                }
            },
        )));
    }
    if let Some(text) = menu.edit.clone() {
        let message = message.clone();
        let words = t("lng_article_button_edit");
        items.push(menu_item("edit", "menu_edit", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                if let (Some(chat), Some(_)) = (this.selected, &message.tasks) {
                    return this.edit_tasks(chat, message.id, window, cx);
                }
                this.start_edit(message.clone(), &text, window, cx);
            },
        )));
    }
    // HistoryInner: what only tells of an event is not copied.
    if !message.text.is_empty() && message.service.is_none() && !menu.kept {
        let text = message.text.clone();
        let words = t("lng_context_copy_text");
        items.push(menu_item("copy", "menu_copy", words, scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                crate::app::hidden::copy(cx, ClipboardItem::new_string(text.clone()));
                cx.notify();
            },
        )));
    }
    if let Some(text) = menu.foreign.clone() {
        let (id, part) = (message.id, menu.picked.is_some());
        let words = t("lng_bot_languages_translate_button");
        items.push(menu_item("translate", "menu_translate", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                this.menu = None;
                this.translate(id, text.clone(), part, window, cx);
            },
        )));
    }
    let sticker = message.media.as_ref().is_some_and(|media| media.kind == MediaKind::Sticker);
    let saved = file.clone().filter(|_| !sticker).or(picture.clone()).filter(|_| menu.may_save);
    if let Some(path) = picture.filter(|_| menu.may_save) {
        let words = t("lng_context_copy_image");
        let item = menu_item("copy-picture", "menu_copy", words, scale);
        items.push(item.on_click(cx.listener(move |this, _, _, cx| {
            this.menu = None;
            this.copy_picture(path.clone(), cx);
            cx.notify();
        })));
    }
    if let Some(path) = saved {
        let words = t("lng_context_save_audio");
        let item = menu_item("save-as", "menu_download", words, scale);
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
            if pinned { ("menu_unpin", t("lng_context_unpin_from_top")) } else { ("menu_pin", t("lng_context_pin_msg")) };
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
        let words = t("lng_context_forward_msg");
        items.push(menu_item("forward", "menu_forward", words, scale).on_click(cx.listener(
            move |this, _, window, cx| {
                let Some(from) = this.selected else { return };
                let whole = this.chat(from).map(|chat| crate::media::album::members(&chat.messages, message.id));
                let messages = whole.filter(|m| !m.is_empty() && !part).unwrap_or(vec![message.clone()]);
                let parcel = Parcel { from, messages, nameless: false, may_hide, at: None };
                this.ask_forward(parcel, window, cx);
            },
        )));
    }
    if let Some(poll) = message.poll.as_ref().filter(|poll| !poll.closed) {
        let id = message.id;
        // The answer to a quiz is final.
        if poll.shows_results() && poll.quiz.is_none() {
            let words = t("lng_polls_retract");
            items.push(menu_item("unvote", "menu_retract_vote", words, scale).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    let Some(chat) = this.selected else { return };
                    this.take_vote_back(chat, id, cx);
                }),
            ));
        }
        if message.out {
            let words = t("lng_polls_stop");
            items.push(menu_item("end-poll", "menu_cancel", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    let Some(chat) = this.selected else { return };
                    this.ask(Dialog::StopPoll { chat, message: id }, window, cx);
                }),
            ));
        }
    }
    let saves = !veiled && !menu.kept && !message.vanishes;
    if let Some(gif) = message.media.clone().filter(|media| media.kind == MediaKind::Gif && saves) {
        let words = t("own_save_the_gif");
        items.push(menu_item("save-gif", "menu_gif", words, scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                this.save_gif(&gif, cx);
            },
        )));
    }
    if let Some(path) = film {
        let words = t("own_open_in_the_player");
        items.push(menu_item("open", "menu_expand", words, scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                this.stop_playing(cx);
                crate::app::files::mark_if_came(&path);
                cx.open_with_system(&path);
                cx.notify();
            },
        )));
    }
    // What may not be saved goes to no other program either.
    if let Some(path) = file.clone().filter(|_| menu.may_save && !sticker && !menu.kept && !message.vanishes) {
        let words = t("lng_media_open_with");
        items.push(menu_item("open-with", "menu_new_window", words, scale).on_click(cx.listener(
            move |this, event: &gpui::ClickEvent, _, cx| {
                this.menu = None;
                this.programs_ask(path.clone(), event.position(), cx);
                cx.notify();
            },
        )));
    }
    if let Some(path) = file {
        let words = t("own_show_in_folder");
        items.push(
            menu_item("reveal", "menu_show_in_folder", words, scale).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.menu = None;
                    crate::app::files::reveal(&path, cx);
                    cx.notify();
                }),
            ),
        );
    }
    if menu.for_self || menu.for_all {
        let (id, for_self, for_all) = (message.id, menu.for_self, menu.for_all);
        let part = menu.whole.is_some();
        let words = t("lng_box_delete");
        items.push(
            menu_item("delete", "menu_delete", words, scale)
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
        let part = menu.whole.is_some();
        let words = t("lng_context_select_msg");
        items.push(menu_item("choose", "menu_select", words, scale).on_click(cx.listener(
            move |this, _, _, cx| {
                this.menu = None;
                match part {
                    true => this.choose_part(id, cx),
                    false => this.choose_message(id, false, cx),
                }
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
    let at = reactions::menu_corner(cx.entity_id(), menu, items.len());
    let ([top, bottom], strip) = reactions::strip(menu, cx);
    let items = [top].into_iter().chain(items.into_iter().map(menu_stop)).chain([bottom]);
    div().child(popup_of(at, items.collect(), close)).child(strip).into_any_element()
}
