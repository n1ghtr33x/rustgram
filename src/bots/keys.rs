//! The keyboard that a bot offers instead of typing: when it is there, how
//! high its buttons are, what the empty field says, and the message that the
//! bot waits for an answer to. BotKeyboard and updateBotKeyboard.

use crate::{
    telegram::model::{ChatKind, Keyboard, Message},
    ui::Rustgram,
};
use gpui::{Context, Focusable, SharedString, Window};
use tdlib_rs::functions;

/// How high the buttons are when `room` is there for all the rows: those of
/// a keyboard that does not ask to be small take all of it.
pub fn key_height(rows: usize, usual: f32, gap: f32, room: f32, tall: bool) -> f32 {
    if !tall || rows == 0 {
        return usual;
    }
    ((room + gap) / rows as f32 - gap).max(usual)
}

impl Rustgram {
    /// The keyboard of the open chat, unless something else goes on there:
    /// an answer to another message, or a change of a sent one.
    pub fn bot_keyboard(&self) -> Option<&Keyboard> {
        let keyboard = self.chat(self.selected?)?.keyboard.as_ref()?;
        let other = self.reply_to.as_ref().is_some_and(|message| message.id != keyboard.message);
        (!other && self.editing.is_none()).then_some(keyboard)
    }

    /// updateFieldPlaceholder
    pub fn bot_field_hint(&self) -> Option<SharedString> {
        let keyboard = self.bot_keyboard().filter(|keyboard| !keyboard.hint.is_empty())?;
        (keyboard.force || !keyboard.hidden).then(|| keyboard.hint.replace(['\n', '\r'], " ").into())
    }

    /// updateBotKeyboard: a chat has got another keyboard, or none any more.
    /// `found` is the message that brought it.
    pub fn change_keyboard(
        &mut self,
        id: i64,
        new: Option<Keyboard>,
        found: Option<Message>,
        cx: &mut Context<Self>,
    ) {
        let here = self.selected == Some(id);
        let seen = here && self.bot_keyboard().is_some_and(|keyboard| !keyboard.hidden);
        let writing = here && !self.composer.read(cx).text().trim().is_empty();
        let Some(chat) = self.chat_mut(id) else { return };
        let same = chat.keyboard.as_ref().map(|old| old.message) == new.as_ref().map(|new| new.message);
        if !same {
            let old = std::mem::replace(&mut chat.keyboard, new);
            let bots = chat.kind != ChatKind::Private || old.as_ref().is_some_and(|old| old.force);
            if let Some(old) = old.filter(|_| here && bots) {
                self.reply_to.take_if(|answered| answered.id == old.message);
            }
        }
        if here && (seen || !writing) {
            self.answer_bot(found, cx);
        } else if !same && writing && let Some(new) = self.chat_mut(id).and_then(|chat| chat.keyboard.as_mut()) {
            // What is written already is no answer to the bot.
            new.hidden = true;
        }
        cx.notify();
    }

    /// toggleKeyboard
    pub fn toggle_bot_keyboard(&mut self, cx: &mut Context<Self>) {
        let Some(chat) = self.selected else { return };
        let Some(keyboard) = self.chat_mut(chat).and_then(|chat| chat.keyboard.as_mut()) else { return };
        keyboard.hidden = !keyboard.hidden;
        let (hidden, message) = (keyboard.hidden, keyboard.message);
        if hidden {
            self.reply_to.take_if(|answered| answered.id == message);
        }
        self.answer_bot(None, cx);
        cx.notify();
    }

    /// The field was empty and is not any more: the buttons give their place
    /// to what is written, unless the bot waits for an answer. The end of
    /// HistoryWidget::fieldChanged
    pub fn fold_bot_keyboard(&mut self, typed: bool, cx: &mut Context<Self>) {
        let filled = !self.composer.read(cx).text().trim().is_empty();
        let was = std::mem::replace(&mut self.bots.filled, filled);
        let shown = self.bot_keyboard().is_some_and(|keys| !keys.hidden && !keys.force && !keys.rows.is_empty());
        if typed && filled && !was && shown {
            self.toggle_bot_keyboard(cx);
        }
    }

