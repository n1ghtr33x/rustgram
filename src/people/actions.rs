//! What is done from a profile: the buttons under the name, the menu behind
//! the last of them, and the question before somebody is blocked.
//! TopBar::setupActions and Filler::fillProfileActions.

use crate::{
    bots::joining::Scope,
    groups::manage,
    kit::{
        boxes::{Dialog, checkbox, label},
        lang::{t, tf},
    },
    people::contacts::Contacts,
    people::face::Whose,
    people::profile::Profile,
    telegram::model::ChatKind,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{AnyElement, ClickEvent, ClipboardItem, Context, Div, Pixels, Point, Window, prelude::*};
use tdlib_rs::{enums, functions, types};

/// A button under the name of a profile
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Photo,
    Story,
    Edit,
    Message,
    Join,
    Mute,
    Unmute,
    Call,
    Discuss,
    /// The channel that is discussed in the group
    Channel,
    Manage,
    VideoChat,
    LiveStream,
    Gift,
    Report,
    Leave,
}

impl Act {
    /// Its name, its picture and its words
    pub fn look(self) -> (&'static str, &'static str, &'static str) {
        let (id, icon, words) = match self {
            Self::Photo => ("profile-set-photo", "profile_set_photo", "lng_profile_set_photo_button"),
            Self::Story => ("profile-story", "profile_add_story", "lng_story_add_button"),
            Self::Edit => ("profile-edit", "profile_edit_info", "lng_profile_action_short_edit_info"),
            Self::Message => ("profile-chat", "profile_message", "lng_profile_action_short_message"),
            Self::Join => ("profile-join", "profile_join", "lng_profile_action_short_join"),
            Self::Mute => ("profile-mute", "profile_mute", "lng_profile_action_short_mute"),
            Self::Unmute => ("profile-mute", "profile_unmute", "lng_profile_action_short_unmute"),
            Self::Call => ("profile-call", "profile_call", "lng_profile_action_short_call"),
            Self::Discuss => ("profile-linked", "profile_message", "lng_profile_action_short_discuss"),
            Self::Channel => ("profile-linked", "profile_message", "lng_profile_action_short_channel"),
            Self::Manage => ("profile-manage", "profile_manage", "lng_profile_action_short_manage"),
            Self::VideoChat => ("profile-room", "profile_live_stream", "lng_profile_action_short_video_chat"),
            Self::LiveStream => ("profile-room", "profile_live_stream", "lng_profile_action_short_live_stream"),
            Self::Gift => ("profile-gift", "profile_gift", "lng_profile_action_short_gift"),
            Self::Report => ("profile-report", "profile_report", "lng_profile_action_short_report"),
            Self::Leave => ("profile-leave", "profile_leave", "lng_profile_action_short_leave"),
        };
        (id, icon, t(words))
    }
}

/// Whose profile it is, as far as the buttons depend on it
#[derive(Clone, Default)]
struct Place {
    own: bool,
    person: bool,
    bot: bool,
    /// The account is deleted.
    gone: bool,
    /// There is a chat with settings of its own
    known: bool,
    muted: bool,
    joined: bool,
    channel: bool,
    linked: bool,
    may_manage: bool,
    /// A call goes on there, or can be begun
    room: bool,
    /// Gifts can be given there.
    gifts: bool,
}

/// TopBar::setupActions: three at the most, and «More» after them
fn acts(place: &Place) -> Vec<Act> {
    if place.own {
        return vec![Act::Photo, Act::Story, Act::Edit];
    }
    let group = !place.person;
    let either = |channel, other| if place.channel { channel } else { other };
    let all = [
        (Act::Message, place.person),
        (Act::Join, group && !place.joined),
        (if place.muted { Act::Unmute } else { Act::Mute }, place.known),
        (Act::Call, place.person && !place.bot && !place.gone),
        (either(Act::Discuss, Act::Channel), group && place.linked),
        (Act::Manage, place.may_manage),
        (either(Act::LiveStream, Act::VideoChat), group && place.joined && place.room),
        (Act::Gift, place.gifts),
        (Act::Report, group && !place.joined),
        (Act::Leave, group && place.joined),
    ];
    all.into_iter().filter_map(|(act, there)| there.then_some(act)).take(3).collect()
}

