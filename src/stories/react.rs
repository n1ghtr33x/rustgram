//! Reactions to a story: the strip of them over the button, or over the story
//! while nothing is written yet, when they go as a message.
//! media_stories_reactions.cpp

use crate::{
    kit::{anim, emoji, icons::icon, lang::t, theme::c},
    messages::reactions::fountain,
    stories::{
        beside::{FIELD_TOP, Place},
        story::Layer,
    },
    telegram::{
        model::{ReactionKind},
        requests::{reaction_kind, reaction_type},
        written::Written,
    },
    ui::Rustgram,
};
use gpui::{AnyElement, Context, Div, Hsla, Stateful, Window, div, prelude::*, px};
use std::{rc::Rc, time::Instant};
use tdlib_rs::{enums::AvailableReactions, functions};

/// storiesReactionsWidth
const WIDTH: f32 = 210.;
/// reactStripSkip, reactStripSize and reactStripImage
const SKIP: f32 = 7.;
const CELL: f32 = 32.;
const IMAGE: f32 = 26.;
const HIGH: f32 = 40.;
/// storiesReactionsBottomSkip, storiesLikeReactionsPosition, storiesReactionsAddedTop
const BOTTOM: f32 = 29.;
const LIKE: (f32, f32) = (85., 30.);
const ADDED: f32 = 200.;
/// How many are in the strip, with the button for all
const IN_ROW: usize = 6;
/// What a made-up story may be given
const DEMO: &str = "❤ 👍 🔥 🎉 😁 🤩 😱 😢 👏 🥰 🤔 🤯 🙏 👌 😍 🐳 💯 🤣 ⚡ 🏆 💔 🤨 😐 🍓 🍾 💋 😈 😴 😭 🤓 👻 👀 🎃 🙈 😇 🤝 🤗 🎅 🎄 💅 🤪 🗿 🆒 💘 🦄 😘 😎 👾";

