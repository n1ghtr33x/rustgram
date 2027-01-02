//! Making and changing folders of chats.

use crate::kit::lang::say;
use crate::{
    chats::{rows::photo_of, secret::Ask},
    kit::boxes::{Dialog, checkbox},
    kit::emoji,
    kit::field::{field, search},
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::lang::{t, tf, tn},
    telegram::model::{ALL, ARCHIVE, Chat, ChatKind, Folder, folder_icon},
    kit::theme::c,
    ui::{Rustgram, avatar, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, Entity, FontWeight, Pixels, Point, Stateful, Window, div, prelude::*,
    px,
};
use tdlib_rs::{enums, functions, types};

/// Telegram's limit for the name of a folder.
const LONGEST: usize = 12;
/// The names that Telegram knows icons by, in the order of Telegram Desktop.
const ICONS: [&str; 30] = [
    "Custom", "All", "Unread", "Unmuted", "Bots", "Channels", "Groups", "Private", "Setup", "Cat",
    "Crown", "Favorite", "Flower", "Game", "Home", "Love", "Mask", "Party", "Sport", "Study",
    "Trade", "Travel", "Work", "Airplane", "Book", "Light", "Like", "Money", "Note", "Palette",
];

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Main,
    /// Choosing the chats that are always in the folder, or never
    Chats { inside: bool },
}

/// A folder while it is being changed.
#[derive(Clone)]
pub struct Editing {
    /// Nothing for a new one
    pub id: Option<i32>,
    pub name: Entity<TextInput>,
    find: Entity<TextInput>,
    pub page: Page,
    folder: types::ChatFolder,
}

type Rule = (&'static str, &'static str, fn(&mut types::ChatFolder) -> &mut bool);

const INSIDE: [Rule; 5] = [
    ("rule-contacts", "lng_contacts_header", |f| &mut f.include_contacts),
    ("rule-others", "lng_filters_type_non_contacts", |f| &mut f.include_non_contacts),
    ("rule-groups", "lng_bot_groups", |f| &mut f.include_groups),
    ("rule-channels", "lng_filters_include_channels", |f| &mut f.include_channels),
    ("rule-bots", "lng_filters_include_bots", |f| &mut f.include_bots),
];
const OUTSIDE: [Rule; 3] = [
    ("rule-muted", "lng_notification_exceptions_muted", |f| &mut f.exclude_muted),
    ("rule-read", "lng_filters_type_no_read", |f| &mut f.exclude_read),
    ("rule-archived", "lng_search_filter_from_archive", |f| &mut f.exclude_archived),
];

/// Whether a folder would have anything in it.
fn is_empty(folder: &types::ChatFolder) -> bool {
    let mut folder = folder.clone();
    let rules = INSIDE.iter().any(|(_, _, rule)| *rule(&mut folder));
    !rules && folder.included_chat_ids.is_empty() && folder.pinned_chat_ids.is_empty()
}

/// Puts a chat among those that are always or never in the folder, or takes it
/// away. It cannot be in both lists.
fn toggle(folder: &mut types::ChatFolder, chat: i64, inside: bool) {
    let pinned = folder.pinned_chat_ids.contains(&chat);
    let was = if inside {
        pinned || folder.included_chat_ids.contains(&chat)
    } else {
        folder.excluded_chat_ids.contains(&chat)
    };
    for list in [
        &mut folder.pinned_chat_ids,
        &mut folder.included_chat_ids,
        &mut folder.excluded_chat_ids,
    ] {
        list.retain(|id| *id != chat);
    }
    if !was {
        let list =
            if inside { &mut folder.included_chat_ids } else { &mut folder.excluded_chat_ids };
        list.push(chat);
    }
}

/// ChangedFilter: the chats are always in the folder, or are not in it any
/// more, also when its rules would take them.
fn put(folder: &mut types::ChatFolder, chats: &[i64], add: bool) {
    let rules = INSIDE.iter().any(|(_, _, rule)| *rule(folder));
    for list in [&mut folder.pinned_chat_ids, &mut folder.included_chat_ids, &mut folder.excluded_chat_ids] {
        list.retain(|id| !chats.contains(id));
    }
    if add {
        folder.included_chat_ids.extend(chats);
    } else if rules {
        folder.excluded_chat_ids.extend(chats);
    }
}

