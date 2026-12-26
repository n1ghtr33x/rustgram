//! Members: their roles, the menu of one, adding and restricting them.

use super::*;
use crate::{
    kit::boxes::Dialog,
    telegram::td::CHANNELS,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Window, };
use tdlib_rs::{
    enums::{
        ChatMemberStatus as Status,
        FailedToAddMembers, MessageSender,
    },
    functions,
    types::{self},
};

pub fn is_member(status: &Status) -> bool {
    match status {
        Status::Left | Status::Banned(_) => false,
        Status::Restricted(limit) => limit.is_member,
        _ => true,
    }
}

/// The owner first, then admins
pub fn rank(status: Option<&Status>) -> u8 {
    match status {
        Some(Status::Creator(_)) => 0,
        Some(Status::Administrator(_)) => 1,
        _ => 2,
    }
}

pub fn role(status: Option<&Status>) -> String {
    let title = |title: &str, usual: &str| {
        if title.is_empty() { usual.to_string() } else { title.to_string() }
    };
    match status {
        Some(Status::Creator(owner)) => title(&owner.custom_title, "владелец"),
        Some(Status::Administrator(admin)) => title(&admin.custom_title, "админ"),
        Some(Status::Restricted(_)) => "ограничен".into(),
        _ => String::new(),
    }
}

pub async fn add_people(chat: i64, people: Vec<i64>, client: i32) -> Result<Vec<i64>, types::Error> {
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let mut failed = Vec::new();
    if chat < CHANNELS {
        let FailedToAddMembers::FailedToAddMembers(left) =
            functions::add_chat_members(chat, people, client).await?;
        failed = left.failed_to_add_members;
    } else {
        for id in people {
            let FailedToAddMembers::FailedToAddMembers(left) =
                functions::add_chat_member(chat, id, 100, client).await?;
            failed.extend(left.failed_to_add_members);
        }
    }
    Ok(failed.into_iter().map(|failed| failed.user_id).collect())
}

impl Rustgram {
    /// Puts the members in the open profile.
    pub fn show_members(&mut self, chat: i64) {
        let Some(known) = self.known.get(&chat) else { return };
        let mut members: Vec<i64> =
            known.statuses.iter().filter(|(_, s)| is_member(s)).map(|(id, _)| *id).collect();
        let name = |id: &i64| self.people.get(id).map(|person| person.name.clone());
        members.sort_by_key(|id| (rank(known.statuses.get(id)), name(id), *id));
        if let Some(profile) = self.profile.as_mut().filter(|profile| profile.peer == chat) {
            profile.members = members;
        }
    }

    pub fn role_of(&self, chat: i64, member: i64) -> String {
        role(self.known.get(&chat).and_then(|known| known.statuses.get(&member)))
    }

