//! Labels of folders on chats, and the search over posts of all channels, which
//! Telegram gives only a few times a day.

use crate::{
    kit::emoji,
    telegram::model::{ALL, ARCHIVE, Chat, plural},
    kit::theme::{self, c},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, Div, FontWeight, div, prelude::*, px};
use tdlib_rs::{enums, functions, types};

/// The colors a folder can have
pub const COLORS: i32 = 7;

impl Rustgram {
    /// Names and colors of the other folders with a chat.
    pub fn folder_marks(&self, chat: &Chat) -> Vec<(String, i32)> {
        if !self.folder_tags || self.folder == ARCHIVE {
            return Vec::new();
        }
        self.folders
            .iter()
            .filter(|folder| folder.id != ALL && folder.id != self.folder && folder.color >= 0)
            .filter(|folder| chat.lists.contains_key(&folder.id))
            .map(|folder| (folder.name.clone(), folder.color))
            .collect()
    }

    pub fn turn_folder_tags(&mut self, cx: &mut Context<Self>) {
        let on = !self.folder_tags;
        cx.notify();
        match self.client() {
            // Telegram tells when it has changed; without Premium it refuses.
            Some(client) => {
                let request = functions::toggle_chat_folder_tags(on, client);
                self.attempt("Метки не включились, для них нужен Telegram Premium", cx, request);
            }
            None => self.folder_tags = on,
        }
    }

    pub fn load_post_limits(&mut self, number: u64, cx: &mut Context<Self>) {
        let query = self.global.query.clone();
        let Some(client) = self.client() else {
            self.global.limits = Some(types::PublicPostSearchLimits {
                daily_free_query_count: 10,
                remaining_free_query_count: 7,
                next_free_query_in: 0,
                star_count: 10,
                is_current_query_free: false,
            });
            return;
        };
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(crate::search::global::PAUSE).await;
            let current = this.update(cx, |this, _| this.global.number == number);
            if !current.unwrap_or(false) {
                return;
            }
            let limits = functions::get_public_post_search_limits(query, client).await;
            let _ = this.update(cx, |this, cx| {
                if let Ok(enums::PublicPostSearchLimits::PublicPostSearchLimits(limits)) = limits
                    && this.global.number == number
                {
                    this.global.limits = Some(limits);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The button that begins the search over posts.
    pub fn posts_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let limits = self.global.limits.as_ref();
        let may = limits.is_none_or(may_search);
        let note = limits.map_or(String::new(), limit_words);
        div()
            .flex_none()
            .px(px(14.))
            .py(px(16.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(10.))
            .text_color(c("windowSubTextFg"))
            .text_center()
            .child(crate::kit::lang::t("lng_posts_start"))
            .when(may && !self.global.query.is_empty(), |el| {
                el.child(
                    div()
                        .id("find-posts")
                        .max_w_full()
                        .px(px(18.))
                        .py(px(8.))
                        .rounded(px(17.))
                        .truncate()
                        .cursor_pointer()
                        .bg(c("windowBgActive"))
                        .text_color(c("windowFgActive"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(emoji::text(&format!("Найти «{}»", self.global.query)))
                        .on_click(cx.listener(|this, _, _, cx| this.find_posts(cx))),
                )
            })
            .child(note)
            .into_any_element()
    }
}

fn may_search(limits: &types::PublicPostSearchLimits) -> bool {
    limits.is_current_query_free || limits.remaining_free_query_count > 0
}

fn limit_words(limits: &types::PublicPostSearchLimits) -> String {
    let left = limits.remaining_free_query_count;
    if limits.is_current_query_free {
        "Этот поиск не считается".into()
    } else if left > 0 {
        let word = plural(left, ["бесплатный поиск", "бесплатных поиска", "бесплатных поисков"]);
        format!("На сегодня: {left} {word}")
    } else {
        let hours = (limits.next_free_query_in + 3599) / 3600;
        let word = plural(hours, ["час", "часа", "часов"]);
        format!("Бесплатные поиски закончились. Следующий будет через {hours} {word}.")
    }
}

/// The labels of folders under the words of a chat in the list, at tagTop.
/// As many as fit into `room` are shown, and then how many more there are.
pub fn labels(marks: Vec<(String, i32)>, active: bool, top: f32, room: f32) -> Option<Div> {
    if marks.is_empty() {
        return None;
    }
    // ChatsFilterTag: font(10px), three spaces of room, a radius of a third
    let width = |name: &str| name.chars().count() as f32 * 6.5 + 8.;
    let label = |name: String, color: gpui::Hsla| {
        let (bg, fg) = match active {
            true => (c("dialogsTextFgActive"), c("dialogsBgActive")),
            false => (color.opacity(0.15), color),
        };
        div()
            .flex_none()
            .h(px(14.))
            .px(px(4.))
            .rounded(px(14. / 3.))
            .bg(bg)
            .text_color(fg)
            .text_size(px(10.))
            .line_height(px(14.))
            .whitespace_nowrap()
            .child(emoji::text(&name))
    };
    let total = marks.len();
    let mut left = room - 5.; // dialogsUnreadPadding
    let mut shown = Vec::new();
    for (name, color) in marks {
        let name = name.to_uppercase();
        // dialogRowFilterTagSkip
        left -= width(&name) + 4.;
        if left < 0. {
            break;
        }
        shown.push(label(name, theme::accent_name(color as usize)));
    }
    if shown.len() < total {
        // colorIndexBlue
        shown.push(label(format!("+{}", total - shown.len()), theme::accent_name(4)));
    }
    Some(div().absolute().left(px(68.)).top(px(top)).flex().gap(px(4.)).children(shown))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn searches_run_out() {
        let mut limits = types::PublicPostSearchLimits {
            daily_free_query_count: 10,
            remaining_free_query_count: 2,
            next_free_query_in: 7300,
            star_count: 10,
            is_current_query_free: false,
        };
        assert!(may_search(&limits));
        assert_eq!(limit_words(&limits), "На сегодня: 2 бесплатных поиска");
        limits.remaining_free_query_count = 0;
        assert!(!may_search(&limits) && limit_words(&limits).contains("через 3 часа"));
        limits.is_current_query_free = true;
        assert!(may_search(&limits));
    }
}
