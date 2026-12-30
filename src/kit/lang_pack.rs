//! Languages besides Russian and English: a pack of Telegram and a .strings
//! file of the user. Both are written by strangers, so only words for known
//! keys are taken. The ones in use are in a file of our own beside the
//! settings, as in lang/lang_cloud_manager.cpp and lang_file_parser.cpp.

use super::lang::{self, Pack, Strings};
use std::{fs, io::Read, path::Path};

/// kLangFileLimit
const LIMIT: u64 = 4 * 1024 * 1024;
/// The longest words of Telegram Desktop are half as long.
const LONGEST: usize = 8 * 1024;
/// The code in the settings of a file that the user has chosen
pub const OWN: &str = "own-file";
/// Where the words of the chosen language are kept
const FILE: &str = "language.strings";

/// The `{names}` of a text
fn names(text: &str) -> Vec<&str> {
    text.split('{').skip(1).filter_map(|part| Some(part.split_once('}')?.0)).collect()
}

/// Whether words may stand for the English ones. What names a value that is
/// not there, or leads to a site, is not taken.
fn fits(key: &str, value: &str) -> bool {
    let plural = || Some(key.split_once('#')?.0).and_then(|key| lang::english(&format!("{key}#other")));
    let Some(english) = lang::english(key).or_else(plural) else { return false };
    let known = names(english);
    let odd = |c: char| c.is_control() && c != '\n';
    value.len() <= LONGEST
        && !english.contains("://")
        && !value.contains("://")
        && !value.contains(odd)
        && names(value).iter().all(|name| known.contains(name))
        // "one day" goes without its number.
        && known.iter().all(|name| *name == "count" || value.contains(&format!("{{{name}}}")))
}

/// The words of a stranger that can be used
pub fn taken(words: impl IntoIterator<Item = (String, String)>) -> Strings {
    words.into_iter().filter(|(key, value)| fits(key, value)).collect()
}

/// FileParser::ReadFile: UTF-8, or UTF-16 by its mark or by a zero in the first letter
fn text(bytes: &[u8]) -> Option<String> {
    let wide = |bytes: &[u8], read: fn([u8; 2]) -> u16| {
        let units: Vec<u16> = bytes.as_chunks().0.iter().map(|pair| read(*pair)).collect();
        String::from_utf16(&units).ok()
    };
    match bytes {
        [0xFF, 0xFE, rest @ ..] => wide(rest, u16::from_le_bytes),
        [0xFE, 0xFF, rest @ ..] => wide(rest, u16::from_be_bytes),
        [0xEF, 0xBB, 0xBF, rest @ ..] => String::from_utf8(rest.into()).ok(),
        [_, 0, ..] => wide(bytes, u16::from_le_bytes),
        [0, ..] => wide(bytes, u16::from_be_bytes),
        _ => String::from_utf8(bytes.into()).ok(),
    }
}

/// The words of a file, unless it is too big, not a text or has none
fn read(path: &Path) -> Option<Strings> {
    let mut bytes = Vec::new();
    fs::File::open(path).ok()?.take(LIMIT + 1).read_to_end(&mut bytes).ok()?;
    let small = bytes.len() as u64 <= LIMIT;
    small.then(|| text(&bytes)).flatten().map(|text| lang::parse(&text)).filter(|words| !words.is_empty())
}

/// PluralCodeForCustom: the rule for numbers is in the name, as in `lang_uk.strings`
fn plural_of(path: &Path) -> String {
    let name = path.file_stem().unwrap_or_default().to_string_lossy().to_lowercase();
    let code = name.rsplit(['_', '-']).next().unwrap_or_default();
    let short = (2..=3).contains(&code.len()) && code.chars().all(|c| c.is_ascii_lowercase());
    if short { code.into() } else { "en".into() }
}

/// A file that the user has chosen. English stands in for what it lacks.
pub fn open(path: &Path) -> Option<Pack> {
    let words = taken(read(path)?);
    (!words.is_empty()).then(|| Pack { plural: plural_of(path), base: "en".into(), words })
}

