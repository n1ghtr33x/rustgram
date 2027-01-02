//! Writing: the text field, answering, editing and sending.

use super::*;
use crate::{
    chats::rows::veiled_text,
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tn},
    messages::long::units,
    telegram::model::{
        self, ChatKind, Message, StickerItem,
    },
    kit::theme::c,
};
use crate::telegram::written::Written;
use gpui::{
    Context, Div, Focusable, FontWeight, Window, div, px,
};

impl Rustgram {
    pub fn insert_emoji(&mut self, emoji: &str, window: &mut Window, cx: &mut Context<Self>) {
        crate::stickers::panel_find::remember(&mut self.layout.recent, emoji);
        self.layout.save();
        if self.story.is_some() {
            return self.story_emoji_put(emoji, window, cx);
        }
        // Several can be chosen from what has been found.
        window.focus(&self.composer.focus_handle(cx), cx);
        self.composer.update(cx, |input, cx| input.insert(emoji, window, cx));
    }

    pub fn send_sticker(&mut self, sticker: &StickerItem, cx: &mut Context<Self>) {
        if self.story.is_some() {
            return self.story_sticker(sticker, cx);
        }
        let Some(id) = self.selected.filter(|_| self.can_write()) else { return };
        if sticker.effect != 0 && !self.may_have_status() {
            return self.notify_user(t("lng_premium_summary_about_premium_stickers").into(), cx);
        }
        let again = sticker.clone();
        if self.topic_first(cx, move |this, cx| this.send_sticker(&again, cx)) {
            return;
        }
        let (count, again) = (1 + self.passing_shown().len(), sticker.clone());
        if self.suggest_refuses(id, count, cx) {
            return;
        }
        if !self.star_may_send(&[id], count, cx, move |this, _, cx| {
            if this.selected == Some(id) {
                this.send_sticker(&again, cx);
            }
        }) {
            return;
        }
        let reply_to = self.take_reply();
        if self.td.is_some() {
            self.post_sticker(id, sticker, reply_to.map(|m| m.id), cx);
        } else {
            self.add_demo_message(id, String::new(), Some(sticker.media()), None, reply_to);
            if let Some(message) = self.chat_mut(id).and_then(|chat| chat.messages.last_mut()).filter(|_| sticker.effect != 0) {
                let (file, message) = (sticker.effect, message);
                message.lively = Some(crate::telegram::model::Media { file, motion: Some(file), ..sticker.media() });
                let number = message.id;
                self.sticker_effect(id, number, cx);
            }
        }
        self.passing_go(id, cx);
        cx.notify();
    }

