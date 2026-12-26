//! Formatted text in the clipboard. A copy carries its formatting beside the
//! plain text, as in Telegram Desktop, and a paste reads what either program
//! has put there.

use crate::{
    messages::interact::{is_telegram, web_address},
    messages::rich::{Entity, Kind, Link},
    telegram::written::{self, Written},
};
use gpui::ClipboardItem;
use windows::{
    Win32::{
        Foundation::HGLOBAL,
        System::{
            DataExchange::{
                CloseClipboard, GetClipboardData, OpenClipboard, RegisterClipboardFormatW,
            },
            Memory::{GlobalLock, GlobalSize, GlobalUnlock},
        },
    },
    core::w,
};

/// Where a piece of formatting is, in UTF-16 units as Telegram Desktop counts,
/// and its name there.
type Tag = (usize, usize, String);

/// How many pieces of formatting are taken from the clipboard at most. Any
/// program can write there, and joining the pieces takes time by their square.
const MOST: usize = 4096;

/// Telegram Desktop's name for a kind of formatting: `InputField::kTag...`.
fn name(kind: &Kind) -> Option<String> {
    Some(match kind {
        Kind::Bold => "**".into(),
        Kind::Italic => "__".into(),
        Kind::Underline => "^^".into(),
        Kind::Strike => "~~".into(),
        Kind::Spoiler => "||".into(),
        Kind::Code => "`".into(),
        Kind::Pre(language) => format!("```{language}"),
        Kind::Quote(false) => ">".into(),
        Kind::Quote(true) => ">^".into(),
        Kind::Custom(id) => format!("custom-emoji://{id}"),
        Kind::Link(Link::Hidden(url)) => url.clone(),
        Kind::Link(Link::User(id)) => format!("mention://{id}"),
        // Telegram finds the other links in the text by itself.
        Kind::Link(_) => return None,
    })
}

/// The kinds that a name stands for. One tag of Telegram Desktop names all
/// the formatting of its part, with backslashes between.
fn kinds(names: &str) -> Vec<Kind> {
    let kind = |name: &str| {
        Some(match name {
            "**" => Kind::Bold,
            "__" => Kind::Italic,
            "^^" => Kind::Underline,
            "~~" => Kind::Strike,
            "||" => Kind::Spoiler,
            "`" => Kind::Code,
            ">" => Kind::Quote(false),
            ">^" => Kind::Quote(true),
            _ => {
                if let Some(language) = name.strip_prefix("```") {
                    Kind::Pre(language.into())
                } else if let Some(id) = name.strip_prefix("custom-emoji://") {
                    // A number that tells two of the same emoji apart may follow.
                    Kind::Custom(id.split('?').next()?.parse().ok()?)
                } else if let Some(user) = name.strip_prefix("mention://") {
                    // Telegram Desktop adds its key for the user and whose key it is.
                    Kind::Link(Link::User(user.split(['.', ':']).next()?.parse().ok()?))
                } else {
                    // The addresses that the box for a link takes
                    let inside = || is_telegram(name).then(|| name.trim().to_string());
                    Kind::Link(Link::Hidden(web_address(name).or_else(inside)?))
                }
            }
        })
    };
    names.split('\\').filter_map(kind).collect()
}

/// The byte offset of every number of UTF-16 units; none where a sign would
/// be cut in two.
fn offsets(text: &str) -> Vec<Option<usize>> {
    let mut places = Vec::with_capacity(text.len() + 1);
    for (at, ch) in text.char_indices() {
        places.push(Some(at));
        places.extend((1..ch.len_utf16()).map(|_| None));
    }
    places.push(Some(text.len()));
    places
}

fn units(text: &str) -> usize {
    text.encode_utf16().count()
}

fn tags(written: &Written) -> Vec<Tag> {
    let tag = |Entity { range, kind }: &Entity| {
        Some((units(&written.text[..range.start]), units(&written.text[range.clone()]), name(kind)?))
    };
    written.entities.iter().filter_map(tag).collect()
}

fn formatted(text: String, tags: &[Tag]) -> Written {
    let places = offsets(&text);
    // Telegram Desktop takes no more tags than the text has units either.
    if tags.len() > MOST.min(places.len() - 1) {
        return text.into();
    }
    let place = |units: usize| places.get(units).copied().flatten();
    let mut found: Vec<Entity> = Vec::new();
    for (start, length, names) in tags {
        let end = start.checked_add(*length).and_then(place);
        let (Some(start), Some(end)) = (place(*start), end) else { continue };
        let room = MOST.saturating_sub(found.len());
        for kind in kinds(names).into_iter().filter(|_| start < end).take(room) {
            // Telegram Desktop cuts a quote where the formatting inside it
            // changes; the piece before is among the last ones.
            let before = |entity: &&mut Entity| entity.kind == kind && entity.range.end == start;
            match found.iter_mut().rev().take(16).find(before) {
                Some(entity) => entity.range.end = end,
                None => found.push(Entity { range: start..end, kind }),
            }
        }
    }
    let mut entities = Vec::new();
    written::insert(&mut entities, 0, &found);
    Written { text, entities }
}

