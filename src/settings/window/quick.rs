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
use gpui::{AnyElement, Div, div, px};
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

/// reactStripHeight, reactStripSize, reactStripImage and reactStripSkip, and how
/// many of them there are at most: StripPreview::MaxSlotCount
const STRIP: (f32, f32, f32, f32, usize) = (40., 32., 26., 7., 9);

/// What the strip over a message shows: the chosen one and then the others
fn strip(now: &ReactionKind, all: Vec<String>) -> Vec<ReactionKind> {
    let others = all.into_iter().map(ReactionKind::Emoji).filter(|kind| kind != now);
    std::iter::once(now.clone()).chain(others).take(STRIP.4).collect()
}

impl Rustgram {
    /// StripPreview: the strip that comes up over a message, on the background of
    /// the chats. What follows the chosen one is pale there.
    fn quick_strip(&self, scale: f32) -> Div {
        let (high, step, side, skip, _) = STRIP;
        let kinds = strip(&self.quick_reaction(), self.quick_all());
        let wide = 2. * skip + step * kinds.len() as f32;
        let cells = kinds.iter().enumerate().map(|(i, kind)| {
            let cell = div().size(px(step)).flex().items_center().justify_center();
            cell.when(i > 0, |el| el.opacity(0.4)).children(self.reaction_icon(kind, side, false, scale))
        });
        let drops = [("chat_reactions_bubble_shadow", "windowShadowFg"), ("chat_reactions_bubble", "emojiPanBg")]
            .map(|(name, color)| icon(name, c(color), scale).absolute().right(px(20.)).top(px(high)));
        let pill = div().relative().w(px(wide)).h(px(high)).px(px(skip)).flex().items_center().rounded_full();
        let pill = pill.bg(c("emojiPanBg")).shadow(crate::kit::shadow::menu()).children(drops).children(cells);
        // settingsReactionsIslandPadding with the shadow of the strip
        let island = self.over_paper("quick-strip", 90.).mx(px(12.)).mt(px(10.)).rounded(px(12.));
        island.child(div().relative().size_full().pt(px(20.)).flex().justify_center().items_start().child(pill))
    }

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
        // settingsReactionsAboutLabel
        let about = div().px(px(22.)).pt(px(9.)).pb(px(12.)).text_center().text_color(c("windowSubTextFg"));
        let about = about.child(t("lng_settings_chat_reactions_subtitle"));
        let mut body = vec![self.quick_strip(scale).into_any_element(), about.into_any_element()];
        body.extend(rows);
        body
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_strip_begins_with_the_chosen_one() {
        let emoji = |symbol: &str| ReactionKind::Emoji(symbol.into());
        let all = || ('a'..='m').map(String::from).collect::<Vec<_>>();
        let shown = strip(&emoji("c"), all());
        assert_eq!((shown.len(), &shown[..4]), (9, &["c", "a", "b", "d"].map(emoji)[..]));
        // One of the user's own comes before all of Telegram's.
        assert_eq!(strip(&ReactionKind::Custom(5), all())[..2], [ReactionKind::Custom(5), emoji("a")]);
    }
}