    pub fn send_photos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // What is being edited would go as it was before.
        if self.editor_focus(cx).is_some() {
            return;
        }
        // The user sees first that it would go without the price.
        if self.star_price_falls(cx) {
            return;
        }
        // An answer to a story goes to its author, whatever is open under it.
        let story = |this: &Self| this.story.as_ref().map(|watching| watching.now());
        let (these, over) = (self.photos.iter().map(|photo| photo.number).collect::<Vec<_>>(), story(self));
        let count = these.len();
        let (view, place) = (cx.entity(), window.window_handle());
        let again = move |this: &mut Self, cx: &mut Context<Self>| {
            // More are being chosen by now, and the box asks about all of them.
            if matches!(this.dialog, Some(Dialog::SendFiles(_))) {
                return;
            }
            cx.defer(move |cx| {
                let _ = place.update(cx, |_, window, cx| view.update(cx, |this, cx| this.send_photos(window, cx)));
            })
        };
        if count > 0 && over.is_none() && self.topic_first(cx, again) {
            return;
        }
        if over.is_none() && self.editing.is_none() && self.selected.is_some_and(|id| self.suggest_refuses(id, count, cx)) {
            return;
        }
        let to = over.map(|(author, _)| author).or(self.selected.filter(|_| self.editing.is_none()));
        if let Some(to) = to.filter(|_| count > 0)
            && !self.star_may_send(&[to], count, cx, move |this, window, cx| {
                let same = story(this) == over && (over.is_some() || this.selected == Some(to));
                // Others may lie in the box by then, and nobody has sent them.
                if same && this.photos.iter().map(|photo| photo.number).eq(these.iter().copied()) {
                    this.send_photos(window, cx);
                }
            })
        {
            return;
        }
        let photos = std::mem::take(&mut self.photos);
        let as_files = std::mem::take(&mut self.as_files);
        let veil = std::mem::take(&mut self.veil);
        let caption = self.caption.read(cx).written().trim();
        self.caption.update(cx, |input, cx| input.take(cx));
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
        if self.story.is_some() {
            // Nobody pays for an answer to a story, nor does the next photo cost it.
            self.stars.price = 0;
            return self.story_files(photos, (as_files, veil), caption, cx);
        }
        let Some(id) = self.selected.filter(|_| !photos.is_empty()) else { return };
        if let Some(message) = self.editing.clone().filter(Message::may_swap) {
            self.cancel_edit(cx);
            if let Some(photo) = photos.into_iter().next() {
                self.swap_media(id, message, photo, as_files, veil, caption, cx);
            }
            return;
        }
        let reply_to = self.take_reply();
        if self.td.is_some() {
            self.post_photos(id, photos, (as_files, veil), caption, reply_to.map(|m| m.id), cx);
            return;
        }
        let mut first = Some((caption, reply_to));
        let known = self.chat(id).map_or(0, |chat| chat.messages.len());
        let together = photos.len() > 1 && photos.iter().all(|photo| photo.spoken.is_none());
        for photo in photos {
            let (media, card) = self.make_up_media(photo, as_files, veil);
            let (caption, reply_to) = first.take().unwrap_or_default();
            self.add_demo_message(id, caption, media, card, reply_to);
        }
        if let Some(chat) = self.chat_mut(id).filter(|_| together) {
            let album = chat.messages.get(known).map_or(0, |message| message.id);
            chat.messages[known..].iter_mut().for_each(|message| message.album = album);
        }
        self.star_demo_sold(id, known);
        self.rebuild();
    }

    pub fn can_write(&self) -> bool {
        self.selected
            .and_then(|id| self.chat(id))
            .is_some_and(|chat| chat.kind != ChatKind::Channel || chat.power.post)
            && !self.may_join()
            && !self.topic_closed()
            && !self.part_closed()
            && !self.talk_missing()
            && !self.pins_open()
            && self.selected.and_then(|id| self.chat(id)).is_none_or(|chat| self.secret_ready(chat))
    }

    pub fn start_reply(&mut self, message: Message, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_write() {
            self.cancel_edit(cx);
            self.reply_to = Some(message);
            // Nor does the answer of the draft come later in its place.
            self.drafts.reply = 0;
            self.quoted = None;
            self.passing_away_take();
            window.focus(&self.composer.focus_handle(cx), cx);
            cx.notify();
        }
    }

    /// What is answered by something that is sent now. Under an edit it waits
    /// on. Of a draft only the number may be known, as long as Telegram has
    /// not told the message, and that is enough to answer it.
    pub fn take_reply(&mut self) -> Option<Message> {
        if self.editing.is_some() {
            return None;
        }
        let waits = std::mem::take(&mut self.drafts.reply);
        let waits = (waits != 0).then(|| Message { id: waits, ..Message::default() });
        self.reply_to.take().or(waits)
    }

    pub fn start_edit(
        &mut self,
        message: Message,
        text: &Written,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.cancel_edit(cx);
        self.draft = self.composer.read(cx).written();
        self.composer.update(cx, |input, cx| input.put(text, cx));
        self.editing = Some(message);
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Stops editing and brings back what was being written before.
    pub fn cancel_edit(&mut self, cx: &mut Context<Self>) {
        if self.editing.take().is_some() {
            let draft = std::mem::take(&mut self.draft);
            self.composer.update(cx, |input, cx| input.put(&draft, cx));
            cx.notify();
        }
    }

    pub fn send(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.selected else { return };
        // The field is not there before the slide is over: updateControlsVisibility.
        if self.sections.main.moves() {
            return;
        }
        if let Some(message) = self.editing.clone() {
            let text = self.composer.read(cx).written().trim();
            // Only a caption may be empty.
            if text.text.is_empty() && message.media.is_none() && message.card.is_none() {
                self.notify_user(t("own_a_message_cant_be").into(), cx);
                return;
            }
            let limit = self.text_limit(message.media.is_some() || message.card.is_some());
            let over = units(&text.text).saturating_sub(limit);
            if over > 0 && limit == self.text_limit(true) && self.premium_offered() {
                return self.premium_limit(crate::premium::limits::Kind::Caption, cx);
            }
            if over > 0 {
                return self.notify_user(tn("lng_edit_limit_reached", over as i64, &[]), cx);
            }
            self.cancel_edit(cx);
            self.save_edit(id, message, text, cx);
            return;
        }
        if self.suggest_send_change(cx) {
            return;
        }
        let silent = self.composer.read(cx).text().trim().is_empty();
        if silent && !self.passing_waits() {
            return;
        }
        if let Some(text) = self.slow_refusal(id, !silent, &self.passing_shown()) {
            return self.notify_user(text, cx);
        }
        let written = self.composer.read(cx).written();
        let pieces = self.pieces(&written.clone().trim());
        if pieces > 1 && self.slow_mode(id) {
            return self.notify_user(t("lng_slowmode_too_long").into(), cx);
        }
        // Only what was there when the key was pressed goes by itself.
        let again = move |this: &mut Self, cx: &mut Context<Self>| {
            if this.selected == Some(id) && this.composer.read(cx).written() == written {
                this.send(cx)
            }
        };
        if self.topic_first(cx, again.clone()) {
            return;
        }
        let count = self.passing_shown().len() + pieces;
        // What is passed on never has an offer.
        if self.suggest_refuses(id, count + usize::from(pieces == 0), cx) {
            return;
        }
        if !self.star_may_send(&[id], count, cx, move |this, _, cx| again(this, cx)) {
            return;
        }
        let text = self.composer.read(cx).written().trim();
        self.composer.update(cx, |input, cx| input.take(cx));
        let reply_to = self.take_reply();
        self.bar.after = 0;
        let passed = self.passing_take();
        if let Some(waiting) = passed {
            if self.td.is_none() {
                for part in self.letter(text.clone()).words() {
                    self.add_demo_message(id, part, None, None, reply_to.clone());
                }
            }
            self.passing_send(id, waiting, text, reply_to, cx);
        } else if self.td.is_some() {
            let letter = self.composed(text, reply_to.map(|message| message.id));
            self.send_letter(id, letter, cx);
        } else {
            let reply_to = reply_to.or_else(|| self.passing_away_take().map(|(_, message)| message));
            for part in self.letter(text).words() {
                self.add_demo_message(id, part, None, None, reply_to.clone());
            }
            let last = self.chat(id).and_then(|chat| chat.messages.last());
            if let Some((message, effect)) = last.map(|m| (m.id, m.effect)).filter(|_| self.how.at.is_none()) {
                self.play_effect(id, message, effect, cx);
            }
            let delay = self.known.get(&id).map_or(0, |known| known.slow);
            self.put_slow(id, delay as f64, cx);
        }
        self.read_soon(cx);
        self.save_draft(cx);
        cx.notify();
    }
}

