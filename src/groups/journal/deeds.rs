//! What the recent actions of a chat say: history_admin_log_item.cpp.

use crate::{
    groups::{manage::everything, speakers::id_of},
    kit::lang::{t, tf, tn},
    messages::rich::{Entity, Kind, Link},
    telegram::{model, td::editable, written::Written},
};
use tdlib_rs::{
    enums::{ChatAvailableReactions as Reactions, ChatEventAction as Action, ChatMemberStatus as Status, MessageContent, ReactionType},
    types::{self, ChatAdministratorRights as Rights, ChatPermissions},
};

/// How an action is shown
pub enum Told {
    /// On a plate in the middle, with the new photo of the chat
    Line(Written, Option<types::ChatPhoto>),
    /// As if whoever did it said so
    Said(Written, Option<Before>),
    /// The message that it was done to
    Message(Box<types::Message>, Option<Before>),
}

/// What was there before the action
pub struct Before {
    pub label: &'static str,
    pub words: String,
    /// The message had other media.
    pub media: Option<MessageContent>,
}

/// Where the actions were done
pub struct Scene<'a> {
    pub channel: bool,
    /// Whether every member may add others
    pub open: bool,
    pub me: i64,
    pub name: &'a dyn Fn(i64) -> String,
    pub username: &'a dyn Fn(i64) -> String,
}

/// The end of a key in the language files, and what it is about
type Flag<T> = (&'static str, fn(&T) -> bool);

/// The rights of an admin, in the order of ChatAdminRight
const RIGHTS: [Flag<Rights>; 12] = [
    ("change_info", |r| r.can_change_info),
    ("post_messages", |r| r.can_post_messages),
    ("edit_messages", |r| r.can_edit_messages),
    ("delete_messages", |r| r.can_delete_messages),
    ("ban_users", |r| r.can_restrict_members),
    ("invite_users", |r| r.can_invite_users),
    ("pin_messages", |r| r.can_pin_messages),
    ("add_admins", |r| r.can_promote_members),
    ("remain_anonymous", |r| r.is_anonymous),
    ("manage_calls", |r| r.can_manage_video_chats),
    ("manage_topics", |r| r.can_manage_topics),
    ("manage_direct", |r| r.can_manage_direct_messages),
];

/// What members may do, in the order of ChatRestriction
const PERMISSIONS: [Flag<ChatPermissions>; 14] = [
    ("banned_send_stickers", |p| p.can_send_other_messages),
    ("banned_embed_links", |p| p.can_add_link_previews),
    ("banned_send_polls", |p| p.can_send_polls),
    ("admin_change_info", |p| p.can_change_info),
    ("admin_invite_users", |p| p.can_invite_users),
    ("admin_pin_messages", |p| p.can_pin_messages),
    ("admin_create_topics", |p| p.can_create_topics),
    ("banned_send_photos", |p| p.can_send_photos),
    ("banned_send_videos", |p| p.can_send_videos),
    ("banned_send_video_messages", |p| p.can_send_video_notes),
    ("banned_send_music", |p| p.can_send_audios),
    ("banned_send_voice_messages", |p| p.can_send_voice_notes),
    ("banned_send_files", |p| p.can_send_documents),
    ("banned_send_messages", |p| p.can_send_basic_messages),
];

fn add(to: &mut Written, words: &Written) {
    let at = to.text.len();
    let moved = |entity: &Entity| Entity { range: entity.range.start + at..entity.range.end + at, kind: entity.kind.clone() };
    to.entities.extend(words.entities.iter().map(moved));
    to.text += &words.text;
}

/// Puts the values where their `{names}` are, together with their links.
pub fn fill(text: &str, values: &[(&str, Written)]) -> Written {
    let mut filled = Written::default();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        filled.text += before;
        let named = after.split_once('}').and_then(|(name, after)| {
            Some((&values.iter().find(|(known, _)| *known == name)?.1, after))
        });
        rest = match named {
            Some((value, after)) => {
                add(&mut filled, value);
                after
            }
            None => {
                filled.text.push('{');
                after
            }
        };
    }
    filled.text += rest;
    filled
}

pub fn linked(text: String, link: Link) -> Written {
    let entities = vec![Entity { range: 0..text.len(), kind: Kind::Link(link) }];
    Written { text, entities }
}

fn italic(mut words: Written) -> Written {
    // No font has a slanted arrow, and what comes in its place is not one.
    let arrow = '\u{2192}';
    let mut from = 0;
    let parts = words.text.split(arrow).map(|part| {
        let range = from..from + part.len();
        from = range.end + arrow.len_utf8();
        Entity { range, kind: Kind::Italic }
    });
    words.entities.splice(0..0, parts.collect::<Vec<_>>());
    words.entities.sort_by_key(|entity| entity.range.start);
    words
}