    /// `_kbReplyTo`: what is written in the open chat answers the message
    /// that brought the keyboard, if others are there too or the bot asked
    /// for it. `found` is that message when it is not in the chat.
    pub fn answer_bot(&mut self, found: Option<Message>, cx: &mut Context<Self>) {
        let busy = self.reply_to.is_some() || self.editing.is_some() || self.drafts.reply != 0;
        let busy = busy || self.passing_away().is_some();
        let Some(chat) = self.selected.and_then(|id| self.chat(id)).filter(|_| !busy && self.can_write()) else {
            return;
        };
        let Some(keyboard) = chat.keyboard.as_ref().filter(|keyboard| !keyboard.hidden) else { return };
        if chat.kind == ChatKind::Private && !keyboard.force {
            return;
        }
        // What was said in one topic is not answered in another.
        let root = self.thread.as_ref().map(|thread| thread.root);
        let known = chat.messages.iter().find(|message| message.id == keyboard.message).cloned();
        self.reply_to = known.or(found).filter(|message| root.is_none_or(|root| message.thread == root));
        cx.notify();
    }

    /// Whether the answer in the field was chosen by a bot and not by the
    /// user: alone it is no draft.
    pub fn bot_chose_answer(&self) -> bool {
        let keyboard = self.selected.and_then(|id| self.chat(id)?.keyboard.as_ref());
        self.reply_to.as_ref().is_some_and(|message| keyboard.is_some_and(|keyboard| keyboard.message == message.id))
    }

    /// A button with words: sendBotCommand.
    pub fn press_bot_words(&mut self, chat: i64, text: String, cx: &mut Context<Self>) {
        let Some((kind, message)) = self.chat(chat).and_then(|chat| Some((chat.kind, chat.keyboard.as_ref()?.message)))
        else {
            return self.send_plain(text, cx);
        };
        let answered = self.reply_to.take_if(|answered| answered.id == message);
        let reply = answered.filter(|_| kind != ChatKind::Private);
        let number = (kind != ChatKind::Private).then_some(message);
        if self.td.is_some() {
            self.send_text(chat, text.into(), number, false, cx);
        } else {
            self.add_demo_message(chat, text, None, None, reply);
        }
        self.bot_keyboard_used(chat, message, cx);
        cx.notify();
    }

    /// lastKeyboardUsed: a keyboard for one time hides, and a bot that
    /// waited for an answer has got it.
    pub fn bot_keyboard_used(&mut self, chat: i64, answered: i64, cx: &mut Context<Self>) {
        let Some(known) = self.chat_mut(chat) else { return };
        let Some(keyboard) = known.keyboard.as_mut().filter(|keyboard| keyboard.message == answered) else { return };
        if keyboard.force {
            known.keyboard = None;
            if let Some(client) = self.client() {
                self.request(cx, functions::delete_chat_reply_markup(chat, answered, client));
            }
        } else if keyboard.one_time {
            keyboard.hidden = true;
        }
        cx.notify();
    }

    /// `_botCommandStart` in a group: the list of commands comes over the field.
    pub fn start_bot_command(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.composer.update(cx, |field, cx| field.set("/", cx));
        window.focus(&self.composer.focus_handle(cx), cx);
        self.update_hints(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tall_keyboards_fill_the_place() {
        // As they are, when the bot asks for it
        assert_eq!(key_height(2, 38., 10., 166., false), 38.);
        // Two rows and a gap take all of the 166 pixels.
        assert_eq!(key_height(2, 38., 10., 166., true), 78.);
        // Many rows are scrolled and not pressed together.
        assert_eq!(key_height(9, 38., 10., 166., true), 38.);
        assert_eq!(key_height(0, 38., 10., 166., true), 38.);
    }
}
