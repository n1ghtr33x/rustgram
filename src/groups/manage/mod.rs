//! Groups and channels: running them.

use crate::{
    kit::boxes::Dialog,
    kit::input::{InputEvent, TextInput},
    kit::lang::{t, tf},
    people::names::Names,
    telegram::model::{self, ChatKind},
    telegram::td::CHANNELS,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{
    Context, Div, Entity, Pixels, Point, Window, div, prelude::*, px,
};
use std::{collections::HashMap, rc::Rc};
use tdlib_rs::{
    enums::{
        self, BasicGroupFullInfo, ChatMemberStatus as Status, ChatMembers, MessageSender, SupergroupFullInfo,
    },
    functions,
    types::{self, ChatAdministratorRights as Rights, ChatPermissions},
};

mod crew;
mod discussion;
mod extra;
mod joining;
mod kind;
mod links;
mod members;
mod moderate;
mod pages;
mod reactions;
mod rights;
mod sure;

pub use crew::*;
pub use extra::*;
pub use kind::*;
pub use links::*;
pub use members::*;
pub use moderate::*;
pub use pages::high;
pub use reactions::*;
pub use rights::*;

/// The sign of a chosen row, at its end
pub fn mark() -> Div {
    div()
        .flex_none()
        .size(px(20.))
        .rounded_full()
        .bg(c("windowBgActive"))
        .text_color(c("windowFgActive"))
        .text_size(px(12.))
        .flex()
        .items_center()
        .justify_center()
        .child("✓")
}

/// What the user may do in a group or channel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Power {
    pub owner: bool,
    /// Writing posts in a channel
    pub post: bool,
    pub info: bool,
    pub invite: bool,
    pub ban: bool,
    pub promote: bool,
    pub topics: bool,
    pub calls: bool,
    /// Deleting the messages of others
    pub erase: bool,
}

impl Power {
    pub const ALL: Self = Self {
        owner: true,
        post: true,
        info: true,
        invite: true,
        ban: true,
        promote: true,
        topics: true,
        calls: true,
        erase: true,
    };

    pub fn of(status: &Status) -> Self {
        match status {
            Status::Creator(_) => Self::ALL,
            Status::Administrator(admin) => {
                let types::ChatAdministratorRights {
                    can_post_messages: post,
                    can_change_info: info,
                    can_invite_users: invite,
                    can_restrict_members: ban,
                    can_promote_members: promote,
                    can_manage_topics: topics,
                    can_manage_video_chats: calls,
                    can_delete_messages: erase,
                    ..
                } = admin.rights;
                Self { owner: false, post, info, invite, ban, promote, topics, calls, erase }
            }
            _ => Self::default(),
        }
    }
}

/// boxWideWidth
pub const WIDTH: f32 = 364.;
/// The delays that Telegram has
const SLOW: [i32; 8] = [0, 5, 10, 30, 60, 300, 900, 3600];
const DAY: i32 = 86400;

/// What is known about a group or channel beyond its messages
#[derive(Default)]
pub struct Known {
    ready: bool,
    /// The question that this is the answer to. A later one is never replaced
    /// by the answer to an earlier one.
    number: u64,
    about: String,
    pub slow: i32,
    signs: bool,
    /// Whether the names under the posts lead to those who wrote them
    authors: bool,
    pub permissions: ChatPermissions,
    /// The links that let people in, by those who have made them
    links: HashMap<i64, Links>,
    /// The other admins who have made links, with how many
    makers: Vec<(i64, i32)>,
    /// The last of those who have asked to be let in
    asking: Vec<i64>,
    /// How many admins, restricted people, removed ones and members Telegram
    /// has counted
    counts: [i32; 4],
    /// Whether everybody has to be let into the group
    approval: bool,
    names: Names,
    /// The name that the user has chosen, and not bought
    own_name: String,
    /// How many boosts lift the restrictions from who gave them, or zero
    boosts: i32,
    pub statuses: HashMap<i64, Status>,
    /// Who has made somebody an admin, or restricted them, and when
    pub made: HashMap<i64, (i64, i64)>,
    /// How many custom reactions its level allows a channel
    customs: i32,
    pub extra: Extra,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Main,
    /// Who can find the chat, come in and write
    Kind,
    /// The chats whose public links could be given up
    TooMany,
    Reactions,
    /// The group where a channel is discussed, and making one
    Discussion,
    NewGroup,
    /// The sticker set of a group
    Stickers,
    Permissions,
    Admin(i64),
    Limit(i64),
    /// A list of people, and choosing somebody for it
    Crew(Role),
    Choose(Role),
    /// The links of the user, those of another admin, and one of them
    Links,
    Others(i64),
    Link,
    /// Whether it was opened over the page of that link, not from a list
    EditLink(bool),
    /// What to do about those who wrote something bad
    Moderate,
    /// The name of a topic
    Topic(Option<i32>),
}

