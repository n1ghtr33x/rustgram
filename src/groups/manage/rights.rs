//! What members may do, for how long somebody may not, and what admins may:
//! edit_peer_permissions_box.cpp and edit_participant_box.cpp.

use super::*;
use crate::{
    kit::lang::{tf, tn},
    settings::{
        account::Step,
        window::{Glyph, choice, danger, gap, head, note, note_link, plain_row, row, slider_of, switch_of, toggle},
    },
    media::viewer::full_date,
};
use gpui::{FontWeight, Stateful};

/// Yes or no, with the key of its name
pub type Flag<T> = (&'static str, fn(&mut T) -> &mut bool);

/// A line of a list of flags: one of them, or several that are folded under a
/// name of their own
pub enum Entry<T: 'static> {
    One(Flag<T>),
    Many(&'static str, &'static [Flag<T>]),
}

use Entry::{Many, One};

/// Where the flags of a box and the groups that are unfolded are kept
type Shown<T> = fn(&mut Rustgram) -> Option<(&mut T, &mut Vec<&'static str>)>;

const TEXT: Flag<ChatPermissions> = ("lng_rights_chat_send_text", |p| &mut p.can_send_basic_messages);
const EMBED: Flag<ChatPermissions> = ("lng_rights_chat_send_links", |p| &mut p.can_add_link_previews);

/// RestrictionLabels
pub const PERMISSIONS: [Entry<ChatPermissions>; 6] = [
    One(TEXT),
    Many(
        "lng_rights_chat_send_media",
        &[
            ("lng_rights_chat_photos", |p| &mut p.can_send_photos),
            ("lng_rights_chat_videos", |p| &mut p.can_send_videos),
            ("lng_rights_chat_video_messages", |p| &mut p.can_send_video_notes),
            ("lng_rights_chat_music", |p| &mut p.can_send_audios),
            ("lng_rights_chat_voice_messages", |p| &mut p.can_send_voice_notes),
            ("lng_rights_chat_files", |p| &mut p.can_send_documents),
            ("lng_rights_chat_stickers", |p| &mut p.can_send_other_messages),
            EMBED,
            ("lng_rights_chat_send_polls", |p| &mut p.can_send_polls),
        ],
    ),
    One(("lng_rights_chat_add_members", |p| &mut p.can_invite_users)),
    One(("lng_rights_group_add_topics", |p| &mut p.can_create_topics)),
    One(("lng_rights_group_pin", |p| &mut p.can_pin_messages)),
    One(("lng_rights_group_info", |p| &mut p.can_change_info)),
];

const STORIES: Entry<Rights> = Many(
    "lng_rights_channel_manage_stories",
    &[
        ("lng_rights_channel_post_stories", |r| &mut r.can_post_stories),
        ("lng_rights_channel_edit_stories", |r| &mut r.can_edit_stories),
        ("lng_rights_channel_delete_stories", |r| &mut r.can_delete_stories),
    ],
);

const TOPICS: Flag<Rights> = ("lng_rights_group_topics", |r| &mut r.can_manage_topics);
const INVITE: Flag<Rights> = ("lng_rights_group_invite", |r| &mut r.can_invite_users);

/// AdminRightLabels
const GROUP_RIGHTS: [Entry<Rights>; 10] = [
    One(("lng_rights_group_info", |r| &mut r.can_change_info)),
    One(("lng_rights_group_delete", |r| &mut r.can_delete_messages)),
    One(("lng_rights_group_ban", |r| &mut r.can_restrict_members)),
    One(INVITE),
    One(TOPICS),
    One(("lng_rights_group_pin", |r| &mut r.can_pin_messages)),
    STORIES,
    One(("lng_rights_group_manage_calls", |r| &mut r.can_manage_video_chats)),
    One(("lng_rights_group_anonymous", |r| &mut r.is_anonymous)),
    One(("lng_rights_add_admins", |r| &mut r.can_promote_members)),
];

const CHANNEL_RIGHTS: [Entry<Rights>; 8] = [
    One(("lng_rights_channel_info", |r| &mut r.can_change_info)),
    Many(
        "lng_rights_channel_manage",
        &[
            ("lng_rights_channel_post", |r| &mut r.can_post_messages),
            ("lng_rights_channel_edit", |r| &mut r.can_edit_messages),
            ("lng_rights_channel_delete", |r| &mut r.can_delete_messages),
        ],
    ),
    STORIES,
    One(INVITE),
    One(("lng_rights_channel_manage_calls", |r| &mut r.can_manage_video_chats)),
    One(("lng_rights_channel_manage_direct", |r| &mut r.can_manage_direct_messages)),
    One(("lng_rights_add_admins", |r| &mut r.can_promote_members)),
    One(("lng_rights_group_ban", |r| &mut r.can_restrict_members)),
];

/// All the rights that an admin can have there
pub fn rights_of(channel: bool) -> &'static [Entry<Rights>] {
    if channel { &CHANNEL_RIGHTS } else { &GROUP_RIGHTS }
}