/// Moves a folder one place up or down among the others. The place of all
/// chats stays, because only Premium may change it.
fn moved(folders: &[Folder], id: i32, up: bool) -> Option<Vec<i32>> {
    let mut ids: Vec<i32> = folders.iter().map(|folder| folder.id).filter(|id| *id != ALL).collect();
    let at = ids.iter().position(|other| *other == id)?;
    let to = at.checked_add_signed(if up { -1 } else { 1 }).filter(|to| *to < ids.len())?;
    ids.swap(at, to);
    Some(ids)
}

/// The rules of a folder for the made-up chats; Telegram applies them itself.
fn holds(folder: &types::ChatFolder, chat: &Chat) -> bool {
    if folder.included_chat_ids.contains(&chat.id) || folder.pinned_chat_ids.contains(&chat.id) {
        return true;
    }
    let bot = !chat.commands.is_empty();
    let kind = match chat.kind {
        ChatKind::Private if bot => folder.include_bots,
        ChatKind::Private => folder.include_contacts,
        ChatKind::Group => folder.include_groups,
        ChatKind::Channel => folder.include_channels,
    };
    kind && !folder.excluded_chat_ids.contains(&chat.id)
        && !(folder.exclude_muted && chat.muted)
        && !(folder.exclude_read && !chat.is_unread())
        && !(folder.exclude_archived && chat.lists.contains_key(&ARCHIVE))
}

fn blank() -> types::ChatFolder {
    let text = types::FormattedText { text: String::new(), entities: Vec::new() };
    types::ChatFolder {
        name: types::ChatFolderName { text, animate_custom_emoji: true },
        icon: None,
        color_id: -1,
        is_shareable: false,
        pinned_chat_ids: Vec::new(),
        included_chat_ids: Vec::new(),
        excluded_chat_ids: Vec::new(),
        exclude_muted: false,
        exclude_read: false,
        exclude_archived: false,
        include_contacts: false,
        include_non_contacts: false,
        include_bots: false,
        include_groups: false,
        include_channels: false,
    }
}

impl Rustgram {
    fn editing(&mut self) -> Option<&mut Editing> {
        match &mut self.dialog {
            Some(Dialog::Folder(editing)) => Some(editing),
            _ => None,
        }
    }

    pub fn open_folder_menu(&mut self, id: i32, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.menu = None;
        self.chat_menu = None;
        self.folder_menu = Some((id, at));
        cx.notify();
    }

