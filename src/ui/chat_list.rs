//! The folders and the list of chats on the left.

use super::*;
use crate::{
    app::keys::Keys,
    app::layout::{COLLAPSED, folders_aside, is_single},
    bots::webapp::{From, Launch},
    chats::choose::chooses,
    chats::list::{Menu, Slide},
    chats::moving::{Drawn, stack, within},
    chats::rows::{self, Special, Words},
    kit::anim,
    kit::emoji,
    kit::icons::icon,
    kit::lang::{t, tf},
    telegram::model::{
        self, ALL, ARCHIVE, Chat, ChatKind, Folder, Promo,
    },
    kit::theme::c,
    search::words,
    stories::unfold::FULL,
};
use gpui::{
    AnyElement, App, Context, Div, Focusable, FontWeight, MouseButton, ScrollHandle,
    SharedString, Stateful, div, point, px,
};
use std::time::{Duration, Instant};

/// How far above and below what is seen the rows are made too. It is more
/// than all that can stand before the first row.
const SPARE: f32 = 400.;

/// defaultDialogRow, taggedDialogRow, forumDialogRow, taggedForumDialogRow:
/// the height of a row, and where its text and its labels are
fn row_shape(topics: bool, marks: bool) -> (f32, f32, f32) {
    match (topics, marks) {
        (false, false) => (ROW, 34., 0.),
        (false, true) => (72., 30., 52.),
        (true, false) => (80., 32., 0.),
        (true, true) => (96., 32., 77.),
    }
}

impl Rustgram {
    /// Whether the names of a chat have words that begin like those.
    pub fn chat_named(&self, chat: &Chat, query: &[String]) -> bool {
        let username = self.people.get(&chat.peer).map(|person| person.username.as_str());
        let username = username.or_else(|| self.td.as_ref()?.usernames.get(&chat.id).map(String::as_str));
        let mut names = format!("{} {}", chat.title, username.unwrap_or_default());
        if chat.id == self.me {
            names += " Saved messages ";
            names += t("lng_saved_messages");
        }
        let mut kept = self.chat_list.names.borrow_mut();
        let index = kept.entry(names).or_insert_with_key(|names| words::index(names));
        words::fits(index, query)
    }

    /// The chats of a folder in their order, or all that `query` finds by
    /// their names.
    pub fn chats_in(&self, folder: i32, query: &str) -> Vec<&Chat> {
        let wanted = words::words(query);
        let order = |chat: &Chat| {
            if query.is_empty() {
                chat.lists.get(&folder).map(|(order, _)| *order)
            } else {
                let order = chat.lists.values().map(|(order, _)| *order).max()?;
                (!wanted.is_empty() && self.chat_named(chat, &wanted)).then_some(order)
            }
        };
        let mut chats: Vec<(i64, &Chat)> =
            self.chats.iter().filter_map(|chat| Some((order(chat)?, chat))).collect();
        chats.sort_by_key(|(order, chat)| std::cmp::Reverse((*order, chat.id)));
        chats.into_iter().map(|(_, chat)| chat).collect()
    }

    /// The chats that the list shows, from the top: the ones that `dialogs`
    /// draws. The topics of a group are not chats.
    pub fn key_list_chats(&self, window: &Window, cx: &Context<Self>) -> Vec<i64> {
        if self.forums.open.is_some() || self.windows.is_alone() {
            return Vec::new();
        }
        let narrow = !is_single(window) && self.layout.collapsed;
        let searching = self.searching(cx);
        let recent = if searching || narrow { Vec::new() } else { self.recent_chats() };
        if !recent.is_empty() {
            return recent;
        }
        let chats = if searching { self.found_chats(cx) } else { self.chats_in(self.folder, "") };
        chats.iter().map(|chat| chat.id).collect()
    }

    /// A key of the list of chats: processKeyDispatch of the list and
    /// keyPressEvent of the widget around it. `search` tells that the field
    /// above the list has the focus.
    pub fn list_key(&mut self, key: &str, search: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let chats = self.key_list_chats(window, cx);
        let cursor = cx.global::<Keys>().cursor;
        let now = cursor.and_then(|id| chats.iter().position(|other| *other == id));
        if search && self.frequent_key(key, now, window, cx) {
            return true;
        }
        // selectSkipPage: as many rows as the list shows at once
        let height = self.chat_list.scroll.bounds().size.height.as_f32();
        let page = ((height / ROW) as usize).max(1);
        let to = match (key, now) {
            // Without a chosen row the first one is chosen: selectSkip.
            ("down" | "up" | "pagedown" | "pageup", None) => 0,
            ("down", Some(at)) => at + 1,
            ("up", Some(at)) => at.saturating_sub(1),
            ("pagedown", Some(at)) => at + page,
            ("pageup", Some(at)) => at.saturating_sub(page),
            // The field has Home and End for its own text.
            ("home", _) if !search => 0,
            ("end", _) if !search => usize::MAX,
            // Widget::submit: the chosen row, or else the first one. A key
            // that is held was pressed for something else.
            ("enter", _) if Keys::repeats(cx) => return true,
            ("enter", at) => {
                let Some(id) = chats.get(at.unwrap_or(0)).copied() else { return false };
                let listed = self.searching(cx) || !self.recent_chats().is_empty();
                if listed {
                    self.add_recent(id, cx);
                }
                self.open(id, window, cx);
                // Held on, it would send what is written in the chat.
                Keys::spend(cx);
                return true;
            }
            // Backspace or Tab in the empty field leave the search. Held on,
            // Backspace would go on to delete what is written in the chat.
            ("backspace" | "tab", _) if search && self.search.read(cx).text().is_empty() => {
                if Keys::repeats(cx) {
                    return true;
                }
                Keys::spend(cx);
                self.recent = self.recent.closed();
                let writes = self.selected.is_some() && self.can_write();
                let next = if writes { self.composer.focus_handle(cx) } else { self.root_focus.clone() };
                window.focus(&next, cx);
                cx.notify();
                return true;
            }
            _ => return false,
        };
        let Some(id) = chats.get(to.min(chats.len().saturating_sub(1))).copied() else { return false };
        // One thing is chosen: this row, and nobody in the strip over the list.
        self.recent.at = None;
        let keys = cx.global_mut::<Keys>();
        (keys.cursor, keys.reveal) = (Some(id), true);
        cx.notify();
        true
    }

    /// Where the chat that the arrows have chosen is drawn: its menu opens there.
    pub fn key_cursor_place(&self, cx: &App) -> Option<Point<Pixels>> {
        let middle = self.row_middle(cx.global::<Keys>().cursor?)?;
        // nameLeft of the row, and its middle
        Some(point(self.chat_list.scroll.bounds().left() + px(68.), px(middle)))
    }

