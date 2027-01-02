//! Unfinished messages. Every chat keeps its own, and Telegram shows it on the
//! other devices of the user.

use crate::{suggest::Terms, telegram::model, ui::Rustgram, telegram::written::Written};
use gpui::Context;
use std::{collections::HashMap, time::Duration};
use tdlib_rs::{
    enums::{InputMessageContent, InputMessageReplyTo, Message as Found, MessageTopic},
    functions, types,
};

/// How long the user must not type for the draft to be saved.
const PAUSE: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub text: Written,
    /// The message that is being answered, or zero
    pub reply: i64,
    /// What is offered for it as for a post of a channel
    pub offer: Option<Terms>,
    pub date: i64,
}

#[derive(Default)]
pub struct Drafts {
    /// Those of topics and comments, by chat and topic or post. Telegram does not
    /// know the ones of comments.
    threads: HashMap<(i64, i64), Draft>,
    /// The message to answer that has not been loaded yet, or zero
    pub reply: i64,
    /// What was put into the composer, not typed
    pub restored: String,
    /// Counts the changes to wait for a pause
    changes: usize,
}

impl Draft {
    fn new(text: &Written, reply: i64, offer: Option<Terms>) -> Option<Self> {
        let empty = text.text.trim().is_empty();
        (!empty || reply != 0 || offer.is_some()).then(|| Self {
            text: if empty { Written::default() } else { text.trim_end() },
            reply,
            offer,
            date: model::now(),
        })
    }

    /// A recording may be a draft too, but not here.
    pub fn read(draft: &types::DraftMessage) -> Option<Self> {
        let InputMessageContent::InputMessageText(text) = &draft.input_message_text else {
            return None;
        };
        let reply = match &draft.reply_to {
            Some(InputMessageReplyTo::Message(reply)) => reply.message_id,
            _ => 0,
        };
        let offer = draft.suggested_post_info.as_ref().map(Terms::read);
        let draft = Self { date: draft.date as i64, ..Self::new(&Written::read(&text.text), reply, offer)? };
        Some(draft)
    }

    fn write(self) -> types::DraftMessage {
        let reply_to = (self.reply != 0).then(|| {
            InputMessageReplyTo::Message(types::InputMessageReplyToMessage {
                message_id: self.reply,
                quote: None,
                checklist_task_id: 0,
            })
        });
        types::DraftMessage {
            reply_to,
            date: self.date as i32,
            input_message_text: InputMessageContent::InputMessageText(types::InputMessageText {
                text: self.text.write(),
                link_preview_options: None,
                clear_draft: false,
            }),
            effect_id: 0,
            suggested_post_info: self.offer.map(Terms::write),
        }
    }
}

/// Whether both say the same, whenever they were written.
fn same(one: &Option<Draft>, other: &Option<Draft>) -> bool {
    let what = |draft: &Option<Draft>| draft.as_ref().map(|d| (d.text.clone(), d.reply, d.offer));
    what(one) == what(other)
}

impl Rustgram {
    /// What is in the composer now.
    pub fn unfinished(&self, cx: &Context<Self>) -> Option<Draft> {
        // What a suggested message is changed to is not a draft.
        if let Some(before) = self.suggest.before() {
            return Draft::new(&before.text, before.answered(), before.terms);
        }
        let text = match &self.editing {
            Some(_) => self.draft.clone(),
            None => self.composer.read(cx).written(),
        };
        let chosen = !self.bot_chose_answer() || !text.text.trim().is_empty();
        let answered = self.reply_to.as_ref().filter(|_| chosen);
        let offer = self.selected.and_then(|chat| self.suggest.terms(chat));
        Draft::new(&text, answered.map_or(self.drafts.reply, |message| message.id), offer)
    }

    /// Remembers the draft of the open chat. Returns what Telegram should know.
    fn keep_draft(
        &mut self,
        cx: &Context<Self>,
    ) -> Option<(i64, Option<MessageTopic>, Option<Draft>)> {
        let id = self.selected.filter(|_| self.can_write())?;
        let draft = self.unfinished(cx);
        let root = self.thread.as_ref().map_or(0, |thread| thread.root);
        if same(&self.draft_of(id, root), &draft) {
            return None;
        }
        self.put_draft(id, root, draft.clone());
        // Those of comments stay here, and so does that of a topic which
        // Telegram does not know yet.
        let known = self.thread.as_ref().is_none_or(|thread| thread.topic.is_some_and(|id| id != super::forum::DRAFT));
        known.then(|| (id, self.topic(id), draft))
    }

    /// The draft of a chat, or of a topic or comments in it when `root` is not zero.
    pub fn draft_of(&self, id: i64, root: i64) -> Option<Draft> {
        match root {
            0 => self.chat(id)?.draft.clone(),
            _ => self.drafts.threads.get(&(id, root)).cloned(),
        }
    }

    pub(super) fn put_draft(&mut self, id: i64, root: i64, draft: Option<Draft>) {
        match (root, draft) {
            (0, draft) => {
                if let Some(chat) = self.chat_mut(id) {
                    chat.draft = draft;
                }
            }
            (_, Some(draft)) => drop(self.drafts.threads.insert((id, root), draft)),
            (_, None) => drop(self.drafts.threads.remove(&(id, root))),
        }
    }

    pub fn save_draft(&mut self, cx: &mut Context<Self>) {
        if let Some((id, topic, draft)) = self.keep_draft(cx)
            && let Some(client) = self.td.as_ref().map(|td| td.client)
        {
            let draft = draft.map(Draft::write);
            self.request(cx, functions::set_chat_draft_message(id, topic, draft, client));
        }
    }

