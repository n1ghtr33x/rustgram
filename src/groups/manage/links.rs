//! Links that let people in: those of the user and of other admins, one of
//! them, making and changing one: edit_peer_invite_links.cpp,
//! edit_peer_invite_link.cpp and edit_invite_link.cpp.

use super::*;
use crate::{
    kit::field::field,
    kit::lang::{tf, tn},
    kit::emoji,
    settings::window::{Glyph, choice, gap, head, note, person_row, row, toggle},
    telegram::written::Written,
};
use crate::ui::{menu_item, popup};
use gpui::{AnyElement, ClipboardItem, FontWeight, MouseButton, MouseDownEvent, Stateful};
use tdlib_rs::enums::{ChatInviteLinkCounts, ChatInviteLinks};

type Invite = types::ChatInviteLink;

/// How many links come at once
const MANY: i32 = 100;
/// The spans that a link can work for; a longer number is the time when it
/// ends. The numbers of people that it can let in.
const SPANS: [(i64, &str); 3] = [(3600, "lng_hours"), (DAY as i64, "lng_days"), (7 * DAY as i64, "lng_weeks")];
const USES: [i32; 3] = [1, 10, 100];
/// kMaxLimit and kMaxLabelLength
const MOST: i32 = 200_000;
const NAME: usize = 32;

/// The links that one admin has made
#[derive(Default)]
pub struct Links {
    pub list: Vec<Invite>,
    /// Those that no longer work
    pub gone: Vec<Invite>,
    pub end: bool,
    pub busy: bool,
}

impl Links {
    /// The one that there always is
    pub fn primary(&self) -> Option<&Invite> {
        self.list.iter().find(|link| link.is_primary)
    }
}

/// What is chosen for a new link, or for one that is changed
#[derive(Clone, Default)]
pub struct Draft {
    until: i64,
    uses: i32,
    /// Whether the number of people is typed
    typed: bool,
    asks: bool,
}

/// The next links of an admin after `last`, and how many there are
pub async fn links_part(
    chat: i64,
    maker: i64,
    revoked: bool,
    last: Option<&Invite>,
    client: i32,
) -> Result<(Vec<Invite>, i32), types::Error> {
    let (date, link) = last.map_or((0, String::new()), |last| (last.date, last.invite_link.clone()));
    let ChatInviteLinks::ChatInviteLinks(found) =
        functions::get_chat_invite_links(chat, maker, revoked, date, link, MANY, client).await?;
    Ok((found.invite_links, found.total_count))
}

/// The admins who have made links beside the user
pub async fn link_makers(chat: i64, me: i64, client: i32) -> Vec<(i64, i32)> {
    let Ok(ChatInviteLinkCounts::ChatInviteLinkCounts(found)) = functions::get_chat_invite_link_counts(chat, client).await
    else {
        return Vec::new();
    };
    let found = found.invite_link_counts.into_iter().filter(|one| one.user_id != me && one.invite_link_count > 0);
    found.map(|one| (one.user_id, one.invite_link_count)).collect()
}

/// IsExpiredLink
fn expired(link: &Invite, now: i64) -> bool {
    let late = link.expiration_date > 0 && link.expiration_date as i64 <= now;
    late || (link.member_limit > 0 && link.member_limit <= link.member_count)
}

/// ComputeColor: how much of its time or its uses is gone
fn link_color(link: &Invite, now: i64) -> &'static str {
    let part = |gone: i64, all: i64| if all > 0 { gone.clamp(0, all) as f32 / all as f32 } else { 0. };
    let start = link.edit_date.max(link.date) as i64;
    let time = part(now - start, link.expiration_date as i64 - start);
    let gone = time.max(part(link.member_count as i64, link.member_limit as i64));
    match gone {
        _ if link.is_revoked => "windowSubTextFg",
        _ if expired(link, now) => "msgFile3Bg",
        _ if link.expiration_date == 0 && link.member_limit == 0 => "msgFile1Bg",
        gone if gone >= 0.75 => "msgFile4Bg",
        _ => "msgFile2Bg",
    }
}

