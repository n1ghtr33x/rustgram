//! What to do about those who wrote something bad: deleting, reporting,
//! removing and restricting in one box. moderate_messages_box.cpp.

use super::*;
use crate::{
    kit::boxes::{checkbox, label},
    kit::emoji,
    kit::lang::{tf, tn},
    kit::toggles::check,
    people::contacts::toggle as turn,
    settings::window::{Glyph, gap, head_named},
};
use gpui::{FontWeight, SharedString};

/// Who is moderated and what is chosen for them
#[derive(Clone, Default)]
pub struct Moderate {
    people: Vec<i64>,
    /// The messages that are deleted, with those who wrote them
    messages: Vec<(i64, i64)>,
    /// A message that is deleted already and can still be reported
    gone: Option<i64>,
    spam: Vec<i64>,
    erase: Vec<i64>,
    ban: Vec<i64>,
    /// Whether those who are chosen stay and may do less
    limit: bool,
    /// The choices whose people are shown one by one
    open: Vec<&'static str>,
}

type Chosen = fn(&mut Moderate) -> &mut Vec<i64>;

/// CalculateModerateOptions: the people behind messages, unless one of them
/// is `safe`
fn culprits(authors: impl Iterator<Item = i64>, safe: impl Fn(i64) -> bool) -> Option<Vec<i64>> {
    let mut people = Vec::new();
    for author in authors {
        // A channel or a chat has a number below zero.
        if author <= 0 || safe(author) {
            return None;
        }
        if !people.contains(&author) {
            people.push(author);
        }
    }
    Some(people).filter(|people| !people.is_empty())
}

impl Rustgram {
    /// Whether members of the chat can be moderated: small groups cannot do
    /// that.
    fn moderates(&self, chat: i64) -> bool {
        let Some(found) = self.chat(chat) else { return false };
        found.kind == ChatKind::Group && found.power.ban && found.power.erase && (self.td.is_none() || chat < CHANNELS)
    }

    /// Asks about deleting messages of members together with what to do about
    /// those who wrote them. `false` if there is nothing to choose.
    pub fn manage_moderates(&mut self, chat: i64, messages: &[i64], window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.moderates(chat) {
            return false;
        }
        // Until it is known who runs the group, nobody is offered to be removed.
        let Some(admins) = self.chat_admins(chat) else { return false };
        let known = self.known.get(&chat);
        let safe = |id: i64| {
            let status = known.and_then(|known| known.statuses.get(&id));
            id == self.me || admins.contains(&id) || matches!(status, Some(Status::Creator(_) | Status::Administrator(_)))
        };
        let found = messages.iter().filter_map(|id| self.message(chat, *id));
        let wrote: Vec<_> = found.filter(|message| message.service.is_none()).map(|message| (message.id, message.sender_id)).collect();
        if wrote.len() < messages.len() {
            return false;
        }
        let Some(people) = culprits(wrote.iter().map(|(_, author)| *author), safe) else { return false };
        self.ask_manage(chat, Page::Moderate, window, cx);
        if let Some(manage) = self.manage() {
            *manage.moderate = Moderate { people, messages: wrote, ..Moderate::default() };
        }
        true
    }

    /// Asks about removing one member, and about reporting what they wrote in
    /// a deleted message.
    pub fn manage_ban(&mut self, chat: i64, id: i64, gone: Option<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.ask_manage(chat, Page::Moderate, window, cx);
        if let Some(manage) = self.manage() {
            let spam = gone.map(|_| id).into_iter().collect();
            *manage.moderate = Moderate { people: vec![id], ban: vec![id], gone, spam, ..Moderate::default() };
        }
    }

    pub fn moderate_words(&self, manage: &Manage) -> (&'static str, &'static str) {
        match manage.moderate.messages.len() {
            0 => ("", t("lng_box_remove")),
            1 => (t("lng_delete_title_message_one"), t("lng_box_delete")),
            _ => ("", t("lng_box_delete")),
        }
    }