/// The lines about what is allowed now and what is not any more: CollectChanges
fn changes(all: &mut dyn Iterator<Item = (String, bool, bool)>) -> String {
    let changed: Vec<_> = all.filter(|(_, old, new)| old != new).collect();
    let part = |on: bool, sign: char| {
        let some = changed.iter().filter(move |(_, _, new)| *new == on);
        some.map(move |(words, ..)| format!("\n{sign}{words}")).collect::<String>()
    };
    let lines = part(true, '+') + &part(false, '\u{2212}');
    if lines.is_empty() { lines } else { format!("\n{lines}") }
}

fn rights_changes(old: &Rights, new: &Rights, scene: &Scene) -> String {
    let words = |key: &str| match key {
        "invite_users" if scene.open && !scene.channel => tf("lng_admin_log_admin_invite_link", &[]),
        "manage_calls" if scene.channel => tf("lng_admin_log_admin_manage_calls_channel", &[]),
        key => tf(&format!("lng_admin_log_admin_{key}"), &[]),
    };
    changes(&mut RIGHTS.iter().map(|(key, of)| (words(key), of(old), of(new))))
}

fn permission_changes(old: &ChatPermissions, new: &ChatPermissions, seen: (bool, bool)) -> String {
    let view = (tf("lng_admin_log_banned_view_messages", &[]), seen.0, seen.1);
    let rest = PERMISSIONS.iter().map(|(key, of)| (tf(&format!("lng_admin_log_{key}"), &[]), of(old), of(new)));
    changes(&mut std::iter::once(view).chain(rest))
}

/// FormatTTL
fn period(seconds: i32) -> String {
    let units = [(31 * 86400, "months"), (7 * 86400, "weeks"), (86400, "days"), (3600, "hours"), (60, "minutes"), (1, "seconds")];
    let (length, unit) = units.into_iter().find(|(length, _)| seconds % length == 0).unwrap_or((1, "seconds"));
    tn(&format!("lng_{unit}"), (seconds / length) as i64, &[])
}

/// GenerateInviteLinkText: the name of a link or else its address
fn invite(link: &types::ChatInviteLink) -> Written {
    if !link.name.is_empty() {
        return linked(link.name.clone(), Link::Hidden(link.invite_link.clone()));
    }
    let text = link.invite_link.replace("https://", "").replace("t.me/joinchat/", "");
    // A link of another admin is not told whole.
    let whole = !text.ends_with(['…', '.']);
    if whole { linked(text, Link::Hidden(link.invite_link.clone())) } else { text.into() }
}

fn invite_changes(old: &types::ChatInviteLink, new: &types::ChatInviteLink) -> String {
    let when = |link: &types::ChatInviteLink| match link.expiration_date {
        0 => t("lng_group_invite_expire_never").into(),
        date => model::exact(date as i64),
    };
    let uses = |link: &types::ChatInviteLink| match link.member_limit {
        0 => t("lng_group_invite_usage_any").into(),
        count => count.to_string(),
    };
    let mut lines = "\n".to_string();
    let mut change = |key: &str, was: String, now: String| {
        if was != now {
            lines += "\n";
            lines += &tf(key, &[("previous", &was), ("limit", &now)]);
        }
    };
    change("lng_admin_log_invite_link_label", old.name.clone(), new.name.clone());
    change("lng_admin_log_invite_link_expire_date", when(old), when(new));
    change("lng_admin_log_invite_link_usage_limit", uses(old), uses(new));
    match (old.creates_join_request, new.creates_join_request) {
        (false, true) => change("lng_admin_log_invite_link_request_needed", String::new(), " ".into()),
        (true, false) => change("lng_admin_log_invite_link_request_not_needed", String::new(), " ".into()),
        _ => {}
    }
    lines.trim_end_matches('\n').into()
}

/// Data::ForumTopicIconWithTitle, which leads to the topic
fn topic(topic: &types::ForumTopicInfo) -> Written {
    let mut words = match topic.icon.custom_emoji_id {
        0 => Written::default(),
        icon => Written::custom("💬", icon),
    };
    if !words.text.is_empty() {
        words.text.push(' ');
    }
    words.text += &topic.name;
    let chat = crate::telegram::td::CHANNELS - topic.chat_id;
    let link = Link::Hidden(format!("https://t.me/c/{chat}/{}", topic.forum_topic_id));
    words.entities.push(Entity { range: 0..words.text.len(), kind: Kind::Link(link) });
    words
}

fn emoji(id: i64) -> Written {
    Written::custom("🙂", id)
}

fn addresses(names: &[String]) -> String {
    names.iter().map(|name| format!("https://t.me/{name}")).collect::<Vec<_>>().join("\n")
}

