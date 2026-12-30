//! Which recent actions are shown and whose: history_admin_log_filter.cpp and
//! InnerWidget::showFilter.

use super::*;
use crate::{
    groups::manage::{Entry::{self, Many}, flags},
    kit::{boxes::checkbox, scroll::scrolled, toggles::check},
    people::contacts::toggle,
    settings::window::{Glyph, gap, head, person_row},
};
use gpui::Stateful;
use tdlib_rs::types::ChatEventLogFilters as Asked;

/// The kinds of actions, as they can be chosen
#[derive(Clone, Debug, PartialEq)]
pub struct Kinds {
    admins: bool,
    limits: bool,
    joined: bool,
    left: bool,
    info: bool,
    links: bool,
    calls: bool,
    paid: bool,
    topics: bool,
    deleted: bool,
    edited: bool,
    pinned: bool,
}

const GROUP: [Entry<Kinds>; 3] = [
    Many(
        "lng_admin_log_filter_actions_member_section",
        &[
            ("lng_admin_log_filter_admins_new", |k| &mut k.admins),
            ("lng_admin_log_filter_restrictions", |k| &mut k.limits),
            ("lng_admin_log_filter_members_new", |k| &mut k.joined),
            ("lng_admin_log_filter_members_removed", |k| &mut k.left),
        ],
    ),
    Many(
        "lng_admin_log_filter_actions_settings_section",
        &[
            ("lng_admin_log_filter_info_group", |k| &mut k.info),
            ("lng_admin_log_filter_invite_links", |k| &mut k.links),
            ("lng_admin_log_filter_voice_chats", |k| &mut k.calls),
            ("lng_admin_log_filter_sub_extend", |k| &mut k.paid),
            ("lng_admin_log_filter_topics", |k| &mut k.topics),
        ],
    ),
    Many(
        "lng_admin_log_filter_actions_messages_section",
        &[
            ("lng_admin_log_filter_messages_deleted", |k| &mut k.deleted),
            ("lng_admin_log_filter_messages_edited", |k| &mut k.edited),
            ("lng_admin_log_filter_messages_pinned", |k| &mut k.pinned),
        ],
    ),
];

const CHANNEL: [Entry<Kinds>; 3] = [
    Many(
        "lng_admin_log_filter_actions_subscriber_section",
        &[
            ("lng_admin_log_filter_admins_new", |k| &mut k.admins),
            ("lng_admin_log_filter_restrictions", |k| &mut k.limits),
            ("lng_admin_log_filter_subscribers_new", |k| &mut k.joined),
            ("lng_admin_log_filter_subscribers_removed", |k| &mut k.left),
        ],
    ),
    Many(
        "lng_admin_log_filter_actions_channel_settings_section",
        &[
            ("lng_admin_log_filter_info_channel", |k| &mut k.info),
            ("lng_admin_log_filter_invite_links", |k| &mut k.links),
            ("lng_admin_log_filter_voice_chats_channel", |k| &mut k.calls),
            ("lng_admin_log_filter_sub_extend", |k| &mut k.paid),
        ],
    ),
    Many(
        "lng_admin_log_filter_actions_messages_section",
        &[
            ("lng_admin_log_filter_messages_deleted", |k| &mut k.deleted),
            ("lng_admin_log_filter_messages_edited", |k| &mut k.edited),
        ],
    ),
];

impl Default for Kinds {
    fn default() -> Self {
        Self {
            admins: true,
            limits: true,
            joined: true,
            left: true,
            info: true,
            links: true,
            calls: true,
            paid: true,
            topics: true,
            deleted: true,
            edited: true,
            pinned: true,
        }
    }
}

impl Kinds {
    pub fn asked(&self) -> Asked {
        Asked {
            message_edits: self.edited,
            message_deletions: self.deleted,
            message_pins: self.pinned,
            member_joins: self.joined,
            member_leaves: self.left,
            member_invites: self.joined,
            member_promotions: self.admins,
            member_restrictions: self.limits,
            info_changes: self.info,
            setting_changes: self.info,
            invite_link_changes: self.links,
            video_chat_changes: self.calls,
            forum_changes: self.topics,
            subscription_extensions: self.paid,
        }
    }

    /// Whether an action of a made-up chat is of a kind that is chosen
    pub fn takes(&self, action: &Action) -> bool {
        match action {
            Action::ChatEventMessageEdited(_) => self.edited,
            Action::ChatEventMessageDeleted(_) => self.deleted,
            Action::ChatEventMessagePinned(_) | Action::ChatEventMessageUnpinned(_) => self.pinned,
            Action::ChatEventMemberPromoted(_) => self.admins,
            Action::ChatEventMemberRestricted(_) => self.limits,
            Action::ChatEventMemberJoined | Action::ChatEventMemberJoinedByInviteLink(_) => self.joined,
            Action::ChatEventInviteLinkEdited(_) => self.links,
            Action::ChatEventForumTopicCreated(_) => self.topics,
            _ => self.info,
        }
    }
}

/// What is chosen. Without admins it is everybody.
#[derive(Clone, Default, PartialEq)]
pub struct Filter {
    pub kinds: Kinds,
    pub admins: Option<Vec<i64>>,
}

