//! Sending, editing and deleting messages.

use crate::kit::lang::{say, t};
use super::*;
use crate::{
    media::attach::Attachment,
    telegram::model::{
        Card, CardKind, Message, StickerItem,
    },
    media::record::{Kind, Recording, SIDE},
    messages::quotes::Replied,
    telegram::requests,
    ui::Rustgram,
};
use base64::{Engine, prelude::BASE64_STANDARD};
use crate::telegram::written::{Written, markdown};
use gpui::{Context};
use tdlib_rs::{
    enums::{
        ChatAction, InputFile, InputMessageContent, MessageContent,
    },
    functions, types,
};

impl Rustgram {
    pub fn send_text(
        &mut self,
        chat: i64,
        text: Written,
        reply_to: Option<i64>,
        // Whether the user wrote it, perhaps with **marks**
        marks: bool,
        cx: &mut Context<Self>,
    ) {
        let content = InputMessageContent::InputMessageText(types::InputMessageText {
            link_preview_options: self.link_options(&text.text),
            text: text.write(),
            // The composer looks after its draft itself.
            clear_draft: false,
        });
        self.post_marked(chat, vec![content], reply_to, marks, cx);
    }

    /// Answers from outside of the open chat.
    pub fn answer_in(
        &mut self,
        chat: i64,
        topic: i64,
        text: Written,
        reply_to: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        let forum = self.chat(chat).is_some_and(|chat| chat.forum) && topic != 0;
        let topic = forum.then(|| requests::forum_topic(topic as i32));
        let content = InputMessageContent::InputMessageText(types::InputMessageText {
            text: text.write(),
            link_preview_options: None,
            clear_draft: false,
        });
        // The quote that is chosen in the open chat is not a part of this answer.
        self.post_to(chat, topic, vec![content], reply_to.map(|id| Replied::Here(id, None)), true, cx);
    }

    pub fn post_sticker(
        &mut self,
        chat: i64,
        sticker: &StickerItem,
        reply_to: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        let content = InputMessageContent::InputMessageSticker(types::InputMessageSticker {
            sticker: InputFile::Id(types::InputFileId { id: sticker.file }),
            thumbnail: None,
            width: sticker.width as i32,
            height: sticker.height as i32,
            emoji: sticker.emoji.clone(),
        });
        self.post(chat, vec![content], reply_to, cx);
    }

    /// Sends photos and videos, and then files, each kind as an album if there are
    /// several: Telegram does not mix them. The first message has the caption.
    pub fn post_photos(
        &mut self,
        chat: i64,
        photos: Vec<Attachment>,
        // As files; covered
        (as_files, veil): (bool, bool),
        caption: Written,
        mut reply_to: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        let price = std::mem::take(&mut self.stars.price);
        let mut caption = Some(caption).filter(|caption| !caption.text.is_empty());
        if price > 0 {
            // All of it is one post, or nothing is sent: see star_price_falls.
            let contents = photos.into_iter().map(|photo| {
                let (as_file, caption) = (as_files || photo.plain, caption.take().map(|caption| caption.write()));
                attachment_content(photo, as_file, caption, veil)
            });
            return match crate::stars::media::pack(contents.collect(), price) {
                Some(post) => self.post_marked(chat, vec![post], reply_to, true, cx),
                None => self.notify_user(t("own_star_not_sold").into(), cx),
            };
        }
        let alone = |photo: &Attachment| photo.spoken.is_some() || photo.gif() && !as_files;
        let (alone, photos): (Vec<_>, Vec<_>) = photos.into_iter().partition(alone);
        let (files, photos): (Vec<_>, Vec<_>) =
            photos.into_iter().partition(|photo| as_files || photo.plain);
        let mut content = |photo: Attachment, as_file: bool| {
            let caption = caption.take().map(|caption| caption.write());
            attachment_content(photo, as_file, caption, veil)
        };
        let media: Vec<_> = photos.into_iter().map(|photo| content(photo, false)).collect();
        let files: Vec<_> = files.into_iter().map(|photo| content(photo, true)).collect();
        // A voice message or a GIF is never in an album.
        let alone: Vec<_> = alone.into_iter().map(|photo| vec![content(photo, false)]).collect();
        for contents in [media, files].into_iter().chain(alone) {
            if !contents.is_empty() {
                self.post_marked(chat, contents, reply_to.take(), true, cx);
            }
        }
    }

