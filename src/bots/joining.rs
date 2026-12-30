//! Adding a bot to a group or a channel, with rights there or without them:
//! add_bot_to_chat_box.cpp and what EditAdminBox does for a bot.

use crate::{
    bots::asks::{Goal, Hand},
    groups::manage::{Power, flags, high, rights_of},
    kit::{
        lang::{t, tf},
        scroll,
    },
    settings::window::{gap, head, note, toggle},
    telegram::model::{Chat, ChatKind},
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{self, ChatMemberStatus as Status, MessageSender},
    functions,
    types::{self, ChatAdministratorRights as Rights},
};

/// Where a bot may go: AddBotToGroupBoxController::Scope
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Scope {
    All,
    /// Only where it becomes an administrator
    Groups,
    Channels,
}

#[derive(Clone, Debug)]
pub struct Adding {
    pub bot: i64,
    /// What it is started with in a group
    pub start: String,
    pub scope: Scope,
    /// The rights that it gets in a group and in a channel, if any
    pub group: Option<Rights>,
    pub channel: Option<Rights>,
}

/// The rights of a bot in a chat, while the user looks at them
#[derive(Clone, Debug)]
pub struct Giving {
    pub bot: i64,
    pub chat: i64,
    start: String,
    pub channel: bool,
    /// Whether the bot is no administrator there yet
    fresh: bool,
    /// Whether it becomes one, or a member as anybody else
    admin: bool,
    /// What the user may give there
    power: Power,
    rights: Rights,
    unfolded: Vec<&'static str>,
    /// What the bot is called there
    pub title: String,
    high: f32,
}

impl Giving {
    /// Whether the user is asked once more
    pub fn asks(&self) -> bool {
        self.fresh && self.admin
    }
}

/// One right as a part of a sentence about a group and about a channel. Empty
/// where it does not exist.
struct Right {
    in_group: &'static str,
    in_channel: &'static str,
    of: fn(&mut Rights) -> &mut bool,
    /// Whether the user has it too; those that are not known are left to Telegram.
    had: fn(&Power) -> bool,
}

macro_rules! right {
    ($of:ident, $had:expr, $in_group:literal, $in_channel:literal) => {
        Right { in_group: $in_group, in_channel: $in_channel, of: |rights| &mut rights.$of, had: $had }
    };
}

/// In the order of AdministratorRightsText
const RIGHTS: [Right; 14] = [
    right!(can_change_info, |p| p.info, "lng_request_group_change_info", "lng_request_channel_change_info"),
    right!(can_post_messages, |p| p.post, "", "lng_request_channel_post_messages"),
    right!(can_edit_messages, |_| true, "", "lng_request_channel_edit_messages"),
    right!(can_delete_messages, |p| p.erase, "lng_request_group_delete_messages", "lng_request_channel_delete_messages"),
    right!(can_restrict_members, |p| p.ban, "lng_request_group_ban_users", ""),
    right!(can_invite_users, |p| p.invite, "lng_request_group_invite", "lng_request_channel_add_subscribers"),
    right!(can_pin_messages, |_| true, "lng_request_group_pin_messages", ""),
    right!(can_manage_topics, |p| p.topics, "lng_request_group_manage_topics", ""),
    right!(can_manage_video_chats, |p| p.calls, "lng_request_group_manage_video_chats", "lng_request_channel_manage_livestreams"),
    right!(can_post_stories, |_| true, "lng_request_group_post_stories", "lng_request_channel_post_stories"),
    right!(can_edit_stories, |_| true, "lng_request_group_edit_stories", "lng_request_channel_edit_stories"),
    right!(can_delete_stories, |_| true, "lng_request_group_delete_stories", "lng_request_channel_delete_stories"),
    right!(can_manage_direct_messages, |_| true, "", "lng_request_channel_manage_direct"),
    right!(can_promote_members, |p| p.promote, "lng_request_group_add_admins", "lng_request_channel_add_admins"),
];

/// Whether the user has all the rights that a bot asks about
pub fn has(power: &Power, rights: &Rights) -> bool {
    let mut rights = rights.clone();
    power.owner || RIGHTS.iter().all(|right| !*(right.of)(&mut rights) || (right.had)(power))
}

/// Whether the user can give a right to somebody
fn may(power: &Power, flag: fn(&mut Rights) -> &mut bool) -> bool {
    let mut one = Rights::default();
    *flag(&mut one) = true;
    has(power, &one)
}

