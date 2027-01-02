//! What Telegram says in the chat when a suggested post is decided about:
//! GenerateSuggestDecisionMedia.

use super::{Price, say_sum, time_words};
use crate::{
    kit::lang::{t, tf},
    people::profile::Person,
    stars::Amount,
    telegram::model::Chat,
};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{MessageContent, MessageTopic, SuggestedPostRefundReason},
    types,
};

/// Whether such a message is drawn as a card and not as a line
pub fn is_decision(content: &MessageContent) -> bool {
    use MessageContent::*;
    matches!(content, MessageSuggestedPostApproved(_) | MessageSuggestedPostApprovalFailed(_) | MessageSuggestedPostDeclined(_))
}

/// The words of such a message, some of them `**bold**`, and the one that it
/// is about, or zero
pub fn said(m: &types::Message, chats: &[Chat], people: &HashMap<i64, Person>) -> Option<(String, i64)> {
    let name = |id: i64| {
        let chat = chats.iter().find(|chat| chat.id == id).map(|chat| chat.title.as_str());
        people.get(&id).map(|person| person.name.as_str()).or(chat)
    };
    let channel = name(m.chat_id).unwrap_or_default();
    // Only whoever runs the channel has a conversation with every reader, so
    // without one it is the user who has suggested the post.
    let payer = match &m.topic_id {
        Some(MessageTopic::DirectMessages(topic)) => {
            Some(name(topic.direct_messages_chat_topic_id).unwrap_or(t("own_user")))
        }
        _ => None,
    };
    let price = |price: &Option<_>| price.as_ref().map_or(Price::Free, Price::read);
    Some(match &m.content {
        MessageContent::MessageSuggestedPostApproved(m) => {
            (approved(channel, payer, price(&m.price), m.send_date as i64), m.suggested_post_message_id)
        }
        MessageContent::MessageSuggestedPostApprovalFailed(m) => {
            (failed(payer.is_none(), Price::read(&m.price)), m.suggested_post_message_id)
        }
        MessageContent::MessageSuggestedPostDeclined(m) => (declined(channel, &m.comment), m.suggested_post_message_id),
        MessageContent::MessageSuggestedPostPaid(m) => {
            (paid(channel, (&m.star_amount).into(), m.ton_amount), m.suggested_post_message_id)
        }
        MessageContent::MessageSuggestedPostRefunded(m) => {
            let words = match m.reason {
                SuggestedPostRefundReason::PostDeleted => t("lng_action_suggest_refund_admin"),
                SuggestedPostRefundReason::PaymentRefunded => t("lng_action_suggest_refund_user"),
            };
            (words.into(), m.suggested_post_message_id)
        }
        _ => return None,
    })
}

/// `payer` is whoever has suggested the post, if that is not the user.
pub fn approved(channel: &str, payer: Option<&str>, price: Price, at: i64) -> String {
    let (ton, channel) = (matches!(price, Price::Ton(_)), format!("**{channel}**"));
    let (channel, when) = (("channel", channel.as_str()), format!("**{}**", time_words(at)));
    let mut lines = vec![
        format!("\u{1f91d} **{}**", t("lng_suggest_action_agreement")),
        format!("\u{1f4c6} {}", tf("lng_suggest_action_agree_date", &[channel, ("date", &when)])),
    ];
    if price != Price::Free {
        let paid = match payer {
            None => price.say("lng_suggest_action_your_charged_stars", "lng_suggest_action_your_charged_ton", &[]),
            Some(name) => {
                let name = format!("**{name}**");
                price.say("lng_suggest_action_his_charged_stars", "lng_suggest_action_his_charged_ton", &[("from", &name)])
            }
        };
        let (gets, loses) = match ton {
            true => ("lng_suggest_action_agree_receive_ton", "lng_suggest_action_agree_removed_ton"),
            false => ("lng_suggest_action_agree_receive_stars", "lng_suggest_action_agree_removed_stars"),
        };
        lines.push(format!("\u{1f4b0} {paid}"));
        lines.push(format!("\u{231b} {}", tf(gets, &[channel])));
        lines.push(format!("\u{1f504} {}", tf(loses, &[channel])));
    }
    lines.join("\n\n")
}

/// What the channel has got, in stars or in billionths of a Toncoin
fn paid(channel: &str, stars: Amount, nanos: i64) -> String {
    let (key, sum) = match nanos {
        0 => ("lng_action_suggest_success_stars", stars),
        _ => ("lng_action_suggest_success_ton", Amount::nanos(nanos)),
    };
    say_sum(key, sum, &[("from", channel)])
}

fn failed(own: bool, price: Price) -> String {
    let key = match (own, price) {
        (true, Price::Ton(_)) => "lng_suggest_action_your_not_enough_ton",
        (true, _) => "lng_suggest_action_your_not_enough_stars",
        (false, Price::Ton(_)) => "lng_suggest_action_his_not_enough_ton",
        (false, _) => "lng_suggest_action_his_not_enough_stars",
    };
    format!("\u{26a0}\u{fe0f} {}", t(key))
}

pub fn declined(from: &str, comment: &str) -> String {
    let from = &format!("**{from}**");
    match comment {
        "" => format!("\u{274c} {}", tf("lng_suggest_action_declined", &[("from", from)])),
        _ => format!("\u{274c} {}\n\n«{comment}»", tf("lng_suggest_action_declined_reason", &[("from", from)])),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn whoever_has_paid_is_named() {
        let lines = |payer, price| approved("Радио 5", payer, price, 0).split("\n\n").map(str::to_string).collect::<Vec<_>>();
        assert_eq!(lines(None, Price::Free).len(), 2);
        let own = lines(None, Price::Stars(50));
        assert!(own.len() == 5 && own[2].contains("50") && own.iter().all(|line| line.matches("**").count() % 2 == 0));
        let ton = &lines(Some("Лена"), Price::Ton(150))[2];
        assert!(ton.contains("Лена") && ton.contains("1,5"), "{ton}");
        assert_ne!(failed(true, Price::Stars(1)), failed(false, Price::Stars(1)));
        // 85% of the least price, and not zero
        let got = paid("Радио 5", Amount::default(), 8_500_000);
        assert!(got.contains("0,0085") && got.contains("Радио 5"), "{got}");
        assert!(paid("Радио 5", Amount::whole(42), 0).contains("42"));
    }
}