    pub fn post(
        &mut self,
        chat: i64,
        contents: Vec<InputMessageContent>,
        reply_to: Option<i64>,
        cx: &mut Context<Self>,
    ) {
        self.post_marked(chat, contents, reply_to, false, cx);
    }

    pub fn post_marked(
        &mut self,
        chat: i64,
        contents: Vec<InputMessageContent>,
        reply_to: Option<i64>,
        marks: bool,
        cx: &mut Context<Self>,
    ) {
        let (topic, replied) = (self.topic(chat), self.replied(chat, reply_to));
        self.post_offered(chat, topic, contents, replied, marks, cx);
    }

    /// The same from the field, where an offer may wait for what is sent.
    /// PLACE OF PAYMENT: the sum stands over the field, and is paid once the
    /// offer is accepted.
    fn post_offered(
        &mut self,
        chat: i64,
        topic: Option<tdlib_rs::enums::MessageTopic>,
        contents: Vec<InputMessageContent>,
        replied: Option<Replied>,
        marks: bool,
        cx: &mut Context<Self>,
    ) {
        let offer = self.suggest_take(chat, cx);
        if let Some(terms) = offer.filter(|terms| !self.suggest_in_time(*terms)) {
            let held = self.suggest_hold_sent((chat, requests::thread_of(&topic)), contents, replied, terms);
            return self.suggest_overdue(held, cx);
        }
        let before = std::mem::replace(&mut self.how.offer, offer);
        self.post_to(chat, topic, contents, replied, marks, cx);
        self.how.offer = before;
    }

    pub fn post_to(
        &mut self,
        chat: i64,
        topic: Option<tdlib_rs::enums::MessageTopic>,
        mut contents: Vec<InputMessageContent>,
        replied: Option<Replied>,
        marks: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        if requests::thread_of(&topic) == crate::chats::forum::DRAFT as i64 {
            // It was given up, and what was recorded for it goes with it.
            if self.selected != Some(chat) {
                return;
            }
            // The topic is made with what is sent first.
            self.topic_first(cx, move |this, cx| {
                let topic = this.topic(chat);
                this.post_to(chat, topic, contents, replied, marks, cx)
            });
            return;
        }
        let again = (topic.clone(), contents.clone(), replied.clone());
        let again = move |this: &mut Self, _: &mut gpui::Window, cx: &mut Context<Self>| {
            let (topic, contents, replied) = again.clone();
            this.post_to(chat, topic, contents, replied, marks, cx);
        };
        if !self.star_may_send(&[chat], contents.len(), cx, again) {
            return;
        }
        let mut options = self.how_for(chat).times(contents.len()).options();
        if crate::stickers::options::options().dynamic
            && matches!(contents[..], [InputMessageContent::InputMessageSticker(_)])
        {
            // The set of the sticker goes to the top, if it is installed.
            options.get_or_insert_default().update_order_of_installed_sticker_sets = true;
        }
        let (reply_to, root) = (replied.as_ref().map(Replied::write), requests::thread_of(&topic));
        let offer = self.how.offer;
        let held = offer.map(|terms| self.suggest_hold_sent((chat, root), contents.clone(), replied.clone(), terms));
        let written = match &contents[..] {
            [InputMessageContent::InputMessageText(text)] if marks => Some(Written::read(&text.text)),
            // The words to a GIF come back to the field.
            [InputMessageContent::InputMessageAnimation(gif)] => {
                gif.caption.as_ref().filter(|words| !words.text.is_empty()).map(Written::read)
            }
            _ => None,
        };
        cx.spawn(async move |this, cx| {
            for content in contents.iter_mut().filter(|_| marks) {
                let text = match content {
                    InputMessageContent::InputMessageText(m) => Some(&mut m.text),
                    InputMessageContent::InputMessagePhoto(m) => m.caption.as_mut(),
                    InputMessageContent::InputMessageVideo(m) => m.caption.as_mut(),
                    InputMessageContent::InputMessageAnimation(m) => m.caption.as_mut(),
                    InputMessageContent::InputMessageDocument(m) => m.caption.as_mut(),
                    InputMessageContent::InputMessagePaidMedia(m) => m.caption.as_mut(),
                    _ => None,
                };
                if let Some(text) = text {
                    markdown(text, client).await;
                }
            }
            let result = if contents.len() == 1 {
                let content = contents.remove(0);
                functions::send_message(chat, topic, reply_to, options, content, client)
                    .await
                    .map(|_| ())
            } else {
                functions::send_message_album(chat, topic, reply_to, options, contents, client)
                    .await
                    .map(|_| ())
            };
            if let Err(error) = result {
                let _ = this.update(cx, |this, cx| {
                    if let Some(held) = held {
                        return this.suggest_back(held, &error, cx);
                    }
                    if let Some(text) = written {
                        let answered = replied.as_ref().and_then(Replied::here);
                        this.give_back(chat, root, &text, answered.unwrap_or(0), cx);
                    }
                    this.answer_back(chat, root, replied, cx);
                    this.tell_not_sent(chat, &error, cx)
                });
            }
        })
        .detach();
    }

