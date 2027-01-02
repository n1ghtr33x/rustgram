//! Names for the files and folders of an export. What a message or a chat is
//! called was chosen by somebody else, so nothing of it may lead out of the
//! folder of the user or mean something to Windows.

use std::path::Path;

/// The longest name of a file, with its ending. A path may be longer than 260
/// letters: the standard library asks Windows for it in the long form.
const LONGEST: usize = 100;

/// Whether a letter may be in a name. Beside what Windows refuses these are
/// the signs that would end or change a link in a page, and those that turn
/// the direction of the text around, so that `gnp.exe` looks like `exe.png`.
fn fits(ch: char) -> bool {
    !ch.is_control()
        && !"<>:\"/\\|?*#%&".contains(ch)
        && !matches!(ch, '\u{200b}'..='\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}')
}

/// `CON`, `nul.txt` and the like are devices wherever they lie.
fn is_device(name: &str) -> bool {
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let port = |stem: &str| {
        let number = stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT"));
        number.is_some_and(|number| number.chars().count() == 1 && number.contains(|ch: char| ch.is_ascii_digit() || "¹²³".contains(ch)))
    };
    matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$") || port(&stem)
}

/// A name that Windows and links accept, with the ending it had, or nothing
/// when not a letter of it is left.
pub fn plain(name: &str) -> String {
    let name: String = name.chars().map(|ch| if fits(ch) { ch } else { '_' }).collect();
    // Windows drops dots and spaces at the end, and `..` is another folder.
    let name = name.trim_matches([' ', '.']);
    // What is too long is cut before its ending.
    let (stem, end) = match name.rsplit_once('.') {
        Some((stem, end)) if !stem.is_empty() && end.chars().count() <= 10 => (stem, format!(".{end}")),
        _ => (name, String::new()),
    };
    let room = LONGEST - end.chars().count();
    let stem: String = stem.chars().take(room).collect();
    let name = format!("{}{end}", stem.trim_end_matches([' ', '.']));
    if is_device(&name) { format!("_{name}") } else { name }
}

/// The ending of a file with its dot
pub fn ending(path: &Path) -> String {
    let end = path.extension().map(|end| plain(&end.to_string_lossy())).unwrap_or_default();
    if end.is_empty() { end } else { format!(".{end}") }
}

/// The same name with a number when there is such a file or folder already:
/// File::PrepareRelativePath, which finds the ending at the first dot so that
/// `file.tar.xz` stays whole.
pub fn free(folder: &Path, name: &str) -> String {
    let (stem, end) = name.split_at(name.find('.').unwrap_or(name.len()));
    let numbered = (1..).map(|number| format!("{stem} ({number}){end}"));
    let mut names = std::iter::once(name.to_string()).chain(numbered);
    names.find(|name| folder.join(name).symlink_metadata().is_err()).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_leads_out_of_the_folder() {
        for evil in ["..\\..\\x.exe", "../../x", "C:\\Windows\\x", "//server/x", "a:stream", "..", ".", "\0", "x\n.txt"] {
            let name = plain(evil);
            assert!(!name.contains(['\\', '/', ':', '\0', '\n']), "{evil} became {name}");
            assert!(name.is_empty() || Path::new("C:/out").join(&name).parent() == Some(Path::new("C:/out")), "{name}");
            assert!(!name.starts_with('.') && !name.ends_with(['.', ' ']), "{name}");
        }
    }

    #[test]
    fn devices_are_only_files() {
        for device in ["CON", "nul.txt", "Com1.tar.gz", "LPT9", "aux .txt", "COM¹", "conin$"] {
            assert!(plain(device).starts_with('_'), "{device}");
        }
        for name in ["CONTACTS.txt", "com10", "null", "COM", "console.log"] {
            assert_eq!(plain(name), name);
        }
    }

    #[test]
    fn a_long_name_keeps_its_ending() {
        let name = plain(&format!("{}.docx", "я".repeat(400)));
        assert_eq!(name.chars().count(), LONGEST);
        assert!(name.ends_with("я.docx"));
        assert_eq!(plain(&"x".repeat(400)).len(), LONGEST);
        // What only looks like an ending is cut as well.
        assert!(plain(&format!("a.{}", "b".repeat(400))).len() <= LONGEST);
        assert_eq!(plain("  A/B: c. "), "A_B_ c");
        // The letters that turn the text around would hide what it really is.
        assert_eq!(plain("photo\u{202e}gnp.exe"), "photo_gnp.exe");
    }

    #[test]
    fn a_taken_name_gets_a_number() {
        let folder = std::env::temp_dir().join(format!("rustgram-export-names-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        assert_eq!(free(&folder, "a.tar.xz"), "a.tar.xz");
        std::fs::write(folder.join("a.tar.xz"), "").unwrap();
        // For Windows it is the same name.
        assert_eq!(free(&folder, "A.tar.xz"), "A (1).tar.xz");
        std::fs::write(folder.join("a (1).tar.xz"), "").unwrap();
        assert_eq!(free(&folder, "a.tar.xz"), "a (2).tar.xz");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
