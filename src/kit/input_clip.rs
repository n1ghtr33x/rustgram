//! Formatted text in the clipboard. A copy carries its formatting beside the
//! plain text, as in Telegram Desktop and in its formats too, and a paste
//! reads what either program has put there.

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
    core::{PCWSTR, w},
};

/// The formats of Telegram Desktop: the text of a field in UTF-8, and its
/// tags (`TagsTextMimeType`, `TagsMimeType`).
const DESKTOP_TEXT: PCWSTR = w!("application/x-td-field-text");
const DESKTOP_TAGS: PCWSTR = w!("application/x-td-field-tags");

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
    if tags.len() > MOST {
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
            // changes; the piece before is among the last ones. Two of the
            // same custom emoji side by side are two all the same.
            let joins = !matches!(kind, Kind::Custom(_));
            let before = |entity: &&mut Entity| joins && entity.kind == kind && entity.range.end == start;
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

/// What the formats of Telegram Desktop say. Its tags lie one after another,
/// so it takes no more of them than the text has units, and neither does this.
fn from_desktop(text: String, tags: &[Tag]) -> Written {
    if tags.len() > units(&text) {
        return text.into();
    }
    formatted(text, tags)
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

/// The name of a kind where Telegram Desktop reads it from another program.
fn desktop_name(kind: &Kind) -> Option<String> {
    let plain = |language: &str| language.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'+');
    match kind {
        // Its tag for a person has a key of that person in it, which only
        // Telegram Desktop knows, and the tag of another account is dropped.
        Kind::Link(Link::User(_)) => None,
        // ConvertEntitiesToTextTags takes no other language.
        Kind::Pre(language) if !plain(language) => Some("```".into()),
        kind => name(kind),
    }
}

/// All the names of a part in one tag: `TagWithAdded` sorts them, and
/// `JoinTag` lets code stand alone, or in a quote.
fn joined(mut names: Vec<&str>) -> String {
    names.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
    names.dedup();
    let mut tag = String::new();
    let mut only_quotes = true;
    for (at, name) in names.into_iter().enumerate() {
        let separate = name == "`" || name == "```";
        if at == 0 {
            tag.push_str(name);
        } else if !separate || (only_quotes && name == "`") {
            tag.push('\\');
            tag.push_str(name);
        }
        only_quotes &= name == ">" || name == ">^";
    }
    tag
}

/// The tags as Telegram Desktop keeps them: one after another and none over
/// another, each with all the formatting of its part
/// (`ConvertEntitiesToTextTags`).
fn desktop_tags_of(written: &Written) -> Vec<Tag> {
    let named = |entity: &Entity| Some((entity.range.clone(), desktop_name(&entity.kind)?));
    let named: Vec<_> = written.entities.iter().filter_map(named).collect();
    let mut edges: Vec<usize> = named.iter().flat_map(|(range, _)| [range.start, range.end]).collect();
    edges.sort_unstable();
    edges.dedup();
    let mut tags: Vec<Tag> = Vec::new();
    for edge in edges.windows(2) {
        let (from, to) = (edge[0], edge[1]);
        let over = named.iter().filter(|(range, _)| range.start <= from && to <= range.end);
        let tag = joined(over.map(|(_, name)| name.as_str()).collect());
        if tag.is_empty() {
            continue;
        }
        let (start, length) = (units(&written.text[..from]), units(&written.text[from..to]));
        // Two of the same custom emoji side by side stay two tags: one tag
        // over both would be one emoji there.
        let joins = !tag.contains("custom-emoji://");
        match tags.last_mut() {
            Some((before, long, same)) if joins && *before + *long == start && *same == tag => *long += length,
            _ => tags.push((start, length, tag)),
        }
    }
    tags
}

/// `SerializeTags`: a `QDataStream` with the number of the tags and, for
/// each, its start, its length and its name in UTF-16. Nothing when a number
/// does not fit: what cannot be read whole is not written.
fn desktop_packed(tags: &[Tag], text: &str) -> Option<Vec<u8>> {
    let number = |number: usize| i32::try_from(number).ok().map(i32::to_be_bytes);
    // A start and a length of a tag are no more than this, nor is their sum.
    number(units(text))?;
    let mut data = number(tags.len())?.to_vec();
    for (start, length, name) in tags {
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
        data.extend(number(*start)?);
        data.extend(number(*length)?);
        data.extend(u32::try_from(name.len()).ok()?.to_be_bytes());
        data.extend(name);
    }
    Some(data)
}

/// What Telegram Desktop reads of a piece of a field beside the plain text,
/// by the names of its formats (`MimeDataFromText`): nothing for a text
/// without formatting.
pub fn desktop_copy(written: &Written) -> Vec<(PCWSTR, Vec<u8>)> {
    let tags = desktop_tags_of(written);
    match desktop_packed(&tags, &written.text).filter(|_| !tags.is_empty()) {
        Some(packed) => vec![(DESKTOP_TEXT, written.text.clone().into_bytes()), (DESKTOP_TAGS, packed)],
        None => Vec::new(),
    }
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
        let name: Vec<u16> = name.as_chunks::<2>().0.iter().map(|pair| u16::from_be_bytes(*pair)).collect();
        Some((start, length, String::from_utf16_lossy(&name)))
    }
    // One more than is taken, so that too many are seen to be too many.
    let count = number(&mut data).unwrap_or(0).min(MOST + 1);
    (0..count).map_while(|_| tag(&mut data)).collect()
}

