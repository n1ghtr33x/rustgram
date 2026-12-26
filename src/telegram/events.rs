//! What happened in a chat, in words: who came, what was pinned and the like.
//! Telegram shows it in the middle, without a bubble.

use crate::telegram::model::plural;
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
    format!("{count} {}", plural(last, ["звезда", "звезды", "звёзд"]))
}

fn time(months: i32, days: i32) -> String {
    match months {
        0 => format!("{days} {}", plural(days, ["день", "дня", "дней"])),
        months => format!("{months} {}", plural(months, ["месяц", "месяца", "месяцев"])),
    }
}

fn with_text(line: String, text: &types::FormattedText) -> String {
    if text.text.is_empty() { line } else { format!("{line}\n«{}»", text.text) }
}

/// Things that are said in the middle of the chat.
pub fn line(content: &Content, scene: &Scene) -> Option<Event> {
    let name = if scene.name.is_empty() { "Участник" } else { scene.name };
    // Telegram does not know whether somebody is a man or a woman.
    let act = |they: &str, you: &str| match scene.out {
        true => format!("Вы {you}"),
        false => format!("{name} {they}"),
    };
    // In a channel only what happened is told.
    let or = |channel: &str, group: String| match scene.channel {
        true => channel.to_string(),
        false => group,
    };
    let person = |id: i64| (scene.names)(id).unwrap_or_else(|| "участник".into());
    let sender = |sender: &MessageSender| match sender {
        MessageSender::User(user) => person(user.user_id),
        MessageSender::Chat(chat) => person(chat.chat_id),
    };
    let text = match content {
        Content::MessageBasicGroupChatCreate(m) => {
            format!("{} «{}»", act("создал(а) группу", "создали группу"), m.title)
        }
        Content::MessageSupergroupChatCreate(m) => or(
            "Канал создан",
            format!("{} «{}»", act("создал(а) группу", "создали группу"), m.title),
        ),
        Content::MessageChatChangeTitle(m) => match scene.channel {
            true => format!("Название канала изменено на «{}»", m.title),
            false => {
                let what = act("изменил(а) название группы на", "изменили название группы на");
                format!("{what} «{}»", m.title)
            }
        },
        Content::MessageChatChangePhoto(_) => or(
            "Фотография канала обновлена",
            act("обновил(а) фотографию группы", "обновили фотографию группы"),
        ),
        Content::MessageChatDeletePhoto => or(
            "Фотография канала удалена",
            act("удалил(а) фотографию группы", "удалили фотографию группы"),
        ),
        Content::MessageChatAddMembers(m) => match m.member_user_ids.as_slice() {
            [one] if *one == scene.id => act("вступил(а) в группу", "вступили в группу"),
            all => {
                let list: Vec<String> = all.iter().map(|id| person(*id)).collect();
                format!("{} {}", act("добавил(а):", "добавили:"), list.join(", "))
            }
        },
        Content::MessageChatJoinByLink => {
            act("вступил(а) в группу по ссылке", "вступили в группу по ссылке")
        }
        Content::MessageChatJoinByRequest => {
            act("вступил(а) в группу по заявке", "вступили в группу по заявке")
        }
        Content::MessageChatDeleteMember(m) if m.user_id == scene.id => {
            act("покинул(а) группу", "покинули группу")
        }
        Content::MessageChatDeleteMember(m) => {
            format!("{} {}", act("удалил(а) из группы:", "удалили из группы:"), person(m.user_id))
        }
        Content::MessageChatOwnerChanged(m) => {
            format!("Новый владелец группы: {}", person(m.new_owner_user_id))
        }
        Content::MessageChatOwnerLeft(m) => match m.new_owner_user_id {
            0 => "Владелец покинул группу".into(),
            id => format!("Владелец покинул группу. Новый владелец: {}", person(id)),
        },
        Content::MessageChatUpgradeTo(_) | Content::MessageChatUpgradeFrom(_) => {
            "Группа стала супергруппой".into()
        }
        Content::MessagePinMessage(m) => {
            let what = (scene.said)(m.message_id).filter(|text| !text.is_empty());
            let done = or("Закреплено", act("закрепил(а)", "закрепили"));
            let text = match what {
                Some(text) => format!("{done} «{}»", short(&text)),
                None => format!("{done} сообщение"),
            };
            return Some((text, m.message_id));
        }
        Content::MessageScreenshotTaken => {
            act("сделал(а) снимок экрана", "сделали снимок экрана")
        }
        Content::MessageChatSetBackground(_) => act("изменил(а) обои чата", "изменили обои чата"),
        Content::MessageChatSetTheme(m) => match m.theme {
            Some(_) => act("изменил(а) тему чата", "изменили тему чата"),
            None => act("вернул(а) обычную тему чата", "вернули обычную тему чата"),
        },
        Content::MessageChatSetMessageAutoDeleteTime(m) => match m.message_auto_delete_time {
            0 => act("выключил(а) автоудаление сообщений", "выключили автоудаление сообщений"),
            time => {
                let what = act("включил(а) автоудаление:", "включили автоудаление:");
                format!("{what} {}", crate::chats::secret::timer_name(time))
            }
        },
        Content::MessageChatBoost(m) => match m.boost_count {
            ..=1 => act("проголосовал(а) за группу", "проголосовали за группу"),
            n => {
                let votes = plural(n, ["голос", "голоса", "голосов"]);
                format!("{} {n} {votes}", act("отдал(а) за группу", "отдали за группу"))
            }
        },
        Content::MessageForumTopicCreated(m) => {
            format!("{} «{}»", act("создал(а) тему", "создали тему"), m.name)
        }
        Content::MessageForumTopicEdited(m) => match m.name.as_str() {
            "" => act("изменил(а) значок темы", "изменили значок темы"),
            name => format!("{} «{name}»", act("переименовал(а) тему в", "переименовали тему в")),
        },
        Content::MessageForumTopicIsClosedToggled(m) => match m.is_closed {
            true => act("закрыл(а) тему", "закрыли тему"),
            false => act("открыл(а) тему снова", "открыли тему снова"),
        },
        Content::MessageForumTopicIsHiddenToggled(m) => match m.is_hidden {
            true => act("скрыл(а) тему", "скрыли тему"),
            false => act("вернул(а) тему в список", "вернули тему в список"),
        },
        Content::MessageContactRegistered => format!("{name} теперь в Telegram"),
        Content::MessageCustomServiceAction(m) => m.text.clone(),
        Content::MessageGameScore(m) => {
            let points = plural(m.score, ["очко", "очка", "очков"]);
            let text = format!("{} {} {points}", act("набрал(а) в игре", "набрали в игре"), m.score);
            return Some((text, m.game_message_id));
        }
        Content::MessageProximityAlertTriggered(m) => {
            let far = match m.distance {
                ..1000 => format!("{} м", m.distance),
                far => format!("{:.1} км", far as f32 / 1000.).replace('.', ","),
            };
            format!("Между {} и {} теперь {far}", sender(&m.traveler_id), sender(&m.watcher_id))
        }
        Content::MessageGiftedPremium(m) => with_text(
            format!(
                "{} Telegram Premium на {}",
                act("подарил(а)", "подарили"),
                time(m.month_count, m.day_count)
            ),
            &m.text,
        ),
        Content::MessagePremiumGiftCode(m) => with_text(
            format!("Код на Telegram Premium: {}", time(m.month_count, m.day_count)),
            &m.text,
        ),
        Content::MessageGiftedStars(m) => {
            format!("{} {}", act("подарил(а)", "подарили"), stars(m.star_count))
        }
        Content::MessageGift(m) => with_text(
            format!("{} подарок за {}", act("отправил(а)", "отправили"), stars(m.gift.star_count)),
            &m.text,
        ),
        Content::MessageUpgradedGift(m) => {
            let gift = format!("«{} #{}»", m.gift.title, m.gift.number);
            format!("{} {gift}", act("отправил(а) редкий подарок", "отправили редкий подарок"))
        }
        Content::MessageGiveawayCreated(_) => "Начался розыгрыш призов".into(),
        Content::MessageGiveawayCompleted(m) => {
            let count = m.winner_count;
            let people = plural(count, ["победитель", "победителя", "победителей"]);
            return Some((
                format!("Розыгрыш завершён, {count} {people}"),
                m.giveaway_message_id,
            ));
        }
        Content::MessagePaymentRefunded(m) => {
            format!("Возврат: {}", crate::bots::pay::price(m.total_amount, &m.currency))
        }
        Content::MessageChecklistTasksDone(m) => {
            let (done, undone) = (m.marked_as_done_task_ids.len(), m.marked_as_not_done_task_ids.len());
            let tasks = |n: usize| format!("{n} {}", plural(n as i32, ["дело", "дела", "дел"]));
            let text = match done {
                0 => format!("{} {}", act("снял(а) отметку:", "сняли отметку:"), tasks(undone)),
                _ => format!("{} {}", act("выполнил(а):", "выполнили:"), tasks(done)),
            };
            return Some((text, m.checklist_message_id));
        }
        Content::MessageChecklistTasksAdded(m) => {
            let list: Vec<&str> = m.tasks.iter().map(|task| task.text.text.as_str()).collect();
            let text = format!("{} {}", act("добавил(а) в список:", "добавили в список:"), list.join(", "));
            return Some((text, m.checklist_message_id));
        }
        Content::MessageUsersShared(_) | Content::MessageChatShared(_) => {
            act("поделился(-ась) контактом с ботом", "поделились контактом с ботом")
        }
        Content::MessageBotWriteAccessAllowed(_) => {
            act("разрешил(а) боту писать", "разрешили боту писать")
        }
        Content::MessageSuggestProfilePhoto(_) => {
            act("предложил(а) фото для профиля", "предложили фото для профиля")
        }
        Content::MessageSuggestBirthdate(_) => {
            act("предложил(а) указать день рождения", "предложили указать день рождения")
        }
        _ => return None,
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
            format!("Telegram Premium на {}", time(prize.month_count, 0))
        }
        GiveawayPrize::Stars(prize) => stars(prize.star_count),
    }
}

/// Messages that have a bubble but only words in it here.
pub fn words(content: &Content) -> Option<String> {
    Some(match content {
        Content::MessageDice(m) => m.emoji.clone(),
        Content::MessageStakeDice(_) => "🎲 Кубик на ставку".into(),
        Content::MessageStory(_) => "Пересланная история".into(),
        Content::MessageGame(m) => {
            let about = match m.game.text.text.as_str() {
                "" => &m.game.description,
                text => text,
            };
            format!("🎮 {}\n{about}", m.game.title).trim_end().to_string()
        }
        Content::MessagePaidMedia(m) => {
            format!("⭐ Платная публикация, {}\n{}", stars(m.star_count), m.caption.text)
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
            let people = plural(count, ["победитель", "победителя", "победителей"]);
            let end = crate::telegram::model::exact(m.parameters.winners_selection_date as i64);
            format!("🎁 Розыгрыш\nПриз: {}\n{count} {people}\nИтоги: {end}", prize(&m.prize))
        }
        Content::MessageGiveawayWinners(m) => {
            let count = m.winner_count;
            let people = plural(count, ["победитель", "победителя", "победителей"]);
            format!("🏆 Итоги розыгрыша\nПриз: {}\n{count} {people}", prize(&m.prize))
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
