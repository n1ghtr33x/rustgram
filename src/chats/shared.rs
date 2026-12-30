//! What a shared folder brings and takes away: the bar with its new chats,
//! and the choice of the chats to join, to leave or to share.
//! api_chat_filters.cpp, more_chats_bar.cpp, edit_filter_links.cpp

use crate::{
    chats::{rows::photo_of, secret::Ask},
    kit::{
        anim,
        boxes::{Dialog, label},
        emoji,
        icons::icon,
        lang::{t, tf, tn},
        theme::c,
    },
    settings::window::Page,
    telegram::model::{Chat, ChatKind},
    ui::{Rustgram, active_button},
};
use gpui::{Context, Div, FontWeight, MouseButton, Window, div, prelude::*, px};
use std::{
    collections::HashMap,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{ChatFolder, Chats},
    functions, types,
};

/// The chats of a box and whether they are chosen, or why they can not be
pub type Picked = Vec<(i64, Result<bool, &'static str>)>;

/// Which chats are chosen, and of which folder
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Pick {
    /// AddingChats: the new ones to join
    Join(i32),
    /// Removing: the folder goes away, and these are left with it
    Leave(i32),
    /// ShowLinkBox: the ones that a new link opens
    Link(i32),
}

#[derive(Default)]
pub struct Shared {
    /// The new chats of the folders, and when they were asked for
    new: HashMap<i32, (Instant, Vec<i64>)>,
    /// The chats of the open box, and whether they are taken. Those that can
    /// not be have the reason instead.
    picked: Picked,
    /// The folder that is asked about before it goes away
    leaving: i32,
    /// The link to a folder that is asked about
    pub change: Option<super::folder_links::Change>,
    /// The folders that go away as soon as the page with them is left, and
    /// the chats that are left with each: FilterRow::removed
    pub dropped: Vec<(i32, Vec<i64>)>,
}

/// chatlist_update_period, which Telegram has set to an hour
const PERIOD: Duration = Duration::from_secs(3600);

/// ErrorForSharing, for a chat that Telegram did not offer for a link
fn reason(chat: &Chat) -> &'static str {
    match chat.kind {
        ChatKind::Private if !chat.commands.is_empty() => t("lng_filters_link_bot_status"),
        ChatKind::Private => t("lng_filters_link_private_status"),
        _ => t("lng_filters_link_noadmin_status"),
    }
}

impl Rustgram {
    fn folder_name(&self, id: i32) -> String {
        self.folders.iter().find(|folder| folder.id == id).map(|folder| folder.name.clone()).unwrap_or_default()
    }

    /// loadMoreChatsList for the open folder. Called with every frame.
    pub fn shared_follow(&mut self, cx: &mut Context<Self>) {
        let folder = self.folder;
        let shared = &mut self.chat_list.shared;
        if folder <= 0 || shared.new.get(&folder).is_some_and(|(asked, _)| asked.elapsed() < PERIOD) {
            return;
        }
        let old = shared.new.remove(&folder).map(|(_, chats)| chats).unwrap_or_default();
        shared.new.insert(folder, (Instant::now(), old));
        let Some(client) = self.client() else {
            // The last folder of the example is a shared one.
            if self.folders.last().is_some_and(|last| last.id == folder) {
                let new = self.chats.iter().filter(|chat| {
                    chat.kind == ChatKind::Group && !chat.lists.is_empty() && !chat.lists.contains_key(&folder)
                });
                let new = new.map(|chat| chat.id).take(2).collect();
                self.chat_list.shared.new.insert(folder, (Instant::now(), new));
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            // A folder that is not shared answers with an error.
            let found = functions::get_chat_folder_new_chats(folder, client).await;
            let found = found.map_or(Vec::new(), |Chats::Chats(found)| found.chat_ids);
            let _ = this.update(cx, |this, cx| {
                this.chat_list.shared.new.insert(folder, (Instant::now(), found));
                cx.notify();
            });
        })
        .detach();
    }

    fn shared_new(&self) -> &[i64] {
        self.chat_list.shared.new.get(&self.folder).map_or(&[], |(_, chats)| chats)
    }

