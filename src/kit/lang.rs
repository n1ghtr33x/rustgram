//! Words of the interface, by the keys of Telegram Desktop's language files.
//!
//! `en.strings` is its `lang.strings` and `ru.strings` its official Russian
//! pack. What Telegram Desktop has no words for is in `own.en.strings` and
//! `own.ru.strings`. The language is named in `layout.txt`, and the words of
//! any other one come from `lang_pack`.

use std::{
    collections::HashMap,
    sync::{LazyLock, PoisonError, RwLock},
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

pub type Strings = HashMap<String, String>;

/// A language: the code that names its rule for numbers, and its words
type Lang = (String, &'static Strings);

static ENGLISH: LazyLock<Strings> = LazyLock::new(|| parse(EN));
static RUSSIAN: LazyLock<Strings> = LazyLock::new(|| parse(RU));

/// The words of a language that is neither Russian nor English
#[derive(Clone)]
pub struct Pack {
    /// The code of its rule for numbers
    pub plural: String,
    /// The language that stands in where it has no words, besides English
    pub base: String,
    pub words: Strings,
}

/// What is chosen: its code, and the languages where the words are looked
/// for. English is the last one and has every key.
struct Chosen {
    code: String,
    langs: Vec<Lang>,
}

static CHOSEN: RwLock<Option<&'static Chosen>> = RwLock::new(None);

fn chosen() -> &'static Chosen {
    let now = *CHOSEN.read().unwrap_or_else(PoisonError::into_inner);
    now.unwrap_or_else(|| put("", None))
}

/// The words are of this language from now on: Russian without a code. A code
/// without its words gives English. What is drawn already is drawn anew by
/// who calls.
pub fn choose(code: &str, pack: Option<Pack>) {
    put(code, pack);
}

fn put(code: &str, pack: Option<Pack>) -> &'static Chosen {
    let known = |code: &str| match code {
        "" | "ru" => Some(("ru".into(), &*RUSSIAN)),
        _ => None,
    };
    let mut langs: Vec<Lang> = known(code).into_iter().collect();
    if let Some(Pack { plural, base, words }) = pack {
        // ponytail: the words live as long as the program, some megabytes for every change of the language
        langs.push((plural, Box::leak(Box::new(words))));
        langs.extend(known(&base).filter(|_| !base.is_empty()));
    }
    langs.push(("en".into(), &*ENGLISH));
    let code = if code.is_empty() { "ru" } else { code };
    let chosen: &'static Chosen = Box::leak(Box::new(Chosen { code: code.into(), langs }));
    *CHOSEN.write().unwrap_or_else(PoisonError::into_inner) = Some(chosen);
    chosen
}

/// The code of the language of the interface, such as `ru` or `pt-br`
pub fn code() -> &'static str {
    &chosen().code
}

/// The English words of a key, by which others are checked
pub fn english(key: &str) -> Option<&'static str> {
    ENGLISH.get(key).map(String::as_str)
}

/// The words of a key in a language that is not chosen yet
pub fn of(code: &str, pack: Option<&Pack>, key: &str) -> String {
    let russian = code == "ru" || pack.is_some_and(|pack| pack.base == "ru");
    let own = pack.and_then(|pack| pack.words.get(key)).or_else(|| RUSSIAN.get(key).filter(|_| russian));
    own.map(String::as_str).or_else(|| english(key)).unwrap_or_default().into()
}

/// Reads `"key" = "value";` the way Telegram Desktop does. Comments are left
/// out, but not what looks like one inside a value.
pub fn parse(text: &str) -> Strings {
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

/// Which words a number takes: the ChoosePlural of Telegram Desktop, where a
/// number counts without its sign. Languages of a few people that are not
/// here go by the English rule.
fn form(rule: &str, count: i64) -> &'static str {
    let n = count.unsigned_abs();
    let (ten, hundred) = (n % 10, n % 100);
    let one = ten == 1 && hundred != 11;
    let few = (2..=4).contains(&ten) && !(12..=14).contains(&hundred);
    // "pt-br" goes by the rule of "pt", but Portuguese of Portugal by its own.
    let rule = match rule {
        "pt_PT" | "pt-pt" => "en",
        rule => rule.split(['-', '_']).next().unwrap_or(rule),
    };
    match rule {
        "ru" | "uk" | "be" if few => "few",
        "ru" | "uk" | "be" if one => "one",
        "ru" | "uk" | "be" => "many",
        "bs" | "hr" | "sr" | "sh" if few => "few",
        "bs" | "hr" | "sr" | "sh" | "mk" | "is" if one => "one",
        "bs" | "hr" | "sr" | "sh" | "mk" | "is" => "other",
        "pl" if few => "few",
        "pl" if n != 1 => "many",
        "cs" | "sk" if (2..=4).contains(&n) => "few",
        "lt" if ten >= 2 && !(11..=19).contains(&hundred) => "few",
        "lt" | "lv" if one => "one",
        "lt" => "other",
        "lv" if ten == 0 || (11..=19).contains(&hundred) => "zero",
        "lv" => "other",
        "ro" | "mo" if n == 0 || (n != 1 && (1..=19).contains(&hundred)) => "few",
        "sl" => ["other", "one", "two", "few", "few"].get(hundred as usize).unwrap_or(&"other"),
        "he" | "iw" if n == 2 => "two",
        "he" | "iw" if n > 10 && ten == 0 => "many",
        "ar" => match (n, hundred) {
            (0, _) => "zero",
            (1, _) => "one",
            (2, _) => "two",
            (_, 3..=10) => "few",
            (_, 11..) => "many",
            _ => "other",
        },
        "fr" | "ff" | "hy" | "pt" | "fa" | "hi" | "am" | "bn" | "gu" | "kn" | "mr" | "as" | "zu" | "pa" | "si"
            if n < 2 =>
        {
            "one"
        }
        "zh" | "yue" | "ja" | "ko" | "id" | "in" | "ms" | "jv" | "th" | "vi" | "my" | "lo" | "km" | "bo" => "other",
        _ if n == 1 => "one",
        _ => "other",
    }
}

