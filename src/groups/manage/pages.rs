//! The pages of the box where a group or channel is run.

use super::*;
use crate::{
    kit::boxes::{Dialog, label_rich},
    kit::field::field,
    kit::scroll::scrolled,
    messages::later::small,
    people::face::Whose,
    premium::boost::Need,
    settings::window::{danger, gap, note, page_row, toggle_named},
};
use gpui::{SharedString, Stateful};

/// How high the pages are at most: boxMaxListHeight
const HIGH: f32 = 492.;
/// The title of a box, its way back, its buttons and boxVerticalMargin around it
const AROUND: f32 = 48. + 26. + 60. + 2. * 10.;

/// How high a page may be in a window
// ponytail: taken when a page is opened; a window that is made lower meanwhile
// cuts it until the next page.
pub fn high(window: &Window) -> f32 {
    (window.viewport_size().height.as_f32() - AROUND).clamp(120., HIGH)
}

impl Manage {
    /// The field that filters the open list
    pub fn find(&self) -> Option<&Entity<TextInput>> {
        let list = matches!(self.page, Page::Crew(_) | Page::Choose(_));
        (list && self.quest.is_none() && self.menu.is_none()).then_some(&self.first)
    }
}

impl Rustgram {
    /// The title and the main button
    pub fn manage_words(&self, manage: &Manage) -> (&'static str, &'static str) {
        if let Some(quest) = &manage.quest {
            return (quest.title, quest.action);
        }
        let channel = self.is_channel(manage.chat);
        let save = t("lng_settings_save");
        match manage.page {
            Page::Main => (
                t(if channel { "lng_manage_channel_title" } else { "lng_manage_group_title" }),
                if self.chat(manage.chat).is_some_and(|chat| chat.power.info) { save } else { "" },
            ),
            Page::Kind => {
                (t(if channel { "lng_manage_peer_channel_type" } else { "lng_manage_peer_group_type" }), save)
            }
            Page::TooMany => (t("lng_links_limit_title"), ""),
            Page::Reactions => (t("lng_manage_peer_reactions"), save),
            Page::Discussion => {
                (t(if channel { "lng_manage_discussion_group" } else { "lng_manage_linked_channel" }), "")
            }
            Page::NewGroup => (t("lng_create_group_title"), t("lng_create_group_create")),
            Page::Stickers => (t("lng_group_stickers"), ""),
            Page::Permissions => (t("lng_manage_peer_permissions"), save),
            Page::Admin(id) => {
                let status = self.known.get(&manage.chat).and_then(|known| known.statuses.get(&id));
                let old = matches!(status, Some(Status::Administrator(_) | Status::Creator(_)));
                let title = if old { "lng_rights_edit_admin" } else { "lng_channel_add_admin" };
                (t(title), if self.may_edit_admin(manage.chat, id) { save } else { "" })
            }
            Page::Limit(_) => (t("lng_rights_user_restrictions"), save),
            Page::Crew(role) => (role.title(channel, false), ""),
            Page::Choose(role) => (role.title(channel, true), ""),
            Page::Links | Page::Others(_) => (t("lng_group_invite_title"), ""),
            Page::Link => (t("lng_manage_peer_link_invite"), ""),
            Page::EditLink(_) if manage.chosen.is_empty() => {
                (t("lng_group_invite_new_title"), t("lng_formatting_link_create"))
            }
            Page::EditLink(_) => (t("lng_group_invite_edit_title"), save),
            Page::Moderate => self.moderate_words(manage),
            Page::Topic(_) => (t("lng_forum_topic_edit"), save),
        }
    }

    /// The page that the open one was opened from
    fn manage_up(&self, manage: &Manage) -> Option<Page> {
        match manage.page {
            page if page == manage.root => None,
            Page::Main | Page::Moderate | Page::Topic(_) => None,
            Page::Admin(_) | Page::Limit(_) => manage.from,
            Page::TooMany => Some(Page::Kind),
            Page::NewGroup => Some(Page::Discussion),
            // Only groups say what members may do.
            Page::Crew(Role::Exceptions | Role::Removed) if !self.is_channel(manage.chat) => Some(Page::Permissions),
            Page::Crew(role) => Some(role.parent()),
            Page::Choose(role) => Some(Page::Crew(role)),
            Page::Others(_) => Some(Page::Links),
            Page::EditLink(true) => Some(Page::Link),
            Page::Link | Page::EditLink(_) => manage.from.or(Some(Page::Links)),
            _ => Some(Page::Main),
        }
    }