    pub fn render_folder_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (id, at) = self.folder_menu?;
        let mut items: Vec<Stateful<Div>> = Vec::new();
        if id != ALL {
            let words = t("own_edit_folder");
            items.push(menu_item("folder-edit", "menu_edit", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.folder_menu = None;
                    this.edit_folder(id, window, cx);
                }),
            ));
            let words = t("lng_filters_link");
            items.push(menu_item("folder-share", "menu_link", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.folder_menu = None;
                    this.ask_folder_links(id, window, cx);
                }),
            ));
            for (up, key, name, label) in [
                (true, "folder-up", "menu_move_up", t("own_move_up")),
                (false, "folder-down", "menu_move_down", t("own_move_down")),
            ] {
                if moved(&self.folders, id, up).is_some() {
                    items.push(menu_item(key, name, label, scale).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.folder_menu = None;
                            this.move_folder(id, up, cx);
                        },
                    )));
                }
            }
        }
        // Also the muted ones, which the badge may leave out.
        if self.chats.iter().any(|chat| chat.is_unread() && chat.lists.contains_key(&id)) {
            // AddChatListAction names it by what is read.
            let words = match id {
                ALL => t("lng_context_mark_read_all"),
                _ => t("lng_context_mark_read"),
            };
            items.push(menu_item("folder-read", "menu_read", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.folder_menu = None;
                    this.ask_read_all(id, window, cx);
                }),
            ));
        }
        let words = t("own_folder_look");
        items.push(menu_item("folder-look", "menu_customize", words, scale).on_click(cx.listener(
            |this, _, window, cx| this.ask(Dialog::Secret(Ask::FolderLook), window, cx),
        )));
        let words = t("lng_filters_new");
        items.push(menu_item("folder-new", "menu_add", words, scale).on_click(cx.listener(
            |this, _, window, cx| {
                this.folder_menu = None;
                this.new_folder(None, window, cx);
            },
        )));
        if id != ALL {
            let words = t("lng_filters_by_link_remove");
            items.push(menu_item("folder-delete", "menu_delete", words, scale).on_click(
                cx.listener(move |this, _, window, cx| {
                    this.folder_menu = None;
                    this.folder_drop_ask(id, window, cx);
                }),
            ));
        }
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.folder_menu = None;
                cx.notify();
            }),
        ))
    }

    /// Asks which folders Telegram suggests.
    pub fn load_offers(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else {
            let offer = |name: &str, about: &str, rule: fn(&mut types::ChatFolder) -> &mut bool| {
                let mut folder = blank();
                folder.name.text.text = name.into();
                *rule(&mut folder) = true;
                types::RecommendedChatFolder { folder, description: about.into() }
            };
            let offers = vec![
                offer(t("lng_filters_include_bots"), t("own_all_chats_with_bots"), |f| &mut f.include_bots),
                offer(t("lng_bot_groups"), t("own_all_your_groups"), |f| &mut f.include_groups),
            ];
            return self.change_settings(|settings| settings.offers = offers, cx);
        };
        cx.spawn(async move |this, cx| {
            let found = functions::get_recommended_chat_folders(client).await;
            let Ok(enums::RecommendedChatFolders::RecommendedChatFolders(found)) = found else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.change_settings(|settings| settings.offers = found.chat_folders, cx)
            });
        })
        .detach();
    }

    /// Opens the box for a new folder, with a chat in it already if there is one.
    pub fn new_folder(
        &mut self,
        chats: impl IntoIterator<Item = i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::premium::limits::Kind;
        let made = self.folders.iter().filter(|folder| ![ALL, ARCHIVE].contains(&folder.id)).count();
        if !self.premium_room(Kind::Folders, made) {
            return self.premium_limit(Kind::Folders, cx);
        }
        let mut folder = blank();
        folder.included_chat_ids.extend(chats);
        self.open_editing(None, folder, window, cx);
    }

    fn open_editing(
        &mut self,
        id: Option<i32>,
        folder: types::ChatFolder,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = self.box_field(t("lng_filters_new_name"), &folder.name.text.text, window, cx);
        let find =
            cx.new(|cx| TextInput::new(t("lng_country_ph"), cx));
        cx.subscribe(&find, |_, _, event, cx| {
            if matches!(event, InputEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        let editing = Editing { id, name, find, page: Page::Main, folder };
        self.ask(Dialog::Folder(editing), window, cx);
    }

    pub fn edit_folder(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let mut folder = blank();
            if let Some(shown) = self.folders.iter().find(|folder| folder.id == id) {
                folder.name.text.text = shown.name.clone();
                folder.color_id = shown.color;
                let name = ICONS.iter().find(|name| folder_icon(name) == shown.icon);
                folder.icon = name.map(|name| types::ChatFolderIcon { name: name.to_string() });
            }
            let inside = self.chats.iter().filter(|chat| chat.lists.contains_key(&id));
            folder.included_chat_ids = inside.map(|chat| chat.id).collect();
            self.open_editing(Some(id), folder, window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_chat_folder(id, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok(enums::ChatFolder::ChatFolder(folder)) => {
                    this.open_editing(Some(id), folder, window, cx)
                }
                Err(error) => {
                    this.notify_user(say("own_could_not_open_the", &[("message", &error.message)]), cx)
                }
            });
        })
        .detach();
    }

    /// The main button of the box: back from choosing chats, or saving.
    pub fn save_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editing) = self.editing() else { return };
        if editing.page != Page::Main {
            editing.page = Page::Main;
            cx.notify();
            return;
        }
        let Editing { id, name, mut folder, .. } = editing.clone();
        let name = name.read(cx).text().trim().to_string();
        let problem = if name.is_empty() {
            Some(t("own_enter_the_name_of").to_string())
        } else if name.chars().count() > LONGEST {
            Some(say("own_the_name_must_be", &[("LONGEST", &LONGEST)]))
        } else if is_empty(&folder) {
            Some(t("own_add_chats_or_their").into())
        } else {
            None
        };
        if let Some(problem) = problem {
            self.notify_user(problem, cx);
            return;
        }
        // The same name keeps its custom emoji.
        if folder.name.text.text != name {
            folder.name.text = types::FormattedText { text: name, entities: Vec::new() };
        }
        self.close_dialog(window, cx);
        self.store_folder(id, folder, cx);
    }

    pub fn store_folder(&mut self, id: Option<i32>, folder: types::ChatFolder, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let next = self.folders.iter().map(|folder| folder.id).max().unwrap_or(0) + 1;
            let id = id.unwrap_or(next);
            let icon = folder.icon.as_ref().map_or("Custom", |icon| &icon.name);
            let shown =
                Folder {
                id,
                name: folder.name.text.text.clone(),
                icon: folder_icon(icon),
                color: folder.color_id,
                links: self.folders.iter().any(|old| old.id == id && old.links),
            };
            match self.folders.iter_mut().find(|folder| folder.id == id) {
                Some(old) => *old = shown,
                None => self.folders.push(shown),
            }
            for chat in &mut self.chats {
                chat.lists.remove(&id);
                let place = chat.lists.get(&ALL).or(chat.lists.get(&ARCHIVE)).copied();
                if let (true, Some((order, _))) = (holds(&folder, chat), place) {
                    chat.lists.insert(id, (order, false));
                }
            }
            cx.notify();
            return;
        };
        let request = async move {
            match id {
                Some(id) => functions::edit_chat_folder(id, folder, client).await?,
                None => functions::create_chat_folder(folder, client).await?,
            };
            Ok(())
        };
        self.attempt(t("own_could_not_save_the_folder"), cx, request);
    }

    fn move_folder(&mut self, id: i32, up: bool, cx: &mut Context<Self>) {
        let Some(ids) = moved(&self.folders, id, up) else { return };
        let main = self.folders.iter().position(|folder| folder.id == ALL).unwrap_or(0);
        // Shown at once; Telegram sends the same order back.
        let place = |folder: &Folder| ids.iter().position(|id| *id == folder.id);
        let all = self.folders.remove(main);
        self.folders.sort_by_key(place);
        self.folders.insert(main, all);
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::reorder_chat_folders(ids, main as i32, client);
            self.attempt(t("own_could_not_move_the"), cx, request);
        }
        cx.notify();
    }

    /// Deletes a folder, and leaves these chats of it.
    pub fn drop_folder(&mut self, id: i32, leave: Vec<i64>, cx: &mut Context<Self>) {
        if self.folders_shown() {
            self.chat_list.shared.dropped.push((id, leave));
            return cx.notify();
        }
        self.drop_folder_now(id, leave, cx)
    }

    pub fn drop_folder_now(&mut self, id: i32, leave: Vec<i64>, cx: &mut Context<Self>) {
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = functions::delete_chat_folder(id, leave, client);
            self.attempt(t("own_could_not_delete_the_folder"), cx, request);
            return;
        }
        self.folders.retain(|folder| folder.id != id);
        for chat in &mut self.chats {
            match leave.contains(&chat.id) {
                true => chat.lists.clear(),
                false => drop(chat.lists.remove(&id)),
            }
        }
        if self.folder == id {
            self.folder = ALL;
        }
        cx.notify();
    }

    /// ChangeSelectedChats: puts chats into a folder or, without `add`, takes
    /// them out. Those that are there already do not count.
    pub fn put_in_folder(&mut self, mut chats: Vec<i64>, id: i32, add: bool, cx: &mut Context<Self>) {
        let name = self.folders.iter().find(|f| f.id == id).map(|f| f.name.clone());
        let name = name.unwrap_or_default();
        chats.retain(|chat| self.chat(*chat).is_some_and(|chat| chat.lists.contains_key(&id) != add));
        let who = match chats.as_slice() {
            [] => return,
            [chat] => self.chat_name(*chat),
            chats => tn("lng_filters_chats_count", chats.len() as i64, &[]),
        };
        let text = if add { "lng_filters_toast_add" } else { "lng_filters_toast_remove" };
        let text = tf(text, &[("chat", &who), ("folder", &name)]);
        let Some(client) = self.client() else {
            for chat in chats {
                let Some(chat) = self.chat_mut(chat) else { continue };
                match add {
                    true => {
                        let place = chat.lists.get(&ALL).copied().unwrap_or((1, false));
                        chat.lists.insert(id, (place.0, false));
                    }
                    false => {
                        chat.lists.remove(&id);
                    }
                }
            }
            return self.notify_user(text, cx);
        };
        cx.spawn(async move |this, cx| {
            let done = async {
                let enums::ChatFolder::ChatFolder(mut folder) = functions::get_chat_folder(id, client).await?;
                put(&mut folder, &chats, add);
                if is_empty(&folder) {
                    let message = t("lng_filters_empty").into();
                    return Err(types::Error { code: 400, message });
                }
                functions::edit_chat_folder(id, folder, client).await?;
                Ok(())
            };
            let done = done.await;
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.notify_user(text, cx),
                Err(error) if this.premium_limit_met(&error.message, cx) => {}
                Err(error) => this.notify_user(tf("own_folder_failed", &[("error", &error.message)]), cx),
            });
        })
        .detach();
    }

    /// The folders a chat can be put into.
    pub fn folder_picker(&self, chat: i64, scale: f32, cx: &mut Context<Self>) -> Div {
        let lists = self.chat(chat).map(|chat| &chat.lists);
        let rows = self.folders.iter().filter(|folder| folder.id != ALL).map(|folder| {
            let id = folder.id;
            let inside = lists.is_some_and(|lists| lists.contains_key(&id));
            row(("to-folder", id as u64))
                .child(icon(folder.icon, c("menuIconFg"), scale))
                .child(div().flex_1().min_w_0().truncate().child(emoji::text(&folder.name)))
                .when(inside, |el| el.child(icon("history_sent", c("windowActiveTextFg"), scale)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.close_dialog(window, cx);
                    this.put_in_folder(vec![chat], id, !inside, cx);
                }))
        });
        let rows: Vec<_> = rows.collect();
        let new = row(("to-folder", 0))
            .text_color(c("lightButtonFg"))
            .child(icon("menu_add", c("lightButtonFg"), scale))
            .child(t("lng_filters_new"))
            .on_click(cx.listener(move |this, _, window, cx| {
                this.new_folder(Some(chat), window, cx)
            }));
        div().child(
            crate::kit::scroll::scrolled(
                "folder-picker-scroll",
                div()
                    .id("folder-picker")
                    .mx(px(-24.))
                    .max_h(px(360.))
                    .overflow_y_scroll()
                    .children(rows)
                    .child(new),
                |bar| bar.solid().edges(),
            ),
        )
    }

    pub fn folder_box(&self, editing: &Editing, scale: f32, cx: &mut Context<Self>) -> Div {
        match editing.page {
            Page::Main => self.folder_page(editing, scale, cx),
            Page::Chats { inside } => self.folder_chats(editing, inside, scale, cx),
        }
    }

    fn folder_page(&self, editing: &Editing, scale: f32, cx: &mut Context<Self>) -> Div {
        let folder = &editing.folder;
        let head = |text: &'static str| {
            div()
                .mt(px(18.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowActiveTextFg"))
                .child(text)
        };
        let rules = |rules: &'static [Rule]| {
            let boxes: Vec<_> = rules
                .iter()
                .map(|(id, label, rule)| {
                    let on = *rule(&mut folder.clone());
                    checkbox(id, t(label).to_string(), on, scale).mt(px(10.)).on_click(cx.listener(
                        move |this, _, _, cx| {
                            if let Some(editing) = this.editing() {
                                let rule = rule(&mut editing.folder);
                                *rule = !*rule;
                            }
                            cx.notify();
                        },
                    ))
                })
                .collect();
            div().children(boxes)
        };
        let (inside, outside) = (rules(&INSIDE), rules(&OUTSIDE));
        // FilterChatsPreview: the chosen chats, each with a cross
        let shown = |inside: bool| {
            let ids: Vec<i64> = match inside {
                true => folder.pinned_chat_ids.iter().chain(&folder.included_chat_ids).copied().collect(),
                false => folder.excluded_chat_ids.clone(),
            };
            let rows = ids.into_iter().filter_map(|id| self.chat(id)).map(|chat| {
                let id = chat.id;
                let cross = div()
                    .id(("folder-chat-drop", id as u64))
                    .flex_none()
                    .p(px(4.))
                    .rounded_full()
                    .cursor_pointer()
                    .hover(|s| s.bg(c("windowBgRipple")))
                    .child(icon("simple_close", c("menuIconFg"), scale))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if let Some(editing) = this.editing() {
                            toggle(&mut editing.folder, id, inside);
                        }
                        cx.notify();
                    }));
                div()
                    .h(px(44.)) // windowFilterSmallItem
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .child(photo_of(chat, self.me, 34., scale))
                    .child(div().flex_1().min_w_0().truncate().child(emoji::text(&self.chat_name(id))))
                    .child(cross)
            });
            div().mt(px(8.)).children(rows.collect::<Vec<_>>())
        };
        let (kept, barred) = (shown(true), shown(false));
        let chats = |key: &'static str, inside: bool| {
            let label = if inside { t("lng_filters_add_chats") } else { t("lng_filters_remove_chats") };
            div()
                .id(key)
                .mt(px(12.))
                .cursor_pointer()
                .text_color(c("lightButtonFg"))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(editing) = this.editing() {
                        editing.page = Page::Chats { inside };
                        let find = editing.find.clone();
                        find.update(cx, |find, cx| find.set("", cx));
                    }
                    cx.notify();
                }))
        };
        let (add, drop) = (chats("folder-inside", true), chats("folder-outside", false));
        let chosen = folder.icon.as_ref().map(|icon| icon.name.as_str());
        let icons = ICONS.iter().map(|name| {
            let on = chosen == Some(*name);
            let color = if on { c("windowActiveTextFg") } else { c("menuIconFg") };
            div()
                .id(*name)
                .w(px(44.))
                .h(px(40.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .when(on, |el| el.bg(c("windowBgOver")))
                .child(icon(folder_icon(name), color, scale))
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(editing) = this.editing() {
                        // A second click leaves the choice to Telegram.
                        let same = editing.folder.icon.as_ref().is_some_and(|i| i.name == *name);
                        let icon = types::ChatFolderIcon { name: name.to_string() };
                        editing.folder.icon = Some(icon).filter(|_| !same);
                    }
                    cx.notify();
                }))
        });
        let icons: Vec<_> = icons.collect();
        let colors = (-1..crate::chats::labels::COLORS).map(|color| {
            let on = folder.color_id == color;
            let fill = match color {
                -1 => c("windowSubTextFg").opacity(0.25),
                color => crate::kit::theme::accent_name(color as usize),
            };
            div()
                .id(("folder-color", (color + 1) as usize))
                .size(px(30.))
                .p(px(3.))
                .rounded_full()
                .border_2()
                .border_color(if on { fill } else { gpui::transparent_black() })
                .cursor_pointer()
                .child(div().size_full().rounded_full().bg(fill))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(editing) = this.editing() {
                        editing.folder.color_id = color;
                    }
                    cx.notify();
                }))
        });
        let colors: Vec<_> = colors.collect();
        div()
            .child(field(&editing.name))
            .child(
                crate::kit::scroll::scrolled(
                    "folder-page-scroll",
                    div()
                        .id("folder-page")
                        .max_h(px(430.))
                        .overflow_y_scroll()
                        .child(head(t("own_included")))
                        .child(inside)
                        .child(add)
                        .child(kept)
                        .child(head(t("own_excluded")))
                        .child(outside)
                        .child(drop)
                        .child(barred)
                        .child(head(t("own_tag_color")))
                        .child(div().mt(px(8.)).flex().gap(px(5.)).children(colors))
                        .child(head(t("own_icon")))
                        .child(div().mt(px(8.)).mx(px(-6.)).flex().flex_wrap().children(icons)),
                    |bar| bar.solid().edges().outside(24.),
                ),
            )
    }

    fn folder_chats(
        &self,
        editing: &Editing,
        inside: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let query = editing.find.read(cx).text().trim().to_lowercase();
        let folder = &editing.folder;
        let chosen = |id: &i64| {
            if inside {
                folder.included_chat_ids.contains(id) || folder.pinned_chat_ids.contains(id)
            } else {
                folder.excluded_chat_ids.contains(id)
            }
        };
        let place = |chat: &Chat| {
            let place = chat.lists.get(&ALL).or(chat.lists.get(&ARCHIVE));
            place.map(|place| place.0)
        };
        let mut chats: Vec<&Chat> = self
            .chats
            .iter()
            .filter(|chat| place(chat).is_some())
            .filter(|chat| self.chat_name(chat.id).to_lowercase().contains(&query))
            .collect();
        chats.sort_by_key(|chat| std::cmp::Reverse(place(chat)));
        let rows = chats.into_iter().map(|chat| {
            let (id, title) = (chat.id, self.chat_name(chat.id));
            row(("folder-chat", id as u64))
                .child(avatar(id, &title, chat.photo.as_ref(), 32.))
                .child(div().flex_1().min_w_0().truncate().child(emoji::text(&title)))
                .when(chosen(&id), |el| {
                    el.child(icon("history_sent", c("windowActiveTextFg"), scale))
                })
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(editing) = this.editing() {
                        toggle(&mut editing.folder, id, inside);
                    }
                    cx.notify();
                }))
        });
        let rows: Vec<_> = rows.collect();
        div().child(div().mx(px(-24.)).child(search(&editing.find))).child(
            crate::kit::scroll::scrolled(
                "folder-chats-scroll",
                div()
                    .id("folder-chats")
                    .mx(px(-24.))
                    .h(px(360.))
                    .overflow_y_scroll()
                    .children(rows),
                |bar| bar.solid().edges(),
            ),
        )
    }
}