    pub fn render_member_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (chat, member, at) = self.member_menu?;
        let power = self.chat(chat)?.power;
        let status = self.known.get(&chat).and_then(|known| known.statuses.get(&member));
        let channel = self.is_channel(chat);
        let mut items = vec![
            menu_item("member-profile", "menu_profile", "Показать профиль", scale).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.member_menu = None;
                    this.open_profile(member, cx);
                }),
            ),
        ];
        let mut page = |id, icon, label, page: Page| {
            items.push(menu_item(id, icon, label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.member_menu = None;
                    this.ask_manage(chat, page, window, cx);
                },
            )));
        };
        let editable = match status {
            Some(Status::Creator(_)) => false,
            Some(Status::Administrator(admin)) => admin.can_be_edited,
            _ => true,
        } && member != self.me;
        let admin = matches!(status, Some(Status::Administrator(_)));
        if editable && power.promote {
            let label = if admin { "Права админа" } else { "Назначить админом" };
            page("member-admin", "menu_admin", label, Page::Admin(member));
        }
        if editable && power.ban && !admin && !channel {
            page("member-limit", "menu_permissions", "Ограничить", Page::Limit(member));
        }
        let person = self.people.get(&member).is_some_and(|person| !person.bot);
        let large = self.td.is_none() || chat < CHANNELS;
        if power.owner && person && member != self.me && large {
            items.push(menu_item("member-give", "menu_admin", "Передать права владельца", scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.member_menu = None;
                    let step = crate::settings::account::Step::Give { chat, user: member };
                    this.ask_form(step, window, cx);
                }),
            ));
        }
        if editable && admin && power.promote {
            let sure = Sure::Dismiss { chat, user: member };
            items.push(menu_item("member-dismiss", "menu_remove", "Снять с админов", scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.member_menu = None;
                    this.ask(Dialog::Sure(sure.clone()), window, cx);
                }),
            ));
        }
        if editable && power.ban && !channel && (self.td.is_none() || chat < CHANNELS) {
            let sure = Sure::Erase { chat, user: member };
            items.push(
                menu_item("member-erase", "menu_delete", "Удалить все сообщения", scale).on_click(
                    cx.listener(move |this, _, window, cx| {
                        this.member_menu = None;
                        this.ask(Dialog::Sure(sure.clone()), window, cx);
                    }),
                ),
            );
        }
        if editable && power.ban {
            let label = if channel { "Удалить из канала" } else { "Удалить из группы" };
            items.push(menu_item("member-ban", "menu_block", label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    this.member_menu = None;
                    let sure = Sure::Ban { chat, user: member, erase: false };
                    this.ask(Dialog::Sure(sure), window, cx);
                },
            )));
        }
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.member_menu = None;
                cx.notify();
            }),
        ))
    }

    pub fn tell_failed(&mut self, failed: &[i64], cx: &mut Context<Self>) {
        if !failed.is_empty() {
            let names: Vec<String> = failed.iter().map(|id| self.chat_name(*id)).collect();
            let names = names.join(", ");
            let text = format!("Не удалось добавить: {names}. Отправьте им пригласительную ссылку");
            self.notify_user(text, cx);
        }
    }

    pub fn add(&mut self, chat: i64, people: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(known) = self.known.get_mut(&chat) {
                let member = |id| (id, Status::Member(Default::default()));
                known.statuses.extend(people.into_iter().map(member));
            }
            self.show_members(chat);
            self.close_dialog(window, cx);
            return self.notify_user("Участники добавлены".into(), cx);
        };
        let view = cx.weak_entity();
        let mut app = cx.to_async();
        self.act("", None, window, cx, async move {
            let failed = add_people(chat, people, client).await?;
            let _ = view.update(&mut app, |this, cx| match failed.is_empty() {
                true => this.notify_user("Участники добавлены".into(), cx),
                false => this.tell_failed(&failed, cx),
            });
            Ok(chat)
        });
    }

    pub fn set_member(
        &mut self,
        chat: i64,
        id: i64,
        status: Status,
        next: Page,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Members are chosen in the profile, so the box closes after them.
        let next = (next != Page::Main).then_some(next);
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(known) = self.known.get_mut(&chat) {
                known.removed.retain(|other| *other != id);
                if let Status::Banned(_) = status {
                    known.removed.push(id);
                }
                known.statuses.insert(id, status);
            }
            self.show_members(chat);
            match next {
                Some(page) => self.ask_manage(chat, page, window, cx),
                None => self.close_dialog(window, cx),
            }
            return self.notify_user("Сохранено".into(), cx);
        };
        self.act("Сохранено", next, window, cx, async move {
            let plain = matches!(status, Status::Left | Status::Member(_));
            let chat = if plain { chat } else { lift(chat, client).await? };
            functions::set_chat_member_status(chat, user(id), status, client).await?;
            Ok(chat)
        });
    }
}

/// The people among members, without channels
pub fn users(members: &[types::ChatMember]) -> impl Iterator<Item = (i64, Status)> + '_ {
    members.iter().filter_map(|member| match &member.member_id {
        MessageSender::User(user) => Some((user.user_id, member.status.clone())),
        MessageSender::Chat(_) => None,
    })
}
