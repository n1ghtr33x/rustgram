//! Keys for moving between chats and folders.

use crate::ui::Rustgram;
use gpui::{Context, KeyDownEvent, Window};

/// The neighbour in a list, which begins anew after its end
fn beside(list: &[i64], now: Option<i64>, step: isize) -> Option<i64> {
    let at = now.and_then(|now| list.iter().position(|id| *id == now));
    let next = match at {
        Some(at) => (at as isize + step).rem_euclid(list.len() as isize) as usize,
        None => 0,
    };
    list.get(next).copied()
}

impl Rustgram {
    /// Returns whether the key was used.
    pub fn chat_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let held = event.keystroke.modifiers;
        if held.control
            && !held.alt
            && !held.shift
            && event.keystroke.key == "l"
            && self.layout.lock.is_some()
        {
            self.ask_lock(cx);
            return true;
        }
        let busy = self.dialog.is_some()
            || self.settings.is_some()
            || !self.photos.is_empty()
            || !self.articles.is_empty()
            || self.login.is_some();
        let key = event.keystroke.key.as_str();
        if busy || held.platform {
            return false;
        }
        if held.control && !held.alt && key == "tab" {
            self.step_chat(if held.shift { -1 } else { 1 }, window, cx);
        } else if held.alt && !held.control && !held.shift && matches!(key, "up" | "down") {
            self.step_chat(if key == "up" { -1 } else { 1 }, window, cx);
        } else if held.control && !held.alt && !held.shift && matches!(key, "up" | "down") {
            self.step_reply(key == "up", window, cx);
        } else if held.control && !held.alt && !held.shift && key == "0" {
            self.open_peer(self.me, window, cx);
        } else if held.control
            && !held.alt
            && !held.shift
            && let Some(number @ 1..=9) = key.parse::<usize>().ok()
        {
            let Some(folder) = self.folders.get(number - 1) else { return false };
            self.folder = folder.id;
            self.forums.open = None;
            cx.notify();
        } else {
            return false;
        }
        true
    }

    fn step_chat(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) {
        let chats: Vec<i64> = self.visible_chats(cx).iter().map(|chat| chat.id).collect();
        let Some(id) = beside(&chats, self.selected, step) else { return };
        if self.selected != Some(id) {
            self.open(id, window, cx);
        }
    }

    /// Answers the message before the one that is being answered, or after it.
    fn step_reply(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return };
        let root = self.thread.as_ref().map(|thread| thread.root);
        let shown = || {
            chat.messages
                .iter()
                .filter(|m| m.service.is_none() && root.is_none_or(|root| m.thread == root))
        };
        let next = match (&self.reply_to, up) {
            (None, true) => shown().next_back(),
            (None, false) => return,
            (Some(now), true) => shown().rfind(|m| m.id < now.id),
            (Some(now), false) => shown().find(|m| m.id > now.id),
        };
        match next.cloned() {
            Some(message) => {
                let id = message.id;
                self.start_reply(message, window, cx);
                if self.reply_to.is_some() {
                    self.jump_to(id, cx);
                }
            }
            // Below the last one there is nothing to answer.
            None if !up => self.reply_to = None,
            None => {}
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::beside;

    #[test]
    fn the_list_of_chats_has_no_end() {
        assert_eq!(beside(&[5, 6, 7], Some(5), 1), Some(6));
        assert_eq!(beside(&[5, 6, 7], Some(7), 1), Some(5));
        assert_eq!(beside(&[5, 6, 7], Some(5), -1), Some(7));
        assert_eq!(beside(&[5, 6, 7], None, 1), Some(5));
        assert_eq!(beside(&[5, 6, 7], Some(9), -1), Some(5));
        assert_eq!(beside(&[], Some(5), 1), None);
    }
}