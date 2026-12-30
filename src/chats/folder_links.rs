//! Links that share a folder of chats: making them and following them.

use crate::kit::lang::{say, tn, word};
use crate::{
    chats::secret::Ask,
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::input::TextInput,
    kit::lang::t,
    settings::window::{Glyph, toggle_named},
    telegram::written::Written,
    kit::theme::c,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{AnyElement, Context, Div, Entity, Focusable, MouseButton, Pixels, Point, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{ChatFolderInviteLinkInfo, ChatFolderInviteLinks},
    functions, types,
};

/// The links of one of the user's folders
#[derive(Clone)]
pub struct Links {
    folder: i32,
    /// Nothing until Telegram has answered
    links: Option<Vec<types::ChatFolderInviteLink>>,
    busy: bool,
    /// The link whose menu is open, and where
    menu: Option<(String, Point<Pixels>)>,
}

/// A link that is asked about: its new name, or whether it goes away
pub struct Change {
    links: Links,
    link: String,
    name: Option<Entity<TextInput>>,
}

/// kMaxLinkTitleLength
const LONGEST: usize = 32;

/// Somebody else's folder
#[derive(Clone)]
pub struct Invite {
    link: String,
    name: String,
    /// Chats the user is not in, and which of them to join
    missing: Vec<(i64, bool)>,
    /// How many chats of it the user has
    present: usize,
    /// Whether the user has the folder already
    added: bool,
}

fn chats(count: usize) -> String {
    format!("{count} {}", word(count as i32, "own_word_chats"))
}

/// A link of the example
fn made_up(number: usize, chat_ids: Vec<i64>) -> types::ChatFolderInviteLink {
    let invite_link = format!("https://t.me/addlist/primer{number}");
    types::ChatFolderInviteLink { invite_link, name: String::new(), chat_ids }
}

impl Rustgram {
    fn folder_links(&mut self, folder: i32) -> Option<&mut Links> {
        self.open_box(|dialog| match dialog {
            Dialog::FolderLinks(links) if links.folder == folder => Some(links),
            _ => None,
        })
    }

    fn link_failed(&mut self, error: types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        let text = match error.message.as_str() {
            "CHATLISTS_TOO_MUCH" => t("own_too_many_folders_with").to_string(),
            "INVITES_TOO_MUCH" => t("own_this_folder_already_has").into(),
            "FILTER_INCLUDE_TOO_MUCH" => t("own_there_are_too_many").into(),
            "INVITE_SLUG_EXPIRED" => t("own_the_link_no_longer").into(),
            message => say("own_it_did_not_work", &[("message", &message)]),
        };
        self.notify_user(text, cx);
    }

    pub fn ask_folder_links(&mut self, folder: i32, window: &mut Window, cx: &mut Context<Self>) {
        let mut links = Links { folder, links: None, busy: false, menu: None };
        if self.td.is_none() {
            links.links = Some(vec![made_up(1, vec![1, 2])]);
        }
        self.ask(Dialog::FolderLinks(links), window, cx);
        self.load_folder_links(folder, cx);
    }

    fn load_folder_links(&mut self, folder: i32, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let found = functions::get_chat_folder_invite_links(folder, client).await;
            let _ = this.update(cx, |this, cx| {
                let found = match found {
                    Ok(ChatFolderInviteLinks::ChatFolderInviteLinks(found)) => found.invite_links,
                    Err(error) => {
                        this.link_failed(error, cx);
                        Vec::new()
                    }
                };
                if let Some(links) = this.folder_links(folder) {
                    links.busy = false;
                    links.links = Some(found);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Makes a link with these chats of the folder. The box with its links is open.
    pub fn new_folder_link(&mut self, folder: i32, chosen: Vec<i64>, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        let Some(links) = self.folder_links(folder) else { return };
        let Some(client) = client else {
            if let Some(all) = &mut links.links {
                all.push(made_up(all.len() + 1, chosen));
            }
            cx.notify();
            return;
        };
        links.busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let made = functions::create_chat_folder_invite_link(folder, String::new(), chosen, client).await;
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = made {
                    this.link_failed(error, cx);
                }
                this.load_folder_links(folder, cx);
            });
        })
        .detach();
    }

    /// ChatFilterLinkBox, or DeleteLinkBox without a name
    fn folder_link_change(&mut self, folder: i32, link: String, named: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(links) = self.folder_links(folder).cloned() else { return };
        let old = links.links.iter().flatten().find(|one| one.invite_link == link).map(|one| one.name.clone());
        let old = old.unwrap_or_default();
        let name = named.then(|| self.box_field(t("lng_group_invite_label_header"), &old, window, cx));
        let field = name.as_ref().map(|name| name.focus_handle(cx));
        self.chat_list.shared.change = Some(Change { links, link, name });
        self.ask(Dialog::Secret(Ask::FolderLink { named }), window, cx);
        if let Some(field) = field {
            window.focus(&field, cx);
        }
    }

    /// The title of the box, what is in it, its button and the colour of that
    pub fn folder_link_box(&self) -> (&'static str, Div, &'static str, &'static str) {
        match self.chat_list.shared.change.as_ref().and_then(|change| change.name.clone()) {
            Some(name) => {
                let line = div().pb(px(6.)).border_b_2().border_color(c("activeLineFg")).child(name);
                (t("lng_group_invite_edit_title"), div().child(line), t("lng_settings_save"), "lightButtonFg")
            }
            None => {
                let words = crate::kit::boxes::label(t("lng_filters_link_delete_sure"));
                ("", words, t("lng_box_delete"), "attentionButtonFg")
            }
        }
    }

    pub fn folder_link_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Change { mut links, link, name }) = self.chat_list.shared.change.take() else { return };
        let name = name.map(|name| name.read(cx).text().trim().chars().take(LONGEST).collect::<String>());
        let folder = links.folder;
        let mut chats = Vec::new();
        if let Some(all) = &mut links.links {
            match &name {
                Some(name) => {
                    for one in all.iter_mut().filter(|one| one.invite_link == link) {
                        one.name = name.clone();
                        chats = one.chat_ids.clone();
                    }
                }
                None => all.retain(|one| one.invite_link != link),
            }
        }
        // The answer has closed the list too.
        self.ask(Dialog::FolderLinks(links), window, cx);
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let done = match name {
                Some(name) => {
                    functions::edit_chat_folder_invite_link(folder, link, name, chats, client).await.map(drop)
                }
                None => functions::delete_chat_folder_invite_link(folder, link, client).await,
            };
            let _ = this.update(cx, |this, cx| {
                if let Err(error) = done {
                    this.link_failed(error, cx);
                }
                this.load_folder_links(folder, cx);
            });
        })
        .detach();
    }

    pub fn folder_links_box(&self, links: &Links, cx: &mut Context<Self>) -> (Div, &'static str) {
        let dim = c("windowSubTextFg");
        let note = t("own_by_the_link_anyone");
        let body = div().child(div().text_color(dim).child(note));
        let Some(all) = &links.links else {
            return (body.child(div().mt(px(12.)).child(t("lng_community_chat_loading"))), "");
        };
        let folder = links.folder;
        let rows: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(at, one)| {
                let link = &one.invite_link;
                let (copied, dots, pressed) = (link.clone(), link.clone(), link.clone());
                // LinkRow::generateName
                let name = if one.name.is_empty() { link.replace("https://", "") } else { one.name.clone() };
                div()
                    .id(("folder-link", at))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .px(px(24.))
                    .py(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgOver")))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(emoji::text(&name)))
                            .child(
                                div()
                                    .text_color(dim)
                                    .child(tn("lng_filters_chats_count", one.chat_ids.len() as i64, &[])),
                            ),
                    )
                    .child(
                        div()
                            .id(("folder-link-dots", at))
                            .flex_none()
                            .w(px(36.))
                            .h(px(40.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(Glyph("info_edit_dotsmini", "dialogsMenuIconFg", 1.))
                            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                                cx.stop_propagation();
                                this.folder_link_menu(folder, dots.clone(), event.position(), cx);
                            })),
                    )
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.folder_link_menu(folder, pressed.clone(), event.position, cx)
                        }),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.copy_text(copied.clone(), cx)))
            })
            .collect();
        let list = crate::kit::scroll::scrolled(
            "folder-links-scroll",
            div()
                .id("folder-links")
                .mt(px(10.))
                .mx(px(-24.))
                .max_h(px(280.))
                .overflow_y_scroll()
                .children(rows),
            |bar| bar.solid().edges(),
        );
        let new = div()
            .id("folder-link-new")
            .mt(px(10.))
            .mx(px(-24.))
            .px(px(24.))
            .py(px(10.))
            .flex()
            .gap(px(12.))
            .cursor_pointer()
            .text_color(c("lightButtonFg"))
            .hover(|s| s.bg(c("lightButtonBgOver")))
            .child(icon("menu_add", c("lightButtonFg"), self.chat_list.scale))
            .child(t("lng_filters_link_create"))
            .on_click(cx.listener(move |this, _, window, cx| this.folder_link_ask(folder, window, cx)));
        let menu = self.folder_link_acts(links, cx);
        (body.when(!links.busy, |el| el.child(new)).child(list).children(menu), "")
    }

    fn folder_link_menu(&mut self, folder: i32, link: String, at: Point<Pixels>, cx: &mut Context<Self>) {
        if let Some(links) = self.folder_links(folder) {
            links.menu = Some((link, at));
        }
        cx.notify();
    }

    /// LinksController::createRowContextMenu
    fn folder_link_acts(&self, links: &Links, cx: &mut Context<Self>) -> Option<AnyElement> {
        type Press = fn(&mut Rustgram, i32, String, &mut Window, &mut Context<Rustgram>);
        let acts: [(_, _, _, Press); 5] = [
            ("copy", "menu_copy", "lng_group_invite_context_copy", |this, _, link, _, cx| this.copy_text(link, cx)),
            ("share", "menu_share", "lng_group_invite_context_share", |this, _, link, window, cx| {
                this.ask(Dialog::SendText(Written::new(link, &[])), window, cx)
            }),
            ("qr", "menu_qr_code", "lng_group_invite_context_qr", |this, _, link, window, cx| {
                this.ask(Dialog::Qr(link), window, cx)
            }),
            ("name", "menu_edit", "lng_filters_link_name_it", |this, folder, link, window, cx| {
                this.folder_link_change(folder, link, true, window, cx)
            }),
            ("drop", "menu_delete", "lng_group_invite_context_delete", |this, folder, link, window, cx| {
                this.folder_link_change(folder, link, false, window, cx)
            }),
        ];
        let (folder, (link, at)) = (links.folder, links.menu.clone()?);
        let items = acts.map(|(id, icon, label, press)| {
            let link = link.clone();
            menu_item(id, icon, t(label), self.chat_list.scale).on_click(cx.listener(move |this, _, window, cx| {
                if let Some(links) = this.folder_links(folder) {
                    links.menu = None;
                }
                press(this, folder, link.clone(), window, cx);
                cx.notify();
            }))
        });
        let close = cx.listener(move |this, _, _, cx| {
            if let Some(links) = this.folder_links(folder) {
                links.menu = None;
            }
            cx.notify();
        });
        Some(popup(at, items.into(), close))
    }

    /// Shows what is behind a link before anything is joined.
    pub fn follow_folder_link(&mut self, link: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::check_chat_folder_invite_link(link.clone(), client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(ChatFolderInviteLinkInfo::ChatFolderInviteLinkInfo(found)) => {
                    let invite = Invite {
                        link,
                        name: found.chat_folder_info.name.text.text,
                        missing: found.missing_chat_ids.into_iter().map(|id| (id, true)).collect(),
                        present: found.added_chat_ids.len(),
                        added: found.chat_folder_info.id != 0,
                    };
                    this.ask(Dialog::FolderInvite(invite), window, cx);
                }
                Err(error) => this.link_failed(error, cx),
            });
        })
        .detach();
    }

    pub fn accept_folder(&mut self, invite: Invite, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        let join = invite.missing.iter().filter(|(_, on)| *on).map(|(id, _)| *id).collect();
        cx.spawn(async move |this, cx| {
            let done = functions::add_chat_folder_by_invite_link(invite.link, join, client).await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.notify_user(say("own_the_folder_is_added", &[("value", &invite.name)]), cx),
                Err(error) => this.link_failed(error, cx),
            });
        })
        .detach();
    }

    pub fn folder_invite_box(&self, invite: &Invite, cx: &mut Context<Self>) -> (Div, &'static str) {
        let chosen = invite.missing.iter().filter(|(_, on)| *on).count();
        let (text, action) = if invite.missing.is_empty() && invite.added {
            (say("own_you_already_have_the", &[("value", &invite.name)]), "")
        } else if invite.missing.is_empty() {
            let text = say("own_the_folder_has_and", &[("value", &invite.name), ("value2", &chats(invite.present))]);
            (text, t("lng_filters_by_link_title"))
        } else {
            let text = say("own_the_folder_choose_which", &[("value", &invite.name)]);
            (text, if chosen > 0 { t("lng_chatbots_add") } else { "" })
        };
        let rows: Vec<_> = invite
            .missing
            .iter()
            .enumerate()
            .map(|(at, &(id, on))| {
                let name = match self.chat_name(id) {
                    name if name.is_empty() => t("own_chat").to_string(),
                    name => name,
                };
                toggle_named(format!("join-{at}"), name, on).on_click(cx.listener(
                    move |this, _, _, cx| {
                        if let Some(Dialog::FolderInvite(invite)) = &mut this.dialog {
                            invite.missing[at].1 = !on;
                        }
                        cx.notify();
                    },
                ))
            })
            .collect();
        let list = crate::kit::scroll::scrolled(
            "folder-chats-scroll",
            div()
                .id("folder-chats")
                .mt(px(10.))
                .mx(px(-24.))
                .max_h(px(320.))
                .overflow_y_scroll()
                .children(rows),
            |bar| bar.solid().edges(),
        );
        (div().child(emoji::text(&text)).child(list), action)
    }
}