    /// Unread chats of a folder, and whether all of them are muted.
    pub fn unread_in(&self, folder: i32) -> (usize, bool) {
        // includeMutedCounterFolders, which the archive does not ask about
        let loud = self.layout.folders_no_muted && folder != ARCHIVE;
        let unread = || {
            let counts = move |c: &&Chat| c.is_unread() && !(loud && c.muted) && c.lists.contains_key(&folder);
            self.chats.iter().filter(counts)
        };
        (unread().count(), unread().all(|chat| chat.muted))
    }

    /// setActiveChatsFilter: in one column the list comes back in place of
    /// the chat or the profile.
    pub fn show_folder(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        let leaves = is_single(window) && (self.selected.is_some() || self.profile.is_some());
        if leaves && self.record_first(window, cx, move |this, window, cx| this.show_folder(id, window, cx)) {
            return;
        }
        (self.folder, self.forums.open) = (id, None);
        if leaves {
            self.leave_chat(cx);
        }
        cx.notify();
    }

    /// windowFiltersButton, and those with the name or the icon alone
    fn folder_face(&self, picture: &'static str, icon_fg: gpui::Hsla, name: &str, fg: gpui::Hsla, scale: f32) -> Div {
        let (icons, names) = self.layout.folders_look.parts(false);
        let height = match (icons, names) {
            (true, true) => 62., // minHeight
            (true, false) => 54.,
            (false, _) => 44.,
        };
        div()
            .relative()
            .flex_none()
            .w_full()
            .h(px(height))
            .cursor_pointer()
            .child(anim::ripple_of("ripple", anim::Shape::Rect, "sideBarBgRipple"))
            .when(icons, |el| {
                let top = if names { 6. } else { 9. };
                el.child(icon(picture, icon_fg, scale).absolute().left(px(18.)).top(px(top)))
            })
            .when(names, |el| {
                el.child(
                    div()
                        .absolute()
                        .top(px(if icons { 40. } else { 15. })) // textTop
                        .left(px(4.))
                        .right(px(4.))
                        .flex()
                        .justify_center()
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(fg)
                        .child(div().min_w_0().truncate().child(emoji::text(name))),
                )
            })
    }

