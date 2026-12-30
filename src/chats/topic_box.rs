//! The box with the name and the icon of a topic: edit_forum_topic_box.cpp

use crate::{
    chats::{
        forum::{Topic, topic_icon},
        secret::Ask,
    },
    kit::{anim, boxes::Dialog, input::TextInput, lang::t, theme::c},
    telegram::model::{DEMO_EMOJI, Reaction, ReactionKind},
    ui::Rustgram,
};
use gpui::{Context, Div, Entity, Focusable, Window, div, prelude::*, px};
use tdlib_rs::{enums, functions, types};

/// ForumTopicColorIds
const COLORS: [i32; 6] = [0x6FB9F0, 0xFFD67E, 0xCB86DB, 0x8EEE98, 0xFF93B2, 0xFB6F5F];

/// What is in the box
pub struct Edit {
    chat: i64,
    /// None makes a new topic
    id: Option<i32>,
    name: Entity<TextInput>,
    color: i32,
    /// The custom emoji, or zero for the bubble with the letter
    emoji: i64,
}

/// ChooseNextColorId
// ponytail: they go in turn, where Telegram takes them at random.
fn next_color(now: i32) -> i32 {
    let at = COLORS.iter().position(|color| *color == now).map_or(0, |at| at + 1);
    COLORS[at % COLORS.len()]
}

impl Rustgram {
    pub fn topic_ask(&mut self, chat: i64, id: Option<i32>, window: &mut Window, cx: &mut Context<Self>) {
        self.forums.menu = None;
        let known = id.and_then(|id| self.forums.topic(chat, id));
        let (name, color, emoji) =
            known.map_or((String::new(), next_color(0), 0), |topic| (topic.name.clone(), topic.color, topic.emoji));
        let name = self.box_field(t("lng_forum_topic_title"), &name, window, cx);
        self.topic_box_open(Edit { chat, id, name, color, emoji }, window, cx);
        if !self.forums.icons.is_empty() {
            return;
        }
        let Some(client) = self.client() else {
            self.forums.icons = vec![DEMO_EMOJI];
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(enums::Stickers::Stickers(found)) = functions::get_forum_topic_default_icons(client).await else {
                return;
            };
            let ids = found.stickers.iter().filter_map(|sticker| match &sticker.full_type {
                enums::StickerFullType::CustomEmoji(kind) => Some(kind.custom_emoji_id),
                _ => None,
            });
            let ids: Vec<i64> = ids.collect();
            let _ = this.update(cx, |this, cx| {
                let icons = ids.iter().map(|id| Reaction { kind: ReactionKind::Custom(*id), count: 0, chosen: false });
                this.want_custom(&icons.collect::<Vec<_>>(), cx);
                this.forums.icons = ids;
                cx.notify();
            });
        })
        .detach();
    }

    fn topic_box_open(&mut self, edit: Edit, window: &mut Window, cx: &mut Context<Self>) {
        let field = edit.name.focus_handle(cx);
        self.forums.edit = Some(edit);
        self.ask(Dialog::Secret(Ask::Topic), window, cx);
        window.focus(&field, cx);
    }

    /// The title of the box, what is in it, and its button
    pub fn topic_box(&self, cx: &mut Context<Self>) -> (&'static str, Div, &'static str) {
        let Some(edit) = &self.forums.edit else { return ("", div(), "") };
        let name = edit.name.read(cx).text().trim().to_string();
        let picture = |emoji: i64| {
            let own = self.topic_emoji(emoji, 26., self.chat_list.scale);
            topic_icon(&Topic::looks(&name, edit.color, emoji), own, &self.custom, false, 26.)
        };
        // Only the bubble of a new topic takes another colour.
        let colors = edit.id.is_none() && edit.emoji == 0;
        let icon = div()
            .id("topic-color")
            .flex_none()
            .when(colors, |el| {
                el.cursor_pointer().on_click(cx.listener(|this, _, _, cx| {
                    if let Some(edit) = &mut this.forums.edit {
                        edit.color = next_color(edit.color);
                    }
                    cx.notify();
                }))
            })
            .child(picture(edit.emoji));
        let field = div()
            .flex_1()
            .min_w_0()
            .pb(px(6.))
            .border_b_2()
            .border_color(c("activeLineFg"))
            .child(edit.name.clone());
        let cells = std::iter::once(0).chain(self.forums.icons.iter().copied()).enumerate().map(|(at, emoji)| {
            div()
                .id(("topic-icon", at))
                .relative()
                .size(px(39.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .when(emoji == edit.emoji, |el| el.bg(c("windowBgOver")))
                .child(anim::ripple_of("ripple", anim::Shape::Rounded(8.), "windowBgRipple"))
                .child(picture(emoji))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(edit) = &mut this.forums.edit {
                        edit.emoji = emoji;
                    }
                    cx.notify();
                }))
        });
        let body = div()
            .child(div().flex().items_center().gap(px(20.)).child(icon).child(field))
            .child(
                div()
                    .mt(px(18.))
                    .mx(px(-24.))
                    .px(px(24.))
                    .py(px(8.))
                    .bg(c("boxDividerBg"))
                    .text_color(c("windowSubTextFg"))
                    .child(t("lng_forum_choose_title_and_icon")),
            )
            .child(
                crate::kit::scroll::scrolled(
                    "topic-icons-scroll",
                    div()
                        .id("topic-icons")
                        .mt(px(8.))
                        .mx(px(-10.))
                        .max_h(px(235.))
                        .overflow_y_scroll()
                        .flex()
                        .flex_wrap()
                        .children(cells),
                    |bar| bar.solid().edges().outside(14.),
                ),
            );
        match edit.id {
            None => (t("lng_forum_topic_new"), body, t("lng_create_group_create")),
            Some(_) => (t("lng_forum_topic_edit"), body, t("lng_settings_save")),
        }
    }

    // ponytail: the topic is made at once and is opened empty. Telegram makes
    // it with the first message, which the composer would have to know of.
    pub fn topic_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = self.forums.edit.take() else { return };
        let name = edit.name.read(cx).text().trim().to_string();
        if name.is_empty() {
            return self.topic_box_open(edit, window, cx);
        }
        let Edit { chat, id, color, emoji, .. } = edit;
        let Some(client) = self.client() else {
            let id = self.forums.make_up(chat, id, name, color);
            if let Some(topic) = self.forums.topic_mut(chat, id) {
                topic.emoji = emoji;
            }
            return self.open_topic(chat, id, 0, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let done = match id {
                Some(id) => functions::edit_forum_topic(chat, id, name, true, emoji, client).await.map(|_| id),
                None => {
                    let icon = types::ForumTopicIcon { color, custom_emoji_id: emoji };
                    let made = functions::create_forum_topic(chat, name, false, icon, client).await;
                    made.map(|enums::ForumTopicInfo::ForumTopicInfo(made)| made.forum_topic_id)
                }
            };
            let _ = this.update_in(cx, |this, window, cx| match done {
                Ok(topic) => {
                    this.refresh_topic(chat, topic, cx);
                    if id.is_none() {
                        this.open_topic(chat, topic, 0, window, cx);
                    }
                }
                Err(error) if error.message == "TOPIC_NOT_MODIFIED" => {}
                Err(error) => this.notify_user(format!("{}: {}", t("own_topic_failed"), error.message), cx),
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn colours_go_in_a_circle() {
        let mut seen = vec![next_color(0)];
        while seen.len() < COLORS.len() {
            seen.push(next_color(seen[seen.len() - 1]));
        }
        assert_eq!((seen.as_slice(), next_color(seen[5])), (COLORS.as_slice(), COLORS[0]));
    }
}
