//! What a link that invites to a group or channel leads to, before joining:
//! ConfirmInviteBox of api/api_chat_invite.cpp.

use crate::{
    kit::{
        boxes::Dialog,
        emoji,
        lang::{t, tn},
        theme::c,
    },
    people::contacts::Contacts,
    ui::{Rustgram, avatar},
};
use gpui::{Context, Div, FontWeight, Window, div, prelude::*, px};
use tdlib_rs::{enums::InviteLinkChatType, types};

/// Not more of the members are shown.
const FACES: usize = 4;

#[derive(Clone)]
pub struct Invite {
    link: String,
    title: String,
    about: String,
    count: i32,
    photo: Option<i32>,
    members: Vec<i64>,
    channel: bool,
    /// Whether an admin has to let the user in
    request: bool,
    /// Whether it is let in only for stars, every month
    paid: bool,
}

impl Invite {
    pub fn new(link: String, info: types::ChatInviteLinkInfo) -> Self {
        Self {
            link,
            title: info.title,
            about: info.description,
            count: info.member_count,
            photo: info.photo.map(|photo| photo.small.id),
            members: info.member_user_ids.into_iter().take(FACES).collect(),
            channel: info.r#type == InviteLinkChatType::Channel,
            request: info.creates_join_request,
            paid: info.subscription_info.is_some_and(|info| !info.can_reuse),
        }
    }

    fn status(&self) -> String {
        let key = match () {
            _ if !self.members.is_empty() && (self.members.len() as i32) < self.count => "lng_group_invite_members",
            _ if self.count > 0 && self.channel => "lng_chat_status_subscribers",
            _ if self.count > 0 => "lng_chat_status_members",
            _ => return t(if self.channel { "lng_channel_status" } else { "lng_group_status" }).into(),
        };
        tn(key, self.count as i64, &[])
    }
}

impl Rustgram {
    pub fn ask_invite(&mut self, invite: Invite, window: &mut Window, cx: &mut Context<Self>) {
        let faces = invite.members.iter().filter_map(|id| Some(self.people.get(id)?.photo));
        let files: Vec<i32> = invite.photo.into_iter().chain(faces).collect();
        self.want_files(&files, cx);
        self.ask(Dialog::Contacts(Contacts::Invite(invite)), window, cx);
    }

    /// A link in a made-up chat
    pub fn demo_invite(&mut self, link: String, window: &mut Window, cx: &mut Context<Self>) {
        let info = types::ChatInviteLinkInfo {
            title: "Походы выходного дня".into(),
            description: "Собираемся по субботам: Кавказ, Карелия, Подмосковье. Новичкам рады.".into(),
            member_count: 214,
            member_user_ids: vec![3, 13, 33, 47],
            creates_join_request: link.ends_with("request"),
            subscription_info: link.ends_with("paid").then_some(types::ChatInviteLinkSubscriptionInfo {
                pricing: types::StarSubscriptionPricing { period: 30 * 24 * 60 * 60, star_count: 100 },
                can_reuse: false,
                form_id: 0,
            }),
            chat_id: 0,
            accessible_for: 0,
            r#type: InviteLinkChatType::Supergroup,
            photo: None,
            accent_color_id: 0,
            is_public: false,
            verification_status: None,
        };
        self.ask_invite(Invite::new(link, info), window, cx);
    }

    pub fn invite_join(&mut self, invite: Invite, window: &mut Window, cx: &mut Context<Self>) {
        if invite.paid {
            return;
        }
        self.close_boxes(window, cx);
        if self.client().is_none() {
            let done = if invite.request { "lng_group_request_sent" } else { return };
            return self.notify_user(t(done).into(), cx);
        }
        self.join_by_link(invite.link, window, cx);
    }

    pub fn invite_box(&self, invite: &Invite) -> (&'static str, Div, &'static str) {
        let grey = |words: String| div().text_center().text_color(c("windowSubTextFg")).child(words);
        let photo = invite.photo.and_then(|file| self.files.get(&file));
        let people = invite.members.iter().map(|id| {
            let person = self.people.get(id).cloned().unwrap_or_default();
            let name = if person.first.is_empty() { person.name.clone() } else { person.first };
            div()
                .w(px(74.)) // confirmInviteUsersWidth of four
                .flex()
                .flex_col()
                .items_center()
                .gap(px(4.))
                .child(avatar(*id, &person.name, self.files.get(&person.photo), 50.))
                .child(div().w_full().truncate().text_center().child(emoji::text(&name)))
        });
        let body = div()
            .flex()
            .flex_col()
            .items_center()
            .child(div().mt(px(10.)).child(avatar(1, &invite.title, photo, 96.)))
            .child(
                div()
                    .mt(px(10.))
                    .text_size(px(16.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_center()
                    .child(emoji::text(&invite.title)),
            )
            .child(grey(invite.status()))
            .when(!invite.about.is_empty(), |el| {
                el.child(div().mt(px(8.)).px(px(12.)).text_center().child(emoji::text(&invite.about)))
            })
            .when(invite.request, |el| {
                let key = if invite.channel { "lng_group_request_about_channel" } else { "lng_group_request_about" };
                el.child(grey(t(key).into()).mt(px(9.)).px(px(12.)))
            })
            // ponytail: until subscriptions can be paid here, ConfirmSubscriptionBox
            .when(invite.paid, |el| el.child(grey(t("own_invite_paid").into()).mt(px(9.)).px(px(12.))))
            .when(!invite.members.is_empty(), |el| {
                el.child(div().mt(px(18.)).flex().justify_center().children(people))
            });
        let action = match (invite.request, invite.channel) {
            (true, _) => "lng_group_request_to_join",
            (_, true) => "lng_profile_join_channel",
            _ => "lng_profile_join_group",
        };
        ("", body, if invite.paid { "" } else { t(action) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_invitation_tells_how_many_are_there() {
        let invite = |members: Vec<i64>, count, channel| Invite {
            link: String::new(),
            title: String::new(),
            about: String::new(),
            photo: None,
            request: false,
            paid: false,
            count,
            members,
            channel,
        };
        assert_eq!(invite(vec![], 0, true).status(), "канал");
        assert_eq!(invite(vec![], 3, false).status(), "3 участника");
        assert_eq!(invite(vec![], 5, true).status(), "5 подписчиков");
        assert_eq!(invite(vec![1], 21, false).status(), "21 участник:");
    }
}
