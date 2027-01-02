//! Text that is being written, with its formatting. Offsets count bytes here and
//! UTF-16 units in Telegram.

use crate::messages::rich::{Entity, Kind, Link};
use std::{mem::discriminant, ops::Range};
use tdlib_rs::{enums::TextEntityType, functions, types};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Written {
    pub text: String,
    pub entities: Vec<Entity>,
}

/// Whether the user could have chosen it. Telegram finds the rest by itself.
fn chosen(kind: &Kind) -> bool {
    !matches!(kind, Kind::Link(link) if !matches!(link, Link::Hidden(_) | Link::User(_)))
}

fn alike(one: &Kind, other: &Kind) -> bool {
    discriminant(one) == discriminant(other)
}

impl From<String> for Written {
    fn from(text: String) -> Self {
        Self { text, entities: Vec::new() }
    }
}

impl Written {
    pub fn new(text: String, entities: &[Entity]) -> Self {
        let entities = entities.iter().filter(|entity| chosen(&entity.kind)).cloned().collect();
        Self { text, entities }
    }

    /// A custom emoji, where `emoji` is what others see in its place
    pub fn custom(emoji: &str, id: i64) -> Self {
        Self { text: emoji.into(), entities: vec![Entity { range: 0..emoji.len(), kind: Kind::Custom(id) }] }
    }

    pub fn read(text: &types::FormattedText) -> Self {
        Self::new(text.text.clone(), &crate::telegram::requests::entities(text))
    }

    pub fn write(&self) -> types::FormattedText {
        let units = |range: Range<usize>| self.text[range].encode_utf16().count() as i32;
        let entity = |entity: &Entity| types::TextEntity {
            offset: units(0..entity.range.start),
            length: units(entity.range.clone()),
            r#type: match &entity.kind {
                Kind::Bold => TextEntityType::Bold,
                Kind::Italic => TextEntityType::Italic,
                Kind::Underline => TextEntityType::Underline,
                Kind::Strike => TextEntityType::Strikethrough,
                Kind::Spoiler => TextEntityType::Spoiler,
                Kind::Code => TextEntityType::Code,
                Kind::Pre(language) if language.is_empty() => TextEntityType::Pre,
                Kind::Pre(language) => TextEntityType::PreCode(types::TextEntityTypePreCode {
                    language: language.clone(),
                }),
                Kind::Quote(false) => TextEntityType::BlockQuote,
                Kind::Quote(true) => TextEntityType::ExpandableBlockQuote,
                Kind::Custom(custom_emoji_id) => {
                    TextEntityType::CustomEmoji(types::TextEntityTypeCustomEmoji {
                        custom_emoji_id: *custom_emoji_id,
                    })
                }
                Kind::Link(Link::User(user_id)) => {
                    TextEntityType::MentionName(types::TextEntityTypeMentionName {
                        user_id: *user_id,
                    })
                }
                Kind::Link(link) => TextEntityType::TextUrl(types::TextEntityTypeTextUrl {
                    url: link.address().unwrap_or_default(),
                }),
            },
        };
        let entities = self.entities.iter().map(entity).collect();
        types::FormattedText { text: self.text.clone(), entities }
    }

    /// Without spaces around it.
    pub fn trim(&self) -> Self {
        self.cut(self.text.len() - self.text.trim_start().len(), self.text.trim())
    }

    pub fn trim_end(&self) -> Self {
        self.cut(0, self.text.trim_end())
    }

    /// This text with another one in the lines under it
    pub fn over(mut self, below: &Self) -> Self {
        if self.text.is_empty() {
            return below.clone();
        }
        if !below.text.is_empty() {
            self.text.push('\n');
            insert(&mut self.entities, self.text.len(), &below.entities);
            self.text += &below.text;
        }
        self
    }

    /// The part between two places, with its formatting
    pub fn part(&self, range: &Range<usize>) -> Self {
        self.cut(range.start, &self.text[range.clone()])
    }

    /// Only the part `text`, which begins at `start`
    pub fn cut(&self, start: usize, text: &str) -> Self {
        let text = text.to_string();
        let inside = |at: usize| at.saturating_sub(start).min(text.len());
        let entities = self
            .entities
            .iter()
            .map(|entity| Entity {
                range: inside(entity.range.start)..inside(entity.range.end),
                kind: entity.kind.clone(),
            })
            .filter(|entity| !entity.range.is_empty())
            .collect();
        Self { text, entities }
    }
}

