//! Lists of people that admins look through: the admins, those who are
//! restricted or removed, who asks to be let in and who has come by a link.
//! Also choosing somebody for such a list. edit_participants_box.cpp,
//! edit_peer_requests_box.cpp and AddSpecialBoxController.

use super::*;
use crate::{
    kit::field::search,
    kit::lang::tf,
    messages::later::small,
    settings::window::{gap, note, person_row, row, row_link},
};
use gpui::{MouseButton, MouseDownEvent, SharedString};
use std::time::Duration;
use tdlib_rs::enums::{ChatInviteLinkMembers, ChatJoinRequests, Chats, SupergroupMembersFilter as Filter, Users};

/// How many people come at once, kParticipantsPerPage
const MANY: i32 = 200;
/// Those who ask to be let in come in smaller parts.
const ASKS: i32 = 100;

/// What a list of people is about
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Role {
    Members,
    Admins,
    /// Members who may do less than the others
    Exceptions,
    Removed,
    /// Who asks to be let in, in general or by one link
    Asking,
    Asked,
    /// Who has come by a link
    Joined,
}

/// Somebody in a list
#[derive(Clone, Debug, Default)]
pub struct Fellow {
    id: i64,
    status: Option<Status>,
    /// Who has made them what they are
    by: i64,
    date: i64,
    bio: String,
}

/// The list that is open
#[derive(Clone, Default)]
pub struct Crew {
    people: Vec<Fellow>,
    query: String,
    /// How many Telegram has sent for these words
    asked: i32,
    ready: bool,
    busy: bool,
    end: bool,
}

/// What a part of a list is asked for with
struct Part {
    chat: i64,
    role: Role,
    choose: bool,
    link: String,
    query: String,
    from: i32,
    last: Option<Fellow>,
}

fn fellow(member: types::ChatMember) -> Option<Fellow> {
    let MessageSender::User(user) = member.member_id else { return None };
    let date = member.joined_chat_date as i64;
    Some(Fellow { id: user.user_id, status: Some(member.status), by: member.inviter_user_id, date, bio: String::new() })
}

/// Whether somebody with this status is in a list
fn belongs(role: Role, status: &Status) -> bool {
    match role {
        Role::Members => is_member(status),
        Role::Admins => matches!(status, Status::Creator(_) | Status::Administrator(_)),
        Role::Exceptions => matches!(status, Status::Restricted(_)),
        Role::Removed => matches!(status, Status::Banned(_)),
        _ => false,
    }
}

/// The next people of a list, and how many Telegram has sent
async fn part(ask: Part, client: i32) -> Result<(Vec<Fellow>, i32), types::Error> {
    let Part { chat, role, choose, link, query, from, last } = ask;
    match role {
        Role::Asking | Role::Asked => {
            let last = last.map(|last| types::ChatJoinRequest { user_id: last.id, date: last.date as i32, bio: last.bio });
            let ChatJoinRequests::ChatJoinRequests(found) =
                functions::get_chat_join_requests(chat, link, query, last, ASKS, client).await?;
            let found = found.requests.into_iter();
            let people = found.map(|ask| Fellow { id: ask.user_id, date: ask.date as i64, bio: ask.bio, ..Default::default() });
            let people: Vec<_> = people.collect();
            let count = people.len() as i32;
            return Ok((people, count));
        }
        Role::Joined => {
            let last = last.map(|last| types::ChatInviteLinkMember {
                user_id: last.id,
                joined_chat_date: last.date as i32,
                via_chat_folder_invite_link: false,
                approver_user_id: last.by,
            });
            let ChatInviteLinkMembers::ChatInviteLinkMembers(found) =
                functions::get_chat_invite_link_members(chat, link, false, last, ASKS, client).await?;
            let people: Vec<_> = found
                .members
                .into_iter()
                .map(|one| Fellow {
                    id: one.user_id,
                    by: one.approver_user_id,
                    date: one.joined_chat_date as i64,
                    ..Default::default()
                })
                .collect();
            let count = people.len() as i32;
            return Ok((people, count));
        }
        _ => {}
    }
    let members = if chat < CHANNELS {
        let words = query.clone();
        let filter = match role {
            _ if (choose || role == Role::Members) && query.is_empty() => None,
            _ if choose || role == Role::Members => Some(Filter::Search(types::SupergroupMembersFilterSearch { query: words })),
            Role::Admins => Some(Filter::Administrators),
            Role::Exceptions => Some(Filter::Restricted(types::SupergroupMembersFilterRestricted { query: words })),
            _ => Some(Filter::Banned(types::SupergroupMembersFilterBanned { query: words })),
        };
        let ChatMembers::ChatMembers(found) =
            functions::get_supergroup_members(CHANNELS - chat, filter, from, MANY, client).await?;
        found.members
    } else {
        // A small group is all there at once.
        let BasicGroupFullInfo::BasicGroupFullInfo(info) =
            functions::get_basic_group_full_info(-chat, client).await?;
        if from == 0 { info.members } else { Vec::new() }
    };
    let count = members.len() as i32;
    let small = chat >= CHANNELS && !choose;
    let mut people: Vec<_> = members
        .into_iter()
        .filter_map(fellow)
        .filter(|one| !small || one.status.as_ref().is_some_and(|status| belongs(role, status)))
        .collect();
    if choose && from == 0 && !query.is_empty() {
        let mut more = match functions::search_contacts(query.clone(), 50, client).await {
            Ok(Users::Users(found)) => found.user_ids,
            Err(_) => Vec::new(),
        };
        if let Ok(Chats::Chats(found)) = functions::search_public_chats(query, client).await {
            // Only a chat with a person has a number above zero.
            more.extend(found.chat_ids.into_iter().filter(|id| *id > 0));
        }
        for id in more {
            if people.iter().all(|one| one.id != id) {
                people.push(Fellow { id, ..Default::default() });
            }
        }
    }
    Ok((people, count))
}

