//! Words of the interface, by the keys of Telegram Desktop's language files.
//!
//! `en.strings` is its `lang.strings` and `ru.strings` its official Russian
//! pack. What Telegram Desktop has no words for is in `own.en.strings` and
//! `own.ru.strings`. The language is named in `layout.txt`.

use std::{
    collections::HashMap,
    sync::{
        LazyLock,
        atomic::{AtomicBool, Ordering},
    },
};

const EN: &str = concat!(
    include_str!("../../assets/lang/en.strings"),
    "\n",
    include_str!("../../assets/lang/own.en.strings")
);
const RU: &str = concat!(
    include_str!("../../assets/lang/ru.strings"),
    "\n",
    include_str!("../../assets/lang/own.ru.strings")
);

type Strings = HashMap<String, String>;

/// Whether the user has chosen English and not Russian. `main` says it once,
/// and it is read when the first words are asked for, so another language
/// takes another launch.
pub static ENGLISH: AtomicBool = AtomicBool::new(false);

/// The chosen language and then English, which has every key. Each comes with
/// whether its numbers follow the Russian rules.
static LANGS: LazyLock<Vec<(bool, Strings)>> = LazyLock::new(|| {
    let english = (false, parse(EN));
    match ENGLISH.load(Ordering::Relaxed) {
        true => vec![english],
        false => vec![(true, parse(RU)), english],
    }
});

/// Reads `"key" = "value";` the way Telegram Desktop does. Comments are left
/// out, but not what looks like one inside a value.
fn parse(text: &str) -> Strings {
    let mut strings = Strings::new();
    let mut words = Vec::new();
    let mut rest = text;
    while let Some(at) = rest.find(['"', '/', ';']) {
        let (found, after) = rest[at..].split_at(1);
        rest = match found {
            "\"" => {
                let (word, after) = quoted(after);
                words.push(word);
                after
            }
            ";" => {
                if let Ok([key, value]) = <[String; 2]>::try_from(std::mem::take(&mut words)) {
                    strings.insert(key, value);
                }
                after
            }
            _ if after.starts_with('/') => after.split_once('\n').map_or("", |(_, after)| after),
            _ if after.starts_with('*') => after[1..].split_once("*/").map_or("", |(_, after)| after),
            _ => after,
        };
    }
    strings
}

/// The text before the closing quote and what follows it. Only `\n`, `\"` and
/// `\\` stand for something else.
fn quoted(text: &str) -> (String, &str) {
    let mut word = String::new();
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            '"' => break,
            '\\' => match chars.next() {
                Some('n') => word.push('\n'),
                Some(c @ ('"' | '\\')) => word.push(c),
                other => {
                    word.push('\\');
                    word.extend(other);
                }
            },
            c => word.push(c),
        }
    }
    (word, chars.as_str())
}

/// Which words a number takes: ChoosePlural4ru and ChoosePlural2ast of
/// Telegram Desktop, where a number counts without its sign
fn form(russian: bool, count: i64) -> &'static str {
    let n = count.unsigned_abs();
    match (russian, n % 10, n % 100) {
        (false, ..) if n == 1 => "one",
        (false, ..) => "other",
        (true, 2..=4, tens) if !(12..=14).contains(&tens) => "few",
        (true, 1, tens) if tens != 11 => "one",
        (true, ..) => "many",
    }
}

fn find<'a>(langs: &'a [(bool, Strings)], key: &str) -> Option<&'a str> {
    langs.iter().find_map(|(_, strings)| strings.get(key)).map(String::as_str)
}

/// The words for a number. The language that has the key also has the rule
/// for it, as in Telegram Desktop.
fn find_plural<'a>(langs: &'a [(bool, Strings)], key: &str, count: i64) -> Option<&'a str> {
    langs.iter().find_map(|(russian, strings)| {
        let other = strings.get(&format!("{key}#other"))?;
        let exact = strings.get(&format!("{key}#{}", form(*russian, count)));
        Some(exact.unwrap_or(other).as_str())
    })
}

/// Puts the values where their `{names}` are. Braces inside a value stay as
/// they are, since the name of a chat can be anything.
fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let mut filled = String::new();
    let mut rest = text;
    while let Some((before, after)) = rest.split_once('{') {
        let named = after.split_once('}').and_then(|(name, after)| {
            Some((values.iter().find(|(known, _)| *known == name)?.1, after))
        });
        // A brace that names nothing is a brace.
        let (value, after) = named.unwrap_or(("{", after));
        filled = filled + before + value;
        rest = after;
    }
    filled + rest
}

/// A key without words is a mistake that a test looks for. Should one get
/// through, the user sees the key.
fn missing(key: &str) -> &str {
    if cfg!(debug_assertions) {
        panic!("unknown language key {key}");
    }
    key
}

