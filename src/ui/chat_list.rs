//! The folders and the list of chats on the left.

use super::*;
use crate::{
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    telegram::model::{
        self, ALL, ARCHIVE, Chat, ChatKind, Folder, Message,
    },
    kit::theme::c,
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton,
    SharedString, Stateful, div, px,
};
use std::time::{Duration, Instant};

impl Rustgram {
    /// The chats of the open folder, or everything that is searched for.
    pub fn visible_chats(&self, cx: &Context<Self>) -> Vec<&Chat> {
        let query = self.search.read(cx).text().trim().to_lowercase();
        let order = |chat: &Chat| {
            if query.is_empty() {
                chat.lists.get(&self.folder).map(|(order, _)| *order)
            } else {
                let found = chat.title.to_lowercase().contains(&query);
                chat.lists.values().map(|(order, _)| *order).max().filter(|_| found)
            }
        };
        let mut chats: Vec<(i64, &Chat)> =
            self.chats.iter().filter_map(|chat| Some((order(chat)?, chat))).collect();
        chats.sort_by_key(|(order, chat)| std::cmp::Reverse((*order, chat.id)));
        chats.into_iter().map(|(_, chat)| chat).collect()
    }

    /// Unread chats of a folder, and whether all of them are muted.
    pub fn unread_in(&self, folder: i32) -> (usize, bool) {
        let unread = || {
            self.chats.iter().filter(move |c| c.is_unread() && c.lists.contains_key(&folder))
        };
        (unread().count(), unread().all(|chat| chat.muted))
    }

    pub fn folder_button(&self, folder: &Folder, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = folder.id;
        // The archive belongs to the usual list.
        let active = self.folder == id || (self.folder == ARCHIVE && id == ALL);
        let (fg, icon_fg, bg) = if active {
            (c("sideBarTextFgActive"), c("sideBarIconFgActive"), c("sideBarBgActive"))
        } else {
            (c("sideBarTextFg"), c("sideBarIconFg"), c("sideBarBg"))
        };
        let (unread, muted) = self.unread_in(id);
        div()
            .id(("folder", id as u64))
            .relative()
            .flex_none()
            .w_full()
            .h(px(62.)) // windowFiltersButton.minHeight
            .bg(bg)
            .cursor_pointer()
            .child(crate::kit::anim::ripple("ripple", None))
            .child(icon(folder.icon, icon_fg, scale).absolute().left(px(18.)).top(px(6.)))
            .child(
                div()
                    .absolute()
                    .top(px(40.)) // textTop
                    .left(px(4.))
                    .right(px(4.))
                    .flex()
                    .justify_center()
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child(div().min_w_0().truncate().child(emoji::text(&folder.name))),
            )
            .when(unread > 0, |el| {
                let text = unread.to_string();
                let width = (8. + 7. * text.len() as f32).max(17.);
                let badge_bg = if muted { "sideBarBadgeBgMuted" } else { "sideBarBadgeBg" };
                el.child(
                    div()
                        .absolute()
                        .top(px(5.))
                        .left(px((39f32).min(FOLDERS - width - 10.) - 2.))
                        .p(px(2.)) // badgeStroke
                        .rounded(px(10.5))
                        .bg(bg)
                        .child(badge(text, c(badge_bg), c("sideBarBadgeFg"), 17.).w(px(width))),
                )
            })
            .on_click(cx.listener(move |this, _, _, cx| {
                this.folder = id;
                this.forums.open = None;
                cx.notify();
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    this.open_folder_menu(id, event.position, cx)
                }),
            )
    }

