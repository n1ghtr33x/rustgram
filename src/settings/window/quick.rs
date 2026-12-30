//! The reaction of a double click: ReactionsSettingsBox of
//! reactions_settings_box.cpp, with all the reactions that Telegram has.

use super::*;
use crate::{
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    kit::theme::c,
    messages::quick::{CHOICES, plain},
    telegram::model::ReactionKind,
};
use gpui::{AnyElement, div};
use tdlib_rs::{enums::EmojiReaction, functions};

/// Reactions with their names
#[derive(Default)]
pub struct Reactions {
    /// What Telegram has now: updateActiveEmojiReactions
    pub active: Vec<String>,
    names: std::collections::HashMap<String, String>,
}

/// The names of the example, for the first of its reactions
const NAMES: [&str; 16] = [
    "Red Heart", "Thumbs Up", "Thumbs Down", "Fire", "Smiling Face with Hearts", "Clapping Hands", "Beaming Face",
    "Thinking Face", "Exploding Head", "Screaming Face", "Face with Symbols on Mouth", "Crying Face", "Party Popper",
    "Star-Struck", "Folded Hands", "OK Hand",
];

impl Rustgram {
    fn quick_all(&self) -> Vec<String> {
        match self.reactions.active.is_empty() {
            true => CHOICES.iter().map(|emoji| plain(emoji)).collect(),
            false => self.reactions.active.clone(),
        }
    }

    /// Asks for the names of the reactions, which TDLib has at hand.
    pub fn load_quick(&mut self, cx: &mut Context<Self>) {
        let all = self.quick_all();
        let Some(client) = self.client() else {
            self.reactions.names = all.into_iter().zip(NAMES.map(String::from)).collect();
            return;
        };
        let unknown: Vec<String> = all.into_iter().filter(|emoji| !self.reactions.names.contains_key(emoji)).collect();
        cx.spawn(async move |this, cx| {
            let mut names = Vec::new();
            for emoji in unknown {
                if let Ok(EmojiReaction::EmojiReaction(found)) = functions::get_emoji_reaction(emoji.clone(), client).await {
                    names.push((emoji, found.title));
                }
            }
            let _ = this.update(cx, |this, cx| {
                this.reactions.names.extend(names);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn quick_page(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let now = self.quick_reaction();
        let rows = self.quick_all().into_iter().filter_map(|symbol| {
            let index = *emoji::isolated(&symbol).or_else(|| emoji::isolated(&format!("{symbol}\u{fe0f}")))?.first()?;
            let kind = ReactionKind::Emoji(symbol.clone());
            let name = self.reactions.names.get(&symbol).cloned().unwrap_or_default();
            let row = plain_row(format!("quick-{symbol}"))
                .justify_start()
                .child(emoji::picture(index, 24., scale))
                .child(div().flex_1().min_w_0().truncate().child(name))
                .when(kind == now, |el| el.child(icon("history_sent", c("windowActiveTextFg"), scale)))
                .on_click(cx.listener(move |this, _, _, cx| this.choose_quick(kind.clone(), cx)));
            Some(row.into_any_element())
        });
        let mut body = vec![head(t("lng_settings_chat_reactions_subtitle")).into_any_element()];
        body.extend(rows);
        body
    }
}
