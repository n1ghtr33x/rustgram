//! Members: their roles, the menu of one, adding and restricting them.

use super::*;
use crate::{
    kit::{boxes::Dialog, emoji, lang::t},
    telegram::td::CHANNELS,
    ui::{Rustgram, menu_item, popup},
};
use gpui::AnyElement;
use tdlib_rs::enums::FailedToAddMembers;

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

    /// canRestrictParticipant
    pub fn may_limit(&self, chat: i64, id: i64) -> bool {
        let status = self.known.get(&chat).and_then(|known| known.statuses.get(&id));
        let free = match status {
            Some(Status::Creator(_)) => false,
            Some(Status::Administrator(admin)) => admin.can_be_edited,
            _ => true,
        };
        free && id != self.me && self.chat(chat).is_some_and(|chat| chat.power.ban)
    }

    pub fn render_member_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (chat, member, at) = self.member_menu?;
        let power = self.chat(chat)?.power;
        let known = self.known.get(&chat);
        let status = known.and_then(|known| known.statuses.get(&member));
        let channel = self.is_channel(chat);
        let large = self.td.is_none() || chat < CHANNELS;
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
        let free = self.may_limit(chat, member);
        let admin = matches!(status, Some(Status::Administrator(_)));
        let removed = matches!(status, Some(Status::Banned(_)));
        if removed && free && !channel && large {
            if power.invite || known.is_some_and(|known| known.permissions.can_invite_users) {
                item("member-back", "menu_invite", "lng_context_add_to_group", Box::new(move |this, window, cx| {
                    this.take_back(chat, member, window, cx)
                }));
            }
            item("member-forget", "menu_delete", "lng_profile_delete_removed", Box::new(move |this, window, cx| {
                this.set_member(chat, member, Status::Left, None, window, cx)
            }));
        }
        if !removed && power.promote && self.may_edit_admin(chat, member) {
            let label = if admin { "lng_context_edit_permissions" } else { "lng_context_promote_admin" };
            let icon = if admin { "menu_admin" } else { "menu_admin_promote" };
            item("member-admin", icon, label, Box::new(move |this, window, cx| {
                this.member_page(chat, Page::Admin(member), window, cx)
            }));
        }
        if !removed && free && !channel && (large || power.owner) {
            item("member-limit", "menu_permissions", "lng_context_restrict_user", Box::new(move |this, window, cx| {
                this.member_page(chat, Page::Limit(member), window, cx)
            }));
        }
        if !removed && free {
            let label = if channel { "lng_profile_kick" } else { "lng_context_remove_from_group" };
            item("member-ban", "menu_remove", label, Box::new(move |this, window, cx| match this.manage().is_some() {
                true => this.manage_kick(member, cx),
                false => this.ask(Dialog::Sure(Sure::Kick { chat, user: member }), window, cx),
            }));
        }
        // addInfoAction
        if let Some((words, _, by)) = self.made_words(chat, member, "**") {
            let line = div().absolute().left_0().right_0().top(px(-6.)).h(px(1.)).bg(c("menuSeparatorFg"));
            let info = div()
                .id("member-made")
                .relative()
                .mt(px(11.))
                .px(px(17.))
                .py(px(8.))
                .max_w(px(260.))
                .whitespace_normal()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(line)
                .child(emoji::rich(&words));
            items.push(info.on_click(cx.listener(move |this, _, window, cx| {
                this.member_menu = None;
                this.close_boxes(window, cx);
                this.open_profile(by, cx);
            })));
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

    /// ParticipantsBoxController::unkickParticipant: somebody who was removed
    /// is a member again. The list stays.
    fn take_back(&mut self, chat: i64, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            return self.set_member(chat, id, Status::Member(Default::default()), None, window, cx);
        };
        let next = self.manage().map(|manage| manage.page);
        self.act("", next, window, cx, async move {
            match add_people(chat, vec![id], 0, client).await?.is_empty() {
                true => Ok(chat),
                false => Err(types::Error { code: 403, message: "USER_PRIVACY_RESTRICTED".into() }),
            }
        });
    }

    /// What somebody may do, from their menu. A list that is open comes back
    /// after it.
    fn member_page(&mut self, chat: i64, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        match self.manage().is_some() {
            true => self.manage_person(page, window, cx),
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
        self.act("", next, window, cx, put_status(chat, id, status, client));
    }
}

/// Whether a small group has to be raised before somebody can be this in it.
/// It can remove people as it is, and make admins with the usual rights:
/// ChatParticipants::kick and SaveAdminCallback.
fn raises(status: &Status) -> bool {
    match status {
        Status::Administrator(admin) => !admin.custom_title.is_empty() || !small_rights(&admin.rights),
        Status::Restricted(_) => true,
        _ => false,
    }
}

/// Makes somebody what `status` tells, and returns the chat.
pub async fn put_status(chat: i64, id: i64, status: Status, client: i32) -> Result<i64, types::Error> {
    let chat = if raises(&status) { lift(chat, client).await? } else { chat };
    functions::set_chat_member_status(chat, user(id), status, client).await?;
    Ok(chat)
}

/// Who has made a member what they are, and when
pub fn made_member(member: &types::ChatMember) -> Option<(i64, (i64, i64))> {
    let MessageSender::User(user) = &member.member_id else { return None };
    Some((user.user_id, (member.inviter_user_id, member.joined_chat_date as i64)))
}

/// The people among members, without channels
pub fn users(members: &[types::ChatMember]) -> impl Iterator<Item = (i64, Status)> + '_ {
    members.iter().filter_map(|member| match &member.member_id {
        MessageSender::User(user) => Some((user.user_id, member.status.clone())),
        MessageSender::Chat(_) => None,
    })
}
