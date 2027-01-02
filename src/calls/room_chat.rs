//! What people write to each other in the call of a group.

use crate::kit::lang::{say, t};
use crate::{
    kit::emoji,
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::theme::{self, c},
    messages::quick::CHOICES,
    stickers::{
        panel::{CATEGORIES, EMOJI_COLUMNS, EMOJI_HEIGHT, EmojiRow},
        panel_find::all_emoji,
    },
    ui::Rustgram,
};
use gpui::{
    Context, Div, Entity, Focusable, FontWeight, ListAlignment, ListState, MouseButton, Stateful, Window, div, list,
    prelude::*, px, relative,
};
use std::rc::Rc;
use tdlib_rs::{enums::MessageSender, functions, types};

/// Older ones go away.
const KEPT: usize = 100;

#[derive(Clone, Debug, PartialEq)]
pub struct Word {
    pub id: i32,
    pub who: i64,
    pub text: String,
}

fn add(words: &mut Vec<Word>, word: Word) {
    match words.iter_mut().find(|old| old.id == word.id) {
        Some(old) => *old = word,
        None => words.push(word),
    }
    let extra = words.len().saturating_sub(KEPT);
    words.drain(..extra);
}

impl Rustgram {
    pub fn room_field(&mut self, cx: &mut Context<Self>) -> Entity<TextInput> {
        let field = cx.new(|cx| TextInput::new(t("lng_credits_box_history_entry_message"), cx));
        cx.subscribe(&field, |this, _, event, cx| match event {
            InputEvent::Submitted => this.say_in_room(cx),
            InputEvent::Changed => cx.notify(),
            _ => {}
        })
        .detach();
        field
    }

    fn say_in_room(&mut self, cx: &mut Context<Self>) {
        let Some(group) = &mut self.group else { return };
        group.smiles = None;
        let text = group.field.read(cx).text().trim().to_string();
        if !text.is_empty() {
            self.send_in_room(text, cx);
        }
    }

