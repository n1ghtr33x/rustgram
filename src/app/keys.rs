//! The keys of the fields in one table, and the keys for moving between chats
//! and folders.

use crate::{kit::input, ui::Rustgram};
use gpui::{Action, App, Context, KeyBinding, KeyBindingContextPredicate, KeyDownEvent, Window};

/// A row of the table: the keys, the place where they work, what they do.
type Row = (&'static str, Option<&'static str>, Box<dyn Action>);

/// The keys of the fields. They are written as the English layout has them:
/// a sign means the key in that place, whatever the layout.
fn table() -> Vec<Row> {
    fn row(keys: &'static str, context: Option<&'static str>, action: impl Action) -> Row {
        (keys, context, Box::new(action))
    }
    let field = Some(input::CONTEXT);
    vec![
        row("backspace", field, input::Backspace),
        row("delete", field, input::Delete),
        row("left", field, input::Left),
        row("right", field, input::Right),
        row("up", field, input::Up),
        row("down", field, input::Down),
        row("shift-left", field, input::SelectLeft),
        row("shift-right", field, input::SelectRight),
        row("ctrl-a", field, input::SelectAll),
        row("ctrl-v", field, input::Paste),
        row("ctrl-c", field, input::Copy),
        // For text selected in messages when no field has the focus
        row("ctrl-c", None, input::Copy),
        row("ctrl-x", field, input::Cut),
        row("ctrl-b", field, input::Bold),
        row("ctrl-i", field, input::Italic),
        row("ctrl-u", field, input::Underline),
        row("ctrl-shift-x", field, input::Strike),
        row("ctrl-shift-m", field, input::Code),
        row("ctrl-shift-p", field, input::Spoiler),
        row("ctrl-k", field, input::MakeLink),
        row("ctrl-shift-n", field, input::Plain),
        row("ctrl-shift-.", field, input::Quote),
        row("ctrl-shift-k", field, input::CodeBlock),
        row("home", field, input::Home),
        row("end", field, input::End),
        row("enter", field, input::Submit),
        row("ctrl-enter", field, input::Send),
        row("shift-enter", field, input::Newline),
    ]
}

/// Binds the table, and again whenever the layout changes: what Windows calls
/// a key with a sign depends on the layout, so GPUI looks its name up anew.
pub fn bind(cx: &mut App) {
    load(cx);
    cx.on_keyboard_layout_change(|cx| {
        cx.clear_key_bindings();
        load(cx);
    })
    .detach();
}

fn load(cx: &mut App) {
    let bindings: Vec<_> = table()
        .into_iter()
        .map(|(keys, context, action)| {
            let context =
                context.map(|context| KeyBindingContextPredicate::parse(context).unwrap().into());
            // `true`: the keys are places on the English layout, not signs.
            KeyBinding::load(keys, action, context, true, None, cx).unwrap()
        })
        .collect();
    cx.bind_keys(bindings);
}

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
    use super::{beside, table};
    use gpui::Keystroke;
    use std::collections::HashSet;

    #[test]
    fn the_list_of_chats_has_no_end() {
        assert_eq!(beside(&[5, 6, 7], Some(5), 1), Some(6));
        assert_eq!(beside(&[5, 6, 7], Some(7), 1), Some(5));
        assert_eq!(beside(&[5, 6, 7], Some(5), -1), Some(7));
        assert_eq!(beside(&[5, 6, 7], None, 1), Some(5));
        assert_eq!(beside(&[5, 6, 7], Some(9), -1), Some(5));
        assert_eq!(beside(&[], Some(5), 1), None);
    }

    #[test]
    fn every_row_of_the_table_is_a_key_of_its_own() {
        let mut seen = HashSet::new();
        for (keys, context, _) in table() {
            let keystroke = Keystroke::parse(keys).expect(keys);
            assert!(seen.insert((context, keystroke)), "{keys} is in the table twice");
        }
    }
}
