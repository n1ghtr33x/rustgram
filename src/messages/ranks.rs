//! What stands beside the name of a sender in a group: the star of Premium or
//! a custom emoji after it, and the rank at the right edge of the bubble.
//! Message::paintFromName and Message::refreshRightBadge.

use crate::{
    kit::{icons::icon, lang::t, theme::c},
    telegram::{model::Message, td::CHANNELS},
    ui::{LINE, Row, RowContext, Rustgram, custom_picture},
};
use gpui::{Context, Div, Hsla, div, prelude::*, px};
use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
};
use tdlib_rs::{enums::ChatAdministrators, functions, types};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Owner,
    Admin,
    User,
}

/// Those who run the open group, by their numbers. They are asked for once
/// each time it is opened.
#[derive(Default)]
pub struct Ranks {
    asked: Cell<bool>,
    known: RefCell<HashMap<i64, (Role, String)>>,
}

/// What the rows know about the senders
#[derive(Default)]
pub struct Marks {
    /// Those with a sign after the name, and its custom emoji
    signs: HashMap<i64, Option<i64>>,
    ranks: HashMap<i64, (Role, String)>,
}

/// In a small group only a title that was given is shown.
fn ranks_of(people: Vec<types::ChatAdministrator>, small: bool) -> HashMap<i64, (Role, String)> {
    let rank = |one: types::ChatAdministrator| {
        let (role, usual) = match one.is_owner {
            true => (Role::Owner, t("lng_owner_badge")),
            false => (Role::Admin, t("lng_admin_badge")),
        };
        let title = Some(one.custom_title).filter(|title| !title.is_empty());
        Some((one.user_id, (role, title.or((!small).then(|| usual.to_string()))?)))
    };
    people.into_iter().filter_map(rank).collect()
}

impl Marks {
    pub fn rank(&self, message: &Message, chat: i64) -> Option<(Role, String)> {
        let sender = message.sender_id;
        // isDiscussionPost: a post that has come from the channel of the group
        if sender < 0 && sender != chat && message.origin.as_ref().is_some_and(|origin| origin.id == sender) {
            return Some((Role::User, t("lng_channel_badge").to_string()));
        }
        // Who runs the group writes in its name.
        if sender == chat {
            return Some((Role::User, message.signature.clone())).filter(|(_, rank)| !rank.is_empty());
        }
        self.ranks.get(&sender).cloned()
    }

    /// The sign after the name, in its colour but paler.
    pub fn sign(&self, sender: i64, color: Hsla, row: &RowContext) -> Option<Div> {
        let emoji = self.signs.get(&sender)?;
        let own = emoji.and_then(|id| custom_picture(id, 18., row.scale, &row.custom, &row.files, &row.motions.of(crate::media::power::EMOJI_STATUS)));
        let star = || icon("dialogs_dialogs_premium", color.opacity(115. / 255.), row.scale).into_any_element();
        let sign = own.map_or_else(star, |own| own.into_any_element());
        Some(div().flex_none().ml(px(3.)).size(px(SIGN - 3.)).child(sign))
    }

    pub fn has_sign(&self, sender: i64) -> bool {
        self.signs.contains_key(&sender)
    }
}

/// The room of a sign with the gap before it
pub const SIGN: f32 = 21.;

/// The room of a rank whose words are so wide, with msgPadding.right before it
pub fn room(role: Role, words: f32) -> f32 {
    11. + words + if role == Role::User { 0. } else { 10. }
}

/// The rank at the right: a pill for those who run the group.
pub fn pill(role: Role, rank: String) -> Div {
    let color = c(match role {
        Role::Owner => "rankOwnerFg",
        Role::Admin => "rankAdminFg",
        Role::User => "rankUserFg",
    });
    let high = LINE - 1.; // msgTagBadgePadding
    let plate = div().h(px(high)).line_height(px(high)).text_color(color).whitespace_nowrap().child(rank);
    let plate = plate.when(role != Role::User, |el| {
        el.px(px(5.)).rounded(px(high / 2.)).bg(color.opacity(0.15))
    });
    div().flex_none().ml_auto().pl(px(11.)).child(plate)
}

impl Rustgram {
    /// Finds out who runs the open group and what follows the names in it.
    pub fn name_marks(&self, chat: i64, cx: &mut Context<Self>) -> Marks {
        if !self.bar.shown.ranks.asked.replace(true) {
            self.ask_ranks(chat, cx);
        }
        let senders = self.rows.iter().filter_map(|row| match row {
            Row::Message { message, .. } => Some(message.sender_id),
            _ => None,
        });
        let sign = |id: i64| self.badges.get(&id).filter(|sign| sign.premium || sign.emoji.is_some());
        let signs = senders.filter_map(|id| Some((id, sign(id)?.emoji))).collect();
        Marks { signs, ranks: self.bar.shown.ranks.known.borrow().clone() }
    }

    /// Those who run the open large group, or nothing while that is not known:
    /// there is always an owner at least.
    pub fn chat_admins(&self, chat: i64) -> Option<Vec<i64>> {
        let known = self.bar.shown.ranks.known.borrow();
        let admins = known.keys().copied().collect();
        (self.td.is_none() || self.selected == Some(chat) && !known.is_empty()).then_some(admins)
    }

    fn ask_ranks(&self, chat: i64, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            self.bar.shown.ranks.known.replace(demo_ranks(chat));
            return;
        };
        cx.spawn(async move |this, cx| {
            let answer = functions::get_chat_administrators(chat, client).await;
            // Not everybody may ask, and then nobody has a rank.
            let Ok(ChatAdministrators::ChatAdministrators(found)) = answer else { return };
            let _ = this.update(cx, |this, cx| {
                if this.selected == Some(chat) {
                    this.bar.shown.ranks.known.replace(ranks_of(found.administrators, chat > CHANNELS));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

fn demo_ranks(chat: i64) -> HashMap<i64, (Role, String)> {
    let one = |user_id, title: &str, is_owner| types::ChatAdministrator { user_id, custom_title: title.into(), is_owner };
    match chat {
        9201 => ranks_of(vec![one(21, "", true), one(33, "", false), one(47, "казначей", false)], false),
        _ => HashMap::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::Origin;

    #[test]
    fn ranks_follow_who_has_written() {
        let ranks = demo_ranks(9201);
        assert_eq!((ranks[&21].0, ranks[&47].0, ranks[&47].1.as_str()), (Role::Owner, Role::Admin, "казначей"));
        let small = vec![types::ChatAdministrator { user_id: 5, custom_title: String::new(), is_owner: true }];
        assert!(ranks_of(small, true).is_empty());
        let marks = Marks { ranks, signs: HashMap::new() };
        let mut message = Message { sender_id: 21, ..Message::default() };
        assert_eq!(marks.rank(&message, -100).map(|(role, _)| role), Some(Role::Owner));
        message.sender_id = -200;
        assert_eq!(marks.rank(&message, -100), None);
        message.origin = Some(Origin { id: -200, name: "Канал".into() });
        assert_eq!(marks.rank(&message, -100).map(|(role, _)| role), Some(Role::User));
        (message.sender_id, message.signature) = (-100, "тайный".into());
        assert_eq!(marks.rank(&message, -100), Some((Role::User, "тайный".into())));
    }
}
