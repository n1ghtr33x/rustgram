//! What is about the archive as a whole: its menu, its settings and what it
//! is for. window_peer_menu.cpp (fillArchiveActions), settings_advanced.cpp
//! (ArchiveSettingsBox) and about_box.cpp (ArchiveHintBox).

use crate::{
    app::rooms::room_item,
    chats::secret::Ask,
    kit::{
        boxes::Dialog,
        icons::icon,
        lang::{t, tf},
        theme::c,
    },
    settings::window::{head, note, toggle},
    telegram::model::ARCHIVE,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, Pixels, Point, Stateful, Window, div,
    prelude::*, px,
};
use tdlib_rs::{enums, functions, types::ArchiveChatListSettings as Rules};

/// The boxes that the menu leads to
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page {
    Settings,
    Hint,
}

/// What the account has set about its archive, once it is known
#[derive(Default)]
pub struct Kept {
    pub rules: Option<Rules>,
    /// Chats of strangers may be sent there: Telegram allows it to some.
    pub strangers: bool,
}

impl Rustgram {
    /// The right button on what leads to the archive opens its menu.
    pub fn archive_right_click(&self, place: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        place.on_mouse_down(
            MouseButton::Right,
            cx.listener(|this, event: &MouseDownEvent, _, cx| {
                this.chat_list.archive_menu = Some((super::list::Menu::Archive, event.position));
                cx.notify();
            }),
        )
    }