impl Crew {
    /// Whether not everybody of so many is shown
    pub fn fewer(&self, count: i32) -> bool {
        self.query.is_empty() && !self.busy && self.end && (self.people.len() as i32) < count
    }

    /// Takes somebody out of the list, or everybody
    pub fn forget(&mut self, person: Option<i64>) {
        self.people.retain(|one| person.is_some_and(|person| person != one.id));
    }

    /// What is known of those in the list
    pub fn statuses(&self) -> Vec<(i64, Status)> {
        self.people.iter().filter_map(|one| Some((one.id, one.status.clone()?))).collect()
    }
}

/// When somebody has asked to be let in
fn asked_words(date: i64) -> String {
    let time = model::clock(date);
    match model::day(model::now()) - model::day(date) {
        0 => tf("lng_group_requests_status_today", &[("time", &time)]),
        1 => tf("lng_group_requests_status_yesterday", &[("time", &time)]),
        _ => tf("lng_group_requests_status_date_time", &[("date", &model::day_label(date)), ("time", &time)]),
    }
}

impl Role {
    pub fn title(self, channel: bool, choose: bool) -> &'static str {
        t(match (self, channel) {
            (Self::Members, false) if choose => "lng_channel_add_members",
            (Self::Members, true) if choose => "lng_channel_add_users",
            (Self::Admins, _) if choose => "lng_channel_add_admin",
            (Self::Exceptions, _) if choose => "lng_channel_add_exception",
            (Self::Removed, _) if choose => "lng_channel_add_removed",
            (Self::Members, false) => "lng_profile_participants_section",
            (Self::Members, true) => "lng_profile_subscribers_section",
            (Self::Admins, _) => "lng_channel_admins",
            (Self::Exceptions, _) => "lng_exceptions_list_title",
            (Self::Removed, _) => "lng_removed_list_title",
            (Self::Asking | Self::Asked, false) => "lng_manage_peer_requests",
            (Self::Asking | Self::Asked, true) => "lng_manage_peer_requests_channel",
            (Self::Joined, _) => "own_manage_joined",
        })
    }

    /// The page that the list is opened from
    pub fn parent(self) -> Page {
        match self {
            Self::Asked | Self::Joined => Page::Link,
            _ => Page::Main,
        }
    }
}

impl Rustgram {
    /// The list of people, or the choice of one, that is open
    fn crew_role(&mut self) -> Option<(Role, bool)> {
        match self.manage()?.page {
            Page::Crew(role) => Some((role, false)),
            Page::Choose(role) => Some((role, true)),
            _ => None,
        }
    }