    pub fn folders(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let buttons: Vec<_> =
            self.folders.iter().map(|folder| self.folder_button(folder, scale, cx)).collect();
        let new = div()
            .id("new-folder")
            .relative()
            .flex_none()
            .w_full()
            .h(px(62.))
            .cursor_pointer()
            .child(crate::kit::anim::ripple("ripple", None))
            .child(
                icon("folders_folders_edit", c("sideBarIconFg"), scale)
                    .absolute()
                    .left(px(18.))
                    .top(px(6.)),
            )
            .child(
                div()
                    .absolute()
                    .top(px(40.))
                    .left_0()
                    .right_0()
                    .flex()
                    .justify_center()
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("sideBarTextFg"))
                    .child("Создать"),
            )
            .on_click(cx.listener(|this, _, window, cx| this.new_folder(None, window, cx)));
        div()
            .flex_none()
            .w(px(FOLDERS))
            .h_full()
            .flex()
            .flex_col()
            .bg(c("sideBarBg"))
            .child(
                div()
                    .id("main-menu")
                    .flex_none()
                    .h(px(54.)) // windowFiltersMainMenu.minHeight
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .child(icon("dialogs_dialogs_menu", c("sideBarIconFg"), scale))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.drawer = true;
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .id("folders")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .children(buttons)
                    .child(new),
            )
            .child(
                div()
                    .id("open-settings")
                    .relative()
                    .flex_none()
                    .h(px(62.))
                    .pt(px(8.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .cursor_pointer()
                    .child(crate::kit::anim::ripple("ripple", None))
                    .child(icon("menu_settings", c("sideBarIconFg"), scale))
                    .child(
                        div()
                            .text_size(px(11.))
                            .line_height(px(15.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("sideBarTextFg"))
                            .child(t("lng_menu_settings")),
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
            )
    }

    /// The folders above the chats in a narrow window: chatsFiltersTabs.
    pub fn folder_tabs(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let tabs: Vec<_> = self
            .folders
            .iter()
            .map(|folder| {
                let id = folder.id;
                let active = self.folder == id || (self.folder == ARCHIVE && id == ALL);
                let (unread, muted) = self.unread_in(id);
                let fg = if active { "lightButtonFg" } else { "windowSubTextFg" };
                let bg = if muted { "dialogsUnreadBgMuted" } else { "dialogsUnreadBg" };
                let name = if id == ALL { "Все" } else { &folder.name };
                div()
                    .id(("tab", id as u64))
                    .relative()
                    .flex_none()
                    .h(px(33.))
                    .px(px(9.))
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c(fg))
                    .child(crate::kit::anim::ripple("ripple", None))
                    .child(emoji::text(name))
                    .when(unread > 0, |el| {
                        let count = unread.to_string();
                        el.child(badge(count, c(bg), c("dialogsUnreadFg"), 19.).px(px(6.)))
                    })
                    .when(active, |el| {
                        el.child(
                            div()
                                .absolute()
                                .left(px(6.))
                                .right(px(6.))
                                .bottom_0()
                                .h(px(3.))
                                .rounded_t(px(2.))
                                .bg(c("lightButtonFg")),
                        )
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.folder = id;
                        this.forums.open = None;
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.open_folder_menu(id, event.position, cx)
                        }),
                    )
            })
            .collect();
        div()
            .id("tabs")
            .flex_none()
            .w_full()
            .px(px(5.))
            .flex()
            .overflow_x_scroll()
            .border_b_1()
            .border_color(c("shadowFg"))
            .children(tabs)
    }

    /// The row above the chats that leads to the archive.
    pub fn archive_row(&self, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let mut chats: Vec<&Chat> =
            self.chats.iter().filter(|chat| chat.lists.contains_key(&ARCHIVE)).collect();
        chats.sort_by_key(|chat| std::cmp::Reverse(chat.lists[&ARCHIVE].0));
        let names: Vec<&str> = chats.iter().take(8).map(|chat| chat.title.as_str()).collect();
        let (unread, _) = self.unread_in(ARCHIVE);
        let line = || div().absolute().left(px(68.)).h(px(LINE)).truncate();
        div()
            .id("archive")
            .relative()
            .flex_none()
            .w_full()
            .h(px(ROW))
            .cursor_pointer()
            .hover(|s| s.bg(c("dialogsBgOver")))
            .child(
                div()
                    .absolute()
                    .left(px(10.))
                    .top(px(8.))
                    .size(px(46.))
                    .rounded_full()
                    .bg(c("historyPeerArchiveUserpicBg"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("menu_archive", c("historyPeerUserpicFg"), scale)),
            )
            .child(
                line()
                    .right(px(10.))
                    .top(px(10.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("dialogsNameFg"))
                    .child(t("lng_archived_name")),
            )
            .child(
                line()
                    .right(px(46.))
                    .top(px(34.))
                    .text_color(c("dialogsTextFg"))
                    .child(emoji::text(&names.join(", "))),
            )
            .when(unread > 0, |el| {
                el.child(
                    badge(
                        unread.to_string(),
                        c("dialogsUnreadBgMuted"),
                        c("dialogsUnreadFg"),
                        19.,
                    )
                    .px(px(5.))
                    .absolute()
                    .right(px(10.))
                    .top(px(34.)),
                )
            })
            .on_click(cx.listener(|this, _, _, cx| {
                this.folder = ARCHIVE;
                this.forums.open = None;
                cx.notify();
            }))
    }

    pub fn dialogs(&self, width: f32, single: bool, scale: f32, cx: &mut Context<Self>) -> Div {
        let narrow = !single && self.layout.collapsed;
        let topics = self.forums.open;
        if let Some(list) = topics.and_then(|id| self.render_topics(id, width, narrow, scale, cx)) {
            return list;
        }
        let searching = !self.search.read(cx).text().trim().is_empty();
        let archived = self.chats.iter().any(|chat| chat.lists.contains_key(&ARCHIVE));
        let mut chats = self.visible_chats(cx);
        if searching && (self.global.posts || self.global.filters.active()) {
            // Only messages have a kind and a time.
            chats.clear();
        } else if searching {
            let shown: Vec<i64> = chats.iter().map(|chat| chat.id).collect();
            chats.extend(self.more_known(&shown).into_iter().filter_map(|id| self.chat(id)));
        }
        let recent = if searching || narrow { Vec::new() } else { self.recent_chats() };
        let recently = !recent.is_empty();
        if recently {
            chats = recent.into_iter().filter_map(|id| self.chat(id)).collect();
        }
        let shown: Vec<i64> = chats.iter().map(|chat| chat.id).collect();
        let mut rows: Vec<AnyElement> = chats
            .into_iter()
            .map(|chat| {
                let id = chat.id;
                let marks = if narrow { Vec::new() } else { self.folder_marks(chat) };
                let pinned =
                    !searching && !recently && chat.lists.get(&self.folder).is_some_and(|(_, pinned)| *pinned);
                dialog_row(chat, self.selected == Some(id), pinned, narrow, self.typing_in(id), self.own_emoji(chat.last.as_ref()), scale, {
                    let clear = gpui::black().opacity(0.);
                    self.story_state(id).map(|_| self.ringed(id, 50., clear))
                }, self.badge(chat.peer, self.selected == Some(id), scale))
                    .map(|row| crate::chats::labels::labelled(row, marks, ROW))
                    .map(|row| if pinned { self.movable(row, id, width, narrow, cx) } else { row })
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if searching || recently {
                            this.add_recent(id, cx);
                        }
                        this.open(id, window, cx)
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.open_chat_menu(id, event.position, cx)
                        }),
                    )
                    .into_any_element()
            })
            .collect();
        if searching {
            rows.extend(self.global_rows(&shown, cx));
        }
        if recently {
            rows.insert(0, self.recent_head(cx).into_any_element());
        }
        if !searching && !narrow {
            rows.splice(0..0, self.frequent(cx));
        }
        let empty = rows.is_empty();
        div()
            .flex_none()
            .flex()
            .flex_col()
            .w(px(width))
            .h_full()
            .bg(c("dialogsBg"))
            .child(
                div()
                    .flex_none()
                    .p(px(7.))
                    .flex()
                    .when(single, |el| {
                        el.child(
                            div()
                                .id("main-menu")
                                .flex_none()
                                .w(px(46.))
                                .h(px(35.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .child(icon("dialogs_dialogs_menu", c("dialogsMenuIconFg"), scale))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.drawer = true;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(!narrow, |el| el.child(
                    // dialogsFilter
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h(px(35.))
                        .rounded(px(17.5))
                        .bg(c("filterInputInactiveBg"))
                        .pl(px(17.))
                        .pr(px(30.))
                        .pt(px(8.))
                        .child(self.search.clone())
                        .when(searching, |el| {
                            el.child(
                                div()
                                    .id("clear-search")
                                    .absolute()
                                    .right_0()
                                    .top_0()
                                    .size(px(35.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(icon(
                                        "dialogs_cancel_search",
                                        c("dialogsMenuIconFg"),
                                        scale,
                                    ))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.clear_search(cx);
                                    })),
                            )
                        }),
                    ))
                    .when(!single, |el| {
                        let name = if narrow { "chats_expand" } else { "chats_collapse" };
                        el.child(
                            div()
                                .id("toggle-chats")
                                .flex_none()
                                .h(px(35.))
                                .map(|el| if narrow { el.w_full() } else { el.w(px(30.)).ml(px(4.)) })
                                .rounded(px(8.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .hover(|s| s.bg(c("dialogsBgOver")))
                                .child(icon(name, c("dialogsMenuIconFg"), scale))
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_chats(cx))),
                        )
                    }),
            )
            .when(searching && !narrow, |el| el.child(self.global_filters(scale, cx)))
            .when(single && self.folders.len() > 1, |el| el.child(self.folder_tabs(cx)))
            // The rings on the photos remain in the narrow list.
            .when(self.folder == ALL && !searching && !narrow, |el| {
                el.children(self.story_strip(scale, cx))
            })
            .children(self.entrance_plate(narrow, cx))
            .children(self.birthday_plate(narrow, scale, cx))
            .when(self.folder == ARCHIVE && !searching, |el| {
                el.child(
                    div()
                        .id("leave-archive")
                        .flex_none()
                        .h(px(40.))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pl(px(16.))
                        .cursor_pointer()
                        .hover(|s| s.bg(c("dialogsBgOver")))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("dialogsNameFg"))
                        .child(icon("info_back", c("menuIconFg"), scale))
                        .when(!narrow, |el| el.child(t("lng_archived_name")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.folder = ALL;
                            this.forums.open = None;
                            cx.notify();
                        })),
                )
            })
            .child(
                div()
                    .id("dialogs")
                    .on_drop(cx.listener(|this, drag: &crate::chats::order::Drag, _, cx| {
                        this.drop_pinned(drag, cx)
                    }))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .when(self.folder == ALL && !searching && !recently && archived, |el| {
                        el.child(self.archive_row(scale, cx))
                    })
                    .children(rows)
                    .when(empty && !narrow, |el| {
                        el.child(
                            div()
                                .p(px(20.))
                                .flex()
                                .justify_center()
                                .text_color(c("windowSubTextFg"))
                                .child(if searching { self.global_state() } else { "Здесь нет чатов" }),
                        )
                    }),
            )
            .children(self.connection_plate(narrow))
    }

    pub fn on_connection(&mut self, state: &tdlib_rs::enums::ConnectionState, cx: &mut Context<Self>) {
        use tdlib_rs::enums::ConnectionState as State;
        let words = match state {
            State::WaitingForNetwork => Some("Нет сети"),
            State::ConnectingToProxy => Some("Подключение к прокси"),
            State::Connecting => Some("Подключение"),
            State::Updating => Some("Обновление"),
            State::Ready => None,
        };
        let since = self.link.map_or_else(Instant::now, |(_, since)| since);
        self.link = words.map(|words| (words, since));
        if self.link.is_some() {
            // Short breaks are not worth a word.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(QUIET + Duration::from_millis(50)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    pub fn connection_plate(&self, narrow: bool) -> Option<Div> {
        let (words, _) = self.link.filter(|(_, since)| since.elapsed() >= QUIET && !narrow)?;
        let color = c("windowSubTextFg");
        Some(
            div()
                .flex_none()
                .h(px(32.))
                .px(px(16.))
                .flex()
                .items_center()
                .border_t_1()
                .border_color(c("shadowFg"))
                .text_color(color)
                .child(words)
                .child(anim::dots(color)),
        )
    }

    /// The chats, or the topics of a group. `width` is on its way to `end`.
    pub fn list_column(
        &self,
        width: f32,
        end: f32,
        single: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let narrow = !single && self.layout.collapsed;
        let key = format!("list-{}-{:?}-{narrow}", self.folder, self.forums.open);
        let list = self.dialogs(end, single, scale, cx).relative();
        div()
            .flex_none()
            .w(px(width))
            .h_full()
            .overflow_hidden()
            .bg(c("dialogsBg"))
            .child(anim::show(SharedString::from(key), anim::USUAL, list, |el, t| {
                el.opacity(t).left(px(-18. * (1. - t)))
            }))
            .into_any_element()
    }
}

/// The sign of a secret chat before its name
pub fn lock(color: gpui::Hsla, scale: f32) -> Div {
    div().relative().flex_none().w(px(19.)).h_full().child(
        icon("menu_lock", color, scale).absolute().left(px(-4.)).top(px(-3.)),
    )
}

pub fn dialog_row(
    chat: &Chat,
    active: bool,
    pinned: bool,
    narrow: bool,
    doing: Option<String>,
    own: Vec<emoji::Own>,
    scale: f32,
    ring: Option<Div>,
    badge_after: Option<Div>,
) -> Stateful<Div> {
    let pick = |name: &str| c(&if active { format!("{name}Active") } else { name.to_string() });
    let type_icon = match chat.kind {
        ChatKind::Private => None,
        ChatKind::Group => Some(("dialogs_dialogs_chat", 1.)),
        ChatKind::Channel => Some(("dialogs_dialogs_channel", 3.)),
    };
    let last = chat.last.as_ref();
    // In the open chat it is in the composer.
    let draft = chat.draft.as_ref().filter(|draft| !draft.text.text.is_empty() && !active && doing.is_none());
    let said = last.filter(|m| m.service.is_none());
    let author = said.and_then(|m| match (m.out, chat.kind) {
        (true, ChatKind::Channel) | (false, ChatKind::Channel | ChatKind::Private) => None,
        (true, _) => Some("Вы: ".to_string()),
        (false, ChatKind::Group) => {
            Some(format!("{}: ", m.sender.split_whitespace().next().unwrap_or(&m.sender)))
        }
    });
    let author = match draft {
        Some(_) => Some("Черновик: ".to_string()),
        None => author.filter(|_| doing.is_none()),
    };
    let author_fg = if draft.is_some() { c("dialogsDraftFg") } else { pick("dialogsTextFgService") };
    let written = draft.map(|draft| draft.text.text.replace('\n', " "));
    let preview_fg = if doing.is_some() { "dialogsTextFgService" } else { "dialogsTextFg" };
    let typing = doing.is_some();
    // They belong to the last message.
    let own = if typing || draft.is_some() { Vec::new() } else { own };
    let doing = doing.map(|doing| doing.trim_end_matches("...").to_string());
    let preview = doing.or(written).or(last.map(Message::preview)).unwrap_or_default();
    let date = draft.map(|draft| draft.date).or(last.map(|message| message.date));

    let row = div()
        .id(("chat", chat.id as u64))
        .relative()
        .flex_none()
        .w_full()
        .h(px(ROW))
        .cursor_pointer();
    let row = if active {
        row.bg(c("dialogsBgActive"))
    } else {
        row.hover(|s| s.bg(c("dialogsBgOver")))
    };
    row.child(crate::kit::anim::ripple("ripple", None)).child(match ring {
        Some(ring) => ring.absolute().left(px(8.)).top(px(6.)),
        None => {
            // Groups with topics have rounded squares.
            let round = if chat.forum { 46. * 0.3 } else { 23. };
            rounded_avatar(chat.id, &chat.title, chat.photo.as_ref(), 46., round)
        }
            .absolute()
            .left(px(10.))
            .top(px(8.)),
    })
    .when(chat.online && chat.kind == ChatKind::Private, |el| {
        // dialogsOnlineBadgeSize 10, stroke 2, skip (0, 2)
        el.child(
            div()
                .absolute()
                .left(px(44.))
                .top(px(40.))
                .size(px(14.))
                .rounded_full()
                .bg(if active { c("dialogsBgActive") } else { c("dialogsBg") })
                .p(px(2.))
                .child(div().size_full().rounded_full().bg(pick("dialogsOnlineBadgeFg"))),
        )
    })
    .when(narrow && chat.is_unread(), |el| {
        let bg = if chat.muted { "dialogsUnreadBgMuted" } else { "dialogsUnreadBg" };
        let count = match chat.unread {
            // Only marked as unread
            0 => String::new(),
            n if n > 999 => "999+".into(),
            n => n.to_string(),
        };
        el.child(
            div()
                .absolute()
                .right(px(4.))
                .top(px(4.))
                .p(px(2.))
                .rounded_full()
                .bg(if active { c("dialogsBgActive") } else { c("dialogsBg") })
                .child(badge(count, pick(bg), pick("dialogsUnreadFg"), 19.).px(px(5.))),
        )
    })
    .when(!narrow, |el| el.child(
        div()
            .absolute()
            .left(px(68.)) // nameLeft
            .right(px(10.))
            .top(px(10.)) // nameTop
            .h(px(LINE))
            .flex()
            .children(type_icon.map(|(name, x)| {
                div()
                    .flex_none()
                    .pl(px(x))
                    .pt(px(4.))
                    .mr(px(3.)) // dialogsChatTypeSkip
                    .child(icon(name, pick("dialogsChatIconFg"), scale))
            }))
            .when(chat.secret.is_some(), |el| {
                let color = if active { "dialogsNameFgActive" } else { "windowActiveTextFg" };
                el.child(lock(c(color), scale))
            })
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(pick("dialogsNameFg"))
                            .child(emoji::text(&chat.title)),
                    )
                    .children(badge_after)
                    .when(chat.muted, |el| {
                        el.child(
                            div()
                                .flex_none()
                                .pl(px(4.))
                                .pt(px(5.))
                                .child(icon("dialogs_dialogs_mute", pick("dialogsUnreadBgMuted"), scale)),
                        )
                    }),
            )
            .children(last.filter(|m| m.out && chat.kind != ChatKind::Channel && draft.is_none()).map(|m| {
                if m.way == model::Way::Failed {
                    let mark = Tick::Failed.draw(c("dialogsSentIconFg"), scale);
                    return div()
                        .relative()
                        .flex_none()
                        .w(px(20.))
                        .h_full()
                        .child(mark.absolute().left(px(5.)).top(px(4.)));
                }
                let (name, x) = if m.way == model::Way::Sending {
                    ("dialogs_dialogs_sending", 7.)
                } else if m.id <= chat.read_outbox {
                    ("dialogs_dialogs_received", 5.)
                } else {
                    ("dialogs_dialogs_sent", 10.)
                };
                // dialogsSendStateSkip
                div().relative().flex_none().w(px(20.)).h_full().child(
                    icon(name, pick("dialogsSentIconFg"), scale).absolute().left(px(x)).top(px(4.)),
                )
            }))
            .children(date.map(|date| {
                div()
                    .flex_none()
                    .ml(px(5.)) // dialogsDateSkip
                    .text_color(pick("dialogsDateFg"))
                    .child(model::list_date(date))
            })),
    ))
    .when(!narrow, |el| el.child(
        div()
            .absolute()
            .left(px(68.))
            .right(px(10.))
            .top(px(34.)) // textTop
            .h(px(19.))
            .flex()
            .gap(px(5.)) // dialogsUnreadPadding
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h(px(LINE))
                    .flex()
                    .children(author.map(|author| {
                        div()
                            .flex_none()
                            .whitespace_nowrap()
                            .text_color(author_fg)
                            // Flex items lose their trailing space.
                            .mr(px(3.))
                            .child(emoji::text(author.trim_end()))
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_color(pick(preview_fg))
                            .child(emoji::text_with(&preview, own)),
                    )
                    .when(typing, |el| el.child(anim::dots(pick(preview_fg)))),
            )
            .when(chat.mentions > 0, |el| {
                let bg = pick("dialogsUnreadBg");
                el.child(
                    div()
                        .flex_none()
                        .size(px(19.))
                        .rounded_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(bg)
                        .child(icon("dialogs_dialogs_mention", pick("dialogsUnreadFg"), scale)),
                )
            })
            .when(chat.is_unread(), |el| {
                let count = if chat.unread > 0 { chat.unread.to_string() } else { String::new() };
                let bg = if chat.muted { "dialogsUnreadBgMuted" } else { "dialogsUnreadBg" };
                el.child(
                    badge(count, pick(bg), pick("dialogsUnreadFg"), 19.)
                        .px(px(5.)),
                )
            })
            .when(!chat.is_unread() && pinned, |el| {
                el.child(icon("dialogs_dialogs_pinned", pick("dialogsUnreadBgMuted"), scale))
            }),
    ))
}