/// The plain text of a copy: a hidden address follows its words in brackets.
fn plain(written: &Written) -> String {
    let mut links: Vec<(usize, &str)> = written
        .entities
        .iter()
        .filter_map(|entity| match &entity.kind {
            Kind::Link(Link::Hidden(url)) => Some((entity.range.end, url.as_str())),
            _ => None,
        })
        .collect();
    links.sort();
    let mut text = written.text.clone();
    for (end, url) in links.into_iter().rev() {
        text.insert_str(end, &format!(" ({url})"));
    }
    text
}

/// What goes into the clipboard for a piece of a field.
pub fn item(written: &Written) -> ClipboardItem {
    let tags = tags(written);
    if tags.is_empty() {
        return ClipboardItem::new_string(written.text.clone());
    }
    let kept = serde_json::json!({ "text": written.text, "tags": tags });
    ClipboardItem::new_string_with_metadata(plain(written), kept.to_string())
}

/// What `item` has kept beside the plain text.
fn kept(metadata: &str) -> Option<Written> {
    let (text, tags): (String, Vec<Tag>) = {
        let mut kept: serde_json::Value = serde_json::from_str(metadata).ok()?;
        let tags = serde_json::from_value(kept.get_mut("tags")?.take()).ok()?;
        (serde_json::from_value(kept.get_mut("text")?.take()).ok()?, tags)
    };
    Some(formatted(text, &tags))
}

/// Reads the tags of Telegram Desktop: a `QDataStream` with their number and,
/// for each, its start, its length and its name in UTF-16.
fn desktop_tags(mut data: &[u8]) -> Vec<Tag> {
    fn number(data: &mut &[u8]) -> Option<usize> {
        let (head, rest) = data.split_first_chunk::<4>()?;
        *data = rest;
        Some(u32::from_be_bytes(*head) as usize)
    }
    fn tag(data: &mut &[u8]) -> Option<Tag> {
        let (start, length, bytes) = (number(data)?, number(data)?, number(data)?);
        // A string of no length at all is written as -1.
        let bytes = if bytes == u32::MAX as usize { 0 } else { bytes };
        let (name, rest) = data.split_at_checked(bytes)?;
        *data = rest;
        let name: Vec<u16> =
            name.chunks_exact(2).map(|pair| u16::from_be_bytes([pair[0], pair[1]])).collect();
        Some((start, length, String::from_utf16_lossy(&name)))
    }
    // One more than is taken, so that too many are seen to be too many.
    let count = number(&mut data).unwrap_or(0).min(MOST + 1);
    (0..count).map_while(|_| tag(&mut data)).collect()
}

/// The text and the tags that Telegram Desktop keeps in formats of its own.
fn desktop() -> Option<(Vec<u8>, Vec<u8>)> {
    unsafe {
        let text = RegisterClipboardFormatW(w!("application/x-td-field-text"));
        let tags = RegisterClipboardFormatW(w!("application/x-td-field-tags"));
        OpenClipboard(None).ok()?;
        let read = |format: u32| {
            let memory = HGLOBAL(GetClipboardData(format).ok()?.0);
            let start = GlobalLock(memory) as *const u8;
            if start.is_null() {
                return None;
            }
            let bytes = std::slice::from_raw_parts(start, GlobalSize(memory)).to_vec();
            let _ = GlobalUnlock(memory);
            Some(bytes)
        };
        let found = read(text).zip(read(tags));
        let _ = CloseClipboard();
        found
    }
}

/// The formatted text of the clipboard, if either program has put one there.
pub fn read(item: &ClipboardItem) -> Option<Written> {
    if let Some(kept) = item.metadata().and_then(|metadata| kept(metadata)) {
        return Some(kept);
    }
    let (text, tags) = desktop()?;
    let text = String::from_utf8(text).ok()?;
    Some(formatted(text.trim_end_matches('\0').to_string(), &desktop_tags(&tags)))
}

