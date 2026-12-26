//! Dragging pinned chats into another order.

use crate::{
    kit::emoji,
    telegram::model::ChatKind,
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    Context, Div, DragMoveEvent, FontWeight, Render, Stateful, Window, div, prelude::*, px,
};
use std::path::PathBuf;
use tdlib_rs::functions;

/// What follows the mouse: the row of the chat.
#[derive(Clone)]
pub struct Drag {
    id: i64,
    title: String,
    photo: Option<PathBuf>,
    width: f32,
    narrow: bool,
}

impl Render for Drag {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .relative()
            .w(px(self.width))
            .h(px(62.))
            .rounded(px(8.))
            .opacity(0.9)
            .bg(c("dialogsBgOver"))
            .shadow_lg()
            .child(
                avatar(self.id, &self.title, self.photo.as_ref(), 46.)
                    .absolute()
                    .left(px(10.))
                    .top(px(8.)),
            )
            .when(!self.narrow, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(68.))
                        .right(px(10.))
                        .top(px(22.))
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("dialogsNameFg"))
                        .child(emoji::text(&self.title)),
                )
            })
    }
}

/// The order after `id` was put before or after `target`.
pub fn moved(order: &[i64], id: i64, target: i64, after: bool) -> Vec<i64> {
    let mut new: Vec<i64> = order.iter().copied().filter(|other| *other != id).collect();
    match new.iter().position(|other| *other == target) {
        Some(at) if order.contains(&id) => new.insert(at + usize::from(after), id),
        _ => return order.to_vec(),
    }
    new
}

impl Rustgram {
    /// Makes the row of a pinned chat movable.
    pub fn movable(
        &self,
        row: Stateful<Div>,
        id: i64,
        width: f32,
        narrow: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let Some(chat) = self.chat(id) else { return row };
        let drag =
            Drag { id, title: chat.title.clone(), photo: chat.photo.clone(), width, narrow };
        let line = self.pin_over.filter(|(over, _)| *over == id && cx.has_active_drag());
        let view = cx.weak_entity();
        row.on_drag(drag, move |drag, _, _, cx| {
            let _ = view.update(cx, |this, _| this.pin_over = None);
            cx.new(|_| drag.clone())
        })
        .on_drag_move(cx.listener(move |this, event: &DragMoveEvent<Drag>, _, cx| {
            let at = event.event.position;
            if !event.bounds.contains(&at) {
                return;
            }
            let over = Some((id, at.y > event.bounds.center().y));
            if this.pin_over != over {
                this.pin_over = over;
                cx.notify();
            }
        }))
        .children(line.map(|(_, after)| {
            div()
                .absolute()
                .left(px(8.))
                .right(px(8.))
                .h(px(2.))
                .rounded_full()
                .bg(c("windowBgActive"))
                .map(|el| if after { el.bottom_0() } else { el.top_0() })
        }))
    }

    /// The mouse was let go over the list.
    pub fn drop_pinned(&mut self, drag: &Drag, cx: &mut Context<Self>) {
        cx.notify();
        let Some((target, after)) = self.pin_over.take() else { return };
        let folder = self.folder;
        let mut pinned: Vec<(i64, i64)> = self
            .chats
            .iter()
            .filter_map(|chat| match chat.lists.get(&folder) {
                Some((order, true)) => Some((*order, chat.id)),
                _ => None,
            })
            .collect();
        pinned.sort_by_key(|pin| std::cmp::Reverse(*pin));
        let old: Vec<i64> = pinned.iter().map(|(_, id)| *id).collect();
        let new = moved(&old, drag.id, target, after);
        if new == old {
            return;
        }
        // Telegram answers a little later with orders of its own.
        for ((order, _), id) in pinned.iter().zip(&new) {
            if let Some(chat) = self.chat_mut(*id) {
                chat.place(folder, *order, true);
            }
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let list = crate::telegram::td::list_of(folder);
        cx.spawn(async move |this, cx| {
            let Err(error) = functions::set_pinned_chats(list, new, client).await else { return };
            eprintln!("TDLib: {} {}", error.code, error.message);
            let _ = this.update(cx, |this, cx| {
                for (order, id) in pinned {
                    let still = |chat: &&mut crate::telegram::model::Chat| {
                        chat.lists.get(&folder).is_some_and(|(_, pinned)| *pinned)
                    };
                    if let Some(chat) = this.chat_mut(id).filter(still) {
                        chat.place(folder, order, true);
                    }
                }
                this.notify_user("Не удалось изменить порядок чатов".into(), cx);
            });
        })
        .detach();
    }

    /// Whether a chat is of that kind, for the search in all chats.
    pub fn is_kind(&self, chat: i64, kind: ChatKind) -> bool {
        self.chat(chat).is_some_and(|chat| chat.kind == kind)
    }
}

#[cfg(test)]
mod tests {
    use super::moved;

    #[test]
    fn a_chat_goes_before_or_after_another() {
        let order = [1, 2, 3, 4];
        assert_eq!(moved(&order, 4, 1, false), [4, 1, 2, 3]);
        assert_eq!(moved(&order, 1, 3, true), [2, 3, 1, 4]);
        assert_eq!(moved(&order, 1, 2, false), order);
        assert_eq!(moved(&order, 2, 2, true), order);
        // A chat that is not pinned stays out.
        assert_eq!(moved(&order, 9, 2, true), order);
        assert_eq!(moved(&order, 1, 9, true), order);
    }
}