    /// Sends a message again that Telegram did not take.
    pub fn retry_message(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            if let Some(message) = self.message_mut(chat, message) {
                message.way = crate::telegram::model::Way::Sent;
            }
            self.refresh();
            return cx.notify();
        };
        self.star_resend(client, chat, message, cx);
    }

    pub fn save_edit(&mut self, chat: i64, message: Message, text: Written, cx: &mut Context<Self>) {
        let id = message.id;
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(chat) = self.chat_mut(chat) {
                if let Some(message) = chat.messages.iter_mut().find(|m| m.id == id)
                    && (&message.text, &message.entities) != (&text.text, &text.entities)
                {
                    message.text = text.text;
                    message.entities = text.entities;
                    message.edited = crate::telegram::model::now();
                }
                chat.last = chat.messages.last().cloned();
            }
            self.rebuild();
            return;
        };
        cx.spawn(async move |this, cx| {
            let edit = async {
                let tdlib_rs::enums::Message::Message(full) =
                    functions::get_message(chat, id, client).await?;
                let old = editable(&full.content).unwrap_or_default();
                if Written::read(&old) == text {
                    return Ok(());
                }
                let mut new = text.write();
                markdown(&mut new, client).await;
                let above = match &full.content {
                    MessageContent::MessagePhoto(m) => m.show_caption_above_media,
                    MessageContent::MessageVideo(m) => m.show_caption_above_media,
                    MessageContent::MessageAnimation(m) => m.show_caption_above_media,
                    _ => false,
                };
                match full.content {
                    MessageContent::MessageText(_) | MessageContent::MessageAnimatedEmoji(_) => {
                        let link_preview_options = match full.content {
                            MessageContent::MessageText(m) => m.link_preview_options,
                            _ => None,
                        };
                        let content =
                            InputMessageContent::InputMessageText(types::InputMessageText {
                                text: new,
                                link_preview_options,
                                clear_draft: false,
                            });
                        functions::edit_message_text(chat, id, content, client).await
                    }
                    _ => functions::edit_message_caption(chat, id, Some(new), above, client).await,
                }
                .map(|_| ())
            };
            let result: Result<(), types::Error> = edit.await;
            if let Err(error) = result {
                eprintln!("TDLib: {} {}", error.code, error.message);
                let _ = this.update(cx, |this, cx| {
                    this.notify_user(say("own_could_not_change_it", &[("message", &error.message)]), cx);
                    // Nothing that was written is lost.
                    if this.selected == Some(chat)
                        && this.editing.is_none()
                        && this.composer.read(cx).text().is_empty()
                    {
                        this.composer.update(cx, |input, cx| input.put(&text, cx));
                        this.editing = Some(message);
                    }
                });
            }
        })
        .detach();
    }

    pub fn delete_messages(
        &mut self,
        chat: i64,
        ids: Vec<i64>,
        revoke: bool,
        cx: &mut Context<Self>,
    ) {
        self.chosen_done();
        cx.notify();
        if let Some(td) = &self.td {
            let request = functions::delete_messages(chat, ids, revoke, td.client);
            self.attempt(t("own_could_not_delete"), cx, request);
            return;
        }
        if self.playing.borrow().as_ref().is_some_and(|player| ids.iter().any(|id| player.plays(chat, *id))) {
            self.stop_playing(cx);
        }
        if self.editing.as_ref().is_some_and(|m| ids.contains(&m.id)) {
            self.cancel_edit(cx);
        }
        if self.reply_to.as_ref().is_some_and(|m| ids.contains(&m.id)) {
            self.reply_to = None;
        }
        self.depart(chat, &ids, cx);
        self.media_gone(chat, &ids);
        if let Some(chat) = self.chat_mut(chat) {
            chat.messages.retain(|m| !ids.contains(&m.id));
            chat.last = chat.messages.last().cloned();
        }
        self.refresh();
        cx.notify();
    }

    pub fn share_contact(&mut self, user: i64, to: i64, cx: &mut Context<Self>) {
        let Some(person) = self.people.get(&user).cloned() else { return };
        if self.td.is_none() {
            let kind = CardKind::Contact { user, name: person.name, phone: person.phone };
            let card = Card { file: 0, size: 0, kind };
            self.add_demo_message(to, String::new(), None, Some(card), None);
            cx.notify();
            return;
        }
        let content = InputMessageContent::InputMessageContact(types::InputMessageContact {
            contact: types::Contact {
                phone_number: person.phone,
                first_name: person.first,
                last_name: person.last,
                vcard: String::new(),
                user_id: user,
            },
        });
        self.post(to, vec![content], None, cx);
    }

    /// Tells the others in the chat that a recording is being made, a round
    /// one or not, or that it is over.
    pub fn show_recording(&self, chat: i64, circle: Option<bool>, cx: &mut Context<Self>) {
        let Some(td) = &self.td else { return };
        let action = match circle {
            Some(true) => ChatAction::RecordingVideoNote,
            Some(false) => ChatAction::RecordingVoiceNote,
            None => ChatAction::Cancel,
        };
        self.request(cx, functions::send_chat_action(chat, None, Some(action), td.client));
    }

    /// Sends a voice or round message, which can be played only `once` if so.
    pub fn post_recording(
        &mut self,
        chat: i64,
        recording: Recording,
        topic: Option<tdlib_rs::enums::MessageTopic>,
        replied: Option<Replied>,
        once: bool,
        cx: &mut Context<Self>,
    ) {
        let local = |path: &std::path::Path| {
            InputFile::Local(types::InputFileLocal { path: path.to_string_lossy().into_owned() })
        };
        let file = local(&recording.path);
        let self_destruct_type = once.then_some(tdlib_rs::enums::MessageSelfDestructType::Immediately);
        let content = match recording.kind {
            Kind::Voice { shape } => {
                InputMessageContent::InputMessageVoiceNote(types::InputMessageVoiceNote {
                    voice_note: file,
                    duration: recording.seconds,
                    waveform: BASE64_STANDARD.encode(crate::media::voice::pack(&shape)),
                    caption: None,
                    self_destruct_type,
                })
            }
            Kind::Circle { still, .. } => {
                InputMessageContent::InputMessageVideoNote(types::InputMessageVideoNote {
                    video_note: file,
                    thumbnail: still.map(|still| types::InputThumbnail {
                        thumbnail: local(&still),
                        width: 320,
                        height: 320,
                    }),
                    duration: recording.seconds,
                    length: SIDE as i32,
                    self_destruct_type,
                })
            }
        };
        self.post_offered(chat, topic, vec![content], replied, false, cx);
    }
}
