//! What happened in a chat, in words: who came, what was pinned and the like.
//! Telegram shows it in the middle, without a bubble.

use crate::kit::lang::{say, t, word};
use tdlib_rs::{
    enums::{GiveawayPrize, MessageContent as Content, MessageSender},
    types,
};

/// Who did it, and how to find out about the others.
pub struct Scene<'a> {
    pub name: &'a str,
    pub id: i64,
    pub out: bool,
    /// Nobody signs what happens in a channel.
    pub channel: bool,
    pub names: &'a dyn Fn(i64) -> Option<String>,
    /// The text of another message of the chat
    pub said: &'a dyn Fn(i64) -> Option<String>,
}

/// The words, and the message they are about or zero.
pub type Event = (String, i64);

const LONGEST: usize = 40;

fn short(text: &str) -> String {
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}...", text[..end].trim_end()),
        None => text.to_string(),
    }
}

fn stars(count: i64) -> String {
    let last = (count % 100) as i32;
    format!("{count} {}", word(last, "own_word_stars"))
}

fn time(months: i32, days: i32) -> String {
    match months {
        0 => format!("{days} {}", word(days, "own_word_days")),
        months => format!("{months} {}", word(months, "own_word_months")),
    }
}

fn with_text(line: String, text: &types::FormattedText) -> String {
    if text.text.is_empty() { line } else { format!("{line}\n«{}»", text.text) }
}