/// The strip above the composer with the message being answered.
pub fn reply_bar(
    message: &Message,
    own: Vec<emoji::Own>,
    picture: Option<Div>,
    editing: bool,
    scale: f32,
    cx: &mut Context<Rustgram>,
) -> Div {
    let name = if editing { "chat_input_edit" } else { "chat_input_reply_settings" };
    let title = match editing {
        true if message.may_swap() => t("own_editing_the_paperclip_replaces"),
        true => t("lng_edit_message"),
        false => &message.sender,
    };
    let words = veiled_text(&message.covered(), own);
    field_bar(name, title, words, picture, scale, cx, move |this, cx| {
        // What is answered waits under the bar of what is edited.
        if editing {
            this.cancel_edit(cx);
        } else if this.reply_to.take().is_none() {
            this.passing_away_take();
        }
        cx.notify();
    })
}

/// A strip above the composer: a sign, two lines with a picture before them,
/// and the cross.
pub fn field_bar(
    name: &'static str,
    title: &str,
    words: impl IntoElement,
    picture: Option<Div>,
    scale: f32,
    cx: &mut Context<Rustgram>,
    cancel: impl Fn(&mut Rustgram, &mut Context<Rustgram>) + 'static,
) -> Div {
    // historyReplySkip, and after the picture msgReplyBarSkip
    let left = 53. + if picture.is_some() { 32. + 10. } else { 0. };
    let line = || div().absolute().left(px(left)).right(px(49.)).h(px(LINE)).truncate();
    div()
        .relative()
        .flex_none()
        .h(px(49.)) // historyReplyHeight
        .bg(c("historyReplyBg"))
        .child(
            icon(name, c("historyReplyIconFg"), scale)
                .absolute()
                .left(px(7.)) // historyReplyIconPosition
                .top(px(7.)),
        )
        // historyReplyPreview, in the middle of the height
        .children(picture.map(|picture| picture.absolute().left(px(53.)).top(px((49. - 32.) / 2.))))
        .child(
            line()
                .top(px(6.)) // msgReplyPadding.top
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowActiveTextFg")) // historyReplyNameFg
                .child(emoji::text(title)),
        )
        .child(line().top(px(6. + LINE)).text_color(c("historyComposeAreaFg")).child(words))
        .child(
            // historyReplyCancel
            div()
                .id((name, 0usize))
                .absolute()
                .right_0()
                .top_0()
                .size(px(49.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon("box_button_close", c("historyReplyCancelFg"), scale))
                .on_click(cx.listener(move |this, _, _, cx| cancel(this, cx))),
        )
}

impl Rustgram {
    /// Gives the text field the pictures of the custom emoji in it.
    pub fn dress_composer(&mut self, cx: &mut Context<Self>) {
        let marks = model::marks(self.composer.read(cx).entities());
        if marks.is_empty() {
            return;
        }
        self.want_marks(&marks, cx);
        let own = self.own_marks(&marks);
        self.composer.update(cx, |input, _| input.own = own);
    }
}
