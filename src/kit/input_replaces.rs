//! What Telegram Desktop puts in place of what is typed: dashes, angle quotes,
//! emoji for faces of signs and by their `:names:`.

use std::{collections::HashMap, sync::LazyLock};

/// The first replacements of `InstantReplaces::Default`. Its `:shrug:` is
/// not here: the emoji of that name is added after it and takes its place.
const SIGNS: [(&str, &str); 5] = [
    ("--", "\u{2014}"),
    ("<<", "\u{AB}"),
    (">>", "\u{BB}"),
    (":o ", "\u{1F628}"),
    ("xD ", "\u{1F606}"),
];

/// Signs that are faces: `Replaces` in codegen/emoji/data.cpp of the
/// `desktop-app/codegen` repository. `:)` is not among them.
const FACES: [(&str, &str); 25] = [
    (":-)", "\u{1F60A}"),
    ("8-)", "\u{1F60D}"),
    ("<3", "\u{2764}\u{FE0F}"),
    (":-*", "\u{1F61A}"),
    ("B-)", "\u{1F60E}"),
    (":-D", "\u{1F603}"),
    (";-)", "\u{1F609}"),
    (";-P", "\u{1F61C}"),
    (":-p", "\u{1F60B}"),
    ("3(", "\u{1F614}"),
    (":-(", "\u{1F61E}"),
    (":]", "\u{1F60F}"),
    (":'(", "\u{1F622}"),
    (":_(", "\u{1F62D}"),
    (":((", "\u{1F629}"),
    (":|", "\u{1F610}"),
    ("3-)", "\u{1F60C}"),
    (">((", "\u{1F621}"),
    (">(", "\u{1F620}"),
    ("O:)", "\u{1F607}"),
    (";o", "\u{1F630}"),
    ("8|", "\u{1F633}"),
    ("8o", "\u{1F632}"),
    (":X", "\u{1F637}"),
    ("}:)", "\u{1F608}"),
];

/// Emoji by the names of Telegram Desktop's `emoji_autocomplete.json`,
/// without the colons. `assets/emoji/names.txt` is made from it.
static NAMES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    let names = include_str!("../../assets/emoji/names.txt");
    names.lines().filter_map(|line| line.split_once('\t')).collect()
});

/// The first name of an emoji with its colons, which the panel shows under the
/// pointer (EmojiListWidget::tooltipText).
pub fn name_of(emoji: &str) -> Option<String> {
    let bare = |text: &str| text.replace('\u{FE0F}', "");
    let names = include_str!("../../assets/emoji/names.txt").lines().filter_map(|line| line.split_once('\t'));
    names.into_iter().find(|(_, own)| bare(own) == bare(emoji)).map(|(name, _)| format!(":{name}:"))
}

/// What the text becomes when `typed` follows `before`: how many bytes at
/// the end of `before` go away, and what stands there instead of them and
/// of the typed sign. Nothing if the user has turned it off.
pub fn find(before: &str, typed: char) -> Option<(usize, &'static str)> {
    if !crate::stickers::options::options().replace {
        return None;
    }
    let sign = SIGNS.iter().chain(&FACES).find_map(|(what, with)| {
        let rest = what.strip_suffix(typed)?;
        before.ends_with(rest).then_some((rest.len(), *with))
    });
    let (gone, with) = sign.or_else(|| {
        let start = before.rfind(':').filter(|_| typed == ':')?;
        Some((before.len() - start, *NAMES.get(&before[start + 1..])?))
    })?;
    // "std::thread::" is not the name of an emoji.
    let doubled = typed == ':' && before[..before.len() - gone].ends_with(':');
    (!doubled).then_some((gone, with))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_emoji_has_its_first_name() {
        assert_eq!(name_of("#\u{20E3}"), Some(":hash:".into()));
        assert_eq!(name_of("\u{1F949}"), Some(":third_place:".into()));
        assert_eq!(name_of("нет"), None);
    }

    #[test]
    fn signs_are_replaced_as_they_are_typed() {
        assert_eq!(find("так -", '-'), Some((1, "\u{2014}")));
        assert_eq!(find("<", '<'), Some((1, "\u{AB}")));
        assert_eq!(find("слово>", '>'), Some((1, "\u{BB}")));
        assert_eq!(find("ну :o", ' '), Some((2, "\u{1F628}")));
        assert_eq!(find("xD", ' '), Some((2, "\u{1F606}")));
        assert_eq!(find("да :-", ')'), Some((2, "\u{1F60A}")));
        assert_eq!(find("да :", ')'), None);
        // The longer one goes first.
        assert_eq!(find("O:", ')'), Some((2, "\u{1F607}")));
        // Only the very signs, in their case.
        assert_eq!(find("так", '-'), None);
        assert_eq!(find("xd", ' '), None);
        assert_eq!(find("-", '>'), None);
    }

    #[test]
    fn emoji_are_typed_by_name() {
        assert_eq!(find("я :grinning", ':'), Some((9, "\u{1F600}")));
        assert_eq!(find(":+1", ':'), Some((3, "\u{1F44D}")));
        // The emoji and not the shrug of signs, which Telegram Desktop adds first.
        assert_eq!(find(":shrug", ':'), Some((6, "\u{1F937}")));
        assert_eq!(find(":no_such_emoji", ':'), None);
        assert_eq!(find("grinning", ':'), None);
        assert_eq!(find(":grinning", ';'), None);
        // The names of C++ end in colons too.
        assert_eq!(find("std::grinning", ':'), None);
        assert_eq!(find("a:b:grinning", ':').map(|(gone, _)| gone), Some(9));
    }

    #[test]
    fn every_name_has_an_emoji() {
        assert!(NAMES.len() > 4000);
        assert!(NAMES.keys().all(|name| !name.is_empty() && !name.contains(':')));
        for (name, emoji) in NAMES.iter().chain(FACES.iter().map(|(sign, emoji)| (sign, emoji))) {
            assert_eq!(crate::kit::emoji::all(emoji).len(), 1, "{name}");
        }
    }
}