/// Things that are said in the middle of the chat.
pub fn line(content: &Content, scene: &Scene) -> Option<Event> {
    let name = if scene.name.is_empty() { t("own_a_member_2") } else { scene.name };
    // Telegram does not know whether somebody is a man or a woman.
    let act = |they: &str, you: &str| match scene.out {
        true => say("own_you_3", &[("you", &you)]),
        false => format!("{name} {they}"),
    };
    // In a channel only what happened is told.
    let or = |channel: &str, group: String| match scene.channel {
        true => channel.to_string(),
        false => group,
    };
    let person = |id: i64| (scene.names)(id).unwrap_or_else(|| t("own_a_member").into());
    let sender = |sender: &MessageSender| match sender {
        MessageSender::User(user) => person(user.user_id),
        MessageSender::Chat(chat) => person(chat.chat_id),
    };
    let text = match content {
        Content::MessageBasicGroupChatCreate(m) => {
            format!("{} «{}»", act(t("own_created_the_group"), t("own_created_the_group_2")), m.title)
        }
        Content::MessageSupergroupChatCreate(m) => or(
            t("lng_action_created_channel"),
            format!("{} «{}»", act(t("own_created_the_group"), t("own_created_the_group_2")), m.title),
        ),
        Content::MessageChatChangeTitle(m) => match scene.channel {
            true => say("own_the_name_of_the", &[("title", &m.title)]),
            false => {
                let what = act(t("own_changed_the_name_of"), t("own_changed_the_name_of_the"));
                format!("{what} «{}»", m.title)
            }
        },
        Content::MessageChatChangePhoto(_) => or(
            t("lng_action_changed_photo_channel"),
            act(t("own_updated_the_group_photo"), t("own_updated_the_group_photo_2")),
        ),
        Content::MessageChatDeletePhoto => or(
            t("lng_action_removed_photo_channel"),
            act(t("own_removed_the_group_photo"), t("own_removed_the_group_photo_2")),
        ),
        Content::MessageChatAddMembers(m) => match m.member_user_ids.as_slice() {
            [one] if *one == scene.id => act(t("own_joined_the_group"), t("own_joined_the_group_2")),
            all => {
                let list: Vec<String> = all.iter().map(|id| person(*id)).collect();
                format!("{} {}", act(t("own_added"), t("own_added_2")), list.join(", "))
            }
        },
        Content::MessageChatJoinByLink => {
            act(t("own_joined_the_group_by"), t("own_joined_the_group_by_a"))
        }
        Content::MessageChatJoinByRequest => {
            act(t("own_joined_the_group_by_a_request"), t("own_joined_the_group_by_a_request_2"))
        }
        Content::MessageChatDeleteMember(m) if m.user_id == scene.id => {
            act(t("own_left_the_group"), t("own_left_the_group_2"))
        }
        Content::MessageChatDeleteMember(m) => {
            format!("{} {}", act(t("own_removed_from_the_group"), t("own_removed_from_the_group_2")), person(m.user_id))
        }
        Content::MessageChatOwnerChanged(m) => {
            say("own_the_new_owner_of", &[("value", &person(m.new_owner_user_id))])
        }
        Content::MessageChatOwnerLeft(m) => match m.new_owner_user_id {
            0 => t("own_the_owner_left_the").into(),
            id => say("own_the_owner_left_the_group", &[("value", &person(id))]),
        },
        Content::MessageChatUpgradeTo(_) | Content::MessageChatUpgradeFrom(_) => {
            t("own_the_group_became_a").into()
        }
        Content::MessagePinMessage(m) => {
            let what = (scene.said)(m.message_id).filter(|text| !text.is_empty());
            let done = or(t("lng_sr_chat_column_pinned"), act(t("own_pinned"), t("own_pinned_2")));
            let text = match what {
                Some(text) => format!("{done} «{}»", short(&text)),
                None => say("own_message", &[("done", &done)]),
            };
            return Some((text, m.message_id));
        }
        Content::MessageScreenshotTaken => {
            act(t("own_took_a_screenshot"), t("own_took_a_screenshot_2"))
        }
        Content::MessageChatSetBackground(_) => act(t("own_changed_the_chat_wallpaper"), t("own_changed_the_chat_wallpaper_2")),
        Content::MessageChatSetTheme(m) => match m.theme {
            Some(_) => act(t("own_changed_the_chat_theme"), t("own_changed_the_chat_theme_2")),
            None => act(t("own_brought_back_the_usual"), t("own_brought_back_the_usual_chat")),
        },
        Content::MessageChatSetMessageAutoDeleteTime(m) => match m.message_auto_delete_time {
            0 => act(t("own_turned_auto_delete_off"), t("own_turned_auto_delete_off_2")),
            time => {
                let what = act(t("own_turned_auto_delete_on"), t("own_turned_auto_delete_on_2"));
                format!("{what} {}", crate::chats::secret::timer_name(time))
            }
        },
        Content::MessageChatBoost(m) => match m.boost_count {
            ..=1 => act(t("own_boosted_the_group"), t("own_boosted_the_group_2")),
            n => {
                let votes = word(n, "own_word_votes");
                format!("{} {n} {votes}", act(t("own_gave_to_the_group"), t("own_gave_to_the_group_2")))
            }
        },
        Content::MessageForumTopicCreated(m) => {
            format!("{} «{}»", act(t("own_created_the_topic"), t("own_created_the_topic_2")), m.name)
        }
        Content::MessageForumTopicEdited(m) => match m.name.as_str() {
            "" => act(t("own_changed_the_icon_of"), t("own_changed_the_icon_of_the")),
            name => format!("{} «{name}»", act(t("own_renamed_the_topic_to"), t("own_renamed_the_topic_to_2"))),
        },
        Content::MessageForumTopicIsClosedToggled(m) => match m.is_closed {
            true => act(t("own_closed_the_topic"), t("own_closed_the_topic_2")),
            false => act(t("own_reopened_the_topic"), t("own_reopened_the_topic_2")),
        },
        Content::MessageForumTopicIsHiddenToggled(m) => match m.is_hidden {
            true => act(t("own_hid_the_topic"), t("own_hid_the_topic_2")),
            false => act(t("own_brought_the_topic_back"), t("own_brought_the_topic_back_to")),
        },
        Content::MessageContactRegistered => say("own_is_on_telegram_now", &[("name", &name)]),
        Content::MessageCustomServiceAction(m) => m.text.clone(),
        Content::MessageGameScore(m) => {
            let points = word(m.score, "own_word_points");
            let text = format!("{} {} {points}", act(t("own_scored_in_the_game"), t("own_scored_in_the_game_2")), m.score);
            return Some((text, m.game_message_id));
        }
        Content::MessageProximityAlertTriggered(m) => {
            let far = match m.distance {
                ..1000 => say("own_m", &[("distance", &m.distance)]),
                far => say("own_km", &[("value", &format!("{:.1}", far as f32 / 1000.))]).replace('.', ","),
            };
            say("own_it_is_between_and", &[("value", &sender(&m.traveler_id)), ("value2", &sender(&m.watcher_id)), ("far", &far)])
        }
        Content::MessageGiftedPremium(m) => with_text(
            say("own_telegram_premium_for", &[("value", &act(t("own_gave"), t("own_gave_2"))), ("value2", &time(m.month_count, m.day_count))]),
            &m.text,
        ),
        Content::MessagePremiumGiftCode(m) => with_text(
            say("own_a_code_for_telegram", &[("value", &time(m.month_count, m.day_count))]),
            &m.text,
        ),
        Content::MessageGiftedStars(m) => {
            format!("{} {}", act(t("own_gave"), t("own_gave_2")), stars(m.star_count))
        }
        Content::MessageGift(m) => with_text(
            say("own_a_gift_for", &[("value", &act(t("own_sent"), t("own_sent_2"))), ("value2", &stars(m.gift.star_count))]),
            &m.text,
        ),
        Content::MessageUpgradedGift(m) => {
            let gift = format!("«{} #{}»", m.gift.title, m.gift.number);
            format!("{} {gift}", act(t("own_sent_a_rare_gift"), t("own_sent_a_rare_gift_2")))
        }
        Content::MessageGiveawayCreated(_) => t("own_a_giveaway_has_started").into(),
        Content::MessageGiveawayCompleted(m) => {
            let count = m.winner_count;
            let people = word(count, "own_word_winners");
            return Some((
                say("own_the_giveaway_is_over", &[("count", &count), ("people", &people)]),
                m.giveaway_message_id,
            ));
        }
        Content::MessagePaymentRefunded(m) => {
            say("own_refund", &[("value", &crate::bots::pay::price(m.total_amount, &m.currency))])
        }
        Content::MessageChecklistTasksDone(m) => {
            let (done, undone) = (m.marked_as_done_task_ids.len(), m.marked_as_not_done_task_ids.len());
            let tasks = |n: usize| format!("{n} {}", word(n as i32, "own_word_tasks"));
            let text = match done {
                0 => format!("{} {}", act(t("own_marked_as_not_done"), t("own_marked_as_not_done_2")), tasks(undone)),
                _ => format!("{} {}", act(t("own_completed"), t("own_completed_2")), tasks(done)),
            };
            return Some((text, m.checklist_message_id));
        }
        Content::MessageChecklistTasksAdded(m) => {
            let list: Vec<&str> = m.tasks.iter().map(|task| task.text.text.as_str()).collect();
            let text = format!("{} {}", act(t("own_added_to_the_list"), t("own_added_to_the_list_2")), list.join(", "));
            return Some((text, m.checklist_message_id));
        }
        Content::MessageUsersShared(_) | Content::MessageChatShared(_) => {
            act(t("own_shared_a_contact_with"), t("own_shared_a_contact_with_the"))
        }
        Content::MessageBotWriteAccessAllowed(_) => {
            act(t("own_allowed_the_bot_to"), t("own_allowed_the_bot_to_write"))
        }
        Content::MessageSuggestProfilePhoto(_) => {
            act(t("own_suggested_a_profile_photo"), t("own_suggested_a_profile_photo_2"))
        }
        Content::MessageSuggestBirthdate(_) => {
            act(t("own_suggested_a_birthday"), t("own_suggested_a_birthday_2"))
        }
        _ => return crate::stars::messages::line(content, scene).map(|text| (text, 0)),
    };
    Some((text, 0))
}

