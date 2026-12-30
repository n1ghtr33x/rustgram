//! Tags of «Избранное»: reactions on the user's own notes, by which they are found.

use crate::{
    settings::account::Step,
    kit::emoji,
    kit::lang::t,
    telegram::model::{Message, Reaction, ReactionKind},
    kit::theme::c,
    ui::{Rustgram, menu_item, popup},
};
use gpui::{AnyElement, Context, MouseButton, Pixels, Point, Stateful, Div, div, prelude::*, px};
use tdlib_rs::{
    enums::{ReactionType, SavedMessagesTags},
    functions, types,
};

/// Letters in the name of a tag
pub const LONGEST: usize = 12;

#[derive(Clone, Debug, PartialEq)]
pub struct Tag {
    pub kind: ReactionKind,
    pub label: String,
    pub count: i32,
}

fn known(tag: &types::SavedMessagesTag) -> Option<Tag> {
    let kind = match &tag.tag {
        ReactionType::Emoji(emoji) => ReactionKind::Emoji(emoji.emoji.clone()),
        ReactionType::CustomEmoji(custom) => ReactionKind::Custom(custom.custom_emoji_id),
        ReactionType::Paid => return None,
    };
    (tag.count > 0).then(|| Tag { kind, label: tag.label.clone(), count: tag.count })
}

/// The tags of some messages, the most used first
fn count<'a>(messages: impl Iterator<Item = &'a Message>) -> Vec<Tag> {
    let mut tags: Vec<Tag> = Vec::new();
    for reaction in messages.flat_map(|message| &message.reactions) {
        match tags.iter_mut().find(|tag| tag.kind == reaction.kind) {
            Some(tag) => tag.count += 1,
            None => {
                let kind = reaction.kind.clone();
                tags.push(Tag { kind, label: String::new(), count: 1 });
            }
        }
    }
    tags.sort_by_key(|tag| std::cmp::Reverse(tag.count));
    tags
}

impl Rustgram {
    /// The open part of «Избранное», or zero for all of it
    pub fn tag_part(&self) -> i64 {
        self.thread.as_ref().filter(|thread| thread.saved).map_or(0, |thread| thread.root)
    }

