//! Who can find a group or channel and how one gets in: edit_peer_type_box.cpp,
//! edit_peer_usernames_list.cpp, and PublicLinksLimitBox of
//! premium_limits_box.cpp.

use super::*;
use crate::{
    kit::lang::{tf, tn},
    settings::window::{gap, head, note, person_row, plain_row, row_link, toggle},
};
use gpui::{FontWeight, HighlightStyle, StyledText};
use std::time::Duration;
use tdlib_rs::enums::{CheckChatUsernameResult, PremiumLimit, PremiumLimitType, PublicChatType};

/// kMinUsernameLength, kMaxUsernameLength
const NAME: std::ops::RangeInclusive<usize> = 5..=32;

/// What is chosen on the page
#[derive(Clone, Default)]
pub struct Kind {
    pub open: bool,
    /// What is wrong with the name, or that it is free
    said: Option<(bool, &'static str)>,
    /// Whether only members write where a channel is discussed
    members: bool,
    approval: bool,
    protected: bool,
}

/// One of several public names while it is pulled to another place
struct DragName(usize, String);

impl Render for DragName {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().px(px(12.)).py(px(8.)).rounded(px(4.)).bg(c("windowBgOver")).text_color(c("windowFg")).child(self.1.clone())
    }
}

/// What can be told about a public name before Telegram is asked
pub fn name_problem(name: &str) -> Option<&'static str> {
    if !name.chars().all(|ch| ch.is_ascii_alphanumeric() || ch == '_') {
        return Some(t("lng_create_channel_link_bad_symbols"));
    }
    if name.len() < *NAME.start() {
        return Some(t("lng_create_channel_link_too_short"));
    }
    let first = name.starts_with(|ch: char| ch.is_ascii_alphabetic());
    (!first || name.len() > *NAME.end()).then(|| t("lng_create_channel_link_invalid"))
}

/// What Telegram says about a public name: whether a chat can take it, in
/// words, or nothing if the user has too many of them.
pub async fn name_answer(chat: i64, name: String, client: i32) -> Option<(bool, &'static str)> {
    Some(match functions::check_chat_username(chat, name, client).await {
        Ok(CheckChatUsernameResult::Ok) => (true, t("lng_create_channel_link_available")),
        Ok(CheckChatUsernameResult::PublicChatsTooMany | CheckChatUsernameResult::PublicGroupsUnavailable) => {
            return None;
        }
        Ok(CheckChatUsernameResult::UsernameInvalid) => (false, t("lng_create_channel_link_invalid")),
        _ => (false, t("lng_create_channel_link_occupied")),
    })
}

/// Words between two pairs of stars are bold.
fn bold(words: &str) -> (String, Vec<std::ops::Range<usize>>) {
    let (mut text, mut found) = (String::new(), Vec::new());
    for (at, part) in words.split("**").enumerate() {
        let from = text.len();
        text.push_str(part);
        if at % 2 == 1 {
            found.push(from..text.len());
        }
    }
    (text, found)
}

pub fn marked(words: &str) -> StyledText {
    let (text, found) = bold(words);
    let look = HighlightStyle { font_weight: Some(FontWeight::SEMIBOLD), ..Default::default() };
    StyledText::new(text).with_highlights(found.into_iter().map(|range| (range, look)))
}

/// Puts one of the names in another place.
fn moved(names: &mut Vec<String>, from: usize, to: usize) {
    if from < names.len() && to < names.len() {
        let name = names.remove(from);
        names.insert(to, name);
    }
}

/// How many links there are that let people in at once, and whether they should
/// follow the new rule: ApplyRequestToJoinToInvitesText
fn apply_words(on: bool, count: i64) -> String {
    let key = if on { "lng_manage_peer_request_apply_enable_group" } else { "lng_manage_peer_request_apply_disable_group" };
    tn(key, count, &[])
}

impl Rustgram {
    pub fn kind_of(&self, chat: i64) -> Kind {
        let known = self.known.get(&chat);
        Kind {
            open: !self.public_link(chat).is_empty(),
            said: None,
            members: known.is_some_and(|known| known.extra.members),
            approval: known.is_some_and(|known| known.approval),
            protected: known.is_some_and(|known| known.extra.protected),
        }
    }

    fn kind_change(&mut self, change: impl FnOnce(&mut Kind), cx: &mut Context<Self>) {
        if let Some(manage) = self.manage() {
            manage.error = None;
            change(&mut manage.kind);
        }
        cx.notify();
    }

