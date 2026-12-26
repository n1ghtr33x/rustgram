//! Every key combination in one table, and what the keys of the window do.

use crate::{kit::input, ui::Rustgram};
use gpui::{Action, App, Context, Focusable, KeyBinding, KeyBindingContextPredicate, Window};

/// What a key combination asks the window for.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Command {
    Lock,
    /// The chat after this one or before it.
    Chat(isize),
    /// The same by Ctrl+Tab, which the suggestions over the field take first.
    Tab(isize),
    /// Answers the message above, or else the one below.
    Reply(bool),
    Saved,
    /// By its place in the list.
    Folder(usize),
    Search,
}

/// A command on its way from the keys to the window.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = keys, no_json)]
pub struct Key(pub Command);

/// The keys of the window: they work wherever the focus is.
const KEYS: &[(&str, Command)] = &[
    ("ctrl-l", Command::Lock),
    ("ctrl-tab", Command::Tab(1)),
    ("ctrl-shift-tab", Command::Tab(-1)),
    ("alt-down", Command::Chat(1)),
    ("alt-up", Command::Chat(-1)),
    ("ctrl-up", Command::Reply(true)),
    ("ctrl-down", Command::Reply(false)),
    ("ctrl-0", Command::Saved),
    ("ctrl-1", Command::Folder(0)),
    ("ctrl-2", Command::Folder(1)),
    ("ctrl-3", Command::Folder(2)),
    ("ctrl-4", Command::Folder(3)),
    ("ctrl-5", Command::Folder(4)),
    ("ctrl-6", Command::Folder(5)),
    ("ctrl-7", Command::Folder(6)),
    ("ctrl-8", Command::Folder(7)),
    ("ctrl-9", Command::Folder(8)),
    ("ctrl-f", Command::Search),
];

/// A row of the table: the keys, the place where they work, what they do.
type Row = (&'static str, Option<&'static str>, Box<dyn Action>);

/// Every key combination of the program. The keys are written as the English
/// layout has them: a sign means the key in that place, whatever the layout.
fn table() -> Vec<Row> {
    fn row(keys: &'static str, context: Option<&'static str>, action: impl Action) -> Row {
        (keys, context, Box::new(action))
    }
    let field = Some(input::CONTEXT);
    let mut table: Vec<Row> = vec![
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
    ];
    // For the time being: the keys that the field has added itself.
    table.extend(input::keys().into_iter().map(|(keys, action)| (keys, field, action)));
    table.extend(KEYS.iter().map(|(keys, command)| row(keys, None, Key(*command))));
    table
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
    /// Returns whether the command was done. The keys of a refused one go on
    /// to the listeners of the window, as before there was a table.
    pub fn run(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The suggestions over the field take Tab first, whatever is held with it.
        if matches!(command, Command::Tab(_))
            && self.composer.focus_handle(cx).is_focused(window)
            && self.take_hint(true, cx)
        {
            return true;
        }
        // Stories and the viewer take every key themselves.
        let writing = self.story_reply.focus_handle(cx).is_focused(window);
        if (self.story.is_some() && !writing) || self.viewer.is_some() {
            return false;
        }
        let covered = self.dialog.is_some() || self.settings.is_some() || !self.photos.is_empty();
        let busy = covered || !self.articles.is_empty() || self.login.is_some();
        match command {
            Command::Lock if self.layout.lock.is_some() => self.ask_lock(cx),
            Command::Lock => return false,
            Command::Search if covered => return false,
            Command::Search => self.open_finder(window, cx),
            _ if busy => return false,
            Command::Tab(step) | Command::Chat(step) => self.step_chat(step, window, cx),
            Command::Reply(up) => self.step_reply(up, window, cx),
            Command::Saved => self.open_peer(self.me, window, cx),
            Command::Folder(at) => {
                let Some(folder) = self.folders.get(at) else { return false };
                self.folder = folder.id;
                self.forums.open = None;
                cx.notify();
            }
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
    use super::{KEYS, beside, input, table};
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
            // `ctrl->` and `ctrl-shift-.` are one key, and only the second says so.
            assert!(!"~!@#$%^&*()_+{}|:\"<>?".contains(keystroke.key.as_str()), "{keys}: write the key and shift");
            assert!(seen.insert((context, keystroke)), "{keys} is in the table twice");
        }
        // A key of the window would take the same key away from the field.
        for (keys, _) in KEYS {
            let keystroke = Keystroke::parse(keys).unwrap();
            assert!(!seen.contains(&(Some(input::CONTEXT), keystroke)), "{keys} is a key of the field");
        }
    }
}