    /// How many admins, restricted people, removed ones and members there are
    pub fn crew_counts(&self, chat: i64) -> [usize; 4] {
        let Some(known) = self.known.get(&chat) else { return [0; 4] };
        if self.td.is_some() && chat < CHANNELS {
            return known.counts.map(|count| count.max(0) as usize);
        }
        [Role::Admins, Role::Exceptions, Role::Removed, Role::Members]
            .map(|role| known.statuses.values().filter(|status| belongs(role, status)).count())
    }

    /// Asks for the open list once more. Those who are shown stay until the
    /// others have come.
    pub fn crew_again(&mut self, cx: &mut Context<Self>) {
        if self.crew_role().is_none() {
            return;
        }
        if let Some(manage) = self.manage() {
            let crew = &mut manage.crew;
            *crew = Crew { people: std::mem::take(&mut crew.people), query: crew.query.clone(), ..Crew::default() };
        }
        self.load_crew(cx);
    }

    /// Other words in the field for looking for somebody
    pub fn crew_typed(&mut self, query: String, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(manage) = self.manage().filter(|manage| manage.crew.query != query) else { return };
        // Those who are shown stay until the others have come.
        manage.crew = Crew { people: std::mem::take(&mut manage.crew.people), query: query.clone(), ..Crew::default() };
        let number = manage.number;
        if client.is_none() {
            return self.load_crew(cx);
        }
        cx.spawn(async move |this, cx| {
            // AutoSearchTimeout
            cx.background_executor().timer(Duration::from_millis(900)).await;
            let _ = this.update(cx, |this, cx| {
                if this.manage().is_some_and(|manage| manage.number == number && manage.crew.query == query) {
                    this.load_crew(cx);
                }
            });
        })
        .detach();
    }

