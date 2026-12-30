//! Profiles, contacts, blocking and muting.

use super::*;
use crate::{
    telegram::model::Message,
    people::profile::{Profile, Section},
    ui::Rustgram,
    media::viewer::Shot,
};
use gpui::{Context};
use tdlib_rs::{
    enums::{
        BasicGroupFullInfo, BlockList, ChatMembers, ChatPhotos, Chats, Count, FoundChatMessages,
        SupergroupFullInfo, UserFullInfo, MessageSender,
    },
    functions, types,
};

impl Rustgram {
    pub fn set_blocked(&mut self, user: i64, blocked: bool, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(profile) = &mut self.profile {
                profile.blocked = blocked;
            }
            cx.notify();
            return;
        };
        let sender = MessageSender::User(types::MessageSenderUser { user_id: user });
        let list = blocked.then_some(BlockList::Main);
        cx.spawn(async move |this, cx| {
            let result = functions::set_message_sender_block_list(sender, list, client).await;
            let _ = this.update(cx, |this, cx| {
                let text = match result {
                    Ok(()) => {
                        if let Some(profile) = &mut this.profile
                            && profile.user == user
                        {
                            profile.blocked = blocked;
                        }
                        if blocked { "Пользователь заблокирован" } else { "Пользователь разблокирован" }
                            .to_string()
                    }
                    Err(error) => {
                        // The list in the settings has believed it already.
                        if this.settings.is_some() {
                            this.load_blocked(false, cx);
                        }
                        format!("Не получилось: {}", error.message)
                    }
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    pub fn add_contact(
        &mut self,
        user: i64,
        first: String,
        last: String,
        share: bool,
        cx: &mut Context<Self>,
    ) {
        let phone = self.people.get(&user).map(|p| p.phone.clone()).unwrap_or_default();
        if let Some(td) = &self.td {
            let contact = types::ImportedContact {
                phone_number: phone,
                first_name: first,
                last_name: last,
                note: types::FormattedText::default(),
            };
            let request = functions::add_contact(user, contact, share, td.client);
            self.attempt("Не удалось добавить контакт", cx, request);
        } else if let Some(person) = self.people.get_mut(&user) {
            person.contact = true;
        }
        cx.notify();
    }

    pub fn remove_contact(&mut self, user: i64, cx: &mut Context<Self>) {
        if let Some(td) = &self.td {
            let request = functions::remove_contacts(vec![user], td.client);
            self.attempt("Не удалось удалить контакт", cx, request);
        } else if let Some(person) = self.people.get_mut(&user) {
            person.contact = false;
        }
        cx.notify();
    }

    pub fn set_muted(&mut self, id: i64, muted: bool, cx: &mut Context<Self>) {
        self.mute_for(id, if muted { crate::messages::later::FOREVER } else { 0 }, cx);
    }

    /// No notifications for so many seconds
    pub fn mute_for(&mut self, id: i64, seconds: i32, cx: &mut Context<Self>) {
        if let Some(td) = &self.td {
            let Some(settings) = td.notify.get(&id) else { return };
            let mut settings = settings.clone();
            settings.use_default_mute_for = false;
            settings.mute_for = seconds;
            let request = functions::set_chat_notification_settings(id, settings, td.client);
            self.request(cx, request);
        } else if let Some(chat) = self.chat_mut(id) {
            chat.muted = seconds > 0;
        }
        cx.notify();
    }

    /// Changes the open profile if it is still the one that was asked about.
    pub fn update_profile(
        this: &gpui::WeakEntity<Self>,
        peer: i64,
        cx: &mut gpui::AsyncApp,
        change: impl FnOnce(&mut Self, &mut Profile, &mut Context<Self>),
    ) -> bool {
        this.update(cx, |this, cx| {
            let Some(mut profile) = this.profile.take() else { return false };
            let same = profile.peer == peer;
            if same {
                change(this, &mut profile, cx);
                cx.notify();
            }
            this.profile = Some(profile);
            same
        })
        .unwrap_or(false)
    }

    /// Asks Telegram for everything a profile shows.
    pub fn load_profile(&mut self, peer: i64, cx: &mut Context<Self>) {
        let Some(td) = &self.td else { return };
        let (client, public) = (td.client, td.usernames.get(&peer).cloned());
        let user = self.chat(peer).map_or(peer, |chat| chat.peer);
        let title = self.chat(peer).map(|chat| chat.title.clone());
        let title = title.or(self.people.get(&peer).map(|p| p.name.clone())).unwrap_or_default();
        if let Some(person) = self.people.get(&user) {
            self.want_files(&[person.photo], cx);
        }
        cx.spawn(async move |this, cx| {
            let mut lines: Vec<(String, &'static str)> = Vec::new();
            let (mut members, mut groups) = (Vec::new(), Vec::new());
            let mut photos: Vec<types::ChatPhoto> = Vec::new();
            let (mut gifts, mut blocked, mut personal) = (0, false, 0);
            let mut tunes = 0;
            if let Some(name) = public {
                lines.push((format!("https://t.me/{name}"), "Ссылка"));
            }
            let mut describe = |text: String| {
                if !text.is_empty() {
                    lines.push((text, "Описание"));
                }
            };
            if user > 0 {
                // Without a chat there is nothing to count or to write to.
                let _ = functions::create_private_chat(user, false, client).await;
                if let Ok(UserFullInfo::UserFullInfo(info)) =
                    functions::get_user_full_info(user, client).await
                {
                    gifts = info.gift_count;
                    if info.first_profile_audio.is_some()
                        && let Ok(tdlib_rs::enums::Audios::Audios(found)) =
                            functions::get_user_profile_audios(user, 0, 1, client).await
                    {
                        tunes = found.total_count;
                    }
                    blocked = matches!(info.block_list, Some(BlockList::Main));
                    if let Some(bot) = &info.bot_info {
                        describe(bot.short_description.clone());
                    }
                    if let Some(bio) = info.bio.filter(|bio| !bio.text.is_empty()) {
                        lines.push((bio.text, "О себе"));
                    }
                    if let Some(date) = info.birthdate {
                        lines.push((birthday(&date), "День рождения"));
                    }
                    if info.personal_chat_id != 0
                        && let Ok(tdlib_rs::enums::Chat::Chat(channel)) =
                            functions::get_chat(info.personal_chat_id, client).await
                    {
                        personal = channel.id;
                        lines.push((channel.title, crate::people::profile::PERSONAL));
                    }
                    if let Some(info) = &info.business_info {
                        lines.extend(crate::groups::boosts::company(info));
                    }
                    if let Some(note) = info.note.filter(|note| !note.text.is_empty()) {
                        lines.push((note.text, crate::settings::account::NOTE));
                    }
                    if info.group_in_common_count > 0
                        && let Ok(Chats::Chats(found)) =
                            functions::get_groups_in_common(user, 0, 100, client).await
                    {
                        groups = found.chat_ids;
                    }
                }
                if let Ok(ChatPhotos::ChatPhotos(found)) =
                    functions::get_user_profile_photos(user, 0, 50, client).await
                {
                    photos = found.photos;
                }
            } else if user < CHANNELS {
                let id = CHANNELS - user;
                if let Ok(SupergroupFullInfo::SupergroupFullInfo(info)) =
                    functions::get_supergroup_full_info(id, client).await
                {
                    describe(info.description);
                    photos.extend(info.photo);
                    if info.can_get_members
                        && let Ok(ChatMembers::ChatMembers(found)) =
                            functions::get_supergroup_members(id, None, 0, 200, client).await
                    {
                        members = found.members;
                    }
                }
            } else if let Ok(BasicGroupFullInfo::BasicGroupFullInfo(info)) =
                functions::get_basic_group_full_info(-user, client).await
            {
                describe(info.description);
                photos.extend(info.photo);
                members = info.members;
            }
            let members: Vec<_> = crate::groups::manage::users(&members).collect();
            let goes_on = Self::update_profile(&this, peer, cx, |this, profile, cx| {
                let photo = |(id, _): &(i64, _)| Some(this.people.get(id)?.photo);
                let faces: Vec<i32> = members.iter().filter_map(photo).collect();
                this.want_files(&faces, cx);
                profile.lines.extend(lines);
                profile.gifts = gifts;
                if tunes > 0 {
                    profile.counts.push((Section::Tunes, tunes));
                }
                profile.blocked = blocked;
                profile.personal = personal;
                if user < 0 {
                    this.known.entry(peer).or_default().statuses.extend(members);
                }
                profile.photos = photos
                    .iter()
                    .enumerate()
                    .filter_map(|(i, photo)| {
                        Some(Shot {
                            vanishes: false,
                            chat: peer,
                            message: -(i as i64) - 1,
                            title: title.clone(),
                            date: photo.added_date as i64,
                            caption: String::new(),
                            media: photo_media(&photo.sizes, &photo.minithumbnail)?.0,
                        })
                    })
                    .collect();
                if !groups.is_empty() {
                    profile.counts.push((Section::Groups, groups.len() as i32));
                    profile.groups = groups;
                }
            });
            let _ = this.update(cx, |this, cx| {
                if user < 0 {
                    this.show_members(peer);
                    cx.notify();
                }
            });
            if !goes_on {
                return;
            }
            for section in Section::SHARED {
                let count = functions::get_chat_message_count(
                    peer,
                    None,
                    section_filter(section),
                    false,
                    client,
                );
                let Ok(Count::Count(count)) = count.await else { continue };
                let goes_on = Self::update_profile(&this, peer, cx, |_, profile, _| {
                    if count.count > 0 {
                        // Groups in common stay last.
                        let at = profile.counts.iter().position(|(s, _)| *s == Section::Groups);
                        let at = at.unwrap_or(profile.counts.len());
                        profile.counts.insert(at, (section, count.count));
                    }
                });
                if !goes_on {
                    return;
                }
            }
        })
        .detach();
    }

    /// Loads the next page of the open section.
    pub fn load_shared(&mut self, cx: &mut Context<Self>) {
        if self.load_album(cx) || self.load_songs(cx) {
            return;
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let Some(profile) = &mut self.profile else { return };
        let Some(section) = profile.section else { return };
        profile.loading = true;
        let (peer, from) = (profile.peer, profile.next);
        cx.spawn(async move |this, cx| {
            let found = functions::search_chat_messages(
                peer,
                None,
                String::new(),
                None,
                from,
                0,
                60,
                Some(section_filter(section)),
                client,
            )
            .await;
            Self::update_profile(&this, peer, cx, |this, profile, cx| {
                if profile.section != Some(section) {
                    return;
                }
                profile.loading = false;
                let found = match found {
                    Ok(FoundChatMessages::FoundChatMessages(found)) => found,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        return;
                    }
                };
                profile.next = found.next_from_message_id;
                let messages: Vec<Message> = found
                    .messages
                    .iter()
                    .map(|message| convert(message, &this.chats, &this.people))
                    .filter(|message| profile.shared.iter().all(|old| old.id != message.id))
                    .collect();
                let thumbs: Vec<i32> =
                    messages.iter().filter_map(|m| Some(m.media.as_ref()?.thumb)).collect();
                this.want_files(&thumbs, cx);
                profile.shared.extend(messages);
            });
        })
        .detach();
        cx.notify();
    }
}
