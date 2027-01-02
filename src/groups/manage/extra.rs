//! Settings of a group or channel that few admins need.

use super::*;
use crate::{
    kit::lang::tn,
    settings::window::{gap, note, toggle, toggle_named},
};
use tdlib_rs::enums::OptionValue;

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
    /// Whether the posts of a channel are translated for everybody
    pub translate: bool,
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
    Translate,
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
                    Rare::Translate => extra.translate = on,
                }
            }
            return cx.notify();
        };
        let next = self.manage().map(|manage| manage.page);
        self.act("", next, window, cx, async move {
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
                Rare::Translate => functions::toggle_supergroup_has_automatic_translation(id, on, client).await?,
            }
            Ok(chat)
        });
    }

    /// The switch above a list of people: CreateMembersVisibleButton and
    /// AntiSpamValidator::createButton
    pub fn rare_above(&self, chat: i64, role: Role, cx: &mut Context<Self>) -> Option<Div> {
        let (power, demo) = (self.chat(chat)?.power, self.td.is_none());
        let extra = &self.known.get(&chat)?.extra;
        let (hidden, spam, may_spam) = (extra.hidden, extra.spam, extra.may_spam || demo);
        if self.is_channel(chat) || !(demo || chat < CHANNELS) {
            return None;
        }
        let (row, about) = match role {
            Role::Members if power.ban && (extra.may_hide || demo) => {
                let row = toggle("extra-hidden", t("lng_profile_hide_participants"), hidden);
                let set = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
                    this.set_extra(chat, Rare::Hidden, !hidden, window, cx)
                });
                (row.on_click(set), "lng_profile_hide_participants_about")
            }
            Role::Admins if power != Power::default() => {
                let sign = crate::kit::icons::icon("menu_antispam", c("menuIconFg"), self.chat_list.scale);
                let row = toggle_named("extra-spam".into(), t("lng_manage_peer_antispam").into(), spam);
                let row = row.pl(px(60.)).child(sign.absolute().left(px(20.)).top(px(8.)));
                let set = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| match spam || may_spam {
                    true => this.set_extra(chat, Rare::Spam, !spam, window, cx),
                    false => this.spam_refused(power.erase, cx),
                });
                (row.on_click(set), "lng_manage_peer_antispam_about")
            }
            _ => return None,
        };
        Some(div().child(row).child(note(t(about)).pt(px(10.))).child(gap()))
    }

    /// Tells why the group cannot be guarded from spam: it is too small, or
    /// the user may not delete messages.
    fn spam_refused(&mut self, may: bool, cx: &mut Context<Self>) {
        let Some(client) = self.client().filter(|_| may) else {
            return self.notify_user(t("own_manage_no_right").into(), cx);
        };
        cx.spawn(async move |this, cx| {
            let name = "aggressive_anti_spam_supergroup_member_count_min".into();
            let least = match functions::get_option(name, client).await {
                Ok(OptionValue::Integer(least)) => least.value,
                _ => 100,
            };
            let words = tn("lng_manage_peer_antispam_not_enough", least, &[]).replace("**", "");
            let _ = this.update(cx, |this, cx| this.notify_user(words, cx));
        })
        .detach();
    }
}