/// An address in the clipboard, for the box that makes a link.
pub fn link(item: &ClipboardItem) -> Option<String> {
    let text = item.text()?;
    let text = text.trim();
    // `kLinkProtocols` of Telegram Desktop
    let known = ["http://", "https://", "tonsite://"].iter().any(|start| text.starts_with(start));
    (known && !text.contains(char::is_whitespace)).then(|| text.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(text: &str, part: &str, kind: Kind) -> Entity {
        let start = text.find(part).unwrap();
        Entity { range: start..start + part.len(), kind }
    }

    #[test]
    fn a_copy_comes_back_with_its_formatting() {
        let text = "да 😀 жирный и ссылка, код".to_string();
        let link = Kind::Link(Link::Hidden("https://example.com/a,b".into()));
        let entities = vec![
            entity(&text, "жирный", Kind::Bold),
            entity(&text, "ссылка", link),
            entity(&text, "код", Kind::Pre("rust".into())),
            entity(&text, "да", Kind::Link(Link::User(42))),
            entity(&text, "😀", Kind::Custom(7)),
        ];
        let written = Written { text, entities };
        let item = item(&written);
        assert_eq!(item.text().unwrap(), "да 😀 жирный и ссылка (https://example.com/a,b), код");
        let back = kept(item.metadata().unwrap()).unwrap();
        assert_eq!(back.text, written.text);
        for entity in &written.entities {
            assert!(back.entities.contains(entity), "{entity:?}");
        }
        assert_eq!(back.entities.len(), written.entities.len());
        // Plain text has nothing beside it.
        assert_eq!(super::item(&"просто".to_string().into()).metadata(), None);
        assert_eq!(kept("{}"), None);
    }

    /// A tag the way `QDataStream` writes it.
    fn packed(start: u32, length: u32, name: &str) -> Vec<u8> {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
        let numbers = [start, length, name.len() as u32].map(u32::to_be_bytes);
        [numbers.concat(), name].concat()
    }

    #[test]
    fn the_tags_of_telegram_desktop_are_read() {
        // "да 😀 quote bold" with a quote that has bold words at its end.
        let text = "да 😀 quote bold".to_string();
        let data = [
            3u32.to_be_bytes().to_vec(),
            packed(3, 2, "custom-emoji://5368324170671202286?12"),
            packed(6, 6, ">"),
            packed(12, 4, ">\\**"),
        ]
        .concat();
        let tags = desktop_tags(&data);
        assert_eq!(tags.len(), 3);
        assert_eq!(tags[2], (12, 4, ">\\**".to_string()));
        let written = formatted(text.clone(), &tags);
        assert_eq!(written.entities.len(), 3);
        assert!(written.entities.contains(&entity(&text, "😀", Kind::Custom(5368324170671202286))));
        assert!(written.entities.contains(&entity(&text, "quote bold", Kind::Quote(false))));
        assert!(written.entities.contains(&entity(&text, "bold", Kind::Bold)));
        // What is cut short gives the tags before the cut.
        assert_eq!(desktop_tags(&data[..data.len() - 1]).len(), 2);
        assert_eq!(desktop_tags(&[]).len(), 0);
        // A tag outside the text or in the middle of a sign is left out, and
        // so is one whose end cannot even be counted.
        let wrong = [
            (4, 1, "**".to_string()),
            (40, 2, "__".to_string()),
            (3, usize::MAX, "~~".to_string()),
        ];
        assert!(formatted(text.clone(), &wrong).entities.is_empty());
        // More tags than the text has units are not formatting at all.
        let many = vec![(0, 1, "**".to_string()); 20];
        assert!(formatted(text.clone(), &many).entities.is_empty());
        assert_eq!(formatted(text.clone(), &many[..2]).entities.len(), 1);
        // One name may not stand for kinds without end.
        let long = [(0, 2, "**\\".repeat(MOST * 2))];
        assert_eq!(formatted(text, &long).entities.len(), 1);
        let endless = [(MOST as u32 * 2).to_be_bytes().to_vec(), packed(0, 1, "**").repeat(MOST * 2)];
        assert_eq!(desktop_tags(&endless.concat()).len(), MOST + 1);
    }

    #[test]
    fn names_stand_for_kinds() {
        let link = |url: &str| Kind::Link(Link::Hidden(url.into()));
        assert_eq!(kinds("**\\__\\~~"), [Kind::Bold, Kind::Italic, Kind::Strike]);
        assert_eq!(kinds("```"), [Kind::Pre(String::new())]);
        assert_eq!(kinds("```c++"), [Kind::Pre("c++".into())]);
        assert_eq!(kinds("mention://123.456:789"), [Kind::Link(Link::User(123))]);
        assert_eq!(kinds("https://t.me/a"), [link("https://t.me/a")]);
        assert_eq!(kinds("tg://resolve?domain=a"), [link("tg://resolve?domain=a")]);
        assert_eq!(kinds("tg:resolve?domain=a"), [link("tg:resolve?domain=a")]);
        assert_eq!(kinds("example.com"), [link("http://example.com")]);
        assert!(kinds("custom-date://1700000000\\iv-marked\\#anchor").is_empty());
        for kind in [Kind::Bold, Kind::Quote(true), Kind::Code, Kind::Custom(9), Kind::Underline] {
            assert_eq!(kinds(&name(&kind).unwrap()), [kind]);
        }
        assert_eq!(name(&Kind::Link(Link::Tag("#a".into()))), None);
    }

    #[test]
    fn only_an_address_is_offered_for_a_link() {
        let offered = |text: &str| link(&ClipboardItem::new_string(text.to_string()));
        assert_eq!(offered(" https://example.com/a \n").as_deref(), Some("https://example.com/a"));
        assert_eq!(offered("example.com"), None);
        assert_eq!(offered("https://example.com and words"), None);
    }
}
