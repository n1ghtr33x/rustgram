//! Search in one chat and everywhere.

pub mod apps;
pub mod filters;
pub mod finder;
pub mod found;
pub mod global;
pub mod picture;
pub mod tabs;
pub mod words;

use tdlib_rs::{
    enums::{FoundChatMessages, FoundMessages, MessageSender, MessageTopic, SearchMessagesFilter},
    functions,
    types::{self, Error},
};

/// What a search in one chat looks for
pub struct Wanted {
    pub chat: i64,
    /// Telegram does not know what is written there: TDLib looks by itself.
    pub secret: bool,
    pub topic: Option<MessageTopic>,
    pub query: String,
    pub sender: Option<MessageSender>,
    pub kind: Option<SearchMessagesFilter>,
}

/// The next part of the messages of one chat
pub async fn in_chat(wanted: Wanted, from: String, count: i32, client: i32) -> Result<types::FoundMessages, Error> {
    let Wanted { chat, secret, topic, query, sender, kind } = wanted;
    if secret && !query.is_empty() {
        let mut from = from;
        loop {
            let (query, kind) = (query.clone(), kind.clone());
            let FoundMessages::FoundMessages(mut found) =
                functions::search_secret_messages(chat, query, from, count, kind, client).await?;
            let Some(sender) = &sender else { return Ok(found) };
            // It cannot be asked for those of one person, so the count is not known either.
            found.messages.retain(|message| message.sender_id == *sender);
            found.total_count = 0;
            if !found.messages.is_empty() || found.next_offset.is_empty() {
                return Ok(found);
            }
            from = found.next_offset;
        }
    }
    let from = from.parse().unwrap_or(0);
    functions::search_chat_messages(chat, topic, query, sender, from, 0, count, kind, client).await.map(paged)
}

/// With the place of the next part as the other searches give it
pub fn paged(FoundChatMessages::FoundChatMessages(page): FoundChatMessages) -> types::FoundMessages {
    let next = Some(page.next_from_message_id).filter(|id| *id != 0);
    types::FoundMessages {
        total_count: page.total_count,
        messages: page.messages,
        next_offset: next.map(|id| id.to_string()).unwrap_or_default(),
    }
}