/// The file of a message that can have a caption: MediaId
fn media_id(content: &MessageContent) -> Option<i32> {
    Some(match content {
        MessageContent::MessagePhoto(m) => m.photo.sizes.last()?.photo.id,
        MessageContent::MessageVideo(m) => m.video.video.id,
        MessageContent::MessageAnimation(m) => m.animation.animation.id,
        MessageContent::MessageDocument(m) => m.document.document.id,
        MessageContent::MessageAudio(m) => m.audio.audio.id,
        MessageContent::MessageVoiceNote(m) => m.voice_note.voice.id,
        MessageContent::MessageVideoNote(m) => m.video_note.video.id,
        MessageContent::MessageSticker(m) => m.sticker.sticker.id,
        _ => return None,
    })
}

/// What was changed in a message, and what it was before
fn edited(old: &types::Message, new: &types::Message) -> (&'static str, Before) {
    let words = |message: &types::Message| editable(&message.content).map(|text| text.text).unwrap_or_default();
    let (was, now) = (words(old), words(new));
    let file = media_id(&new.content);
    let (media, changed) = (media_id(&old.content) != file, was != now);
    let gone = !was.is_empty() && now.is_empty();
    let key = match file {
        None => "lng_admin_log_edited_message",
        Some(_) if media && gone => "lng_admin_log_edited_media_and_removed_caption",
        Some(_) if media && changed => "lng_admin_log_edited_media_and_caption",
        Some(_) if media => "lng_admin_log_edited_media",
        Some(_) if gone => "lng_admin_log_removed_caption",
        Some(_) if changed => "lng_admin_log_edited_caption",
        Some(_) => "lng_admin_log_edited_message",
    };
    let before = Before {
        label: t(if file.is_some() { "lng_admin_log_previous_caption" } else { "lng_admin_log_previous_message" }),
        words: if was.is_empty() { t("lng_admin_log_empty_text").into() } else { was },
        media: media.then(|| old.content.clone()),
    };
    (key, before)
}

/// GenerateParticipantChangeText: what somebody may do now and could before
fn member(id: i64, old: &Status, new: &Status, scene: &Scene) -> Written {
    let name = linked((scene.name)(id), Link::User(id));
    let user = match (scene.username)(id) {
        username if username.is_empty() => name,
        username => {
            let mention = format!("@{username}");
            let mention = linked(mention.clone(), Link::Mention(mention));
            fill(t("lng_admin_log_user_with_username"), &[("name", name), ("mention", mention)])
        }
    };
    let rights = |status: &Status| match status {
        Status::Administrator(admin) => admin.rights.clone(),
        _ => Rights::default(),
    };
    let say = |key: &'static str, until: &str, more: String| {
        let mut words = fill(t(key), &[("user", user.clone()), ("until", until.to_string().into())]);
        words.text += &more;
        words
    };
    let ends = |date: i32| match date {
        0 => t("lng_admin_log_restricted_forever").into(),
        date => tf("lng_admin_log_restricted_until", &[("date", &model::exact(date as i64))]),
    };
    let promoted = || say("lng_admin_log_promoted", "", rights_changes(&rights(old), &rights(new), scene));
    let limited = |until: i32| {
        let may = |status: &Status| match status {
            Status::Restricted(limit) => limit.permissions.clone(),
            Status::Banned(_) => ChatPermissions::default(),
            _ => everything(),
        };
        let seen = |status: &Status| !matches!(status, Status::Banned(_));
        let lines = permission_changes(&may(old), &may(new), (seen(old), seen(new)));
        say("lng_admin_log_restricted", &ends(until), lines)
    };
    match (old, new) {
        (_, Status::Creator(_)) if id != scene.me => say("lng_admin_log_transferred", "", String::new()),
        (_, Status::Creator(_) | Status::Administrator(_)) => promoted(),
        (_, Status::Banned(ban)) => match ban.banned_until_date {
            0 => say("lng_admin_log_banned", "", String::new()),
            date => say("lng_admin_log_banned_until", &ends(date), String::new()),
        },
        (_, Status::Restricted(limit)) => limited(limit.restricted_until_date),
        (Status::Administrator(_), _) => promoted(),
        (Status::Banned(_), _) => say("lng_admin_log_unbanned", "", String::new()),
        (Status::Restricted(_), _) => limited(0),
        _ => say("lng_admin_log_invited", "", String::new()),
    }
}