impl Page {
    /// Whom the page is about
    fn person(self) -> Option<i64> {
        match self {
            Self::Admin(id) | Self::Limit(id) => Some(id),
            _ => None,
        }
    }
}

type Answer = dyn Fn(&mut Rustgram, bool, &mut Window, &mut Context<Rustgram>);

/// A question about what was chosen on a page
#[derive(Clone)]
struct Quest {
    title: &'static str,
    words: String,
    action: &'static str,
    /// Another way to go on
    other: Option<&'static str>,
    /// Gets whether the main button was pressed
    then: Rc<Answer>,
}

/// What was typed or chosen on a page and not saved yet, while a page that it
/// leads to is open
#[derive(Clone, Default)]
struct Kept {
    /// The name and the description
    words: Option<(String, String)>,
    /// What members may do, with the boosts and the delay
    rights: Option<(ChatPermissions, i32, i32)>,
}

/// A box about a group or channel. It stays open until Telegram has agreed.
#[derive(Clone)]
pub struct Manage {
    pub chat: i64,
    pub page: Page,
    /// The page that the box was opened with: nothing is behind it
    root: Page,
    /// The page that somebody or a link was chosen on
    from: Option<Page>,
    pub first: Entity<TextInput>,
    second: Entity<TextInput>,
    permissions: ChatPermissions,
    rights: Rights,
    /// How long a restriction lasts, or a Unix time when it ends, or zero
    until: i64,
    /// The flags that are shown one by one
    unfolded: Vec<&'static str>,
    boosts: i32,
    slow: i32,
    kept: Box<Kept>,
    kind: Kind,
    crew: Crew,
    draft: Draft,
    /// The link that the page is about
    chosen: String,
    /// The link whose menu is open, and where
    menu: Option<(String, Point<Pixels>)>,
    /// Chats with public links, and how many there may be
    public: Option<(Vec<i64>, i32)>,
    moderate: Box<Moderate>,
    reactions: Allowed,
    grid: gpui::ListState,
    quest: Option<Box<Quest>>,
    error: Option<String>,
    busy: bool,
    /// How high the page may be in this window
    high: f32,
    /// Tells an answer for this box from one for an earlier box
    number: u64,
}

/// What is asked about once more
#[derive(Clone)]
pub enum Sure {
    /// Hiding when the user was seen, which hides it of others too
    HideSeen(crate::settings::window::Access),
    /// Removing a member
    Kick { chat: i64, user: i64 },
    /// Letting somebody who was removed or restricted come and write again
    Unban { chat: i64, user: i64 },
    DropChat { chat: i64 },
    DropTopic { chat: i64, id: i32 },
    /// Letting in, or turning away, everybody who wants to join
    Everybody { chat: i64, approve: bool },
    /// Unpinning all messages of a chat
    UnpinAll { chat: i64 },
    /// Deleting a sticker set of the user
    DropSet { name: String },
    DropSticker { file: i32 },
    /// Forgetting the recent emoji, archiving or removing sets
    Stickers(crate::stickers::ask::Ask),
    UnpinTopic { chat: i64, id: i32 },
    /// Deleting a story album, not its stories
    DropAlbum { id: i32 },
    /// Emptying the list of calls
    DropCalls { revoke: bool },
    /// Marking every chat of a folder as read
    ReadAll { folder: i32 },
    /// Deleting what was written from one day to another
    Days { chat: i64, from: i64, to: i64, revoke: bool },
}

fn user(id: i64) -> MessageSender {
    MessageSender::User(types::MessageSenderUser { user_id: id })
}

fn explain(message: &str) -> String {
    let known = [
        ("USERNAME_OCCUPIED", "lng_create_channel_link_occupied"),
        ("USERNAME_INVALID", "lng_create_channel_link_invalid"),
        ("USERNAME_PURCHASE", "own_manage_name_on_sale"),
        ("ADMIN_PUBLIC_TOO_MUCH", "own_manage_many_links"),
        ("PRIVACY_RESTRICTED", "lng_cant_invite_privacy"),
        ("NOT_MUTUAL_CONTACT", "lng_failed_add_not_mutual"),
        ("USER_BLOCKED", "lng_cant_invite_banned"),
        ("USER_KICKED", "lng_cant_invite_banned"),
        ("USER_ADMIN_INVALID", "lng_error_user_admin_invalid"),
        ("ADMINS_TOO_MUCH", "lng_error_admin_limit"),
        ("USERS_TOO_MUCH", "lng_group_full"),
        ("CHANNELS_TOO_MUCH", "own_manage_many_groups"),
        ("USER_RESTRICTED", "lng_cant_do_this"),
        ("RIGHT_FORBIDDEN", "own_manage_no_right"),
        ("ADMIN_REQUIRED", "own_manage_no_right"),
        ("not enough rights", "own_manage_no_right"),
        ("Not enough rights", "own_manage_no_right"),
        ("Too Many Requests", "own_manage_wait"),
    ];
    let found = known.iter().find(|(part, _)| message.contains(part));
    found.map_or_else(|| tf("own_did_not_work", &[("reason", message)]), |(_, key)| t(key).into())
}