/// What the question before blocking asks besides: PeerMenuBlockUserBox
#[derive(Clone, Copy)]
pub struct Block {
    user: i64,
    /// Whether it is spam too, and whether the chat goes: where that is asked
    spam: Option<bool>,
    clear: Option<bool>,
    scale: f32,
}

impl Rustgram {
    pub fn profile_acts(&self, profile: &Profile) -> Vec<Act> {
        let chat = self.chat(profile.peer);
        if profile.topic != 0 {
            let manages = chat.is_some_and(|chat| chat.manages);
            return [Act::Mute, Act::Manage].into_iter().take(1 + usize::from(manages)).collect();
        }
        acts(&Place {
            own: profile.user == self.me,
            person: self.is_person(profile.peer),
            bot: self.people.get(&profile.user).is_some_and(|person| person.bot),
            gone: crate::kit::theme::is_gone(profile.peer),
            known: chat.is_some(),
            muted: chat.is_some_and(|chat| chat.muted),
            joined: chat.is_some_and(|chat| chat.joined),
            channel: chat.is_some_and(|chat| chat.kind == ChatKind::Channel),
            linked: self.linked_to(profile.peer).is_some(),
            may_manage: self.may_manage(profile.peer),
            room: chat.is_some_and(|chat| chat.room != 0 || chat.power.calls),
            // The button is not for the own channel, though the menu has it.
            gifts: self.gift_takes(profile) && !chat.is_some_and(|chat| chat.power.owner),
        })
    }

    pub fn profile_act(&mut self, act: Act, event: &ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((peer, user)) = self.profile.as_ref().map(|profile| (profile.peer, profile.user)) else { return };
        let topic = self.profile.as_ref().map(|profile| profile.topic).filter(|topic| *topic != 0);
        match act {
            Act::Manage if topic.is_some() => self.topic_ask(peer, topic, window, cx),
            Act::Mute if topic.is_some() => {
                let at = event.position();
                self.forums.menu = topic.map(|topic| (peer, topic, at));
                self.mute_open((peer, topic), at, cx);
            }
            Act::Photo => self.face_ask(Whose::default(), event.position(), cx),
            Act::Story => self.new_story(window, cx),
            Act::Edit => self.profile_edit(window, cx),
            Act::Message => {
                self.section_forward();
                self.open_peer(peer, window, cx)
            }
            Act::Join => self.profile_join(peer, cx),
            Act::Unmute => {
                self.set_muted(peer, false, cx);
                self.notify_user(t("own_notifications_are_on").into(), cx);
            }
            Act::Mute => {
                let at = event.position();
                self.open_chat_menu(peer, at, cx);
                self.mute_open((peer, None), at, cx);
            }
            Act::Call => self.open_call(user, cx),
            Act::Discuss | Act::Channel => self.open_linked(peer, window, cx),
            Act::Manage => self.ask_manage(peer, manage::Page::Main, window, cx),
            Act::VideoChat | Act::LiveStream => self.press_room_button(peer, window, cx),
            Act::Gift => self.gift_shop(user, window, cx),
            Act::Report => self.report(peer, Vec::new(), 0, String::new(), String::new(), window, cx),
            Act::Leave => self.ask(Dialog::Leave { chat: peer }, window, cx),
        }
    }