/// ComputeStatus
fn link_status(link: &Invite, now: i64) -> String {
    let (used, limit, asked) = (link.member_count as i64, link.member_limit as i64, link.pending_join_request_count as i64);
    let over = expired(link, now);
    let mut words = match used {
        1.. => tn("lng_group_invite_joined", used, &[]),
        _ if !over && !link.is_revoked && limit > 0 => tn("lng_group_invite_can_join", limit, &[]),
        _ => t("lng_group_invite_no_joined").into(),
    };
    if link.is_revoked {
        return words;
    }
    if over {
        return format!("{words} • {}", t("lng_group_invite_link_expired"));
    }
    if used > 0 && limit > used {
        words += &format!(", {}", tn("lng_group_invite_remaining", limit - used, &[]));
    } else if used > 0 && asked > 0 {
        words += &format!(", {}", tn("lng_group_invite_requested", asked, &[]));
    } else if asked > 0 {
        words = tn("lng_group_invite_requested_full", asked, &[]);
    }
    match link.expiration_date as i64 - now {
        left if left >= DAY as i64 => words += &format!(" • {}", tn("lng_group_invite_days_left", left / DAY as i64, &[])),
        1.. => words += &format!(" • {}", model::clock(link.expiration_date as i64)),
        _ => {}
    }
    if link.creates_join_request {
        words += &format!(" • {}", t("lng_group_invite_approval_required"));
    }
    words
}

/// The name of a link, or the link without its address
fn link_name(link: &Invite) -> String {
    let bare = link.invite_link.trim_start_matches("https://").to_string();
    if link.name.is_empty() { bare } else { link.name.clone() }
}

