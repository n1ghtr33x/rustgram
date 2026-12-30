//! What is above the results of the search on the left: the tabs with chats,
//! channels, posts and media, and the chat that the search is limited to.
//! dialogs_suggestions.cpp, chat_search_in.cpp

use crate::{
    chats::rows::photo_of,
    kit::{
        anim, emoji,
        icons::icon,
        lang::t,
        theme::c,
    },
    search::filters::Kind,
    telegram::model::{Chat, ChatKind},
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, MouseButton, Stateful, Window, div, prelude::*, px};
use tdlib_rs::{enums, functions};

/// Suggestions::Tab. The mini apps have none yet.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Tab {
    Chats,
    Channels,
    Posts,
    Media(Kind),
    /// Not a tab but the way to the list of them, which has a page of its own
    Downloads,
}

impl Tab {
    const ALL: [Self; 10] = [
        Self::Chats,
        Self::Channels,
        Self::Posts,
        Self::Media(Kind::Photo),
        Self::Media(Kind::Video),
        Self::Downloads,
        Self::Media(Kind::Link),
        Self::Media(Kind::File),
        Self::Media(Kind::Music),
        Self::Media(Kind::Voice),
    ];

    fn label(self) -> &'static str {
        t(match self {
            Self::Chats | Self::Media(Kind::Any) => "lng_recent_chats",
            Self::Channels => "lng_recent_channels",
            Self::Posts => "lng_recent_posts",
            Self::Downloads => "lng_all_downloads",
            Self::Media(Kind::Photo) => "lng_all_photos",
            Self::Media(Kind::Video) => "lng_all_videos",
            Self::Media(Kind::Link) => "lng_all_links",
            Self::Media(Kind::File) => "lng_all_files",
            Self::Media(Kind::Music) => "lng_all_music",
            Self::Media(Kind::Voice) => "lng_all_voice",
        })
    }
}

impl Rustgram {
    /// The tab that the search is at
    pub fn search_tab(&self) -> Tab {
        let global = &self.global;
        match global.filters.kind {
            _ if global.channels => Tab::Channels,
            _ if global.posts => Tab::Posts,
            Kind::Any => Tab::Chats,
            kind => Tab::Media(kind),
        }
    }

    /// Whether the search is at another tab than the chats, or in one chat
    pub fn search_elsewhere(&self) -> bool {
        self.global.inside.is_some() || self.search_tab() != Tab::Chats
    }

    /// Whether something is searched for, by a text or by a tab
    pub fn searching(&self, cx: &Context<Self>) -> bool {
        self.search_elsewhere() || !self.search.read(cx).text().trim().is_empty()
    }

    /// The chats that are found: those of the user, then what Telegram knows
    pub fn found_chats(&self, cx: &Context<Self>) -> Vec<&Chat> {
        let global = &self.global;
        // Only messages have a kind and a time, and are inside of a chat.
        if global.posts || global.inside.is_some() || global.filters.active() {
            return Vec::new();
        }
        let query = self.search.read(cx).text().trim();
        if global.channels {
            let lists = |chat: &&Chat| chat.kind == ChatKind::Channel && !chat.lists.is_empty();
            if !query.is_empty() {
                return self.chats_in(self.folder, query).into_iter().filter(lists).collect();
            }
            let mut own: Vec<&Chat> = self.chats.iter().filter(lists).collect();
            own.sort_by_key(|chat| std::cmp::Reverse(chat.lists.values().map(|(order, _)| *order).max()));
            return own;
        }
        let mut chats = self.chats_in(self.folder, query);
        let shown: Vec<i64> = chats.iter().map(|chat| chat.id).collect();
        chats.extend(self.more_known(&shown).into_iter().filter_map(|id| self.chat(id)));
        chats
    }