/// Keeps the words for the next launch.
pub fn keep(folder: &Path, pack: &Pack) -> std::io::Result<()> {
    let quoted = |text: &str| text.replace('\\', "\\\\").replace('"', "\\\"").replace('\n', "\\n");
    let own = [("#plural", pack.plural.as_str()), ("#base", &pack.base)];
    let words = pack.words.iter().map(|(key, value)| (key.as_str(), value.as_str()));
    let lines: String =
        own.into_iter().chain(words).map(|(key, value)| format!("\"{key}\" = \"{}\";\n", quoted(value))).collect();
    let fresh = folder.join("language.new");
    fs::write(&fresh, lines)?;
    fs::rename(fresh, folder.join(FILE))
}

/// The words that were kept
fn kept(folder: &Path) -> Option<Pack> {
    let mut words = read(&folder.join(FILE))?;
    let [plural, base] = ["#plural", "#base"].map(|key| words.remove(key).unwrap_or_default());
    Some(Pack { plural, base, words: taken(words) })
}

/// The language of the settings, when the program starts
pub fn start(code: &str, folder: &Path) {
    let pack = if matches!(code, "" | "en") { None } else { kept(folder) };
    lang::choose(code, pack);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_strangers_words_are_checked() {
        let words = [
            ("lng_settings_language", "Sprache"),
            (concat!("lng_", "nothing_like_this"), "no"),
            // A name that is not in the English words, or one that is lost
            ("lng_language_switch_apply", "{evil}"),
            ("lng_languages_count#one", "eine Sprache"),
            ("lng_languages_count#few", "{count} Sprachen"),
            ("lng_languages_count#many", "{number} Sprachen"),
            // Another site instead of Telegram's
            ("lng_settings_faq_link", "https://example.com"),
            ("lng_settings_save", "go to https://example.com"),
            ("lng_box_delete", "a\u{202}\u{7}"),
        ];
        let words = taken(words.map(|(key, value)| (key.to_string(), value.to_string())));
        let mut keys: Vec<&str> = words.keys().map(String::as_str).collect();
        keys.sort();
        assert_eq!(keys, ["lng_languages_count#few", "lng_languages_count#one", "lng_settings_language"]);
        assert!(!fits("lng_settings_language", &"a".repeat(LONGEST + 1)));
        assert!(!fits("lng_language_switch_title", "\u{7}"));
    }

    #[test]
    fn files_of_any_kind_are_read_or_refused() {
        let folder = std::env::temp_dir().join(format!("rustgram-lang-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let file = folder.join("lang_uk.strings");
        let line = r#""lng_settings_language" = "Мова";"#;
        let wide: Vec<u8> = line.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let marked = [&[0xFF, 0xFE][..], &wide].concat();
        let big = [line.as_bytes(), &vec![b' '; LIMIT as usize]].concat();
        let kinds = [
            (line.as_bytes().to_vec(), true),
            (wide, true),
            (marked, true),
            (big, false),
            (vec![], false),
            (vec![0xC3, 0x28, 0x22], false),
            (vec![0], false),
            (br#""lng_settings_language" = ""#.to_vec(), false),
            (b"PK\x03\x04 no words".to_vec(), false),
        ];
        for (bytes, good) in kinds {
            fs::write(&file, &bytes).unwrap();
            assert_eq!(open(&file).is_some(), good, "{:?}", &bytes[..bytes.len().min(20)]);
        }
        let words = taken([("lng_language_not_ready_about".into(), "\"{lang_name}\" \\ \n {link}".into())]);
        assert_eq!(words.len(), 1);
        keep(&folder, &Pack { plural: "uk".into(), base: "ru".into(), words: words.clone() }).unwrap();
        let pack = kept(&folder).unwrap();
        assert_eq!((pack.plural.as_str(), pack.base.as_str(), pack.words), ("uk", "ru", words));
        fs::remove_dir_all(folder).unwrap();
        assert_eq!(plural_of(&file), "uk");
        assert_eq!(plural_of(Path::new("strings.strings")), "en");
    }
}
