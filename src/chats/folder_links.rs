//! Links that share a folder of chats: making them and following them.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    telegram::model::plural,
    settings::window::toggle_named,
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, Window, div, prelude::*, px};
use tdlib_rs::{
    enums::{ChatFolderInviteLinkInfo, ChatFolderInviteLinks},
    functions, types,
};

/// The links of one of the user's folders
#[derive(Clone)]
pub struct Links {
    folder: i32,
    /// With how many chats each has. Nothing until Telegram has answered
    links: Option<Vec<(String, usize)>>,
    busy: bool,
}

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
    format!("{count} {}", plural(count as i32, ["чат", "чата", "чатов"]))
}

impl Rustgram {
    fn folder_links(&mut self, folder: i32) -> Option<&mut Links> {
        match &mut self.dialog {
            Some(Dialog::FolderLinks(links)) if links.folder == folder => Some(links),
            _ => None,
        }
    }

    fn link_failed(&mut self, error: types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        let text = match error.message.as_str() {
            "CHATLISTS_TOO_MUCH" => "Слишком много папок со ссылками".to_string(),
            "INVITES_TOO_MUCH" => "У этой папки уже слишком много ссылок".into(),
            "FILTER_INCLUDE_TOO_MUCH" => "В папке слишком много чатов".into(),
            "INVITE_SLUG_EXPIRED" => "Ссылка больше не действует".into(),
            message => format!("Не получилось: {message}"),
        };
        self.notify_user(text, cx);
    }

    pub fn ask_folder_links(&mut self, folder: i32, window: &mut Window, cx: &mut Context<Self>) {
        let mut links = Links { folder, links: None, busy: false };
        if self.td.is_none() {
            links.links = Some(vec![("https://t.me/addlist/primer".into(), 2)]);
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
                    links.links = Some(
                        found.into_iter().map(|one| (one.invite_link, one.chat_ids.len())).collect(),
                    );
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
                all.push((format!("https://t.me/addlist/primer{}", all.len() + 1), chosen.len()));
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

    fn drop_folder_link(&mut self, folder: i32, link: String, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        if let Some(all) = self.folder_links(folder).and_then(|links| links.links.as_mut()) {
            all.retain(|(other, _)| *other != link);
        }
        cx.notify();
        let Some(client) = client else { return };
        cx.spawn(async move |this, cx| {
            let done = functions::delete_chat_folder_invite_link(folder, link, client).await;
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
        let note = "По ссылке любой увидит чаты папки и сможет вступить в них сразу во все. \
                    Личные чаты в ссылку не попадают.";
        let body = div().child(div().text_color(dim).child(note));
        let Some(all) = &links.links else {
            return (body.child(div().mt(px(12.)).child("Загрузка...")), "");
        };
        let folder = links.folder;
        let rows: Vec<_> = all
            .iter()
            .enumerate()
            .map(|(at, (link, count))| {
                let (copied, shown, dropped) = (link.clone(), link.clone(), link.clone());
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
                            .child(div().truncate().child(link.replace("https://", "")))
                            .child(div().text_color(dim).child(chats(*count))),
                    )
                    .child(
                        div()
                            .id(("folder-link-qr", at))
                            .flex_none()
                            .p(px(4.))
                            .rounded(px(4.))
                            .hover(|s| s.bg(c("windowBgRipple")))
                            .child(icon("menu_qr_code", c("menuIconFg"), self.chat_list.scale))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.ask(Dialog::Qr(shown.clone()), window, cx);
                            })),
                    )
                    .child(
                        div()
                            .id(("folder-link-drop", at))
                            .flex_none()
                            .text_color(c("attentionButtonFg"))
                            .child("Удалить")
                            .on_click(cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                this.drop_folder_link(folder, dropped.clone(), cx);
                            })),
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
        (body.when(!links.busy, |el| el.child(new)).child(list), "")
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
                Ok(()) => this.notify_user(format!("Папка «{}» добавлена", invite.name), cx),
                Err(error) => this.link_failed(error, cx),
            });
        })
        .detach();
    }

    pub fn folder_invite_box(&self, invite: &Invite, cx: &mut Context<Self>) -> (Div, &'static str) {
        let chosen = invite.missing.iter().filter(|(_, on)| *on).count();
        let (text, action) = if invite.missing.is_empty() && invite.added {
            (format!("Папка «{}» у вас уже есть, все её чаты тоже.", invite.name), "")
        } else if invite.missing.is_empty() {
            let text = format!("В папке «{}» {}, все они у вас есть.", invite.name, chats(invite.present));
            (text, "Добавить папку")
        } else {
            let text = format!("Папка «{}». Выберите, в какие чаты вступить.", invite.name);
            (text, if chosen > 0 { "Добавить" } else { "" })
        };
        let rows: Vec<_> = invite
            .missing
            .iter()
            .enumerate()
            .map(|(at, &(id, on))| {
                let name = match self.chat_name(id) {
                    name if name.is_empty() => "Чат".to_string(),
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