    /// Other letters in the field for the public name
    pub fn kind_typed(&mut self, name: String, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(chat) = self.manage().map(|manage| manage.chat) else { return };
        let own = self.known.get(&chat).is_some_and(|known| known.own_name == name);
        let problem = name_problem(&name);
        let said = match problem {
            _ if name.is_empty() || own => None,
            Some(problem) => Some((false, problem)),
            None if client.is_none() => Some((true, t("lng_create_channel_link_available"))),
            None => Some((true, t("lng_create_channel_link_pending"))),
        };
        self.kind_change(|kind| kind.said = said, cx);
        let Some(client) = client.filter(|_| !name.is_empty() && !own && problem.is_none()) else { return };
        cx.spawn(async move |this, cx| {
            // UsernameCheckTimeout
            cx.background_executor().timer(Duration::from_millis(200)).await;
            let same = |this: &mut Self, cx: &mut Context<Self>| {
                this.manage().is_some_and(|manage| {
                    manage.chat == chat && manage.page == Page::Kind && manage.first.read(cx).text().trim() == name
                })
            };
            if !this.update(cx, same).unwrap_or(false) {
                return;
            }
            // A small group is no chat that can have a name yet.
            let asked = if chat < CHANNELS { chat } else { 0 };
            let said = name_answer(asked, name.clone(), client).await;
            let _ = this.update(cx, |this, cx| {
                if same(this, cx) {
                    match said {
                        Some(said) => this.kind_change(|kind| kind.said = Some(said), cx),
                        None => this.show_too_many(cx),
                    }
                }
            });
        })
        .detach();
    }

    /// Whether everybody can find the chat. The user may have too many public
    /// ones already.
    fn choose_kind(&mut self, open: bool, cx: &mut Context<Self>) {
        let client = self.client();
        self.kind_change(|kind| kind.open = open, cx);
        let Some((chat, number)) = self.manage().map(|manage| (manage.chat, manage.number)) else { return };
        if !open || !self.public_link(chat).is_empty() {
            return;
        }
        let Some(client) = client else {
            // One channel of the made-up ones shows what happens then, once.
            if chat == 104 && self.demo_links.is_empty() {
                self.demo_links.extend([(12, "nastolki_pt".into()), (77, "rust_kitchen".into())]);
                self.show_too_many(cx);
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let kind = PublicChatType::HasUsername;
            let fine = functions::check_created_public_chats_limit(kind, client).await;
            let _ = this.update(cx, |this, cx| {
                let here = this.manage().is_some_and(|manage| manage.number == number && manage.page == Page::Kind);
                if here && fine.is_err_and(|error| error.message.contains("PUBLIC_TOO_MUCH")) {
                    this.show_too_many(cx);
                }
            });
        })
        .detach();
    }

