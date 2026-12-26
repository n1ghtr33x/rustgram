//! Labels of folders on chats, and the search over posts of all channels, which
//! Telegram gives only a few times a day.

use crate::{
    kit::emoji,
    telegram::model::{ALL, ARCHIVE, Chat, plural},
    kit::theme::{self, c},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, Div, FontWeight, Stateful, div, prelude::*, px};
use tdlib_rs::{enums, functions, types};

/// What a label adds to the height of a chat in the list
const ROOM: f32 = 19.;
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
            .child("Поиск по постам всех открытых каналов")
            .when(may, |el| {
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

/// Puts labels under the words of a chat in the list.
pub fn labelled(row: Stateful<Div>, marks: Vec<(String, i32)>, height: f32) -> Stateful<Div> {
    if marks.is_empty() {
        return row;
    }
    let marks = marks.into_iter().map(|(name, color)| {
        let color = theme::accent_name(color as usize);
        div()
            .flex_none()
            .max_w(px(120.))
            .truncate()
            .px(px(5.))
            .rounded(px(4.))
            .bg(color.opacity(0.15))
            .text_color(color)
            .text_size(px(10.))
            .line_height(px(15.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(emoji::text(&name.to_uppercase()))
    });
    row.h(px(height + ROOM)).child(
        div()
            .absolute()
            .left(px(68.))
            .right(px(10.))
            .top(px(height - 5.))
            .flex()
            .gap(px(4.))
            .overflow_hidden()
            .children(marks),
    )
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