/// inviteLinkCopy: a button as wide as its half
fn wide(id: &'static str, sign: &'static str, words: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .h(px(36.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(4.))
        .bg(c("activeButtonBg"))
        .text_color(c("activeButtonFg"))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .hover(|s| s.bg(c("activeButtonBgOver")))
        .child(Glyph(sign, "activeButtonFg", 1.))
        .child(t(words))
}

impl Rustgram {
    /// The link that a page is about
    fn chosen_link(&self, manage: &Manage) -> Option<&Invite> {
        let links = self.known.get(&manage.chat)?.links.values();
        links.flat_map(|links| links.list.iter().chain(&links.gone)).find(|link| link.invite_link == manage.chosen)
    }

    /// Asks for the next links of an admin.
    pub fn load_links(&mut self, chat: i64, maker: i64, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(links) = self.known.get_mut(&chat).map(|known| known.links.entry(maker).or_default()) else { return };
        let Some(client) = client.filter(|_| !links.end && !links.busy) else { return };
        links.busy = true;
        // The main link may stand out of the order.
        let last = links.list.iter().rev().find(|link| !link.is_primary).cloned();
        cx.spawn(async move |this, cx| {
            let found = links_part(chat, maker, false, last.as_ref(), client).await;
            let gone = match last {
                Some(_) => None,
                None => links_part(chat, maker, true, None, client).await.ok(),
            };
            let _ = this.update(cx, |this, cx| {
                let Some(links) = this.known.get_mut(&chat).and_then(|known| known.links.get_mut(&maker)) else { return };
                links.busy = false;
                if let Some((gone, _)) = gone {
                    links.gone = gone;
                }
                match found {
                    Ok((mut new, _)) => {
                        new.retain(|link| links.list.iter().all(|other| other.invite_link != link.invite_link));
                        links.end = new.is_empty();
                        links.list.extend(new);
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        links.end = true;
                        if let Some(manage) = this.manage().filter(|manage| manage.chat == chat) {
                            manage.error = Some(explain(&error.message));
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The dots at the end of a link, which open its menu: inviteLinkThreeDots
    fn link_dots(&self, url: &str, cx: &mut Context<Self>) -> Stateful<Div> {
        let url = url.to_string();
        div()
            .id("link-dots")
            .flex_none()
            .w(px(36.))
            .h(px(40.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(Glyph("info_edit_dotsmini", "dialogsMenuIconFg", 1.))
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                cx.stop_propagation();
                this.open_link_menu(url.clone(), event.position(), cx);
            }))
    }

    fn open_link_menu(&mut self, url: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(manage) = self.manage().filter(|manage| manage.quest.is_none()) {
            manage.menu = Some((url, at));
        }
        cx.notify();
    }

    fn copy_link(&mut self, url: &str, cx: &mut Context<Self>) {
        crate::app::hidden::copy(cx, ClipboardItem::new_string(url.into()));
        self.notify_user(t("lng_group_invite_copied").into(), cx);
    }

    fn share_link(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Dialog::SendText(Written::new(url.to_string(), &[])), window, cx)
    }

    /// LinksController::createRowContextMenu
    pub fn invite_menu(&self, manage: &Manage, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (chat, (url, at)) = (manage.chat, manage.menu.clone()?);
        let links = self.known.get(&chat)?.links.values();
        let link = links.flat_map(|links| links.list.iter().chain(&links.gone)).find(|link| link.invite_link == url)?;
        let (primary, maker) = (link.is_primary, link.creator_user_id);
        type Press = fn(&mut Rustgram, i64, i64, bool, String, &mut Window, &mut Context<Rustgram>);
        let gone: &[(_, _, _, Press)] = &[(
            "row-forget",
            "menu_delete",
            "lng_group_invite_context_delete",
            |this, chat, maker, _, url, _, cx| this.ask_forget_link(chat, maker, Some(url), cx),
        )];
        let works: &[(_, _, _, Press)] = &[
            ("row-copy", "menu_copy", "lng_group_invite_context_copy", |this, _, _, _, url, _, cx| this.copy_link(&url, cx)),
            ("row-share", "menu_share", "lng_group_invite_context_share", |this, _, _, _, url, window, cx| {
                this.share_link(&url, window, cx)
            }),
            ("row-qr", "menu_qr_code", "lng_group_invite_context_qr", |this, _, _, _, url, window, cx| {
                this.ask(Dialog::Qr(url), window, cx)
            }),
            ("row-edit", "menu_edit", "lng_group_invite_context_edit", |this, _, _, _, url, window, cx| {
                this.edit_link(Some(url), window, cx)
            }),
            ("row-revoke", "menu_remove", "lng_group_invite_context_revoke", |this, chat, maker, primary, url, _, cx| {
                this.ask_revoke(chat, maker, url, primary, cx)
            }),
        ];
        let items = if link.is_revoked { gone } else { works }.iter().filter(|(id, ..)| !primary || *id != "row-edit");
        let items = items.map(|&(id, icon, label, press)| {
            let url = url.clone();
            menu_item(id, icon, t(label), self.chat_list.scale).on_click(cx.listener(move |this, _, window, cx| {
                if let Some(manage) = this.manage() {
                    manage.menu = None;
                }
                press(this, chat, maker, primary, url.clone(), window, cx);
                cx.notify();
            }))
        });
        let items = items.collect();
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                if let Some(manage) = this.manage() {
                    manage.menu = None;
                }
                cx.notify();
            }),
        ))
    }

    /// AddPermanentLinkBlock: a link with what can be done with it
    pub fn link_block(&self, link: &Invite, cx: &mut Context<Self>) -> Div {
        let url = link.invite_link.clone();
        let dots = self.link_dots(&url, cx);
        let copy = |url: String| cx.listener(move |this, _: &gpui::ClickEvent, _, cx| this.copy_link(&url, cx));
        let (sent, asked) = (url.clone(), url.clone());
        let share = cx.listener(move |this, _: &gpui::ClickEvent, window, cx| this.share_link(&sent, window, cx));
        div()
            .px(px(22.))
            .pb(px(8.))
            .child(
                div()
                    .id("link-field")
                    .h(px(40.))
                    .pl(px(12.))
                    .rounded(px(4.))
                    .bg(c("filterInputInactiveBg"))
                    .flex()
                    .items_center()
                    .cursor_pointer()
                    .child(div().flex_1().min_w_0().truncate().child(url.trim_start_matches("https://").to_string()))
                    .child(dots)
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.open_link_menu(asked.clone(), event.position, cx)
                    }))
                    .on_click(copy(url.clone())),
            )
            .child(
                div()
                    .mt(px(10.))
                    .flex()
                    .gap(px(8.))
                    .child(wide("link-copy", "info_edit_links_copy", "lng_group_invite_context_copy").on_click(copy(url)))
                    .child(wide("link-share", "info_edit_links_share", "lng_group_invite_context_share").on_click(share)),
            )
    }

    /// RevokeLinkBox
    fn ask_revoke(&mut self, chat: i64, maker: i64, url: String, primary: bool, cx: &mut Context<Self>) {
        let words = t("lng_group_invite_revoke_about").into();
        self.manage_quest("", words, t("lng_group_invite_context_revoke"), cx, move |this, _, window, cx| {
            let own = maker == this.me;
            // The page of the link itself has nothing to show any more.
            let page = if own { Page::Links } else { Page::Others(maker) };
            let page = if this.manage().is_some_and(|manage| manage.page == Page::Kind) { Page::Kind } else { page };
            let Some(client) = this.client() else {
                if let Some(known) = this.known.get_mut(&chat) {
                    let links = known.links.entry(maker).or_default();
                    if let Some(at) = links.list.iter().position(|link| link.invite_link == url) {
                        links.gone.insert(0, Invite { is_revoked: true, is_primary: false, ..links.list.remove(at) });
                    }
                    if primary {
                        let invite_link = format!("{url}2");
                        let new = Invite { invite_link, is_primary: true, creator_user_id: maker, ..Default::default() };
                        links.list.insert(0, new);
                    }
                }
                return this.manage_next(chat, Some(page), window, cx);
            };
            let url = url.clone();
            this.act("", Some(page), window, cx, async move {
                // Only the own main link gets another one in its place this way;
                // for that of another admin Telegram makes it by itself.
                match own && primary {
                    true => drop(functions::replace_primary_chat_invite_link(chat, client).await?),
                    false => drop(functions::revoke_chat_invite_link(chat, url, client).await?),
                }
                Ok(chat)
            });
        });
    }

    /// Forgets a link of an admin that no longer works, or all of them.
    fn ask_forget_link(&mut self, chat: i64, maker: i64, url: Option<String>, cx: &mut Context<Self>) {
        let words = if url.is_some() { "lng_group_invite_delete_sure" } else { "lng_group_invite_delete_all_sure" };
        self.manage_quest("", t(words).into(), t("lng_box_delete"), cx, move |this, _, window, cx| {
            let page = Some(if maker == this.me { Page::Links } else { Page::Others(maker) });
            let url = url.clone();
            let Some(client) = this.client() else {
                if let Some(links) = this.known.get_mut(&chat).and_then(|known| known.links.get_mut(&maker)) {
                    links.gone.retain(|link| url.as_ref().is_some_and(|url| *url != link.invite_link));
                }
                return this.manage_next(chat, page, window, cx);
            };
            this.act("", page, window, cx, async move {
                match url {
                    Some(url) => functions::delete_revoked_chat_invite_link(chat, url, client).await?,
                    None => functions::delete_all_revoked_chat_invite_links(chat, maker, client).await?,
                }
                Ok(chat)
            });
        });
    }

    /// The links of an admin that no longer work, below the others
    fn gone_links(&self, chat: i64, maker: i64, cx: &mut Context<Self>) -> Option<Div> {
        let gone = self.known.get(&chat)?.links.get(&maker).map(|links| links.gone.as_slice()).filter(|gone| !gone.is_empty())?;
        let rows: Vec<_> = gone.iter().map(|link| self.invite_row(link, model::now(), cx)).collect();
        let all = row("links-forget", t("lng_group_invite_context_delete_all"), String::new())
            .text_color(c("attentionButtonFg"))
            .on_click(cx.listener(move |this, _, _, cx| this.ask_forget_link(chat, maker, None, cx)));
        Some(div().child(gap()).child(head(t("lng_group_invite_revoked_title"))).child(all).children(rows))
    }

    fn invite_row(&self, link: &Invite, now: i64, cx: &mut Context<Self>) -> Stateful<Div> {
        let sign = div().flex_none().size(px(42.)).rounded_full().bg(c(link_color(link, now)));
        let sign = sign.flex().items_center().justify_center().child(Glyph("info_edit_links_link", "historyFileThumbIconFg", 1.));
        let (url, asked) = (link.invite_link.clone(), link.invite_link.clone());
        person_row(format!("link-{url}"), sign, &link_name(link), link_status(link, now))
            .child(self.link_dots(&url, cx))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                this.open_link_menu(asked.clone(), event.position, cx)
            }))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(manage) = this.manage() {
                    (manage.chosen, manage.from, manage.page) = (url.clone(), Some(manage.page), Page::Link);
                }
                cx.notify();
            }))
    }

    pub fn links_page(&self, manage: &Manage, maker: i64, cx: &mut Context<Self>) -> Div {
        let (chat, now) = (manage.chat, model::now());
        let Some(known) = self.known.get(&chat) else { return div() };
        let own = maker == self.me;
        let links = known.links.get(&maker);
        let list = links.map(|links| links.list.as_slice()).unwrap_or_default();
        let rows: Vec<_> = list
            .iter()
            .filter(|link| !(own && link.is_primary))
            .map(|link| self.invite_row(link, now, cx))
            .collect();
        let more = links.is_none_or(|links| !links.end && !links.busy)
            .then(|| self.when_near(cx, move |this, cx| this.load_links(chat, maker, cx)));
        if !own {
            let wait = links.is_none_or(|links| links.list.is_empty() && !links.end);
            return div()
                .child(person_row("maker", self.speaker_face(maker, 42.), &self.name_seen(maker), String::new()))
                .child(gap())
                .when(wait, |el| el.child(note(t("lng_contacts_loading")).pt(px(10.))))
                .children(rows)
                .children(more)
                .children(self.gone_links(chat, maker, cx));
        }
        let about = match self.is_channel(chat) {
            true => "lng_group_invite_about_permanent_channel",
            false => "lng_group_invite_about_permanent_group",
        };
        let main = links.and_then(Links::primary).map(|link| {
            let title = head(t("lng_create_permanent_link_title"));
            div().child(title).child(self.link_block(link, cx)).child(note(t(about)))
        });
        let makers = (!known.makers.is_empty()).then(|| {
            let rows = known.makers.iter().map(|&(id, count)| {
                let count = tn("lng_group_invite_other_count", count as i64, &[]);
                person_row(format!("maker-{id}"), self.speaker_face(id, 42.), &self.name_seen(id), count).on_click(
                    cx.listener(move |this, _, window, cx| this.ask_manage(chat, Page::Others(id), window, cx)),
                )
            });
            let rows: Vec<_> = rows.collect();
            div().child(gap()).child(head(t("lng_group_invite_other_title"))).children(rows)
        });
        div()
            .children(main)
            .child(gap())
            .child(
                row("new-link", t("lng_group_invite_add"), String::new())
                    .text_color(c("lightButtonFg"))
                    .on_click(cx.listener(|this, _, window, cx| this.edit_link(None, window, cx))),
            )
            .children(rows)
            .children(more)
            .child(note(t("lng_group_invite_add_about")).pt(px(10.)))
            .children(makers)
            .children(self.gone_links(chat, maker, cx))
    }

    pub fn link_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let (chat, now) = (manage.chat, model::now());
        let Some(link) = self.chosen_link(manage) else {
            return note(t("lng_group_invite_bad_link"));
        };
        let over = expired(link, now);
        let late = link.expiration_date > 0 && link.expiration_date as i64 <= now;
        let when = match (over, late) {
            _ if link.is_revoked => t("own_manage_link_gone").to_string(),
            (_, true) => t("lng_group_invite_expired_about").to_string(),
            (true, _) => t("lng_group_invite_used_about").to_string(),
            _ if link.expiration_date > 0 => {
                let when = model::exact(link.expiration_date as i64);
                tf("lng_group_invite_expires_at", &[("when", &when)])
            }
            _ => String::new(),
        };
        let left = link.member_limit - link.member_count;
        let left = (!over && !link.is_revoked && link.member_limit > 0 && link.member_count == 0)
            .then(|| note(tn("lng_group_invite_can_join_via_link", left as i64, &[])).pt(px(10.)));
        let maker = link.creator_user_id;
        let made = person_row("maker", self.speaker_face(maker, 42.), &self.name_seen(maker), crate::media::viewer::when(link.date as i64))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.close_boxes(window, cx);
                this.open_profile(maker, cx);
            }));
        let url = link.invite_link.clone();
        let block = match link.is_revoked {
            true => div().child(
                row("link-forget", t("lng_group_invite_delete"), String::new())
                    .text_color(c("attentionButtonFg"))
                    .on_click(cx.listener(move |this, _, _, cx| this.ask_forget_link(chat, maker, Some(url.clone()), cx))),
            ),
            false => self.link_block(link, cx),
        };
        let list = |id: &'static str, words: &'static str, count: i32, role: Role| {
            row(id, words, count.to_string())
                .on_click(cx.listener(move |this, _, window, cx| this.link_people(role, window, cx)))
        };
        let asked = link.pending_join_request_count;
        let title = Role::Asked.title(self.is_channel(chat), false);
        let edited = link.invite_link.clone();
        let change = if over { "lng_group_invite_reactivate" } else { "lng_group_invite_context_edit" };
        let change = row("link-edit", t(change), String::new())
            .on_click(cx.listener(move |this, _, window, cx| this.edit_link(Some(edited.clone()), window, cx)));
        div()
            .when(!link.name.is_empty(), |el| {
                el.child(div().px(px(22.)).pb(px(8.)).font_weight(FontWeight::SEMIBOLD).child(emoji::text(&link.name)))
            })
            .child(block)
            .when(!when.is_empty(), |el| el.child(note(when)))
            .when(!link.is_primary && !link.is_revoked, |el| el.child(gap()).child(change))
            .child(gap())
            .child(head(t("lng_group_invite_created_by")))
            .child(made)
            .child(gap())
            .when(asked > 0, |el| el.child(list("link-asked", title, asked, Role::Asked)))
            .child(list("link-joined", t("own_manage_joined"), link.member_count, Role::Joined))
            .children(left)
    }

    /// Who has come by the open link, or asks to
    fn link_people(&mut self, role: Role, window: &mut Window, cx: &mut Context<Self>) {
        let Some((chat, link, from)) = self.manage().map(|m| (m.chat, m.chosen.clone(), m.from)) else { return };
        self.manage_open(chat, Page::Crew(role), link, from, window, cx);
    }

    /// A new link, or a change of one
    fn edit_link(&mut self, link: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mut manage) = self.manage().cloned() else { return };
        let over = manage.page == Page::Link;
        let from = if over { manage.from } else { Some(manage.page) };
        manage.chosen = link.unwrap_or_default();
        let old = self.chosen_link(&manage).cloned();
        self.manage_open(manage.chat, Page::EditLink(over), manage.chosen, from, window, cx);
        let Some(manage) = self.manage() else { return };
        let Some(old) = old else { return };
        let now = model::now();
        let until = old.expiration_date as i64;
        manage.draft = Draft {
            until: if until > now { until } else { 0 },
            uses: old.member_limit,
            typed: old.member_limit > 0 && !USES.contains(&old.member_limit),
            asks: old.creates_join_request,
        };
        let (first, second) = (manage.first.clone(), manage.second.clone());
        first.update(cx, |field, cx| field.set(&old.name, cx));
        if old.member_limit > 0 {
            second.update(cx, |field, cx| field.set(&old.member_limit.to_string(), cx));
        }
    }

    fn draft_change(&mut self, change: impl FnOnce(&mut Draft), cx: &mut Context<Self>) {
        if let Some(manage) = self.manage() {
            manage.error = None;
            change(&mut manage.draft);
        }
        cx.notify();
    }

    pub fn edit_link_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let (chat, draft) = (manage.chat, &manage.draft);
        let channel = self.is_channel(chat);
        let public = !self.public_link(chat).is_empty();
        let approval = self.known.get(&chat).is_some_and(|known| known.approval);
        // Anyone comes in by the public link anyway.
        let useless = public && !approval;
        let asks = draft.asks;
        let approve = toggle(
            "link-asks",
            t(if channel { "lng_group_invite_request_approve_channel" } else { "lng_group_invite_request_approve" }),
            asks && !useless,
        );
        let approve = approve.when(useless, |el| el.opacity(0.5)).on_click(cx.listener(move |this, _, _, cx| {
            if !useless {
                this.draft_change(|draft| draft.asks = !asks, cx);
            }
        }));
        let about = t(match (useless, channel) {
            (true, true) => "lng_group_invite_about_approve_disabled_channel",
            (true, false) => "lng_group_invite_about_approve_disabled",
            (_, true) => "lng_group_invite_about_approve_channel",
            _ => "lng_group_invite_about_approve",
        });
        let time = |id: String, words: String, on: bool, until: i64| {
            choice(id, words, on).on_click(cx.listener(move |this, _, _, cx| this.draft_change(|draft| draft.until = until, cx)))
        };
        let mut times = vec![time("until-0".into(), t("lng_group_invite_expire_never").into(), draft.until == 0, 0)];
        times.extend(SPANS.map(|(span, key)| time(format!("until-{span}"), tn(key, 1, &[]), draft.until == span, span)));
        if draft.until > 0 && SPANS.iter().all(|(span, _)| *span != draft.until) {
            times.push(time("until-date".into(), model::exact(draft.until), true, draft.until));
        }
        times.push(choice("until-other", t("lng_group_invite_expire_custom"), false).on_click(cx.listener(
            |this, _, window, cx| {
                let then = |this: &mut Self, until, window: &mut Window, cx: &mut Context<Self>| {
                    this.close_dialog(window, cx);
                    this.draft_change(|draft| draft.until = until, cx);
                };
                this.ask_when_then(t("lng_group_invite_expire_after"), then, window, cx)
            },
        )));
        let uses = |id: String, words: String, on: bool, uses: i32, typed: bool| {
            choice(id, words, on).on_click(cx.listener(move |this, _, window, cx| {
                this.draft_change(|draft| (draft.uses, draft.typed) = (uses, typed), cx);
                if typed && let Some(field) = this.manage().map(|manage| manage.second.clone()) {
                    window.focus(&gpui::Focusable::focus_handle(field.read(cx), cx), cx);
                }
            }))
        };
        let mut limits = vec![uses("uses-0".into(), t("lng_group_invite_usage_any").into(), !draft.typed && draft.uses == 0, 0, false)];
        limits.extend(USES.map(|count| {
            uses(format!("uses-{count}"), count.to_string(), !draft.typed && draft.uses == count, count, false)
        }));
        limits.push(uses("uses-other".into(), t("lng_group_invite_usage_custom").into(), draft.typed, draft.uses, true));
        let limit = div()
            .child(gap())
            .child(head(t("lng_group_invite_usage_title")))
            .children(limits)
            .when(draft.typed, |el| el.child(div().px(px(22.)).pb(px(10.)).child(field(&manage.second).low())))
            .child(note(t("lng_group_invite_usage_about")));
        div()
            .child(approve)
            .child(note(about))
            .child(gap())
            .child(head(t("lng_group_invite_label_header")))
            .child(div().px(px(22.)).pb(px(8.)).child(field(&manage.first).low()))
            .child(note(t("lng_group_invite_label_about")))
            .child(gap())
            .child(head(t("lng_group_invite_expire_title")))
            .children(times)
            .child(note(t("lng_group_invite_expire_about")))
            // Telegram counts no uses where everybody is let in by hand.
            .when(!asks || useless, |el| el.child(limit))
    }

    pub fn save_link(&mut self, manage: Manage, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, draft) = (manage.chat, manage.draft);
        let name = manage.first.read(cx).text().trim().to_string();
        if name.chars().count() > NAME {
            return self.manage_failed(t("own_manage_link_name_long").into(), cx);
        }
        let public = !self.public_link(chat).is_empty();
        let approval = self.known.get(&chat).is_some_and(|known| known.approval);
        let asks = draft.asks && !(public && !approval);
        let typed = manage.second.read(cx).text().trim().parse::<i32>().ok().filter(|count| (1..=MOST).contains(count));
        let uses = match (asks, draft.typed, typed) {
            (true, ..) => 0,
            (_, true, Some(count)) => count,
            (_, true, None) => return self.manage_failed(tf("own_manage_uses_wrong", &[("count", &MOST.to_string())]), cx),
            _ => draft.uses,
        };
        let until = end_of(draft.until);
        let url = manage.chosen;
        let me = self.me;
        let back = match (url.is_empty(), manage.from) {
            (false, Some(page)) => page,
            _ => Page::Links,
        };
        let Some(client) = self.client() else {
            if let Some(known) = self.known.get_mut(&chat) {
                let mut all = known.links.values_mut().flat_map(|links| &mut links.list);
                let change = |link: &mut Invite| {
                    link.name = name.clone();
                    (link.expiration_date, link.member_limit, link.creates_join_request) = (until, uses, asks);
                };
                match all.find(|link| link.invite_link == url) {
                    Some(link) => change(link),
                    None => {
                        let links = known.links.entry(me).or_default();
                        let url = format!("https://t.me/+primer{}", links.list.len() + 1);
                        let (date, creator_user_id) = (model::now() as i32, me);
                        let mut link = Invite { invite_link: url, creator_user_id, date, ..Default::default() };
                        change(&mut link);
                        links.list.push(link);
                    }
                }
            }
            return self.ask_manage(chat, back, window, cx);
        };
        self.act("", Some(back), window, cx, async move {
            if url.is_empty() {
                functions::create_chat_invite_link(chat, name, until, uses, asks, client).await?;
            } else {
                functions::edit_chat_invite_link(chat, url, name, until, uses, asks, client).await?;
            }
            Ok(chat)
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_link_tells_what_is_left_of_it() {
        let now = 1_000_000;
        let link = |used, limit, until| Invite {
            member_count: used,
            member_limit: limit,
            expiration_date: until,
            ..Default::default()
        };
        let color = |link: Invite| link_color(&link, now);
        assert_eq!(color(link(5, 0, 0)), "msgFile1Bg");
        assert_eq!(color(link(1, 10, 0)), "msgFile2Bg");
        assert_eq!(color(link(8, 10, 0)), "msgFile4Bg");
        assert_eq!(color(link(10, 10, 0)), "msgFile3Bg");
        assert_eq!(color(link(0, 0, 999_999)), "msgFile3Bg");
        assert_eq!(color(Invite { is_revoked: true, ..link(0, 0, 0) }), "windowSubTextFg");
        assert!(expired(&link(3, 3, 0), now) && !expired(&link(2, 3, 1_000_001), now));
        assert_eq!(link_name(&Invite { invite_link: "https://t.me/+a".into(), ..Default::default() }), "t.me/+a");
    }
}
