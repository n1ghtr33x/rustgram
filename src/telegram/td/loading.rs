//! Loading chats, messages and what is around them.

use crate::kit::lang::t;
use super::*;
use crate::{
    media::options::Kind,
    telegram::model::{
        ALL, ARCHIVE, CardKind, ChatKind, Folder, MediaKind, Message, folder_icon,
    },
    ui::{Menu, Rustgram},
};
use crate::telegram::written::Written;
use gpui::{Context, Focusable};
use tdlib_rs::{
    enums::{
        MessageProperties, MessageContent, MessageReplyTo, MessageSender, Messages,
    },
    functions, types,
};

impl Rustgram {
    pub fn mark_read(&mut self, chat: i64, ids: Vec<i64>, cx: &mut Context<Self>) {
        if !self.active {
            // Nobody has seen them yet.
            match &mut self.unseen {
                Some((seen, more)) if *seen == chat => more.extend(ids),
                unseen => *unseen = Some((chat, ids)),
            }
            return;
        }
        if let Some(td) = &self.td
            && !ids.is_empty()
        {
            let topic = self.thread.as_ref().is_some_and(|thread| thread.topic.is_some());
            let source = topic.then_some(tdlib_rs::enums::MessageSource::ForumTopicHistory);
            self.request(cx, functions::view_messages(chat, ids, source, true, td.client));
        }
    }

