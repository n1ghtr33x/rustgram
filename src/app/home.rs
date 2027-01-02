//! `-workdir` of Launcher::processArguments: another folder for the accounts
//! and the settings, so that several copies of the program live side by side.
//! Without the word nothing here has a say: the folder, and all the names that
//! copies find each other by, stay what they have always been.

use crate::{app::outside, telegram::td};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::LazyLock,
};

pub const FOLDER: &str = "-workdir";

/// The folder that the words of a launch name, unless it is the usual one. One
/// that is not whole is counted from `here`: QDir::absolutePath.
fn chosen(words: impl Iterator<Item = String>, here: &Path, usual: &Path) -> Option<PathBuf> {
    let word = words.skip_while(|word| word != FOLDER).nth(1)?;
    if word.trim().is_empty() || word.starts_with('-') {
        return None;
    }
    let dir: PathBuf = std::path::absolute(here.join(word)).ok()?.components().collect();
    (alike(&dir) != alike(usual)).then_some(dir)
}

/// The same for all the ways to write one folder
fn alike(dir: &Path) -> String {
    let whole = fs::canonicalize(dir).unwrap_or_else(|_| dir.components().collect());
    whole.to_string_lossy().trim_start_matches(r"\\?\").to_lowercase()
}

/// Launcher::customWorkingDir. Made-up chats keep nothing and ask for nothing.
pub fn told() -> Option<&'static Path> {
    static TOLD: LazyLock<Option<PathBuf>> = LazyLock::new(|| {
        if outside::is_demo() {
            return None;
        }
        let dir = chosen(outside::words(), &std::env::current_dir().unwrap_or_default(), &td::usual())?;
        if let Err(error) = fs::create_dir_all(&dir) {
            // The usual accounts are not what was asked for, so it stays at that.
            eprintln!("{}: {error}", dir.display());
        }
        Some(dir)
    });
    TOLD.as_deref()
}

/// What tells the names of this copy from those of the usual one:
/// SingleInstanceLocalServerName. FNV-1a, which is the same in every build.
pub fn mark() -> String {
    told().map(mark_of).unwrap_or_default()
}

fn mark_of(dir: &Path) -> String {
    let step = |sum: u64, byte: u8| (sum ^ u64::from(byte)).wrapping_mul(0x100_0000_01b3);
    format!("-{:016x}", alike(dir).bytes().fold(0xcbf2_9ce4_8422_2325, step))
}

/// What a command that starts this copy says before everything else
pub fn words() -> String {
    told().map(words_of).unwrap_or_default()
}

fn words_of(dir: &Path) -> String {
    let dir = dir.display().to_string();
    // A backslash before the quote would take it in.
    let end = if dir.ends_with('\\') { "\\" } else { "" };
    format!("{FOLDER} \"{dir}{end}\" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_its_own_word_changes_the_folder() {
        // None of these folders is there.
        let (here, usual) = (Path::new(r"Q:\made up\here"), Path::new(r"Q:\made up\usual"));
        let of = |words: &[&str]| chosen(words.iter().map(|word| word.to_string()), here, usual);
        for usual in [
            &[][..],
            &["--tray"],
            &["-scale", "150"],
            &["-workdir"],
            &["-workdir", ""],
            &["-workdir", " "],
            &["-workdir", "--quit"],
            &["--workdir", r"Q:\other"],
            &["-WORKDIR", r"Q:\other"],
            &[r"-workdir=Q:\other"],
            &["tg://resolve?domain=a"],
            // The usual one, however it is written
            &["-workdir", r"Q:\made up\usual"],
            &["-workdir", r"q:\Made Up\USUAL\"],
            &["-workdir", "Q:/made up/usual/."],
            &["-workdir", r"..\usual"],
        ] {
            assert_eq!(of(usual), None, "{usual:?}");
        }
        for (words, dir) in [
            (&["-workdir", r"Q:\other"][..], r"Q:\other"),
            (&["-scale", "150", "-workdir", r"Q:\other\", "--quit"], r"Q:\other"),
            (&["-workdir", "second"], r"Q:\made up\here\second"),
            (&["-workdir", r"..\usual 2"], r"Q:\made up\usual 2"),
            (&["-workdir", r"Q:\"], r"Q:\"),
        ] {
            assert_eq!(of(words), Some(dir.into()), "{words:?}");
        }
    }

    #[test]
    fn copies_of_one_folder_know_each_other() {
        let mark = |dir: &str| mark_of(Path::new(dir));
        assert_eq!(mark(r"Q:\other"), mark(r"q:\OTHER\"));
        assert_ne!(mark(r"Q:\other"), mark(r"Q:\other 2"));
        // Another build has to find the copy of this one.
        assert_eq!(mark("a"), "-af63dc4c8601ec8c");
        assert_eq!(words_of(Path::new(r"Q:\a b")), "-workdir \"Q:\\a b\" ");
        assert_eq!(words_of(Path::new(r"Q:\")), "-workdir \"Q:\\\\\" ");
        // No word was given to the tests.
        assert_eq!((told(), mark_and_words()), (None, (String::new(), String::new())));
        assert_eq!(td::root(), td::usual());
    }

    fn mark_and_words() -> (String, String) {
        (mark(), words())
    }
}