/// The rights as a part of a sentence: "one, two and three"
pub fn rights_words(rights: &Rights, channel: bool) -> String {
    let mut rights = rights.clone();
    let mut words: Vec<&str> = Vec::new();
    for right in &RIGHTS {
        let key = if channel { right.in_channel } else { right.in_group };
        if *(right.of)(&mut rights) && !key.is_empty() {
            words.push(t(key));
        }
    }
    if rights.is_anonymous && !channel {
        words.push(t("lng_request_group_anonymous"));
    }
    match words.split_last() {
        Some((last, [])) => last.to_string(),
        Some((last, some)) => tf("lng_request_peer_rights_and", &[("rights", &some.join(", ")), ("last", last)]),
        None => String::new(),
    }
}

fn any(rights: &Rights) -> bool {
    let mut rights = rights.clone();
    rights.is_anonymous || RIGHTS.iter().any(|right| *(right.of)(&mut rights))
}

impl Adding {
    fn rules(&self, chat: &Chat) -> bool {
        chat.power.owner || chat.power.promote
    }

    /// needToCreateRow
    pub fn fits(&self, chat: &Chat) -> bool {
        let channel = chat.kind == ChatKind::Channel;
        let place = chat.joined && chat.kind != ChatKind::Private && !chat.lists.is_empty();
        place
            && match (self.scope, channel) {
                (Scope::Groups, true) | (Scope::Channels, false) => false,
                (Scope::Groups, false) | (Scope::Channels, true) => self.rules(chat),
                (Scope::All, true) => self.channel.is_some() && self.rules(chat),
                (Scope::All, false) => chat.power.invite || chat.power.owner || self.rules(chat),
            }
    }

    /// The words under a chat: in which part of the list it is
    pub fn part(&self, chat: &Chat) -> &'static str {
        match chat.kind {
            ChatKind::Channel => "lng_bot_channels_manage",
            _ if self.rules(chat) && self.group.is_some() => "lng_bot_groups_manage",
            _ => "lng_bot_groups",
        }
    }
}

