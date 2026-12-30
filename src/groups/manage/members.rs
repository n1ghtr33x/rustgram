//! Members: their roles, the menu of one, adding and restricting them.

use super::*;
use crate::{
    kit::{boxes::Dialog, lang::t},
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
        Some(Status::Creator(owner)) => title(&owner.custom_title, t("lng_owner_badge")),
        Some(Status::Administrator(admin)) => title(&admin.custom_title, t("lng_admin_badge")),
        Some(Status::Restricted(_)) => t("own_manage_limited").into(),
        _ => String::new(),
    }
}

/// Adds people and returns those who could not be. In a small group `past`
/// messages are shown to them.
pub async fn add_people(
    chat: i64,
    people: Vec<i64>,
    past: i32,
    client: i32,
) -> Result<Vec<i64>, types::Error> {
    if people.is_empty() {
        return Ok(Vec::new());
    }
    let mut failed = Vec::new();
    if chat < CHANNELS {
        let FailedToAddMembers::FailedToAddMembers(left) =
            functions::add_chat_members(chat, people, client).await?;
        failed = left.failed_to_add_members;
    } else {
        // One who is refused does not keep the rest from coming, and can get
        // a link like the others who could not be added.
        let (all, mut refused) = (people.len(), Vec::new());
        let mut why = None;
        for id in people {
            match functions::add_chat_member(chat, id, past, client).await {
                Ok(FailedToAddMembers::FailedToAddMembers(left)) => failed.extend(left.failed_to_add_members),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    refused.push(id);
                    why = Some(error);
                }
            }
        }
        if let Some(error) = why.filter(|_| refused.len() == all) {
            return Err(error);
        }
        let failed = failed.into_iter().map(|failed: types::FailedToAddMember| failed.user_id);
        return Ok(failed.chain(refused).collect());
    }
    Ok(failed.into_iter().map(|failed| failed.user_id).collect())
}

type Press = Box<dyn Fn(&mut Rustgram, &mut Window, &mut Context<Rustgram>)>;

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
        let mut items = Vec::new();
        let mut item = |id: &'static str, icon, label: &'static str, press: Press| {
            items.push(menu_item(id, icon, t(label), scale).on_click(cx.listener(move |this, _, window, cx| {
                this.member_menu = None;
                press(this, window, cx);
                cx.notify();
            })));
        };
        item(
            "member-profile",
            "menu_profile",
            "lng_context_view_profile",
            Box::new(move |this, window, cx| {
                this.close_boxes(window, cx);
                this.open_profile(member, cx)
            }),
        );
        let editable = match status {
            Some(Status::Creator(_)) => false,
            Some(Status::Administrator(admin)) => admin.can_be_edited,
            _ => true,
        } && member != self.me;
        let admin = matches!(status, Some(Status::Administrator(_)));
        let removed = matches!(status, Some(Status::Banned(_)));
        if editable && power.promote && !removed {
            let label = if admin { "lng_context_edit_permissions" } else { "lng_context_promote_admin" };
            let icon = if admin { "menu_admin" } else { "menu_admin_promote" };
            item("member-admin", icon, label, Box::new(move |this, window, cx| {
                this.member_page(chat, Page::Admin(member), window, cx)
            }));
        }
        if editable && power.ban && !admin && !channel && !removed {
            item("member-limit", "menu_permissions", "lng_context_restrict_user", Box::new(move |this, window, cx| {
                this.member_page(chat, Page::Limit(member), window, cx)
            }));
        }
        let person = self.people.get(&member).is_some_and(|person| !person.bot);
        let large = self.td.is_none() || chat < CHANNELS;
        if power.owner && person && member != self.me && large && !removed {
            let label = if channel { "lng_rights_transfer_channel" } else { "lng_rights_transfer_group" };
            item("member-give", "menu_admin", label, Box::new(move |this, window, cx| {
                this.ask_form(crate::settings::account::Step::Give { chat, user: member }, window, cx)
            }));
        }
        if editable && admin && power.promote {
            item("member-dismiss", "menu_remove", "lng_rights_dismiss_admin", Box::new(move |this, window, cx| {
                this.ask(Dialog::Sure(Sure::Dismiss { chat, user: member }), window, cx)
            }));
        }
        if editable && power.erase && !channel && large {
            item("member-erase", "menu_delete", "own_manage_erase_all", Box::new(move |this, window, cx| {
                this.ask(Dialog::Sure(Sure::Erase { chat, user: member }), window, cx)
            }));
        }
        if editable && power.ban {
            let label = match (removed, channel) {
                (true, _) => "lng_profile_delete_removed",
                (_, true) => "own_manage_remove_from_channel",
                _ => "lng_context_remove_from_group",
            };
            item("member-ban", "menu_block", label, Box::new(move |this, window, cx| match removed {
                true => this.set_member(chat, member, Status::Left, None, window, cx),
                false => this.manage_ban(chat, member, None, window, cx),
            }));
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

    /// What somebody may do, from their menu. A list that is open comes back
    /// after it.
    fn member_page(&mut self, chat: i64, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        match self.manage().is_some() {
            true => self.manage_person(page, None, window, cx),
            false => self.ask_manage(chat, page, window, cx),
        }
    }

    /// Changes what somebody is in a chat, and then goes to the page `next`.
    /// Without one the box closes; without a box the change is all.
    pub fn set_member(
        &mut self,
        chat: i64,
        id: i64,
        status: Status,
        next: Option<Page>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A list where the menu of somebody was opened stays.
        let next = next.or_else(|| self.manage().map(|manage| manage.page).filter(|page| matches!(page, Page::Crew(_))));
        let Some(client) = self.client() else {
            if let Some(known) = self.known.get_mut(&chat) {
                known.statuses.insert(id, status);
            }
            self.show_members(chat);
            return self.manage_next(chat, next, window, cx);
        };
        self.act("", next, window, cx, async move {
            // A small group can remove people as it is: ChatParticipants::kick.
            let plain = matches!(status, Status::Left | Status::Member(_) | Status::Banned(_));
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