    /// PublicLinksLimitBox: which of the user's chats gives its link up?
    fn show_too_many(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let premium = self.badges.get(&self.me).is_some_and(|badge| badge.premium);
        let Some(manage) = self.manage() else { return };
        manage.kind.open = !manage.first.read(cx).text().is_empty() && manage.kind.open && client.is_some();
        (manage.page, manage.public) = (Page::TooMany, None);
        let number = manage.number;
        cx.notify();
        let Some(client) = client else {
            let mut own: Vec<i64> = self.demo_links.iter().filter(|(_, name)| !name.is_empty()).map(|(id, _)| *id).collect();
            own.sort_unstable();
            if let Some(manage) = self.manage() {
                manage.public = Some((own, 10));
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_created_public_chats(PublicChatType::HasUsername, client).await;
            let limit = functions::get_premium_limit(PremiumLimitType::CreatedPublicChatCount, client).await;
            let most = match limit {
                Ok(PremiumLimit::PremiumLimit(limit)) if premium => limit.premium_value,
                Ok(PremiumLimit::PremiumLimit(limit)) => limit.default_value,
                Err(_) => 0,
            };
            let _ = this.update(cx, |this, cx| {
                let Some(manage) = this.manage().filter(|manage| manage.number == number) else { return };
                match found {
                    Ok(enums::Chats::Chats(found)) => manage.public = Some((found.chat_ids, most)),
                    Err(error) => this.manage_failed(explain(&error.message), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn too_many_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let Some((chats, most)) = &manage.public else {
            return div().px(px(22.)).text_color(c("windowSubTextFg")).child(t("lng_contacts_loading"));
        };
        let most = if *most == 0 { chats.len() as i64 } else { *most as i64 };
        let words = format!("{} {}.", tn("lng_links_limit1", most, &[]), t("lng_links_limit2_final"));
        let rows: Vec<_> = chats
            .iter()
            .map(|&id| {
                let view = cx.weak_entity();
                let free = row_link(t("lng_channels_too_much_public_revoke"), move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| this.ask_free(id, cx));
                });
                let link = format!("t.me/{}", self.public_link(id));
                person_row(format!("public-{id}"), self.speaker_face(id, 42.), &self.name_seen(id), link)
                    .child(free)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_boxes(window, cx);
                        this.open_profile(id, cx);
                    }))
            })
            .collect();
        div()
            .child(div().px(px(22.)).pb(px(12.)).child(marked(&words)))
            .child(gap())
            .child(head(t("lng_links_revoke_title")))
            .children(rows)
    }

    /// Takes the public link from another chat of the user, after a question.
    fn ask_free(&mut self, other: i64, cx: &mut Context<Self>) {
        let (link, group) = (format!("t.me/{}", self.public_link(other)), self.name_seen(other));
        let key = match self.is_channel(other) {
            true => "lng_channels_too_much_public_revoke_confirm_channel",
            false => "lng_channels_too_much_public_revoke_confirm_group",
        };
        let words = tf(key, &[("link", &link), ("group", &group)]);
        let action = t("lng_channels_too_much_public_revoke");
        self.manage_quest("", words, action, cx, move |this, _, _, cx| {
            let number = this.manage().map_or(0, |manage| manage.number);
            let again = move |this: &mut Self, cx: &mut Context<Self>| {
                if let Some(manage) = this.manage_of(number) {
                    (manage.page, manage.busy) = (Page::Kind, false);
                    manage.kind.open = true;
                }
                cx.notify();
            };
            let Some(client) = this.client() else {
                this.demo_links.remove(&other);
                return again(this, cx);
            };
            let Some(manage) = this.manage() else { return };
            manage.busy = true;
            cx.spawn(async move |this, cx| {
                let id = CHANNELS - other;
                let done = async {
                    functions::set_supergroup_username(id, String::new(), client).await?;
                    functions::disable_all_supergroup_usernames(id, client).await
                };
                let done = done.await;
                let _ = this.update(cx, |this, cx| match done {
                    Ok(()) => {
                        if let Some(td) = &mut this.td {
                            td.usernames.remove(&other);
                        }
                        again(this, cx)
                    }
                    Err(error) => this.manage_refused(number, error, cx),
                });
            })
            .detach();
        });
    }

    pub fn manage_kind_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let (chat, kind) = (manage.chat, &manage.kind);
        let channel = self.is_channel(chat);
        let known = self.known.get(&chat);
        let choice = |open: bool, title: &'static str, about: &'static str| {
            div()
                .id(title)
                .flex()
                .gap(px(12.))
                .px(px(22.))
                .pb(px(14.))
                .cursor_pointer()
                .child(crate::kit::toggles::radio(("open", usize::from(open)), kind.open == open))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(t(title))
                        .child(div().mt(px(3.)).text_color(c("windowSubTextFg")).child(t(about))),
                )
                .on_click(cx.listener(move |this, _, _, cx| this.choose_kind(open, cx)))
        };
        let [public, about, private, hidden, invite] = if channel {
            [
                "lng_create_public_channel_title",
                "lng_create_public_channel_about",
                "lng_create_private_channel_title",
                "lng_create_private_channel_about",
                "lng_group_invite_about_permanent_channel",
            ]
        } else {
            [
                "lng_create_public_group_title",
                "lng_create_public_group_about",
                "lng_create_private_group_title",
                "lng_create_private_group_about",
                "lng_group_invite_about_permanent_group",
            ]
        };
        let choices = [choice(false, private, hidden), choice(true, public, about)];
        let link = if kind.open {
            let said = kind.said.map(|(fine, words)| {
                div().text_color(c(if fine { "boxTextFgGood" } else { "boxTextFgError" })).child(words)
            });
            let field = div().pb(px(6.)).flex().border_b_2().border_color(c("activeLineFg"));
            let field = field.child(div().flex_none().text_color(c("windowSubTextFg")).child("t.me/"));
            let field = field.child(div().flex_1().min_w_0().child(manage.first.clone()));
            div()
                .child(head(t("lng_create_group_link")))
                .child(div().px(px(22.)).child(field).child(div().h(px(24.)).pt(px(3.)).children(said)))
                .child(note(t("lng_create_channel_link_about")))
                .children(self.names_list(manage, cx))
        } else {
            let own = known.and_then(|known| known.links.get(&self.me)).and_then(Links::primary);
            div()
                .child(head(t("lng_create_permanent_link_title")))
                .children(own.map(|link| self.link_block(chat, link, cx)))
                .child(note(t(invite)))
        };
        let set = |id, on: bool, change: fn(&mut Kind, bool)| {
            toggle(id, t(id), on).on_click(cx.listener(move |this, _, _, cx| this.kind_change(|kind| change(kind, !on), cx)))
        };
        let linked = known.is_some_and(|known| known.extra.linked != 0);
        // Telegram lets only those into a channel by hand who come by a link:
        // TDLib refuses the general rule for it.
        let writes = (!channel).then(|| {
            let members = set("lng_manage_peer_send_only_members", kind.members, |kind, on| kind.members = on);
            let approval = set("lng_manage_peer_send_approve_members", kind.approval, |kind, on| kind.approval = on);
            let about = match linked && !kind.members {
                true => "lng_manage_peer_send_only_members_about",
                false => "lng_manage_peer_send_approve_members_about",
            };
            div()
                .child(gap())
                .when(linked, |el| el.child(head(t("lng_manage_peer_send_title"))).child(members))
                .when(!linked || kind.members, |el| el.child(approval))
                .child(note(t(about)))
        });
        let protected = set("lng_manage_peer_no_forwards", kind.protected, |kind, on| kind.protected = on);
        let kept = if channel { "lng_manage_peer_no_forwards_about_channel" } else { "lng_manage_peer_no_forwards_about" };
        div()
            .children(choices)
            .child(gap())
            .child(link)
            .children(writes)
            .child(gap())
            .child(head(t("lng_manage_peer_no_forwards_title")))
            .child(protected)
            .child(note(t(kept)))
    }

    /// UsernamesList: the public names of a chat that has several
    fn names_list(&self, manage: &Manage, cx: &mut Context<Self>) -> Option<Div> {
        let known = self.known.get(&manage.chat).filter(|known| known.names.many())?;
        let on = known.names.active.iter().map(|name| (true, name));
        let all = on.chain(known.names.idle.iter().map(|name| (false, name)));
        let rows: Vec<_> = all
            .enumerate()
            .map(|(at, (on, name))| {
                let (link, pressed) = (format!("t.me/{name}"), name.clone());
                let own = *name == known.own_name;
                let words = t(match (own, on) {
                    (true, _) => "lng_usernames_edit",
                    (_, true) => "lng_usernames_active",
                    _ => "lng_usernames_non_active",
                });
                let color = if on { "windowActiveTextFg" } else { "windowSubTextFg" };
                let sign = div().flex_none().size(px(38.)).rounded_full().bg(c(if on { "windowBgActive" } else { "windowSubTextFg" }));
                let sign = sign.flex().items_center().justify_center();
                let sign = sign.child(crate::settings::window::Glyph("info_edit_links_link", "windowFgActive", 1.));
                plain_row(format!("name-{name}"))
                    .min_h(px(56.))
                    .py(px(4.))
                    .justify_start()
                    .child(sign)
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(link.clone()))
                            .child(div().text_color(c(color)).child(words)),
                    )
                    .when(on, |el| {
                        el.on_drag(DragName(at, link), |drag, _, _, cx| cx.new(|_| DragName(drag.0, drag.1.clone())))
                            .drag_over::<DragName>(|el, _, _, _| el.bg(c("windowBgOver")))
                            .on_drop(cx.listener(move |this, drag: &DragName, _, cx| this.move_name(drag.0, at, cx)))
                    })
                    .on_click(cx.listener(move |this, _, window, cx| match own {
                        // The name that can be changed is in the field.
                        true => {
                            if let Some(field) = this.manage().map(|manage| manage.first.clone()) {
                                window.focus(&gpui::Focusable::focus_handle(field.read(cx), cx), cx);
                            }
                        }
                        false => this.ask_name(pressed.clone(), !on, cx),
                    }))
            })
            .collect();
        let title = head(t("lng_channel_usernames_subtitle"));
        Some(div().child(gap()).child(title).children(rows).child(note(t("lng_channel_usernames_description")).pt(px(10.))))
    }

    /// The order of the names counts at once, as it does there.
    fn move_name(&mut self, from: usize, to: usize, cx: &mut Context<Self>) {
        let Some(chat) = self.manage().map(|manage| manage.chat) else { return };
        let client = self.client();
        let Some(known) = self.known.get_mut(&chat) else { return };
        let old = known.names.clone();
        moved(&mut known.names.active, from, to);
        let order = known.names.active.clone();
        cx.notify();
        let Some(client) = client.filter(|_| order != old.active) else { return };
        let request = functions::reorder_supergroup_active_usernames(CHANNELS - chat, order, client);
        self.save_chat_names(chat, old, request, cx);
    }

    fn ask_name(&mut self, name: String, on: bool, cx: &mut Context<Self>) {
        let (words, action) = match on {
            true => ("lng_channel_usernames_activate_description", "lng_usernames_activate_confirm"),
            false => ("lng_channel_usernames_deactivate_description", "lng_usernames_deactivate_confirm"),
        };
        self.manage_quest("", t(words).into(), t(action), cx, move |this, _, _, cx| {
            let Some(chat) = this.manage().map(|manage| manage.chat) else { return };
            let client = this.client();
            let Some(known) = this.known.get_mut(&chat) else { return };
            let old = known.names.clone();
            let (from, to) = match on {
                true => (&mut known.names.idle, &mut known.names.active),
                false => (&mut known.names.active, &mut known.names.idle),
            };
            from.retain(|other| *other != name);
            to.push(name.clone());
            let Some(client) = client else { return cx.notify() };
            let request = functions::toggle_supergroup_username_is_active(CHANNELS - chat, name.clone(), on, client);
            this.save_chat_names(chat, old, request, cx);
        });
    }

    fn save_chat_names(
        &mut self,
        chat: i64,
        old: Names,
        request: impl Future<Output = Result<(), types::Error>> + 'static,
        cx: &mut Context<Self>,
    ) {
        // What was asked for before the change does not tell of it.
        let number = self.next_number();
        if let Some(known) = self.known.get_mut(&chat) {
            known.number = number;
        }
        cx.spawn(async move |this, cx| {
            let Err(error) = request.await else { return };
            eprintln!("TDLib: {} {}", error.code, error.message);
            let _ = this.update(cx, |this, cx| {
                let active = old.active.len();
                if let Some(known) = this.known.get_mut(&chat) {
                    known.names = old;
                }
                let text = match error.message.as_str() {
                    "USERNAMES_ACTIVE_TOO_MUCH" => tn("lng_usernames_activate_error", active as i64, &[]).replace("**", ""),
                    message => explain(message),
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    /// Controller::submit: a channel that hides is asked about, then links
    /// that would keep the old rule.
    pub fn save_kind(&mut self, manage: Manage, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, kind) = (manage.chat, manage.kind.clone());
        let name = manage.first.read(cx).text().trim().to_string();
        let known = self.known.get(&chat);
        let bought = known.is_some_and(|known| known.names.active.iter().any(|other| *other != known.own_name));
        if kind.open {
            let problem = match (name_problem(&name), kind.said) {
                (Some(_), _) if name.is_empty() && bought => None,
                (Some(problem), _) | (_, Some((false, problem))) => Some(problem),
                _ => None,
            };
            if let Some(problem) = problem {
                return self.kind_change(|kind| kind.said = Some((false, problem)), cx);
            }
        }
        let was = self.public_link(chat);
        if !kind.open && !was.is_empty() && self.is_channel(chat) {
            let own = known.map(|known| known.own_name.clone()).unwrap_or_default();
            let key = match own.is_empty() {
                true => "lng_manage_peer_make_private_hide_link",
                false => "lng_manage_peer_make_private_text",
            };
            let link = format!("t.me/{}", if own.is_empty() { was } else { own });
            let words = tf(key, &[("link", &link)]);
            let title = t("lng_manage_peer_make_private_title");
            return self.manage_quest(title, words, t("lng_continue"), cx, move |this, _, window, cx| {
                this.save_kind_links(kind.clone(), String::new(), window, cx)
            });
        }
        self.save_kind_links(kind, name, window, cx)
    }

    fn save_kind_links(&mut self, kind: Kind, name: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.manage().map(|manage| manage.chat) else { return };
        let known = self.known.get(&chat);
        let changed = known.is_some_and(|known| known.approval != kind.approval) && !self.is_channel(chat);
        // The main link of everybody cannot ask.
        let count = known.map_or(0, |known| {
            let others: i32 = known.makers.iter().map(|(_, count)| count - 1).sum();
            let own = known.links.get(&self.me).map_or(0, |links| links.list.iter().filter(|link| !link.is_primary).count());
            others.max(0) as i64 + own as i64
        });
        if !changed || count == 0 {
            return self.store_kind(kind, name, false, window, cx);
        }
        let words = apply_words(kind.approval, count);
        let (title, action) = (t("lng_manage_peer_request_apply_title"), t("lng_manage_peer_request_apply_confirm"));
        self.manage_quest(title, words, action, cx, move |this, apply, window, cx| {
            this.store_kind(kind.clone(), name.clone(), apply, window, cx)
        });
        if let Some(quest) = self.manage().and_then(|manage| manage.quest.as_mut()) {
            quest.other = Some(t("lng_manage_peer_request_apply_skip"));
        }
    }

    fn store_kind(&mut self, kind: Kind, name: String, apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.manage().map(|manage| manage.chat) else { return };
        let me = self.me;
        let channel = self.is_channel(chat);
        let name = if kind.open { name } else { String::new() };
        let Some(client) = self.client() else {
            self.demo_links.insert(chat, name.clone());
            if let Some(known) = self.known.get_mut(&chat) {
                (known.own_name, known.approval) = (name, kind.approval);
                (known.extra.members, known.extra.protected) = (kind.members, kind.protected);
                for link in known.links.values_mut().flat_map(|links| &mut links.list).filter(|link| apply && !link.is_primary) {
                    link.creates_join_request = kind.approval;
                }
            }
            return self.ask_manage(chat, Page::Main, window, cx);
        };
        let Some(known) = self.known.get(&chat) else { return };
        let (own, approval) = (known.own_name.clone(), known.approval);
        let (members, protected) = (known.extra.members, known.extra.protected);
        let hides = !kind.open && !known.names.active.is_empty();
        let makers: Vec<i64> = std::iter::once(me).chain(known.makers.iter().map(|(id, _)| *id)).collect();
        self.act("", Some(Page::Main), window, cx, async move {
            let needs = name != own || kind.approval != approval || kind.members != members;
            let chat = if needs { lift(chat, client).await? } else { chat };
            let id = CHANNELS - chat;
            if name != own {
                functions::set_supergroup_username(id, name, client).await?;
            }
            if hides {
                functions::disable_all_supergroup_usernames(id, client).await?;
            }
            if !channel && kind.members != members {
                functions::toggle_supergroup_join_to_send_messages(id, kind.members, client).await?;
            }
            if !channel && kind.approval != approval {
                functions::toggle_supergroup_join_by_request(id, kind.approval, client).await?;
            }
            if kind.protected != protected {
                functions::toggle_chat_has_protected_content(chat, kind.protected, client).await?;
            }
            if apply {
                apply_to_links(chat, makers, kind.approval, client).await?;
            }
            Ok(chat)
        });
    }
}

/// Lets people in by hand who come by the links that there are, or not.
async fn apply_to_links(chat: i64, makers: Vec<i64>, on: bool, client: i32) -> Result<(), types::Error> {
    for maker in makers {
        let mut last = None;
        loop {
            let (part, _) = links_part(chat, maker, false, last.as_ref(), client).await?;
            for link in part.iter().filter(|link| !link.is_primary && link.creates_join_request != on) {
                // A link that asks cannot have a number of uses.
                let limit = if on { 0 } else { link.member_limit };
                let (url, name, until) = (link.invite_link.clone(), link.name.clone(), link.expiration_date);
                functions::edit_chat_invite_link(chat, url, name, until, limit, on, client).await?;
            }
            match part.into_iter().last() {
                Some(link) => last = Some(link),
                None => break,
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn public_names_are_looked_at_before_asking() {
        for bad in ["blog", "1blog", "мой_блог", "my blog", ""] {
            assert!(name_problem(bad).is_some(), "{bad}");
        }
        assert!(name_problem("my_blog").is_none() && name_problem(&"a".repeat(33)).is_some());
    }

    #[test]
    fn words_between_stars_are_bold() {
        assert_eq!(bold("a **bc** d"), ("a bc d".into(), vec![2..4]));
        assert_eq!(bold("нет"), ("нет".into(), vec![]));
    }

    #[test]
    fn names_trade_places() {
        let mut names: Vec<String> = ["a", "b", "c"].map(Into::into).into();
        moved(&mut names, 0, 2);
        assert_eq!(names, ["b", "c", "a"]);
        moved(&mut names, 5, 0);
        assert_eq!(names, ["b", "c", "a"]);
    }
}