fn find(langs: &[Lang], key: &str) -> Option<&'static str> {
    langs.iter().find_map(|(_, strings)| strings.get(key)).map(String::as_str)
}

/// The words for a number. The language that has the key also has the rule
/// for it, as in Telegram Desktop.
fn find_plural(langs: &[Lang], key: &str, count: i64) -> Option<&'static str> {
    langs.iter().find_map(|(rule, strings)| {
        let other = strings.get(&format!("{key}#other"))?;
        let exact = strings.get(&format!("{key}#{}", form(rule, count)));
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
    find(&chosen().langs, key).unwrap_or_else(|| missing(key))
}

/// The words for a key that only some languages have
pub fn maybe(key: &str) -> Option<&'static str> {
    find(&chosen().langs, key)
}

/// The words with values in place of the `{names}`.
pub fn tf(key: &str, values: &[(&str, &str)]) -> String {
    fill(find(&chosen().langs, key).unwrap_or_else(|| missing(key)), values)
}

/// The same with values of any kind, written as `format!` writes them.
pub fn say(key: &str, values: &[(&str, &dyn std::fmt::Display)]) -> String {
    let values: Vec<_> = values.iter().map(|(name, value)| (*name, value.to_string())).collect();
    let values: Vec<_> = values.iter().map(|(name, value)| (*name, value.as_str())).collect();
    tf(key, &values)
}

/// One word that goes with a number, without the number
pub fn word(count: i32, key: &str) -> &'static str {
    find_plural(&chosen().langs, key, count.into()).unwrap_or_else(|| {
        missing(key);
        ""
    })
}

/// The words that go with a number, which takes the place of `{count}`.
pub fn tn(key: &str, count: i64, values: &[(&str, &str)]) -> String {
    tn_as(key, count, &count.to_string(), values)
}

/// The same with the number written in another way
pub fn tn_as(key: &str, count: i64, number: &str, values: &[(&str, &str)]) -> String {
    let text = find_plural(&chosen().langs, key, count).unwrap_or_else(|| missing(key));
    fill(text, &[&[("count", number)][..], values].concat())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_language_speaks_before_it_is_chosen() {
        let key = "lng_sure_save_language";
        assert_ne!(of("ru", None, key), of("en", None, key));
        let pack = |base: &str, words: &[(&str, &str)]| Pack {
            plural: "de".into(),
            base: base.into(),
            words: words.iter().map(|(key, value)| (key.to_string(), value.to_string())).collect(),
        };
        assert_eq!(of("de", Some(&pack("", &[(key, "Neustart")])), key), "Neustart");
        assert_eq!(of("de", Some(&pack("", &[])), key), of("en", None, key));
        assert_eq!(of("uk", Some(&pack("ru", &[])), key), of("ru", None, key));
    }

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
        let russian = [1, 2, 5, 11, 21, 22, 25, 101].map(|n| form("ru", n));
        assert_eq!(russian, ["one", "few", "many", "many", "one", "few", "many", "one"]);
        assert_eq!([0, 12, 111, -3].map(|n| form("uk", n)), ["many", "many", "many", "few"]);
        let english = [0, 1, 2, 11, 21, -1].map(|n| form("en", n));
        assert_eq!(english, ["other", "one", "other", "other", "other", "one"]);
        assert_eq!([1, 2, 21, 22].map(|n| form("pl", n)), ["one", "few", "many", "few"]);
        assert_eq!([0, 1, 2].map(|n| form("pt-br", n)), ["one", "one", "other"]);
        assert_eq!([0, 1, 2, 7, 45, 101].map(|n| form("ar", n)), ["zero", "one", "two", "few", "many", "other"]);
        assert_eq!([1, 10, 20, 2].map(|n| form("he", n)), ["one", "other", "many", "two"]);
        assert_eq!([0, 1, 11, 21, 22].map(|n| form("lv", n)), ["zero", "one", "zero", "one", "other"]);
        assert_eq!([1, 3].map(|n| form("ja", n)), ["other", "other"]);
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
        let leak = |words| -> &'static Strings { Box::leak(Box::new(words)) };
        let langs = [("ru".into(), leak(russian)), ("en".into(), leak(english))];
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
            for part in keys.filter(whole).map(|part| part.split('#').next().unwrap()) {
                let there = english.contains_key(part) || english.contains_key(&format!("{part}#other"));
                assert!(there, "{name}: {part}");
            }
        }
    }
}
