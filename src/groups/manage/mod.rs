//! Groups and channels: making them, and running them.

use crate::{
    kit::boxes::Dialog,
    kit::input::{InputEvent, TextInput},
    telegram::model::{self, ChatKind},
    telegram::td::CHANNELS,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{
    Context, Div, Entity, Window, div, prelude::*, px,
};
use std::collections::HashMap;
use tdlib_rs::{
    enums::{
        self, BasicGroupFullInfo, ChatInviteLinks, ChatMemberStatus as Status, ChatMembers, MessageSender, SupergroupFullInfo, SupergroupMembersFilter,
    },
    functions,
    types::{self, ChatAdministratorRights as Rights, ChatPermissions},
};

mod joining;
mod members;
mod pages;
mod sure;

pub use joining::*;
pub use members::*;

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

/// Yes or no, with a name for the user
type Flag<T> = (&'static str, fn(&mut T) -> &mut bool);

const PERMISSIONS: [Flag<ChatPermissions>; 14] = [
    ("Писать сообщения", |p| &mut p.can_send_basic_messages),
    ("Отправлять фото", |p| &mut p.can_send_photos),
    ("Отправлять видео", |p| &mut p.can_send_videos),
    ("Отправлять файлы", |p| &mut p.can_send_documents),
    ("Отправлять музыку", |p| &mut p.can_send_audios),
    ("Отправлять голосовые", |p| &mut p.can_send_voice_notes),
    ("Отправлять кружки", |p| &mut p.can_send_video_notes),
    ("Отправлять стикеры и GIF", |p| &mut p.can_send_other_messages),
    ("Показывать превью ссылок", |p| &mut p.can_add_link_previews),
    ("Создавать опросы", |p| &mut p.can_send_polls),
    ("Добавлять участников", |p| &mut p.can_invite_users),
    ("Закреплять сообщения", |p| &mut p.can_pin_messages),
    ("Менять название и фото", |p| &mut p.can_change_info),
    ("Создавать темы", |p| &mut p.can_create_topics),
];

const GROUP_RIGHTS: [Flag<Rights>; 9] = [
    ("Менять название и фото", |r| &mut r.can_change_info),
    ("Удалять сообщения", |r| &mut r.can_delete_messages),
    ("Блокировать участников", |r| &mut r.can_restrict_members),
    ("Приглашать по ссылке", |r| &mut r.can_invite_users),
    ("Закреплять сообщения", |r| &mut r.can_pin_messages),
    ("Управлять темами", |r| &mut r.can_manage_topics),
    ("Управлять видеочатами", |r| &mut r.can_manage_video_chats),
    ("Скрывать, что он админ", |r| &mut r.is_anonymous),
    ("Назначать админов", |r| &mut r.can_promote_members),
];

const CHANNEL_RIGHTS: [Flag<Rights>; 7] = [
    ("Менять название и фото", |r| &mut r.can_change_info),
    ("Публиковать записи", |r| &mut r.can_post_messages),
    ("Править чужие записи", |r| &mut r.can_edit_messages),
    ("Удалять чужие записи", |r| &mut r.can_delete_messages),
    ("Добавлять подписчиков", |r| &mut r.can_invite_users),
    ("Управлять трансляциями", |r| &mut r.can_manage_video_chats),
    ("Назначать админов", |r| &mut r.can_promote_members),
];

/// The delays that Telegram has
const SLOW: [(i32, &str); 8] = [
    (0, "Выключен"),
    (5, "5 секунд"),
    (10, "10 секунд"),
    (30, "30 секунд"),
    (60, "1 минута"),
    (300, "5 минут"),
    (900, "15 минут"),
    (3600, "1 час"),
];

const DAY: i32 = 86400;
const SPANS: [(i32, &str); 5] =
    [(0, "Навсегда"), (3600, "1 час"), (DAY, "1 день"), (7 * DAY, "Неделя"), (30 * DAY, "Месяц")];
const USES: [(i32, &str); 4] =
    [(0, "Без ограничений"), (1, "1 человек"), (10, "10 человек"), (100, "100 человек")];

/// Colours of new topics
const COLORS: [i32; 6] = [0x6FB9F0, 0xFFD67E, 0xCB86DB, 0x8EEE98, 0xFF93B2, 0xFB6F5F];

pub struct Link {
    url: String,
    primary: bool,
    /// Unix time, or zero
    until: i64,
    limit: i32,
    used: i32,
    /// Who follows it has to be let in.
    asks: bool,
}

/// Somebody who wants to join
struct Asking {
    user: i64,
    date: i64,
    bio: String,
}

/// What is known about a group or channel beyond its messages
#[derive(Default)]
pub struct Known {
    ready: bool,
    about: String,
    pub slow: i32,
    signs: bool,
    pub permissions: ChatPermissions,
    links: Vec<Link>,
    /// Links that no longer work
    pub revoked: Vec<String>,
    removed: Vec<i64>,
    asking: Vec<Asking>,
    /// Whether everybody has to be let into the public group
    approval: bool,
    pub statuses: HashMap<i64, Status>,
    pub extra: crate::groups::journal::Extra,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Create { channel: bool },
    /// People to add
    Add,
    Main,
    Public,
    Slow,
    Reactions,
    /// The group where a channel is discussed
    Discussion,
    /// The sticker set of a group
    Stickers,
    Permissions,
    Admin(i64),
    Limit(i64),
    Removed,
    Links,
    /// People who want to join
    Requests,
    /// A new topic, or another name for one
    Topic(Option<i32>),
}

/// A box about a group or channel. It stays open until Telegram has agreed.
#[derive(Clone)]
pub struct Manage {
    /// Zero for a new one
    pub chat: i64,
    pub page: Page,
    pub first: Entity<TextInput>,
    second: Entity<TextInput>,
    people: Vec<i64>,
    permissions: ChatPermissions,
    rights: Rights,
    span: i32,
    uses: i32,
    /// Whether who follows a new link has to be let in
    ask: bool,
    /// The link that is being changed
    editing: Option<String>,
    topics: bool,
    color: i32,
    pub reactions: crate::groups::journal::Allowed,
    error: Option<String>,
    busy: bool,
    /// Tells an answer for this box from one for an earlier box
    number: u64,
}

/// What is asked about once more
#[derive(Clone)]
pub enum Sure {
    /// Hiding when the user was seen, which hides it of others too
    HideSeen(crate::settings::window::Access),
    Ban { chat: i64, user: i64, erase: bool },
    /// Deleting everything a member has written
    Erase { chat: i64, user: i64 },
    Dismiss { chat: i64, user: i64 },
    DropChat { chat: i64 },
    DropTopic { chat: i64, id: i32 },
    Revoke { chat: i64, link: String, primary: bool },
    /// Letting in, or turning away, everybody who wants to join
    Everybody { chat: i64, approve: bool },
    /// Unpinning all messages of a chat
    UnpinAll { chat: i64 },
    /// Deleting a sticker set of the user
    DropSet { name: String, title: String },
    DropSticker { file: i32 },
    /// Forgetting a revoked link, or all of them
    DropRevoked { chat: i64, link: Option<String> },
    UnpinTopic { chat: i64, id: i32 },
    /// Deleting a story album, not its stories
    DropAlbum { id: i32, name: String },
    /// Emptying the list of calls
    DropCalls { revoke: bool },
    /// Marking every chat of a folder as read
    ReadAll { folder: i32 },
    /// Deleting what was written from one day to another
    Days { chat: i64, from: i64, to: i64, revoke: bool },
}

fn everything() -> ChatPermissions {
    let mut all = ChatPermissions::default();
    PERMISSIONS.iter().for_each(|(_, flag)| *flag(&mut all) = true);
    all
}

fn user(id: i64) -> MessageSender {
    MessageSender::User(types::MessageSenderUser { user_id: id })
}

/// The part of a public link that the user typed, without the address
fn public_name(text: &str) -> Result<String, &'static str> {
    let text = text.trim().trim_start_matches("https://").trim_start_matches("t.me/");
    let name = text.trim_start_matches('@');
    let fine = name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        && name.chars().next().is_none_or(|ch| ch.is_ascii_alphabetic())
        && !name.ends_with('_');
    match name.len() {
        _ if !fine => Err("Подойдут латинские буквы, цифры и _, первой должна быть буква"),
        0 => Ok(String::new()),
        5..=32 => Ok(name.into()),
        _ => Err("Нужно от 5 до 32 символов"),
    }
}

fn explain(message: &str) -> String {
    let known = [
        ("USERNAME_OCCUPIED", "Эта ссылка уже занята"),
        ("USERNAME_INVALID", "Такая ссылка не подойдёт"),
        ("USERNAME_PURCHASE", "Эта ссылка продаётся на аукционе"),
        ("ADMIN_PUBLIC_TOO_MUCH", "У вас слишком много публичных групп и каналов"),
        ("PRIVACY_RESTRICTED", "Этот человек запретил себя добавлять. Отправьте ему ссылку"),
        ("NOT_MUTUAL_CONTACT", "Добавить можно только того, у кого вы есть в контактах"),
        ("USER_BLOCKED", "Этот человек заблокировал вас или удалён из группы"),
        ("USERS_TOO_MUCH", "Участников уже слишком много"),
        ("CHANNELS_TOO_MUCH", "Слишком много групп и каналов"),
        ("USER_RESTRICTED", "Telegram временно запретил вам создавать группы"),
        ("RIGHT_FORBIDDEN", "У вас нет такого права"),
        ("ADMIN_REQUIRED", "Для этого нужны права админа"),
        ("not enough rights", "Не хватает прав"),
        ("Not enough rights", "Не хватает прав"),
        ("Too Many Requests", "Слишком много попыток, подождите немного"),
    ];
    let found = known.iter().find(|(key, _)| message.contains(key));
    found.map_or_else(|| format!("Не получилось: {message}"), |(_, text)| text.to_string())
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

fn error_line(text: &str) -> Div {
    div().mt(px(12.)).text_color(c("attentionButtonFg")).child(text.to_string())
}

fn line(input: &Entity<TextInput>) -> Div {
    div()
        .mt(px(10.))
        .pb(px(6.))
        .border_b_2()
        .border_color(c("activeLineFg"))
        .child(input.clone())
}

impl Rustgram {
    pub fn manage(&mut self) -> Option<&mut Manage> {
        self.open_box(|dialog| match dialog {
            Dialog::Manage(manage) => Some(manage),
            _ => None,
        })
    }

    fn is_channel(&self, chat: i64) -> bool {
        self.chat(chat).is_some_and(|chat| chat.kind == ChatKind::Channel)
    }

    pub fn may_manage(&self, chat: i64) -> bool {
        self.chat(chat).is_some_and(|chat| {
            let power = chat.power;
            chat.joined && (power.owner || power.info || power.invite || power.ban || power.promote)
        })
    }

    pub fn ask_manage(
        &mut self,
        chat: i64,
        page: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if page == Page::Stickers {
            self.show_own_sets(cx);
        }
        if page == Page::Discussion {
            self.load_discussions(cx);
        }
        let known = self.known.get(&chat);
        let title = self.chat(chat).map(|chat| chat.title.clone()).unwrap_or_default();
        let status = |id| known.and_then(|known| known.statuses.get(&id)).cloned();
        let mut permissions = known.map(|known| known.permissions.clone()).unwrap_or_default();
        let mut rights = Rights {
            can_change_info: true,
            can_delete_messages: true,
            can_invite_users: true,
            can_restrict_members: true,
            can_pin_messages: true,
            can_manage_video_chats: true,
            can_post_messages: true,
            can_edit_messages: true,
            ..Default::default()
        };
        let mut custom = String::new();
        match page {
            Page::Admin(id) => {
                if let Some(Status::Administrator(admin)) = status(id) {
                    (rights, custom) = (admin.rights, admin.custom_title);
                }
            }
            Page::Limit(id) => {
                if let Some(Status::Restricted(limit)) = status(id) {
                    permissions = limit.permissions;
                }
            }
            _ => {}
        }
        let public = self.public_link(chat);
        let about = known.map(|known| known.about.clone()).unwrap_or_default();
        let (first, second) = match page {
            Page::Create { channel } => {
                (if channel { ("Название канала", "") } else { ("Название группы", "") }, {
                    if channel { ("Описание", "") } else { ("Кого добавить", "") }
                })
            }
            Page::Add => (("Поиск", ""), ("", "")),
            Page::Main => (("Название", title.as_str()), ("Описание", about.as_str())),
            Page::Public => (("Например, my_blog", public.as_str()), ("", "")),
            Page::Admin(_) => (("Должность, например «модератор»", custom.as_str()), ("", "")),
            Page::Topic(id) => {
                let name = id.and_then(|id| self.forums.topic(chat, id));
                (("Название темы", name.map_or("", |topic| topic.name.as_str())), ("", ""))
            }
            _ => (("", ""), ("", "")),
        };
        let own = |text: (&'static str, &str)| (text.0, text.1.to_string());
        let (first, second) = (own(first), own(second));
        let field = |(hint, text): (&'static str, String), window: &mut Window, cx: &mut Context<Self>| {
            let field = cx.new(|cx| TextInput::new(hint, cx));
            field.update(cx, |field, cx| field.set(&text, cx));
            cx.subscribe_in(&field, window, |this, _, event, window, cx| match event {
                InputEvent::Submitted => this.submit_manage(window, cx),
                InputEvent::Changed => {
                    if let Some(manage) = this.manage() {
                        manage.error = None;
                    }
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            field
        };
        let first = field(first, window, cx);
        let second = field(second, window, cx);
        self.manage_number += 1;
        let manage = Manage {
            chat,
            page,
            first,
            second,
            people: Vec::new(),
            permissions,
            rights,
            span: 0,
            uses: 0,
            ask: false,
            editing: None,
            topics: false,
            color: COLORS[0],
            reactions: self.known.get(&chat).map(|known| known.extra.allowed()).unwrap_or_default(),
            error: None,
            busy: false,
            number: self.manage_number,
        };
        self.ask(Dialog::Manage(manage), window, cx);
        if matches!(page, Page::Create { channel: false } | Page::Add)
            && let Some(client) = self.td.as_ref().map(|td| td.client)
        {
            // The people themselves arrive as updates.
            self.request(cx, async move { functions::get_contacts(client).await.map(|_| ()) });
        }
        if chat != 0 && !self.known.get(&chat).is_some_and(|known| known.ready) {
            self.load_known(chat, cx);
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
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.make_up_known(chat);
            self.show_members(chat);
            cx.notify();
            return;
        };
        cx.spawn(async move |this, cx| {
            let mut known = Known { ready: true, ..Known::default() };
            if let Ok(enums::Chat::Chat(raw)) = functions::get_chat(chat, client).await {
                known.extra.read(&raw);
                known.permissions = raw.permissions;
            }
            let mut primary = None;
            let mut found = Vec::new();
            if chat < CHANNELS {
                let id = CHANNELS - chat;
                if let Ok(enums::Supergroup::Supergroup(group)) =
                    functions::get_supergroup(id, client).await
                {
                    known.signs = group.sign_messages;
                    known.approval = group.join_by_request;
                    known.extra.members = group.join_to_send_messages;
                }
                if let Ok(SupergroupFullInfo::SupergroupFullInfo(info)) =
                    functions::get_supergroup_full_info(id, client).await
                {
                    known.extra.read_full(&info);
                    (known.about, known.slow) = (info.description, info.slow_mode_delay);
                    primary = info.invite_link;
                    if info.can_get_members
                        && let Ok(ChatMembers::ChatMembers(list)) =
                            functions::get_supergroup_members(id, None, 0, 200, client).await
                    {
                        found = list.members;
                    }
                }
                let removed = SupergroupMembersFilter::Banned(Default::default());
                if let Ok(ChatMembers::ChatMembers(list)) =
                    functions::get_supergroup_members(id, Some(removed), 0, 200, client).await
                {
                    known.removed = users(&list.members).map(|(id, _)| id).collect();
                }
            } else if let Ok(BasicGroupFullInfo::BasicGroupFullInfo(info)) =
                functions::get_basic_group_full_info(-chat, client).await
            {
                (known.about, primary, found) = (info.description, info.invite_link, info.members);
            }
            known.statuses = users(&found).collect();
            if let Ok(enums::ChatMember::ChatMember(own)) =
                functions::get_chat_member(chat, user(me), client).await
            {
                known.statuses.insert(me, own.status);
            }
            let mut links: Vec<types::ChatInviteLink> = primary.into_iter().collect();
            if let Ok(ChatInviteLinks::ChatInviteLinks(more)) =
                functions::get_chat_invite_links(chat, me, false, 0, String::new(), 50, client).await
            {
                links.extend(more.invite_links);
            }
            if let Ok(ChatInviteLinks::ChatInviteLinks(old)) =
                functions::get_chat_invite_links(chat, me, true, 0, String::new(), 50, client).await
            {
                known.revoked = old.invite_links.into_iter().map(|link| link.invite_link).collect();
            }
            for link in links {
                if !link.is_revoked && known.links.iter().all(|other| other.url != link.invite_link) {
                    known.links.push(Link {
                        url: link.invite_link,
                        primary: link.is_primary,
                        until: link.expiration_date as i64,
                        limit: link.member_limit,
                        used: link.member_count,
                        asks: link.creates_join_request,
                    });
                }
            }
            if let Ok(enums::ChatJoinRequests::ChatJoinRequests(found)) =
                functions::get_chat_join_requests(
                    chat, String::new(), String::new(), None, 100, client,
                )
                .await
            {
                known.asking = found
                    .requests
                    .into_iter()
                    .map(|ask| Asking { user: ask.user_id, date: ask.date as i64, bio: ask.bio })
                    .collect();
            }
            let _ = this.update(cx, |this, cx| {
                let people = known.asking.iter().filter_map(|ask| this.people.get(&ask.user));
                let faces: Vec<i32> = people.map(|person| person.photo).filter(|id| *id != 0).collect();
                this.want_files(&faces, cx);
                // What has been typed or chosen in an open box stays.
                let about = known.about.clone();
                let permissions = known.permissions.clone();
                this.known.insert(chat, known);
                this.show_members(chat);
                if let Some(manage) = this.manage().filter(|manage| manage.chat == chat) {
                    match manage.page {
                        Page::Main if manage.second.read(cx).text().is_empty() => {
                            let field = manage.second.clone();
                            field.update(cx, |field, cx| field.set(&about, cx));
                        }
                        Page::Permissions => manage.permissions = permissions,
                        _ => {}
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn make_up_known(&mut self, chat: i64) {
        if self.known.get(&chat).is_some_and(|known| known.ready) {
            return;
        }
        let owner = self.chat(chat).is_some_and(|chat| chat.power.owner);
        let mut people: Vec<i64> = match self.chat(chat) {
            Some(found) if found.kind == ChatKind::Group => {
                found.messages.iter().map(|m| m.sender_id).filter(|id| *id > 0).collect()
            }
            _ => Vec::new(),
        };
        people.sort_unstable();
        people.dedup();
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
        let url = "https://t.me/+primer".to_string();
        let links = vec![Link { url, primary: true, until: 0, limit: 0, used: 4, asks: false }];
        let permissions = everything();
        let mut asking = Vec::new();
        if self.chat(chat).is_some_and(|chat| chat.requests > 0) {
            for (user, name, bio) in
                [(301, "Лена Котова", "Люблю стратегии и чай"), (302, "Тимур", ""), (303, "Ника", "")]
            {
                let person = crate::people::profile::Person { name: name.into(), ..Default::default() };
                self.people.entry(user).or_insert(person);
                let date = model::now() - (user - 300) * 5400;
                asking.push(Asking { user, date, bio: bio.into() });
            }
        }
        self.known.insert(
            chat,
            Known { ready: true, permissions, links, statuses, asking, ..Known::default() },
        );
    }

    // Members

    // The boxes

    // What the boxes do

    fn manage_failed(&mut self, text: String, cx: &mut Context<Self>) {
        match self.manage() {
            Some(manage) => (manage.busy, manage.error) = (false, Some(text)),
            None => self.notify_user(text, cx),
        }
        cx.notify();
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
        let (chat, number) = match self.manage() {
            Some(manage) if manage.busy => return,
            Some(manage) => {
                (manage.busy, manage.error) = (true, None);
                (manage.chat, manage.number)
            }
            None => (0, 0),
        };
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let open = number != 0 && this.manage().is_some_and(|m| m.number == number);
                match result {
                    Ok(id) => {
                        this.load_known(id, cx);
                        if open {
                            match next {
                                Some(page) => this.ask_manage(id, page, window, cx),
                                None => this.close_box(|dialog| matches!(dialog, Dialog::Manage(_)), window, cx),
                            }
                        }
                        if chat != 0 && id != chat && this.selected == Some(chat) {
                            this.open(id, window, cx);
                        }
                        if !done.is_empty() {
                            this.notify_user(done.into(), cx);
                        }
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        let text = explain(&error.message);
                        if open { this.manage_failed(text, cx) } else { this.notify_user(text, cx) }
                    }
                }
            });
        })
        .detach();
    }

    /// The main button of the box, or Enter in a field
    pub fn submit_manage(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(manage) = self.manage().filter(|manage| !manage.busy).cloned() else { return };
        let chat = manage.chat;
        let first = manage.first.read(cx).text().trim().to_string();
        let second = manage.second.read(cx).text().trim().to_string();
        let client = self.td.as_ref().map(|td| td.client);
        let named = matches!(manage.page, Page::Create { .. } | Page::Main | Page::Topic(_));
        if named && first.is_empty() {
            return self.manage_failed("Введите название".into(), cx);
        }
        if named && first.chars().count() > 128 {
            return self.manage_failed("Слишком длинное название".into(), cx);
        }
        match manage.page {
            Page::Create { channel } => self.create(manage, first, second, channel, window, cx),
            Page::Add if !manage.people.is_empty() => self.add(chat, manage.people, window, cx),
            Page::Add | Page::Slow | Page::Discussion | Page::Stickers | Page::Removed | Page::Links | Page::Requests => {}
            Page::Main => {
                if !self.chat(chat).is_some_and(|chat| chat.power.info) {
                    return;
                }
                let old = self.known.get(&chat).filter(|known| known.ready);
                // Without the old description it is not known what would be lost.
                let about = old.is_some_and(|known| known.about != second);
                let name = self.chat(chat).is_some_and(|chat| chat.title != first);
                let Some(client) = client else {
                    if let Some(chat) = self.chat_mut(chat) {
                        chat.title = first;
                    }
                    if let Some(known) = self.known.get_mut(&chat) {
                        known.about = second;
                    }
                    self.close_dialog(window, cx);
                    return self.notify_user("Сохранено".into(), cx);
                };
                self.act("Сохранено", None, window, cx, async move {
                    if name {
                        functions::set_chat_title(chat, first, client).await?;
                    }
                    if about {
                        functions::set_chat_description(chat, second, client).await?;
                    }
                    Ok(chat)
                });
            }
            Page::Public => {
                let name = match public_name(&first) {
                    Ok(name) => name,
                    Err(problem) => return self.manage_failed(problem.into(), cx),
                };
                let Some(client) = client else {
                    self.demo_links.insert(chat, name);
                    return self.ask_manage(chat, Page::Main, window, cx);
                };
                self.act("Ссылка сохранена", Some(Page::Main), window, cx, async move {
                    let chat = lift(chat, client).await?;
                    functions::set_supergroup_username(CHANNELS - chat, name, client).await?;
                    Ok(chat)
                });
            }
            Page::Reactions => self.save_reactions(chat, manage.reactions, window, cx),
            Page::Permissions => {
                let permissions = manage.permissions;
                let Some(client) = client else {
                    if let Some(known) = self.known.get_mut(&chat) {
                        known.permissions = permissions;
                    }
                    return self.ask_manage(chat, Page::Main, window, cx);
                };
                self.act("Разрешения сохранены", Some(Page::Main), window, cx, async move {
                    functions::set_chat_permissions(chat, permissions, client).await?;
                    Ok(chat)
                });
            }
            Page::Admin(id) => {
                if first.chars().count() > 16 {
                    return self.manage_failed("В должности не больше 16 символов".into(), cx);
                }
                let mut rights = manage.rights;
                // Only what is shown for this kind of chat is given.
                let channel = self.is_channel(chat);
                let mut given = Rights { can_manage_chat: true, ..Default::default() };
                let table: &[Flag<Rights>] = if channel { &CHANNEL_RIGHTS } else { &GROUP_RIGHTS };
                table.iter().for_each(|(_, flag)| *flag(&mut given) = *flag(&mut rights));
                let status = Status::Administrator(types::ChatMemberStatusAdministrator {
                    custom_title: first,
                    can_be_edited: true,
                    rights: given,
                });
                self.set_member(chat, id, status, Page::Main, window, cx);
            }
            Page::Limit(id) => {
                let mut permissions = manage.permissions;
                let free = PERMISSIONS.iter().all(|(_, flag)| *flag(&mut permissions));
                let status = if free {
                    Status::Member(Default::default())
                } else {
                    Status::Restricted(types::ChatMemberStatusRestricted {
                        is_member: true,
                        restricted_until_date: until(manage.span),
                        permissions,
                    })
                };
                self.set_member(chat, id, status, Page::Main, window, cx);
            }
            Page::Topic(id) => self.save_topic(chat, id, first, manage.color, window, cx),
        }
    }

    fn create(
        &mut self,
        manage: Manage,
        name: String,
        about: String,
        channel: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (people, topics, number) = (manage.people, manage.topics, manage.number);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let id = self.chats.iter().map(|chat| chat.id).max().unwrap_or(0) + 1000;
            let kind = if channel { ChatKind::Channel } else { ChatKind::Group };
            let mut chat = model::Chat::new(id, kind, name);
            let count = people.len() as i32 + 1;
            chat.status = crate::telegram::td::members(count, channel);
            (chat.manages, chat.power, chat.forum) = (true, Power::ALL, topics);
            (chat.joined, chat.loaded, chat.complete) = (true, true, true);
            chat.place(model::ALL, model::now(), false);
            self.chats.push(chat);
            self.make_up_known(id);
            if let Some(known) = self.known.get_mut(&id) {
                known.about = about;
                let member = |id| (id, Status::Member(Default::default()));
                known.statuses.extend(people.into_iter().map(member));
            }
            self.close_boxes(window, cx);
            return self.open(id, window, cx);
        };
        if let Some(manage) = self.manage() {
            manage.busy = true;
        }
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let work = async {
                if !channel && !topics {
                    let enums::CreatedBasicGroupChat::CreatedBasicGroupChat(made) =
                        functions::create_new_basic_group_chat(people, name, 0, client).await?;
                    let failed = made.failed_to_add_members.failed_to_add_members;
                    let failed = failed.into_iter().map(|failed| failed.user_id).collect();
                    return Ok((made.chat_id, failed));
                }
                let about = if channel { about } else { String::new() };
                let made = functions::create_new_supergroup_chat(
                    name, topics, channel, about, None, 0, false, client,
                );
                let enums::Chat::Chat(chat) = made.await?;
                // The group is there even if nobody could be added.
                let everyone = people.clone();
                let failed = add_people(chat.id, people, client).await.unwrap_or(everyone);
                Ok::<(i64, Vec<i64>), types::Error>((chat.id, failed))
            };
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| match result {
                Ok((id, failed)) => {
                    if this.manage().is_some_and(|manage| manage.number == number) {
                        this.close_boxes(window, cx);
                        this.open(id, window, cx);
                    }
                    this.tell_failed(&failed, cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.manage_failed(explain(&error.message), cx);
                }
            });
        })
        .detach();
    }

    fn set_slow(&mut self, chat: i64, delay: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(known) = self.known.get_mut(&chat) {
                known.slow = delay;
            }
            return self.ask_manage(chat, Page::Main, window, cx);
        };
        self.act("Сохранено", Some(Page::Main), window, cx, async move {
            let chat = lift(chat, client).await?;
            functions::set_chat_slow_mode_delay(chat, delay, client).await?;
            Ok(chat)
        });
    }

    fn set_signs(&mut self, chat: i64, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(known) = self.known.get_mut(&chat) {
                known.signs = on;
            }
            return cx.notify();
        };
        self.act("Сохранено", Some(Page::Main), window, cx, async move {
            let id = CHANNELS - chat;
            functions::toggle_supergroup_sign_messages(id, on, false, client).await?;
            Ok(chat)
        });
    }

    fn set_forum(&mut self, chat: i64, on: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(chat) = self.chat_mut(chat) {
                chat.forum = on;
            }
            return cx.notify();
        };
        self.act("Сохранено", Some(Page::Main), window, cx, async move {
            let chat = lift(chat, client).await?;
            functions::toggle_supergroup_is_forum(CHANNELS - chat, on, false, client).await?;
            Ok(chat)
        });
    }

    // Requests to join

    fn save_topic(
        &mut self,
        chat: i64,
        id: Option<i32>,
        name: String,
        color: i32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.forums.make_up(chat, id, name, color);
            return self.close_dialog(window, cx);
        };
        let done = if id.is_some() { "Тема переименована" } else { "Тема создана" };
        let view = cx.weak_entity();
        let mut app = cx.to_async();
        self.act(done, None, window, cx, async move {
            let id = match id {
                Some(id) => {
                    functions::edit_forum_topic(chat, id, name, false, 0, client).await?;
                    id
                }
                None => {
                    let icon = types::ForumTopicIcon { color, custom_emoji_id: 0 };
                    let enums::ForumTopicInfo::ForumTopicInfo(made) =
                        functions::create_forum_topic(chat, name, false, icon, client).await?;
                    made.forum_topic_id
                }
            };
            let _ = view.update(&mut app, |this, cx| this.refresh_topic(chat, id, cx));
            Ok(chat)
        });
    }

    // Questions
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_link_keeps_about_its_time() {
        let now = 1_000_000;
        assert_eq!(span_of(0, now), 0);
        assert_eq!(span_of(now + 600, now), 3600);
        assert_eq!(span_of(now + 2 * DAY as i64, now), 7 * DAY);
        assert_eq!(span_of(now + 90 * DAY as i64, now), 30 * DAY);
    }

    #[test]
    fn public_links_are_checked() {
        assert_eq!(public_name("https://t.me/my_blog").as_deref(), Ok("my_blog"));
        assert_eq!(public_name(" @Rustgram ").as_deref(), Ok("Rustgram"));
        assert_eq!(public_name("").as_deref(), Ok(""));
        for bad in ["blog", "1blog", "мой_блог", "my blog", "blog__"] {
            assert!(public_name(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn every_switch_changes_its_own_right() {
        fn distinct<T: Default + Clone + PartialEq>(table: &[Flag<T>]) {
            for (i, (_, flag)) in table.iter().enumerate() {
                let mut one = T::default();
                *flag(&mut one) = true;
                for (j, (label, other)) in table.iter().enumerate() {
                    assert_eq!(*other(&mut one), i == j, "{label}");
                }
            }
        }
        distinct(&PERMISSIONS);
        distinct(&GROUP_RIGHTS);
        distinct(&CHANNEL_RIGHTS);
    }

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
    fn refusals_are_explained() {
        assert_eq!(explain("USERNAME_OCCUPIED"), "Эта ссылка уже занята");
        assert!(explain("SOMETHING").contains("SOMETHING"));
    }
}