impl Rustgram {
    /// The button in the profile of a bot, or a link that adds it somewhere.
    pub fn ask_add_bot(
        &mut self,
        bot: i64,
        start: String,
        (scope, rights): (Scope, Option<Rights>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let make = move |usual_group: Option<Rights>, usual_channel: Option<Rights>| {
            let asked = rights.clone().filter(any);
            let or = |usual: Option<Rights>, own: bool| {
                let usual = usual.filter(any);
                if own { asked.clone().or(usual).or(Some(Rights::default())) } else { usual }
            };
            Adding {
                bot,
                start,
                scope,
                group: or(usual_group, scope == Scope::Groups),
                channel: or(usual_channel, scope == Scope::Channels),
            }
        };
        let Some(client) = self.client() else {
            let group = Rights { can_delete_messages: true, can_pin_messages: true, ..Default::default() };
            let channel = Rights { can_post_messages: true, ..Default::default() };
            return self.ask_adding_to(make(Some(group), Some(channel)), window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let full = functions::get_user_full_info(bot, client).await.ok();
            let info = full.and_then(|enums::UserFullInfo::UserFullInfo(full)| full.bot_info);
            let (group, channel) = info.map_or((None, None), |info| {
                (info.default_group_administrator_rights, info.default_channel_administrator_rights)
            });
            let _ = this.update_in(cx, |this, window, cx| this.ask_adding_to(make(group, channel), window, cx));
        })
        .detach();
    }

    /// The same for a link: finds the bot first.
    pub fn ask_add_named_bot(
        &mut self,
        name: String,
        start: String,
        (scope, rights): (Scope, Option<Rights>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let bot = match super::webapp::named_user(name, client).await {
                Some(user) => match functions::get_user(user, client).await {
                    Ok(enums::User::User(user)) => match user.r#type {
                        enums::UserType::Bot(bot) if bot.can_join_groups || scope == Scope::Channels => Some(user.id),
                        _ => None,
                    },
                    Err(_) => None,
                },
                None => None,
            };
            let _ = this.update_in(cx, |this, window, cx| match bot {
                Some(bot) => this.ask_add_bot(bot, start, (scope, rights), window, cx),
                None => this.notify_user(t("lng_error_cant_add_bot").into(), cx),
            });
        })
        .detach();
    }

    /// A chat was chosen: addBotToGroup.
    pub(super) fn add_bot_to(&mut self, adding: Adding, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(known) = self.chat(chat) else { return };
        let (channel, power) = (known.kind == ChatKind::Channel, known.power);
        let rights = if channel { adding.channel.clone() } else { adding.group.clone() };
        let rules = adding.rules(known);
        let Adding { bot, start, .. } = adding;
        let Some(rights) = rights.filter(|_| rules) else {
            if !channel && !power.invite && !power.owner && !rules {
                return self.notify_user(t("lng_error_cant_add_member").into(), cx);
            }
            return self.ask_goal(Goal::Invite { bot, chat, start }, window, cx);
        };
        let mut giving = Giving { bot, chat, start, channel, fresh: true, admin: true, power, rights, unfolded: Vec::new(), title: String::new(), high: high(window) };
        let Some(client) = self.client() else { return self.ask_goal(Goal::Rights(giving), window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            // What the bot can do there already stays.
            let member = MessageSender::User(types::MessageSenderUser { user_id: bot });
            if let Ok(enums::ChatMember::ChatMember(member)) = functions::get_chat_member(chat, member, client).await
                && let Status::Administrator(admin) = member.status
            {
                let mut had = admin.rights;
                for right in &RIGHTS {
                    *(right.of)(&mut giving.rights) |= *(right.of)(&mut had);
                }
                giving.rights.is_anonymous |= had.is_anonymous;
                giving.fresh = false;
                giving.title = admin.custom_title;
            }
            let _ = this.update_in(cx, |this, window, cx| this.ask_goal(Goal::Rights(giving), window, cx));
        })
        .detach();
    }

    /// EditAdminBox for a bot that is added
    pub(super) fn giving_box(&self, hand: &Hand, giving: &Giving, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        let (chat, power) = (giving.chat, giving.power);
        let known = self.right_lock(chat, giving.bot);
        let lock = move |key| {
            let theirs = known(key).map(|(why, _)| why);
            let flag = flags(rights_of(giving.channel)).find(|(name, _)| *name == key);
            theirs.or_else(|| flag.filter(|(_, flag)| !may(&power, *flag)).map(|_| t("lng_rights_permission_cant_edit")))
        };
        let shown = (giving.rights.clone(), &giving.unfolded[..]);
        fn of(this: &mut Rustgram) -> Option<(&mut Rights, &mut Vec<&'static str>)> {
            match this.goal() {
                Some(Goal::Rights(giving)) => Some((&mut giving.rights, &mut giving.unfolded)),
                _ => None,
            }
        }
        // Not in a channel, where nobody else can write
        let turn = (giving.fresh && !giving.channel).then(|| {
            let turn = toggle("bot-admin", t("lng_bot_as_admin_check"), giving.admin);
            div().child(gap()).child(turn.on_click(cx.listener(|this, _, _, cx| {
                if let Some(Goal::Rights(giving)) = this.goal() {
                    giving.admin = !giving.admin;
                }
                cx.notify();
            })))
        });
        let about = if giving.rights.can_promote_members { "lng_rights_about_add_admins_yes" } else { "lng_rights_about_add_admins_no" };
        let list = div()
            .id("bot-rights")
            .max_h(px(giving.high))
            .overflow_y_scroll()
            .child(self.person_head(giving.bot))
            .children(turn)
            .when(giving.admin, |el| {
                el.child(gap())
                    .child(head(t("lng_rights_edit_admin_header")))
                    .children(self.right_rows(chat, shown, lock, of, cx))
                    .child(note(t(about)).pt(px(10.)))
                    .when(!giving.channel, |el| {
                        let title = head(t("lng_rights_edit_admin_rank_name"));
                        el.child(gap()).child(title).child(div().px(px(22.)).pb(px(12.)).child(hand.find.clone()))
                    })
            });
        let body = div().mx(px(-24.)).child(scroll::scrolled("bot-rights-scroll", list, |bar| bar.solid().edges()));
        let title = if giving.fresh { "lng_bot_add_title" } else { "lng_rights_edit_admin" };
        let action = match (giving.fresh, giving.admin) {
            (false, _) => "lng_settings_save",
            (_, true) => "lng_bot_add_as_admin",
            _ => "lng_bot_add_as_member",
        };
        (t(title), body, t(action))
    }

    pub(super) fn give_rights(&mut self, giving: Giving, title: String, window: &mut Window, cx: &mut Context<Self>) {
        let Giving { bot, chat, start, channel, admin, power, rights: mut asked, .. } = giving;
        if !admin {
            return self.bring_bot(bot, chat, start, window, cx);
        }
        // What the user could not see is not given behind their back.
        let mut rights = Rights::default();
        for (_, flag) in flags(rights_of(channel)) {
            *flag(&mut rights) = *flag(&mut asked) && may(&power, *flag);
        }
        rights.can_manage_chat = true;
        let done = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.notify_user(tf("own_bot_added", &[("chat", &this.chat_name(chat))]), cx);
            this.section_forward();
            this.open(chat, window, cx);
        };
        let Some(client) = self.client() else { return done(self, window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let member = MessageSender::User(types::MessageSenderUser { user_id: bot });
            let status = types::ChatMemberStatusAdministrator { custom_title: title, can_be_edited: true, rights };
            let given = functions::set_chat_member_status(chat, member, Status::Administrator(status), client).await;
            if given.is_ok() && !start.is_empty() && !channel {
                let _ = functions::send_bot_start_message(bot, chat, start, client).await;
            }
            let _ = this.update_in(cx, |this, window, cx| match given {
                Ok(_) => done(this, window, cx),
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    /// The bot becomes a member without any rights: AddBotToGroup.
    pub(super) fn bring_bot(&mut self, bot: i64, chat: i64, start: String, window: &mut Window, cx: &mut Context<Self>) {
        let done = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            this.section_forward();
            this.open(chat, window, cx);
        };
        let Some(client) = self.client() else { return done(self, window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let added = match start.is_empty() {
                true => functions::add_chat_member(chat, bot, 0, client).await.map(|_| ()),
                // Telegram adds the bot with its first words.
                false => functions::send_bot_start_message(bot, chat, start, client).await.map(|_| ()),
            };
            let _ = this.update_in(cx, |this, window, cx| match added {
                Ok(()) => done(this, window, cx),
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bot_goes_where_the_user_may_put_it() {
        let rights = Rights { can_delete_messages: true, ..Default::default() };
        let adding = |scope, channel: bool| Adding {
            bot: 1,
            start: String::new(),
            scope,
            group: Some(rights.clone()),
            channel: channel.then(|| rights.clone()),
        };
        let mut group = Chat::new(5, ChatKind::Group, "Группа");
        group.joined = true;
        group.lists.insert(crate::telegram::model::ALL, (1, false));
        assert!(!adding(Scope::All, true).fits(&group));
        group.power.invite = true;
        assert!(adding(Scope::All, true).fits(&group) && !adding(Scope::Groups, true).fits(&group));
        assert_eq!(adding(Scope::All, true).part(&group), "lng_bot_groups");
        group.power.promote = true;
        assert!(adding(Scope::Groups, true).fits(&group) && !adding(Scope::Channels, true).fits(&group));
        assert_eq!(adding(Scope::All, true).part(&group), "lng_bot_groups_manage");
        let mut channel = group.clone();
        channel.kind = ChatKind::Channel;
        assert!(adding(Scope::All, true).fits(&channel) && !adding(Scope::All, false).fits(&channel));
        channel.power = Power::default();
        assert!(!adding(Scope::Channels, true).fits(&channel));
    }

    #[test]
    fn rights_are_told_in_words() {
        let mut rights = Rights::default();
        assert_eq!(rights_words(&rights, false), "");
        rights.can_change_info = true;
        assert_eq!(rights_words(&rights, false), t("lng_request_group_change_info"));
        rights.can_pin_messages = true;
        rights.can_restrict_members = true;
        let words = rights_words(&rights, false);
        assert!(words.contains(t("lng_request_group_ban_users")) && words.contains(t("lng_request_group_pin_messages")));
        // A channel has no such thing.
        assert_eq!(rights_words(&rights, true), t("lng_request_channel_change_info"));
        // Every right has its words, or the program would stop at a missing key.
        for right in &RIGHTS {
            for key in [right.in_group, right.in_channel] {
                assert!(key.is_empty() || !t(key).is_empty());
            }
        }
        let power = Power { info: true, ..Default::default() };
        assert!(!has(&power, &rights) && has(&Power::ALL, &rights));
    }
}
