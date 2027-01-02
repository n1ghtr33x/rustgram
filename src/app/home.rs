//! `-workdir` of Launcher::processArguments: another folder for the accounts
//! and the settings, so that several copies of the program live side by side.
//! Without the word nothing here has a say: the folder, and all the names that
//! copies find each other by, stay what they have always been.

use crate::{
    app::{hidden, outside},
    kit::lang::say,
    telegram::td,
};
use std::{
    fs, io,
    path::{Component, Path, PathBuf},
    sync::LazyLock,
};
use windows::{
    Win32::UI::WindowsAndMessaging::{MB_ICONERROR, MB_SETFOREGROUND, MessageBoxW},
    core::{HSTRING, w},
};

pub const FOLDER: &str = "-workdir";

/// The folder that the words of a launch name, unless it is the usual one. One
/// that is not whole is counted from `here`: QDir::absolutePath.
fn chosen(words: impl Iterator<Item = String>, here: &Path, usual: &Path) -> Option<PathBuf> {
    let word = words.skip_while(|word| word != FOLDER).nth(1)?;
    if word.trim().is_empty() || word.starts_with('-') {
        return None;
    }
    let dir = here.join(word);
    // What Windows does not understand stays as it is, for `made` to refuse.
    let dir: PathBuf = std::path::absolute(&dir).unwrap_or(dir).components().collect();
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
        chosen(outside::words(), &std::env::current_dir().unwrap_or_default(), &td::usual())
    });
    TOLD.as_deref()
}

/// Makes the folder if it is not there yet. No name in Windows has these signs.
/// A quote is among them when the path ended with a backslash before it: then
/// Windows takes the words behind it for the rest of the path.
fn made(dir: &Path) -> io::Result<()> {
    let bad = |c: char| c.is_control() || r#"<>:"/|?*"#.contains(c);
    if dir.components().any(|part| matches!(part, Component::Normal(name) if name.to_string_lossy().contains(bad))) {
        return Err(io::ErrorKind::InvalidFilename.into());
    }
    fs::create_dir_all(dir)
}

/// Before anything is read or written: the folder that the launch has named is
/// there, or the program ends. The usual accounts are not what was asked for.
pub fn ready() {
    let Some(dir) = told() else { return };
    let Err(error) = made(dir) else { return };
    let words = say("own_workdir_failed", &[("folder", &dir.display()), ("error", &error)]);
    eprintln!("{words}");
    if !hidden::on() {
        // SAFETY: a plain box, and its words live until it is closed.
        unsafe { MessageBoxW(None, &HSTRING::from(words), w!("Rustgram"), MB_ICONERROR | MB_SETFOREGROUND) };
    }
    std::process::exit(2);
}

/// What tells the names of this copy from those of the usual one:
/// SingleInstanceLocalServerName. FNV-1a, which is the same in every build.
pub fn mark() -> String {
    told().map(mark_of).unwrap_or_default()
}

pub fn mark_of(dir: &Path) -> String {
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
    fn a_folder_that_cannot_be_is_refused() {
        let own = std::env::temp_dir().join(format!("rustgram-workdir-{}", std::process::id()));
        // `"…\new\" --quit` comes as one word. Not even the folders above are made.
        for bad in ["new\\a b\" --quit", "new\\a?", "new\\a*b", "new\\a:b", "new\\a|b"] {
            assert_eq!(made(&own.join(bad)).unwrap_err().kind(), io::ErrorKind::InvalidFilename, "{bad}");
        }
        assert!(!own.exists());
        // To name a folder does not make it yet.
        assert_eq!(chosen(["-workdir".into(), own.display().to_string()].into_iter(), Path::new(r"Q:\"), Path::new(r"Q:\")), Some(own.clone()));
        assert!(!own.exists());
        let deep = own.join("a b").join("Папка");
        made(&deep).unwrap();
        made(&deep).unwrap();
        assert!(deep.is_dir());
        // A file has the name.
        fs::write(own.join("file"), "").unwrap();
        assert!(made(&own.join("file")).is_err() && made(&own.join("file").join("in it")).is_err());
        fs::remove_dir_all(&own).unwrap();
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