/// What a new admin may do: EditAdminBox::defaultRights, and those of a small
/// group, which has no others, ChatData::defaultAdminRights
pub fn first_rights(channel: bool, small: bool) -> Rights {
    Rights {
        can_manage_chat: true,
        can_change_info: true,
        can_delete_messages: true,
        can_post_stories: !small,
        can_edit_stories: !small,
        can_delete_stories: !small,
        can_invite_users: true,
        can_manage_video_chats: true,
        can_restrict_members: true,
        can_pin_messages: !channel,
        can_manage_topics: !channel && !small,
        can_post_messages: channel,
        can_edit_messages: channel,
        can_manage_direct_messages: channel,
        ..Default::default()
    }
}

/// Whether a small group can give these rights without being raised
pub fn small_rights(rights: &Rights) -> bool {
    let (mut rights, mut usual) = (rights.clone(), first_rights(false, true));
    flags(&GROUP_RIGHTS).filter(|(key, _)| *key != TOPICS.0).all(|(_, flag)| *flag(&mut rights) == *flag(&mut usual))
}

/// What an admin gets when `chosen` is saved. What the user cannot change
/// stays as it was, and so does what the box does not show.
fn given(
    old: Option<&Rights>,
    mut chosen: Rights,
    list: &'static [Entry<Rights>],
    forum: bool,
    mut own: Rights,
    lock: impl Fn(&'static str) -> Option<(&'static str, bool)>,
) -> Rights {
    let mut given = old.cloned().unwrap_or(Rights { can_manage_chat: true, ..Default::default() });
    for (key, flag) in flags(list).filter(|(key, _)| forum || *key != TOPICS.0) {
        match lock(key) {
            None => *flag(&mut given) = *flag(&mut chosen),
            Some((_, everybody)) => *flag(&mut given) |= everybody && *flag(&mut own),
        }
    }
    given
}

/// What somebody becomes who is free again: who was removed, or has left,
/// does not come back by that.
pub fn freed(status: Option<&Status>) -> Status {
    match status.is_none_or(is_member) {
        true => Status::Member(Default::default()),
        false => Status::Left,
    }
}

/// The spans of a restriction; a longer number is the time when it ends.
const SPANS: [i64; 3] = [0, DAY as i64, 7 * DAY as i64];

impl<T> Entry<T> {
    pub fn flags(&self) -> &[Flag<T>] {
        match self {
            One(flag) => std::slice::from_ref(flag),
            Many(_, flags) => flags,
        }
    }
}

