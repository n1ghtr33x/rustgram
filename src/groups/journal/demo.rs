//! Actions in the made-up chats, for looking at the log without Telegram.

use super::*;
use crate::{
    groups::{manage::everything, speakers::sender},
    telegram::model,
};
use tdlib_rs::{enums::ChatAvailableReactions, types::*};

pub fn message(id: i64, chat: i64, who: i64, date: i32, text: &str) -> types::Message {
    let text = FormattedText { text: text.into(), entities: Vec::new() };
    let content = MessageContent::MessageText(MessageText { text, link_preview: None, link_preview_options: None });
    types::Message {
        id,
        sender_id: sender(who),
        chat_id: chat,
        sending_state: None,
        scheduling_state: None,
        is_outgoing: false,
        is_pinned: false,
        is_from_offline: false,
        can_be_saved: true,
        has_timestamped_media: false,
        is_channel_post: false,
        is_paid_star_suggested_post: false,
        is_paid_ton_suggested_post: false,
        contains_unread_mention: false,
        date,
        edit_date: 0,
        forward_info: None,
        import_info: None,
        interaction_info: None,
        unread_reactions: Vec::new(),
        fact_check: None,
        suggested_post_info: None,
        reply_to: None,
        topic_id: None,
        self_destruct_type: None,
        self_destruct_in: 0.,
        auto_delete_in: 0.,
        via_bot_user_id: 0,
        sender_business_bot_user_id: 0,
        sender_boost_count: 0,
        paid_message_star_count: 0,
        author_signature: String::new(),
        media_album_id: 0,
        effect_id: 0,
        restriction_info: None,
        summary_language_code: String::new(),
        content,
        reply_markup: None,
    }
}

impl Rustgram {
    /// The actions in a made-up chat, from the newest
    pub fn demo_events(&self, chat: i64) -> Vec<ChatEvent> {
        let (me, now, channel) = (self.me, model::now() as i32, self.is_channel(chat));
        let said = |id: i64, who: i64, text: &str| message(id, chat, if channel { chat } else { who }, now - 90_000, text);
        let mut deeds: Vec<(i32, i64, Action)> = vec![(
            300,
            21,
            Action::ChatEventMessageEdited(ChatEventMessageEdited {
                old_message: said(1, 21, "Собираемся в семь у моста"),
                new_message: said(1, 21, "Собираемся в восемь у моста, маршрут не меняется"),
            }),
        )];
        let spam = ["Окна со скидкой 70 %", "Окна недорого, звоните", "Последний день скидок", "Окна!!!", "Балконы под ключ"];
        deeds.extend(spam.iter().enumerate().map(|(i, text)| {
            let author = if i == 3 { 304 } else { 305 };
            let deleted = ChatEventMessageDeleted {
                message: said(20 + i as i64, author, text),
                can_report_anti_spam_false_positive: false,
            };
            (900 + i as i32, me, Action::ChatEventMessageDeleted(deleted))
        }));
        let deleted = ChatEventMessageDeleted {
            message: said(9, 33, "Продаю шлем, почти новый"),
            can_report_anti_spam_false_positive: true,
        };
        deeds.push((1500, 21, Action::ChatEventMessageDeleted(deleted)));
        let link = ChatInviteLink {
            invite_link: "https://t.me/+druzya".into(),
            name: "Для друзей".into(),
            member_limit: 10,
            ..Default::default()
        };
        let joined = ChatEventMemberJoinedByInviteLink { invite_link: link.clone(), via_chat_folder_invite_link: false };
        deeds.push((4000, 33, Action::ChatEventMemberJoinedByInviteLink(joined)));
        if !channel {
            let limited = ChatMemberStatusRestricted {
                is_member: true,
                restricted_until_date: now + 3 * 86_400,
                permissions: ChatPermissions { can_send_photos: false, can_send_polls: false, ..everything() },
            };
            let limited = ChatEventMemberRestricted {
                member_id: sender(304),
                old_status: Status::Member(Default::default()),
                new_status: Status::Restricted(limited),
            };
            deeds.push((5000, me, Action::ChatEventMemberRestricted(limited)));
            deeds.push((5100, me, Action::ChatEventMessagePinned(ChatEventMessagePinned { message: said(3, me, "Правила группы: без рекламы") })));
            let slow = ChatEventSlowModeDelayChanged { old_slow_mode_delay: 0, new_slow_mode_delay: 60 };
            deeds.push((5200, me, Action::ChatEventSlowModeDelayChanged(slow)));
        }
        let banned = ChatEventMemberRestricted {
            member_id: sender(305),
            old_status: Status::Member(Default::default()),
            new_status: Status::Banned(Default::default()),
        };
        deeds.push((6000, 21, Action::ChatEventMemberRestricted(banned)));
        let edited = ChatEventInviteLinkEdited {
            new_invite_link: ChatInviteLink { expiration_date: now + 5 * 86_400, ..link.clone() },
            old_invite_link: ChatInviteLink { member_limit: 0, ..link },
        };
        deeds.push((90_000, me, Action::ChatEventInviteLinkEdited(edited)));
        let rights = first_admin(channel);
        let promoted = ChatEventMemberPromoted {
            user_id: 21,
            old_status: Status::Member(Default::default()),
            new_status: Status::Administrator(rights),
        };
        deeds.push((90_100, me, Action::ChatEventMemberPromoted(promoted)));
        let reaction = |emoji: &str| enums::ReactionType::Emoji(ReactionTypeEmoji { emoji: emoji.into() });
        let some = ChatAvailableReactionsSome { reactions: vec![reaction("👍"), reaction("❤"), reaction("🔥")], max_reaction_count: 11 };
        let reactions = ChatEventAvailableReactionsChanged {
            old_available_reactions: ChatAvailableReactions::All(Default::default()),
            new_available_reactions: ChatAvailableReactions::Some(some),
        };
        deeds.push((91_000, me, Action::ChatEventAvailableReactionsChanged(reactions)));
        let about = ChatEventDescriptionChanged {
            old_description: "Катаемся по выходным".into(),
            new_description: "Катаемся по выходным и по средам. Новичкам рады!".into(),
        };
        deeds.push((91_100, me, Action::ChatEventDescriptionChanged(about)));
        let title = ChatEventTitleChanged { old_title: "Чат".into(), new_title: self.name_seen(chat) };
        deeds.push((91_200, me, Action::ChatEventTitleChanged(title)));
        let event = |(i, (ago, who, action)): (usize, (i32, i64, Action))| ChatEvent {
            id: 1000 - i as i64,
            date: now - ago,
            member_id: sender(who),
            action,
        };
        deeds.into_iter().enumerate().map(event).collect()
    }
}

fn first_admin(channel: bool) -> ChatMemberStatusAdministrator {
    let rights = crate::groups::manage::first_rights(channel, false);
    ChatMemberStatusAdministrator { can_be_edited: true, rights, ..Default::default() }
}