/// The words for a key of Telegram Desktop, as they are.
pub fn t(key: &'static str) -> &'static str {
    find(&LANGS, key).unwrap_or_else(|| missing(key))
}

/// The words for a key that only some languages have
pub fn maybe(key: &str) -> Option<&'static str> {
    find(&LANGS, key)
}

/// The words with values in place of the `{names}`.
pub fn tf(key: &str, values: &[(&str, &str)]) -> String {
    fill(find(&LANGS, key).unwrap_or_else(|| missing(key)), values)
}

/// The words that go with a number, which takes the place of `{count}`.
pub fn tn(key: &str, count: i64, values: &[(&str, &str)]) -> String {
    let text = find_plural(&LANGS, key, count).unwrap_or_else(|| missing(key));
    let count = count.to_string();
    fill(text, &[&[("count", count.as_str())][..], values].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_are_read_as_telegram_desktop_reads_them() {
        let strings = parse(
            r#"/* "no" = "comment";
            and its second line */

            "a" = "two\nlines, \"quotes\", a \\ and a \tab";
            // "b" = "no";
            "c" =  "https://t.me/** is not a comment"; "d#one"="{count} more";"#,
        );
        assert_eq!(strings.len(), 3);
        assert_eq!(strings["a"], "two\nlines, \"quotes\", a \\ and a \\tab");
        assert_eq!(strings["c"], "https://t.me/** is not a comment");
        assert_eq!(strings["d#one"], "{count} more");
    }

    #[test]
    fn the_files_are_read_whole() {
        for text in [EN, RU] {
            let lines = text.lines().filter(|line| line.starts_with('"')).count();
            assert!(lines > 9000);
            assert_eq!(parse(text).len(), lines);
        }
    }

    #[test]
    fn numbers_choose_their_words() {
        let russian = [1, 2, 5, 11, 21, 22, 25, 101].map(|n| form(true, n));
        assert_eq!(russian, ["one", "few", "many", "many", "one", "few", "many", "one"]);
        assert_eq!([0, 12, 111, -3].map(|n| form(true, n)), ["many", "many", "many", "few"]);
        let english = [0, 1, 2, 11, 21, -1].map(|n| form(false, n));
        assert_eq!(english, ["other", "one", "other", "other", "other", "one"]);
    }

    #[test]
    fn english_stands_in_with_its_own_rule() {
        let russian = parse(
            r#""day#one" = "{count} день"; "day#few" = "{count} дня"; "day#many" = "{count} дней";
            "day#other" = "{count} дня"; "hi" = "Привет, {name}!";"#,
        );
        let english = parse(
            r#""day#one" = "{count} day"; "day#other" = "{count} days"; "hi" = "Hi, {name}!";
            "new#one" = "{count} thing"; "new#other" = "{count} things"; "only" = "English";"#,
        );
        let langs = [(true, russian), (false, english)];
        assert_eq!(find(&langs, "hi"), Some("Привет, {name}!"));
        assert_eq!(find(&langs, "only"), Some("English"));
        assert_eq!(find(&langs, "nothing"), None);
        assert_eq!(find_plural(&langs, "day", 22), Some("{count} дня"));
        assert_eq!(find_plural(&langs, "day", 5), Some("{count} дней"));
        // In Russian 21 goes with one, but these words are English.
        assert_eq!(find_plural(&langs, "new", 21), Some("{count} things"));
        assert_eq!(find_plural(&langs[1..], "day", 1), Some("{count} day"));
        assert_eq!(find_plural(&langs, "hi", 1), None);
    }

    #[test]
    fn values_take_their_places() {
        let values = [("text", "{from}"), ("from", "Лена")];
        assert_eq!(fill("{from}: {text}", &values), "Лена: {from}");
        assert_eq!(fill("a {b} and {c", &values), "a {b} and {c");
        assert_eq!(fill("as it is", &[]), "as it is");
    }

    #[test]
    fn every_key_used_in_the_sources_has_words() {
        let english = parse(EN);
        for (name, source) in crate::app::hidden::sources() {
            for (call, form) in [("t(\"", ""), ("tf(\"", ""), ("tn(\"", "#other")] {
                let mut parts = source.split(call);
                let mut before = parts.next().unwrap();
                for part in parts {
                    let key = part.split('"').next().unwrap();
                    // `get("` and its like end with the same letters.
                    let other = before.ends_with(|c: char| c.is_alphanumeric() || c == '_');
                    assert!(other || english.contains_key(&format!("{key}{form}")), "{name}: {key}");
                    before = part;
                }
            }
            // Keys go through tables and conditions too.
            let whole = |part: &&str| !part.ends_with('_') && !part.contains('{');
            let keys = source.split('"').filter(|part| part.starts_with("lng_") || part.starts_with("own_"));
            for part in keys.filter(whole) {
                let there = english.contains_key(part) || english.contains_key(&format!("{part}#other"));
                assert!(there, "{name}: {part}");
            }
        }
    }
}
