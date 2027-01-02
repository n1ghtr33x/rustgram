//! Everything Telegram tells by itself, one update after another.

use crate::kit::lang::say;
use super::*;
use crate::{
    chats::drafts::Draft,
    kit::{anim, lang::t},
    telegram::model::{
        Card, CardKind, Chat, ChatKind,
    },
    people::profile::Person,
    telegram::requests,
    ui::Rustgram,
};
use gpui::{Context};
use std::rc::Rc;
use tdlib_rs::{
    enums::{
        NotificationSettingsScope,
        ChatType, MessageSender, StickerType, Update, UserType,
    }, types,
};

impl Rustgram {
    /// The whole file is there: its arc closes and fades (RadialAnimation),
    /// and only then nothing is known of the transfer any more.
    pub fn transfer_over(&mut self, file: i32, cx: &mut Context<Self>) {
        let Some((done, total)) = self.progress.get(&file).copied() else { return };
        // It may be told again meanwhile.
        if total > 0 && done >= total {
            return;
        }
        let total = total.max(1);
        Rc::make_mut(&mut self.progress).insert(file, (total, total));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(anim::span(anim::RADIAL_DURATION)).await;
            let _ = this.update(cx, |this, cx| {
                // Unless it goes again
                if this.progress.get(&file).is_some_and(|(done, total)| done >= total) {
                    Rc::make_mut(&mut this.progress).remove(&file);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Applies one update. Returns whether the open chat has to be laid out again.
    pub fn on_update(&mut self, update: Update, cx: &mut Context<Self>) -> bool {
        let is_open = |this: &Self, id: i64| this.selected == Some(id);
        match update {
            Update::AuthorizationState(u) => self.on_auth(u.authorization_state, cx),
            Update::NewChat(u) => {
                self.attaching.note_chat(u.chat.id, &u.chat.permissions);
                self.on_new_chat(u.chat, cx)
            }
            Update::ChatDefaultDisableNotification(u) => {
                self.note_hushed(u.chat_id, u.default_disable_notification)
            }
            Update::MessageSuggestedPostInfo(u) => {
                let offer = crate::suggest::Offer::read(&u.suggested_post_info);
                self.on_offer(u.chat_id, u.message_id, offer);
            }
            Update::MessageFactCheck(u) => {
                if let Some(message) = self.message_mut(u.chat_id, u.message_id) {
                    message.fact = crate::messages::hush::fact(&u.fact_check);
                    self.refresh();
                }
            }
            Update::ChatPermissions(u) => {
                self.attaching.note_chat(u.chat_id, &u.permissions);
                if let Some(known) = self.known.get_mut(&u.chat_id) {
                    known.permissions = u.permissions;
                }
            }
            Update::AccentColors(u) => crate::premium::colors::learn_names(&u),
            Update::ProfileAccentColors(u) => crate::premium::colors::learn_profiles(&u),
            Update::ChatAccentColors(u) => {
                crate::kit::theme::paint(u.chat_id, u.accent_color_id);
                crate::people::tints::wear(u.chat_id, u.profile_accent_color_id);
            }
            Update::User(u) => {
                let user = u.user;
                self.attaching.note_price(user.id, user.paid_message_star_count);
                self.stars.note_user(&user);
                crate::kit::theme::paint(user.id, user.accent_color_id);
                crate::people::tints::wear(user.id, user.profile_accent_color_id);
                if user.id == self.me {
                    self.names = user.usernames.as_ref().map(crate::people::names::Names::read).unwrap_or_default();
                }
                if matches!(user.r#type, UserType::Deleted) {
                    crate::kit::theme::note_gone(user.id);
                }
                let name = match user.r#type {
                    UserType::Deleted => t("lng_deleted").into(),
                    _ => format!("{} {}", user.first_name, user.last_name).trim().to_string(),
                };
                let (online, status) = match &user.r#type {
                    UserType::Bot(_) => (false, t("lng_status_bot").into()),
                    UserType::Deleted => (false, t("own_the_account_is_deleted").into()),
                    _ => user_status(&user.status),
                };
                let own = user.id == self.me;
                let username = user.usernames.and_then(|names| {
                    // Only this one can be changed in the settings.
                    let editable = Some(names.editable_username).filter(|name| own && !name.is_empty());
                    editable.or(names.active_usernames.into_iter().next())
                });
                let photo = user.profile_photo.map_or(0, |photo| photo.small.id);
                // The row of a bot has a button for its own app.
                let app = matches!(&user.r#type, UserType::Bot(bot) if bot.has_main_web_app);
                let joins = matches!(&user.r#type, UserType::Bot(bot) if bot.can_join_groups);
                let edited = matches!(&user.r#type, UserType::Bot(bot) if bot.can_be_edited);
                if let UserType::Bot(bot) = &user.r#type {
                    self.on_tabs(user.id, bot.has_topics);
                    match bot.has_topics && !bot.allows_users_to_create_topics {
                        true => self.forums.tabs.strict.insert(user.id),
                        false => self.forums.tabs.strict.remove(&user.id),
                    };
                }
                self.chat_rows_note_bot(user.id, matches!(user.r#type, UserType::Bot(_)), app);
                let person = Person {
                    name,
                    contact: user.is_contact,
                    bot: matches!(user.r#type, UserType::Bot(_)),
                    joins,
                    edited,
                    first: user.first_name,
                    last: user.last_name,
                    online,
                    status,
                    phone: user.phone_number,
                    username: username.unwrap_or_default(),
                    photo,
                };
                self.people.insert(user.id, person);
                let badge = self.badges.entry(user.id).or_default();
                badge.update(user.verification_status.as_ref(), user.is_premium);
                if user.id == self.me {
                    self.want_files(&[photo], cx);
                }
            }
            Update::UserStatus(u) => {
                let (online, status) = user_status(&u.status);
                if let Some(user) = self.people.get_mut(&u.user_id) {
                    user.online = online;
                    user.status = status.clone();
                }
                // The usual chat and secret ones
                let private = |chat: &&mut Chat| chat.kind == ChatKind::Private;
                for chat in self.chats.iter_mut().filter(private).filter(|c| c.peer == u.user_id) {
                    chat.online = online;
                    chat.status = status.clone();
                }
            }
            Update::Option(u) if u.name == "my_id" => {
                if let tdlib_rs::enums::OptionValue::Integer(v) = u.value {
                    self.me = v.value;
                }
            }
            Update::Option(u) if ["message_text_length_max", "message_caption_length_max"].contains(&&*u.name) => {
                if let tdlib_rs::enums::OptionValue::Integer(v) = u.value {
                    self.attaching.limits[usize::from(u.name.contains("caption"))] = v.value as usize;
                }
            }
            Update::Option(u) if crate::premium::knows(&u.name) => self.premium.note_option(u.name, &u.value),
            Update::Option(u) if crate::suggest::OPTIONS.contains(&&*u.name) => self.suggest.note_option(u.name, &u.value),
            Update::Supergroup(u) => {
                let group = u.supergroup;
                let id = requests::supergroup(group.id);
                self.stars.note_group(id, &group);
                self.talks.note_auto(id, group.is_channel && group.has_automatic_translation);
                self.badges.entry(id).or_default().update(group.verification_status.as_ref(), false);
                self.letters.note_group(
                    id,
                    group.is_direct_messages_group,
                    group.is_administered_direct_messages_group,
                );
                let name = group.usernames.and_then(|names| names.active_usernames.into_iter().next());
                if let (Some(td), Some(name)) = (&mut self.td, name) {
                    td.usernames.insert(id, name);
                }
                self.attaching.note_price(id, group.paid_message_star_count);
                self.attaching.note_status(id, &group.status);
                self.on_tabs(id, group.is_forum && group.has_forum_tabs);
                self.on_group(id, group.member_count, &group.status, group.is_channel, group.is_forum);
            }
            Update::BasicGroup(u) => {
                let group = u.basic_group;
                self.attaching.note_status(-group.id, &group.status);
                self.on_group(-group.id, group.member_count, &group.status, false, false);
            }
            Update::ChatViewAsTopics(u) => self.on_view_as_topics(u.chat_id, u.view_as_topics),
            Update::SecretChat(u) => self.on_secret(&u.secret_chat),
            Update::ChatMessageAutoDeleteTime(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.timer = u.message_auto_delete_time;
                }
            }
            Update::ChatPendingJoinRequests(u) => {
                let count = u.pending_join_requests.map_or(0, |asks| asks.total_count);
                self.on_asks(u.chat_id, count, cx);
            }
            Update::ChatEmojiStatus(u) => {
                let peer = self.chat(u.chat_id).map_or(u.chat_id, |chat| chat.peer);
                self.set_status_emoji(peer, u.emoji_status.as_ref(), cx);
            }
            Update::SavedMessagesTopic(u) => self.on_saved(u.topic),
            Update::DefaultReactionType(u) => {
                self.quick = Some(requests::reaction_kind(&u.reaction_type));
            }
            Update::ActiveEmojiReactions(u) => self.reactions.active = u.emojis,
            Update::AnimatedEmojiMessageClicked(u) => {
                self.show_tap(u.chat_id, u.message_id, Some(u.sticker.sticker), cx)
            }
            Update::DirectMessagesChatTopic(u) => {
                self.stars.note_talk(&u.topic);
                self.on_talk(u.topic)
            }
            Update::ContactCloseBirthdays(u) => {
                // Yesterday and tomorrow come too.
                let (_, month, day) = crate::telegram::model::civil(crate::telegram::model::day(crate::telegram::model::now()));
                let today = |date: &types::Birthdate| {
                    (date.month, date.day) == (month as i32, day as i32)
                };
                let people = u.close_birthday_users.into_iter();
                let people = people.filter(|user| today(&user.birthdate)).map(|user| user.user_id);
                self.birthdays = people.filter(|user| *user != self.me).collect();
            }
            Update::ChatTitle(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    // Somebody who has deleted the account has no name any more.
                    if u.title.is_empty() {
                        crate::kit::theme::note_gone(u.chat_id);
                    }
                    chat.title = if u.title.is_empty() { t("lng_deleted").into() } else { u.title };
                }
            }
            // Changed here or on another device
            Update::UserPrivacySettingRules(u) => self.rules_changed(&u.setting, &u.rules, cx),
            Update::ChatMessageSender(u) => self.put_speaker(u.chat_id, u.message_sender_id, cx),
            Update::ChatPhoto(u) => self.want_photo(u.chat_id, u.photo, cx),
            Update::File(u) => {
                let (file, total) = (&u.file, u.file.size.max(u.file.expected_size));
                let done = if file.remote.is_uploading_active {
                    Some(file.remote.uploaded_size)
                } else if file.local.is_downloading_active {
                    Some(file.local.downloaded_size)
                } else {
                    None
                };
                // Both: a file of Telegram counts as sent, and one that is sent is here.
                let whole = file.local.is_downloading_completed && file.remote.is_uploading_completed;
                match done {
                    // All of it is there only when the file is told to be whole.
                    Some(done) => {
                        let done = if total > 0 { done.min(total - 1) } else { done };
                        Rc::make_mut(&mut self.progress).insert(file.id, (done, total));
                    }
                    None if whole => self.transfer_over(file.id, cx),
                    None => drop(Rc::make_mut(&mut self.progress).remove(&file.id)),
                }
                if file.local.is_downloading_completed {
                    self.have(file, cx);
                }
            }
            Update::FileAddedToDownloads(_)
            | Update::FileDownload(_)
            | Update::FileRemovedFromDownloads(_) => self.downloads_changed(cx),
            Update::ForumTopicInfo(u) => self.on_topic_info(u.info, cx),
            Update::ForumTopic(u) => return self.on_topic(u, cx),
            Update::NotificationGroup(u) => self.on_notifications(u, cx),
            Update::ChatFolders(u) => self.on_folders(u, cx),
            Update::ChatPosition(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    apply_position(chat, &u.position);
                }
            }
            Update::ChatLastMessage(u) => {
                let last =
                    u.last_message.as_ref().map(|m| convert(m, &self.chats, &self.people));
                if let Some(last) = &last {
                    self.want_message_emoji(last, cx);
                }
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.last = last;
                    for position in &u.positions {
                        apply_position(chat, position);
                    }
                }
            }
            Update::ChatReadInbox(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.unread = u.unread_count;
                    chat.read_inbox = u.last_read_inbox_message_id;
                }
            }
            Update::ChatUnreadMentionCount(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.mentions = u.unread_mention_count;
                }
            }
            Update::MessageMentionRead(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.mentions = u.unread_mention_count;
                }
            }
            Update::ChatUnreadReactionCount(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.hearts = u.unread_reaction_count;
                }
            }
            Update::MessageUnreadReactions(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.hearts = u.unread_reaction_count;
                }
                self.on_unread_reactions(u, cx);
            }
            Update::ChatReadOutbox(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.read_outbox = u.last_read_outbox_message_id;
                }
                return is_open(self, u.chat_id);
            }
            Update::ChatNotificationSettings(u) => {
                let usual = self.td.as_ref().map_or([false; 3], |td| td.usual);
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.muted = is_muted(&u.notification_settings, usual[chat.kind as usize]);
                }
                if let Some(td) = &mut self.td {
                    td.notify.insert(u.chat_id, u.notification_settings);
                }
            }
            Update::ScopeNotificationSettings(u) => {
                let kind = match u.scope {
                    NotificationSettingsScope::PrivateChats => ChatKind::Private,
                    NotificationSettingsScope::GroupChats => ChatKind::Group,
                    NotificationSettingsScope::ChannelChats => ChatKind::Channel,
                };
                let muted = u.notification_settings.mute_for > 0;
                self.note_scope(kind, u.notification_settings, cx);
                if let Some(td) = &mut self.td {
                    td.usual[kind as usize] = muted;
                    for chat in self.chats.iter_mut().filter(|chat| chat.kind == kind) {
                        if let Some(settings) = td.notify.get(&chat.id) {
                            chat.muted = is_muted(settings, muted);
                        }
                    }
                }
            }
            Update::ChatDraftMessage(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    for position in &u.positions {
                        apply_position(chat, position);
                    }
                }
                self.on_draft(u.chat_id, 0, u.draft_message.as_ref().and_then(Draft::read), cx);
            }
            Update::ChatIsTranslatable(u) => self.on_translatable(u.chat_id, u.is_translatable, cx),
            Update::ChatHasProtectedContent(u) => self.on_protected(u.chat_id, u.has_protected_content, cx),
            Update::ChatIsMarkedAsUnread(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.marked = u.is_marked_as_unread;
                }
            }
            Update::ChatAction(u) => {
                let who = match &u.sender_id {
                    MessageSender::User(user) => user.user_id,
                    MessageSender::Chat(chat) => chat.chat_id,
                };
                self.on_action(u.chat_id, who, &u.action, cx);
            }
            Update::MessageIsPinned(u) => {
                self.mark_pinned(u.chat_id, u.message_id, u.is_pinned, cx)
            }
            Update::NewMessage(u) if u.message.scheduling_state.is_some() => {
                self.load_later(u.message.chat_id, cx)
            }
            Update::MessageSendSucceeded(u) if u.message.scheduling_state.is_some() => {
                self.load_later(u.message.chat_id, cx)
            }
            Update::ChatHasScheduledMessages(u) => {
                // Those of other chats are asked for when the chat is opened.
                if !u.has_scheduled_messages {
                    self.later.remove(&u.chat_id);
                } else if self.selected == Some(u.chat_id) {
                    self.load_later(u.chat_id, cx);
                }
            }
            Update::NewMessage(u) => {
                let id = u.message.chat_id;
                self.on_invitation(&u.message, cx);
                if u.message.is_outgoing
                    && let Some(tdlib_rs::enums::MessageReplyTo::Message(answered)) = &u.message.reply_to
                {
                    self.bot_keyboard_used(id, answered.message_id, cx);
                }
                if let MessageSender::User(user) = &u.message.sender_id {
                    self.typing.end(id, user.user_id);
                }
                self.on_topic_message(&u.message, cx);
                let thread = requests::thread_of(&u.message.topic_id);
                let comment = self
                    .thread
                    .as_ref()
                    .is_some_and(|open| open.chat == id && open.root == thread);
                if comment || self.chat(id).is_some_and(|chat| chat.loaded) {
                    self.insert(&u.message, cx);
                }
                if is_open(self, id) {
                    self.play_effect(id, u.message.id, u.message.effect_id, cx);
                    self.sticker_effect(id, u.message.id, cx);
                }
                if is_open(self, id) && (comment || self.thread.is_none()) {
                    if u.message.is_outgoing {
                        // What the user sends has to be seen.
                        self.bar.after = 0;
                        self.refresh();
                        self.to_end(cx);
                        return false;
                    }
                    if comment {
                        // Not while the user is in an older part
                        if self.thread.as_ref().is_some_and(|open| open.end == i64::MAX) {
                            self.mark_read(id, vec![u.message.id], cx);
                        }
                    } else {
                        // Only if it is on the screen
                        self.read_soon(cx);
                    }
                    return true;
                }
            }
            Update::MessageSendSucceeded(u) => {
                let id = u.message.chat_id;
                if let Some(chat) = self.chat_mut(id) {
                    chat.messages.retain(|m| m.id != u.old_message_id);
                }
                self.renumber(id, u.old_message_id, u.message.id);
                if let Some(showing) = &mut self.effects.showing
                    && (showing.chat, showing.message) == (id, u.old_message_id)
                {
                    showing.message = u.message.id;
                }
                if let Some(tap) = &mut self.effects.tap {
                    tap.moved(id, u.old_message_id, u.message.id);
                }
                self.insert(&u.message, cx);
                if let Some(reply) = &mut self.reply_to
                    && reply.id == u.old_message_id
                {
                    reply.id = u.message.id;
                }
                return is_open(self, id);
            }
            Update::AvailableMessageEffects(u) => {
                self.effects.offered = u.reaction_effect_ids;
                self.effects.offered.extend(u.sticker_effect_ids);
            }
            Update::SupergroupFullInfo(u) => {
                let linked = u.supergroup_full_info.linked_chat_id;
                self.linked.insert(CHANNELS - u.supergroup_id, linked);
                self.stars.note_full(CHANNELS - u.supergroup_id, &u.supergroup_full_info);
                let letters = u.supergroup_full_info.direct_messages_chat_id;
                self.letters.note_channel(CHANNELS - u.supergroup_id, letters);
                if u.supergroup_full_info.can_get_statistics {
                    self.counted.insert(CHANNELS - u.supergroup_id);
                }
                cx.notify();
                let slow = u.supergroup_full_info.slow_mode_delay;
                self.known.entry(CHANNELS - u.supergroup_id).or_default().slow = slow;
                let left = u.supergroup_full_info.slow_mode_delay_expires_in;
                self.put_slow(CHANNELS - u.supergroup_id, left, cx);
                self.put_group_commands(CHANNELS - u.supergroup_id, u.supergroup_full_info.bot_commands, cx);
            }
            Update::BasicGroupFullInfo(u) => {
                self.put_group_commands(-u.basic_group_id, u.basic_group_full_info.bot_commands, cx)
            }
            Update::MessageSendFailed(u) => {
                let id = u.message.chat_id;
                self.tell_not_sent(id, &u.error, cx);
                if let Some(chat) = self.chat_mut(id) {
                    chat.messages.retain(|m| m.id != u.old_message_id);
                }
                // It stays in the chat, so that nothing written is lost.
                self.insert(&u.message, cx);
                return is_open(self, id);
            }
            Update::MessageContent(u) => {
                self.on_invitation_changed(u.chat_id, u.message_id, &u.new_content, cx);
                let mut tasks = None;
                if let Some(message) = self.message_mut(u.chat_id, u.message_id) {
                    tasks = message.tasks.clone();
                    let told = message.service.map(|_| message.text.clone());
                    fill(message, &u.new_content);
                    // What happened stays the same, and it names people.
                    if let Some(told) = told {
                        message.text = told;
                        message.entities.clear();
                    }
                    let wanted = crate::telegram::model::marks(&message.entities);
                    self.want_marks(&wanted, cx);
                    let kind = self.chat(u.chat_id).map_or(ChatKind::Private, |chat| chat.kind);
                    self.fetch_content_in((u.chat_id, kind), &u.new_content, cx);
                }
                // Bots change their messages often; the chat must not jump.
                if is_open(self, u.chat_id) {
                    // What is answered and what is pinned are copies: what is
                    // hidden from now on may not stay in sight there.
                    if let Some(reply) = self.reply_to.as_mut().filter(|reply| reply.id == u.message_id) {
                        fill(reply, &u.new_content);
                    }
                    self.pins_changed(u.message_id, cx);
                    self.tasks_changed(u.chat_id, u.message_id, tasks);
                    self.refresh();
                }
                self.passing_changed(u.chat_id, u.message_id, Some(&u.new_content));
            }
            Update::MessageEdited(u) => {
                let message = self
                    .chat_mut(u.chat_id)
                    .and_then(|chat| chat.messages.iter_mut().find(|m| m.id == u.message_id));
                if let Some(message) = message {
                    message.edited = u.edit_date as i64;
                    message.buttons = requests::buttons(&u.reply_markup);
                    message.buttons.extend(message.offer.iter().flat_map(crate::suggest::Offer::buttons));
                }
                if is_open(self, u.chat_id) {
                    self.refresh();
                }
            }
            Update::MessageInteractionInfo(u) => {
                let reactions = requests::reactions(&u.interaction_info);
                self.want_custom(&reactions, cx);
                let count = requests::comments(&u.interaction_info);
                let group = self.chat(u.chat_id).is_some_and(|chat| chat.kind == ChatKind::Group);
                let (repliers, fresh) = repliers(&u.interaction_info);
                if let Some(message) = self.message_mut(u.chat_id, u.message_id) {
                    message.reactions = reactions;
                    message.given = given(&u.interaction_info);
                    if message.views > 0 {
                        message.views = u.interaction_info.as_ref().map_or(0, |i| i.view_count).max(message.views);
                    }
                    if group {
                        message.replies = count.unwrap_or_default();
                    }
                    // Only posts have them from the start.
                    if message.comments.is_some() && count.is_some() {
                        message.comments = count;
                        (message.repliers, message.fresh_comments) = (repliers, fresh);
                    }
                }
                if let (Some(thread), Some(count)) = (&mut self.thread, count)
                    && (thread.channel, thread.post) == (u.chat_id, u.message_id)
                {
                    thread.count = count;
                }
                if is_open(self, u.chat_id) {
                    self.refresh();
                }
            }
            Update::ChatOnlineMemberCount(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.present = u.online_member_count;
                }
            }
            Update::ChatActionBar(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    let bar = u.action_bar.as_ref();
                    chat.offer = bar.and_then(|bar| crate::people::strangers::Offer::new(bar, chat.kind));
                }
            }
            Update::UnconfirmedSession(u) => {
                self.entrance = u.session.map(crate::people::strangers::Entrance::new);
            }
            Update::ConnectionState(u) => self.on_connection(&u.state, cx),
            Update::ChatReplyMarkup(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.keyboard_message = u.reply_markup_message_id;
                }
                if is_open(self, u.chat_id) {
                    self.load_keyboard(u.chat_id, cx);
                }
            }
            Update::StoryPostSucceeded(u) => {
                self.on_story_posted((u.story.poster_chat_id, u.old_story_id), None, cx)
            }
            Update::StoryPostFailed(u) => {
                self.on_story_posted((u.story.poster_chat_id, u.story.id), Some(u.error.message), cx)
            }
            Update::Call(u) => self.on_call(u.call, cx),
            Update::ChatVideoChat(u) => {
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.calling = u.video_chat.has_participants;
                }
                self.on_chat_room(u.chat_id, u.video_chat.group_call_id, cx)
            }
            Update::GroupCall(u) => self.on_room(u.group_call, cx),
            Update::GroupCallParticipant(u) => self.on_room_member(u.group_call_id, &u.participant, cx),
            Update::GroupCallParticipants(u) => {
                self.on_room_keys(u.group_call_id, u.participant_user_ids, cx)
            }
            Update::GroupCallVerificationState(u) => {
                self.on_room_emojis(u.group_call_id, u.emojis, cx)
            }
            Update::NewGroupCallMessage(u) => self.on_room_word(u.group_call_id, u.message, cx),
            Update::GroupCallMessagesDeleted(u) => {
                self.drop_room_words(u.group_call_id, &u.message_ids, cx)
            }
            Update::GroupCallMessageSendFailed(u) => {
                self.room_word_failed(u.group_call_id, u.message_id, &u.error, cx)
            }
            Update::NewCallSignalingData(u) => self.on_call_signal(u.call_id, u.data),
            Update::WebAppMessageSent(u) => self.on_app_message_sent(u.web_app_launch_id, cx),
            Update::ChatActiveStories(u) => self.on_stories(u.active_stories),
            Update::Story(u) => self.on_story(&u.story, cx),
            Update::StoryDeleted(u) => self.story_gone(u.story_poster_chat_id, u.story_id, cx),
            Update::StoryStealthMode(u) => {
                self.tales.stealth = (u.active_until_date.into(), u.cooldown_until_date.into())
            }
            Update::MessageContentOpened(u) => {
                let message = self
                    .chat_mut(u.chat_id)
                    .and_then(|chat| chat.messages.iter_mut().find(|m| m.id == u.message_id));
                if let Some(Card { kind: CardKind::Voice { heard, .. }, .. }) =
                    message.and_then(|m| m.card.as_mut())
                {
                    *heard = true;
                }
                if is_open(self, u.chat_id) {
                    self.refresh();
                }
            }
            Update::DeleteMessages(u) if u.is_permanent => {
                self.end_invitation(u.chat_id, &u.message_ids, cx);
                self.forget_talks(u.chat_id, &u.message_ids, cx);
                let gone = self
                    .playing
                    .borrow()
                    .as_ref()
                    .is_some_and(|p| u.message_ids.iter().any(|id| p.plays(u.chat_id, *id)));
                if gone {
                    self.stop_playing(cx);
                }
                self.on_topic_deletion(u.chat_id, &u.message_ids, cx);
                self.depart(u.chat_id, &u.message_ids, cx);
                self.unchoose_deleted(u.chat_id, &u.message_ids);
                self.media_gone(u.chat_id, &u.message_ids);
                crate::media::player_bar::forget((self.client(), u.chat_id), &u.message_ids);
                u.message_ids.iter().for_each(|id| self.passing_changed(u.chat_id, *id, None));
                if let Some(chat) = self.chat_mut(u.chat_id) {
                    chat.messages.retain(|m| !u.message_ids.contains(&m.id));
                }
                if is_open(self, u.chat_id)
                    && self.reply_to.as_ref().is_some_and(|m| u.message_ids.contains(&m.id))
                {
                    self.reply_to = None;
                }
                if is_open(self, u.chat_id)
                    && self.editing.as_ref().is_some_and(|m| u.message_ids.contains(&m.id))
                {
                    self.cancel_edit(cx);
                }
                return is_open(self, u.chat_id);
            }
            Update::ServiceNotification(u) => self.on_service(u, cx),
            Update::AttachmentMenuBots(u) => self.on_menu_bots(u.bots, cx),
            Update::InstalledStickerSets(u) => {
                // Masks are not in the panel.
                if u.sticker_type != StickerType::Mask {
                    self.panel_stale(cx);
                }
                self.sets_moved(u.sticker_type, cx);
            }
            Update::RecentStickers(types::UpdateRecentStickers { is_attached: false, .. })
            | Update::FavoriteStickers(_) => self.panel_stale(cx),
            Update::EmojiChatThemes(u) => self.on_looks(u.chat_themes, cx),
            Update::ChatTheme(u) => self.on_chat_look(u.chat_id, u.theme.as_ref(), cx),
            Update::ChatBackground(u) => self.on_wall(u.chat_id, u.background.as_ref(), cx),
            Update::FreezeState(u) => self.on_freeze(u, cx),
            Update::TermsOfService(u) => self.on_terms(u, cx),
            Update::SuggestedActions(u) => self.on_suggestions(u, cx),
            Update::ReactionNotificationSettings(u) => {
                self.reaction_alerts = Some(u.notification_settings)
            }
            Update::SpeedLimitNotification(u) => {
                let what = if u.is_upload { t("lng_sr_chat_sending") } else { t("lng_sr_message_downloading") };
                self.notify_user(say("own_is_slower_only_premium", &[("what", &what)]), cx);
            }
            Update::ChatBusinessBotManageBar(told) => {
                self.business_bar_told(told.chat_id, told.business_bot_manage_bar, cx)
            }
            Update::UserFullInfo(told) => {
                self.business_full_told(told.user_id, &told.user_full_info, cx);
                self.star_update(Update::UserFullInfo(told), cx)
            }
            Update::QuickReplyShortcut(_)
            | Update::QuickReplyShortcutDeleted(_)
            | Update::QuickReplyShortcuts(_)
            | Update::QuickReplyShortcutMessages(_) => self.business_reply_told(update, cx),
            Update::GiftAuctionState(u) => self.gift_auction_changed(u.state, cx),
            update => self.star_update(update, cx),
        }
        false
    }

    pub fn on_new_chat(&mut self, raw: types::Chat, cx: &mut Context<Self>) {
        crate::kit::theme::paint(raw.id, raw.accent_color_id);
        crate::people::tints::wear(raw.id, raw.profile_accent_color_id);
        if raw.emoji_status.is_some() {
            let peer = match &raw.r#type {
                ChatType::Private(p) => p.user_id,
                ChatType::Secret(s) => s.user_id,
                _ => raw.id,
            };
            self.set_status_emoji(peer, raw.emoji_status.as_ref(), cx);
        }
        let Some(td) = &mut self.td else { return };
        td.notify.insert(raw.id, raw.notification_settings.clone());
        let usual = td.usual;
        let kind = match &raw.r#type {
            ChatType::Private(_) | ChatType::Secret(_) => ChatKind::Private,
            ChatType::BasicGroup(_) => ChatKind::Group,
            ChatType::Supergroup(s) if s.is_channel => ChatKind::Channel,
            ChatType::Supergroup(_) => ChatKind::Group,
        };
        self.note_hushed(raw.id, raw.default_disable_notification);
        self.on_view_as_topics(raw.id, raw.view_as_topics);
        let mut chat = Chat::new(raw.id, kind, raw.title.clone());
        chat.room = raw.video_chat.group_call_id;
        chat.calling = raw.video_chat.has_participants;
        match &raw.r#type {
            ChatType::Private(p) => {
                chat.peer = p.user_id;
                chat.bot = self.people.get(&p.user_id).is_some_and(|person| person.bot);
                chat.main_app = self.chat_list.apps.contains(&p.user_id);
            }
            ChatType::Secret(s) => {
                chat.peer = s.user_id;
                let known = self.secrets.get(&s.secret_chat_id).cloned();
                chat.secret = Some(known.unwrap_or(crate::chats::secret::Secret {
                    id: s.secret_chat_id,
                    ..Default::default()
                }));
            }
            _ => {}
        }
        chat.timer = raw.message_auto_delete_time;
        chat.subscribed = self.chat_list.paid.contains(&raw.id);
        chat.requests = raw.pending_join_requests.as_ref().map_or(0, |asks| asks.total_count);
        self.business_bar_told(raw.id, raw.business_bot_manage_bar.clone(), cx);
        let bar = raw.action_bar.as_ref();
        chat.offer = bar.and_then(|bar| crate::people::strangers::Offer::new(bar, kind));
        chat.unread = raw.unread_count;
        chat.read_inbox = raw.last_read_inbox_message_id;
        (chat.mentions, chat.hearts) = (raw.unread_mention_count, raw.unread_reaction_count);
        chat.read_outbox = raw.last_read_outbox_message_id;
        chat.muted = is_muted(&raw.notification_settings, usual[kind as usize]);
        chat.marked = raw.is_marked_as_unread;
        chat.draft = raw.draft_message.as_ref().and_then(Draft::read);
        chat.erase = (raw.can_be_deleted_only_for_self, raw.can_be_deleted_for_all_users);
        chat.protected = raw.has_protected_content;
        chat.translatable = raw.is_translatable;
        chat.last = raw.last_message.as_ref().map(|m| convert(m, &self.chats, &self.people));
        if let Some(last) = &chat.last {
            self.want_message_emoji(last, cx);
        }
        for position in &raw.positions {
            apply_position(&mut chat, position);
        }
        if raw.id == self.me {
            chat.title = t("lng_saved_messages").into();
        } else if let Some(user) = self.people.get(&chat.peer) {
            chat.online = user.online;
            chat.status = user.status.clone();
            if chat.title.is_empty() {
                chat.title = user.name.clone();
            }
            // A secret chat has a number of its own.
            if crate::kit::theme::is_gone(chat.peer) {
                crate::kit::theme::note_gone(chat.id);
            }
        }
        if let Some(group) = self.td.as_ref().and_then(|td| td.groups.get(&raw.id)) {
            group.describe(&mut chat);
        }
        chat.keyboard_message = raw.reply_markup_message_id;
        let (theme, wall) = (raw.theme.clone(), raw.background.clone());
        if self.chat(raw.id).is_none() {
            self.chats.push(chat);
        }
        self.on_chat_look(raw.id, theme.as_ref(), cx);
        self.on_wall(raw.id, wall.as_ref(), cx);
        self.want_photo(raw.id, raw.photo, cx);
        if raw.video_chat.has_participants {
            self.want_room(raw.id, cx);
        }
    }
}
