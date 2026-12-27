//! Several messages chosen at once, to forward, delete or copy them together.

use crate::{
    kit::boxes::Dialog,
    messages::forward::Parcel,
    kit::icons::icon,
    telegram::model::{self, Message, plural},
    kit::theme::c,
    ui::{Rustgram, RowContext},
};
use gpui::{ClickEvent, Context, FontWeight, Stateful, Window, div, prelude::*, px};
use std::collections::BTreeSet;
use tdlib_rs::{enums::MessageProperties, functions};

/// Telegram forwards no more than this at once.
const MOST: usize = 100;

#[derive(Clone, Default)]
pub struct Chosen {
    /// In the order of the chat
    pub ids: BTreeSet<i64>,
    /// Where a click with Shift begins
    last: i64,
}

/// What may be done with one message.
#[derive(Clone, Copy)]
struct Rights {
    alone: bool,
    all: bool,
    forward: bool,
    copy: bool,
}

/// Whether to delete for everyone, and whether that is for the user to choose.
/// Nothing if the messages cannot be deleted in the same way.
fn erasure(rights: &[Rights]) -> Option<(bool, bool)> {
    let alone = rights.iter().all(|right| right.alone);
    let all = rights.iter().all(|right| right.all);
    (alone || all).then_some((!alone, alone && all))
}

/// The messages as text, with their authors when there are several.
fn transcript(messages: &[Message]) -> String {
    let body = |message: &Message| {
        if message.text.is_empty() { message.preview() } else { message.text.clone() }
    };
    if let [message] = messages {
        return body(message);
    }
    let parts: Vec<String> = messages
        .iter()
        .map(|message| format!("{}, [{}]\n{}", message.sender, model::exact(message.date), body(message)))
        .collect();
    parts.join("\n\n")
}

impl Chosen {
    /// Adds or removes a message; with Shift, adds everything on the way to it.
    fn press(&mut self, id: i64, shift: bool, known: &[i64]) {
        let range = self.last.min(id)..=self.last.max(id);
        if shift && self.ids.contains(&self.last) {
            self.ids.extend(known.iter().filter(|id| range.contains(id)));
        } else if !self.ids.remove(&id) {
            self.ids.insert(id);
        }
        self.last = id;
    }
}