    /// Sends what was typed, or an emoji alone, which is a reaction there.
    fn send_in_room(&mut self, text: String, cx: &mut Context<Self>) {
        let Some(group) = &self.group else { return };
        let (room, field) = (group.room, group.field.clone());
        let Some(client) = self.client() else {
            field.update(cx, |field, cx| field.set("", cx));
            let id = group.words.last().map_or(1, |word| word.id + 1);
            let who = self.me;
            self.hear_word(room, Word { id, who, text }, cx);
            return;
        };
        let words = types::FormattedText { text: text.clone(), entities: Vec::new() };
        cx.spawn(async move |this, cx| {
            let sent = functions::send_group_call_message(room, words, 0, client).await;
            let _ = this.update(cx, |this, cx| match sent {
                // Something else may have been typed since.
                Ok(()) => field.update(cx, |field, cx| {
                    if field.text().trim() == text {
                        field.set("", cx);
                    }
                }),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_not_sent", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    pub fn on_room_word(&mut self, room: i32, message: types::GroupCallMessage, cx: &mut Context<Self>) {
        let who = match message.sender_id {
            MessageSender::User(user) => user.user_id,
            MessageSender::Chat(chat) => chat.chat_id,
        };
        self.hear_word(room, Word { id: message.message_id, who, text: message.text.text }, cx);
    }

    pub fn hear_word(&mut self, room: i32, word: Word, cx: &mut Context<Self>) {
        let Some(group) = self.group.as_mut().filter(|group| group.room == room) else { return };
        add(&mut group.words, word);
        group.scroll.scroll_to_bottom();
        cx.notify();
    }

    pub fn drop_room_words(&mut self, room: i32, ids: &[i32], cx: &mut Context<Self>) {
        let Some(group) = self.group.as_mut().filter(|group| group.room == room) else { return };
        group.words.retain(|word| !ids.contains(&word.id));
        cx.notify();
    }

    pub fn room_word_failed(&mut self, room: i32, id: i32, error: &types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        self.drop_room_words(room, &[id], cx);
        self.notify_user(say("own_not_sent", &[("message", &error.message)]), cx);
    }

    pub fn toggle_room_words(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(group) = &mut self.group else { return };
        group.more = None;
        let room = group.room;
        let Some(info) = self.rooms.get_mut(&room) else { return };
        let on = !info.words;
        match client {
            Some(client) => {
                let request = functions::toggle_group_call_are_messages_allowed(room, on, client);
                self.attempt(t("own_could_not_change_the_setting"), cx, request);
            }
            None => (info.words, info.may_write) = (on, on),
        }
        cx.notify();
    }

    /// The button of the emoji
    fn toggle_smiles(&mut self, cx: &mut Context<Self>) {
        let recent = self.recent_emoji();
        let Some(group) = &mut self.group else { return };
        group.smiles = match group.smiles.take() {
            Some(_) => None,
            None => {
                let (rows, _) = all_emoji(&recent, &CATEGORIES);
                let list = ListState::new(rows.len(), ListAlignment::Top, px(200.));
                group.scroll.scroll_to_bottom();
                Some((Rc::new(rows), list))
            }
        };
        cx.notify();
    }

    fn room_smiles(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let (rows, state) = self.group.as_ref()?.smiles.clone()?;
        let this = cx.weak_entity();
        let list = list(state, move |at, _, _| match rows.get(at) {
            Some(EmojiRow::Header(name)) => {
                let head = div().h(px(33.)).pl(px(7.)).pt(px(10.)).font_weight(FontWeight::SEMIBOLD);
                head.text_color(c("windowSubTextFg")).child(name.clone()).into_any_element()
            }
            Some(EmojiRow::Cells(cells)) => {
                let cells = cells.iter().map(|&index| {
                    let this = this.clone();
                    cell(("room-smile", index as u64), scale, index).w(relative(1. / EMOJI_COLUMNS as f32)).on_click(
                        move |_, window, cx| {
                            let _ = this.update(cx, |this, cx| {
                                let Some(group) = &this.group else { return };
                                let field = group.field.clone();
                                field.update(cx, |field, cx| field.insert(emoji::symbol(index), window, cx));
                                window.focus(&field.focus_handle(cx), cx);
                            });
                        },
                    )
                });
                div().w_full().flex().children(cells).into_any_element()
            }
            _ => div().into_any_element(),
        });
        Some(div().flex_none().h(px(200.)).px(px(10.)).border_t_1().border_color(c("shadowFg")).child(list.size_full()))
    }

    /// The messages and the field under the list of people
    pub fn room_words(&self, may_write: bool, scale: f32, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let group = self.group.as_ref()?;
        if group.words.is_empty() && !may_write {
            return None;
        }
        let rows: Vec<_> = group
            .words
            .iter()
            .map(|word| {
                let name = if word.who == self.me { t("lng_from_you").into() } else { self.member_name(word.who) };
                div()
                    .px(px(18.))
                    .py(px(3.))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(theme::accent_name(theme::accent(word.who)))
                            .child(emoji::text(&name)),
                    )
                    .child(emoji::text(&word.text))
            })
            .collect();
        let empty = group.field.read(cx).text().trim().is_empty();
        // ReactionPanel: while the field has the focus and nothing in it
        let quick = (may_write && empty && group.smiles.is_none() && group.field.focus_handle(cx).is_focused(window)).then(|| {
            let cells = CHOICES.iter().take(EMOJI_COLUMNS).filter_map(|symbol| emoji::isolated(symbol)?.first().copied());
            let cells = cells.map(|index| {
                cell(("room-react", index as u64), scale, index).flex_1().on_click(cx.listener(move |this, _, _, cx| {
                    this.send_in_room(emoji::symbol(index).into(), cx)
                }))
            });
            // The field keeps the focus, or the row would be gone before the click.
            let row = div().flex().px(px(10.)).children(cells);
            row.on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
        });
        let open = group.smiles.is_some();
        Some(
            div()
                .flex_none()
                .border_t_1()
                .border_color(c("shadowFg"))
                .when(!rows.is_empty(), |el| {
                    el.child(
                        div()
                            .id("room-words")
                            .max_h(px(if open { 80. } else { 170. }))
                            .py(px(5.))
                            .overflow_y_scroll()
                            .track_scroll(&group.scroll)
                            .children(rows),
                    )
                    .child(crate::kit::scroll::bar(&group.scroll))
                })
                .children(self.room_smiles(scale, cx).filter(|_| may_write))
                .children(quick)
                .when(may_write, |el| {
                    el.child(
                        div()
                            .pl(px(18.))
                            .pr(px(6.))
                            .min_h(px(42.))
                            .flex()
                            .items_center()
                            .cursor_text()
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(|this, _, window, cx| {
                                    if let Some(group) = &this.group {
                                        window.focus(&group.field.focus_handle(cx), cx);
                                    }
                                }),
                            )
                            .child(div().flex_1().min_w_0().child(group.field.clone()))
                            .child(
                                div()
                                    .id("room-smiles")
                                    .flex_none()
                                    .size(px(36.))
                                    .relative()
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(icon(
                                        "chat_input_smile_face",
                                        c(if open { "windowActiveTextFg" } else { "historyComposeIconFg" }),
                                        scale,
                                    ))
                                    .child(div().absolute().size(px(20.)).rounded_full().border(px(1.5)).border_color(c(
                                        if open { "windowActiveTextFg" } else { "historyComposeIconFg" },
                                    )))
                                    .on_click(cx.listener(|this, _, _, cx| this.toggle_smiles(cx))),
                            )
                            .when(!empty, |el| {
                                el.child(
                                    div()
                                        .id("room-say")
                                        .flex_none()
                                        .size(px(36.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .cursor_pointer()
                                        .child(icon("chat_input_send", c("historySendIconFg"), scale))
                                        .on_click(cx.listener(|this, _, _, cx| this.say_in_room(cx))),
                                )
                            }),
                    )
                }),
        )
    }
}

fn cell(id: (&'static str, u64), scale: f32, index: u16) -> Stateful<Div> {
    let cell = div().id(id).h(px(EMOJI_HEIGHT)).flex().items_center().justify_center().rounded(px(6.));
    cell.cursor_pointer().hover(|s| s.bg(c("windowBgOver"))).child(emoji::picture(index, 24., scale))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_come_once_and_old_ones_go() {
        let word = |id, text: &str| Word { id, who: 1, text: text.into() };
        let mut words = Vec::new();
        add(&mut words, word(1, "a"));
        add(&mut words, word(1, "b"));
        assert_eq!(words, [word(1, "b")]);
        for id in 2..=KEPT as i32 + 1 {
            add(&mut words, word(id, "c"));
        }
        assert_eq!(words.len(), KEPT);
        assert_eq!(words[0].id, 2);
    }
}