/// Others that are said in the middle, with the usual words.
pub fn is_quiet(content: &Content) -> bool {
    matches!(
        content,
        Content::MessageVideoChatScheduled(_)
            | Content::MessageVideoChatStarted(_)
            | Content::MessageVideoChatEnded(_)
            | Content::MessageInviteVideoChatParticipants(_)
            | Content::MessagePaymentSuccessful(_)
            | Content::MessageWebAppDataSent(_)
            | Content::MessageExpiredPhoto
            | Content::MessageExpiredVideo
            | Content::MessageExpiredVideoNote
            | Content::MessageExpiredVoiceNote
    )
}

fn prize(prize: &GiveawayPrize) -> String {
    match prize {
        GiveawayPrize::Premium(prize) => {
            say("own_telegram_premium_for_2", &[("value", &time(prize.month_count, 0))])
        }
        GiveawayPrize::Stars(prize) => stars(prize.star_count),
    }
}

/// Messages that have a bubble but only words in it here.
pub fn words(content: &Content) -> Option<String> {
    Some(match content {
        Content::MessageDice(m) => m.emoji.clone(),
        Content::MessageStakeDice(_) => t("own_a_dice_with_a").into(),
        Content::MessageStory(_) => t("own_a_forwarded_story").into(),
        Content::MessageGame(m) => {
            let about = match m.game.text.text.as_str() {
                "" => &m.game.description,
                text => text,
            };
            format!("🎮 {}\n{about}", m.game.title).trim_end().to_string()
        }
        Content::MessagePaidMedia(m) => {
            say("own_a_paid_post", &[("value", &stars(m.star_count)), ("text", &m.caption.text)])
                .trim_end()
                .to_string()
        }
        Content::MessageChecklist(m) => {
            let mut lines = vec![m.list.title.text.clone()];
            lines.extend(m.list.tasks.iter().map(|task| {
                let mark = if task.completed_by.is_some() { "☑" } else { "☐" };
                format!("{mark} {}", task.text.text)
            }));
            lines.join("\n")
        }
        Content::MessageGiveaway(m) => {
            let count = m.winner_count;
            let people = word(count, "own_word_winners");
            let end = crate::telegram::model::exact(m.parameters.winners_selection_date as i64);
            say("own_a_giveawayprize_results", &[("value", &prize(&m.prize)), ("count", &count), ("people", &people), ("end", &end)])
        }
        Content::MessageGiveawayWinners(m) => {
            let count = m.winner_count;
            let people = word(count, "own_word_winners");
            say("own_results_of_the_giveawayprize", &[("value", &prize(&m.prize)), ("count", &count), ("people", &people)])
        }
        _ => {
            // Without knowing who it was
            let nobody = |_| None;
            let scene =
                Scene { name: "", id: 0, out: false, channel: false, names: &nobody, said: &nobody };
            return line(content, &scene).map(|(text, _)| text);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn say(content: &Content, out: bool, channel: bool) -> Option<Event> {
        let names = |id| (id == 5).then(|| "Лена".to_string());
        let said = |id| (id == 9).then(|| "Встречаемся в семь у входа, не опаздывайте, пожалуйста".into());
        line(content, &Scene { name: "Кирилл", id: 4, out, channel, names: &names, said: &said })
    }

    #[test]
    fn people_come_and_go() {
        let add = |ids: Vec<i64>| {
            Content::MessageChatAddMembers(types::MessageChatAddMembers { member_user_ids: ids })
        };
        assert_eq!(say(&add(vec![4]), false, false).unwrap().0, "Кирилл вступил(а) в группу");
        assert_eq!(say(&add(vec![5, 6]), true, false).unwrap().0, "Вы добавили: Лена, участник");
        let gone = Content::MessageChatDeleteMember(types::MessageChatDeleteMember { user_id: 4 });
        assert_eq!(say(&gone, false, false).unwrap().0, "Кирилл покинул(а) группу");
    }

    #[test]
    fn a_pinned_message_is_quoted_and_found() {
        let pin = |id| Content::MessagePinMessage(types::MessagePinMessage { message_id: id });
        let (text, target) = say(&pin(9), false, false).unwrap();
        assert!(text.starts_with("Кирилл закрепил(а) «Встречаемся в семь") && text.ends_with("...»"));
        assert_eq!(target, 9);
        assert_eq!(say(&pin(1), false, true).unwrap().0, "Закреплено сообщение");
    }

    #[test]
    fn usual_messages_are_not_events() {
        let text = Content::MessageUnsupported;
        assert!(say(&text, false, false).is_none() && words(&text).is_none());
        assert_eq!(stars(1), "1 звезда");
        assert_eq!(stars(112), "112 звёзд");
    }
}