/// Puts `len` new bytes in place of a part of the text.
pub fn replace(entities: &mut Vec<Entity>, part: &Range<usize>, len: usize) {
    let moved = |at: usize| at - part.end + part.start + len;
    entities.retain_mut(|Entity { range, .. }| {
        if range.end <= part.start {
            return true;
        }
        *range = if range.start >= part.end {
            moved(range.start)..moved(range.end)
        } else if *range == *part {
            // Written anew
            return false;
        } else if range.start <= part.start && range.end >= part.end {
            range.start..moved(range.end)
        } else if range.start < part.start {
            range.start..part.start
        } else if range.end > part.end {
            part.start + len..moved(range.end)
        } else {
            return false;
        };
        range.start < range.end
    });
}

/// The whole lines a part of the text touches, without the last break.
pub fn lines(text: &str, part: &Range<usize>) -> Range<usize> {
    let start = text[..part.start].rfind('\n').map_or(0, |at| at + 1);
    // A selection that ends after a break does not touch the next line.
    let end = if part.end > part.start && text[..part.end].ends_with('\n') { part.end - 1 } else { part.end };
    let end = end.max(start);
    start..text[end..].find('\n').map_or(text.len(), |at| end + at)
}

/// Whether all of a part looks like this.
#[cfg(test)]
pub fn covered(entities: &[Entity], part: &Range<usize>, kind: &Kind) -> bool {
    entities.iter().any(|entity| {
        alike(&entity.kind, kind)
            && entity.range.start <= part.start
            && entity.range.end >= part.end
    })
}

pub fn remove(entities: &mut Vec<Entity>, part: &Range<usize>, matches: impl Fn(&Kind) -> bool) {
    let old = std::mem::take(entities);
    for entity in old {
        let Range { start, end } = entity.range;
        if !matches(&entity.kind) || end <= part.start || start >= part.end {
            entities.push(entity);
            continue;
        }
        for range in [start..part.start, part.end..end] {
            if range.start < range.end {
                entities.push(Entity { range, kind: entity.kind.clone() });
            }
        }
    }
}

pub fn add(entities: &mut Vec<Entity>, part: &Range<usize>, kind: Kind) {
    if part.is_empty() {
        return;
    }
    if matches!(kind, Kind::Link(_) | Kind::Pre(_) | Kind::Quote(_)) {
        remove(entities, part, |other| alike(other, &kind));
        entities.push(Entity { range: part.clone(), kind });
        return;
    }
    // Together with what it touches
    let mut range = part.clone();
    entities.retain(|entity| {
        let touches = alike(&entity.kind, &kind)
            && entity.range.start <= part.end
            && entity.range.end >= part.start;
        if touches {
            range = range.start.min(entity.range.start)..range.end.max(entity.range.end);
        }
        !touches
    });
    entities.push(Entity { range, kind });
}

/// Adds the formatting of a text that has been put in at `at`.
pub fn insert(entities: &mut Vec<Entity>, at: usize, new: &[Entity]) {
    for Entity { range, kind } in new {
        let range = range.start + at..range.end + at;
        // Two custom emoji side by side stay two.
        if matches!(kind, Kind::Custom(_)) {
            entities.push(Entity { range, kind: kind.clone() });
        } else {
            add(entities, &range, kind.clone());
        }
    }
}