    pub fn load_history(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let Some(chat) = self.chat_mut(id) else { return };
        if chat.end != i64::MAX {
            // Back from an old message to the newest ones
            (chat.start, chat.end) = (i64::MAX, i64::MAX);
            (chat.loaded, chat.complete, chat.loading) = (false, false, false);
        }
        if std::mem::replace(&mut chat.loaded, true) {
            let ids = chat.messages.last().map(|m| m.id).into_iter().collect();
            if self.log_shown().is_none() {
                self.mark_read(id, ids, cx);
            }
            return;
        }
        cx.spawn(async move |this, cx| {
            // TDLib may answer with fewer messages than asked, so ask again.
            let mut found: Vec<types::Message> = Vec::new();
            while found.len() < HISTORY {
                let from = found.last().map_or(0, |m| m.id);
                let left = (HISTORY - found.len()) as i32;
                match functions::get_chat_history(id, from, 0, left, false, client).await {
                    Ok(Messages::Messages(page)) => {
                        let before = found.len();
                        found.extend(page.messages.into_iter().flatten());
                        if found.len() == before {
                            break;
                        }
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        break;
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                // An old message may have been opened meanwhile.
                let first = match this.chat_mut(id) {
                    Some(chat) if chat.start == i64::MAX => {
                        chat.start = found.last().map_or(0, |m| m.id);
                        true
                    }
                    _ => false,
                };
                // Oldest first, so that replies find their originals.
                for message in found.iter().rev() {
                    this.insert(message, cx);
                }
                // The chat may have been opened again, at what is unread.
                if first && this.bar.after == 0 {
                    let newest = found.first().map(|m| m.id).into_iter().collect();
                    if this.log_shown().is_none() {
                        this.mark_read(id, newest, cx);
                    }
                    if this.selected == Some(id) && this.thread.is_none() {
                        this.rebuild();
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Adds a message to its chat, keeping the order and skipping duplicates.
    pub fn insert(&mut self, message: &types::Message, cx: &mut Context<Self>) {
        let Some(td) = &self.td else { return };
        let client = td.client;
        let converted = convert(message, &self.chats, &self.people);
        self.want_custom(&converted.reactions, cx);
        self.want_message_emoji(&converted, cx);
        let missing = converted.reply.as_ref().is_some_and(|reply| !reply.loaded);
        let Some(chat) = self.chat_mut(message.chat_id) else { return };
        match chat.messages.binary_search_by_key(&converted.id, |m| m.id) {
            Ok(at) => chat.messages[at] = converted,
            Err(at) => chat.messages.insert(at, converted),
        }
        let kind = chat.kind;
        self.fetch_content_in((message.chat_id, kind), &message.content, cx);
        if let MessageSender::User(user) = &message.sender_id
            && !message.is_outgoing
            && let Some(photo) = self.people.get(&user.user_id).map(|person| person.photo)
            && photo != 0
        {
            if let Some(td) = &mut self.td {
                td.faces.insert(photo);
            }
            self.want_files(&[photo], cx);
        }
        if missing {
            let quoted =
                matches!(&message.reply_to, Some(MessageReplyTo::Message(r)) if r.quote.is_some());
            self.fetch_reply(message.chat_id, message.id, quoted, client, cx);
        }
    }

    /// Asks for the original of a reply that is older than the loaded history.
    pub fn fetch_reply(
        &self,
        chat: i64,
        id: i64,
        quoted: bool,
        client: i32,
        cx: &mut Context<Self>,
    ) {
        cx.spawn(async move |this, cx| {
            let original = functions::get_replied_message(chat, id, client).await;
            let _ = this.update(cx, |this, cx| {
                let found = match &original {
                    Ok(tdlib_rs::enums::Message::Message(m)) => {
                        Some(convert(m, &this.chats, &this.people).as_reply())
                    }
                    _ => None,
                };
                let Some(reply) = this
                    .chat_mut(chat)
                    .and_then(|chat| chat.messages.iter_mut().find(|m| m.id == id))
                    .and_then(|m| m.reply.as_mut())
                else {
                    return;
                };
                let quote = quoted.then(|| (reply.text.clone(), reply.custom.clone(), reply.quote));
                match found {
                    Some(found) => *reply = found,
                    None => {
                        reply.text = t("lng_deleted_message").into();
                        reply.custom.clear();
                    }
                }
                if let Some(quote) = quote {
                    (reply.text, reply.custom, reply.quote) = quote;
                }
                reply.loaded = true;
                let wanted = reply.custom.clone();
                this.want_marks(&wanted, cx);
                this.refresh();
                cx.notify();
            });
        })
        .detach();
    }

    pub fn fetch_content_in(&mut self, chat: (i64, ChatKind), content: &MessageContent, cx: &mut Context<Self>) {
        self.want_map(content, cx);
        if let MessageContent::MessageStory(m) = content {
            self.want_shared_story(m.story_poster_chat_id, m.story_id, cx);
        }
        if let Some((_, Some(file))) = crate::messages::previews::page(content)
            && (self.comes_alone(chat, Kind::Photo, 0) || file.local.is_downloading_completed)
        {
            self.fetch(file, cx);
        }
        if let Some((_, file)) = lively(content) {
            self.fetch(file, cx);
        }
        if let Some((media, files)) = content_media(content) {
            let film = media.clip.map(|clip| clip.file);
            let moving = match content {
                MessageContent::MessageVideo(m) => Some(&m.video.video),
                MessageContent::MessageAnimation(m) => Some(&m.animation.animation),
                MessageContent::MessageVideoNote(m) => Some(&m.video_note.video),
                _ => None,
            };
            if let Some(file) = moving {
                crate::media::autoplay::sized(cx.entity_id(), file.id, file.size, vanishes(content));
                if media.kind == MediaKind::Video {
                    self.have(file, cx);
                }
            }
            for file in files {
                let alone = match media.kind {
                    MediaKind::Photo => self.comes_alone(chat, Kind::Photo, 0),
                    MediaKind::Gif if film == Some(file.id) => self.comes_alone(chat, Kind::Gif, file.size),
                    MediaKind::Circle if film == Some(file.id) => self.comes_alone(chat, Kind::Round, file.size),
                    _ => true,
                };
                // What is here already is shown anyway.
                if alone || file.local.is_downloading_completed {
                    self.fetch(file, cx);
                }
            }
        }
        let Some((card, wanted)) = content_card(content) else { return };
        let refused = self.layout.no_voices && matches!(card.kind, CardKind::Voice { .. });
        if let Some(file) = wanted
            && (!refused || file.local.is_downloading_completed)
        {
            self.fetch(file, cx);
        }
        match content {
            MessageContent::MessageAudio(m) => _ = self.have(&m.audio.audio, cx),
            MessageContent::MessageDocument(m) => _ = self.have(&m.document.document, cx),
            _ => {}
        }
    }

    /// Loads the chats of every folder, each once.
    pub fn load_lists(&mut self, cx: &mut Context<Self>) {
        if self.login.is_some() {
            return;
        }
        let Some(td) = &mut self.td else { return };
        let client = td.client;
        let first = td.lists.is_empty();
        let ids = [ALL, ARCHIVE].into_iter().chain(self.folders.iter().map(|folder| folder.id));
        let new: Vec<i32> = ids.filter(|id| td.lists.insert(*id)).collect();
        cx.spawn(async move |_, _| {
            for id in new {
                let list = list_of(id);
                // An error here means that every chat has been loaded.
                for _ in 0..5 {
                    if functions::load_chats(Some(list.clone()), 100, client).await.is_err() {
                        break;
                    }
                }
            }
        })
        .detach();
        if first {
            self.follow_downloads(cx);
        }
    }

    /// Opens the context menu of a message once it is known what may be done with it.
    /// `part` is the picture of an album under the mouse, for which `message` speaks.
    pub fn open_menu(
        &mut self,
        at: gpui::Point<gpui::Pixels>,
        message: Message,
        part: Option<Message>,
        cx: &mut Context<Self>,
    ) {
        // In the recent actions
        if message.id < 0 {
            return self.journal_menu(at, message.id, None, cx);
        }
        let (message, whole) = match part {
            Some(part) => (part, Some(message)),
            None => (message, None),
        };
        let Some(chat) = self.selected else { return };
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let fixed = message.media.as_ref().is_some_and(|media| {
                matches!(media.kind, MediaKind::Sticker | MediaKind::Circle)
            });
            // As TDLib has it: what only tells of an event is neither
            // edited, pinned, passed on nor copied.
            let told = message.service.is_some();
            let kept = self.is_kept(message.id);
            let edit = (message.out && !fixed && !told)
                .then(|| Written::new(message.text.clone(), &message.entities));
            let own = self.can_write();
            let secret = self.chat(chat).is_some_and(|chat| chat.secret.is_some());
            let edit = edit.filter(|_| !secret);
            let mut offered = ["👍", "❤", "🔥", "😁", "😢", "🎉", "👏"].map(String::from).to_vec();
            if secret || told {
                offered.clear();
            }
            let seen = self.demo_seen(&message);
            let menu = Menu {
                at,
                edit,
                for_self: own,
                for_all: own,
                may_pin: own && !secret && !told,
                may_forward: !secret && !told && !kept && !message.vanishes,
                may_copy: !told && !kept,
                may_save: !secret && !told && !kept && !message.vanishes,
                may_link: !secret,
                may_embed: message.views > 0,
                may_report: !message.out && message.service.is_none(),
                may_offer: self.suggest_open(chat) && message.out && !told && message.offer.is_none(),
                may_count: message.views > 0 && self.has_stats(chat),
                may_choose: false,
                up_to: false,
                foreign: None,
                choosing: None,
                kept: false,
                favorite: crate::messages::about::demo_favorite(&message),
                seen,
                offered,
                message,
                whole,
                picked: None,
                quoted: None,
                link: None,
            };
            self.show_menu(menu, cx);
            return;
        };
        let id = message.id;
        // An album has its reactions together.
        let speaker = whole.as_ref().map_or(id, |whole| whole.id);
        cx.spawn(async move |this, cx| {
            let rights = functions::get_message_properties(chat, id, client).await;
            let full = functions::get_message(chat, id, client).await;
            let favorite = match &full {
                Ok(tdlib_rs::enums::Message::Message(full)) => {
                    crate::messages::about::favorite(&full.content, client).await
                }
                Err(_) => None,
            };
            let kinds = crate::messages::reactions::allowed(chat, speaker, client).await;
            let _ = this.update(cx, |this, cx| {
                // The menu and its strip belong to the account in front.
                if !this.shown || this.selected != Some(chat) {
                    return;
                }
                let offered = this.reactions_known(speaker, kinds, cx);
                let mut menu = Menu {
                    at,
                    message,
                    whole,
                    edit: None,
                    for_self: false,
                    for_all: false,
                    may_pin: false,
                    may_forward: false,
                    may_copy: false,
                    may_save: false,
                    may_link: false,
                    may_embed: false,
                    may_report: false,
                    may_offer: false,
                    may_count: false,
                    may_choose: false,
                    up_to: false,
                    foreign: None,
                    choosing: None,
                    kept: false,
                    favorite,
                    seen: Default::default(),
                    offered,
                    picked: None,
                quoted: None,
                    link: None,
                };
                if let Ok(MessageProperties::MessageProperties(rights)) = rights {
                    menu.for_self = rights.can_be_deleted_only_for_self;
                    menu.for_all = rights.can_be_deleted_for_all_users;
                    menu.may_pin = rights.can_be_pinned;
                    menu.may_forward = rights.can_be_forwarded;
                    menu.may_copy = rights.can_be_copied;
                    menu.may_save = rights.can_be_saved;
                    menu.may_link = rights.can_get_link;
                    menu.may_offer = rights.can_add_offer;
                    menu.may_embed = rights.can_get_embedding_code;
                    menu.may_count = rights.can_get_statistics;
                    menu.may_report = rights.can_report_chat && !menu.message.out;
                    if rights.can_get_viewers || rights.can_get_read_date {
                        menu.seen = crate::messages::seen::Seen::Loading;
                        this.load_seen(chat, id, rights.can_get_viewers, cx);
                    }
                    if let Ok(tdlib_rs::enums::Message::Message(full)) = full
                        && rights.can_be_edited
                    {
                        menu.edit = editable(&full.content).map(|text| Written::read(&text));
                    }
                }
                this.show_menu(menu, cx);
            });
        })
        .detach();
    }

    /// The arrow up in an empty field edits what the user has sent last:
    /// lastEditableMessage. Returns whether there was a message to ask about.
    /// ponytail: only the last own message is asked about; Telegram Desktop
    /// goes further back until it finds one that may be edited.
    pub fn edit_last_message(&mut self, window: &mut gpui::Window, cx: &mut Context<Self>) -> bool {
        let Some(found) = self.selected.and_then(|id| self.chat(id)) else { return false };
        let root = self.thread.as_ref().map(|thread| thread.root);
        let own = |m: &&Message| {
            let sent = m.way == crate::telegram::model::Way::Sent;
            m.out && sent && m.service.is_none() && root.is_none_or(|root| m.thread == root)
        };
        let Some(message) = found.messages.iter().rfind(own).cloned() else { return false };
        let (chat, secret) = (found.id, found.secret.is_some());
        let Some(client) = self.client() else {
            // As `open_menu` decides for the made-up chats.
            let fixed = message.media.as_ref().is_some_and(|media| {
                matches!(media.kind, MediaKind::Sticker | MediaKind::Circle)
            });
            if fixed || secret {
                return false;
            }
            let text = Written::new(message.text.clone(), &message.entities);
            self.start_edit(message, &text, window, cx);
            return true;
        };
        let id = message.id;
        cx.spawn_in(window, async move |this, cx| {
            let rights = functions::get_message_properties(chat, id, client).await;
            let full = functions::get_message(chat, id, client).await;
            let (Ok(MessageProperties::MessageProperties(rights)), Ok(tdlib_rs::enums::Message::Message(full))) =
                (rights, full)
            else {
                return;
            };
            let Some(text) = editable(&full.content).filter(|_| rights.can_be_edited) else { return };
            let _ = this.update_in(cx, |this, window, cx| {
                // The user may have written something, chosen a message to
                // answer or gone away meanwhile: to another chat or thread,
                // or to another field.
                let empty = this.composer.read(cx).text().is_empty();
                let here = this.selected == Some(chat)
                    && this.thread.as_ref().map(|thread| thread.root) == root
                    && this.composer.focus_handle(cx).is_focused(window);
                if here && empty && this.editing.is_none() && this.reply_to.is_none() {
                    this.start_edit(message, &Written::read(&text), window, cx);
                }
            });
        })
        .detach();
        true
    }

    pub fn on_folders(&mut self, update: types::UpdateChatFolders, cx: &mut Context<Self>) {
        self.folder_tags = update.are_tags_enabled;
        let mut folders: Vec<Folder> = update
            .chat_folders
            .into_iter()
            .map(|info| Folder {
                id: info.id,
                name: info.name.text.text,
                icon: folder_icon(&info.icon.name),
                color: info.color_id,
                links: info.has_my_invite_links,
            })
            .collect();
        let at = (update.main_chat_list_position.max(0) as usize).min(folders.len());
        folders.insert(at, all_chats());
        if self.folder != ARCHIVE && folders.iter().all(|folder| folder.id != self.folder) {
            self.folder = ALL;
        }
        self.folders = folders;
        self.load_lists(cx);
    }

    /// Tells the sender that a voice or round message has been opened.
    pub fn mark_opened(&mut self, chat: i64, message: i64, cx: &mut Context<Self>) {
        let Some(td) = &self.td else { return };
        // It may sound from the shared media. What is of no message has a number below zero.
        let found = self.found_message(chat, message).filter(|message| message.id > 0);
        let opens = found.is_some_and(|m| {
            let voice = m.card.is_some();
            let circle = m.media.as_ref().is_some_and(|media| media.kind == MediaKind::Circle);
            !m.out && (voice || circle || m.vanishes)
        });
        if opens {
            self.request(cx, functions::open_message_content(chat, message, td.client));
        }
    }
}