/// The text and the tags that Telegram Desktop keeps in formats of its own.
fn desktop() -> Option<(Vec<u8>, Vec<u8>)> {
    unsafe {
        let text = RegisterClipboardFormatW(DESKTOP_TEXT);
        let tags = RegisterClipboardFormatW(DESKTOP_TAGS);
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
    Some(from_desktop(text.trim_end_matches('\0').to_string(), &desktop_tags(&tags)))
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
        // One sign may have more kinds of formatting than it has units.
        let both = [Kind::Bold, Kind::Italic].map(|kind| Entity { range: 0..2, kind });
        let both = Written { text: "я".into(), entities: both.to_vec() };
        assert_eq!(kept(super::item(&both).metadata().unwrap()).unwrap().entities.len(), 2);
    }

    #[test]
    fn the_same_custom_emoji_side_by_side_stay_two() {
        let text = "😀😀".to_string();
        let entities = [0..4, 4..8].map(|range| Entity { range, kind: Kind::Custom(7) }).to_vec();
        let written = Written { text: text.clone(), entities };
        assert_eq!(kept(item(&written).metadata().unwrap()).unwrap(), written);
        // Telegram Desktop gets a tag for each, and gives a tag for each.
        let tags = desktop_tags_of(&written);
        assert_eq!(tags, [0, 2].map(|start| (start, 2, "custom-emoji://7".to_string())));
        assert_eq!(from_desktop(text, &tags), written);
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
        assert!(from_desktop(text.clone(), &many).entities.is_empty());
        assert_eq!(formatted(text.clone(), &many[..2]).entities.len(), 1);
        // One name may not stand for kinds without end.
        let long = [(0, 2, "**\\".repeat(MOST * 2))];
        assert_eq!(formatted(text, &long).entities.len(), 1);
        let endless = [(MOST as u32 * 2).to_be_bytes().to_vec(), packed(0, 1, "**").repeat(MOST * 2)];
        assert_eq!(desktop_tags(&endless.concat()).len(), MOST + 1);
    }

    #[test]
    fn telegram_desktop_reads_what_is_copied() {
        let text = "цитата жирный курсив 😀 ссылка\nкод".to_string();
        let link = Kind::Link(Link::Hidden("https://example.com/".into()));
        let entities = vec![
            entity(&text, "цитата жирный курсив", Kind::Quote(false)),
            entity(&text, "жирный курсив", Kind::Bold),
            entity(&text, "курсив", Kind::Italic),
            entity(&text, "😀", Kind::Custom(7)),
            entity(&text, "ссылка", link),
            entity(&text, "код", Kind::Pre("rust".into())),
        ];
        let written = Written { text: text.clone(), entities };
        // One tag after another and none over another, each with all the
        // names of its part in the order of Telegram Desktop.
        let expected = [
            (0, 7, ">"),
            (7, 7, "**\\>"),
            (14, 6, "**\\>\\__"),
            (21, 2, "custom-emoji://7"),
            (24, 6, "https://example.com/"),
            (31, 3, "```rust"),
        ];
        assert_eq!(desktop_tags_of(&written), expected.map(|(start, length, name)| (start, length, name.to_string())));
        // What is written is read back as it was.
        let formats = desktop_copy(&written);
        assert_eq!(formats.len(), 2);
        assert_eq!(formats[0].1, text.as_bytes());
        let back = formatted(String::from_utf8(formats[0].1.clone()).unwrap(), &desktop_tags(&formats[1].1));
        assert_eq!(back.text, text);
        for entity in &written.entities {
            assert!(back.entities.contains(entity), "{entity:?}");
        }
        assert_eq!(back.entities.len(), written.entities.len());
        // `SerializeTags` for one bold letter: the number of tags, the
        // start, the length, the bytes of the name and the name.
        let bold = Written { text: "ab".into(), entities: vec![Entity { range: 0..1, kind: Kind::Bold }] };
        let bytes = [0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 1, 0, 0, 0, 4, 0, b'*', 0, b'*'];
        assert_eq!(desktop_copy(&bold)[1].1, bytes);
        assert_eq!(desktop_tags(&bytes), [(0, 1, "**".to_string())]);
        // The tag of a person is not written, nor a language of other signs.
        let text = "имя код".to_string();
        let odd = vec![
            entity(&text, "имя", Kind::Link(Link::User(42))),
            entity(&text, "код", Kind::Pre("c#".into())),
        ];
        assert_eq!(desktop_tags_of(&Written { text, entities: odd }), [(4, 3, "```".to_string())]);
        // Code stands alone, or in a quote; a block of code only alone.
        assert_eq!(joined(vec!["`", "**"]), "**");
        assert_eq!(joined(vec!["`", ">"]), ">\\`");
        assert_eq!(joined(vec!["```", ">^"]), ">^");
        assert_eq!(joined(vec!["~~", "**", "||", "**"]), "**\\||\\~~");
        // Plain text has nothing beside it.
        assert!(desktop_copy(&"просто".to_string().into()).is_empty());
        // Tags that are too many to count are not written at all.
        assert_eq!(desktop_packed(&[(usize::MAX, 1, "**".into())], "ab"), None);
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