/// Turns `**bold**`, `__italic__`, `` `code` ``, `~~strike~~` and `||spoiler||` into formatting.
pub async fn markdown(text: &mut types::FormattedText, client: i32) {
    if let Ok(tdlib_rs::enums::FormattedText::FormattedText(parsed)) =
        functions::parse_markdown(text.clone(), client).await
    {
        *text = parsed;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bold(range: Range<usize>) -> Entity {
        Entity { range, kind: Kind::Bold }
    }

    #[test]
    fn telegram_counts_in_units() {
        let text = "да 😀 нет".to_string();
        let at = text.find("нет").unwrap();
        let link = Kind::Link(Link::Hidden("https://example.com".into()));
        let entities = vec![bold(0..9), Entity { range: at..text.len(), kind: link }];
        let written = Written { text, entities };
        let sent = written.write();
        let places: Vec<_> = sent.entities.iter().map(|e| (e.offset, e.length)).collect();
        assert_eq!(places, [(0, 5), (6, 3)]);
        assert_eq!(Written::read(&sent), written);
    }

    #[test]
    fn formatting_follows_the_text() {
        let after = |part: Range<usize>, len| {
            let mut entities = vec![bold(4..8)];
            replace(&mut entities, &part, len);
            entities.first().map(|entity| entity.range.clone())
        };
        // Before, at the edges, inside
        assert_eq!(after(0..0, 2), Some(6..10));
        assert_eq!(after(4..4, 1), Some(5..9));
        assert_eq!(after(8..8, 1), Some(4..8));
        assert_eq!(after(6..6, 1), Some(4..9));
        // Parts and all of it
        assert_eq!(after(2..6, 1), Some(3..5));
        assert_eq!(after(6..9, 1), Some(4..6));
        assert_eq!(after(7..8, 0), Some(4..7));
        assert_eq!(after(4..8, 3), None);
        assert_eq!(after(0..9, 0), None);
    }

    #[test]
    fn formatting_is_put_on_and_taken_off() {
        let mut entities = Vec::new();
        add(&mut entities, &(0..4), Kind::Bold);
        add(&mut entities, &(4..8), Kind::Bold);
        add(&mut entities, &(2..6), Kind::Italic);
        assert!(covered(&entities, &(1..7), &Kind::Bold));
        assert!(!covered(&entities, &(1..7), &Kind::Italic));
        remove(&mut entities, &(3..5), |kind| *kind == Kind::Bold);
        assert_eq!(entities[0..2], [bold(0..3), bold(5..8)]);
        assert!(covered(&entities, &(2..6), &Kind::Italic));
        // One address in place of another
        let link = |to: &str| Kind::Link(Link::Hidden(to.into()));
        let mut entities = Vec::new();
        add(&mut entities, &(0..8), link("a"));
        add(&mut entities, &(2..4), link("b"));
        assert_eq!(entities.len(), 3);
    }

    #[test]
    fn quotes_take_whole_lines() {
        let text = "раз\nдва\nтри";
        let at = |part: &str| text.find(part).unwrap();
        assert_eq!(&text[lines(text, &(2..2))], "раз");
        let middle = at("два") + 2;
        assert_eq!(&text[lines(text, &(middle..middle))], "два");
        assert_eq!(&text[lines(text, &(2..middle))], "раз\nдва");
        assert_eq!(&text[lines(text, &(0..at("два")))], "раз");
        assert_eq!(&text[lines(text, &(middle..text.len()))], "два\nтри");
        assert_eq!(lines("", &(0..0)), 0..0);
        assert_eq!(lines("а\n", &(3..3)), 3..3);
    }

    #[test]
    fn blocks_reach_telegram_and_come_back() {
        let text = "раз\nдва\nтри".to_string();
        let entity = |part: &str, kind| {
            let start = text.find(part).unwrap();
            Entity { range: start..start + part.len(), kind }
        };
        let entities = vec![
            entity("раз", Kind::Quote(false)),
            entity("два", Kind::Quote(true)),
            entity("три", Kind::Pre("rust".into())),
        ];
        let written = Written { text: text.clone(), entities };
        assert_eq!(Written::read(&written.write()), written);
    }

    #[test]
    fn a_piece_is_taken_out_and_put_in_with_its_formatting() {
        let text = "раз два три".to_string();
        let at = |part: &str| text.find(part).unwrap();
        let custom = |range: Range<usize>, id| Entity { range, kind: Kind::Custom(id) };
        let written = Written {
            text: text.clone(),
            entities: vec![bold(at("аз")..at("три")), custom(at("три")..text.len(), 5)],
        };
        let piece = written.part(&(at("два")..text.len()));
        assert_eq!(piece.text, "два три");
        assert_eq!(piece.entities, [bold(0..7), custom(7..13, 5)]);
        // Bold words join the bold ones they touch; emoji stay apart.
        let mut entities = vec![bold(0..4), custom(4..10, 1)];
        insert(&mut entities, 4, &piece.entities);
        assert_eq!(entities, [custom(4..10, 1), bold(0..11), custom(11..17, 5)]);
    }

    #[test]
    fn spaces_are_cut_with_their_formatting() {
        let written = Written { text: "  раз ".into(), entities: vec![bold(0..4), bold(8..9)] };
        let trimmed = written.trim();
        assert_eq!((trimmed.text.as_str(), trimmed.entities), ("раз", vec![bold(0..2)]));
    }
}
