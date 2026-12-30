//! The words that a chat is found by: how they begin, also in Latin letters
//! and typed in the other layout of the keyboard. PeerData::fillNames

/// RegExpWordSplit
const SPLIT: &str = "@-+()[]{}<>,.:!_;\"'«»‘’‚“”„";

/// RemoveOneAccent
// ponytail: the letters of European languages; Telegram Desktop has a table of
// everything with a mark over it.
const ACCENTS: [(char, &str); 17] = [
    ('a', "àáâãäåāăą"),
    ('c', "çćĉċč"),
    ('d', "ďđ"),
    ('e', "èéêëēĕėęě"),
    ('g', "ĝğġģ"),
    ('i', "ìíîïĩīĭįı"),
    ('k', "ķ"),
    ('l', "ĺļľŀł"),
    ('n', "ñńņňŉ"),
    ('o', "òóôõöøōŏő"),
    ('r', "ŕŗř"),
    ('s', "śŝşšș"),
    ('t', "ţťŧț"),
    ('u', "ùúûüũūŭůűų"),
    ('y', "ýÿŷ"),
    ('z', "źżž"),
    ('е', "ё"),
];

/// translitLetterRusEng, for small letters
const LATIN: [(&str, &str); 43] = [
    ("ия", "ia"),
    ("ий", "y"),
    ("кс", "x"),
    ("ый", "y"),
    ("ье", "ye"),
    ("а", "a"),
    ("б", "b"),
    ("в", "v"),
    ("г", "g"),
    ("ґ", "g"),
    ("д", "d"),
    ("е", "e"),
    ("є", "ye"),
    ("ж", "zh"),
    ("з", "z"),
    ("и", "i"),
    ("ї", "yi"),
    ("і", "i"),
    ("й", "y"),
    ("к", "k"),
    ("л", "l"),
    ("м", "m"),
    ("н", "n"),
    ("о", "o"),
    ("п", "p"),
    ("р", "r"),
    ("с", "s"),
    ("т", "t"),
    ("у", "u"),
    ("ў", "w"),
    ("ф", "f"),
    ("х", "kh"),
    ("ц", "ts"),
    ("ч", "ch"),
    ("ш", "sh"),
    ("щ", "sch"),
    ("ъ", ""),
    ("ы", "y"),
    ("ь", ""),
    ("э", "e"),
    ("ю", "yu"),
    ("я", "ya"),
    ("александр", "alexander"),
];

/// The keys of the layouts in the same order
const ENGLISH: &str = "qwertyuiop[]asdfghjkl;'zxcvbnm,.";
pub const RUSSIAN: &str = "йцукенгшщзхъфывапролджэячсмитьбю";
const UKRAINIAN: &str = "йцукенгшщзхїфівапролджєячсмитьбю";

fn plain(letter: char) -> char {
    let found = ACCENTS.iter().find(|(_, with)| !letter.is_ascii() && with.contains(letter));
    found.map_or(letter, |(plain, _)| *plain)
}

fn latin(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(first) = rest.chars().next() {
        // The longest one that fits: a name, then a pair, then a letter
        let found = LATIN.iter().filter(|(from, _)| rest.starts_with(from)).max_by_key(|(from, _)| from.len());
        match found {
            Some((from, to)) => {
                out.push_str(to);
                rest = &rest[from.len()..];
            }
            None => {
                out.push(first);
                rest = &rest[first.len_utf8()..];
            }
        }
    }
    out
}

/// What the same keys type in the other layout
pub fn switched(text: &str, other: &str) -> String {
    let key = |letter: char| {
        let there = |from: &str, to: &str| from.chars().position(|c| c == letter).and_then(|at| to.chars().nth(at));
        there(ENGLISH, other).or_else(|| there(other, ENGLISH)).unwrap_or(letter)
    };
    text.chars().map(key).collect()
}

/// PrepareSearchWords
pub fn words(text: &str) -> Vec<String> {
    let clean: String = text.to_lowercase().chars().map(plain).collect();
    let words = clean.split(|c: char| c.is_whitespace() || SPLIT.contains(c));
    words.filter(|word| !word.is_empty()).map(String::from).collect()
}

/// Everything that a chat with these names is found by
pub fn index(names: &str) -> Vec<String> {
    let names: String = names.to_lowercase().chars().map(plain).collect();
    let mut all = names.clone();
    if names.chars().any(|c| ('а'..='я').contains(&c)) {
        all = format!("{all} {}", latin(&names));
    }
    let all = format!("{all} {} {}", switched(&all, RUSSIAN), switched(&all, UKRAINIAN));
    let mut found = words(&all);
    found.sort();
    found.dedup();
    found
}

/// MatchesNameWords: every word of the query begins one of the names.
pub fn fits(index: &[String], query: &[String]) -> bool {
    query.iter().all(|word| index.iter().any(|name| name.starts_with(word.as_str())))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chats_are_found_by_how_their_words_begin() {
        let found = |names: &str, query: &str| fits(&index(names), &words(query));
        assert!(found("Аня Ветрова", "вет ан") && !found("Аня Ветрова", "трова"));
        // In Latin letters, in the other layout, and by the username
        assert!(found("Аня Ветрова", "vetr") && found("Аня Ветрова", "dtnhj") && found("Rust Books", "кгые"));
        assert!(found("Аня anya_vetrova", "@anya") && found("Александр", "alexan"));
        assert!(found("Пётр", "петр") && found("Петр", "пётр") && found("Café", "cafe"));
        assert!(!found("Паша", "маша") && found("Новости (Rust)", "rust"));
    }
}
