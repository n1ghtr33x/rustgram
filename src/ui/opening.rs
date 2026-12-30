//! Going from chat to chat, into comments and back.

use super::*;
use gpui::{
    Context, Focusable, Window,
};

impl Rustgram {
    /// Back to the list of chats in a narrow window.
    pub fn leave_chat(&mut self, cx: &mut Context<Self>) {
        self.switch(None, None, cx);
        self.profile = None;
        cx.notify();
    }

    /// Shows another chat, or some comments in it, or nothing.
    pub fn switch(&mut self, to: Option<i64>, thread: Option<Thread>, cx: &mut Context<Self>) {
        if let Some(id) = to {
            self.want_speakers(id, cx);
            self.want_slow(id, cx);
        }
        self.cancel_recording(cx);
        self.cancel_edit(cx);
        self.save_draft(cx);
        self.attend(self.selected, to, cx);
        if let Some(id) = to {
            self.mark_chat(id, false, cx);
        }
        self.selected = to;
        self.thread = thread;
        self.restore_draft(cx);
        self.menu = None;
        self.chat_menu = None;
        self.panel.open = false;
        self.photos.clear();
        (self.as_files, self.veil) = (false, false);
        self.commands_open = None;
        self.quoted = None;
        self.close_hints();
        self.close_inline();
        if to.is_some()
            && let Some(text) = self.inline.carry.take()
        {
            self.composer.update(cx, |field, cx| field.set(&text, cx));
        }
        self.dust_forget(cx);
        self.bar = Default::default();
        self.send_menu = None;
        self.filter_menu = None;
        self.reset_finder(cx);
        self.start_param = None;
        self.keyboard_open = true;
        self.selecting.borrow_mut().clear();
        self.chosen = Default::default();
        self.glide.start(24., 0.);
        self.flash = None;
        self.leaving.clear();
        self.burst = None;
        // Voice messages go on in the bar above the chat.
        self.stop_film(cx);
        self.rebuild();
        self.load_pins(cx);
    }

    pub fn enter_thread(&mut self, thread: Thread, window: &mut Window, cx: &mut Context<Self>) {
        let again = thread.clone();
        if self.record_first(window, cx, move |this, window, cx| this.enter_thread(again.clone(), window, cx)) {
            return;
        }
        self.switch(Some(thread.chat), Some(thread), cx);
        self.profile = None;
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// From the comments to their post, or from a chat to the list.
    pub fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.record_first(window, cx, |this, window, cx| this.go_back(window, cx)) {
            return;
        }
        // The draft of the comments is saved while they are still open.
        let comments = self.thread.as_ref().filter(|thread| thread.topic.is_none());
        match comments.map(|thread| (thread.channel, thread.post)) {
            Some((channel, post)) => {
                self.open(channel, window, cx);
                self.jump_to(post, cx);
            }
            None => self.leave_chat(cx),
        }
    }

    /// Opens a chat, or the list of topics if it has them.
    pub fn open(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.chat(id).is_some_and(|chat| chat.forum) {
            self.open_forum(id, window, cx);
            return;
        }
        // The topics stay where they are if the answer is no.
        let leaves = self.selected != Some(id) || self.thread.is_some();
        if leaves && self.record_first(window, cx, move |this, window, cx| this.open(id, window, cx)) {
            return;
        }
        self.forums.open = None;
        self.open_whole(id, window, cx);
    }

    /// Opens a chat with the messages of all topics.
    pub fn open_whole(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected != Some(id) || self.thread.is_some() {
            if self.record_first(window, cx, move |this, window, cx| this.open_whole(id, window, cx)) {
                return;
            }
            self.switch(Some(id), None, cx);
            if !self.open_at_unread(id, cx) {
                self.load_history(id, cx);
            }
            self.want_room(id, cx);
            self.load_later(id, cx);
            self.load_bot(id, cx);
            self.want_greeting(id, cx);
            self.want_wall(id, cx);
            if self.panel.open {
                self.show_group_set(cx);
            }
            if self.profile.is_some() && self.columns(window).1 >= BESIDE {
                self.open_profile(id, cx);
            }
            if self.letters.is_ours(id) {
                self.ask_talks(id, window, cx);
                return cx.notify();
            }
        }
        if self.columns(window).1 < BESIDE {
            self.profile = None;
        }
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }
}