pub fn flags<T>(list: &'static [Entry<T>]) -> impl Iterator<Item = &'static Flag<T>> {
    list.iter().flat_map(Entry::flags)
}

/// How many flags are on, of how many
pub fn count_flags<T: Clone>(list: &'static [Entry<T>], now: &T) -> (usize, usize) {
    let mut now = now.clone();
    let on = flags(list).filter(|(_, flag)| *flag(&mut now)).count();
    (on, flags(list).count())
}

pub fn everything() -> ChatPermissions {
    let mut all = ChatPermissions::default();
    flags(&PERMISSIONS).for_each(|(_, flag)| *flag(&mut all) = true);
    all
}

/// Dependencies(ChatRestrictions): links need words around them.
fn settle(permissions: &mut ChatPermissions, changed: &str) {
    if changed == TEXT.0 && !permissions.can_send_basic_messages {
        permissions.can_add_link_previews = false;
    }
    if changed == EMBED.0 && permissions.can_add_link_previews {
        permissions.can_send_basic_messages = true;
    }
}

/// Whether what members may do is less than everything: HasSendRestrictions
fn limited(permissions: &ChatPermissions) -> bool {
    PERMISSIONS[..2].iter().flat_map(Entry::flags).any(|(_, flag)| !*flag(&mut permissions.clone()))
}

/// The end of a restriction for Telegram
pub fn end_of(until: i64) -> i32 {
    if until > 0 && until <= SPANS[2] { (model::now() + until) as i32 } else { until as i32 }
}

/// What a flag looks like: rightsButton. The switch is red while it is off.
fn flag_row(id: &'static str, label: &'static str, on: bool, locked: bool, inside: bool) -> Stateful<Div> {
    let lock = locked.then(|| {
        let knob = if on { 15. } else { 1. };
        let place = div().absolute().left(px(knob)).top(px(1.)).size(px(18.));
        let color = if on { "windowBgActive" } else { "attentionButtonFg" };
        place.flex().items_center().justify_center().child(Glyph("info_info_rights_lock", color, 1.))
    });
    let switch = switch_of(format!("{id}-switch"), on, "windowBgActive", "attentionButtonFg");
    plain_row(id)
        .min_h(px(36.))
        .py(px(8.))
        .when(inside, |el| el.pl(px(44.)))
        .child(div().min_w_0().child(label))
        .child(div().flex_none().relative().child(switch).children(lock))
}

impl Rustgram {
    /// The rows of a list of flags. `lock` tells why one of them cannot be
    /// changed, and `of` where the flags and the groups that are unfolded
    /// are kept.
    pub fn flag_rows<T: Clone + 'static>(
        &self,
        list: &'static [Entry<T>],
        (mut now, unfolded): (T, &[&'static str]),
        lock: impl Fn(&'static str) -> Option<&'static str>,
        of: Shown<T>,
        (name, settle): (impl Fn(&'static str) -> &'static str, fn(&mut T, &str)),
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let mut rows = Vec::new();
        for entry in list {
            let open = match entry {
                One(_) => true,
                Many(name, all) => {
                    let name = *name;
                    let on = all.iter().filter(|(_, flag)| *flag(&mut now)).count();
                    let locks: Vec<_> = all.iter().map(|(key, _)| lock(key)).collect();
                    let locked = locks.iter().all(Option::is_some).then(|| locks[0]).flatten();
                    let open = unfolded.contains(&name);
                    let arrow = ["info_edit_expand_arrow_small", "info_edit_expand_arrow_small_flipped"];
                    let turn = div().id("turn").absolute().right_0().top_0().bottom_0().w(px(70.)).flex().items_center();
                    let turn = turn
                        .child(div().w(px(1.)).h(px(20.)).mr(px(13.)).bg(c("windowBgRipple")))
                        .child(switch_of(format!("{name}-switch"), on > 0, "windowBgActive", "attentionButtonFg"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            if let Some(why) = locked {
                                return this.notify_user(why.into(), cx);
                            }
                            let locks = &locks;
                            if let Some((now, _)) = of(this) {
                                for ((key, flag), lock) in all.iter().zip(locks) {
                                    if lock.is_none() {
                                        *flag(now) = on == 0;
                                        settle(now, key);
                                    }
                                }
                            }
                            cx.notify();
                        }));
                    let count = format!("{on}/{}", all.len());
                    rows.push(
                        plain_row(name)
                            .min_h(px(36.))
                            .py(px(8.))
                            .pr(px(76.))
                            .justify_start()
                            .gap(px(8.))
                            .child(div().min_w_0().truncate().child(t(name)))
                            .child(div().flex_none().font_weight(FontWeight::SEMIBOLD).child(count))
                            .child(div().flex_none().ml(px(-3.)).child(Glyph(arrow[usize::from(open)], "windowBoldFg", 1.)))
                            .child(turn)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some((_, unfolded)) = of(this) {
                                    crate::people::contacts::toggle(unfolded, name);
                                }
                                cx.notify();
                            })),
                    );
                    open
                }
            };
            if !open {
                continue;
            }
            for (key, flag) in entry.flags() {
                let (key, flag, why) = (*key, *flag, lock(key));
                let on = *flag(&mut now);
                rows.push(flag_row(key, t(name(key)), on, why.is_some(), matches!(entry, Many(..))).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(why) = why {
                            return this.notify_user(why.into(), cx);
                        }
                        if let Some((now, _)) = of(this) {
                            *flag(now) = !on;
                            settle(now, key);
                        }
                        cx.notify();
                    },
                )));
            }
        }
        rows
    }

    /// Why a permission cannot be changed, for the whole group or for one
    /// person in it, and whether it is off then whatever is chosen
    fn permission_lock(&self, chat: i64, one: bool) -> impl Fn(&'static str) -> Option<(&'static str, bool)> {
        let known = self.known.get(&chat);
        let own = self.own_rights(chat).unwrap_or_default();
        let usual = known.map(|known| known.permissions.clone()).unwrap_or_default();
        let public = !self.public_link(chat).is_empty();
        let linked = known.is_some_and(|known| known.extra.linked != 0);
        move |key| {
            let common = matches!(key, "lng_rights_group_pin" | "lng_rights_group_info");
            let mut usual = usual.clone();
            let allowed = flags(&PERMISSIONS).any(|(name, flag)| *name == key && *flag(&mut usual));
            // DisabledByAdminRights
            let mine = match key {
                "lng_rights_group_add_topics" => own.can_manage_topics,
                "lng_rights_group_pin" => own.can_pin_messages,
                "lng_rights_chat_add_members" => own.can_invite_users,
                "lng_rights_group_info" => own.can_change_info,
                _ => true,
            };
            match one {
                true if !allowed || (public && common) => Some((t("lng_rights_restriction_for_all"), true)),
                false if !mine => Some((t("lng_rights_permission_cant_edit"), false)),
                false if public && common => Some((t("lng_rights_permission_unavailable"), true)),
                false if linked && common => Some((t("lng_rights_permission_in_discuss"), false)),
                _ => None,
            }
        }
    }

    /// What members may do, as rows with switches
    pub fn permission_rows(&self, manage: &Manage, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let one = manage.page != Page::Permissions;
        let lock = self.permission_lock(manage.chat, one);
        let mut now = manage.permissions.clone();
        flags(&PERMISSIONS)
            .filter(|(key, _)| lock(key).is_some_and(|(_, off)| off))
            .for_each(|(_, flag)| *flag(&mut now) = false);
        let lock = move |key| lock(key).map(|(why, _)| why);
        let rows = self.flag_rows(&PERMISSIONS, (now, &manage.unfolded), lock, |this| this.manage().map(|m| (&mut m.permissions, &mut m.unfolded)), (|key| key, settle), cx);
        // Only groups with topics have a use for this one.
        let forum = self.chat(manage.chat).is_some_and(|chat| chat.forum);
        let topics = 3 + rows.len() - PERMISSIONS.len();
        rows.into_iter().enumerate().filter(|(at, _)| forum || *at != topics).map(|(_, row)| row).collect()
    }

    /// ShowEditPeerPermissionsBox
    pub fn permissions_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let chat = manage.chat;
        let slow = manage.slow > 0;
        let large = self.td.is_none() || chat < CHANNELS;
        let counts = self.crew_counts(chat);
        let open = |id: &'static str, value: String, page: Page| {
            row(id, t(id), value)
                .on_click(cx.listener(move |this, _, window, cx| this.ask_manage(chat, page, window, cx)))
        };
        let lists = [
            open("lng_manage_peer_exceptions", counts[1].to_string(), Page::Crew(Role::Exceptions)),
            open("lng_manage_peer_removed_users", counts[2].to_string(), Page::Crew(Role::Removed)),
        ];
        // AddBoostsUnrestrict: only what is forbidden can be allowed again.
        let boosts = (large && (slow || limited(&manage.permissions))).then(|| {
            let on = manage.boosts > 0;
            let switch = toggle("boosts-free", t("lng_rights_boosts_no_restrict"), on).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(manage) = this.manage() {
                        manage.boosts = i32::from(!on);
                    }
                    cx.notify();
                },
            ));
            let line = slider_of("boosts-line", (manage.boosts - 1) as f32 / 4., 4, cx.listener(|this, (part, _): &(f32, bool), _, cx| {
                if let Some(manage) = this.manage() {
                    manage.boosts = 1 + (part * 4.).round() as i32;
                }
                cx.notify();
            }));
            let marks = (1..=5).map(|count| {
                let color = if count == manage.boosts { "windowActiveTextFg" } else { "windowSubTextFg" };
                div().w(px(15.)).text_center().text_color(c(color)).child(count.to_string())
            });
            let line = div()
                .px(px(22.))
                .pt(px(6.))
                .child(div().flex().justify_between().children(marks))
                .child(div().flex().child(line));
            let about = if on { "lng_rights_boosts_about_on" } else { "lng_rights_boosts_about" };
            div().child(gap()).child(switch).when(on, |el| el.child(line)).child(note(t(about)))
        });
        let rows = self.permission_rows(manage, cx);
        div()
            .child(head(t("lng_rights_default_restrictions_header")))
            .children(rows)
            .child(self.slow_line(manage, cx))
            .children(boosts)
            .when(large, |el| el.child(gap()).children(lists))
    }

    /// AddSlowmodeSlider
    fn slow_line(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let most = SLOW.len() - 1;
        let now = SLOW.iter().rposition(|delay| *delay <= manage.slow).unwrap_or(0);
        let short = |delay: i32| match delay {
            0 => t("lng_rights_slowmode_off").to_string(),
            1..60 => tn("lng_seconds_tiny", delay as i64, &[]),
            60..3600 => tn("lng_minutes_tiny", delay as i64 / 60, &[]),
            _ => tn("lng_hours_tiny", delay as i64 / 3600, &[]),
        };
        let marks = SLOW.iter().enumerate().map(|(at, delay)| {
            let color = if at == now { "windowActiveTextFg" } else { "windowSubTextFg" };
            // Every name stands over its point of the line, the ends by its ends.
            let mark = div().w(px(0.)).flex().text_color(c(color));
            let mark = match at {
                0 => mark.justify_start(),
                at if at == most => mark.justify_end(),
                _ => mark.justify_center(),
            };
            mark.child(div().flex_none().child(short(*delay)))
        });
        let line = slider_of("slow-line", now as f32 / most as f32, most, cx.listener(move |this, (part, _): &(f32, bool), _, cx| {
            if let Some(manage) = this.manage() {
                manage.slow = SLOW[((part * most as f32).round() as usize).min(most)];
            }
            cx.notify();
        }));
        let about = match manage.slow {
            0 => t("lng_rights_slowmode_about").to_string(),
            slow => {
                let every = match slow {
                    ..60 => tn("lng_rights_slowmode_interval_seconds", slow as i64, &[]),
                    _ => tn("lng_rights_slowmode_interval_minutes", slow as i64 / 60, &[]),
                };
                tf("lng_rights_slowmode_about_interval", &[("interval", &every)])
            }
        };
        div()
            .child(gap())
            .child(head(t("lng_rights_slowmode_header")))
            .child(
                div()
                    .px(px(22.))
                    .pb(px(6.))
                    .child(div().px(px(7.5)).flex().justify_between().children(marks))
                    .child(div().flex().child(line)),
            )
            .child(note(about))
    }

    /// The face and the name above the rights of one person
    pub fn person_head(&self, id: i64) -> Div {
        div()
            .px(px(22.))
            .pb(px(12.))
            .flex()
            .items_center()
            .gap(px(15.))
            .child(self.speaker_face(id, 60.).flex_none())
            .child(
                div()
                    .min_w_0()
                    .child(div().truncate().text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(
                        crate::kit::emoji::text(&self.name_seen(id)),
                    ))
                    .children(self.people.get(&id).map(|person| {
                        let color = if person.online { "contactsStatusFgOnline" } else { "windowSubTextFg" };
                        let words = if person.online { t("lng_status_online").into() } else { person.status.clone() };
                        div().truncate().text_color(c(color)).child(words)
                    })),
            )
    }

    /// Who has made somebody what they are, and when: the words with the name,
    /// that name and whose it is. Nothing for those who are what everybody is.
    /// `mark` stands around the name and the date.
    pub fn made_words(&self, chat: i64, id: i64, mark: &str) -> Option<(String, String, i64)> {
        let known = self.known.get(&chat)?;
        let key = match known.statuses.get(&id)? {
            Status::Administrator(_) => "lng_rights_about_by",
            Status::Restricted(_) => "lng_rights_chat_restricted_by",
            Status::Banned(_) => "lng_rights_chat_banned_by",
            _ => return None,
        };
        let made_up = self.td.is_none().then(|| (self.me, model::now() - id * 9000));
        let (by, date) = known.made.get(&id).copied().or(made_up).filter(|(by, _)| *by != 0)?;
        let name = self.name_seen(by);
        let marked = |text: &str| format!("{mark}{text}{mark}");
        Some((tf(key, &[("user", &marked(&name)), ("date", &marked(&full_date(date)))]), name, by))
    }

    fn made_by(&self, chat: i64, id: i64, cx: &mut Context<Self>) -> Option<Div> {
        let (words, name, by) = self.made_words(chat, id, "")?;
        let open = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| {
            this.close_boxes(window, cx);
            this.open_profile(by, cx);
        });
        Some(note_link("made-by", words, &name, open).pt(px(8.)).pb(px(8.)).bg(c("boxDividerBg")))
    }

    /// EditRestrictedBox
    pub fn limit_page(&self, manage: &Manage, id: i64, cx: &mut Context<Self>) -> Div {
        let chat = manage.chat;
        let power = self.chat(chat).map(|chat| chat.power).unwrap_or_default();
        let set = |until: i64| {
            cx.listener(move |this: &mut Self, _: &gpui::ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
                if let Some(manage) = this.manage() {
                    manage.until = until;
                }
                cx.notify();
            })
        };
        let word = |key: &str| tn(key, 1, &[]);
        let own = !SPANS.contains(&manage.until);
        let mut times = vec![
            choice("until-0", t("lng_rights_chat_banned_forever"), manage.until == 0).on_click(set(0)),
            choice("until-1", word("lng_rights_chat_banned_day"), manage.until == SPANS[1]).on_click(set(SPANS[1])),
            choice("until-2", word("lng_rights_chat_banned_week"), manage.until == SPANS[2]).on_click(set(SPANS[2])),
        ];
        if own {
            let words = tf("lng_rights_chat_banned_custom_date", &[("date", &model::exact(manage.until))]);
            times.push(choice("until-date", words, true));
        }
        times.push(choice("until-other", t("lng_rights_chat_banned_custom"), false).on_click(cx.listener(
            |this, _, window, cx| {
                let title = t("lng_rights_chat_banned_until_header");
                this.ask_when_then(
                    title,
                    |this, until, window, cx| {
                        this.close_dialog(window, cx);
                        if let Some(manage) = this.manage() {
                            manage.until = until;
                        }
                        cx.notify();
                    },
                    window,
                    cx,
                )
            },
        )));
        let promote = row("promote", t("lng_rights_promote_member"), String::new()).on_click(cx.listener(
            move |this, _, window, cx| {
                let from = this.manage().and_then(|manage| manage.from);
                this.manage_open(chat, Page::Admin(id), String::new(), from, window, cx)
            },
        ));
        let known = self.known.get(&chat).and_then(|known| known.statuses.get(&id));
        let admin = matches!(known, Some(Status::Administrator(_)));
        let made = self.made_by(chat, id, cx).filter(|_| !admin);
        let remove = danger("remove", t("lng_rights_remove_member"))
            .on_click(cx.listener(move |this, _, _, cx| this.manage_kick(id, cx)));
        let rows = self.permission_rows(manage, cx);
        div()
            .child(self.person_head(id))
            .child(gap())
            .child(head(t("lng_rights_user_restrictions_header")))
            .children(rows)
            .child(gap())
            .child(head(t("lng_rights_chat_banned_until_header")))
            .children(times)
            .child(made.unwrap_or_else(gap))
            .when(power.promote, |el| el.child(promote))
            .child(remove)
    }

    /// What the user may do there. Nothing is known until Telegram has told
    /// what they are.
    fn own_rights(&self, chat: i64) -> Option<Rights> {
        let status = self.known.get(&chat).and_then(|known| known.statuses.get(&self.me));
        match status {
            _ if self.chat(chat)?.power.owner => {}
            Some(Status::Creator(_)) => {}
            Some(Status::Administrator(admin)) => return Some(admin.rights.clone()),
            _ => return None,
        }
        let mut all = Rights::default();
        flags(&GROUP_RIGHTS).chain(flags(&CHANNEL_RIGHTS)).for_each(|(_, flag)| *flag(&mut all) = true);
        Some(all)
    }

    /// Whether the user may change the rights of somebody
    pub fn may_edit_admin(&self, chat: i64, id: i64) -> bool {
        let status = self.known.get(&chat).and_then(|known| known.statuses.get(&id));
        let Some(own) = self.own_rights(chat).filter(|_| id != self.me) else { return false };
        match status {
            Some(Status::Creator(_)) => false,
            Some(Status::Administrator(admin)) => admin.can_be_edited,
            _ => own.can_promote_members,
        }
    }

    /// What somebody gets when `chosen` is saved for them. `old` is what they
    /// may do as an admin already.
    pub fn given_rights(&self, chat: i64, id: i64, old: Option<&Rights>, chosen: Rights) -> Rights {
        let forum = self.chat(chat).is_some_and(|chat| chat.forum);
        let own = self.own_rights(chat).unwrap_or_default();
        given(old, chosen, rights_of(self.is_channel(chat)), forum, own, self.right_lock(chat, id))
    }

    /// Why a right cannot be changed, and whether everybody has it anyway
    pub fn right_lock(&self, chat: i64, id: i64) -> impl Fn(&'static str) -> Option<(&'static str, bool)> + use<> {
        let channel = self.is_channel(chat);
        let known = self.known.get(&chat);
        let usual = known.filter(|_| !channel).map(|known| known.permissions.clone()).unwrap_or_default();
        let own = self.own_rights(chat).unwrap_or_default();
        let may = self.may_edit_admin(chat, id);
        move |key| {
            // DisabledByDefaultRestrictions
            let everybody = match key {
                "lng_rights_group_info" => usual.can_change_info,
                "lng_rights_group_pin" => usual.can_pin_messages,
                _ => false,
            };
            let mine = flags(rights_of(channel)).any(|(name, flag)| *name == key && *flag(&mut own.clone()));
            match may {
                false => Some((t("lng_rights_about_admin_cant_edit"), false)),
                _ if everybody => Some((t("lng_rights_permission_for_all"), true)),
                _ if !mine => Some((t("lng_rights_permission_cant_edit"), false)),
                _ => None,
            }
        }
    }

    /// The rights of an admin as rows with switches
    pub fn right_rows(
        &self,
        chat: i64,
        shown: (Rights, &[&'static str]),
        lock: impl Fn(&'static str) -> Option<&'static str>,
        of: Shown<Rights>,
        cx: &mut Context<Self>,
    ) -> Vec<Stateful<Div>> {
        let channel = self.is_channel(chat);
        // Where everybody adds people, it is about the links.
        let adds = !channel && self.known.get(&chat).is_some_and(|known| known.permissions.can_invite_users);
        let name = |key| if adds && key == INVITE.0 { "lng_rights_group_invite_link" } else { key };
        let rows = self.flag_rows(rights_of(channel), shown, lock, of, (name, |_, _| {}), cx);
        // Only groups with topics have a use for this one.
        let forum = channel || self.chat(chat).is_some_and(|chat| chat.forum);
        rows.into_iter().enumerate().filter(|(at, _)| forum || *at != 4).map(|(_, row)| row).collect()
    }

    /// EditAdminBox
    pub fn admin_page(&self, manage: &Manage, id: i64, cx: &mut Context<Self>) -> Div {
        let chat = manage.chat;
        let channel = self.is_channel(chat);
        let power = self.chat(chat).map(|chat| chat.power).unwrap_or_default();
        let may = self.may_edit_admin(chat, id);
        let known = self.known.get(&chat);
        let old = match known.and_then(|known| known.statuses.get(&id)) {
            Some(Status::Administrator(admin)) => Some(&admin.rights),
            _ => None,
        };
        let list = rights_of(channel);
        let lock = self.right_lock(chat, id);
        let mut now = self.given_rights(chat, id, old, manage.rights.clone());
        flags(list)
            .filter(|(key, _)| lock(key).is_some_and(|(_, everybody)| everybody))
            .for_each(|(_, flag)| *flag(&mut now) = true);
        // AdminRightsForOwnershipTransfer
        let forum = self.chat(chat).is_some_and(|chat| chat.forum);
        let needed = |key: &str| key != "lng_rights_group_anonymous" && (forum || key != TOPICS.0);
        let all = flags(list).all(|(key, flag)| !needed(key) || *flag(&mut now.clone()));
        let adds = now.can_promote_members;
        let why = move |key| lock(key).map(|(why, _)| why);
        let made = self.made_by(chat, id, cx).filter(|_| old.is_some());
        let rows = self.right_rows(chat, (now, &manage.unfolded), why, |this| this.manage().map(|m| (&mut m.rights, &mut m.unfolded)), cx);
        let about = match (may, adds) {
            (false, _) => "lng_rights_about_admin_cant_edit",
            (_, true) => "lng_rights_about_add_admins_yes",
            _ => "lng_rights_about_add_admins_no",
        };
        let admin = old.is_some();
        let person = self.people.get(&id).is_some_and(|person| !person.bot);
        let large = self.td.is_none() || chat < CHANNELS;
        let gives = power.owner && admin && person && large && all;
        let give = gives.then(|| {
            let key = if channel { "lng_rights_transfer_channel" } else { "lng_rights_transfer_group" };
            row("transfer", t(key), String::new()).on_click(cx.listener(move |this, _, window, cx| {
                this.ask_form(Step::Give { chat, user: id }, window, cx)
            }))
        });
        let dismiss = (may && admin).then(|| {
            danger("dismiss", t("lng_rights_dismiss_admin"))
                .on_click(cx.listener(move |this, _, _, cx| this.manage_dismiss(id, cx)))
        });
        div()
            .child(self.person_head(id))
            .child(made.unwrap_or_else(gap))
            .child(head(t("lng_rights_edit_admin_header")))
            .children(rows)
            .child(note(t(about)).pt(px(10.)))
            .when(may && !channel, |el| {
                let title = head(t("lng_rights_edit_admin_rank_name"));
                el.child(gap()).child(title).child(div().px(px(22.)).pb(px(12.)).child(manage.first.clone()))
            })
            .when(give.is_some() || dismiss.is_some(), |el| el.child(gap()).children(give).children(dismiss))
    }

    /// Asks whether somebody is an admin no longer.
    pub fn manage_dismiss(&mut self, id: i64, cx: &mut Context<Self>) {
        let words = tf("lng_profile_sure_remove_admin", &[("user", &self.name_seen(id))]);
        self.manage_quest("", words, t("lng_box_remove"), cx, move |this, _, window, cx| {
            let Some((chat, next)) = this.manage().map(|manage| (manage.chat, manage.from)) else { return };
            let next = next.or(Some(Page::Crew(Role::Admins)));
            this.set_member(chat, id, Status::Member(Default::default()), next, window, cx);
        });
    }

    /// The question before somebody is removed. Nothing for those who cannot be.
    pub fn kick_words(&self, chat: i64, id: i64) -> Option<String> {
        match self.known.get(&chat).and_then(|known| known.statuses.get(&id)) {
            Some(Status::Creator(_)) => None,
            Some(Status::Administrator(admin)) if !admin.can_be_edited => None,
            Some(Status::Administrator(_)) => Some(t("lng_sure_ban_admin").into()),
            _ => {
                let key = if self.is_channel(chat) { "lng_profile_sure_kick_channel" } else { "lng_profile_sure_kick" };
                Some(tf(key, &[("user", &self.name_seen(id))]))
            }
        }
    }

    /// Asks whether somebody is not in the chat any more.
    pub fn manage_kick(&mut self, id: i64, cx: &mut Context<Self>) {
        let Some(manage) = self.manage() else { return };
        let (chat, page, from) = (manage.chat, manage.page, manage.from);
        let Some(words) = self.kick_words(chat, id) else {
            return self.notify_user(t("lng_error_cant_ban_admin").into(), cx);
        };
        let next = match page {
            Page::Choose(role) => Some(Page::Crew(role)),
            Page::Limit(_) => from,
            page => Some(page),
        };
        self.manage_quest("", words, t("lng_box_remove"), cx, move |this, _, window, cx| {
            this.set_member(chat, id, Status::Banned(Default::default()), next, window, cx);
        });
    }

    pub fn save_permissions(&mut self, manage: Manage, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, permissions, slow) = (manage.chat, manage.permissions, manage.slow);
        let (old, was) = self.known.get(&chat).map_or((0, 0), |known| (known.boosts, known.slow));
        let boosts = if slow > 0 || limited(&permissions) { manage.boosts } else { 0 };
        let Some(client) = self.client() else {
            if let Some(known) = self.known.get_mut(&chat) {
                (known.permissions, known.boosts, known.slow) = (permissions, boosts, slow);
            }
            return self.ask_manage(chat, Page::Main, window, cx);
        };
        self.act("", Some(Page::Main), window, cx, async move {
            functions::set_chat_permissions(chat, permissions, client).await?;
            // Small groups have neither of these.
            let chat = if slow != was { lift(chat, client).await? } else { chat };
            if slow != was {
                functions::set_chat_slow_mode_delay(chat, slow, client).await?;
            }
            if boosts != old && chat < CHANNELS {
                functions::set_supergroup_unrestrict_boost_count(CHANNELS - chat, boosts, client).await?;
            }
            Ok(chat)
        });
    }

    /// What somebody who is `old` becomes when they may do only this. Nobody
    /// may do what the others may not, and nobody comes back by that.
    pub fn limited_status(&self, chat: i64, old: Option<&Status>, mut permissions: ChatPermissions, until: i64) -> Status {
        let lock = self.permission_lock(chat, true);
        let free = flags(&PERMISSIONS).all(|(key, flag)| lock(key).is_some() || *flag(&mut permissions));
        if free {
            return freed(old);
        }
        flags(&PERMISSIONS).filter(|(key, _)| lock(key).is_some()).for_each(|(_, flag)| *flag(&mut permissions) = false);
        let restricted_until_date = end_of(until);
        let is_member = old.is_none_or(is_member);
        Status::Restricted(types::ChatMemberStatusRestricted { is_member, restricted_until_date, permissions })
    }

    pub fn save_limit(&mut self, manage: Manage, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let old = self.known.get(&manage.chat).and_then(|known| known.statuses.get(&id));
        let status = self.limited_status(manage.chat, old, manage.permissions, manage.until);
        // Nothing was forbidden: an admin is still one.
        if matches!((old, &status), (Some(Status::Administrator(_)), Status::Member(_))) {
            return self.manage_next(manage.chat, manage.from, window, cx);
        }
        self.set_member(manage.chat, id, status, manage.from, window, cx);
    }

    /// Somebody who is not in the chat, or was removed from it, is asked about
    /// first: AddSpecialBoxController::editAdminDone.
    pub fn save_admin(&mut self, manage: Manage, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let chat = manage.chat;
        if !self.may_edit_admin(chat, id) {
            return self.close_dialog(window, cx);
        }
        let title = manage.first.read(cx).text().trim().to_string();
        if title.chars().count() > 16 {
            return self.manage_failed(t("own_manage_title_long").into(), cx);
        }
        let channel = self.is_channel(chat);
        let known = self.known.get(&chat).and_then(|known| known.statuses.get(&id));
        let old = match known {
            Some(Status::Administrator(admin)) => Some(&admin.rights),
            _ => None,
        };
        let rights = self.given_rights(chat, id, old, manage.rights);
        let status = types::ChatMemberStatusAdministrator { custom_title: title, can_be_edited: true, rights };
        let status = Status::Administrator(status);
        let words = match known {
            Some(Status::Restricted(_) | Status::Banned(_)) => "lng_sure_add_admin_unremove",
            Some(status) if is_member(status) => "",
            _ if channel => "lng_sure_add_admin_invite_channel",
            _ => "lng_sure_add_admin_invite",
        };
        if words.is_empty() {
            return self.set_member(chat, id, status, manage.from, window, cx);
        }
        self.manage_quest("", t(words).into(), t("lng_continue"), cx, move |this, _, window, cx| {
            this.set_member(chat, id, status.clone(), manage.from, window, cx)
        });
    }

    /// Opens the rights of somebody who was chosen from a list.
    pub fn manage_person(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        let Some(manage) = self.manage() else { return };
        let (chat, from) = (manage.chat, manage.page);
        self.ask_manage(chat, page, window, cx);
        if let Some(manage) = self.manage() {
            manage.from = Some(match from {
                Page::Choose(role) => Page::Crew(role),
                page => page,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_switch_changes_its_own_right() {
        fn distinct<T: Default + Clone + PartialEq>(list: &'static [Entry<T>]) {
            for (i, (_, flag)) in flags(list).enumerate() {
                let mut one = T::default();
                *flag(&mut one) = true;
                for (j, (label, other)) in flags(list).enumerate() {
                    assert_eq!(*other(&mut one), i == j, "{label}");
                }
                assert_eq!(count_flags(list, &one).0, 1);
            }
        }
        distinct(&PERMISSIONS);
        distinct(&GROUP_RIGHTS);
        distinct(&CHANNEL_RIGHTS);
    }

    #[test]
    fn what_cannot_be_changed_stays() {
        let own = Rights { can_change_info: true, can_pin_messages: true, can_promote_members: true, ..Default::default() };
        let lock = |key: &'static str| match key {
            "lng_rights_group_pin" => Some(("for all", true)),
            "lng_rights_group_info" => None,
            _ => Some(("not mine", false)),
        };
        // An admin made by the owner, in a group where topics are off by now
        let old = Rights {
            can_manage_chat: true,
            can_change_info: true,
            can_delete_messages: true,
            can_manage_topics: true,
            can_manage_direct_messages: true,
            ..Default::default()
        };
        let give = |old: Option<&Rights>, chosen: Rights| given(old, chosen, &GROUP_RIGHTS, false, own.clone(), lock);
        // The only right that can be changed is taken away, and nothing else.
        let kept = Rights { can_change_info: false, can_pin_messages: true, ..old.clone() };
        assert_eq!(give(Some(&old), Rights::default()), kept);
        // Somebody new gets only what is chosen and what the user has.
        let new = Rights { can_manage_chat: true, can_change_info: true, can_pin_messages: true, ..Default::default() };
        assert_eq!(give(None, first_rights(false, false)), new);
        // Nothing is given while it is not known what the user may do.
        let unknown = given(None, first_rights(false, false), &GROUP_RIGHTS, true, Rights::default(), |_| Some(("", false)));
        assert_eq!(unknown, Rights { can_manage_chat: true, ..Default::default() });
    }

    #[test]
    fn a_small_group_is_raised_only_for_other_rights() {
        let usual = first_rights(false, true);
        assert!(small_rights(&usual) && small_rights(&Rights { can_manage_topics: true, ..usual.clone() }));
        assert!(!small_rights(&Rights { can_delete_messages: false, ..usual.clone() }));
        assert!(!small_rights(&first_rights(false, false)) && !small_rights(&Rights { can_promote_members: true, ..usual }));
    }

    #[test]
    fn who_has_left_does_not_come_back() {
        let limited = |is_member| Status::Restricted(types::ChatMemberStatusRestricted { is_member, ..Default::default() });
        let member = Status::Member(Default::default());
        assert_eq!(freed(Some(&limited(true))), member);
        assert_eq!(freed(Some(&limited(false))), Status::Left);
        assert_eq!(freed(Some(&Status::Banned(Default::default()))), Status::Left);
    }

    #[test]
    fn links_go_with_the_words() {
        let mut all = everything();
        assert!(!limited(&all));
        all.can_send_basic_messages = false;
        settle(&mut all, TEXT.0);
        assert!(!all.can_add_link_previews && all.can_send_polls && limited(&all));
        all.can_add_link_previews = true;
        settle(&mut all, EMBED.0);
        assert!(all.can_send_basic_messages);
        let quiet = ChatPermissions { can_pin_messages: false, ..everything() };
        assert!(!limited(&quiet));
    }

    #[test]
    fn a_restriction_ends_when_it_was_told_to() {
        let now = model::now() as i32;
        assert_eq!(end_of(0), 0);
        assert!((now + DAY..=now + DAY + 2).contains(&end_of(DAY as i64)));
        assert_eq!(end_of(2_000_000_000), 2_000_000_000);
    }
}