    fn search_to(&mut self, tab: Tab, window: &mut Window, cx: &mut Context<Self>) {
        if tab == Tab::Downloads {
            return self.open_downloads(window, cx);
        }
        let global = &mut self.global;
        (global.channels, global.posts) = (tab == Tab::Channels, tab == Tab::Posts);
        global.filters.kind = if let Tab::Media(kind) = tab { kind } else { Kind::Any };
        if tab == Tab::Channels {
            self.load_advised(cx);
        }
        self.chat_list.scroll.set_offset(Default::default());
        self.search_everywhere(cx);
        cx.notify();
    }

    /// Back to the tab of the chats and to all of them. Tells whether the
    /// search was elsewhere.
    pub fn search_tab_reset(&mut self, cx: &mut Context<Self>) -> bool {
        let elsewhere = self.search_elsewhere();
        if elsewhere {
            let global = &mut self.global;
            (global.channels, global.posts, global.inside) = (false, false, None);
            global.filters.kind = Kind::Any;
            self.search_everywhere(cx);
            cx.notify();
        }
        elsewhere
    }

    /// _tabs of Suggestions
    pub fn search_tabs(&self, cx: &mut Context<Self>) -> Stateful<Div> {
        let now = self.search_tab();
        let tabs = Tab::ALL.into_iter().enumerate().map(|(at, tab)| {
            let on = tab == now;
            div()
                .id(("search-tab", at))
                .relative()
                .flex_none()
                .h(px(33.))
                .px(px(9.))
                .flex()
                .items_center()
                .cursor_pointer()
                .whitespace_nowrap()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(if on { "lightButtonFg" } else { "windowSubTextFg" }))
                .child(anim::ripple_of("ripple", anim::Shape::Rect, if on { "lightButtonBgOver" } else { "windowBgOver" }))
                .child(tab.label())
                .child(
                    anim::tab_line("search-tabs", at as u64, on, "lightButtonFg")
                        .absolute()
                        .left(px(9.))
                        .right(px(9.))
                        .bottom_0()
                        .h(px(3.)),
                )
                // The search field keeps the focus, or the search would end.
                .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                .on_click(cx.listener(move |this, _, window, cx| this.search_to(tab, window, cx)))
        });
        let tabs: Vec<_> = tabs.collect();
        div()
            .id("search-tabs")
            .flex_none()
            .w_full()
            .flex()
            .overflow_x_scroll()
            .border_b_1()
            .border_color(c("shadowFg"))
            .children(tabs)
    }

    // One chat

    /// The search goes on in one chat only: searchInChat.
    pub fn search_in_chat(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.recent = self.recent.closed();
        let kind = self.global.filters.kind;
        (self.global.channels, self.global.posts, self.global.inside) = (false, false, Some(chat));
        self.global.filters = Default::default();
        self.global.filters.kind = kind;
        self.chat_list.scroll.set_offset(Default::default());
        self.search_everywhere(cx);
        window.focus(&gpui::Focusable::focus_handle(&self.search, cx), cx);
        cx.notify();
    }

    /// _in of ChatSearchIn, with the cross that ends it
    pub fn search_in_plate(&self, scale: f32, cx: &mut Context<Self>) -> Option<Div> {
        let chat = self.chat(self.global.inside?)?;
        Some(
            div()
                .flex_none()
                .h(px(38.)) // dialogsSearchInHeight
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(10.))
                .bg(c("dialogsBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(photo_of(chat, self.me, 28., scale))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowBoldFg"))
                        .child(emoji::text(&chat.title)),
                )
                .child(
                    div()
                        .id("search-in-cancel")
                        .flex_none()
                        .size(px(28.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icon("simple_close", c("dialogsMenuIconFg"), scale))
                        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.global.inside = None;
                            this.search_everywhere(cx);
                            cx.notify();
                        })),
                ),
        )
    }

    // Channels

    fn load_advised(&mut self, cx: &mut Context<Self>) {
        if self.global.advised.is_some() {
            return;
        }
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let Ok(enums::Chats::Chats(found)) = functions::get_recommended_chats(client).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.global.advised = Some(found.chat_ids);
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tabs_have_names() {
        for tab in Tab::ALL {
            assert!(!tab.label().is_empty() && !tab.label().starts_with("lng_"));
        }
    }
}