/// A row with a photo, a chat or a kind of them, that is chosen from a list
pub fn row(id: (&'static str, u64)) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(24.))
        .py(px(6.))
        .min_h(px(40.))
        .cursor_pointer()
        .hover(|s| s.bg(c("windowBgOver")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_chat_is_either_inside_or_outside() {
        let mut folder = blank();
        assert!(is_empty(&folder));
        toggle(&mut folder, 5, true);
        assert!(!is_empty(&folder) && folder.included_chat_ids == [5]);
        toggle(&mut folder, 5, false);
        assert!(is_empty(&folder) && folder.excluded_chat_ids == [5]);
        toggle(&mut folder, 5, false);
        assert!(folder.excluded_chat_ids.is_empty());
        folder.pinned_chat_ids.push(7);
        assert!(!is_empty(&folder));
        toggle(&mut folder, 7, true);
        assert!(is_empty(&folder));
    }

    #[test]
    fn several_chats_go_into_a_folder_and_out() {
        let mut folder = blank();
        folder.pinned_chat_ids = vec![1, 2];
        folder.excluded_chat_ids = vec![3];
        put(&mut folder, &[1, 3, 4], true);
        assert_eq!((&folder.pinned_chat_ids[..], &folder.included_chat_ids[..]), (&[2][..], &[1, 3, 4][..]));
        assert!(folder.excluded_chat_ids.is_empty());
        put(&mut folder, &[1, 2], false);
        // Nothing else would bring them back, so nothing has to keep them out.
        assert!(folder.excluded_chat_ids.is_empty() && folder.included_chat_ids == [3, 4]);
        folder.include_groups = true;
        put(&mut folder, &[3], false);
        assert_eq!(folder.excluded_chat_ids, [3]);
    }

    #[test]
    fn folders_move_around_all_chats() {
        let folder = |id| Folder { id, name: String::new(), icon: "", color: -1, links: false };
        let folders = [folder(ALL), folder(1), folder(2), folder(3)];
        assert_eq!(moved(&folders, 2, true), Some(vec![2, 1, 3]));
        assert_eq!(moved(&folders, 2, false), Some(vec![1, 3, 2]));
        assert_eq!(moved(&folders, 1, true), None);
        assert_eq!(moved(&folders, 3, false), None);
        assert_eq!(moved(&folders, ALL, true), None);
    }

    #[test]
    fn rules_choose_chats() {
        let mut chat = Chat::new(1, ChatKind::Group, "Группа");
        let mut folder = blank();
        folder.include_groups = true;
        assert!(holds(&folder, &chat));
        folder.exclude_read = true;
        assert!(!holds(&folder, &chat));
        chat.unread = 1;
        assert!(holds(&folder, &chat));
        folder.excluded_chat_ids.push(1);
        assert!(!holds(&folder, &chat));
    }
}