    /// A choice, and the people that it can be made for one by one
    fn moderate_choice(
        &self,
        manage: &Manage,
        id: &'static str,
        words: String,
        of: Chosen,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut now = manage.moderate.clone();
        let chosen = of(&mut now).clone();
        let people = now.people;
        let (count, open) = (people.len(), now.open.contains(&id));
        let scale = self.chat_list.scale;
        let change = |change: fn(&mut Moderate, Chosen, i64), who: i64| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                if let Some(manage) = this.manage() {
                    manage.error = None;
                    change(&mut manage.moderate, of, who);
                }
                cx.notify();
            })
        };
        let all = |moderate: &mut Moderate, of: Chosen, _| {
            let people = moderate.people.clone();
            let list = of(moderate);
            *list = if list.is_empty() { people } else { Vec::new() };
        };
        let one = |moderate: &mut Moderate, of: Chosen, who| turn(of(moderate), who);
        let line = checkbox(id, words, !chosen.is_empty(), scale).flex_1().min_w_0().on_click(change(all, 0));
        let more = (count > 1).then(|| {
            let arrow = if open { "info_edit_expand_arrow_small_flipped" } else { "info_edit_expand_arrow_small" };
            div()
                .id(SharedString::from(format!("{id}-more")))
                .flex_none()
                .mt(px(20.))
                .h(px(24.))
                .px(px(6.))
                .flex()
                .items_center()
                .rounded(px(12.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .font_weight(FontWeight::SEMIBOLD)
                .child(Glyph(arrow, "windowBoldFg", 1.))
                .child(count.to_string())
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(manage) = this.manage() {
                        turn(&mut manage.moderate.open, id);
                    }
                    cx.notify();
                }))
        });
        let rows = people.into_iter().filter(|_| open && count > 1).map(|who| {
            div()
                .id(SharedString::from(format!("{id}-{who}")))
                .mt(px(12.))
                .pl(px(34.))
                .flex()
                .items_center()
                .gap(px(10.))
                .cursor_pointer()
                .child(check(chosen.contains(&who), scale))
                .child(self.speaker_face(who, 28.).flex_none())
                .child(div().min_w_0().truncate().child(emoji::text(&self.name_seen(who))))
                .on_click(change(one, who))
        });
        div().child(div().flex().items_start().child(line).children(more)).children(rows)
    }

    pub fn moderate_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let (chat, moderate) = (manage.chat, &manage.moderate);
        let count = moderate.people.len();
        let one = moderate.people.first().filter(|_| count == 1);
        let name = one.map(|id| self.name_seen(*id)).unwrap_or_default();
        let title = match moderate.messages.len() {
            0 => {
                let key = if self.is_channel(chat) { "lng_profile_sure_kick_channel" } else { "lng_profile_sure_kick" };
                Some(label(&tf(key, &[("user", &name)])))
            }
            1 => None,
            many => {
                let title = tn("lng_delete_title_message_many", many as i64, &[]);
                Some(div().text_size(px(16.)).font_weight(FontWeight::SEMIBOLD).text_color(c("boxTitleFg")).child(title))
            }
        };
        let body = div().px(px(24.)).pb(px(12.)).children(title);
        if !self.moderates(chat) {
            return body;
        }
        let spam = (!moderate.messages.is_empty() || moderate.gone.is_some())
            .then(|| self.moderate_choice(manage, "moderate-spam", t("lng_report_spam").into(), |m| &mut m.spam, cx));
        let erase = match one {
            Some(_) => tf("lng_delete_all_from_user", &[("user", &name)]),
            None => t("lng_delete_sub_messages").into(),
        };
        let ban = match (moderate.limit, one) {
            (true, _) => tn("lng_restrict_user", count as i64, &[]),
            (_, Some(_)) => tf("lng_ban_specific_user", &[("user", &name)]),
            _ => t("lng_ban_users").into(),
        };
        let part = t(match (moderate.limit, count) {
            (true, 1) => "lng_restrict_user_full",
            (true, _) => "lng_restrict_users_full",
            (_, 1) => "lng_restrict_user_part",
            _ => "lng_restrict_users_part",
        });
        let arrow = if moderate.limit { "info_edit_expand_arrow_small_flipped" } else { "info_edit_expand_arrow_small" };
        let part = div()
            .id("moderate-part")
            .mt(px(16.))
            .px(px(24.))
            .py(px(10.))
            .bg(c("boxDividerBg"))
            .text_color(c("windowActiveTextFg"))
            .text_size(px(12.))
            .flex()
            .items_center()
            .cursor_pointer()
            // The arrow stands at the end of the words in all languages.
            .child(part.replace("{emoji}", "").trim().to_string())
            .child(Glyph(arrow, "windowActiveTextFg", 1.))
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(manage) = this.manage() {
                    let moderate = &mut manage.moderate;
                    moderate.limit = !moderate.limit;
                }
                cx.notify();
            }));
        let rights = moderate.limit.then(|| {
            let title = match count {
                1 => t("lng_restrict_users_part_single_header").into(),
                _ => tn("lng_restrict_users_part_header", count as i64, &[]),
            };
            div().child(gap()).child(head_named(title)).children(self.permission_rows(manage, cx))
        });
        let body = body
            .children(spam)
            .child(self.moderate_choice(manage, "moderate-erase", erase, |m| &mut m.erase, cx))
            .child(self.moderate_choice(manage, "moderate-ban", ban, |m| &mut m.ban, cx));
        div().child(body).child(part).children(rights)
    }

    pub fn do_moderate(&mut self, manage: Manage, window: &mut Window, cx: &mut Context<Self>) {
        let chat = manage.chat;
        let Moderate { messages, gone, spam, erase, ban, limit, .. } = *manage.moderate;
        let statuses = self.known.get(&chat).map(|known| &known.statuses);
        let status = |id: &i64| match limit {
            true => {
                let old = statuses.and_then(|statuses| statuses.get(id));
                (*id, self.limited_status(chat, old, manage.permissions.clone(), 0))
            }
            false => (*id, Status::Banned(Default::default())),
        };
        let ban: Vec<_> = ban.iter().map(status).collect();
        let deleted: Vec<i64> = messages.iter().map(|(id, _)| *id).collect();
        let Some(client) = self.client() else {
            if let Some(known) = self.known.get_mut(&chat) {
                known.statuses.extend(ban);
            }
            let all = self.chat(chat).map(|chat| chat.messages.iter());
            let all = all.into_iter().flatten().filter(|message| erase.contains(&message.sender_id));
            let deleted: Vec<i64> = all.map(|message| message.id).chain(deleted).collect();
            self.close_dialog(window, cx);
            self.show_members(chat);
            if !deleted.is_empty() {
                self.delete_messages(chat, deleted, true, cx);
            }
            if !spam.is_empty() {
                self.notify_user(t("lng_report_spam_done").into(), cx);
            }
            return;
        };
        let told = messages.iter().filter(|(_, author)| spam.contains(author)).map(|(id, _)| *id);
        let told: Vec<i64> = told.chain(gone.filter(|_| !spam.is_empty())).collect();
        let done = if told.is_empty() { "" } else { t("lng_report_spam_done") };
        self.chosen = Default::default();
        // Nothing is deleted if those who wrote it could not be removed.
        self.act(done, None, window, cx, async move {
            if !told.is_empty() {
                functions::report_supergroup_spam(CHANNELS - chat, told, client).await?;
            }
            for (id, status) in ban {
                functions::set_chat_member_status(chat, user(id), status, client).await?;
            }
            if !deleted.is_empty() {
                functions::delete_messages(chat, deleted, true, client).await?;
            }
            for id in erase {
                functions::delete_chat_messages_by_sender(chat, user(id), client).await?;
            }
            Ok(chat)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_those_are_moderated_who_can_be() {
        let safe = |id| id == 1 || id == 5;
        let find = |authors: &[i64]| culprits(authors.iter().copied(), safe);
        assert_eq!(find(&[2, 3, 2]), Some(vec![2, 3]));
        assert_eq!(find(&[2, 1]), None);
        assert_eq!(find(&[2, 5]), None);
        assert_eq!(find(&[2, -100]), None);
        assert_eq!(find(&[]), None);
    }
}