    pub fn load_tags(&mut self, cx: &mut Context<Self>) {
        if self.selected != Some(self.me) {
            return;
        }
        let Some(client) = self.client() else {
            let names: Vec<Tag> = std::mem::take(&mut self.finder.tags);
            let mut tags = self.chat(self.me).map(|chat| count(chat.messages.iter()));
            for tag in tags.iter_mut().flatten() {
                if let Some(old) = names.iter().find(|old| old.kind == tag.kind) {
                    tag.label = old.label.clone();
                }
            }
            self.finder.tags = tags.unwrap_or_default();
            return cx.notify();
        };
        let part = self.tag_part();
        cx.spawn(async move |this, cx| {
            let found = functions::get_saved_messages_tags(part, client).await;
            let _ = this.update(cx, |this, cx| {
                match found {
                    Ok(SavedMessagesTags::SavedMessagesTags(found)) => {
                        if this.selected != Some(this.me) || this.tag_part() != part {
                            return;
                        }
                        let tags: Vec<Tag> = found.tags.iter().filter_map(known).collect();
                        let faces: Vec<Reaction> = tags
                            .iter()
                            .map(|tag| Reaction { kind: tag.kind.clone(), count: 0, chosen: false })
                            .collect();
                        this.want_custom(&faces, cx);
                        this.finder.tags = tags;
                    }
                    Err(error) => eprintln!("TDLib: {} {}", error.code, error.message),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Below the field of the search in «Избранное». The right button names a tag.
    pub fn tag_row(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let finder = &self.finder;
        if !finder.open || self.selected != Some(self.me) || finder.tags.is_empty() {
            return None;
        }
        let chips = finder.tags.iter().enumerate().map(|(at, tag)| {
            let on = finder.tag.as_ref() == Some(&tag.kind);
            let (bg, fg) = match on {
                true => (c("windowBgActive"), c("windowFgActive")),
                false => (c("filterInputInactiveBg"), c("windowSubTextFg")),
            };
            let face = match &tag.kind {
                ReactionKind::Emoji(emoji) => div().child(emoji::text(emoji)),
                ReactionKind::Custom(id) => {
                    let own = crate::ui::custom_picture(
                        *id,
                        18.,
                        scale,
                        &self.custom,
                        &self.files,
                        &self.motions.of(crate::media::power::EMOJI_CHAT),
                    );
                    let usual = self.custom.get(id).map_or("❔", |custom| custom.emoji.as_str());
                    match own {
                        Some(own) => div().child(own),
                        None => div().child(emoji::text(usual)),
                    }
                }
                ReactionKind::Paid => div(),
            };
            let text = match tag.label.as_str() {
                "" => tag.count.to_string(),
                label => format!("{label} {}", tag.count),
            };
            let (kind, named) = (tag.kind.clone(), tag.kind.clone());
            div()
                .id(("tag", at))
                .flex_none()
                .h(px(26.))
                .px(px(9.))
                .flex()
                .items_center()
                .gap(px(5.))
                .rounded(px(13.))
                .bg(bg)
                .text_color(fg)
                .text_size(px(12.))
                .cursor_pointer()
                .hover(|s| s.opacity(0.85))
                .child(face)
                .child(text)
                .on_click(cx.listener(move |this, _, _, cx| {
                    let same = this.finder.tag.as_ref() == Some(&kind);
                    this.finder.tag = (!same).then(|| kind.clone());
                    this.search_inside(cx);
                }))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.ask_form(Step::Tag { kind: named.clone() }, window, cx)
                    }),
                )
        });
        let chips: Vec<_> = chips.collect();
        Some(
            div()
                .id("tags")
                .flex_none()
                .h(px(40.))
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(14.))
                .overflow_x_scroll()
                .bg(c("topBarBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .children(chips),
        )
    }

    /// The right button on a reaction of a message. Returns whether it is a
    /// tag, which has a menu of its own.
    pub fn tag_ask(&mut self, at: Point<Pixels>, message: i64, kind: ReactionKind, cx: &mut Context<Self>) -> bool {
        if self.selected != Some(self.me) {
            return false;
        }
        // Their names are in the menu.
        self.load_tags(cx);
        self.bar.shown.corner.borrow_mut().tag = Some((at, message, kind));
        cx.notify();
        true
    }

    /// ShowTagMenu
    pub fn tag_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (at, message, kind) = self.bar.shown.corner.borrow().tag.clone()?;
        let name = if self.tag_label(&kind).is_empty() { "lng_context_tag_add_name" } else { "lng_context_tag_edit_name" };
        let (tag, named, gone) = (kind.clone(), kind.clone(), kind);
        let entry = |key, icon, words| menu_item(key, icon, t(words), scale);
        let items = vec![
            entry("tag-find", "menu_tag_filter", "lng_context_filter_by_tag").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.close_corner_menu();
                    this.open_finder(window, cx);
                    this.finder.tag = Some(tag.clone());
                    this.search_inside(cx);
                },
            )),
            entry("tag-name", "menu_tag_rename", name).on_click(cx.listener(move |this, _, window, cx| {
                this.close_corner_menu();
                this.ask_form(Step::Tag { kind: named.clone() }, window, cx)
            })),
            // menuWithIconsAttention
            entry("tag-drop", "menu_tag_remove", "lng_context_remove_tag")
                .text_color(c("attentionButtonFg"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.close_corner_menu();
                    let has = |message: &Message| message.reactions.iter().any(|given| given.kind == gone);
                    if this.message(this.me, message).is_some_and(has) {
                        this.react(this.me, message, gone.clone(), cx);
                    }
                    cx.notify();
                })),
        ];
        Some(popup(at, items, cx.listener(|this, _, _, cx| {
            this.close_corner_menu();
            cx.notify();
        })))
    }

    pub fn tag_label(&self, kind: &ReactionKind) -> String {
        let tag = self.finder.tags.iter().find(|tag| tag.kind == *kind);
        tag.map(|tag| tag.label.clone()).unwrap_or_default()
    }

    pub fn tag_named(&mut self, kind: &ReactionKind, label: String) {
        if let Some(tag) = self.finder.tags.iter_mut().find(|tag| tag.kind == *kind) {
            tag.label = label;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn used_tags_are_counted() {
        let on = |emoji: &str| Reaction {
            kind: ReactionKind::Emoji(emoji.into()),
            count: 1,
            chosen: true,
        };
        let with = |reactions| Message { reactions, ..Message::default() };
        let messages = [with(vec![on("👍")]), with(vec![on("🔥"), on("👍")]), with(Vec::new())];
        let tags = count(messages.iter());
        let short: Vec<_> = tags.iter().map(|tag| (tag.kind.clone(), tag.count)).collect();
        let kind = |emoji: &str| ReactionKind::Emoji(emoji.into());
        assert_eq!(short, [(kind("👍"), 2), (kind("🔥"), 1)]);
    }

    #[test]
    fn tags_without_messages_are_left_out() {
        let tag = |count| types::SavedMessagesTag {
            tag: ReactionType::Emoji(types::ReactionTypeEmoji { emoji: "👍".into() }),
            label: "дом".into(),
            count,
        };
        assert_eq!(known(&tag(2)).map(|tag| tag.label), Some("дом".into()));
        assert_eq!(known(&tag(0)), None);
    }
}