/// Everything that is shown for an action, from above. `who` did it.
pub fn told(action: &Action, who: i64, scene: &Scene) -> Vec<Told> {
    let person = |id: i64| linked((scene.name)(id), Link::User(id));
    let from = person(who);
    let say = |key: &'static str, values: &[(&str, Written)]| {
        let values = [&[("from", from.clone())][..], values].concat();
        Told::Line(fill(t(key), &values), None)
    };
    let line = |key: &'static str| say(key, &[]);
    let pick = |on: bool, yes: &'static str, no: &'static str| line(if on { yes } else { no });
    // The words for a channel and for a group
    let place = |channel: &'static str, group: &'static str| if scene.channel { channel } else { group };
    let before = |label: &'static str, words: String| {
        Some(Before { label: t(label), words, media: None }).filter(|before| !before.words.is_empty())
    };
    let message = |message: &types::Message, before| Told::Message(Box::new(message.clone()), before);
    let single = |told: Told| vec![told];
    match action {
        Action::ChatEventMessageEdited(e) => {
            let (key, was) = edited(&e.old_message, &e.new_message);
            vec![line(key), message(&e.new_message, Some(was))]
        }
        Action::ChatEventMessageDeleted(e) => {
            vec![line("lng_admin_log_deleted_message"), message(&e.message, None)]
        }
        Action::ChatEventMessagePinned(e) => {
            vec![line("lng_admin_log_pinned_message"), message(&e.message, None)]
        }
        Action::ChatEventMessageUnpinned(e) => {
            vec![line("lng_admin_log_unpinned_message"), message(&e.message, None)]
        }
        Action::ChatEventPollStopped(e) => vec![line("lng_admin_log_stopped_poll"), message(&e.message, None)],
        Action::ChatEventMemberJoined => {
            single(line(place("lng_admin_log_participant_joined_channel", "lng_admin_log_participant_joined")))
        }
        Action::ChatEventMemberJoinedByInviteLink(e) => {
            let key = match e.via_chat_folder_invite_link {
                true => place(
                    "lng_admin_log_participant_joined_by_filter_link_channel",
                    "lng_admin_log_participant_joined_by_filter_link",
                ),
                false => place(
                    "lng_admin_log_participant_joined_by_link_channel",
                    "lng_admin_log_participant_joined_by_link",
                ),
            };
            single(say(key, &[("link", invite(&e.invite_link))]))
        }
        Action::ChatEventMemberJoinedByRequest(e) => {
            let user = ("user", person(e.approver_user_id));
            single(match &e.invite_link {
                Some(link) => say(
                    place(
                        "lng_admin_log_participant_approved_by_link_channel",
                        "lng_admin_log_participant_approved_by_link",
                    ),
                    &[("link", invite(link)), user],
                ),
                None => say(
                    place(
                        "lng_admin_log_participant_approved_by_request_channel",
                        "lng_admin_log_participant_approved_by_request",
                    ),
                    &[user],
                ),
            })
        }
        Action::ChatEventMemberInvited(e) => {
            single(Told::Said(italic(member(e.user_id, &Status::Left, &e.status, scene)), None))
        }
        Action::ChatEventMemberLeft => {
            single(line(place("lng_admin_log_participant_left_channel", "lng_admin_log_participant_left")))
        }
        // The new owner is told of, and what the old one is now is not.
        Action::ChatEventMemberPromoted(e)
            if matches!((&e.old_status, &e.new_status), (Status::Creator(_), Status::Administrator(_))) =>
        {
            Vec::new()
        }
        Action::ChatEventMemberPromoted(e) => {
            single(Told::Said(italic(member(e.user_id, &e.old_status, &e.new_status, scene)), None))
        }
        Action::ChatEventMemberRestricted(e) => {
            single(Told::Said(italic(member(id_of(&e.member_id), &e.old_status, &e.new_status, scene)), None))
        }
        Action::ChatEventMemberSubscriptionExtended(e) => match &e.new_status {
            Status::Member(member) if member.member_until_date > 0 => {
                let date = model::exact(member.member_until_date as i64);
                single(say("lng_admin_log_subscription_extend", &[("name", person(e.user_id)), ("date", date.into())]))
            }
            _ => Vec::new(),
        },
        Action::ChatEventAvailableReactionsChanged(e) => single(match &e.new_available_reactions {
            Reactions::All(_) => {
                line(place("lng_admin_log_reactions_allowed_official", "lng_admin_log_reactions_allowed_all"))
            }
            Reactions::Some(some) if some.reactions.is_empty() => line("lng_admin_log_reactions_disabled"),
            Reactions::Some(some) => {
                let mut list = Written::default();
                for reaction in &some.reactions {
                    if !list.text.is_empty() {
                        list.text += ", ";
                    }
                    add(&mut list, &match reaction {
                        ReactionType::Emoji(one) => one.emoji.clone().into(),
                        ReactionType::CustomEmoji(one) => emoji(one.custom_emoji_id),
                        ReactionType::Paid => "⭐".to_string().into(),
                    });
                }
                say("lng_admin_log_reactions_updated", &[("emoji", list)])
            }
        }),
        Action::ChatEventBackgroundChanged(_) => single(line("lng_admin_log_change_wallpaper")),
        Action::ChatEventDescriptionChanged(e) => {
            let key = match e.new_description.is_empty() {
                true => place("lng_admin_log_removed_description_channel", "lng_admin_log_removed_description_group"),
                false => place("lng_admin_log_changed_description_channel", "lng_admin_log_changed_description_group"),
            };
            let was = before("lng_admin_log_previous_description", e.old_description.clone());
            vec![line(key), Told::Said(e.new_description.clone().into(), was)]
        }
        Action::ChatEventEmojiStatusChanged(e) => {
            use tdlib_rs::enums::EmojiStatusType as Type;
            let id = |status: &types::EmojiStatus| match &status.r#type {
                Type::CustomEmoji(one) => one.custom_emoji_id,
                Type::UpgradedGift(one) => one.model_custom_emoji_id,
            };
            let old = e.old_emoji_status.as_ref().map(id);
            let new = e.new_emoji_status.as_ref().map(|new| (id(new), new.expiration_date));
            let until = |date: i32| ("date", Written::from(model::exact(date as i64)));
            single(match (old, new) {
                (None, None) => return Vec::new(),
                (None, Some((new, 0))) => say("lng_admin_log_set_status", &[("emoji", emoji(new))]),
                (None, Some((new, date))) => {
                    say("lng_admin_log_set_status_until", &[("emoji", emoji(new)), until(date)])
                }
                (Some(old), None) => say("lng_admin_log_removed_status", &[("emoji", emoji(old))]),
                (Some(old), Some((new, 0))) => {
                    say("lng_admin_log_change_status", &[("previous", emoji(old)), ("emoji", emoji(new))])
                }
                (Some(old), Some((new, date))) => say(
                    "lng_admin_log_change_status_until",
                    &[("previous", emoji(old)), ("emoji", emoji(new)), until(date)],
                ),
            })
        }
        Action::ChatEventLinkedChatChanged(e) => single(match e.new_linked_chat_id {
            0 => line(place("lng_admin_log_removed_linked_chat", "lng_admin_log_removed_linked_channel")),
            id => say(
                place("lng_admin_log_changed_linked_chat", "lng_admin_log_changed_linked_channel"),
                &[("chat", person(id))],
            ),
        }),
        Action::ChatEventLocationChanged(e) => single(match &e.new_location {
            Some(new) => {
                let (at, address) = (&new.location, new.address.clone());
                let map = format!("https://maps.google.com/maps?q={},{}&ll={0},{1}&z=16", at.latitude, at.longitude);
                say("lng_admin_log_changed_location_chat", &[("address", linked(address, Link::Hidden(map)))])
            }
            None => line("lng_admin_log_removed_location_chat"),
        }),
        Action::ChatEventMessageAutoDeleteTimeChanged(e) => {
            let (was, now) = (e.old_message_auto_delete_time, e.new_message_auto_delete_time);
            let time = |name, seconds| (name, Written::from(period(seconds)));
            single(match (was, now) {
                (0, _) => say("lng_admin_log_messages_ttl_set", &[time("duration", now)]),
                (_, 0) => say("lng_admin_log_messages_ttl_removed", &[time("duration", was)]),
                _ => say("lng_admin_log_messages_ttl_changed", &[time("previous", was), time("duration", now)]),
            })
        }
        Action::ChatEventPermissionsChanged(e) => {
            let lines = permission_changes(&e.old_permissions, &e.new_permissions, (true, true));
            let words = t("lng_admin_log_changed_default_permissions").to_string() + &lines;
            single(Told::Said(italic(words.into()), None))
        }
        Action::ChatEventPhotoChanged(e) => match &e.new_photo {
            Some(photo) => {
                let key = place("lng_admin_log_changed_photo_channel", "lng_admin_log_changed_photo_group");
                single(Told::Line(fill(t(key), &[("from", from.clone())]), Some(photo.clone())))
            }
            None => single(line(place("lng_admin_log_removed_photo_channel", "lng_admin_log_removed_photo_group"))),
        },
        Action::ChatEventSlowModeDelayChanged(e) => single(match e.new_slow_mode_delay {
            0 => line("lng_admin_log_removed_slow_mode"),
            delay => {
                let time = match delay {
                    ..60 => tn("lng_seconds", delay as i64, &[]),
                    _ => tn("lng_minutes", delay as i64 / 60, &[]),
                };
                say("lng_admin_log_changed_slow_mode", &[("duration", time.into())])
            }
        }),
        Action::ChatEventStickerSetChanged(e) => single(match e.new_sticker_set_id {
            0 => line("lng_admin_log_removed_stickers_group"),
            _ => {
                let set = t("lng_admin_log_changed_stickers_set").to_string();
                say("lng_admin_log_changed_stickers_group", &[("sticker_set", set.into())])
            }
        }),
        Action::ChatEventCustomEmojiStickerSetChanged(e) => single(match e.new_sticker_set_id {
            0 => line("lng_admin_log_removed_emoji_group"),
            _ => {
                let set = t("lng_admin_log_changed_emoji_set").to_string();
                say("lng_admin_log_changed_emoji_group", &[("sticker_set", set.into())])
            }
        }),
        Action::ChatEventTitleChanged(e) => single(say(
            place("lng_admin_log_changed_title_channel", "lng_action_changed_title"),
            &[("title", e.new_title.clone().into())],
        )),
        Action::ChatEventUsernameChanged(e) => address(&e.old_username, &e.new_username, scene, &line),
        Action::ChatEventActiveUsernamesChanged(e) => {
            let (old, new) = (&e.old_usernames, &e.new_usernames);
            if let ([old], [new]) = (&old[..], &new[..]) {
                return address(old, new, scene, &line);
            }
            let (more, less) = (new.iter().find(|name| !old.contains(name)), old.iter().find(|name| !new.contains(name)));
            let one = |key, name: &String| single(say(key, &[("link", name.clone().into())]));
            match (more, less) {
                (Some(name), None) if new.len() == old.len() + 1 => one("lng_admin_log_activated_link", name),
                (None, Some(name)) if old.len() == new.len() + 1 => one("lng_admin_log_deactivated_link", name),
                _ => vec![
                    line(place("lng_admin_log_reordered_link_channel", "lng_admin_log_reordered_link_group")),
                    Told::Said(
                        plain(addresses(new)),
                        before("lng_admin_log_previous_links_order", addresses(old)),
                    ),
                ],
            }
        }
        Action::ChatEventAccentColorChanged(e) => colors(
            (Some(e.old_accent_color_id), Some(e.new_accent_color_id)),
            (e.old_background_custom_emoji_id, e.new_background_custom_emoji_id),
            [
                "lng_admin_log_change_color",
                "lng_admin_log_set_background_emoji",
                "lng_admin_log_removed_background_emoji",
                "lng_admin_log_change_background_emoji",
            ],
            &say,
        ),
        Action::ChatEventProfileAccentColorChanged(e) => {
            let some = |id: i32| Some(id).filter(|id| *id >= 0);
            colors(
                (some(e.old_profile_accent_color_id), some(e.new_profile_accent_color_id)),
                (e.old_profile_background_custom_emoji_id, e.new_profile_background_custom_emoji_id),
                [
                    place("lng_admin_log_change_profile_color", "lng_admin_log_change_profile_color_group"),
                    place(
                        "lng_admin_log_set_profile_background_emoji",
                        "lng_admin_log_set_profile_background_emoji_group",
                    ),
                    place(
                        "lng_admin_log_removed_profile_background_emoji",
                        "lng_admin_log_removed_profile_background_emoji_group",
                    ),
                    place(
                        "lng_admin_log_change_profile_background_emoji",
                        "lng_admin_log_change_profile_background_emoji_group",
                    ),
                ],
                &say,
            )
        }
        Action::ChatEventHasProtectedContentToggled(e) => {
            single(pick(e.has_protected_content, "lng_admin_log_forwards_disabled", "lng_admin_log_forwards_enabled"))
        }
        Action::ChatEventInvitesToggled(e) => {
            single(pick(e.can_invite_users, "lng_admin_log_invites_enabled", "lng_admin_log_invites_disabled"))
        }
        Action::ChatEventIsAllHistoryAvailableToggled(e) => single(pick(
            e.is_all_history_available,
            "lng_admin_log_history_made_visible",
            "lng_admin_log_history_made_hidden",
        )),
        Action::ChatEventHasAggressiveAntiSpamEnabledToggled(e) => single(pick(
            e.has_aggressive_anti_spam_enabled,
            "lng_admin_log_antispam_enabled",
            "lng_admin_log_antispam_disabled",
        )),
        Action::ChatEventSignMessagesToggled(e) => {
            single(pick(e.sign_messages, "lng_admin_log_signatures_enabled", "lng_admin_log_signatures_disabled"))
        }
        Action::ChatEventShowMessageSenderToggled(e) => single(pick(
            e.show_message_sender,
            "lng_admin_log_signature_profiles_enabled",
            "lng_admin_log_signature_profiles_disabled",
        )),
        Action::ChatEventAutomaticTranslationToggled(e) => single(pick(
            e.has_automatic_translation,
            "lng_admin_log_autotranslate_enabled",
            "lng_admin_log_autotranslate_disabled",
        )),
        Action::ChatEventInviteLinkEdited(e) => {
            let mut words = fill(t("lng_admin_log_edited_invite_link"), &[("link", invite(&e.new_invite_link))]);
            words.text += &invite_changes(&e.old_invite_link, &e.new_invite_link);
            single(Told::Said(italic(words), None))
        }
        Action::ChatEventInviteLinkRevoked(e) => {
            single(say("lng_admin_log_revoke_invite_link", &[("link", invite(&e.invite_link))]))
        }
        Action::ChatEventInviteLinkDeleted(e) => {
            single(say("lng_admin_log_delete_invite_link", &[("link", invite(&e.invite_link))]))
        }
        Action::ChatEventVideoChatCreated(_) => {
            single(line(place("lng_admin_log_started_group_call_channel", "lng_admin_log_started_group_call")))
        }
        Action::ChatEventVideoChatEnded(_) => {
            single(line(place("lng_admin_log_discarded_group_call_channel", "lng_admin_log_discarded_group_call")))
        }
        Action::ChatEventVideoChatMuteNewParticipantsToggled(e) => single(pick(
            e.mute_new_participants,
            place("lng_admin_log_disallowed_unmute_self_channel", "lng_admin_log_disallowed_unmute_self"),
            place("lng_admin_log_allowed_unmute_self_channel", "lng_admin_log_allowed_unmute_self"),
        )),
        Action::ChatEventVideoChatParticipantIsMutedToggled(e) => {
            let key = match e.is_muted {
                true => place("lng_admin_log_muted_participant_channel", "lng_admin_log_muted_participant"),
                false => place("lng_admin_log_unmuted_participant_channel", "lng_admin_log_unmuted_participant"),
            };
            single(say(key, &[("user", person(id_of(&e.participant_id)))]))
        }
        Action::ChatEventVideoChatParticipantVolumeLevelChanged(e) => {
            let percent = format!("{}%", e.volume_level / 100);
            single(say(
                place("lng_admin_log_participant_volume_channel", "lng_admin_log_participant_volume"),
                &[("user", person(id_of(&e.participant_id))), ("percent", percent.into())],
            ))
        }
        Action::ChatEventIsForumToggled(e) => {
            single(pick(e.is_forum, "lng_admin_log_topics_enabled", "lng_admin_log_topics_disabled"))
        }
        Action::ChatEventForumTopicCreated(e) => {
            single(say("lng_admin_log_topics_created", &[("topic", topic(&e.topic_info))]))
        }
        Action::ChatEventForumTopicEdited(e) => single(say(
            "lng_admin_log_topics_changed",
            &[("topic", topic(&e.old_topic_info)), ("new_topic", topic(&e.new_topic_info))],
        )),
        Action::ChatEventForumTopicToggleIsClosed(e) => {
            let key = if e.topic_info.is_closed { "lng_admin_log_topics_closed" } else { "lng_admin_log_topics_reopened" };
            single(say(key, &[("topic", topic(&e.topic_info))]))
        }
        Action::ChatEventForumTopicToggleIsHidden(e) => {
            let key = if e.topic_info.is_hidden { "lng_admin_log_topics_hidden" } else { "lng_admin_log_topics_unhidden" };
            single(say(key, &[("topic", topic(&e.topic_info))]))
        }
        Action::ChatEventForumTopicDeleted(e) => {
            // There is nothing that it could lead to.
            let mut gone = topic(&e.topic_info);
            gone.entities.retain(|entity| matches!(entity.kind, Kind::Custom(_)));
            single(say("lng_admin_log_topics_deleted", &[("topic", gone)]))
        }
        Action::ChatEventForumTopicPinned(e) => match (&e.new_topic_info, &e.old_topic_info) {
            (Some(new), _) => single(say("lng_admin_log_topics_pinned", &[("topic", topic(new))])),
            (None, Some(old)) => single(say("lng_admin_log_topics_unpinned", &[("topic", topic(old))])),
            (None, None) => Vec::new(),
        },
    }
}