    pub fn archive_actions(&self, at: Point<Pixels>, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let (folded, aside) = (self.layout.archive_folded, self.layout.archive_in_menu);
        let mut items = Vec::new();
        items.push(room_item("archive-window", scale).on_click(cx.listener(|this, _, window, cx| {
            this.chat_list.archive_menu = None;
            this.room_ask(crate::app::rooms::Kind::Archive, window, cx)
        })));
        if !aside {
            let (name, words) = match folded {
                true => ("menu_expand", t("lng_context_archive_expand")),
                false => ("menu_collapse", t("lng_context_archive_collapse")),
            };
            items.push(menu_item("archive-fold", name, words, scale).on_click(cx.listener(move |this, _, _, cx| {
                this.chat_list.archive_menu = None;
                this.change_layout(|layout| layout.archive_folded = !folded, cx);
            })));
        }
        let (name, words) = match aside {
            true => ("menu_move_from_menu", t("lng_context_archive_to_list")),
            false => ("menu_move_to_menu", t("lng_context_archive_to_menu")),
        };
        items.push(menu_item("archive-place", name, words, scale).on_click(cx.listener(move |this, _, _, cx| {
            this.chat_list.archive_menu = None;
            this.change_layout(|layout| layout.archive_in_menu = !aside, cx);
            if !aside {
                this.notify_user(t("lng_context_archive_to_menu_info").into(), cx);
            }
        })));
        if self.unread_in(ARCHIVE).0 > 0 {
            let words = t("lng_context_mark_read_all");
            items.push(menu_item("archive-read", "menu_read", words, scale).on_click(cx.listener(
                |this, _, window, cx| {
                    this.chat_list.archive_menu = None;
                    this.ask_read_all(ARCHIVE, window, cx);
                },
            )));
        }
        for (id, name, words, page) in [
            ("archive-settings", "menu_manage", t("lng_context_archive_settings"), Page::Settings),
            ("archive-hint", "menu_faq", t("lng_context_archive_how_does_it_work"), Page::Hint),
        ] {
            let item = menu_item(id, name, words, scale);
            // A line stands before the first of them.
            let item = item.when(page == Page::Settings, |el| {
                el.mt(px(11.)).child(div().absolute().left_0().right_0().top(px(-6.)).h(px(1.)).bg(c("menuSeparatorFg")))
            });
            items.push(item.on_click(cx.listener(move |this, _, window, cx| this.archive_open(page, window, cx))));
        }
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.chat_list.archive_menu = None;
            cx.notify();
        });
        popup(at, items, close)
    }

    pub fn archive_open(&mut self, page: Page, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_list.archive_menu = None;
        self.ask(Dialog::Secret(Ask::Archive(page)), window, cx);
        self.archive_load(cx);
    }

    /// PreloadArchiveSettings
    pub fn archive_load(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        let Some(client) = self.client() else {
            let kept = &mut self.chat_list.archive;
            kept.rules.get_or_insert_default();
            kept.strangers = true;
            return;
        };
        cx.spawn(async move |this, cx| {
            let name = "can_archive_and_mute_new_chats_from_unknown_users".to_string();
            let may = functions::get_option(name, client).await;
            let strangers = matches!(may, Ok(enums::OptionValue::Boolean(may)) if may.value);
            let found = functions::get_archive_chat_list_settings(client).await;
            let _ = this.update(cx, |this, cx| {
                if this.client() != Some(client) {
                    return;
                }
                match found {
                    Ok(enums::ArchiveChatListSettings::ArchiveChatListSettings(rules)) => {
                        this.chat_list.archive = Kept { rules: Some(rules), strangers };
                    }
                    Err(error) => this.notify_user(error.message, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sets a rule at once, and takes it back when Telegram does not agree.
    pub fn archive_rule(&mut self, change: impl FnOnce(&mut Rules), cx: &mut Context<Self>) {
        let Some(rules) = &mut self.chat_list.archive.rules else { return };
        change(rules);
        let new = rules.clone();
        cx.notify();
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            if let Err(error) = functions::set_archive_chat_list_settings(new, client).await {
                let _ = this.update(cx, |this, cx| {
                    // Something else may have been changed meanwhile.
                    this.archive_load(cx);
                    this.notify_user(format!("{}: {}", t("own_settings_failed"), error.message), cx);
                });
            }
        })
        .detach();
    }

    /// The title, the text and the button of a box about the archive
    pub fn archive_box(&self, page: Page, cx: &mut Context<Self>) -> (&'static str, Div) {
        let rules = self.chat_list.archive.rules.as_ref();
        if page == Page::Hint {
            return (t("lng_archive_hint_title"), self.archive_hint(rules, cx));
        }
        // The rows of the settings have margins of their own.
        let body = div().mx(px(-22.));
        let Some(rules) = rules else {
            return (t("lng_settings_archive_title"), body.child(note(t("lng_contacts_loading"))));
        };
        let (unmuted, folders) = (rules.keep_unmuted_chats_archived, rules.keep_chats_from_folders_archived);
        let strangers = rules.archive_and_mute_new_chats_from_unknown_users;
        let always = t("lng_settings_always_in_archive");
        let body = body
            .child(head(t("lng_settings_unmuted_chats")))
            .child(toggle("archive-unmuted", always, unmuted).on_click(cx.listener(move |this, _, _, cx| {
                this.archive_rule(|rules| rules.keep_unmuted_chats_archived = !unmuted, cx)
            })))
            .child(note(t("lng_settings_unmuted_chats_about")))
            .when(!unmuted, |el| {
                let row = toggle("archive-folders", always, folders);
                el.child(head(t("lng_settings_chats_from_folders")))
                    .child(row.on_click(cx.listener(move |this, _, _, cx| {
                        this.archive_rule(|rules| rules.keep_chats_from_folders_archived = !folders, cx)
                    })))
                    .child(note(t("lng_settings_chats_from_folders_about")))
            })
            .when(self.chat_list.archive.strangers, |el| {
                let row = toggle("archive-strangers", t("lng_settings_auto_archive"), strangers);
                el.child(head(t("lng_settings_new_unknown")))
                    .child(row.on_click(cx.listener(move |this, _, _, cx| {
                        this.archive_rule(|r| r.archive_and_mute_new_chats_from_unknown_users = !strangers, cx)
                    })))
                    .child(note(t("lng_settings_auto_archive_about")))
            });
        (t("lng_settings_archive_title"), body)
    }

    fn archive_hint(&self, rules: Option<&Rules>, cx: &mut Context<Self>) -> Div {
        let stays = rules.is_some_and(|rules| rules.keep_unmuted_chats_archived);
        let about = if stays { "lng_archive_hint_about" } else { "lng_archive_hint_about_unmuted" };
        // ponytail: the link stands under the text and not at its end; there
        // it needs a text whose parts can be pressed.
        let link = div()
            .id("archive-hint-link")
            .cursor_pointer()
            .text_color(c("windowActiveTextFg"))
            .hover(|s| s.underline())
            .child(tf("lng_archive_hint_about_link", &[("emoji", "›")]))
            .on_click(cx.listener(|this, _, window, cx| {
                this.close_dialog(window, cx);
                this.archive_open(Page::Settings, window, cx);
            }));
        let scale = self.chat_list.scale;
        let photo = div()
            .size(px(80.))
            .rounded_full()
            .bg(c("activeButtonBg"))
            .flex()
            .items_center()
            .justify_center()
            .child(icon("menu_archive", c("activeButtonFg"), scale * 2.).size(px(40.)));
        let parts = [
            ("menu_archive", "lng_archive_hint_section_1", "lng_archive_hint_section_1_info"),
            ("menu_stealth", "lng_archive_hint_section_2", "lng_archive_hint_section_2_info"),
            ("menu_stories_saved_section", "lng_archive_hint_section_3", "lng_archive_hint_section_3_info"),
        ];
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(14.))
            .child(photo)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .text_center()
                    .child(tf(about, &[("link", "")]))
                    .child(link),
            )
            .children(parts.map(|(name, title, info)| {
                let text = div()
                    .flex_1()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(t(title)))
                    .child(div().mt(px(4.)).text_color(c("windowSubTextFg")).child(t(info)));
                div().w_full().flex().gap(px(16.)).child(icon(name, c("menuIconFg"), scale)).child(text)
            }))
    }
}