/// Most settings need a supergroup, so Telegram turns a small group into one.
pub async fn lift(chat: i64, client: i32) -> Result<i64, types::Error> {
    if chat < CHANNELS {
        return Ok(chat);
    }
    let enums::Chat::Chat(raised) =
        functions::upgrade_basic_group_chat_to_supergroup_chat(chat, client).await?;
    Ok(raised.id)
}

/// Asks Telegram for everything about a group or channel, and for its public
/// name.
async fn read_known(chat: i64, me: i64, owner: bool, client: i32) -> (Known, Option<String>) {
    let mut known = Known { ready: true, ..Known::default() };
    if let Ok(enums::Chat::Chat(raw)) = functions::get_chat(chat, client).await {
        known.extra.read(&raw);
        known.permissions = raw.permissions;
        known.asking = raw.pending_join_requests.map(|asks| asks.user_ids).unwrap_or_default();
    }
    let (mut primary, mut found, mut public) = (None, Vec::new(), None);
    if chat < CHANNELS {
        let id = CHANNELS - chat;
        if let Ok(enums::Supergroup::Supergroup(group)) = functions::get_supergroup(id, client).await {
            (known.signs, known.authors) = (group.sign_messages, group.show_message_sender);
            known.extra.translate = group.has_automatic_translation;
            known.approval = group.join_by_request;
            known.extra.members = group.join_to_send_messages;
            if group.is_channel
                && let Ok(enums::ChatBoostLevelFeatures::ChatBoostLevelFeatures(level)) =
                    functions::get_chat_boost_level_features(true, group.boost_level, client).await
            {
                known.customs = level.custom_emoji_reaction_count;
            }
            let names = group.usernames.as_ref();
            known.names = names.map(Names::read).unwrap_or_default();
            known.own_name = names.map(|names| names.editable_username.clone()).unwrap_or_default();
            public = Some(known.names.active.first().cloned().unwrap_or_default());
        }
        if let Ok(SupergroupFullInfo::SupergroupFullInfo(info)) = functions::get_supergroup_full_info(id, client).await {
            known.extra.read_full(&info);
            known.counts = [info.administrator_count, info.restricted_count, info.banned_count, info.member_count];
            known.boosts = info.unrestrict_boost_count;
            (known.about, known.slow, primary) = (info.description, info.slow_mode_delay, info.invite_link);
            if info.can_get_members
                && let Ok(ChatMembers::ChatMembers(list)) =
                    functions::get_supergroup_members(id, None, 0, 200, client).await
            {
                found = list.members;
            }
        }
    } else if let Ok(BasicGroupFullInfo::BasicGroupFullInfo(info)) =
        functions::get_basic_group_full_info(-chat, client).await
    {
        (known.about, primary, found) = (info.description, info.invite_link, info.members);
    }
    known.statuses = users(&found).collect();
    known.made = found.iter().filter_map(made_member).collect();
    if let Ok(enums::ChatMember::ChatMember(own)) = functions::get_chat_member(chat, user(me), client).await {
        known.statuses.insert(me, own.status);
    }
    let mut own = Links { list: primary.into_iter().collect(), ..Links::default() };
    if let Ok((more, count)) = links_part(chat, me, false, None, client).await {
        own.end = more.len() as i32 >= count;
        for link in more.into_iter().filter(|link| !link.is_revoked) {
            if own.list.iter().all(|other| other.invite_link != link.invite_link) {
                own.list.push(link);
            }
        }
    } else {
        own.end = true;
    }
    own.gone = links_part(chat, me, true, None, client).await.map(|(gone, _)| gone).unwrap_or_default();
    known.links.insert(me, own);
    if owner {
        known.makers = link_makers(chat, me, client).await;
    }
    (known, public)
}

impl Known {
    /// Whether the answer to the question `number` comes too late
    fn newer(&self, number: u64) -> bool {
        self.ready && self.number > number
    }
}

impl Rustgram {
    /// A number for a question or a box, which nothing else in the app has
    pub fn next_number(&mut self) -> u64 {
        self.manage_number += 1;
        self.manage_number
    }

    pub fn manage(&mut self) -> Option<&mut Manage> {
        self.open_box(|dialog| match dialog {
            Dialog::Manage(manage) => Some(manage),
            _ => None,
        })
    }