/// The addresses in a text, which are links by themselves
fn plain(text: String) -> Written {
    let mut words = Written::default();
    for (i, line) in text.lines().enumerate() {
        if i > 0 {
            words.text.push('\n');
        }
        add(&mut words, &linked(line.into(), Link::Url(line.into())));
    }
    words
}

/// createChangeUsername
fn address(old: &str, new: &str, scene: &Scene, line: &dyn Fn(&'static str) -> Told) -> Vec<Told> {
    let key = match (new.is_empty(), scene.channel) {
        (true, true) => "lng_admin_log_removed_link_channel",
        (true, false) => "lng_admin_log_removed_link_group",
        (false, true) => "lng_admin_log_changed_link_channel",
        (false, false) => "lng_admin_log_changed_link_group",
    };
    let full = |name: &str| if name.is_empty() { String::new() } else { format!("https://t.me/{name}") };
    let was = Before { label: t("lng_admin_log_previous_link"), words: full(old), media: None };
    vec![line(key), Told::Said(plain(full(new)), Some(was).filter(|was| !was.words.is_empty()))]
}

/// Fills the words of a key.
type Say<'a> = &'a dyn Fn(&'static str, &[(&str, Written)]) -> Told;

/// createColorChange: the words for a new colour and for a new, removed and
/// changed emoji
fn colors(
    (old, new): (Option<i32>, Option<i32>),
    (was, now): (i64, i64),
    [color, set, removed, changed]: [&'static str; 4],
    say: Say,
) -> Vec<Told> {
    let number = |id: Option<i32>| Written::from(format!("#{}", id.unwrap_or(0) + 1));
    let hue = (old != new).then(|| say(color, &[("previous", number(old)), ("color", number(new))]));
    let sign = match (was, now) {
        _ if was == now => None,
        (0, _) => Some(say(set, &[("emoji", emoji(now))])),
        (_, 0) => Some(say(removed, &[("emoji", emoji(was))])),
        _ => Some(say(changed, &[("previous", emoji(was)), ("emoji", emoji(now))])),
    };
    hue.into_iter().chain(sign).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tell(action: &Action) -> Vec<String> {
        let name = |id: i64| format!("№{id}");
        let username = |id: i64| if id == 7 { "seven".to_string() } else { String::new() };
        let scene = Scene { channel: false, open: true, me: 1, name: &name, username: &username };
        let words = |told: &Told| match told {
            Told::Line(words, _) | Told::Said(words, None) => words.text.clone(),
            Told::Said(words, Some(before)) => format!("{} | {}", words.text, before.words),
            Told::Message(..) => "message".into(),
        };
        told(action, 5, &scene).iter().map(words).collect()
    }

    fn restricted(old: Status, new: Status) -> Action {
        let member_id = tdlib_rs::enums::MessageSender::User(types::MessageSenderUser { user_id: 7 });
        Action::ChatEventMemberRestricted(types::ChatEventMemberRestricted { member_id, old_status: old, new_status: new })
    }

    #[test]
    fn actions_have_words() {
        let title = types::ChatEventTitleChanged { old_title: "Старое".into(), new_title: "Новое {from}".into() };
        assert_eq!(tell(&Action::ChatEventTitleChanged(title)), ["№5 изменил(а) название группы на «Новое {from}»"]);
        let slow = |new_slow_mode_delay| {
            let change = types::ChatEventSlowModeDelayChanged { old_slow_mode_delay: 5, new_slow_mode_delay };
            tell(&Action::ChatEventSlowModeDelayChanged(change)).remove(0)
        };
        assert_eq!(slow(0), "№5 отключил(а) медленный режим");
        assert!(slow(300).ends_with("5 минут"));
        let names = |old: &[&str], new: &[&str]| {
            let all = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
            tell(&Action::ChatEventActiveUsernamesChanged(types::ChatEventActiveUsernamesChanged {
                old_usernames: all(old),
                new_usernames: all(new),
            }))
        };
        assert_eq!(names(&["a", "b"], &["b"]), ["№5 деактивировал(а) публичную ссылку @a"]);
        assert_eq!(names(&["a"], &["b"])[1], "https://t.me/b | https://t.me/a");
        assert_eq!(names(&["a", "b"], &["b", "a"])[1], "https://t.me/b\nhttps://t.me/a | https://t.me/a\nhttps://t.me/b");
        // The rights of the old owner are not told of.
        let owner = types::ChatEventMemberPromoted {
            user_id: 7,
            old_status: Status::Creator(Default::default()),
            new_status: Status::Administrator(Default::default()),
        };
        assert!(tell(&Action::ChatEventMemberPromoted(owner)).is_empty());
    }

    #[test]
    fn what_is_forbidden_and_allowed_again_is_listed() {
        let member = || Status::Member(Default::default());
        let limit = |permissions| {
            Status::Restricted(types::ChatMemberStatusRestricted { is_member: true, restricted_until_date: 0, permissions })
        };
        let quiet = ChatPermissions { can_send_polls: false, can_send_photos: false, ..everything() };
        let told = tell(&restricted(member(), limit(quiet.clone())));
        assert_eq!(
            told,
            ["изменил(а) ограничения для №7 (@seven) навсегда\n\n−Создание опросов\n−Отправка фотографий"]
        );
        let told = tell(&restricted(limit(quiet), member()));
        assert!(told[0].ends_with("\n\n+Создание опросов\n+Отправка фотографий"));
        assert_eq!(tell(&restricted(member(), Status::Banned(Default::default()))), ["заблокировал(а) №7 (@seven)"]);
        assert_eq!(tell(&restricted(Status::Banned(Default::default()), Status::Left)), ["разблокировал(а) №7 (@seven)"]);
    }

    #[test]
    fn links_stay_at_their_words() {
        let words = fill("{user} и {who}, {нет}", &[("user", linked("Аня".into(), Link::User(2))), ("who", "я".to_string().into())]);
        assert_eq!(words.text, "Аня и я, {нет}");
        assert_eq!(words.entities, [Entity { range: 0.."Аня".len(), kind: Kind::Link(Link::User(2)) }]);
        let words = fill("от {user}", &[("user", linked("Аня".into(), Link::User(2)))]);
        assert_eq!(&words.text[words.entities[0].range.clone()], "Аня");
        assert_eq!((period(86400), period(7 * 86400), period(62 * 86400)), ("1 день".into(), "1 нед.".into(), "2 месяца".into()));
    }
}
