//! What the user has chosen about emoji and stickers, kept in `layout.txt`.

use crate::{kit::emoji, ui::Rustgram};
use gpui::Context;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
};

/// Whose stickers are offered for an emoji: SuggestStickers
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Offer {
    All,
    Mine,
    Nobodys,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Options {
    /// A message of emoji alone shows them large.
    pub large: bool,
    /// Signs and names become emoji while typing.
    pub replace: bool,
    /// Emoji are offered for a word after a colon.
    pub suggest: bool,
    pub offer: Offer,
    /// Stickers in chats play again and again.
    pub loops: bool,
    /// The set of a sticker that is sent goes to the top.
    pub dynamic: bool,
    /// The panel is a column beside the chat.
    pub beside: bool,
}

/// How Telegram Desktop begins
const USUAL: Options = Options {
    large: true,
    replace: true,
    suggest: true,
    offer: Offer::All,
    loops: true,
    dynamic: true,
    beside: false,
};

thread_local! {
    static OPTIONS: Cell<Options> = const { Cell::new(USUAL) };
    /// The tones of emoji by the emoji without one, zero for none
    static SKINS: RefCell<BTreeMap<u16, usize>> = const { RefCell::new(BTreeMap::new()) };
    /// The tone of all others, if it was chosen
    static ALL: Cell<Option<usize>> = const { Cell::new(None) };
}

pub fn options() -> Options {
    OPTIONS.get()
}

/// The tone that was chosen for an emoji without one
pub fn skin_chosen(plain: u16) -> Option<usize> {
    SKINS.with_borrow(|skins| skins.get(&plain).copied()).or(ALL.get())
}

/// An emoji of the panel in the tone that was chosen: lookupEmojiVariant
pub fn skinned(index: u16) -> u16 {
    match emoji::tones(index) {
        Some(tones) => tones[skin_chosen(index).unwrap_or(0)],
        None => index,
    }
}

/// saveEmojiVariant, and with `all` saveAllEmojiVariants
pub fn set_skin(plain: u16, tone: usize, all: bool) {
    if all {
        ALL.set(Some(tone));
        SKINS.with_borrow_mut(BTreeMap::clear);
    } else {
        SKINS.with_borrow_mut(|skins| skins.insert(plain, tone));
    }
}

impl Rustgram {
    pub fn change_sticker_options(&mut self, change: impl FnOnce(&mut Options), cx: &mut Context<Self>) {
        let mut options = OPTIONS.get();
        change(&mut options);
        OPTIONS.set(options);
        self.change_layout(|_| (), cx);
    }
}

type Switch = fn(&mut Options) -> &mut bool;

/// How the lines of `layout.txt` about what is on or off are called
const SWITCHES: [(&str, Switch); 6] = [
    ("large_emoji", |options| &mut options.large),
    ("replace_emoji", |options| &mut options.replace),
    ("suggest_emoji", |options| &mut options.suggest),
    ("stickers_loop", |options| &mut options.loops),
    ("stickers_dynamic", |options| &mut options.dynamic),
    ("stickers_beside", |options| &mut options.beside),
];
const OFFERS: [(&str, Offer); 3] = [("all", Offer::All), ("mine", Offer::Mine), ("none", Offer::Nobodys)];

/// The lines of `layout.txt` about all of this
pub fn lines() -> String {
    let (mut options, mut usual) = (OPTIONS.get(), USUAL);
    let mut lines = String::new();
    for (name, field) in SWITCHES {
        let now = *field(&mut options);
        if now != *field(&mut usual) {
            lines += &format!("{name} = {now}\n");
        }
    }
    if options.offer != usual.offer {
        let name = OFFERS.iter().find(|(_, offer)| *offer == options.offer).map_or("all", |(name, _)| name);
        lines += &format!("stickers_offered = {name}\n");
    }
    let all = ALL.get().map(|tone| format!("*{tone}"));
    let skins = SKINS.with_borrow(|skins| {
        let own = skins.iter().map(|(index, tone)| format!("{}{tone}", emoji::symbol(*index)));
        all.into_iter().chain(own).collect::<Vec<_>>().join(" ")
    });
    if !skins.is_empty() {
        lines += &format!("skin_tones = {skins}\n");
    }
    lines
}

/// Takes one of those lines. Returns whether it was one.
pub fn read(name: &str, value: &str) -> bool {
    let mut options = OPTIONS.get();
    if let Some((_, field)) = SWITCHES.iter().find(|(known, _)| *known == name) {
        *field(&mut options) = value == "true";
    } else if name == "stickers_offered" {
        let offer = OFFERS.iter().find(|(name, _)| *name == value);
        options.offer = offer.map_or(Offer::All, |(_, offer)| *offer);
    } else if name == "skin_tones" {
        for word in value.split_whitespace() {
            // One figure after the emoji, or after the star for all of them
            let Some((at, tone)) = word.char_indices().next_back() else { continue };
            let Some(tone) = tone.to_digit(10).map(|tone| tone as usize).filter(|tone| *tone <= 5) else { continue };
            match &word[..at] {
                "*" => ALL.set(Some(tone)),
                one => {
                    let found = emoji::isolated(one).map(|found| found[0]);
                    if let Some(index) = found.filter(|index| emoji::tones(*index).is_some()) {
                        set_skin(index, tone, false);
                    }
                }
            }
        }
    } else {
        return false;
    }
    OPTIONS.set(options);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn choices_are_kept_in_layout_txt() {
        assert!(lines().is_empty());
        assert!(read("large_emoji", "false") && read("stickers_offered", "mine") && read("stickers_beside", "true"));
        assert!(!read("large", "true"));
        assert!(!options().large && options().offer == Offer::Mine && options().beside && options().loops);
        assert!(read("skin_tones", "*3 👍1 😀2 👋9 👋0 x"));
        // A face has no tones, and there are five of them.
        assert_eq!(lines(), "large_emoji = false\nstickers_beside = true\nstickers_offered = mine\nskin_tones = *3 👍1 👋0\n");
        let index = |emoji: &str| emoji::isolated(emoji).unwrap()[0];
        let shown = |emoji| emoji::symbol(skinned(index(emoji)));
        assert_eq!([shown("👍"), shown("👋"), shown("👏"), shown("😀")], ["👍🏻", "👋", "👏🏽", "😀"]);
        // A tone for all takes the place of the others.
        set_skin(index("👋"), 5, true);
        assert_eq!([shown("👍"), shown("👋")], ["👍🏿", "👋🏿"]);
    }
}