/// All of them, each once, in the order of the lists; without those that need
/// Premium, if the user has none
fn joined(found: tdlib_rs::types::AvailableReactions, premium: bool) -> Vec<ReactionKind> {
    let mut kinds: Vec<ReactionKind> = Vec::new();
    for one in found.top_reactions.into_iter().chain(found.recent_reactions).chain(found.popular_reactions) {
        let kind = reaction_kind(&one.r#type);
        if (premium || !one.needs_premium) && kind != ReactionKind::Paid && !kinds.contains(&kind) {
            kinds.push(kind);
        }
    }
    kinds
}

impl Rustgram {
    /// The reaction of the user to the story
    pub fn story_reaction(&self) -> Option<ReactionKind> {
        let known = self.story_about().map(|about| about.reaction.clone());
        let heart = || self.story.as_ref()?.story()?.liked.then(|| ReactionKind::Emoji("❤".into()));
        known.unwrap_or_else(heart)
    }

    /// Asks which reactions there are, once for a watching.
    pub fn story_kinds(&mut self, cx: &mut Context<Self>) {
        let Some(watching) = self.story.as_ref().filter(|watching| watching.kinds.is_empty()) else { return };
        let number = watching.number;
        let Some(client) = self.client() else {
            let kinds = DEMO.split(' ').map(|emoji| ReactionKind::Emoji(emoji.into())).collect();
            return self.story_kinds_known(number, kinds, cx);
        };
        let premium = self.may_have_status();
        cx.spawn(async move |this, cx| {
            let found = functions::get_story_available_reactions(8, client).await;
            let Ok(AvailableReactions::AvailableReactions(found)) = found else { return };
            let _ = this.update(cx, |this, cx| this.story_kinds_known(number, joined(found, premium), cx));
        })
        .detach();
    }

    fn story_kinds_known(&mut self, number: u64, kinds: Vec<ReactionKind>, cx: &mut Context<Self>) {
        // Their pictures; no message has the number 0.
        self.reactions_known(0, kinds.clone(), cx);
        if let Some(watching) = self.story.as_mut().filter(|watching| watching.number == number) {
            watching.kinds = Rc::new(kinds);
            cx.notify();
        }
    }

    pub fn story_strip_open(&mut self, cx: &mut Context<Self>) {
        self.story_kinds(cx);
        if let Some(watching) = &mut self.story {
            watching.as_message = false;
        }
        self.story_open(Layer::Strip { wide: false }, cx);
    }

    /// Gives the story a reaction, or takes it back.
    pub fn story_react(&mut self, kind: Option<ReactionKind>, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        let key = watching.now();
        if kind.is_some() {
            // One of the reactions on the story has its own.
            watching.burst = watching.burst.filter(|(at, start)| *at != usize::MAX && start.elapsed().as_millis() < 50);
            watching.burst.get_or_insert((usize::MAX, Instant::now()));
        }
        watching.liked(kind.is_some());
        let set = kind.clone();
        self.story_changed(key, |about| {
            if let Some(seen) = &mut about.seen {
                seen.liked += i32::from(set.is_some()) - i32::from(about.reaction.is_some());
            }
            about.reaction = set;
        });
        cx.notify();
        let Some(client) = self.client() else { return };
        let request = functions::set_story_reaction(key.0, key.1, kind.map(reaction_type), true, client);
        self.attempt(t("own_the_reaction_was_not"), cx, request);
    }

    /// What was chosen in a strip: a reaction, or a message for the author
    fn story_choose(&mut self, kind: ReactionKind, as_message: bool, cx: &mut Context<Self>) {
        self.story_open(Layer::None, cx);
        if !as_message {
            return self.story_react(Some(kind), cx);
        }
        let text = match &kind {
            ReactionKind::Emoji(emoji) => emoji.clone().into(),
            ReactionKind::Custom(id) => Written::custom("❤", *id),
            ReactionKind::Paid => return,
        };
        self.story_say(text, cx);
    }

    /// The copies of a reaction that fly out of it
    pub fn story_sparks(&self, kind: &ReactionKind, start: Instant, side: f32, scale: f32) -> Option<AnyElement> {
        let picture = match kind {
            ReactionKind::Emoji(symbol) => emoji::sprite(emoji::isolated(symbol)?[0], 32., scale),
            ReactionKind::Custom(id) => {
                let file = self.custom.get(id)?.media.as_ref()?.motion?;
                self.motions.show(file, self.files.get(&file)?, (32. * scale, 32. * scale))?
            }
            ReactionKind::Paid => return None,
        };
        fountain(start, picture, side, side / 24.)
    }

    /// The strips over the bar and over the story
    pub fn story_strips(
        &self,
        place: &Place,
        wide: f32,
        window: &Window,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let Some(watching) = &self.story else { return Vec::new() };
        let below = window.viewport_size();
        let (vw, vh) = (below.width.as_f32(), below.height.as_f32());
        let bar = place.top + place.h + FIELD_TOP;
        let strip = matches!(watching.layer, Layer::Strip { .. });
        let wide_open = watching.layer == Layer::Strip { wide: true };
        let writes = self.story_writing(window, cx) && self.story_reply.read(cx).text().is_empty();
        // Over the button for a reaction
        let likes = strip && !watching.as_message;
        // While nothing is written, and also when all of them were asked for there
        let says = strip && watching.as_message || writes && watching.layer == Layer::None;
        let mut strips = Vec::new();
        if likes {
            let right = (vw - wide) / 2. + LIKE.0 - 42.;
            let pill = self.story_pill(wide_open, false, scale, cx);
            strips.push(
                div()
                    .absolute()
                    .right(px(right.min(vw - WIDTH)))
                    .bottom(px(vh - bar + LIKE.1 - 12.))
                    .child(pill)
                    .into_any_element(),
            );
        }
        if says && !watching.kinds.is_empty() && self.story_answers() {
            let pill = self.story_pill(wide_open, true, scale, cx);
            strips.push(
                div()
                    .absolute()
                    .left(px(place.left))
                    .w(px(place.w))
                    .bottom(px(vh - place.top - place.h + BOTTOM))
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .child(div().text_color(c("mediaviewControlFg")).child(t("lng_stories_reaction_as_message")))
                    .child(pill)
                    .into_any_element(),
            );
        }
        strips
    }

    /// The strip itself; `all` shows every reaction in rows.
    fn story_pill(&self, all: bool, as_message: bool, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let kinds = self.story.as_ref().map(|watching| watching.kinds.clone()).unwrap_or_default();
        let bg: Hsla = c("groupCallMembersBg");
        let cell = |at: usize, kind: &ReactionKind, cx: &mut Context<Self>| -> Stateful<Div> {
            let (over, chosen) = (kind.clone(), kind.clone());
            let picture = self.reaction_icon(kind, IMAGE, true, scale);
            let is = !as_message && self.story_reaction().as_ref() == Some(kind);
            div()
                .id(("story-reaction", at))
                .flex_none()
                .size(px(CELL))
                .rounded(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .when(is, |el| el.bg(c("groupCallMembersBgRipple")))
                .hover(|s| s.bg(c("groupCallMembersBgRipple")))
                .children(picture)
                .on_hover(cx.listener(move |this, on: &bool, _, cx| this.reaction_over(&over, *on, cx)))
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.story_choose(chosen.clone(), as_message, cx)
                }))
        };
        let shown = if all { kinds.len() } else { kinds.len().min(IN_ROW - 1) };
        let cells: Vec<_> = kinds[..shown].iter().enumerate().map(|(at, kind)| cell(at, kind, cx)).collect();
        let more = (!all && kinds.len() > shown).then(|| {
            div()
                .id("story-reactions-all")
                .flex_none()
                .size(px(CELL))
                .rounded(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(
                    div()
                        .size(px(24.))
                        .rounded(px(12.))
                        .bg(c("groupCallMembersBgRipple"))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("chat_reactions_expand_panel", c("groupCallMemberInactiveIcon"), scale)),
                )
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    if let Some(watching) = &mut this.story {
                        watching.as_message = as_message;
                    }
                    this.story_open(Layer::Strip { wide: true }, cx);
                }))
        });
        let pill = div()
            .id(if all { "story-pill-all" } else { "story-pill" })
            .w(px(WIDTH))
            .max_h(px(HIGH + ADDED))
            .rounded(px(HIGH / 2.))
            .bg(bg)
            .px(px(SKIP))
            .py(px((HIGH - CELL) / 2.))
            .occlude()
            .flex()
            .flex_wrap()
            .when(all, |el| el.overflow_y_scroll())
            .on_mouse_down(gpui::MouseButton::Left, |_, window, _| window.prevent_default())
            .children(cells)
            .children(more)
            .children(anim::shield());
        // SlideWrap with st::slideWrapDuration, and all of them grow out of the strip.
        let name = if all { "story-pill-in-all" } else { "story-pill-in" };
        anim::show_as(name, 150, anim::linear, pill, |el, t| el.opacity(t)).into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tdlib_rs::{enums::ReactionType, types};

    #[test]
    fn each_reaction_is_offered_once() {
        let one = |emoji: &str, needs_premium| types::AvailableReaction {
            r#type: ReactionType::Emoji(types::ReactionTypeEmoji { emoji: emoji.into() }),
            needs_premium,
        };
        let found = types::AvailableReactions {
            top_reactions: vec![one("❤", false), one("🔥", false)],
            recent_reactions: vec![one("🔥", false), one("🦄", true)],
            popular_reactions: vec![one("👍", false)],
            allow_custom_emoji: false,
            are_tags: false,
            unavailability_reason: None,
        };
        let names = |premium| -> Vec<String> {
            let kind = |kind: ReactionKind| match kind {
                ReactionKind::Emoji(emoji) => emoji,
                _ => String::new(),
            };
            joined(found.clone(), premium).into_iter().map(kind).collect()
        };
        assert_eq!((names(false), names(true)), (vec!["❤".into(), "🔥".into(), "👍".into()] as Vec<String>, vec!["❤".into(), "🔥".into(), "🦄".into(), "👍".into()]));
    }
}
