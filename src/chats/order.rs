//! The order of the pinned chats, and how a dragged thing changes it.

use crate::kit::lang::t;
use crate::{telegram::model::ChatKind, ui::Rustgram};
use gpui::Context;
use tdlib_rs::functions;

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
    /// The pinned chats of a folder from the first one, with their numbers
    fn pinned_in(&self, folder: i32) -> Vec<(i64, i64)> {
        let mut pinned: Vec<(i64, i64)> = self
            .chats
            .iter()
            .filter_map(|chat| match chat.lists.get(&folder) {
                Some((order, true)) => Some((*order, chat.id)),
                _ => None,
            })
            .collect();
        pinned.sort_by_key(|pin| std::cmp::Reverse(*pin));
        pinned
    }

    /// The pinned chats of the open folder
    pub fn pinned_here(&self) -> Vec<i64> {
        self.pinned_in(self.folder).into_iter().map(|(_, id)| id).collect()
    }

    /// Puts the pinned chats of a folder into another order. `new` has the
    /// same chats, or nothing changes: savePinnedOrder.
    pub fn set_pinned_order(&mut self, folder: i32, new: Vec<i64>, cx: &mut Context<Self>) {
        let pinned = self.pinned_in(folder);
        let old: Vec<i64> = pinned.iter().map(|(_, id)| *id).collect();
        if new == old || new.len() != old.len() || !new.iter().all(|id| old.contains(id)) {
            return;
        }
        cx.notify();
        // Telegram answers a little later with orders of its own.
        for ((order, _), id) in pinned.iter().zip(&new) {
            if let Some(chat) = self.chat_mut(*id) {
                chat.place(folder, *order, true);
            }
        }
        let Some(client) = self.client() else { return };
        let list = crate::telegram::td::list_of(folder);
        cx.spawn(async move |this, cx| {
            let Err(error) = functions::set_pinned_chats(list, new, client).await else { return };
            eprintln!("TDLib: {} {}", error.code, error.message);
            let _ = this.update(cx, |this, cx| {
                // Another account may be open by now.
                if this.client() != Some(client) {
                    return;
                }
                for (order, id) in pinned {
                    let still = |chat: &&mut crate::telegram::model::Chat| {
                        chat.lists.get(&folder).is_some_and(|(_, pinned)| *pinned)
                    };
                    if let Some(chat) = this.chat_mut(id).filter(still) {
                        chat.place(folder, order, true);
                    }
                }
                this.notify_user(t("own_could_not_change_the_order").into(), cx);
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