/// The box where it is chosen
#[derive(Clone)]
pub struct Journal {
    channel: bool,
    kinds: Kinds,
    unfolded: Vec<&'static str>,
    /// Everybody whose actions there can be, and those who are chosen
    all: Vec<i64>,
    admins: Vec<i64>,
    listed: bool,
    high: f32,
}

impl Rustgram {
    /// Those who can do what the log tells of
    fn journal_admins(&self, chat: i64) -> Vec<i64> {
        let known = self.known.get(&chat);
        let mut admins: Vec<_> = known
            .into_iter()
            .flat_map(|known| &known.statuses)
            .filter(|(_, status)| matches!(status, Status::Creator(_) | Status::Administrator(_)))
            .map(|(id, status)| (rank(Some(status)), self.name_seen(*id), *id))
            .collect();
        admins.sort();
        admins.into_iter().map(|(.., id)| id).collect()
    }

    pub fn ask_filter(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(log) = &self.log else { return };
        let all = self.journal_admins(log.chat);
        let Filter { kinds, admins } = log.filter.clone();
        let admins = admins.unwrap_or_else(|| all.clone());
        let high = window.viewport_size().height.as_f32() - 190.;
        let channel = self.is_channel(log.chat);
        let journal = Journal { channel, kinds, unfolded: Vec::new(), all, admins, listed: false, high };
        self.ask(Dialog::Journal(journal), window, cx);
    }

    fn journal(&mut self) -> Option<&mut Journal> {
        match &mut self.dialog {
            Some(Dialog::Journal(journal)) => Some(journal),
            _ => None,
        }
    }

    /// The main button of the box: the log begins anew with what is chosen.
    pub fn load_journal(&mut self, cx: &mut Context<Self>) {
        let Some(journal) = self.journal() else { return };
        let everybody = journal.admins.len() == journal.all.len();
        // TDLib takes an empty list for everybody.
        let nobody = journal.admins.is_empty() && !everybody;
        let nothing = !flags(journal.list()).any(|(_, flag)| *flag(&mut journal.kinds.clone()));
        if nobody || nothing {
            return self.notify_user(t("own_journal_choose").into(), cx);
        }
        let admins = Some(journal.admins.clone()).filter(|_| !everybody);
        let filter = Filter { kinds: journal.kinds.clone(), admins };
        self.drop_boxes();
        if let Some(log) = &mut self.log {
            log.filter = filter;
        }
        self.log_again(cx);
    }

    pub fn journal_box(&self, journal: &Journal, cx: &mut Context<Self>) -> (Div, &'static str) {
        let rows: Vec<Stateful<Div>> = self.flag_rows(
            journal.list(),
            journal.kinds.clone(),
            &journal.unfolded,
            |_| None,
            |this| this.journal().map(|journal| (&mut journal.kinds, &mut journal.unfolded)),
            |_, _| {},
            cx,
        );
        let count = journal.admins.len();
        let everybody = count == journal.all.len();
        let words = t("lng_admin_log_filter_actions_admins_section").to_string();
        let line = checkbox("journal-everybody", words, everybody, self.chat_list.scale).mt_0().flex_1().min_w_0();
        let line = line.on_click(cx.listener(|this, _, _, cx| {
            if let Some(journal) = this.journal() {
                let everybody = journal.admins.len() == journal.all.len();
                journal.admins = if everybody { Vec::new() } else { journal.all.clone() };
            }
            cx.notify();
        }));
        let arrow = if journal.listed { "info_edit_expand_arrow_small_flipped" } else { "info_edit_expand_arrow_small" };
        let more = div()
            .id("journal-admins")
            .flex_none()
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
            .on_click(cx.listener(|this, _, _, cx| {
                if let Some(journal) = this.journal() {
                    journal.listed = !journal.listed;
                }
                cx.notify();
            }));
        let scale = self.chat_list.scale;
        let people = journal.all.iter().filter(|_| journal.listed).map(|&id| {
            let on = journal.admins.contains(&id);
            let face = div().flex().items_center().gap(px(12.)).child(check(on, scale)).child(self.speaker_face(id, 36.));
            person_row(format!("journal-admin-{id}"), face, &self.name_seen(id), self.role_of_admin(id))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(journal) = this.journal() {
                        toggle(&mut journal.admins, id);
                    }
                    cx.notify();
                }))
        });
        let list = div()
            .id("journal-filter")
            .max_h(px(journal.high))
            .overflow_y_scroll()
            .child(head(t("lng_admin_log_filter_actions_type_subtitle")))
            .children(rows)
            .child(gap())
            .child(head(t("lng_admin_log_filter_actions_admins_subtitle")))
            .child(div().px(px(22.)).py(px(8.)).flex().items_center().child(line).child(more))
            .children(people);
        let list = scrolled("journal-filter-scroll", list, |bar| bar.solid().edges());
        (div().mx(px(-24.)).child(list), t("lng_settings_save"))
    }

    fn role_of_admin(&self, id: i64) -> String {
        self.log.as_ref().map(|log| self.role_of(log.chat, id)).unwrap_or_default()
    }
}

impl Journal {
    fn list(&self) -> &'static [Entry<Kinds>] {
        if self.channel { &CHANNEL } else { &GROUP }
    }
}
