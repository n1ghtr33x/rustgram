//! Where words and paragraphs begin and end in a text field. The rules are
//! those of Qt's text cursor, which Telegram Desktop uses for Ctrl with the
//! arrows, for deleting by words and for double and triple clicks.

use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

/// The signs that part words besides spaces: `QTextEngine::atWordSeparator`.
fn separator(ch: char) -> bool {
    ".,?!@#$:;-<>[](){}=/+%&^*'\"`~|\\".contains(ch)
}

fn letter(ch: char) -> bool {
    !ch.is_whitespace() && !separator(ch)
}

/// The paragraph around a place, without its line breaks.
pub fn paragraph(text: &str, at: usize) -> Range<usize> {
    let start = text[..at].rfind('\n').map_or(0, |found| found + 1);
    start..text[at..].find('\n').map_or(text.len(), |found| at + found)
}

/// What is left of the start of a paragraph after a step back by a word:
/// spaces are passed first, then a run of signs or a run of letters.
fn back(before: &str) -> usize {
    let rest = before.trim_end_matches(char::is_whitespace);
    let rest = match rest.chars().next_back() {
        Some(ch) if separator(ch) => rest.trim_end_matches(separator),
        _ => rest.trim_end_matches(letter),
    };
    rest.len()
}

/// How far a word reaches into the rest of a paragraph: a run of signs or a
/// run of letters.
fn forth(after: &str) -> usize {
    let rest = match after.chars().next() {
        Some(ch) if separator(ch) => after.trim_start_matches(separator),
        _ => after.trim_start_matches(letter),
    };
    after.len() - rest.len()
}

/// The start of the sign that a place of a paragraph is in. An emoji made of
/// several signs is not cut, even when one of them parts words: the keys
/// with `#` and `*` are such.
fn floor(line: &str, at: usize) -> usize {
    let starts = line.grapheme_indices(true).map(|(start, _)| start).chain([line.len()]);
    starts.take_while(|start| *start <= at).last().unwrap_or(0)
}

/// The end of that sign.
fn ceil(line: &str, at: usize) -> usize {
    let ends = line.grapheme_indices(true).map(|(start, sign)| start + sign.len());
    std::iter::once(0).chain(ends).find(|end| *end >= at).unwrap_or(line.len())
}

/// Where Ctrl+Left takes the cursor. From the start of a paragraph it goes to
/// the end of the one before.
pub fn before(text: &str, at: usize) -> usize {
    let line = paragraph(text, at);
    if at == line.start {
        return at.saturating_sub(1);
    }
    line.start + floor(&text[line.clone()], back(&text[line.start..at]))
}

/// Where Ctrl+Right takes the cursor: past the word and the spaces after it.
/// From the end of a paragraph it goes to the start of the next one.
pub fn after(text: &str, at: usize) -> usize {
    let line = paragraph(text, at);
    if at == line.end {
        return (at + 1).min(text.len());
    }
    let (rest, from) = (&text[line.clone()], at - line.start);
    let word = ceil(rest, from + forth(&rest[from..]));
    line.end - rest[word..].trim_start_matches(char::is_whitespace).len()
}

/// One sign further from a place, or one back.
pub fn sign(text: &str, at: usize, forward: bool) -> usize {
    match forward {
        true => at + text[at..].graphemes(true).next().map_or(0, str::len),
        false => at - text[..at].graphemes(true).next_back().map_or(0, str::len),
    }
}