    /// MoreChatsBar
    pub fn shared_bar(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let (folder, count) = (self.folder, self.shared_new().len() as i64);
        if count == 0 {
            return None;
        }
        let line = |top: f32| div().absolute().left(px(12.)).right(px(48.)).top(px(top)).truncate();
        let close = div()
            .id("shared-close")
            .absolute()
            .right_0()
            .top_0()
            .size(px(48.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
            .child(icon("simple_close", c("boxTitleCloseFg"), scale))
            .on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.shared_answer(folder, Vec::new(), cx);
            }));
        let bar = div()
            .id("shared-bar")
            .relative()
            .h(px(48.)) // moreChatsBarHeight
            .cursor_pointer()
            .child(
                line(4.)
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowActiveTextFg"))
                    .child(tn("lng_filters_bar_you_can", count, &[])),
            )
            .child(line(24.).text_color(c("windowSubTextFg")).child(tn("lng_filters_bar_view", count, &[])))
            .child(close)
            .on_click(cx.listener(move |this, _, window, cx| {
                let new = this.shared_new().iter().map(|id| (*id, Ok(true))).collect();
                this.shared_ask(Pick::Join(folder), new, window, cx);
            }));
        let base = div().flex_none().w_full().bg(c("historyComposeAreaBg"));
        Some(base.border_b_1().border_color(c("shadowFg")).child(bar))
    }

    /// Joins these of the new chats. Without any the bar only goes away.
    fn shared_answer(&mut self, folder: i32, join: Vec<i64>, cx: &mut Context<Self>) {
        self.chat_list.shared.new.insert(folder, (Instant::now(), Vec::new()));
        cx.notify();
        let Some(client) = self.client() else {
            return self.put_in_folder(join, folder, true, cx);
        };
        let request = functions::process_chat_folder_new_chats(folder, join, client);
        self.attempt(t("own_join_failed"), cx, request);
    }

    fn shared_ask(
        &mut self,
        pick: Pick,
        chats: Picked,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.chat_list.shared.picked = chats;
        self.ask(Dialog::Secret(Ask::Shared(pick)), window, cx);
    }

    /// Asks before a folder goes away, with a choice of the chats to leave
    /// when it came by a link.
    pub fn folder_drop_ask(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let shared = self.folders.last().is_some_and(|last| last.id == id);
            let left = self.chats.iter().filter(|chat| shared && chat.lists.contains_key(&id));
            let left: Vec<_> = left.map(|chat| (chat.id, Ok(true))).collect();
            return self.folder_drop_asked(id, left, window, cx);
        };
        self.chat_list.shared.leaving = id;
        cx.spawn_in(window, async move |this, cx| {
            // ExtractSuggestRemoving: all that can be left, and Telegram says
            // which of them came with the folder.
            let mut inside = Vec::new();
            let mut came = Vec::new();
            if let Ok(ChatFolder::ChatFolder(folder)) = functions::get_chat_folder(id, client).await
                && folder.is_shareable
                && let Ok(Chats::Chats(found)) = functions::get_chat_folder_chats_to_leave(id, client).await
            {
                inside = [folder.pinned_chat_ids, folder.included_chat_ids].concat();
                came = found.chat_ids;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // Another folder was asked about meanwhile.
                if std::mem::take(&mut this.chat_list.shared.leaving) != id {
                    return;
                }
                let public = |id: &i64| this.chat(*id).is_some_and(|chat| chat.kind != ChatKind::Private);
                let mut left: Vec<_> = inside.into_iter().filter(public).map(|id| (id, Ok(came.contains(&id)))).collect();
                left.sort_by_key(|(_, came)| *came != Ok(true));
                this.folder_drop_asked(id, left, window, cx)
            });
        })
        .detach();
    }

    /// RemoveComplexChatFilter: links to the folder stop working with it, and
    /// that is asked about before the chats.
    fn folder_drop_asked(&mut self, id: i32, left: Picked, window: &mut Window, cx: &mut Context<Self>) {
        let links = self.folders.iter().any(|folder| folder.id == id && folder.links);
        // There it can be taken back, so nothing is asked.
        if self.folders_shown() && !links && left.is_empty() {
            return self.drop_folder(id, Vec::new(), cx);
        }
        match links || left.is_empty() {
            true => self.ask(Dialog::DeleteFolder { id, left }, window, cx),
            false => self.shared_ask(Pick::Leave(id), left, window, cx),
        }
    }

    /// Whether the page with all folders is open
    pub fn folders_shown(&self) -> bool {
        self.settings.as_ref().is_some_and(|settings| settings.page() == Page::Folders)
    }

    /// The page saves what was changed when it is left. Called with every frame.
    pub fn folders_let_go(&mut self, cx: &mut Context<Self>) {
        if !self.folders_shown() {
            self.folders_drop(cx);
        }
    }

    /// The same when another account takes its place with the page open
    pub fn folders_drop(&mut self, cx: &mut Context<Self>) {
        for (id, leave) in std::mem::take(&mut self.chat_list.shared.dropped) {
            self.drop_folder_now(id, leave, cx);
        }
    }

    /// The same when the program ends
    pub fn folders_at_exit(&mut self) -> impl Future<Output = ()> + use<> {
        let (dropped, client) = (std::mem::take(&mut self.chat_list.shared.dropped), self.client());
        async move {
            let Some(client) = client else { return };
            for (id, leave) in dropped {
                let _ = functions::delete_chat_folder(id, leave, client).await;
            }
        }
    }

    /// The question about the folder itself is answered.
    pub fn folder_drop_agreed(&mut self, id: i32, left: Picked, window: &mut Window, cx: &mut Context<Self>) {
        match left.is_empty() {
            true => self.drop_folder(id, Vec::new(), cx),
            false => self.shared_ask(Pick::Leave(id), left, window, cx),
        }
    }

    /// The chats of a folder for a new link, with why some can not be in it
    pub fn folder_link_ask(&mut self, folder: i32, window: &mut Window, cx: &mut Context<Self>) {
        let client = self.client();
        cx.spawn_in(window, async move |this, cx| {
            let found = match client {
                Some(client) => functions::get_chats_for_chat_folder_invite_link(folder, client).await,
                None => Err(types::Error { code: 0, message: String::new() }),
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let may = |chat: &Chat| match (&found, client) {
                    (Ok(Chats::Chats(found)), _) => found.chat_ids.contains(&chat.id),
                    (Err(_), Some(_)) => false,
                    (Err(_), None) => chat.kind != ChatKind::Private && chat.manages,
                };
                let inside = this.chats_in(folder, "").into_iter();
                let mut chats: Vec<_> =
                    inside.map(|chat| (chat.id, if may(chat) { Ok(true) } else { Err(reason(chat)) })).collect();
                chats.sort_by_key(|(_, may)| may.is_err());
                if let (Err(error), Some(_)) = (&found, client) {
                    this.notify_user(error.message.clone(), cx);
                }
                this.shared_ask(Pick::Link(folder), chats, window, cx);
            });
        })
        .detach();
    }

    /// The title and what is under it. The words of the button are long, so
    /// it takes a whole line, as FilterLinkProcessButton does.
    pub fn shared_box(&self, pick: Pick, cx: &mut Context<Self>) -> (&'static str, Div) {
        let picked = &self.chat_list.shared.picked;
        let chosen = picked.iter().filter(|(_, on)| *on == Ok(true)).count();
        let free = picked.iter().filter(|(_, on)| on.is_ok()).count();
        let all = picked.len() as i64;
        let one = chosen == 1;
        let (title, about, head, foot, button) = match pick {
            Pick::Join(folder) => (
                t("lng_filters_by_link_more"),
                tf("lng_filters_by_link_more_sure", &[("folder", &self.folder_name(folder))]),
                tn("lng_filters_by_link_join", all, &[]),
                t("lng_filters_by_link_about"),
                match chosen {
                    0 => t("lng_filters_by_link_join_no"),
                    _ if one => t("lng_filters_by_link_and_join_button#one"),
                    _ => t("lng_filters_by_link_and_join_button#other"),
                },
            ),
            Pick::Leave(folder) => (
                t("lng_filters_by_link_remove"),
                tf("lng_filters_by_link_remove_sure", &[("folder", &self.folder_name(folder))]),
                tn("lng_filters_by_link_quit", all, &[]),
                t("lng_filters_by_link_about_quit"),
                match chosen {
                    0 => t("lng_filters_by_link_remove_button"),
                    _ if one => t("lng_filters_by_link_and_quit_button#one"),
                    _ => t("lng_filters_by_link_and_quit_button#other"),
                },
            ),
            Pick::Link(folder) if free > 0 => (
                t("lng_filters_link_title"),
                tf("lng_filters_link_share_about", &[("folder", &self.folder_name(folder))]),
                match chosen {
                    0 => t("lng_filters_link_chats_none").into(),
                    _ => tn("lng_filters_link_chats", chosen as i64, &[]),
                },
                t("lng_filters_link_chats_about"),
                if chosen > 0 { t("lng_filters_link_create") } else { "" },
            ),
            Pick::Link(_) => (
                t("lng_filters_link_title"),
                t("lng_filters_link_no_about").into(),
                t("lng_filters_link_chats_no").into(),
                t("lng_filters_link_chats_no_about"),
                "",
            ),
        };
        let rows = picked.iter().enumerate().map(|(at, (id, state))| {
            let chat = self.chat(*id);
            let status = match state {
                Err(reason) => reason.to_string(),
                Ok(_) => chat.map(|chat| chat.status.clone()).unwrap_or_default(),
            };
            let on = *state == Ok(true);
            div()
                .id(("shared-chat", at))
                .relative()
                .flex()
                .items_center()
                .gap(px(12.))
                .px(px(24.))
                .py(px(6.))
                .map(|el| match state {
                    Err(_) => el.opacity(0.6),
                    Ok(_) => el
                        .cursor_pointer()
                        .hover(|s| s.bg(c("windowBgOver")))
                        .child(anim::ripple_of("ripple", anim::Shape::Rect, "windowBgRipple"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some((_, Ok(on))) = this.chat_list.shared.picked.get_mut(at) {
                                *on = !*on;
                            }
                            cx.notify();
                        })),
                })
                .children(chat.map(|chat| photo_of(chat, self.me, 36., self.chat_list.scale)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .truncate()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child(emoji::text(&self.chat_name(*id))),
                        )
                        .child(div().truncate().text_color(c("windowSubTextFg")).child(status)),
                )
                .when(on, |el| el.child(icon("history_sent", c("windowActiveTextFg"), self.chat_list.scale)))
        });
        let rows: Vec<_> = rows.collect();
        let every = chosen == free;
        let words = if every { t("lng_filters_by_link_deselect") } else { t("lng_filters_by_link_select") };
        let all = div()
            .id("shared-all")
            .flex_none()
            .cursor_pointer()
            .text_color(c("windowActiveTextFg"))
            .hover(|s| s.underline())
            .child(words)
            .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
            .on_click(cx.listener(move |this, _, _, cx| {
                for on in this.chat_list.shared.picked.iter_mut().filter_map(|(_, on)| on.as_mut().ok()) {
                    *on = !every;
                }
                cx.notify();
            }));
        // AddFilterSubtitleWithToggles
        let head = div()
            .mt(px(14.))
            .flex()
            .gap(px(12.))
            .child(div().flex_1().font_weight(FontWeight::SEMIBOLD).text_color(c("windowActiveTextFg")).child(head))
            .when(free > 1, |el| el.child(all));
        let go = active_button("shared-go", button).mt(px(16.)).on_click(cx.listener(move |this, _, window, cx| {
            this.close_dialog(window, cx);
            this.shared_agreed(pick, window, cx);
        }));
        let body = div().child(label(&about)).child(head).child(
            crate::kit::scroll::scrolled(
                "shared-chats-scroll",
                div()
                    .id("shared-chats")
                    .mt(px(8.))
                    .mx(px(-24.))
                    .max_h(px(320.))
                    .overflow_y_scroll()
                    .children(rows),
                |bar| bar.solid().edges(),
            ),
        );
        let foot = div().mt(px(8.)).text_color(c("windowSubTextFg")).child(foot);
        (title, body.child(foot).when(!button.is_empty(), |el| el.child(go)))
    }

    pub fn shared_agreed(&mut self, pick: Pick, window: &mut Window, cx: &mut Context<Self>) {
        let picked = self.chat_list.shared.picked.iter();
        let chosen: Vec<i64> = picked.filter(|(_, on)| *on == Ok(true)).map(|(id, _)| *id).collect();
        match pick {
            Pick::Join(folder) => self.shared_answer(folder, chosen, cx),
            Pick::Leave(folder) => self.drop_folder(folder, chosen, cx),
            Pick::Link(folder) if !chosen.is_empty() => {
                self.ask_folder_links(folder, window, cx);
                self.new_folder_link(folder, chosen, cx);
            }
            Pick::Link(_) => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chats_that_can_not_be_shared_say_why() {
        let chat = |kind| Chat::new(5, kind, "a");
        assert_eq!(reason(&chat(ChatKind::Private)), t("lng_filters_link_private_status"));
        assert_eq!(reason(&chat(ChatKind::Group)), t("lng_filters_link_noadmin_status"));
    }
}
