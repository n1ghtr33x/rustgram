//! Effects of messages: a large animation when a message is sent or comes, and
//! a small emoji beside its time that plays it again.

use crate::{
    kit::emoji, messages::reactions,
    telegram::model::{ChatKind, Message},
    kit::theme::c,
    ui::{RowContext, Rustgram},
};
use gpui::{AnyElement, Context, Div, Stateful, deferred, div, img, prelude::*, px};
use std::{collections::HashMap, rc::Rc, time::Instant};
use tdlib_rs::{
    enums::{MessageEffect, MessageEffectType, StickerFullType},
    functions, types,
};

/// The side of the animation, and of the emoji beside the time
const SIDE: f32 = 240.;
const MARK: f32 = 14.;
/// Room for the emoji before the time
pub const ROOM: &str = "\u{2003}\u{2004}";

#[derive(Clone)]
pub struct Effect {
    emoji: String,
    premium: bool,
    file: Option<types::File>,
}

/// An effect that plays over a message
#[derive(Clone, Copy)]
pub struct Showing {
    pub chat: i64,
    pub message: i64,
    effect: i64,
    start: Instant,
}

#[derive(Clone, Default)]
pub struct Effects {
    pub known: Rc<HashMap<i64, Effect>>,
    /// What can be sent, in Telegram's order
    pub offered: Vec<i64>,
    /// For the next message, or zero
    pub chosen: i64,
    pub showing: Option<Showing>,
    pub tap: Option<crate::messages::taps::Tap>,
    /// The animations of reactions that can be chosen: how each appears, and
    /// what it does under the mouse
    pub icons: Rc<HashMap<String, [i32; 2]>>,
    /// Who has reacted to the message whose menu is open or was the last
    pub reacted: Option<crate::messages::reacted::Reacted>,
}

fn read(effect: types::MessageEffect) -> Effect {
    let file = match effect.r#type {
        MessageEffectType::EmojiReaction(reaction) => reaction.effect_animation.sticker,
        MessageEffectType::PremiumSticker(premium) => match premium.sticker.full_type {
            StickerFullType::Regular(types::StickerFullTypeRegular {
                premium_animation: Some(file),
            }) => file,
            _ => premium.sticker.sticker,
        },
    };
    Effect { emoji: effect.emoji, premium: effect.is_premium, file: Some(file) }
}