    pub fn folder_button(&self, folder: &Folder, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = folder.id;
        // The archive belongs to the usual list.
        let lit = self.folder_lit();
        let active = lit == id || (lit == ARCHIVE && id == ALL);
        let (fg, icon_fg, bg) = if active {
            (c("sideBarTextFgActive"), c("sideBarIconFgActive"), c("sideBarBgActive"))
        } else {
            (c("sideBarTextFg"), c("sideBarIconFg"), c("sideBarBg"))
        };
        let (unread, muted) = self.unread_in(id);
        // badgePosition of windowFiltersButton and of windowFiltersButtonTextOnly
        let (beside, above) = if self.layout.folders_look.parts(false).0 { (39f32, 5.) } else { (51., -1.) };
        self.folder_face(folder.icon, icon_fg, &folder.name, fg, scale)
            .id(("folder", id as u64))
            .bg(bg)
            .when(unread > 0, |el| {
                let text = unread.to_string();
                let width = (8. + 7. * text.len() as f32).max(17.);
                let badge_bg = if muted { "sideBarBadgeBgMuted" } else { "sideBarBadgeBg" };
                el.child(
                    div()
                        .absolute()
                        .top(px(above))
                        .left(px(beside.min(FOLDERS - width - 10.) - 2.))
                        .p(px(2.)) // badgeStroke
                        .rounded(px(10.5))
                        .bg(bg)
                        .child(badge(text, c(badge_bg), c("sideBarBadgeFg"), 17.).w(px(width))),
                )
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                if !this.chat_list.spent {
                    this.show_folder(id, window, cx);
                }
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    this.open_folder_menu(id, event.position, cx)
                }),
            )
    }

    /// How many chats are unread, and whether nothing in them is more than
    /// muted: unreadWithMentionsBadgeMuted. The archive is muted as a whole.
    pub fn unread_sign(&self) -> (usize, bool) {
        let unread = || self.chats.iter().filter(|chat| chat.is_unread() && !chat.lists.is_empty());
        let muted = |chat: &Chat| (chat.muted || chat.lists.contains_key(&ARCHIVE)) && chat.mentions == 0;
        (unread().count(), unread().all(muted))
    }

    /// The icon of the main menu, with a dot while something is unread in
    /// another account: setupMainMenuIcon. `dots` are its colours, the second
    /// one for chats that are all muted.
    fn menu_sign(&self, fg: &str, dots: [&str; 2], scale: f32, cx: &App) -> Div {
        let peers = self.peers.borrow();
        let others = peers.iter().filter(|(number, _)| *number != self.number);
        let signs = others.filter_map(|(_, view)| Some(view.upgrade()?.read(cx).unread_sign()));
        let signs: Vec<_> = signs.filter(|(count, _)| *count > 0).collect();
        if signs.is_empty() {
            return div().child(icon("dialogs_dialogs_menu", c(fg), scale));
        }
        let dot = c(dots[usize::from(signs.iter().all(|(_, muted)| *muted))]);
        div()
            .relative()
            .child(icon("dialogs_dialogs_menu_unread", c(fg), scale))
            .child(icon("dialogs_dialogs_menu_unread_dot", dot, scale).absolute().top_0().left_0())
    }

    pub fn folders(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let folders = self.folders_now().into_iter();
        let buttons: Vec<_> =
            folders.map(|folder| self.folder_place(folder.id, false, self.folder_button(folder, scale, cx), cx)).collect();
        // openFiltersSettings
        let (icon_fg, fg) = (c("sideBarIconFg"), c("sideBarTextFg"));
        let setup = self
            .folder_face("folders_folders_edit", icon_fg, t("lng_filters_setup"), fg, scale)
            .id("edit-folders")
            .on_click(cx.listener(|this, _, window, cx| {
                this.open_settings(window, cx);
                this.turn_to(crate::settings::window::Page::Folders, window, cx);
            }));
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
                    .child(self.menu_sign("sideBarIconFg", ["sideBarBadgeBg", "sideBarBadgeBgMuted"], scale, cx))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.drawer = true;
                        cx.notify();
                    })),
            )
            .child(crate::kit::scroll::scrolled(
                "folders-scroll",
                div()
                    .id("folders")
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .overflow_y_scroll()
                    .children(buttons)
                    .child(setup),
                |bar| bar,
            ))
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
                    .child(anim::ripple_of("ripple", anim::Shape::Rect, "sideBarBgRipple"))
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

    /// The folders above the chats, in a narrow window or by choice: chatsFiltersTabs.
    pub fn folder_tabs(&self, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let lit = self.folder_lit();
        let (icons, names) = self.layout.folders_look.parts(true);
        let tabs: Vec<_> = self
            .folders_now()
            .into_iter()
            .map(|folder| {
                let id = folder.id;
                let active = lit == id || (lit == ARCHIVE && id == ALL);
                let (unread, muted) = self.unread_in(id);
                let fg = if active { "lightButtonFg" } else { "windowSubTextFg" };
                let bg = if muted { "dialogsUnreadBgMuted" } else { "dialogsUnreadBg" };
                let name = if id == ALL { t("lng_filters_all_short") } else { &folder.name };
                let tab = strip_tab("folder-tabs", id as u64, active, 6.)
                    .gap(px(5.))
                    .when(icons, |el| {
                        let picture = icon(folder.icon, c(fg), scale * 2. / 3.);
                        el.child(picture.flex_none().size(px(24.)))
                    })
                    .when(names, |el| el.child(emoji::text(name)))
                    .when(unread > 0, |el| {
                        let count = unread.to_string();
                        el.child(badge(count, c(bg), c("dialogsUnreadFg"), 19.).px(px(6.)))
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.chat_list.spent {
                            return;
                        }
                        this.folder = id;
                        this.forums.open = None;
                        cx.notify();
                    }))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                            this.open_folder_menu(id, event.position, cx)
                        }),
                    );
                self.folder_place(id, true, tab, cx)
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
    pub fn archive_row(&self, scale: f32) -> Stateful<Div> {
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
            .child(anim::ripple_of("ripple", anim::Shape::Rect, "dialogsRippleBg"))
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
    }

    pub fn dialogs(&self, width: f32, single: bool, scale: f32, cx: &mut Context<Self>) -> Div {
        let narrow = !single && self.layout.collapsed;
        // The search in a forum takes the place of its topics.
        let topics = self.forums.open.filter(|_| !self.searching(cx));
        let beside = self.topics_beside(narrow, cx).is_some();
        let room = if beside { width - COLLAPSED } else { width };
        match topics.and_then(|id| self.render_topics(id, room, narrow, scale, cx)) {
            Some(topics) if beside => {
                let line = div().absolute().left(px(-1.)).top_0().bottom_0().w(px(1.)).bg(c("shadowFg"));
                let topics = topics.relative().child(line);
                let topics = anim::show("topics-beside", anim::USUAL, topics, move |el, t| {
                    el.left(px(room * (1. - t)))
                });
                let chats = self.chats_list(COLLAPSED, true, single, scale, cx);
                div().flex().w(px(width)).h_full().overflow_hidden().child(chats).child(topics)
            }
            Some(topics) => topics,
            None => self.chats_list(width, narrow, single, scale, cx),
        }
    }

    fn chats_list(&self, width: f32, narrow: bool, single: bool, scale: f32, cx: &mut Context<Self>) -> Div {
        // The topics take the rest of its width.
        let shares = narrow && (single || !self.layout.collapsed);
        // The next frame may ask for more chats by what this one measures.
        self.chat_list.drawn.set(true);
        let searching = self.searching(cx);
        let archived = !self.layout.archive_in_menu
            && self.chats.iter().any(|chat| chat.lists.contains_key(&ARCHIVE));
        let mut chats = if searching { self.found_chats(cx) } else { self.chats_in(self.folder, "") };
        let recent = if searching || narrow { Vec::new() } else { self.recent_chats() };
        let recently = !recent.is_empty();
        if recently {
            chats = recent.into_iter().filter_map(|id| self.chat(id)).collect();
        }
        let state = &self.chat_list;
        let archive = self.folder == ALL && !searching && !recently && archived;
        // What stands before the chats and after them
        let mut before: Vec<AnyElement> = Vec::new();
        if !searching && !narrow {
            before.extend(self.frequent(cx));
        }
        if recently {
            before.push(self.recent_head(cx).into_any_element());
        }
        if searching && self.global.channels && self.global.query.is_empty() && !chats.is_empty() {
            before.push(crate::search::global::header(t("lng_channels_your_title").into()).into_any_element());
        }
        let after = match searching {
            true => {
                let shown: Vec<i64> = chats.iter().map(|chat| chat.id).collect();
                self.global_rows(&shown, width, scale, cx)
            }
            false => Vec::new(),
        };
        let empty = chats.is_empty() && before.is_empty() && after.is_empty() && !archive;
        let plain = !searching && !recently;
        let child = before.len() + usize::from(archive);
        let rows = self.chats_rows(chats, self.folder, Some((child, plain)), &state.scroll, narrow, width, scale, cx);
        let stories = self.stories_shown(narrow, cx) && !searching;
        let unfolded = state.unfold.shown;
        // The cross is there while the user is in the search: updateCancelSearch.
        let crossed = searching || recently || state.focused;
        // dialogsFilter: another ground and a line around it with the focus
        let (field_bg, field_line) = match state.focused || self.carry_sought().is_some() {
            true => (c("filterInputActiveBg"), c("windowBgRipple")),
            false => (c("filterInputInactiveBg"), gpui::transparent_black()),
        };
        // The rings on the photos remain in the narrow list.
        let small = (stories && unfolded <= 0.).then(|| self.story_strip_small(field_bg, cx)).flatten();
        let large = (stories && unfolded >= 1.).then(|| self.story_strip(scale, cx)).flatten();
        let locks = self.layout.lock.is_some() && !crossed;
        let beside = if stories { self.stories_small_width() * (1. - unfolded) } else { 0. };
        // Without a column of their own the folders are tabs, and the button
        // of the main menu is here.
        let aside = folders_aside();
        let tabs = !aside && self.folders.len() > 1;
        let left = if aside && !narrow { 11. } else { 7. };
        let right = if single { 11. } else { 7. };
        let between = (stories && unfolded > 0. && unfolded < 1.).then(|| {
            // The button beside the field is 30 wide and 4 from it.
            let edge = width - right - if single { 0. } else { 34. };
            let small = (edge - self.stories_small_width() + 8., 16.);
            // chatsFiltersTabs and the line under them
            let large = TOP_BAR + if tabs { 34. } else { 0. };
            self.stories_between(unfolded, (small, large), width, field_bg, scale)
        });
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
                    .h(px(TOP_BAR))
                    .pl(px(left))
                    .pr(px(right))
                    .pt(px(9.)) // the field of 35 in the middle
                    .flex()
                    // In the narrow list the button of the menu stands in the
                    // middle, and the one that unfolds the list is under it.
                    .when(!aside && narrow, |el| el.h(px(TOP_BAR + 35.)).flex_col().items_center())
                    .when(!aside, |el| {
                        // dialogsMenuToggle at dialogsFilterPadding
                        el.child(
                            div()
                                .id("main-menu")
                                .relative()
                                .flex_none()
                                .size(px(40.))
                                .mt(px(-2.))
                                .when(!narrow, |el| el.mr(px(7.)))
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                // dialogsMenuToggle: nothing but its ripple answers the pointer.
                                .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
                                .child(self.menu_sign("dialogsMenuIconFg", ["dialogsUnreadBg", "dialogsMenuIconFg"], scale, cx))
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.drawer = true;
                                    cx.notify();
                                })),
                        )
                    })
                    .when(!narrow, |el| el.child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .h(px(35.))
                        .rounded(px(18.))
                        .bg(field_bg)
                        .border_2() // borderActive
                        .border_color(field_line)
                        .pl(px(15.))
                        .pr(px((28f32).max(beside + if locks { 30. } else { 0. })))
                        .pt(px(6.))
                        .child(self.carry_field())
                        .child(self.search.clone())
                        .when(locks, |el| {
                            // The lock stands before the small stories.
                            el.child(
                                div()
                                    .id("lock-now")
                                    .absolute()
                                    .right(px(beside))
                                    .top(px(-2.))
                                    .w(px(30.))
                                    .h(px(35.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(icon("dialogs_dialogs_lock_off", c("dialogsMenuIconFg"), scale))
                                    .on_click(cx.listener(|this, _, _, cx| this.ask_lock(cx))),
                            )
                        })
                        .children(small.map(|(strip, _)| strip))
                        .child(self.search_cross(crossed, cx)),
                    ))
                    // _searchForNarrowLayout
                    .when(shares, |el| {
                        el.child(
                            div()
                                .id("search-narrow")
                                .relative()
                                .flex_none()
                                .w_full()
                                .h(px(35.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
                                .child(icon("top_bar_search", c("dialogsMenuIconFg"), scale))
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.forums.open = None;
                                    window.focus(&this.search.focus_handle(cx), cx);
                                    cx.notify();
                                })),
                        )
                    })
                    .when(!single && !shares, |el| {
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
            .when(crossed && !narrow, |el| el.child(self.global_filters(scale, cx)))
            .when(tabs && !(crossed && !narrow), |el| el.child(self.folder_tabs(scale, cx)))
            .when(unfolded > 0., |el| {
                el.child(div().flex_none().w_full().h(px(FULL * unfolded)).overflow_hidden().children(large))
            })
            .children(self.shared_bar(scale, cx).filter(|_| !searching && !narrow))
            .children(self.entrance_plate(narrow, cx))
            .children(self.birthday_plate(narrow, scale, cx))
            .when(self.folder == ARCHIVE && !(crossed && !narrow), |el| {
                el.child(self.archive_right_click(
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
                        // The window of the archive leads nowhere else.
                        .when(!self.room_lists(crate::app::rooms::Kind::Archive), |el| {
                            el.child(icon("info_back", c("menuIconFg"), scale))
                        })
                        .when(!narrow, |el| el.child(t("lng_archived_name")))
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.folder = ALL;
                            this.forums.open = None;
                            cx.notify();
                        })),
                    cx,
                ))
            })
            .child({
                let list = div()
                            .id("dialogs")
                            .track_scroll(&state.scroll)
                            // The mouse takes the choice of the arrows away.
                            .on_mouse_move(cx.listener(|_, _, _, cx| {
                                if cx.global::<Keys>().cursor.is_some() {
                                    cx.global_mut::<Keys>().cursor = None;
                                    cx.notify();
                                }
                            }))
                            .size_full()
                            .overflow_y_scroll()
                            // A swipe is not for scrolling, but a wheel that
                            // is tilted or turned with Shift is.
                            .restrict_scroll_to_axis()
                            .on_scroll(cx.listener(|this, event: &gpui::ScrollEvent, _, cx| {
                                if let gpui::ScrollDelta::Lines(lines) = event.delta
                                    && lines.y == 0.
                                    && !this.chat_list.touchpad
                                {
                                    let scroll = &this.chat_list.scroll;
                                    scroll.set_offset(scroll.offset() + point(px(0.), px(lines.x * LINE)));
                                    cx.notify();
                                }
                            }))
                            .when(archive, |el| {
                                el.child(self.archive_clicks(self.archive_entry(narrow, scale), cx))
                            })
                            .children(before)
                            .child(rows)
                            .children(after)
                            .when(empty && searching && !narrow, |el| el.child(self.search_empty(scale, cx)))
                            .when(empty && !searching, |el| match self.chats_skeleton(narrow) {
                                Some(skeleton) => el.child(skeleton),
                                None => el.when(!narrow, |el| el.child(self.chats_empty(scale, cx))),
                            })
                            .child(crate::kit::scroll::bar(&state.scroll).long());
                let area = div().relative().flex_1().min_h_0().overflow_hidden();
                let area = match &state.slide {
                    Some(slide) => area.children(self.chats_slide(slide, list, narrow, width, scale, cx)),
                    None => area.child(list),
                };
                area.child(self.list_gestures(cx))
                    .child(self.chats_up_button(narrow, scale, cx))
                    .child(self.connection_plate(narrow, scale, cx))
            })
            .children(between)
            .child(self.choice_bar(narrow, if aside || !narrow { TOP_BAR } else { TOP_BAR + 35. }, scale, cx))
            .child(self.download_bar(narrow, scale, cx))
            .children(self.archive_menu(scale, cx))
            .children(self.carried(scale))
    }

    /// dialogsCancelSearch: the cross at the end of the search field, which
    /// grows and turns when the search begins and goes the same way
    fn search_cross(&self, shown: bool, cx: &mut Context<Self>) -> AnyElement {
        let place = div()
            .id("clear-search")
            .group("clear-search")
            .absolute()
            .right(px(-2.))
            .top(px(-2.))
            .size(px(35.))
            .when(shown, |el| {
                let el = el.on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default());
                el.cursor_pointer().on_click(cx.listener(|this, _, window, cx| {
                    // The first press empties the field, the next one leaves it.
                    if !this.clear_search(cx) {
                        this.leave_search(window, cx);
                    }
                }))
            });
        anim::follow("clear-search-in", [f32::from(shown)], anim::QUICK, place, |el, [t]| {
            if t <= 0. {
                return el.invisible();
            }
            // width, cross.skip, cross.stroke, cross.minScale
            let cross = |color| anim::cross(t, (35., 12., 1.5, 0.3), c(color)).absolute().left_0().top_0();
            let over = div().absolute().inset_0().invisible().child(cross("dialogsMenuIconFgOver"));
            let usual = div().absolute().inset_0().child(cross("dialogsMenuIconFg"));
            el.child(usual.group_hover("clear-search", |s| s.invisible()))
                .child(over.group_hover("clear-search", |s| s.visible()))
        })
        .into_any_element()
    }

    /// How high the row of a chat is
    fn chat_row_height(&self, chat: &Chat, narrow: bool) -> f32 {
        if narrow {
            return ROW;
        }
        row_shape(chat.forum, !self.folder_marks(chat).is_empty()).0
    }

    /// The rows of these chats in one block that is as high as all of them.
    /// Only those near what `scroll` shows are made. For the list that is
    /// open `live` tells which child of it this is and whether these are the
    /// chats of the folder; the rows of another one answer nothing.
    #[allow(clippy::too_many_arguments)]
    fn chats_rows(
        &self,
        mut chats: Vec<&Chat>,
        folder: i32,
        live: Option<(usize, bool)>,
        scroll: &ScrollHandle,
        narrow: bool,
        width: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let moving = &self.chat_list.moving;
        let plain = live.is_none_or(|(_, plain)| plain);
        let own = live.is_some() && plain;
        if let Some(order) = moving.order().filter(|_| own) {
            // A pinned chat is being dragged.
            chats.sort_by_key(|chat| order.iter().position(|id| *id == chat.id).unwrap_or(usize::MAX));
        }
        let folding = if own { moving.folding() } else { Vec::new() };
        let rooms: Vec<(f32, f32)> = folding.iter().map(|(_, room)| *room).collect();
        let pinned = |chat: &Chat| plain && chat.lists.get(&folder).is_some_and(|(_, pinned)| *pinned);
        let sizes = chats.iter().map(|chat| (chat.id, self.chat_row_height(chat, narrow), pinned(chat)));
        let (places, tops, height) = stack(sizes, &rooms);
        // Before the first frame nobody knows how much there is to see.
        let view = Some(scroll.bounds().size.height.as_f32()).filter(|view| *view > 0.).unwrap_or(1200.);
        let top = (-scroll.offset().y.as_f32()).min(height + SPARE - view).max(0.);
        let seen = within(&places, top - SPARE, top + view + SPARE);
        let dragged = self.pins_dragged().filter(|_| own);
        let raised = moving.above().filter(|_| own);
        let (mut rows, mut above) = (Vec::with_capacity(seen.len()), None);
        for (place, chat) in places[seen.clone()].iter().zip(&chats[seen]) {
            let id = chat.id;
            let row = self.chat_row(chat, place.pinned, narrow, width, scale, cx);
            let row = match live {
                Some(_) => self.chat_row_answers(row, id, (plain, narrow), place.pinned, cx),
                None => row,
            };
            let by = match dragged {
                Some((other, by)) if other == id => by,
                _ if own => moving.shift(id),
                _ => 0.,
            };
            let mut stand = div().absolute().left_0().top(px(place.top + by)).w_full().h(px(place.height)).overflow_hidden();
            stand = match self.swiped_row(id).filter(|_| own) {
                Some((aside, label, reach)) => {
                    let wide = aside.min(width);
                    stand
                        .child(row.absolute().top_0().left(px(-wide)))
                        .child(self.quick_swiped(label, wide, reach, place.height, scale, cx))
                }
                None => stand.child(row),
            };
            if own {
                stand = stand.children(self.quick_ripple(id, (width, place.height), scale, cx));
                stand = stand.child(self.choice_check(id, scale));
            }
            match raised == Some(id) {
                // The row below it does not feel the mouse.
                true => above = Some(stand.bg(c("dialogsBg")).occlude()),
                false => rows.push(stand),
            }
        }
        // RemovedRowSlide: the lower part of what has gone, over less and less room
        let gone = folding.iter().zip(tops).filter_map(|((row, (_, left)), top)| {
            let chat = self.chat(row.id)?;
            let old = self.chat_row(chat, false, narrow, width, scale, cx);
            let old = div().absolute().left_0().bottom_0().w_full().h(px(row.height)).child(old);
            let room = div().absolute().left_0().top(px(top)).w_full().h(px(*left)).overflow_hidden();
            Some(room.child(old).child(div().absolute().inset_0().occlude()))
        });
        let gone: Vec<Div> = gone.collect();
        if let Some((child, plain)) = live {
            *self.chat_list.rows.borrow_mut() = Drawn { folder, plain, child, rows: places };
        }
        div().relative().flex_none().w_full().h(px(height)).children(rows).children(gone).children(above)
    }

    /// What the mouse does with the row of a chat
    fn chat_row_answers(
        &self,
        row: Stateful<Div>,
        id: i64,
        (plain, narrow): (bool, bool),
        pinned: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let row = row
            .on_click(cx.listener(move |this, event: &gpui::ClickEvent, window, cx| {
                // The press has moved the row to another place.
                if this.chat_list.moving.was_dragged() || this.chat_list.spent {
                    return;
                }
                if plain && (this.choosing() || chooses(event.modifiers())) {
                    return this.choose_chat(id, event.modifiers().shift, window, cx);
                }
                // newWindow of chosenRow
                if event.modifiers().control {
                    return this.room_ask_chat(id, window, cx);
                }
                // isUserpicPressOnWide: left of nameLeft
                let photo = event.position().x - this.chat_list.scroll.bounds().left() < px(68.);
                if photo && !narrow && id != this.me && this.watch_ring(id, window, cx) {
                    return;
                }
                if !plain {
                    this.add_recent(id, cx);
                }
                // SectionStack: the chat itself is asked for.
                this.log = None;
                this.open(id, window, cx)
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    if plain && this.choosing() {
                        this.chat_list.archive_menu = Some((Menu::Chosen, event.position));
                        return cx.notify();
                    }
                    this.open_chat_menu(id, event.position, cx)
                }),
            );
        let row = self.takes_files(id, row, cx);
        let row = self.takes_messages(id, 0, row, cx);
        if !plain {
            return row;
        }
        row.on_mouse_down(MouseButton::Middle, cx.listener(move |this, _, _, cx| this.quick_press(id, cx)))
            .on_mouse_up(
                MouseButton::Middle,
                cx.listener(move |this, _, window, cx| this.quick_release(id, window, cx)),
            )
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                    if this.choosing() {
                        this.carry_press(id, event.position);
                        return this.choice_press(id);
                    } else if event.modifiers.alt {
                        return this.preview_show(id, event.position, cx);
                    } else if chooses(event.modifiers) {
                        return;
                    }
                    if event.position.x - this.chat_list.scroll.bounds().left() < px(68.) {
                        this.preview_hold(id, event.position, cx);
                    }
                    if pinned {
                        this.pins_press(id, event.position.y);
                    }
                    this.carry_press(id, event.position);
                }),
            )
    }

    /// The archive at the top of all chats, as a row or as one line.
    fn archive_entry(&self, narrow: bool, scale: f32) -> Stateful<Div> {
        match self.layout.archive_folded {
            true => self.archive_line(self.unread_in(ARCHIVE).0, narrow, scale),
            false => self.archive_row(scale),
        }
    }

    /// startChatsFilterSlide: the chats of the folder that was open and
    /// those of the new one, `list`, as SlideAnimation moves them without
    /// fading. The one that stands later slides over the whole width; the
    /// other moves by slideShift under slideFadeOutBg.
    fn chats_slide(
        &self,
        slide: &Slide,
        list: Stateful<Div>,
        narrow: bool,
        width: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> [AnyElement; 3] {
        let folder = slide.from;
        let chats = self.chats_in(folder, "");
        let rows = self.chats_rows(chats, folder, None, &slide.scroll, narrow, width, scale, cx);
        let archived = folder == ALL
            && !self.layout.archive_in_menu
            && self.chats.iter().any(|chat| chat.lists.contains_key(&ARCHIVE));
        let was = div()
            .id("dialogs-was")
            .track_scroll(&slide.scroll)
            .size_full()
            .overflow_y_scroll()
            .children(archived.then(|| self.archive_entry(narrow, scale)))
            .child(rows);
        let shown = anim::ease_out_circ(slide.progress());
        // From the left it runs backwards, with the two lists in each other's place.
        let progress = if slide.left { 1. - shown } else { shown };
        let (under_left, over_left) = (-100. * progress, width * (1. - progress));
        let pane = || div().absolute().top_0().bottom_0().w(px(width));
        // Nothing of what leaves answers the mouse.
        let was = pane().child(was).child(div().absolute().inset_0().occlude());
        let (under, over) = if slide.left { (pane().child(list), was) } else { (was, pane().child(list)) };
        let shade = div().absolute().inset_0().bg(c("slideFadeOutBg").opacity(progress));
        let under = div()
            .absolute()
            .left_0()
            .top_0()
            .bottom_0()
            .w(px(over_left))
            .overflow_hidden()
            .child(under.left(px(under_left)))
            .child(shade);
        // slideShadow before the edge of the upper list, as wide as its picture
        let shadow = icon("slide_shadow", c("slideFadeOutShadowFg"), scale)
            .object_fit(gpui::ObjectFit::Fill)
            .absolute()
            .top_0()
            .left(px(over_left - 48.))
            .h_full()
            .opacity(progress);
        let over = over.left(px(over_left)).bg(c("dialogsBg"));
        [under.into_any_element(), shadow.into_any_element(), over.into_any_element()]
    }

    pub fn on_connection(&mut self, state: &tdlib_rs::enums::ConnectionState, cx: &mut Context<Self>) {
        use tdlib_rs::enums::ConnectionState as State;
        // Keys, for the language may change before the words are drawn.
        let words = match state {
            State::WaitingForNetwork => Some("own_connection_waiting"),
            State::ConnectingToProxy | State::Connecting => Some("lng_connecting"),
            State::Updating => Some("own_connection_updating"),
            State::Ready => None,
        };
        if matches!(state, State::Ready | State::ConnectingToProxy) {
            self.note_proxy(cx);
        }
        let before = self.link;
        let since = before.map_or_else(Instant::now, |(_, since)| since);
        self.link = words.map(|words| (words, since));
        if before.is_none() && words.is_some() {
            self.proxy_broken(since, cx);
        }
        if self.link.is_some() {
            // Short breaks are not worth a word.
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(QUIET + Duration::from_millis(50)).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            })
            .detach();
        }
    }

    /// Remembers what the plate about the connection says, for the moment in
    /// which it leaves. Called with every frame.
    pub fn plate_step(&mut self) {
        let words = self.link.filter(|(_, since)| since.elapsed() >= QUIET).map(|(words, _)| words);
        let plate = &mut self.chat_list.plate;
        *plate = match words {
            Some(words) => Some((words, true)),
            None => plate.map(|(words, _)| (words, false)),
        };
    }

    /// Finds out whether a proxy is used: the state of the connection tells
    /// only of the way to one.
    fn note_proxy(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let found = tdlib_rs::functions::get_proxies(client).await;
            let Ok(tdlib_rs::enums::AddedProxies::AddedProxies(found)) = found else { return };
            let _ = this.update(cx, |this, cx| {
                this.chat_list.proxy = found.proxies.iter().any(|added| added.is_enabled);
                cx.notify();
            });
        })
        .detach();
    }

    /// The plate in the lower left corner while there is no connection, and
    /// always with a proxy: window_connecting_widget.cpp. That it connects is
    /// said only under the mouse. The narrow list has room for its ring.
    fn connection_plate(&self, narrow: bool, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let (words, connecting) = self.chat_list.plate.unwrap_or_default();
        let proxy = self.chat_list.proxy;
        let said = connecting && !narrow && (self.chat_list.plate_over || words == "own_connection_waiting");
        // connectingRetryLink. TDLib does not tell when it tries again
        // (api.tl:9025-9036), so nothing counts the seconds.
        let again = (!words.is_empty() && words != "own_connection_updating").then(|| {
            let link = div().id("connection-again").mr(px(8.)).whitespace_nowrap().text_color(c("windowActiveTextFg"));
            link.hover(|el| el.underline()).child(t("lng_reconnecting_try_now")).on_click(cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.reconnect(cx);
            }))
        });
        let words = if words.is_empty() { "" } else { t(words) };
        // connectingProxyOn and connectingProxyOff
        let (sign, color) = if proxy { ("proxy_on", "windowBgActive") } else { ("proxy_off", "menuIconFg") };
        let sign = icon(sign, c(color), scale);
        let plate = div()
            .id("connection")
            .absolute()
            .left(px(5.)) // connectingMargin and the shadow of connecting_left
            .bottom(px(5.))
            .h(px(34.))
            .px(px(7.))
            .rounded(px(17.))
            .bg(c("windowBg"))
            .shadow(crate::kit::shadow::plate())
            .cursor_pointer()
            // The chat below it is not clicked.
            .occlude()
            .on_hover(cx.listener(|this, over: &bool, _, cx| {
                this.chat_list.plate_over = *over;
                cx.notify();
            }))
            .on_click(cx.listener(|this, _, window, cx| this.ask_proxies(window, cx)))
            .flex()
            .items_center();
        // connectingDuration, linearly
        let look = [f32::from(connecting || proxy), f32::from(said)];
        anim::follow("connecting-in", look, anim::QUICK, plate, move |el, [t, wide]| {
            if t <= 0. {
                return el.size(px(0.)).invisible();
            }
            // connectingRadial, and the sign of the proxy in the same place
            // until the words part them
            let slot = |width: f32| div().flex_none().h(px(20.)).w(px(width)).overflow_hidden();
            el.bottom(px(5. - 44. * (1. - t)))
                .when(connecting, |el| el.child(anim::infinite_radial("connecting", 20., 2., c("menuIconFg"))))
                .when(wide > 0., |el| {
                    // connectingTextPadding.
                    // ponytail: the words open to 300 at most, so shorter ones
                    // are there a little before the time is over.
                    let words = div().px(px(8.)).whitespace_nowrap().text_color(c("windowSubTextFg")).child(words);
                    el.child(div().max_w(px(300. * wide)).overflow_hidden().flex().child(words).children(again))
                })
                .child(slot(if connecting { 20. * wide } else { 20. }).child(sign))
        })
        .into_any_element()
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
        // One folder comes in place of another in its own way: `chats_slide`.
        // The topics beside the chats come by themselves.
        let forum = self.forums.open.filter(|_| self.topics_beside(narrow, cx).is_none());
        let key = format!("list-{}-{forum:?}-{narrow}", self.folder == ARCHIVE);
        let list = self.dialogs(end, single, scale, cx).relative();
        let list = self.watches_messages(list, cx);
        div()
            .relative()
            .flex_none()
            .w(px(width))
            .h_full()
            .overflow_hidden()
            .bg(c("dialogsBg"))
            .child(anim::show(SharedString::from(key), anim::USUAL, list, |el, t| {
                el.opacity(t).left(px(-18. * (1. - t)))
            }))
            .children(self.swipe_arrow(width))
            .into_any_element()
    }

    /// The row of a chat: defaultDialogRow, or one of its taller kinds, with
    /// the labels of folders and with the topics of a forum.
    fn chat_row(
        &self,
        chat: &Chat,
        pinned: bool,
        narrow: bool,
        width: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = chat.id;
        let active = self.selected == Some(id);
        let pick = |name: &str| c(&if active { format!("{name}Active") } else { name.to_string() });
        let special = Special::of(chat, self.me);
        let marks = if narrow { Vec::new() } else { self.folder_marks(chat) };
        let topics = (chat.forum && !narrow).then(|| self.forum_row_topics(chat, active, scale));
        let (height, text_top, tag_top) = row_shape(topics.is_some(), !marks.is_empty());
        // ChatTypeIcon
        let type_icon = match chat.kind {
            _ if special.is_some() => None,
            ChatKind::Private if chat.bot => Some(("dialogs_dialogs_bot", 1., 3.)),
            ChatKind::Private => None,
            ChatKind::Group if chat.forum => Some(("dialogs_dialogs_forum", 1., 4.)),
            ChatKind::Group => Some(("dialogs_dialogs_chat", 1., 4.)),
            ChatKind::Channel => Some(("dialogs_dialogs_channel", 3., 4.)),
        };
        let doing = self.typing_in(id);
        let last = chat.last.as_ref();
        // Found chats are like all others.
        let promo = chat.promo.as_ref().filter(|_| self.search.read(cx).text().trim().is_empty());
        let news = promo.and_then(|promo| match promo {
            Promo::News(text) if !text.is_empty() => Some(text.replace('\n', " ")),
            _ => None,
        });
        // In the open chat it is in the composer, and unread messages come first.
        let draft = chat.draft.as_ref().filter(|draft| {
            !draft.text.text.is_empty() && !active && doing.is_none() && !chat.is_unread() && !chat.forum
        });
        let said = last.filter(|m| m.service.is_none() && news.is_none());
        let wrapped = |from: &str| tf("lng_dialogs_text_from_wrapped", &[("from", from)]);
        // toPreview of history_item.cpp names the sender only where the chat is
        // not with a user, secret chats and «Saved Messages» included; the
        // posts of a channel hide theirs.
        let author = said.and_then(|m| match (m.out, chat.kind) {
            (_, ChatKind::Channel | ChatKind::Private) => None,
            (true, ChatKind::Group) => Some(wrapped(t("lng_from_you"))),
            (false, ChatKind::Group) => {
                Some(wrapped(m.sender.split_whitespace().next().unwrap_or(&m.sender)))
            }
        });
        let author = match draft {
            Some(_) => Some(wrapped(t("lng_from_draft"))),
            None => author.filter(|_| doing.is_none()),
        };
        // dialogsTextPaletteInTopic names the author like the chat.
        let author_fg = match (draft, &topics) {
            (Some(_), _) => c("dialogsDraftFg"),
            (None, Some(_)) => pick("dialogsNameFg"),
            (None, None) => pick("dialogsTextFgService"),
        };
        let preview_fg = pick(if doing.is_some() { "dialogsTextFgService" } else { "dialogsTextFg" });
        let typing = doing.is_some();
        let (mut pictures, mut said) = self.chat_row_last(chat, scale);
        if let Some(text) = doing.as_ref().map(|doing| doing.trim_end_matches("...").to_string()) {
            (pictures, said) = (Vec::new(), Words { text, ..Words::default() });
        } else if let Some(draft) = draft {
            let text = draft.text.text.replace('\n', " ");
            (pictures, said) = (Vec::new(), Words { text, ..Words::default() });
        } else if let Some(text) = news {
            (pictures, said) = (Vec::new(), Words { text, ..Words::default() });
        }
        let own = self.own_marks(&said.marks);
        let date = draft.map(|draft| draft.date).or(last.map(|message| message.date));
        let corner = match promo {
            Some(promo) => Some(rows::promo_words(promo).to_string()),
            None => date.map(model::list_date),
        };
        let ring = {
            let clear = gpui::black().opacity(0.);
            self.story_state(id).map(|_| self.ringed(id, 50., clear))
        };
        // The topic of the last message can be opened at once, unless its chat is open.
        let jump = topics.as_ref().and_then(|topics| topics.jump).filter(|_| !active);
        let jumps = |el: Stateful<Div>| {
            let Some(topic) = jump else { return el };
            el.rounded(px(11.)) // forumDialogJumpRadius
                .bg(c("dialogsBgOver"))
                .group_hover("row", |s| s.bg(c("dialogsRippleBg")))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    if !this.chat_list.moving.was_dragged() {
                        this.open_topic(id, topic, 0, window, cx);
                    }
                }))
        };

        let row = div()
            .id(("chat", id as u64))
            .group("row")
            .relative()
            .flex_none()
            .w_full()
            .h(px(height))
            .cursor_pointer();
        // The row that the arrows have chosen looks like one under the mouse.
        let row = if active {
            row.bg(c("dialogsBgActive"))
        } else if cx.global::<Keys>().cursor == Some(id) {
            row.bg(c("dialogsBgOver"))
        } else {
            row.hover(|s| s.bg(c("dialogsBgOver")))
        };
        let photo = match ring.filter(|_| special.is_none_or(|special| special.photo(46., scale).is_none())) {
            Some(ring) => ring.absolute().left(px(8.)).top(px(6.)),
            None => rows::photo_of(chat, self.me, 46., scale).absolute().left(px(10.)).top(px(8.)),
        };
        // PaintNarrowCounter: in the corner of the photo, in place of its sign
        let counted = narrow && chat.is_unread();
        let row = row
            .child(anim::ripple_of("ripple", anim::Shape::Rect, if active { "dialogsRippleBgActive" } else { "dialogsRippleBg" }))
            .child(photo)
            .children(rows::corner(chat, active, scale).filter(|_| special.is_none() && !counted))
            .when(counted, |el| {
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
                        .right(px(width - 58.))
                        .top(px(33.))
                        .p(px(2.))
                        .rounded_full()
                        .bg(if active { c("dialogsBgActive") } else { c("dialogsBg") })
                        .child(badge(count, pick(bg), pick("dialogsUnreadFg"), 19.).px(px(5.))),
                )
            });
        if narrow {
            // PaintExpandedTopicsBar: the topics beside are those of this group.
            let open = self.forums.open == Some(id) && !active;
            return row.when(open, |el| {
                let bar = div().absolute().left(px(-36.)).top(px(8.)).w(px(41.)).h(px(46.)).rounded(px(12.));
                el.child(bar.bg(c("dialogsBgActive")))
            });
        }
        let name = div()
            .absolute()
            .left(px(68.)) // nameLeft
            .right(px(10.))
            .top(px(10.)) // nameTop
            .h(px(LINE))
            .flex()
            .children(type_icon.map(|(name, x, y)| {
                div()
                    .flex_none()
                    .pl(px(x))
                    .pt(px(y))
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
                            .child(emoji::text(special.map_or(chat.title.as_str(), |special| special.name()))),
                    )
                    .children(self.badge(chat.peer, active, scale))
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
            .children(corner.map(|words| {
                div()
                    .flex_none()
                    .ml(px(5.)) // dialogsDateSkip
                    .text_color(pick("dialogsDateFg"))
                    .child(words)
            }));
        // PaintBadges, from the right: the count and then a mention or else a
        // reaction. Without a count the button of a bot stands alone, and the
        // pin is there only when nothing else is: displayPinnedIcon.
        let mut signs: Vec<AnyElement> = Vec::new();
        let alone = chat.main_app && !chat.is_unread();
        if chat.mentions > 0 && !alone {
            let color = if active { c("dialogsNameFgActive") } else { c("dialogsMentionIconFg") };
            signs.push(rows::sign("dialogs_dialogs_chatlist_mention", color, scale).into_any_element());
        } else if chat.hearts > 0 && !alone {
            let color = match (active, chat.muted) {
                (true, _) => c("dialogsNameFgActive"),
                (false, true) => c("dialogsUnreadBgMuted"),
                (false, false) => c("dialogsReactionIconFg"),
            };
            signs.push(rows::sign("dialogs_dialogs_chatlist_reaction", color, scale).into_any_element());
        }
        if chat.is_unread() {
            let count = if chat.unread > 0 { chat.unread.to_string() } else { String::new() };
            let bg = if chat.muted { "dialogsUnreadBgMuted" } else { "dialogsUnreadBg" };
            signs.push(badge(count, pick(bg), pick("dialogsUnreadFg"), 19.).px(px(5.)).into_any_element());
        } else if chat.main_app {
            let (chat, bot) = (id, chat.peer);
            let open = rows::open_button(active).id("open-app").mt(px(-2.)).on_click(cx.listener(
                move |this, _, window, cx| {
                    cx.stop_propagation();
                    let from = From::Main { start: String::new() };
                    this.launch(Launch { chat, bot, from }, window, cx);
                },
            ));
            signs.push(open.into_any_element());
        } else if pinned && signs.is_empty() {
            let pin = icon("dialogs_dialogs_pinned", pick("dialogsUnreadBgMuted"), scale);
            signs.push(pin.into_any_element());
        }
        // The first line of the text has the signs at its end.
        let line = |top: f32, height: f32| {
            div()
                .absolute()
                .left(px(60.)) // textLeft less forumDialogJumpPadding
                .right(px(10.))
                .top(px(top - 3.))
                .h(px(height + 6.))
                .pl(px(8.))
                .pt(px(3.))
                .flex()
        };
        let message = div()
            .id("last")
            .min_w_0()
            .h(px(LINE + 3.))
            .ml(px(-8.))
            .pl(px(8.))
            .flex()
            .map(|el| if topics.is_some() { jumps(el) } else { el })
            .children(author.map(|author| {
                div()
                    .flex_none()
                    .whitespace_nowrap()
                    .text_color(author_fg)
                    // Flex items lose their trailing space; pictures stand closer:
                    // dialogsMiniPreviewSkip and dialogsMiniPreviewRight.
                    .mr(px(if pictures.is_empty() { 3. } else { 5. }))
                    .child(emoji::text(&author))
            }))
            .when(!pictures.is_empty(), |el| {
                el.child(div().flex_none().flex().mr(px(3.)).children(std::mem::take(&mut pictures)))
            })
            // SendActionPainter::paint: the drawing stands before the words.
            .when(typing, |el| el.child(anim::doing(rows::doing_kind(&said.text), preview_fg)))
            .child(
                div()
                    .min_w_0()
                    .truncate()
                    .text_color(preview_fg)
                    .child(rows::covered_text(&said.text, own, said.hidden, Some(preview_fg))),
            )
            .when(jump.is_some(), |el| {
                // forumDialogJumpArrow in forumDialogJumpArrowSkip and the padding
                let arrow = icon("dialogs_dialogs_topic_arrow", pick("dialogsTextFg"), scale);
                el.child(div().flex_none().w(px(16.)).pl(px(3.)).pt(px(3.)).child(arrow))
            });
        let signs = div().flex_none().flex().gap(px(5.)).pl(px(5.)).children(signs); // dialogsUnreadPadding
        let row = row.child(name);
        let row = match topics {
            None => row.child(
                line(text_top, 19.)
                    .child(div().flex_1().min_w_0().flex().child(message))
                    .child(signs),
            ),
            Some(topics) => {
                let titles = topics.titles.into_iter().enumerate().map(|(at, title)| {
                    let first = div().id("jump").flex_none();
                    match (at, jump) {
                        // topicsSkipBig after the padding of the first one
                        (0, Some(_)) => jumps(first.h(px(24.)).ml(px(-8.)).mt(px(-3.)).px(px(8.)).pt(px(3.)).mr(px(6.)))
                            .child(title)
                            .into_any_element(),
                        // topicsSkip
                        _ => title.mr(px(8.)).into_any_element(),
                    }
                });
                row.child(
                    line(text_top, 21.) // topicsHeight
                        .child(div().flex_1().min_w_0().h_full().flex().overflow_hidden().children(titles))
                        .child(signs),
                )
                .child(line(text_top + 21., LINE).child(message))
            }
        };
        row.children(crate::chats::labels::labels(marks, active, tag_top, width - 68. - 10.))
    }
}

/// The sign of a secret chat before its name
pub fn lock(color: gpui::Hsla, scale: f32) -> Div {
    div().relative().flex_none().w(px(19.)).h_full().child(
        icon("menu_lock", color, scale).absolute().left(px(-4.)).top(px(-3.)),
    )
}
