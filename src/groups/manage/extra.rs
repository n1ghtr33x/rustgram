//! Settings of a group or channel that few admins need.

use super::*;

/// What is known of these settings
#[derive(Clone, Default)]
pub struct Extra {
    /// The other half of a channel and its group, or zero
    pub linked: i64,
    /// Whether new members see older messages
    pub history: bool,
    pub hidden: bool,
    pub may_hide: bool,
    /// Whether Telegram removes spam more eagerly
    pub spam: bool,
    pub may_spam: bool,
    /// The sticker set of the group, or zero
    pub stickers: i64,
    pub may_stickers: bool,
    /// Whether one has to join to comment
    pub members: bool,
    /// Whether readers may write to the channel
    pub letters: bool,
    /// Whether nothing can be copied or forwarded
    pub protected: bool,
    pub reactions: Allowed,
    /// Whether posts can have reactions for stars
    pub may_paid: bool,
}

impl Extra {
    pub fn read(&mut self, chat: &types::Chat) {
        self.protected = chat.has_protected_content;
        self.reactions = Allowed::read(&chat.available_reactions);
    }

    pub fn read_full(&mut self, full: &types::SupergroupFullInfo) {
        self.linked = full.linked_chat_id;
        self.history = full.is_all_history_available;
        self.hidden = full.has_hidden_members;
        self.may_hide = full.can_hide_members;
        self.letters = full.direct_messages_chat_id != 0;
        self.spam = full.has_aggressive_anti_spam_enabled;
        (self.stickers, self.may_stickers) = (full.sticker_set_id, full.can_set_sticker_set);
        self.may_spam = full.can_toggle_aggressive_anti_spam;
        self.may_paid = full.can_enable_paid_reaction;
    }
}

#[derive(Clone, Copy)]
pub enum Rare {
    History,
    Hidden,
    Spam,
    Letters,
}

impl Rustgram {
    pub fn set_extra(&mut self, chat: i64, rare: Rare, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            if let Some(extra) = self.known.get_mut(&chat).map(|known| &mut known.extra) {
                match rare {
                    Rare::History => extra.history = on,
                    Rare::Hidden => extra.hidden = on,
                    Rare::Spam => extra.spam = on,
                    Rare::Letters => extra.letters = on,
                }
            }
            return cx.notify();
        };
        self.act("", Some(Page::Main), window, cx, async move {
            // A small group has no such settings: it is raised for them.
            let chat = lift(chat, client).await?;
            let id = CHANNELS - chat;
            match rare {
                Rare::History => functions::toggle_supergroup_is_all_history_available(id, on, client).await?,
                Rare::Hidden => functions::toggle_supergroup_has_hidden_members(id, on, client).await?,
                Rare::Spam => {
                    functions::toggle_supergroup_has_aggressive_anti_spam_enabled(id, on, client).await?
                }
                Rare::Letters => functions::set_chat_direct_messages_group(chat, on, 0, client).await?,
            }
            Ok(chat)
        });
    }
}