    /// Saves it when the user stops typing for a while.
    pub fn save_draft_later(&mut self, cx: &mut Context<Self>) {
        self.drafts.changes += 1;
        let changes = self.drafts.changes;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(PAUSE).await;
            let _ = this.update(cx, |this, cx| {
                if this.drafts.changes == changes {
                    this.save_draft(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The last chance, when the program is closed.
    pub fn save_draft_at_exit(&mut self, cx: &mut Context<Self>) -> impl Future<Output = ()> + use<> {
        let kept = self.keep_draft(cx);
        let client = self.td.as_ref().map(|td| td.client);
        async move {
            if let (Some((id, topic, draft)), Some(client)) = (kept, client) {
                let draft = draft.map(Draft::write);
                let _ = functions::set_chat_draft_message(id, topic, draft, client).await;
            }
        }
    }

    /// Fills the composer with the draft of the chat that has just been opened.
    pub fn restore_draft(&mut self, cx: &mut Context<Self>) {
        self.reply_to = None;
        self.drafts.reply = 0;
        let draft = self.selected.filter(|_| self.can_write()).and_then(|id| {
            self.draft_of(id, self.thread.as_ref().map_or(0, |thread| thread.root))
        });
        let (text, reply, offer) = draft.map_or_else(Default::default, |draft| (draft.text, draft.reply, draft.offer));
        if let Some(id) = self.selected {
            self.suggest.put(id, offer);
        }
        if self.composer.read(cx).written() != text {
            self.drafts.restored = text.text.clone();
            self.composer.update(cx, |input, cx| input.put(&text, cx));
        }
        if reply != 0 {
            self.restore_reply(reply, cx);
        }
    }

    /// Whether a text of the composer is the draft that was put there.
    pub fn is_restored(&self, text: &str) -> bool {
        self.drafts.restored == text
    }

    pub fn restore_reply(&mut self, reply: i64, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        let known = self.chat(id).and_then(|chat| chat.messages.iter().find(|m| m.id == reply));
        if let Some(message) = known {
            self.reply_to = Some(message.clone());
            return;
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        self.drafts.reply = reply;
        cx.spawn(async move |this, cx| {
            let found = functions::get_message(id, reply, client).await;
            let _ = this.update(cx, |this, cx| {
                // Something else may have been chosen or opened since.
                if this.selected != Some(id) || this.drafts.reply != reply {
                    return;
                }
                this.drafts.reply = 0;
                if let Ok(Found::Message(message)) = found
                    && this.reply_to.is_none()
                {
                    this.reply_to = Some(crate::telegram::td::convert(&message, &this.chats, &this.people));
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Forgets what was written to a chat that is gone, or it would come back.
    pub fn drop_draft(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(chat) = self.chat_mut(id) {
            chat.draft = None;
        }
        self.suggest.forget(id);
        if self.selected == Some(id) {
            self.cancel_edit(cx);
            self.reply_to = None;
            self.drafts.reply = 0;
            self.suggest.leave();
            self.composer.update(cx, |input, cx| input.set("", cx));
        }
    }

    /// What Telegram has refused can be written on, unless there is something
    /// else by now.
    pub fn give_back(&mut self, id: i64, root: i64, text: &Written, answered: i64, cx: &mut Context<Self>) {
        let place = self.thread.as_ref().map_or(0, |thread| thread.root);
        let open = self.selected == Some(id) && place == root;
        let now = if open { self.unfinished(cx) } else { self.draft_of(id, root) };
        if now.is_none() {
            self.on_draft(id, root, Draft::new(text, answered, None), cx);
        }
    }

    /// The draft was changed, perhaps on another device.
    pub fn on_draft(&mut self, id: i64, root: i64, draft: Option<Draft>, cx: &mut Context<Self>) {
        let place = self.thread.as_ref().map_or(0, |thread| thread.root);
        let open = self.selected == Some(id) && place == root && self.editing.is_none() && self.suggest.before().is_none();
        // Nothing that is being typed here is lost.
        let known = self.draft_of(id, root);
        let untouched = open && same(&known, &self.unfinished(cx)) && !same(&known, &draft);
        self.put_draft(id, root, draft);
        if untouched {
            self.restore_draft(cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_is_not_a_draft() {
        let new = |text: &str, reply| {
            Draft::new(&text.to_string().into(), reply, None).map(|draft| draft.text.text)
        };
        assert_eq!(new("", 0), None);
        assert_eq!(new(" \n", 0), None);
        assert_eq!(new(" \n", 5).unwrap(), "");
        assert_eq!(new("  привет \n", 0).unwrap(), "  привет");
    }

    #[test]
    fn telegram_gives_back_what_it_got() {
        let bold = crate::messages::rich::Entity { range: 0..10, kind: crate::messages::rich::Kind::Bold };
        let text = Written { text: "Скоро буду".into(), entities: vec![bold] };
        let offer = Some(Terms { price: crate::suggest::Price::Stars(5), at: 2000 });
        let draft = Draft { text, reply: 7, offer, date: 1000 };
        assert_eq!(Draft::read(&draft.clone().write()), Some(draft.clone()));
        let plain = Draft { reply: 0, offer: None, ..draft.clone() };
        assert_eq!(Draft::read(&plain.clone().write()), Some(plain.clone()));
        // Only the time differs, so there is nothing to save.
        assert!(same(&Some(draft.clone()), &Some(Draft { date: 2000, ..draft.clone() })));
        assert!(!same(&Some(draft.clone()), &Some(plain)) && !same(&Some(draft), &None));
    }
}