    /// Asks for the next people of the open list.
    pub fn load_crew(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some((role, choose)) = self.crew_role() else { return };
        let Some(manage) = self.manage().filter(|manage| !manage.crew.busy && !manage.crew.end) else { return };
        let (chat, number) = (manage.chat, manage.number);
        let Some(client) = client else {
            let query = manage.crew.query.to_lowercase();
            let mut people = self.made_up_crew(chat, role, choose);
            people.retain(|one| self.name_seen(one.id).to_lowercase().contains(&query));
            if let Some(manage) = self.manage() {
                manage.crew = Crew { people, query: manage.crew.query.clone(), ready: true, end: true, ..Crew::default() };
            }
            return cx.notify();
        };
        manage.crew.busy = true;
        let (query, from) = (manage.crew.query.clone(), manage.crew.asked);
        let link = if matches!(role, Role::Asked | Role::Joined) { manage.chosen.clone() } else { String::new() };
        let last = manage.crew.people.last().filter(|_| from > 0).cloned();
        let ask = Part { chat, role, choose, link, query: query.clone(), from, last };
        cx.spawn(async move |this, cx| {
            let found = part(ask, client).await;
            let _ = this.update(cx, |this, cx| {
                let me = this.me;
                let here = |manage: &mut Manage| manage.number == number && manage.crew.query == query;
                if !this.manage().is_some_and(here) {
                    return;
                }
                let (mut people, count) = match found {
                    Ok(found) => found,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        if let Some(manage) = this.manage() {
                            manage.error = Some(explain(&error.message));
                        }
                        (Vec::new(), 0)
                    }
                };
                // Telegram finds admins by no words, and nobody in a small
                // group. Those without a status were found elsewhere.
                if chat >= CHANNELS || (role == Role::Admins && !choose) {
                    let words = query.to_lowercase();
                    people.retain(|one| one.status.is_none() || this.name_seen(one.id).to_lowercase().contains(&words));
                }
                people.retain(|one| !choose || one.id != me);
                let faces = people.iter().filter_map(|one| this.people.get(&one.id)).map(|person| person.photo);
                let faces: Vec<i32> = faces.filter(|id| *id != 0).collect();
                this.want_files(&faces, cx);
                if let Some(known) = this.known.get_mut(&chat) {
                    let status = |one: &Fellow| Some((one.id, one.status.clone()?));
                    known.statuses.extend(people.iter().filter_map(status));
                    known.made.extend(people.iter().filter(|one| one.status.is_some()).map(|one| (one.id, (one.by, one.date))));
                }
                let Some(manage) = this.manage() else { return };
                let crew = &mut manage.crew;
                if crew.asked == 0 {
                    crew.people.clear();
                }
                people.retain(|one| crew.people.iter().all(|other| other.id != one.id));
                (crew.asked, crew.busy, crew.ready) = (crew.asked + count, false, true);
                crew.end = count == 0 || (choose && query.is_empty() && crew.asked >= MANY);
                crew.people.extend(people);
                cx.notify();
            });
        })
        .detach();
    }

    fn made_up_crew(&self, chat: i64, role: Role, choose: bool) -> Vec<Fellow> {
        let now = model::now();
        let Some(known) = self.known.get(&chat) else { return Vec::new() };
        if matches!(role, Role::Asking | Role::Asked) {
            let ask = |(at, id): (usize, &i64)| Fellow {
                id: *id,
                date: now - (at as i64 + 1) * 5400,
                bio: if at == 0 { "Люблю стратегии и чай".into() } else { String::new() },
                ..Default::default()
            };
            return known.asking.iter().enumerate().map(ask).collect();
        }
        if role == Role::Joined {
            let ago = [(21, 7200), (33, 90_000), (47, 400_000)];
            return ago.map(|(id, ago)| Fellow { id, date: now - ago, ..Default::default() }).into();
        }
        let mut people: Vec<_> = known
            .statuses
            .iter()
            .filter(|(id, status)| if choose { **id != self.me && is_member(status) } else { belongs(role, status) })
            .map(|(id, status)| Fellow { id: *id, status: Some(status.clone()), by: self.me, date: now - id * 9000, bio: String::new() })
            .collect();
        if choose {
            let others = self.people.iter().filter(|(id, person)| person.contact && !known.statuses.contains_key(*id));
            people.extend(others.map(|(id, _)| Fellow { id: *id, ..Default::default() }));
        }
        people.sort_by_key(|one| (rank(one.status.as_ref()), one.id));
        people
    }

    /// What stands under a name
    fn crew_words(&self, chat: i64, role: Role, choose: bool, one: &Fellow) -> String {
        let by = |key: &str| if one.by == 0 { String::new() } else { tf(key, &[("user", &self.name_seen(one.by))]) };
        let last = |person: &crate::people::profile::Person| match person.online {
            true => t("lng_status_online").to_string(),
            false => person.status.clone(),
        };
        match role {
            _ if choose => match one.status.as_ref().map(|status| role_words(status)) {
                Some(words) if !words.is_empty() => words.into(),
                _ => self.people.get(&one.id).map(last).unwrap_or_default(),
            },
            Role::Admins if matches!(one.status, Some(Status::Creator(_))) => t("lng_channel_admin_status_creator").into(),
            Role::Admins => by("lng_channel_admin_status_promoted_by"),
            Role::Exceptions => by("lng_channel_banned_status_restricted_by"),
            Role::Removed => by("lng_channel_banned_status_removed_by"),
            Role::Members => self.people.get(&one.id).map(last).unwrap_or_default(),
            Role::Asking | Role::Asked => asked_words(one.date),
            Role::Joined if one.by != 0 && chat < CHANNELS => {
                let by = self.name_seen(one.by);
                format!("{}, {}", crate::media::viewer::when(one.date), tf("own_manage_let_in_by", &[("user", &by)]))
            }
            _ => crate::media::viewer::when(one.date),
        }
    }

    /// PeerListBox: Enter presses the first who is found.
    pub fn crew_enter(&mut self, role: Role, choose: bool, query: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(crew) = self.manage().map(|manage| &manage.crew) else { return };
        // The answer may be still on its way.
        let found = crew.ready && !query.is_empty() && crew.query == query;
        if let Some(one) = crew.people.first().filter(|_| found).cloned() {
            self.crew_press(role, choose, one, window, cx);
        }
    }

    fn crew_press(&mut self, role: Role, choose: bool, one: Fellow, window: &mut Window, cx: &mut Context<Self>) {
        let id = one.id;
        let Some(chat) = self.manage().map(|manage| manage.chat) else { return };
        let status = self.known.get(&chat).and_then(|known| known.statuses.get(&id)).cloned();
        let admin = matches!(status, Some(Status::Administrator(_)));
        let power = self.chat(chat).map(|chat| chat.power).unwrap_or_default();
        match role {
            Role::Admins if !matches!(status, Some(Status::Creator(_))) => {
                self.manage_person(Page::Admin(id), window, cx)
            }
            Role::Members if admin && power.promote && self.may_edit_admin(chat, id) => {
                self.manage_person(Page::Admin(id), window, cx)
            }
            // In a channel there is nothing that a subscriber could be denied.
            Role::Members if self.may_limit(chat, id) && !self.is_channel(chat) => {
                self.manage_person(Page::Limit(id), window, cx)
            }
            Role::Exceptions => match status {
                Some(Status::Creator(_)) => self.notify_user(t("lng_error_cant_ban_admin").into(), cx),
                Some(Status::Administrator(admin)) if !admin.can_be_edited => {
                    self.notify_user(t("lng_error_cant_ban_admin").into(), cx)
                }
                Some(Status::Administrator(_)) => {
                    let words = t("lng_sure_ban_admin").into();
                    self.manage_quest("", words, t("lng_box_yes"), cx, move |this, _, window, cx| {
                        this.manage_person(Page::Limit(id), window, cx)
                    })
                }
                _ => self.manage_person(Page::Limit(id), window, cx),
            },
            Role::Removed if choose => self.manage_kick(id, cx),
            _ => {
                self.close_boxes(window, cx);
                self.open_profile(id, cx);
            }
        }
    }

    pub fn crew_page(&self, manage: &Manage, role: Role, choose: bool, cx: &mut Context<Self>) -> Div {
        let (chat, crew) = (manage.chat, &manage.crew);
        let channel = self.is_channel(chat);
        let power = self.chat(chat).map(|chat| chat.power).unwrap_or_default();
        // The users of a small group cannot be looked for by Telegram, but it
        // is all there.
        let find = (role != Role::Joined).then(|| div().pb(px(10.)).child(search(&manage.first)));
        let add = match role {
            _ if choose => None,
            Role::Members if power.invite => Some(role.title(channel, true)),
            Role::Admins if power.promote => Some(role.title(channel, true)),
            Role::Exceptions | Role::Removed if power.ban => Some(role.title(channel, true)),
            _ => None,
        };
        let add = add.map(|label| {
            div().child(row("crew-add", label, String::new()).text_color(c("lightButtonFg")).on_click(cx.listener(
                move |this, _, window, cx| match role {
                    Role::Members => this.ask_adding(chat, window, cx),
                    _ => this.ask_manage(chat, Page::Choose(role), window, cx),
                },
            )))
        });
        let above = self.rare_above(chat, role, cx).filter(|_| !choose);
        let empty = crew.people.is_empty().then(|| {
            let words = match (role, channel) {
                _ if !crew.ready => t("lng_contacts_loading"),
                (Role::Asking | Role::Asked, false) if crew.query.is_empty() => t("lng_group_requests_none"),
                (Role::Asking | Role::Asked, true) if crew.query.is_empty() => t("lng_group_requests_none_channel"),
                (Role::Joined, _) => t("lng_group_invite_no_joined"),
                _ => t("lng_blocked_list_not_found"),
            };
            div().px(px(22.)).py(px(24.)).text_center().text_color(c("windowSubTextFg")).child(words)
        });
        let rows = crew.people.iter().map(|one| {
            let (id, words) = (one.id, self.crew_words(chat, role, choose, one));
            let face = self.speaker_face(id, 42.);
            let answers = matches!(role, Role::Asking | Role::Asked).then(|| {
                let answer = |key: &'static str, label, color: &str, approve| {
                    small((key, id as u64), t(label), color).on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.answer_asks(chat, Some(id), approve, cx)
                    }))
                };
                let yes = if channel { "lng_group_requests_add_channel" } else { "lng_group_requests_add" };
                let yes = answer("ask-yes", yes, "windowActiveTextFg", true);
                let no = answer("ask-no", "lng_group_requests_dismiss", "attentionButtonFg", false);
                // requestAcceptPosition and requestsRejectButton
                let bio = (!one.bio.is_empty()).then(|| {
                    let bio = div().pb(px(6.)).line_clamp(2).text_color(c("windowSubTextFg"));
                    bio.child(crate::kit::emoji::text(&one.bio))
                });
                let answers = div().flex().gap(px(16.)).child(yes).child(no);
                div().pl(px(76.)).pr(px(22.)).pb(px(8.)).children(bio).child(answers)
            });
            let editable = match &one.status {
                Some(Status::Administrator(admin)) if role == Role::Admins => admin.can_be_edited && power.promote,
                _ => self.may_limit(chat, id),
            };
            let taken = match role {
                Role::Members | Role::Admins => Some(t("lng_profile_kick")),
                Role::Exceptions | Role::Removed => Some(t("lng_profile_delete_removed")),
                _ => None,
            };
            let taken = taken.filter(|_| !choose && editable).map(|label| {
                let (view, free) = (cx.weak_entity(), freed(one.status.as_ref()));
                row_link(label, move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| match role {
                        Role::Members => this.manage_kick(id, cx),
                        Role::Admins => this.manage_dismiss(id, cx),
                        _ => this.set_member(chat, id, free.clone(), Some(Page::Crew(role)), window, cx),
                    });
                })
            });
            let rank = Some(self.role_of(chat, id)).filter(|rank| role == Role::Members && !choose && !rank.is_empty());
            let rank = rank.map(|rank| {
                let small = div().flex_none().text_size(px(12.)).text_color(c("windowSubTextFg"));
                small.child(crate::kit::emoji::text(&rank))
            });
            let pressed = one.clone();
            let words = SharedString::from(words);
            let row = person_row(format!("fellow-{id}"), face, &self.name_seen(id), words)
                .children(rank)
                .children(taken)
                .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.open_member_menu(chat, id, event.position, cx);
                }))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.crew_press(role, choose, pressed.clone(), window, cx)
                }));
            div().child(row).children(answers)
        });
        let rows: Vec<_> = rows.collect();
        let more = (crew.ready && !crew.end && !crew.busy)
            .then(|| self.when_near(cx, |this, cx| this.load_crew(cx)));
        let every = (role == Role::Asking && crew.people.len() > 1 && crew.query.is_empty()).then(|| {
            let every = |id: &'static str, label, color: &str, approve| {
                small(id, t(label), color).on_click(cx.listener(move |this, _, window, cx| {
                    this.ask(Dialog::Sure(Sure::Everybody { chat, approve }), window, cx)
                }))
            };
            div()
                .px(px(22.))
                .py(px(10.))
                .flex()
                .gap(px(16.))
                .child(every("asks-yes", "own_manage_let_all", "windowActiveTextFg", true))
                .child(every("asks-no", "own_manage_dismiss_all", "attentionButtonFg", false))
        });
        let about = (role == Role::Removed && !choose).then(|| {
            let key = if channel { "lng_channel_removed_list_about" } else { "lng_group_removed_list_about" };
            div().child(note(t(key)).pt(px(10.))).child(gap())
        });
        div()
            .children(above)
            .children(find)
            .children(add)
            .children(about)
            .children(every)
            .children(rows)
            .children(empty)
            .children(more)
    }
}

fn role_words(status: &Status) -> &'static str {
    match status {
        Status::Creator(_) => t("lng_channel_admin_status_creator"),
        Status::Administrator(_) => t("own_manage_admin"),
        Status::Restricted(_) => t("own_manage_limited"),
        _ => "",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn people_belong_to_one_list() {
        let limited = Status::Restricted(types::ChatMemberStatusRestricted { is_member: true, ..Default::default() });
        let all = [
            (Status::Creator(Default::default()), Some(Role::Admins)),
            (Status::Administrator(Default::default()), Some(Role::Admins)),
            (limited, Some(Role::Exceptions)),
            (Status::Banned(Default::default()), Some(Role::Removed)),
            (Status::Member(Default::default()), None),
            (Status::Left, None),
        ];
        for (status, own) in all {
            let found = [Role::Admins, Role::Exceptions, Role::Removed].into_iter().find(|role| belongs(*role, &status));
            assert_eq!(found, own);
        }
    }
}