impl Rustgram {
    /// Learns what some effects are, and plays the one that waits for it.
    pub fn want_effects(&mut self, ids: Vec<i64>, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let mut ids = ids;
        ids.retain(|id| *id != 0 && !self.effects.known.contains_key(id));
        if ids.is_empty() {
            return;
        }
        cx.spawn(async move |this, cx| {
            let mut found = Vec::new();
            for id in ids {
                if let Ok(MessageEffect::MessageEffect(effect)) =
                    functions::get_message_effect(id, client).await
                {
                    found.push((id, read(effect)));
                }
            }
            let _ = this.update(cx, |this, cx| {
                let waiting = this.effects.showing.map(|showing| showing.effect);
                let play = found.iter().any(|(id, _)| Some(*id) == waiting);
                Rc::make_mut(&mut this.effects.known).extend(found);
                if play {
                    this.start_effect(cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn play_effect(&mut self, chat: i64, message: i64, effect: i64, cx: &mut Context<Self>) {
        if effect == 0 || crate::kit::anim::span(1000).is_zero() {
            return;
        }
        self.effects.showing = Some(Showing { chat, message, effect, start: Instant::now() });
        if self.effects.known.contains_key(&effect) {
            self.start_effect(cx);
        } else {
            self.want_effects(vec![effect], cx);
        }
        cx.notify();
    }

    fn start_effect(&mut self, cx: &mut Context<Self>) {
        let Some(showing) = &mut self.effects.showing else { return };
        showing.start = Instant::now();
        let file = self.effects.known.get(&showing.effect).and_then(|effect| effect.file.clone());
        if let Some(file) = file {
            self.motions.restart(file.id);
            self.fetch(&file, cx);
        }
    }

    /// Effects for the menu of the button that sends. Telegram has them only for
    /// messages to people.
    pub fn effect_items(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let chat = self.selected.and_then(|id| self.chat(id))?;
        let fits = chat.kind == ChatKind::Private && chat.id != self.me && chat.secret.is_none();
        if !fits || !self.photos.is_empty() || self.editing.is_some() {
            return None;
        }
        let cells: Vec<_> = self
            .effects
            .offered
            .iter()
            .filter_map(|&id| {
                let effect = self.effects.known.get(&id).filter(|effect| !effect.premium)?;
                let index = *emoji::isolated(&effect.emoji)?.first()?;
                let on = self.effects.chosen == id;
                Some(
                    div()
                        .id(("effect", id as u64))
                        .size(px(32.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .when(on, |el| el.bg(c("windowBgActive")))
                        .when(!on, |el| el.hover(|s| s.bg(c("windowBgOver"))))
                        .child(emoji::picture(index, 22., scale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.effects.chosen = if on { 0 } else { id };
                            cx.notify();
                        })),
                )
            })
            .collect();
        (!cells.is_empty()).then(|| {
            let all = div()
                .id("effects-all")
                .w(px(8. * 32. + 16.))
                .max_h(px(4. * 32. + 10.))
                .overflow_y_scroll()
                .px(px(8.))
                .pb(px(5.))
                .flex()
                .flex_wrap()
                .children(cells);
            div().id("effects").child(crate::kit::scroll::scrolled("effects-scroll", all, |bar| bar.emoji()))
        })
    }

    /// Something to choose from in the demonstration
    pub fn make_up_effects(&mut self) {
        let emoji = ["👍", "❤️", "🔥", "🎉", "👎", "💩", "😁", "😱", "🥰", "👏"];
        let effects = emoji.iter().zip(1..).map(|(emoji, id)| {
            (id, Effect { emoji: emoji.to_string(), premium: false, file: None })
        });
        self.effects.known = Rc::new(effects.collect());
        self.effects.offered = (1..=emoji.len() as i64).collect();
    }
}

/// The emoji of an effect, for the place that `Message::stamp` leaves, with the
/// animation around it while it plays.
pub fn mark(message: &Message, context: &RowContext) -> Option<Stateful<Div>> {
    let effect = context.effects.known.get(&message.effect)?;
    let index = *emoji::isolated(&effect.emoji)?.first()?;
    let (chat, id, number) = (context.chat, message.id, message.effect);
    let view = context.view.clone();
    let showing = context
        .effects
        .showing
        .filter(|showing| (showing.chat, showing.message) == (chat, id))
        .and_then(|showing| picture(&showing, effect, index, context));
    Some(
        div()
            .id(("effect-mark", id as u64))
            .absolute()
            .left_0()
            .top(px(2.))
            .size(px(MARK))
            .cursor_pointer()
            .child(emoji::picture(index, MARK, context.scale))
            .children(showing)
            .on_click(move |_, _, cx| {
                cx.stop_propagation();
                let _ = view.update(cx, |this, cx| this.play_effect(chat, id, number, cx));
            }),
    )
}

fn picture(showing: &Showing, effect: &Effect, index: u16, context: &RowContext) -> Option<AnyElement> {
    let Some(file) = &effect.file else {
        // Only copies of the emoji in the demonstration
        let sprite = emoji::sprite(index, 40., context.scale);
        return reactions::fountain(showing.start, sprite, MARK, 2.6);
    };
    let side = SIDE * context.scale;
    let frame = context.motions.once(file.id, context.files.get(&file.id)?, (side, side))?;
    let place = div()
        .absolute()
        .right(px(-48.)) // The message is at an edge of the chat
        .top(px((MARK - SIDE) / 2.))
        .size(px(SIDE))
        .child(img(frame).size_full());
    Some(deferred(place).into_any_element())
}