    fn profile_edit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_menu = None;
        self.open_settings(window, cx);
        self.turn_to(crate::settings::window::Page::Account, window, cx);
    }

    fn profile_join(&mut self, chat: i64, cx: &mut Context<Self>) {
        self.join(chat, cx);
        if self.td.is_none()
            && let Some(chat) = self.chat_mut(chat)
        {
            chat.joined = true;
        }
        cx.notify();
    }

    /// The words for blocking somebody or taking that back
    pub fn block_words(&self, user: i64, blocked: bool) -> &'static str {
        let bot = self.people.get(&user).is_some_and(|person| person.bot);
        t(match (bot, blocked) {
            (true, true) => "lng_profile_restart_bot",
            (true, false) => "lng_profile_block_bot",
            (false, true) => "lng_profile_unblock_user",
            (false, false) => "lng_profile_block_user",
        })
    }

    pub fn press_block(&mut self, user: i64, blocked: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_menu = None;
        let bot = self.people.get(&user).is_some_and(|person| person.bot);
        match (blocked, bot) {
            (true, false) => self.set_blocked(user, false, cx),
            (true, true) => self.restart_blocked_bot(user, cx),
            // Telegram Desktop does not even ask about a bot.
            (false, true) => self.ask(Dialog::Block { user }, window, cx),
            (false, false) => self.ask_block(user, false, window, cx),
        }
    }

    /// PeerMenuUnblockUserWithBotRestart
    fn restart_blocked_bot(&mut self, bot: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return self.set_blocked(bot, false, cx) };
        if let Some(profile) = self.profile.as_mut().filter(|profile| profile.user == bot) {
            profile.blocked = false;
        }
        cx.notify();
        self.attempt(t("own_could_not_start_2"), cx, async move {
            let sender = enums::MessageSender::User(types::MessageSenderUser { user_id: bot });
            functions::set_message_sender_block_list(sender, None, client).await?;
            functions::send_bot_start_message(bot, bot, String::new(), client).await.map(|_| ())
        });
    }

    /// `strange` when it is asked above the chat with somebody unknown: then
    /// the chat may go too.
    pub fn ask_block(&mut self, user: i64, strange: bool, window: &mut Window, cx: &mut Context<Self>) {
        let spam = self.people_chat(user).and_then(|id| self.chat(id)?.offer.clone()).is_some_and(|offer| offer.spam());
        let block = Block {
            user,
            spam: spam.then_some(true),
            clear: strange.then_some(true),
            scale: window.scale_factor(),
        };
        self.ask(Dialog::Contacts(Contacts::Block(block)), window, cx);
    }

    pub fn block_box(&self, block: Block, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        let check = |id, words, on: Option<bool>, of: fn(&mut Block) -> &mut Option<bool>| {
            on.map(|on| {
                checkbox(id, t(words).into(), on, block.scale).on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Dialog::Contacts(Contacts::Block(block))) = &mut this.dialog {
                        *of(block) = Some(!on);
                    }
                    cx.notify();
                }))
            })
        };
        let words = tf("lng_blocked_list_confirm_text", &[("name", &self.chat_name(block.user))]);
        let body = label(&words)
            .children(check("block-spam", "lng_report_spam", block.spam, |block| &mut block.spam))
            .children(check("block-clear", "lng_blocked_list_confirm_clear", block.clear, |block| &mut block.clear));
        (t("lng_profile_block_user"), body, t("lng_blocked_list_confirm_ok"))
    }

    pub fn do_block(&mut self, block: Block, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        let Block { user, spam, clear, .. } = block;
        let chat = self.people_chat(user);
        let clear = clear == Some(true);
        let Some(client) = self.client() else { return self.blocked(user, chat, clear, cx) };
        let spam = chat.filter(|_| spam == Some(true));
        cx.spawn(async move |this, cx| {
            // Before the rest, while the bar above the chat allows it. Whoever
            // is not reported is blocked all the same.
            if let Some(chat) = spam {
                crate::people::strangers::report_spam(chat, client).await;
            }
            let sender = enums::MessageSender::User(types::MessageSenderUser { user_id: user });
            let done = functions::set_message_sender_block_list(sender, Some(enums::BlockList::Main), client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.blocked(user, chat, clear, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                }
            });
        })
        .detach();
    }

    /// Somebody is blocked now; `clear` deletes the chat with them.
    fn blocked(&mut self, user: i64, chat: Option<i64>, clear: bool, cx: &mut Context<Self>) {
        if let Some(chat) = chat.and_then(|id| self.chat_mut(id)) {
            chat.offer = None;
        }
        if let Some(profile) = self.profile.as_mut().filter(|profile| profile.user == user) {
            profile.blocked = true;
        }
        let name = self.chat_name(user);
        self.notify_user(tf("lng_new_contact_block_done", &[("user", &name)]), cx);
        if let Some(chat) = chat.filter(|_| clear) {
            self.erase_chat(chat, true, false, cx);
        }
        cx.notify();
    }

    /// The usual chat with a person, if there is one
    pub fn people_chat(&self, user: i64) -> Option<i64> {
        let usual = |chat: &&crate::telegram::model::Chat| chat.kind == ChatKind::Private && chat.secret.is_none();
        self.chats.iter().filter(usual).find(|chat| chat.peer == user).map(|chat| chat.id)
    }

    /// What the button with three dots shows.
    pub fn render_profile_menu(&self, at: Point<Pixels>, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        if self.media_menu_open() {
            return self.media_menu(at, scale, cx);
        }
        let profile = self.profile.as_ref()?;
        let (peer, user, blocked) = (profile.peer, profile.user, profile.blocked);
        let person = self.people.get(&user).filter(|_| user != self.me && self.is_person(peer));
        let chat = self.chat(peer);
        let channel = chat.is_some_and(|chat| chat.kind == ChatKind::Channel);
        let either = |channel_words, other| t(if channel { channel_words } else { other });
        let mut items = Vec::new();
        type Press = Box<dyn Fn(&mut Rustgram, &mut Window, &mut Context<Rustgram>)>;
        let mut add = |id: &'static str, icon: &'static str, words: &'static str, press: Press| {
            items.push(menu_item(id, icon, words, scale).on_click(cx.listener(move |this, _, window, cx| {
                this.profile_menu = None;
                press(this, window, cx);
                cx.notify();
            })));
        };
        let ask = |dialog: Dialog| -> Press { Box::new(move |this, window, cx| this.ask(dialog.clone(), window, cx)) };
        let copy = |text: String, told: &'static str| -> Press {
            Box::new(move |this, _, cx| {
                crate::app::hidden::copy(cx, ClipboardItem::new_string(text.clone()));
                this.notify_user(told.into(), cx);
            })
        };
        if let Some(person) = person {
            if person.contact {
                let press: Press = Box::new(move |this, window, cx| this.ask_contact_name(user, window, cx));
                add("menu-rename", "menu_edit", t("lng_info_edit_contact"), press);
            } else if !person.bot {
                let words = t("lng_info_add_as_contact");
                add("menu-contact", "menu_invite", words, Box::new(move |this, window, cx| this.ask_contact(user, window, cx)));
            }
            if person.edited {
                let press: Press = Box::new(move |this, window, cx| this.ask_own_bot(user, window, cx));
                add("menu-own-bot", "menu_manage", t("lng_manage_bot_title"), press);
            }
            if person.joins {
                let press: Press = Box::new(move |this, window, cx| {
                    this.ask_add_bot(user, String::new(), (Scope::All, None), window, cx)
                });
                add("menu-add-bot", "menu_groups_create", t("lng_profile_add_bot_as_admin"), press);
            }
            if !person.phone.is_empty() {
                add("menu-share", "menu_share", t("lng_info_share_contact"), ask(Dialog::Pick { user }));
            }
            let secret = chat.is_some_and(|chat| chat.secret.is_some());
            if !secret && self.may_be_secret(user) {
                let start = crate::chats::secret::Ask::Start { user };
                let press: Press = Box::new(move |this, window, cx| this.ask_secret(start, window, cx));
                add("menu-secret", "menu_lock", t("own_start_a_secret_chat"), press);
            }
        }
        if chat.is_some_and(|chat| chat.power.invite) {
            let page: Press = Box::new(move |this, window, cx| this.ask_adding(peer, window, cx));
            add("menu-members", "menu_invite", t("lng_profile_add_participant"), page);
        }
        if self.gift_takes(profile) {
            let press: Press = Box::new(move |this, window, cx| this.gift_shop(user, window, cx));
            add("menu-gift", "menu_gift_premium", t("lng_profile_gift_premium"), press);
        }
        if self.has_stats(peer) {
            let press: Press = Box::new(move |this, window, cx| this.ask_stats(peer, None, window, cx));
            add("menu-stats", "menu_stats", t("lng_stats_title"), press);
        }
        if self.may_manage(peer) {
            let press: Press = Box::new(move |this, window, cx| this.ask_manage(peer, manage::Page::Main, window, cx));
            add("menu-manage", "menu_manage", either("lng_manage_channel_title", "lng_manage_group_title"), press);
        }
        if self.linked_to(peer).is_some() {
            let icon = if channel { "menu_discussion" } else { "menu_channel" };
            let words = either("lng_profile_view_discussion", "lng_profile_view_channel");
            add("menu-linked", icon, words, Box::new(move |this, window, cx| this.open_linked(peer, window, cx)));
        }
        if self.letters.to(peer).is_some() {
            let words = if chat.is_some_and(|chat| chat.manages) { t("lng_manage_monoforum") } else { t("own_message_the_channel") };
            let press: Press = Box::new(move |this, window, cx| this.write_channel(peer, window, cx));
            add("menu-letters", "menu_chat_bubble", words, press);
        }
        if self.may_export(peer) {
            let words = either("lng_profile_export_channel", "lng_profile_export_chat");
            let what = crate::export::What::Chat { chat: peer, topic: None };
            let press: Press = Box::new(move |this, window, cx| this.export_ask(what, window, cx));
            add("menu-export", "menu_export", words, press);
        }
        if chat.is_some_and(|chat| !chat.lists.is_empty()) && !self.folders.is_empty() {
            add("menu-folder", "menu_add_to_folder", t("lng_filters_menu_add"), ask(Dialog::ToFolder { chat: peer }));
        }
        let link = profile.lines.iter().find_map(|(value, _)| match value.strip_prefix('@') {
            Some(name) => Some(format!("https://t.me/{name}")),
            None => value.starts_with("https://t.me/").then(|| value.clone()),
        });
        if let Some(link) = link {
            add("menu-link", "menu_link", t("lng_context_copy_link"), copy(link, t("lng_username_copied")));
        }
        add("menu-id", "menu_copy", t("own_copy_the_id"), copy(user.to_string(), t("own_copied")));
        if let Some(chat) = chat.filter(|chat| chat.kind != ChatKind::Private) {
            if !chat.power.owner {
                let press: Press = Box::new(move |this, window, cx| {
                    this.report(peer, Vec::new(), 0, String::new(), String::new(), window, cx)
                });
                add("menu-report", "menu_report", t("lng_report_spam_ok"), press);
            }
            if chat.joined {
                let words = either("lng_profile_leave_channel", "lng_profile_leave_group");
                add("menu-leave", "menu_leave", words, ask(Dialog::Leave { chat: peer }));
            } else {
                let press: Press = Box::new(move |this, _, cx| this.profile_join(peer, cx));
                add("menu-join", "menu_invite", t("lng_profile_action_short_join"), press);
            }
        }
        if let Some(person) = person {
            let icon = match (person.bot, blocked) {
                (true, true) => "menu_restore",
                _ => "menu_block",
            };
            let press: Press = Box::new(move |this, window, cx| this.press_block(user, blocked, window, cx));
            add("menu-block", icon, self.block_words(user, blocked), press);
            if person.contact {
                add("menu-drop", "menu_delete", t("lng_info_delete_contact"), ask(Dialog::RemoveContact { user }));
            }
        }
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.profile_menu = None;
                cx.notify();
            }),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_buttons_follow_the_kind_of_the_chat() {
        let person = Place { person: true, known: true, ..Place::default() };
        assert_eq!(acts(&person), [Act::Message, Act::Mute, Act::Call]);
        assert_eq!(acts(&Place { bot: true, ..person.clone() }), [Act::Message, Act::Mute]);
        assert_eq!(acts(&Place { gone: true, ..person.clone() }), [Act::Message, Act::Mute]);
        assert_eq!(acts(&Place { own: true, ..person }), [Act::Photo, Act::Story, Act::Edit]);
        let group = Place { known: true, joined: true, muted: true, ..Place::default() };
        assert_eq!(acts(&group), [Act::Unmute, Act::Leave]);
        assert_eq!(acts(&Place { may_manage: true, room: true, ..group.clone() }), [Act::Unmute, Act::Manage, Act::VideoChat]);
        // One who has not joined cannot leave, but can complain.
        let far = Place { joined: false, channel: true, ..group.clone() };
        assert_eq!(acts(&far), [Act::Join, Act::Unmute, Act::Report]);
        assert_eq!(acts(&Place { linked: true, channel: true, ..group }), [Act::Unmute, Act::Discuss, Act::Leave]);
    }
}