    /// Goes back to the page that the open one was opened from. What was
    /// changed there and not saved is lost, as with a box that is closed.
    fn manage_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(manage) = self.manage().cloned() else { return false };
        let Some(page) = self.manage_up(&manage) else { return false };
        self.manage_open(manage.chat, page, manage.chosen, manage.from, window, cx);
        true
    }

    /// Esc and the button for it close one box of a stack, and the pages are
    /// one there. False if there is nothing to go back to.
    pub fn manage_escape(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(Dialog::Manage(manage)) = &mut self.dialog else { return false };
        if manage.menu.take().is_some() {
            cx.notify();
            return true;
        }
        manage.quest.is_none() && self.manage_back(window, cx)
    }

    /// Whether what the page shows has come from Telegram
    pub fn manage_ready(&self, manage: &Manage) -> bool {
        let known = self.known.get(&manage.chat);
        manage.chat == 0 || known.is_some_and(|known| known.ready) || matches!(manage.page, Page::Topic(_) | Page::Moderate)
    }

    pub fn manage_box(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let error = manage.error.as_ref().map(|text| {
            div().mt(px(12.)).text_color(c("attentionButtonFg")).child(text.clone())
        });
        if let Some(quest) = &manage.quest {
            let other = quest.other.map(|label| {
                small("manage-other", label, "windowActiveTextFg").mt(px(12.)).on_click(cx.listener(
                    |this, _, window, cx| {
                        if let Some(quest) = this.manage().and_then(|manage| manage.quest.take()) {
                            cx.notify();
                            (quest.then)(this, false, window, cx);
                        }
                    },
                ))
            });
            return div().child(label_rich(&quest.words)).children(other);
        }
        let busy = manage.busy.then(|| {
            div().mt(px(12.)).text_color(c("windowSubTextFg")).child(t("lng_contacts_loading"))
        });
        let back = self.manage_up(manage).map(|_| {
            let words: SharedString = format!("‹ {}", t("lng_go_back")).into();
            let link = div().id("manage-back").cursor_pointer().text_color(c("windowActiveTextFg")).child(words);
            let back = |this: &mut Self, _: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>| {
                this.manage_back(window, cx);
            };
            div().mb(px(8.)).flex().child(link.on_click(cx.listener(back)))
        });
        let body = if self.manage_ready(manage) {
            self.manage_page(manage, cx)
        } else {
            note(t("lng_contacts_loading"))
        };
        let list = div().id("manage").max_h(px(manage.high)).overflow_y_scroll().child(body);
        // Every page begins at its top.
        let scroll: SharedString = format!("manage-{}-{:?}", manage.number, manage.page).into();
        let list = scrolled(scroll, list, |bar| bar.solid().edges());
        let menu = self.invite_menu(manage, cx);
        div().children(back).child(div().mx(px(-24.)).child(list)).children(error).children(busy).children(menu)
    }

    fn manage_page(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let chat = manage.chat;
        // These have no space at their sides of their own.
        let own = |input| div().px(px(24.)).pb(px(8.)).child(field(input));
        match manage.page {
            Page::Main => self.manage_main(manage, cx),
            Page::Kind => self.manage_kind_page(manage, cx),
            Page::TooMany => self.too_many_page(manage, cx),
            Page::Permissions => self.permissions_page(manage, cx),
            Page::Limit(id) => self.limit_page(manage, id, cx),
            Page::Admin(id) => self.admin_page(manage, id, cx),
            Page::Crew(role) => self.crew_page(manage, role, false, cx),
            Page::Choose(role) => self.crew_page(manage, role, true, cx),
            Page::Links => self.links_page(manage, self.me, cx),
            Page::Others(maker) => self.links_page(manage, maker, cx),
            Page::Link => self.link_page(manage, cx),
            Page::EditLink(_) => self.edit_link_page(manage, cx),
            Page::Moderate => self.moderate_page(manage, cx),
            Page::Reactions => self.reactions_page(manage, cx),
            Page::Discussion => self.discussion_page(chat, cx),
            Page::Stickers => div().px(px(24.)).child(self.group_sets_page(chat, cx)),
            Page::NewGroup | Page::Topic(_) => own(&manage.first),
        }
    }

    /// Controller::fillManageSection
    fn manage_main(&self, manage: &Manage, cx: &mut Context<Self>) -> Div {
        let chat = manage.chat;
        let Some(found) = self.chat(chat) else { return div() };
        let (power, channel, scale) = (found.power, self.is_channel(chat), self.chat_list.scale);
        let Some(known) = self.known.get(&chat) else { return div() };
        let extra = &known.extra;
        let large = self.td.is_none() || chat < CHANNELS;
        let open = |id: &'static str, icon: &'static str, value: String, page: Page| {
            page_row(id, icon, t(id), value, scale)
                .on_click(cx.listener(move |this, _, window, cx| this.ask_manage(chat, page, window, cx)))
        };
        let count = |count: usize| if count == 0 { String::new() } else { count.to_string() };
        let switch = |id: &'static str, icon: &'static str, label: &'static str, on: bool| {
            let sign = crate::kit::icons::icon(icon, c("menuIconFg"), scale);
            toggle_named(id.into(), t(label).into(), on).pl(px(60.)).child(sign.absolute().left(px(20.)).top(px(8.)))
        };
        let rare = |id, icon, label, on: bool, rare: Rare| {
            switch(id, icon, label, on)
                .on_click(cx.listener(move |this, _, window, cx| this.set_extra(chat, rare, !on, window, cx)))
        };

        let mut kinds: Vec<Stateful<Div>> = Vec::new();
        if power.owner {
            let word = match (self.public_link(chat).is_empty(), extra.protected) {
                (false, _) => "lng_manage_public_peer_title",
                (_, true) => "lng_manage_private_peer_noforwards_title",
                _ => "lng_manage_private_peer_title",
            };
            let key = if channel { "lng_manage_peer_channel_type" } else { "lng_manage_peer_group_type" };
            kinds.push(open(key, "menu_customize", t(word).into(), Page::Kind));
        }
        if extra.linked != 0 || (channel && power.info) {
            let name = match extra.linked {
                0 => t("lng_manage_discussion_group_add").into(),
                linked => self.chat_name(linked),
            };
            let (key, icon) = match channel {
                true => ("lng_manage_discussion_group", "menu_groups"),
                false => ("lng_manage_linked_channel", "menu_channel"),
            };
            kinds.push(open(key, icon, name, Page::Discussion));
        }
        if power.owner && channel {
            kinds.push(rare("extra-letters", "menu_chats", "lng_manage_monoforum", extra.letters, Rare::Letters));
        }
        // In a public group everybody sees everything anyway.
        if power.info && power.ban && !channel && extra.linked == 0 && self.public_link(chat).is_empty() {
            let title = "lng_manage_history_visibility_title";
            kinds.push(rare("extra-history", "menu_chat_bubble", title, extra.history, Rare::History));
        }
        if power.owner && !channel {
            let forum = found.forum;
            kinds.push(switch("forum", "menu_topics", "lng_forum_topics_switch", forum).on_click(cx.listener(
                move |this, _, window, cx| {
                    if !forum && this.known.get(&chat).is_some_and(|known| known.extra.linked != 0) {
                        return this.notify_user(t("lng_forum_topics_no_discussion").replace("**", ""), cx);
                    }
                    this.set_forum(chat, !forum, false, window, cx)
                },
            )));
            if forum {
                // ponytail: a switch and not the two pictures of LayoutButton
                let tabs = self.forums.tabs.chats.contains(&chat);
                kinds.push(switch("forum-tabs", "menu_mode_topics", "lng_edit_topics_tabs", tabs).on_click(
                    cx.listener(move |this, _, window, cx| this.set_forum(chat, true, !tabs, window, cx)),
                ));
            }
        }
        if power.info && large {
            let name = t("lng_edit_channel_color");
            let row = page_row("colors", "menu_palette", name, String::new(), scale);
            kinds.push(row.on_click(cx.listener(move |this, _, window, cx| this.ask_colors(Some(chat), window, cx))));
        }
        if power.info && channel {
            let on = extra.translate;
            let row = switch("extra-translate", "menu_translate", "lng_edit_autotranslate", on);
            kinds.push(row.on_click(cx.listener(move |this, _, window, cx| match on {
                true => this.set_extra(chat, Rare::Translate, false, window, cx),
                false => this.boost_gate(chat, Need::Translate, window, cx, move |this, window, cx| {
                    this.set_extra(chat, Rare::Translate, true, window, cx)
                }),
            })));
        }
        let mut signs = None;
        if power.info && channel {
            let (on, authors) = (known.signs, known.authors);
            let sign = |id, icon, label, on: bool, new: (bool, bool)| {
                switch(id, icon, label, on)
                    .on_click(cx.listener(move |this, _, window, cx| this.set_signs(chat, new.0, new.1, window, cx)))
            };
            kinds.push(sign("signs", "menu_signed", "lng_edit_sign_messages", on, (!on, authors && !on)));
            if on {
                kinds.push(sign("authors", "menu_profile", "lng_edit_sign_profiles", authors, (true, !authors)));
            }
            let about = if on { "lng_edit_sign_profiles_about" } else { "lng_edit_sign_messages_about" };
            signs = Some(note(t(about)).pt(px(10.)));
        }

        let mut lists: Vec<Stateful<Div>> = Vec::new();
        let admin = power != Power::default();
        if power.info {
            lists.push(open("lng_manage_peer_reactions", "menu_group_reactions", extra.reactions.word(), Page::Reactions));
        }
        if power.ban && !channel {
            let (on, all) = count_flags(&PERMISSIONS, &known.permissions);
            lists.push(open("lng_manage_peer_permissions", "menu_permissions", format!("{on}/{all}"), Page::Permissions));
        }
        if power.invite {
            let all = known.links.get(&self.me).map_or(0, |links| links.list.len());
            lists.push(open("lng_manage_peer_invite_links", "menu_links_profile", count(all), Page::Links));
        }
        let [admins, _, removed, members] = self.crew_counts(chat);
        if admin {
            let page = Page::Crew(Role::Admins);
            lists.push(open("lng_manage_peer_administrators", "menu_admin", count(admins), page));
            let key = if channel { "lng_manage_peer_subscribers" } else { "lng_manage_peer_members" };
            lists.push(open(key, "menu_groups", count(members), Page::Crew(Role::Members)));
        }
        if power.invite && found.requests > 0 {
            let key = if channel { "lng_manage_peer_requests_channel" } else { "lng_manage_peer_requests" };
            lists.push(open(key, "menu_invite", found.requests.to_string(), Page::Crew(Role::Asking)));
        }
        if power.ban && channel {
            let page = Page::Crew(Role::Removed);
            lists.push(open("lng_manage_peer_removed_users", "menu_removed_users", count(removed), page));
        }
        if large && admin {
            let label = t("lng_manage_peer_recent_actions");
            lists.push(page_row("journal", "menu_group_log", label, String::new(), scale).on_click(cx.listener(
                move |this, _, window, cx| this.ask_journal(chat, window, cx),
            )));
        }
        let stickers = (power.info && !channel && (extra.may_stickers || self.td.is_none())).then(|| {
            let row = open("lng_group_stickers", "menu_stickers", self.group_set_word(chat), Page::Stickers);
            div().child(gap()).child(row)
        });

        let photo = power.info.then(|| {
            let label = t("lng_attach_photo");
            page_row("photo", "menu_image", label, String::new(), scale)
                .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                    this.face_ask(Whose::group(chat), event.position(), cx)
                }))
        });
        let fields = power.info.then(|| {
            let fields = div().px(px(24.)).pb(px(12.));
            fields.child(field(&manage.first)).child(field(&manage.second))
        });
        let drop = power.owner.then(|| {
            let key = if channel { "lng_profile_delete_channel" } else { "lng_profile_delete_group" };
            div().child(gap()).child(danger("drop-chat", t(key)).on_click(cx.listener(move |this, _, window, cx| {
                this.ask(Dialog::Sure(Sure::DropChat { chat }), window, cx)
            })))
        });
        div()
            .children(fields)
            .children(photo)
            .when(!kinds.is_empty(), |el| el.child(gap()).children(kinds))
            .children(signs)
            .child(gap())
            .children(lists)
            .children(stickers)
            .children(drop)
    }
}