    pub fn is_channel(&self, chat: i64) -> bool {
        self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Channel)
    }

    pub fn may_manage(&self, chat: i64) -> bool {
        self.chat(chat).is_some_and(|chat| {
            let power = chat.power;
            chat.joined && (power.owner || power.info || power.invite || power.ban || power.promote)
        })
    }

    pub fn ask_manage(&mut self, chat: i64, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.manage_open(chat, page, String::new(), None, window, cx);
    }

    /// Opens a page about the link `chosen`, which `from` led to.
    fn manage_open(
        &mut self,
        chat: i64,
        page: Page,
        chosen: String,
        from: Option<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match page {
            Page::Stickers => self.show_own_sets(cx),
            Page::Discussion => self.load_discussions(cx),
            Page::Reactions => self.panel_load(cx),
            _ => {}
        }
        let root = self.manage().map_or(page, |old| old.root);
        let mut kept = Box::<Kept>::default();
        if let Some(old) = self.manage().filter(|old| old.chat == chat) {
            kept = old.kept.clone();
            match old.page {
                Page::Main => kept.words = Some((old.first.read(cx).text().into(), old.second.read(cx).text().into())),
                Page::Permissions if page != Page::Main => {
                    kept.rights = Some((old.permissions.clone(), old.boosts, old.slow));
                }
                _ => {}
            }
        }
        let known = self.known.get(&chat);
        let title = self.chat(chat).map(|chat| chat.title.clone()).unwrap_or_default();
        let mut permissions = known.map(|known| known.permissions.clone()).unwrap_or_default();
        let channel = self.is_channel(chat);
        let (mut boosts, mut slow) = known.map_or((0, 0), |known| (known.boosts, known.slow));
        if page == Page::Permissions
            && let Some(rights) = kept.rights.take()
        {
            (permissions, boosts, slow) = rights;
        }
        let own_name = known.map(|known| known.own_name.clone()).unwrap_or_default();
        let about = known.map(|known| known.about.clone()).unwrap_or_default();
        let none = || ("", String::new());
        let (first, second) = match page {
            Page::Main => {
                let (title, about) = kept.words.take().unwrap_or((title, about));
                let hint = if channel { "lng_dlg_new_channel_name" } else { "lng_dlg_new_group_name" };
                ((t(hint), title), (t("lng_create_group_description"), about))
            }
            Page::NewGroup => ((t("lng_dlg_new_group_name"), format!("{title} Chat")), none()),
            Page::Kind => (("", own_name), none()),
            Page::Admin(_) => ((t("lng_admin_badge"), String::new()), none()),
            Page::Crew(_) | Page::Choose(_) => ((t("lng_dlg_filter"), String::new()), none()),
            Page::EditLink(_) => {
                ((t("lng_group_invite_label_header"), String::new()), (t("lng_group_invite_custom_limit"), String::new()))
            }
            Page::Topic(id) => {
                let name = id.and_then(|id| self.forums.topic(chat, id)).map(|topic| topic.name.clone());
                ((t("lng_forum_topic_title"), name.unwrap_or_default()), none())
            }
            _ => (none(), none()),
        };
        let field = |(hint, text): (&'static str, String), window: &mut Window, cx: &mut Context<Self>| {
            let field = cx.new(|cx| TextInput::new(hint, cx));
            field.update(cx, |field, cx| field.set(&text, cx));
            cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
                InputEvent::Submitted => this.submit_manage(window, cx),
                InputEvent::Changed => this.manage_typed(cx),
                _ => {}
            })
            .detach();
            field
        };
        let first = field(first, window, cx);
        let second = field(second, window, cx);
        let number = self.next_number();
        let manage = Manage {
            chat,
            page,
            root,
            from,
            first,
            second,
            permissions,
            rights: Rights::default(),
            until: 0,
            unfolded: Vec::new(),
            boosts,
            slow,
            kept,
            kind: self.kind_of(chat),
            crew: Crew::default(),
            draft: Draft::default(),
            chosen,
            menu: None,
            public: None,
            moderate: Default::default(),
            reactions: self.known.get(&chat).map(|known| known.extra.reactions.clone()).unwrap_or_default(),
            grid: gpui::ListState::new(0, gpui::ListAlignment::Top, px(200.)),
            quest: None,
            error: None,
            busy: false,
            high: pages::high(window),
            number,
        };
        self.ask(Dialog::Manage(manage), window, cx);
        if chat != 0 && !self.known.get(&chat).is_some_and(|known| known.ready) {
            self.load_known(chat, cx);
        }
        if matches!(page, Page::Crew(_) | Page::Choose(_)) {
            self.load_crew(cx);
        }
        if let Some(id) = page.person() {
            self.fill_person(cx);
            self.load_person(chat, id, cx);
        }
    }

    /// Shows in the box about somebody what they are.
    fn fill_person(&mut self, cx: &mut Context<Self>) {
        let Some((chat, id)) = self.manage().and_then(|manage| Some((manage.chat, manage.page.person()?))) else { return };
        let known = self.known.get(&chat);
        let small = self.td.is_some() && chat >= CHANNELS;
        let mut rights = first_rights(self.is_channel(chat), small);
        let mut permissions = known.map(|known| known.permissions.clone()).unwrap_or_default();
        let (mut until, mut title) = (0, String::new());
        match known.and_then(|known| known.statuses.get(&id)).cloned() {
            Some(Status::Administrator(admin)) => (rights, title) = (admin.rights, admin.custom_title),
            Some(Status::Restricted(limit)) => {
                (permissions, until) = (limit.permissions, limit.restricted_until_date as i64);
            }
            _ => {}
        }
        let Some(manage) = self.manage() else { return };
        (manage.rights, manage.permissions, manage.until) = (rights, permissions, until);
        manage.first.clone().update(cx, |field, cx| field.set(&title, cx));
    }

    /// Asks what somebody is in a chat by now, and who has made them that. A
    /// box about them waits for it: what is saved starts from what they are.
    pub fn load_person(&mut self, chat: i64, id: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let of = |manage: &&mut Manage| manage.chat == chat && manage.page.person() == Some(id);
        let number = self.manage().filter(of).map(|manage| {
            manage.busy = true;
            manage.number
        });
        cx.spawn(async move |this, cx| {
            let found = functions::get_chat_member(chat, user(id), client).await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(enums::ChatMember::ChatMember(member)) => {
                        let known = this.known.entry(chat).or_default();
                        known.statuses.insert(id, member.status);
                        known.made.insert(id, (member.inviter_user_id, member.joined_chat_date as i64));
                        if let Some(manage) = number.and_then(|number| this.manage_of(number)) {
                            manage.busy = false;
                            this.fill_person(cx);
                        }
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        // The box goes on waiting: nothing can be saved in it.
                        if let Some(manage) = number.and_then(|number| this.manage_of(number)) {
                            manage.error = Some(explain(&error.message));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Opens the menu of a member, which tells what they are by now.
    pub fn open_member_menu(&mut self, chat: i64, id: i64, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.member_menu = Some((chat, id, at));
        self.load_person(chat, id, cx);
        cx.notify();
    }

    /// Asks something in the box, which stays as it is under the question.
    /// `then` gets whether the main button was pressed or the other one.
    fn manage_quest(
        &mut self,
        title: &'static str,
        words: String,
        action: &'static str,
        cx: &mut Context<Self>,
        then: impl Fn(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    ) {
        if let Some(manage) = self.manage().filter(|manage| !manage.busy) {
            manage.error = None;
            manage.quest = Some(Box::new(Quest { title, words, action, other: None, then: Rc::new(then) }));
        }
        cx.notify();
    }

    /// Closing the box answers only the question in it.
    pub fn manage_answered(&mut self) -> bool {
        match &mut self.dialog {
            Some(Dialog::Manage(manage)) => manage.quest.take().is_some(),
            _ => false,
        }
    }

    fn manage_typed(&mut self, cx: &mut Context<Self>) {
        let Some(manage) = self.manage() else { return };
        manage.error = None;
        let (page, text) = (manage.page, manage.first.read(cx).text().trim().to_string());
        match page {
            Page::Kind => self.kind_typed(text, cx),
            Page::Crew(_) | Page::Choose(_) => self.crew_typed(text, cx),
            _ => cx.notify(),
        }
    }

    pub fn public_link(&self, chat: i64) -> String {
        match &self.td {
            Some(td) => td.usernames.get(&chat).cloned().unwrap_or_default(),
            None => self.demo_links.get(&chat).cloned().unwrap_or_default(),
        }
    }

    /// Everything about a group or channel that the boxes and its members show
    pub fn load_known(&mut self, chat: i64, cx: &mut Context<Self>) {
        let me = self.me;
        let Some(client) = self.client() else {
            self.make_up_known(chat);
            return self.put_known(chat, 0, None, cx);
        };
        let owner = self.chat(chat).is_some_and(|chat| chat.power.owner);
        let number = self.next_number();
        cx.spawn(async move |this, cx| {
            let known = read_known(chat, me, owner, client).await;
            let _ = this.update(cx, |this, cx| this.put_known(chat, number, Some(known), cx));
        })
        .detach();
    }

    /// Keeps what Telegram has told as an answer to the question `number`, and
    /// shows it where a box waits for it.
    fn put_known(&mut self, chat: i64, number: u64, found: Option<(Known, Option<String>)>, cx: &mut Context<Self>) {
        let mut first = true;
        if let Some((mut known, public)) = found {
            let old = self.known.remove(&chat).unwrap_or_default();
            if old.newer(number) {
                self.known.insert(chat, old);
                return;
            }
            (first, known.number) = (!old.ready, number);
            // Not everybody is in the answer: those who are looked at stay.
            let mut seen = Vec::new();
            if let Some(manage) = self.manage().filter(|manage| manage.chat == chat) {
                seen = manage.crew.statuses();
                seen.extend(manage.page.person().and_then(|id| Some((id, old.statuses.get(&id)?.clone()))));
            }
            for (id, status) in seen {
                known.statuses.entry(id).or_insert(status);
            }
            known.made = old.made.into_iter().chain(known.made).collect();
            if let (Some(td), Some(name)) = (&mut self.td, public) {
                match name.is_empty() {
                    true => drop(td.usernames.remove(&chat)),
                    false => drop(td.usernames.insert(chat, name)),
                }
            }
            self.known.insert(chat, known);
        }
        self.asks_faces(chat, cx);
        self.show_members(chat);
        // What has been typed or chosen in an open box stays.
        let kind = self.kind_of(chat);
        if let Some(known) = self.known.get(&chat).filter(|_| first) {
            let (about, name) = (known.about.clone(), known.own_name.clone());
            let (permissions, boosts, slow) = (known.permissions.clone(), known.boosts, known.slow);
            let reactions = known.extra.reactions.clone();
            if let Some(manage) = self.manage().filter(|manage| manage.chat == chat) {
                (manage.kind, manage.reactions) = (kind, reactions);
                if matches!(manage.page, Page::Permissions | Page::Moderate) {
                    (manage.permissions, manage.boosts, manage.slow) = (permissions, boosts, slow);
                }
                let filled = match manage.page {
                    Page::Main => Some((manage.second.clone(), about)),
                    Page::Kind => Some((manage.first.clone(), name)),
                    _ => None,
                };
                if let Some((field, text)) = filled {
                    field.update(cx, |field, cx| field.set(&text, cx));
                }
            }
        }
        if first {
            self.fill_person(cx);
        }
        cx.notify();
    }

    pub fn make_up_known(&mut self, chat: i64) {
        if self.known.get(&chat).is_some_and(|known| known.ready) {
            return;
        }
        let found = self.chat(chat);
        let owner = found.is_some_and(|chat| chat.power.owner);
        let channel = self.is_channel(chat);
        let mut people: Vec<i64> = match found {
            Some(found) if found.kind == ChatKind::Group => {
                found.messages.iter().map(|m| m.sender_id).filter(|id| *id > 0).collect()
            }
            Some(_) if owner => vec![21, 33, 47],
            _ => Vec::new(),
        };
        people.sort_unstable();
        people.dedup();
        let asks = found.is_some_and(|chat| chat.requests > 0);
        let mut statuses: HashMap<i64, Status> =
            people.iter().map(|id| (*id, Status::Member(Default::default()))).collect();
        if owner {
            statuses.insert(self.me, Status::Creator(Default::default()));
            if let Some(first) = people.iter().find(|id| **id != self.me) {
                let admin = types::ChatMemberStatusAdministrator {
                    can_be_edited: true,
                    rights: Rights { can_delete_messages: true, ..Default::default() },
                    ..Default::default()
                };
                statuses.insert(*first, Status::Administrator(admin));
            }
        }
        let mut name = |id: i64, name: &str| {
            let person = crate::people::profile::Person { name: name.into(), ..Default::default() };
            self.people.entry(id).or_insert(person);
            id
        };
        if owner {
            let limited = types::ChatMemberStatusRestricted {
                is_member: true,
                restricted_until_date: (model::now() + 3 * DAY as i64) as i32,
                permissions: ChatPermissions { can_send_photos: false, can_send_polls: false, ..everything() },
            };
            if !channel {
                statuses.insert(name(304, "Виктор Шумный"), Status::Restricted(limited));
            }
            statuses.insert(name(305, "Дешёвые окна"), Status::Banned(Default::default()));
        }
        let asking = match asks {
            true => vec![name(301, "Лена Котова"), name(302, "Тимур"), name(303, "Ника")],
            false => Vec::new(),
        };
        let now = model::now() as i32;
        let link = |url: &str, creator_user_id: i64| types::ChatInviteLink {
            invite_link: format!("https://t.me/+{url}"),
            creator_user_id,
            date: now - 9 * DAY,
            ..Default::default()
        };
        let other = *people.iter().find(|id| **id != self.me).unwrap_or(&21);
        let own = vec![
            types::ChatInviteLink { is_primary: true, member_count: 4, ..link("primer", self.me) },
            types::ChatInviteLink {
                name: "Для друзей".into(),
                member_limit: 10,
                member_count: 3,
                expiration_date: now + 5 * DAY,
                ..link("druzya", self.me)
            },
            types::ChatInviteLink {
                creates_join_request: true,
                pending_join_request_count: 3,
                ..link("zayavki", self.me)
            },
        ];
        let others = vec![
            types::ChatInviteLink { is_primary: true, member_count: 1, ..link("primer21", other) },
            types::ChatInviteLink { name: "Стенд".into(), expiration_date: now - DAY, ..link("stend", other) },
        ];
        let all = |list| Links { list, end: true, ..Links::default() };
        let mut links = HashMap::from([(self.me, all(own))]);
        let mut makers = Vec::new();
        if owner {
            links.insert(other, all(others));
            makers.push((other, 2));
        }
        let own_name = self.demo_links.get(&chat).cloned().unwrap_or_default();
        let names = Names { active: vec![own_name.clone(), format!("{own_name}_chat")], idle: vec!["rust_old".into()] };
        let names = if own_name.is_empty() { Names::default() } else { names };
        let permissions = everything();
        let made = Known {
            ready: true,
            permissions,
            links,
            makers,
            statuses,
            asking,
            names,
            own_name,
            customs: 2,
            ..Known::default()
        };
        self.known.insert(chat, made);
    }

    // What the boxes do

    fn manage_failed(&mut self, text: String, cx: &mut Context<Self>) {
        match self.manage() {
            Some(manage) => (manage.busy, manage.error) = (false, Some(text)),
            None => self.notify_user(text, cx),
        }
        cx.notify();
    }

    /// The box that asked for something, unless it is another one by now
    fn manage_of(&mut self, number: u64) -> Option<&mut Manage> {
        self.manage().filter(|manage| manage.number == number)
    }

    /// A refusal is shown in the box that asked. Without it, as a note.
    fn manage_refused(&mut self, number: u64, error: types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        let text = explain(&error.message);
        match self.manage_of(number).is_some() {
            true => self.manage_failed(text, cx),
            false => self.notify_user(text, cx),
        }
    }

    /// Waits for Telegram and then shows the next page, or closes the box. The
    /// work returns the chat, which is another one after a group was raised.
    pub fn act(
        &mut self,
        done: &'static str,
        next: Option<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
        work: impl Future<Output = Result<i64, types::Error>> + 'static,
    ) {
        let (me, client) = (self.me, self.client());
        let (chat, number) = match self.manage() {
            Some(manage) if manage.busy => return,
            Some(manage) => {
                (manage.busy, manage.error) = (true, None);
                (manage.chat, manage.number)
            }
            None => (0, 0),
        };
        let owner = self.chat(chat).is_some_and(|chat| chat.power.owner);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            // The next page shows what there is now, and this one too if only a
            // part of the work was done.
            let Ok(asked) = this.update(cx, |this, _| this.next_number()) else { return };
            let known = match (result.as_ref().ok().or(Some(&chat).filter(|chat| **chat != 0)), client) {
                (Some(id), Some(client)) => Some(read_known(*id, me, owner, client).await),
                _ => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                match result {
                    Ok(id) => {
                        this.put_known(id, asked, known, cx);
                        if this.manage_of(number).is_some() {
                            this.manage_next(id, next, window, cx);
                        }
                        if chat != 0 && id != chat && this.selected == Some(chat) {
                            this.open(id, window, cx);
                        }
                        if !done.is_empty() {
                            this.notify_user(done.into(), cx);
                        }
                    }
                    Err(error) => {
                        this.put_known(chat, asked, known, cx);
                        this.manage_refused(number, error, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// Goes to the page that follows a change. If it is open already, what was
    /// typed there stays.
    fn manage_next(&mut self, chat: i64, next: Option<Page>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(manage) = self.manage() else { return };
        manage.busy = false;
        match next {
            Some(page) if manage.page == page && manage.chat == chat => self.crew_again(cx),
            Some(page) => {
                let (chosen, from) = (manage.chosen.clone(), manage.from);
                self.manage_open(chat, page, chosen, from, window, cx)
            }
            None => self.close_box(|dialog| matches!(dialog, Dialog::Manage(_)), window, cx),
        }
        cx.notify();
    }

    /// The main button of the box, or Enter in a field
    pub fn submit_manage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(manage) = self.manage().filter(|manage| !manage.busy) else { return };
        if let Some(quest) = manage.quest.take() {
            cx.notify();
            return (quest.then)(self, true, window, cx);
        }
        let manage = manage.clone();
        // Nothing is saved over what has not come yet.
        if !self.manage_ready(&manage) {
            return;
        }
        let chat = manage.chat;
        let first = manage.first.read(cx).text().trim().to_string();
        let second = manage.second.read(cx).text().trim().to_string();
        let named = matches!(manage.page, Page::Main | Page::NewGroup | Page::Topic(_));
        if named && first.is_empty() {
            return self.manage_failed(t("own_manage_name_empty").into(), cx);
        }
        if named && first.chars().count() > 128 {
            return self.manage_failed(t("own_manage_name_long").into(), cx);
        }
        match manage.page {
            Page::Main => self.save_main(chat, first, second, window, cx),
            Page::Kind => self.save_kind(manage, window, cx),
            Page::Reactions => self.save_reactions(chat, manage.reactions, window, cx),
            Page::Permissions => self.save_permissions(manage, window, cx),
            Page::Admin(id) => self.save_admin(manage, id, window, cx),
            Page::Limit(id) => self.save_limit(manage, id, window, cx),
            Page::NewGroup => self.make_discussion(chat, first, window, cx),
            Page::EditLink(_) => self.save_link(manage, window, cx),
            Page::Moderate => self.do_moderate(manage, window, cx),
            Page::Topic(Some(id)) => self.save_topic(chat, id, first, window, cx),
            Page::Crew(role) => self.crew_enter(role, false, &first, window, cx),
            Page::Choose(role) => self.crew_enter(role, true, &first, window, cx),
            _ => {}
        }
    }

    fn save_main(&mut self, chat: i64, title: String, about: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.chat(chat).is_some_and(|chat| chat.power.info) {
            return;
        }
        let old = self.known.get(&chat).filter(|known| known.ready);
        // Without the old description it is not known what would be lost.
        let told = old.is_some_and(|known| known.about != about);
        let named = self.chat(chat).is_some_and(|chat| chat.title != title);
        let Some(client) = self.client() else {
            if let Some(chat) = self.chat_mut(chat) {
                chat.title = title;
            }
            if let Some(known) = self.known.get_mut(&chat) {
                known.about = about;
            }
            self.close_dialog(window, cx);
            return self.notify_user(t("own_manage_saved").into(), cx);
        };
        self.act(t("own_manage_saved"), None, window, cx, async move {
            if named {
                functions::set_chat_title(chat, title, client).await?;
            }
            if told {
                functions::set_chat_description(chat, about, client).await?;
            }
            Ok(chat)
        });
    }

    /// Names under the posts, and whether they lead to those who wrote them
    fn set_signs(&mut self, chat: i64, on: bool, authors: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            if let Some(known) = self.known.get_mut(&chat) {
                (known.signs, known.authors) = (on, authors);
            }
            return cx.notify();
        };
        self.act("", Some(Page::Main), window, cx, async move {
            functions::toggle_supergroup_sign_messages(CHANNELS - chat, on, authors, client).await?;
            Ok(chat)
        });
    }

    /// ToggleTopicsBox: whether the group has topics, and whether they are tabs
    fn set_forum(&mut self, chat: i64, on: bool, tabs: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            if let Some(chat) = self.chat_mut(chat) {
                chat.forum = on;
            }
            self.on_tabs(chat, on && tabs);
            return cx.notify();
        };
        self.act(t("own_manage_saved"), Some(Page::Main), window, cx, async move {
            let chat = lift(chat, client).await?;
            functions::toggle_supergroup_is_forum(CHANNELS - chat, on, tabs, client).await?;
            Ok(chat)
        });
    }

    fn save_topic(&mut self, chat: i64, id: i32, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            self.forums.make_up(chat, Some(id), name, 0);
            return self.close_dialog(window, cx);
        };
        let view = cx.weak_entity();
        let mut app = cx.to_async();
        self.act(t("own_manage_saved"), None, window, cx, async move {
            functions::edit_forum_topic(chat, id, name, false, 0, client).await?;
            let _ = view.update(&mut app, |this, cx| this.refresh_topic(chat, id, cx));
            Ok(chat)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn members_have_roles() {
        let member = Status::Member(Default::default());
        let admin = Status::Administrator(types::ChatMemberStatusAdministrator {
            custom_title: "модератор".into(),
            ..Default::default()
        });
        let owner = Status::Creator(Default::default());
        assert!(rank(Some(&owner)) < rank(Some(&admin)) && rank(Some(&admin)) < rank(Some(&member)));
        assert_eq!((role(Some(&owner)), role(Some(&admin))), ("владелец".into(), "модератор".into()));
        assert!(role(None).is_empty() && !is_member(&Status::Left) && is_member(&member));
        assert_eq!(Power::of(&member), Power::default());
        assert!(Power::of(&owner).owner);
    }

    #[test]
    fn an_earlier_question_does_not_undo_a_later_answer() {
        let known = |ready, number| Known { ready, number, ..Known::default() };
        assert!(known(true, 5).newer(4) && !known(true, 5).newer(6));
        // Only a part of it is known: people from the profile
        assert!(!known(false, 5).newer(4));
    }

    #[test]
    fn refusals_are_explained() {
        assert_eq!(explain("USERNAME_OCCUPIED"), t("lng_create_channel_link_occupied"));
        assert!(explain("SOMETHING").contains("SOMETHING"));
    }
}