impl Rustgram {
    pub fn choose_message(&mut self, id: i64, shift: bool, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return };
        let thread = self.thread.as_ref().map(|thread| thread.root);
        let known: Vec<i64> = chat
            .messages
            .iter()
            .filter(|message| thread.is_none_or(|thread| message.thread == thread))
            .map(|message| message.id)
            .collect();
        let mut chosen = self.chosen.clone();
        chosen.press(id, shift, &known);
        // Pictures shown as one are chosen as one.
        let whole = |id: i64| crate::media::album::members(&chat.messages, id).into_iter().map(|m| m.id);
        if chosen.ids.contains(&id) {
            chosen.ids = chosen.ids.iter().flat_map(|id| whole(*id)).collect();
        } else {
            whole(id).for_each(|part| {
                chosen.ids.remove(&part);
            });
        }
        if chosen.ids.len() > MOST {
            self.notify_user(format!("За раз можно выбрать до {MOST} сообщений"), cx);
            return;
        }
        self.selecting.borrow_mut().clear();
        self.chosen = chosen;
        cx.notify();
    }

    /// Those of the chosen messages that still exist.
    fn chosen_messages(&self) -> Vec<Message> {
        let chat = self.selected.and_then(|id| self.chat(id));
        let messages = chat.into_iter().flat_map(|chat| &chat.messages);
        messages.filter(|message| self.chosen.ids.contains(&message.id)).cloned().collect()
    }

    /// Asks what may be done with the chosen messages and goes on with that.
    fn with_rights(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, i64, Vec<Message>, Vec<Rights>, &mut Window, &mut Context<Self>)
        + 'static,
    ) {
        let (Some(chat), messages) = (self.selected, self.chosen_messages()) else { return };
        if messages.is_empty() {
            self.chosen = Chosen::default();
            cx.notify();
            return;
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let own = self.can_write();
            let forward = self.chat(chat).is_some_and(|chat| chat.secret.is_none());
            let rights = Rights { alone: own, all: own, forward, copy: true };
            let rights = vec![rights; messages.len()];
            then(self, chat, messages, rights, window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let mut rights = Vec::new();
            for message in &messages {
                let found = functions::get_message_properties(chat, message.id, client).await;
                rights.push(match found {
                    Ok(MessageProperties::MessageProperties(found)) => Rights {
                        alone: found.can_be_deleted_only_for_self,
                        all: found.can_be_deleted_for_all_users,
                        forward: found.can_be_forwarded,
                        copy: found.can_be_copied,
                    },
                    Err(_) => Rights { alone: false, all: false, forward: false, copy: false },
                });
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // The user may have gone elsewhere or changed the choice.
                let same = messages.iter().all(|m| this.chosen.ids.contains(&m.id));
                if this.selected == Some(chat) && same {
                    then(this, chat, messages, rights, window, cx);
                }
            });
        })
        .detach();
    }

    fn forward_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_rights(window, cx, |this, from, messages, rights, window, cx| {
            if rights.iter().any(|right| !right.forward) {
                this.notify_user("Среди выбранных есть то, что нельзя переслать".into(), cx);
                return;
            }
            let may_hide = rights.iter().all(|right| right.copy);
            let parcel = Parcel { from, messages, nameless: false, may_hide };
            this.ask_forward(parcel, window, cx);
        });
    }

    pub fn delete_chosen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.with_rights(window, cx, |this, chat, messages, rights, window, cx| {
            let Some((revoke, choice)) = erasure(&rights) else {
                this.notify_user("Среди выбранных есть то, что нельзя удалить".into(), cx);
                return;
            };
            let messages = messages.iter().map(|message| message.id).collect();
            this.ask(Dialog::Delete { chat, messages, revoke, choice }, window, cx);
        });
    }

    pub fn copy_chosen(&mut self, cx: &mut Context<Self>) {
        let text = transcript(&self.chosen_messages());
        self.chosen = Chosen::default();
        self.copy_text(text, cx);
    }

    /// Takes the place of the top bar while messages are chosen.
    pub fn chosen_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<gpui::Div> {
        if self.chosen.ids.is_empty() {
            return None;
        }
        let count = self.chosen_messages().len();
        let button = |id: &'static str, label: &'static str| {
            div()
                .id(id)
                .flex_none()
                .h(px(34.))
                .px(px(14.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .whitespace_nowrap()
                .font_weight(FontWeight::SEMIBOLD)
                .bg(c("activeButtonBg"))
                .text_color(c("activeButtonFg"))
                .hover(|s| s.bg(c("activeButtonBgOver")))
                .child(label)
                .child(count.to_string())
        };
        let small = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .flex_none()
                .size(px(40.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(icon(name, c("menuIconFg"), scale))
        };
        Some(
            div()
                .size_full()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .child(button("forward-chosen", "ПЕРЕСЛАТЬ").on_click(
                    cx.listener(|this, _, window, cx| this.forward_chosen(window, cx)),
                ))
                .child(button("delete-chosen", "УДАЛИТЬ").on_click(
                    cx.listener(|this, _, window, cx| this.delete_chosen(window, cx)),
                ))
                .child(
                    small("copy-chosen", "menu_copy")
                        .on_click(cx.listener(|this, _, _, cx| this.copy_chosen(cx))),
                )
                .child(div().flex_1())
                .child(small("drop-chosen", "info_close").on_click(cx.listener(|this, _, _, cx| {
                    this.chosen = Chosen::default();
                    cx.notify();
                }))),
        )
    }
}

/// Lies over a message while the user chooses, so that a click anywhere counts.
pub fn cover(id: i64, row: &RowContext) -> Option<Stateful<gpui::Div>> {
    let chosen = row.chosen.as_ref()?.contains(&id);
    let view = row.view.clone();
    let color = c("windowBgActive");
    Some(
        div()
            .id(("choose", id as u64))
            .absolute()
            .inset_0()
            .block_mouse_except_scroll()
            .cursor_pointer()
            .when(chosen, |el| el.bg(color.opacity(0.22)))
            .when(!chosen, |el| el.hover(|s| s.bg(color.opacity(0.06))))
            .on_click(move |event: &ClickEvent, _, cx| {
                cx.stop_propagation();
                let shift = event.modifiers().shift;
                let _ = view.update(cx, |this, cx| this.choose_message(id, shift, cx));
            }),
    )
}

/// How a question names so many messages.
pub fn messages(count: usize) -> String {
    match count {
        1 => "это сообщение".into(),
        n => format!("{n} {}", plural(n as i32, ["сообщение", "сообщения", "сообщений"])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_takes_everything_between() {
        let known = [1, 2, 3, 5, 8];
        let ids = |chosen: &Chosen| chosen.ids.iter().copied().collect::<Vec<_>>();
        let mut chosen = Chosen::default();
        // There is nothing to begin from yet.
        chosen.press(5, true, &known);
        assert_eq!(ids(&chosen), [5]);
        chosen.press(2, true, &known);
        assert_eq!(ids(&chosen), [2, 3, 5]);
        chosen.press(3, false, &known);
        assert_eq!(ids(&chosen), [2, 5]);
        // The last one was taken away, so it begins nothing.
        chosen.press(8, true, &known);
        assert_eq!(ids(&chosen), [2, 5, 8]);
    }

    #[test]
    fn all_are_deleted_in_one_way() {
        let right = |alone, all| Rights { alone, all, forward: true, copy: true };
        assert_eq!(erasure(&[right(true, true), right(true, true)]), Some((false, true)));
        assert_eq!(erasure(&[right(true, true), right(true, false)]), Some((false, false)));
        assert_eq!(erasure(&[right(false, true), right(true, true)]), Some((true, false)));
        assert_eq!(erasure(&[right(false, true), right(true, false)]), None);
        assert_eq!(erasure(&[right(false, false)]), None);
    }

    #[test]
    fn questions_count_messages() {
        assert_eq!(messages(1), "это сообщение");
        assert_eq!(messages(3), "3 сообщения");
        assert_eq!(messages(21), "21 сообщение");
    }
}