/// The word that a double click at a place takes.
pub fn word(text: &str, at: usize) -> Range<usize> {
    let line = paragraph(text, at);
    let (rest, from) = (&text[line.clone()], at - line.start);
    let start = if from == 0 {
        0
    } else if from == rest.len() && !rest.ends_with(letter) {
        // After the last space or sign of a paragraph there is no word.
        from
    } else {
        // One sign further and back, so that the start of a word is its own.
        let next = rest[from..].chars().next().map_or(0, char::len_utf8);
        floor(rest, back(&rest[..from + next]))
    };
    line.start + start..line.start + ceil(rest, start + forth(&rest[start..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The text without the bar and where the bar was.
    fn bar(marked: &str) -> (String, usize) {
        (marked.replace('|', ""), marked.find('|').unwrap())
    }

    fn left(marked: &str) -> String {
        let (mut text, at) = bar(marked);
        text.insert(before(&text, at), '|');
        text
    }

    fn right(marked: &str) -> String {
        let (mut text, at) = bar(marked);
        text.insert(after(&text, at), '|');
        text
    }

    fn clicked(marked: &str) -> String {
        let (text, at) = bar(marked);
        text[word(&text, at)].to_string()
    }

    #[test]
    fn the_cursor_steps_over_words() {
        assert_eq!(left("hello world|"), "hello |world");
        assert_eq!(left("hello |world"), "|hello world");
        assert_eq!(left("hello   |world"), "|hello   world");
        assert_eq!(left("hel|lo"), "|hello");
        assert_eq!(right("|hello world"), "hello |world");
        assert_eq!(right("hello| world"), "hello |world");
        assert_eq!(right("hello |world"), "hello world|");
        assert_eq!(right("hel|lo  world"), "hello  |world");
        // Nothing moves at the ends of the text.
        assert_eq!(left("|hello"), "|hello");
        assert_eq!(right("hello|"), "hello|");
    }

    #[test]
    fn signs_are_words_of_their_own() {
        assert_eq!(left("wait... what|"), "wait... |what");
        assert_eq!(left("wait... |what"), "wait|... what");
        assert_eq!(left("wait|... what"), "|wait... what");
        assert_eq!(right("|wait... what"), "wait|... what");
        assert_eq!(right("wait|... what"), "wait... |what");
        assert_eq!(left("a@b.c|"), "a@b.|c");
        assert_eq!(left("a@b.|c"), "a@b|.c");
        // The underscore is a letter for Qt.
        assert_eq!(left("snake_case|"), "|snake_case");
    }

    #[test]
    fn cyrillic_and_emoji_are_letters() {
        assert_eq!(left("привет, мир|"), "привет, |мир");
        assert_eq!(left("привет, |мир"), "привет|, мир");
        assert_eq!(left("привет|, мир"), "|привет, мир");
        assert_eq!(right("|привет, мир"), "привет|, мир");
        assert_eq!(right("привет|, мир"), "привет, |мир");
        assert_eq!(left("да 😀👍 нет|"), "да 😀👍 |нет");
        assert_eq!(left("да 😀👍 |нет"), "да |😀👍 нет");
        assert_eq!(right("да |😀👍 нет"), "да 😀👍 |нет");
        // A family is one emoji of many signs: no step ends inside it.
        assert_eq!(left("я 👨‍👩‍👧|"), "я |👨‍👩‍👧");
    }

    #[test]
    fn a_key_with_a_sign_is_not_cut() {
        // "#" parts words, but with the two signs after it it is one emoji.
        assert_eq!(left("a #\u{FE0F}\u{20E3}|"), "a |#\u{FE0F}\u{20E3}");
        assert_eq!(right("a |#\u{FE0F}\u{20E3} b"), "a #\u{FE0F}\u{20E3} |b");
        assert_eq!(left("a *\u{FE0F}\u{20E3} |b"), "a |*\u{FE0F}\u{20E3} b");
        assert_eq!(clicked("a |*\u{FE0F}\u{20E3} b"), "*\u{FE0F}\u{20E3}");
    }

    #[test]
    fn paragraphs_are_left_one_step_at_a_time() {
        assert_eq!(left("раз\n|два"), "раз|\nдва");
        assert_eq!(left("раз|\nдва"), "|раз\nдва");
        assert_eq!(right("раз|\nдва"), "раз\n|два");
        assert_eq!(right("раз |\nдва"), "раз \n|два");
        assert_eq!(right("р|аз  \nдва"), "раз  |\nдва");
        assert_eq!(left("раз\n\n|два"), "раз\n|\nдва");
    }

    #[test]
    fn a_double_click_takes_a_word() {
        assert_eq!(clicked("hello wor|ld"), "world");
        assert_eq!(clicked("hello |world"), "world");
        assert_eq!(clicked("hello| world"), "hello");
        assert_eq!(clicked("|hello world"), "hello");
        assert_eq!(clicked("привет, ми|р!"), "мир");
        // Between a word and a sign Qt takes the sign.
        assert_eq!(clicked("привет|, мир"), ",");
        assert_eq!(clicked("приве|т, мир"), "привет");
        assert_eq!(clicked("wait.|.. what"), "...");
        assert_eq!(clicked("да 😀|👍 нет"), "😀👍");
        assert_eq!(clicked("раз\nдв|а\nтри"), "два");
        assert_eq!(clicked("раз, |"), "");
        assert_eq!(clicked("|"), "");
    }

    #[test]
    fn a_triple_click_takes_a_paragraph() {
        let (text, at) = bar("раз\nдва и |три\nчетыре");
        assert_eq!(&text[paragraph(&text, at)], "два и три");
        let (text, at) = bar("раз\n|\nтри");
        assert_eq!(&text[paragraph(&text, at)], "");
        let (text, at) = bar("раз|");
        assert_eq!(&text[paragraph(&text, at)], "раз");
    }
}
