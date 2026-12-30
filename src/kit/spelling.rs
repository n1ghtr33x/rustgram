//! The spelling of what is typed: the checker that Windows has, on a thread
//! of its own, and what a field remembers of its answers.

use futures::channel::oneshot;
use gpui::{Hsla, Task, TextRun, UnderlineStyle, px};
use std::{
    collections::{HashMap, HashSet},
    ops::Range,
    path::PathBuf,
    sync::{
        LazyLock, Mutex,
        atomic::{AtomicBool, Ordering},
        mpsc::{Sender, channel},
    },
};
use unicode_segmentation::UnicodeSegmentation;
use windows::{
    Win32::{
        Globalization::{ISpellChecker, ISpellCheckerFactory, SpellCheckerFactory},
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, IEnumString,
        },
    },
    core::{HSTRING, PWSTR},
};

/// Whether spelling is checked at all
static ON: AtomicBool = AtomicBool::new(true);

/// How many words are offered in place of a wrong one
const OFFERED: usize = 5;

enum Job {
    /// The languages that are not to be used
    Without(Vec<String>),
    Check(String, oneshot::Sender<Vec<Range<usize>>>),
    Suggest(String, oneshot::Sender<Vec<String>>),
    /// A word that is right from now on, and whether it is kept in the file
    Learn(String, bool),
    Languages(oneshot::Sender<Vec<String>>),
}

/// The thread that checks. It begins with the first question.
static THREAD: LazyLock<Mutex<Sender<Job>>> = LazyLock::new(|| {
    let (sender, jobs) = channel();
    std::thread::spawn(move || {
        let mut checker = Checker::new();
        for job in jobs {
            match job {
                Job::Without(languages) => checker.without(languages),
                Job::Check(text, answer) => drop(answer.send(checker.check(&text))),
                Job::Suggest(word, answer) => drop(answer.send(checker.suggest(&word))),
                Job::Learn(word, keep) => checker.learn(word, keep),
                Job::Languages(answer) => drop(answer.send(checker.languages.iter().map(|(code, _)| code.clone()).collect())),
            }
        }
    });
    Mutex::new(sender)
});

fn ask(job: Job) {
    if let Ok(thread) = THREAD.lock() {
        let _ = thread.send(job);
    }
}

/// The file with the words that the user has added: not the dictionary of
/// Windows, which other programs use too.
static FILE: Mutex<Option<PathBuf>> = Mutex::new(None);

fn file() -> Option<PathBuf> {
    FILE.lock().ok()?.clone()
}

/// Tells what the user has chosen in the settings, and where they are kept.
pub fn apply(off: bool, without: &[String], folder: PathBuf) {
    static LAST: Mutex<Vec<String>> = Mutex::new(Vec::new());
    ON.store(!off, Ordering::Relaxed);
    if let Ok(mut file) = FILE.lock() {
        *file = Some(folder.join("dictionary.txt"));
    }
    let Ok(mut last) = LAST.lock() else { return };
    if *last != without {
        *last = without.to_vec();
        ask(Job::Without(without.to_vec()));
    }
}

pub fn on() -> bool {
    ON.load(Ordering::Relaxed)
}

/// The words of a text that are in no dictionary
pub async fn check(text: String) -> Vec<Range<usize>> {
    let (sender, answer) = oneshot::channel();
    ask(Job::Check(text, sender));
    answer.await.unwrap_or_default()
}

pub async fn suggest(word: String) -> Vec<String> {
    let (sender, answer) = oneshot::channel();
    ask(Job::Suggest(word, sender));
    answer.await.unwrap_or_default()
}

/// The languages that Windows can check here
pub async fn languages() -> Vec<String> {
    let (sender, answer) = oneshot::channel();
    ask(Job::Languages(sender));
    answer.await.unwrap_or_default()
}

/// A word is right from now on: for good, or until the program is closed.
pub fn learn(word: &str, keep: bool) {
    ask(Job::Learn(word.into(), keep));
}

/// Only alphabets that a language of Windows is known to have are checked.
// ponytail: Greek, Hebrew, Arabic and the like are left alone; a row for each would do.
#[derive(Clone, Copy, PartialEq)]
enum Letters {
    Latin,
    Cyrillic,
    Other,
}

fn letters(word: &str) -> Letters {
    let kind = |sign: char| match sign {
        'a'..='z' | 'A'..='Z' | '\u{c0}'..='\u{24f}' => Letters::Latin,
        '\u{400}'..='\u{52f}' => Letters::Cyrillic,
        _ => Letters::Other,
    };
    let mut kinds = word.chars().filter(|sign| sign.is_alphabetic()).map(kind);
    let first = kinds.next().unwrap_or(Letters::Other);
    // Letters of two alphabets in one word are not for a dictionary.
    if kinds.all(|kind| kind == first) { first } else { Letters::Other }
}

fn letters_of(language: &str) -> Letters {
    match language.split(['-', '_']).next().unwrap_or_default() {
        "ru" | "uk" | "be" | "bg" | "mk" | "kk" | "ky" | "tg" | "mn" => Letters::Cyrillic,
        "sr" if !language.contains("Latn") => Letters::Cyrillic,
        "el" | "he" | "ar" | "fa" | "ur" | "hi" | "ka" | "hy" | "th" | "ja" | "ko" | "zh" => Letters::Other,
        _ => Letters::Latin,
    }
}

/// IsWordSkippable: the words of a text that can be in a dictionary. Names of
/// people, tags, commands, addresses and numbers cannot.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut found = Vec::new();
    let mut from = 0;
    for part in text.split_inclusive(char::is_whitespace) {
        let start = from;
        from += part.len();
        let word = part.trim_end();
        let inner = word.trim_end_matches(|sign: char| !sign.is_alphanumeric());
        let address = inner.contains("://") || inner.contains('@') || inner.contains('_');
        let dotted = inner.as_bytes().windows(3).any(|three| {
            three[1] == b'.' && !three[0].is_ascii_punctuation() && !three[2].is_ascii_punctuation()
        });
        if word.starts_with(['#', '/', '@', '$', '\\']) || address || dotted {
            continue;
        }
        found.extend(word.unicode_word_indices().filter_map(|(at, word)| {
            let checked = word.chars().count() > 1 && !word.chars().any(char::is_numeric);
            checked.then(|| start + at..start + at + word.len())
        }));
    }
    found
}

/// The strings that Windows has made for us, which have to be freed.
fn strings(list: &IEnumString, most: usize) -> Vec<String> {
    let mut found = Vec::new();
    while found.len() < most {
        let mut one = [PWSTR::null()];
        // SAFETY: there is room for one string, and it is only read if it came.
        unsafe {
            let _ = list.Next(&mut one, None);
            if one[0].is_null() {
                break;
            }
            found.extend(one[0].to_string().ok());
            CoTaskMemFree(Some(one[0].as_ptr().cast()));
        }
    }
    found
}


struct Checker {
    factory: Option<ISpellCheckerFactory>,
    /// Every language of Windows, and its checker once it was needed
    languages: Vec<(String, Option<ISpellChecker>)>,
    without: Vec<String>,
    /// What is known about words already
    right: HashMap<String, bool>,
    learned: HashSet<String>,
}

impl Checker {
    fn new() -> Self {
        // SAFETY: this thread is ours, and COM is not used on it before.
        let factory: Option<ISpellCheckerFactory> = unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            CoCreateInstance(&SpellCheckerFactory, None, CLSCTX_INPROC_SERVER).ok()
        };
        // SAFETY: the interface was just made.
        let list = factory.as_ref().and_then(|factory| unsafe { factory.SupportedLanguages() }.ok());
        let languages = list.map(|list| strings(&list, 200)).unwrap_or_default();
        let learned = file().and_then(|file| std::fs::read_to_string(file).ok()).unwrap_or_default();
        Self {
            factory,
            languages: languages.into_iter().map(|code| (code, None)).collect(),
            without: Vec::new(),
            right: HashMap::new(),
            learned: learned.lines().map(|word| word.trim().to_lowercase()).filter(|word| !word.is_empty()).collect(),
        }
    }

    fn without(&mut self, languages: Vec<String>) {
        self.without = languages;
        self.right.clear();
    }

    /// The checkers of the languages with these letters
    fn checkers(&mut self, letters: Letters) -> Vec<ISpellChecker> {
        let Some(factory) = &self.factory else { return Vec::new() };
        let mut found = Vec::new();
        for (code, checker) in &mut self.languages {
            if letters == Letters::Other || letters_of(code) != letters || self.without.contains(code) {
                continue;
            }
            if checker.is_none() {
                // SAFETY: the factory is alive, and so is the name.
                *checker = unsafe { factory.CreateSpellChecker(&HSTRING::from(code.as_str())) }.ok();
            }
            found.extend(checker.clone());
        }
        found
    }

    fn check(&mut self, text: &str) -> Vec<Range<usize>> {
        let mut found = words(text);
        found.retain(|range| !self.right(&text[range.clone()]));
        found
    }

    /// A word is right if one of the languages knows it, or none can tell.
    fn right(&mut self, word: &str) -> bool {
        if self.learned.contains(&word.to_lowercase()) {
            return true;
        }
        if let Some(right) = self.right.get(word) {
            return *right;
        }
        let checkers = self.checkers(letters(word));
        let text = HSTRING::from(word);
        let knows = |checker: &ISpellChecker| {
            let mut wrong = None;
            // SAFETY: the text outlives both calls, and there is room for an answer.
            unsafe {
                match checker.Check(&text) {
                    Ok(errors) => drop(errors.Next(&mut wrong)),
                    Err(_) => return true,
                }
            }
            wrong.is_none()
        };
        let right = checkers.is_empty() || checkers.iter().any(knows);
        if self.right.len() > 20_000 {
            self.right.clear();
        }
        self.right.insert(word.into(), right);
        right
    }

    /// Words of every language in turn, as filterSuggestions has them.
    fn suggest(&mut self, word: &str) -> Vec<String> {
        let text = HSTRING::from(word);
        // SAFETY: the text outlives the call.
        let of = |checker: ISpellChecker| unsafe { checker.Suggest(&text) }.map(|list| strings(&list, OFFERED));
        let lists: Vec<_> = self.checkers(letters(word)).into_iter().filter_map(|checker| of(checker).ok()).collect();
        let mut found: Vec<String> = Vec::new();
        for at in 0..OFFERED {
            for one in lists.iter().filter_map(|list| list.get(at)) {
                if one != word && !found.contains(one) {
                    found.push(one.clone());
                }
            }
        }
        found.truncate(OFFERED);
        found
    }

    fn learn(&mut self, word: String, keep: bool) {
        use std::io::Write;
        let word = word.to_lowercase();
        let file = file().filter(|_| keep);
        let (true, Some(file)) = (self.learned.insert(word.clone()), file) else { return };
        let written = std::fs::OpenOptions::new().create(true).append(true).open(file);
        if let Err(error) = written.and_then(|mut file| writeln!(file, "{word}")) {
            eprintln!("The dictionary: {error}");
        }
    }
}

/// What a field knows about the spelling of its text
#[derive(Default)]
pub struct Spelled {
    /// The text that was checked, and its wrong words
    text: String,
    pub wrong: Vec<Range<usize>>,
    /// The next check, which waits until nothing is typed for a moment
    pub task: Option<Task<()>>,
    /// The word that the menu of the field was opened over, and what is
    /// offered in its place
    pub under: Option<(Range<usize>, Vec<String>)>,
}

impl Spelled {
    pub fn checked(&mut self, text: String, wrong: Vec<Range<usize>>) {
        (self.text, self.wrong) = (text, wrong);
    }

    /// After a change the words that it has not touched stay marked.
    pub fn follow(&mut self, new: &str) {
        self.wrong = carried(&self.text, new, &self.wrong);
        self.text = new.into();
    }

    /// The marked word at a place of the text
    pub fn at(&self, offset: usize) -> Option<Range<usize>> {
        self.wrong.iter().find(|range| range.start <= offset && offset <= range.end).cloned()
    }
}

fn carried(old: &str, new: &str, wrong: &[Range<usize>]) -> Vec<Range<usize>> {
    let shared = old.len().min(new.len());
    let before = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    let after = old.bytes().rev().zip(new.bytes().rev()).take_while(|(a, b)| a == b).count().min(shared - before);
    let mut kept = Vec::new();
    for range in wrong {
        // A word at the edge of the change may have become another one.
        if range.end < before || (range.end == before && before == old.len() && new.len() == old.len()) {
            kept.push(range.clone());
        } else if range.start > old.len() - after {
            let moved = |at: usize| at + new.len() - old.len();
            kept.push(moved(range.start)..moved(range.end));
        }
    }
    kept
}

/// Underlines parts of a text: spellUnderline and its wave.
pub fn mark(runs: Vec<TextRun>, wrong: &[Range<usize>], color: Hsla) -> Vec<TextRun> {
    if wrong.is_empty() {
        return runs;
    }
    let mut marked = Vec::new();
    let mut start = 0;
    for run in runs {
        let end = start + run.len;
        let mut at = start;
        for range in wrong.iter().filter(|range| range.start < end && range.end > start) {
            let (from, to) = (range.start.max(at), range.end.min(end));
            if from > at {
                marked.push(TextRun { len: from - at, ..run.clone() });
            }
            let underline = Some(UnderlineStyle { thickness: px(1.), color: Some(color), wavy: true });
            marked.push(TextRun { len: to - from, underline, ..run.clone() });
            at = to;
        }
        if at < end {
            marked.push(TextRun { len: end - at, ..run });
        }
        start = end;
    }
    marked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_words_are_checked() {
        let found = |text: &str| words(text).into_iter().map(|range| text[range].to_string()).collect::<Vec<_>>();
        assert_eq!(found("Привет, don't  кое-как!"), ["Привет", "don't", "кое", "как"]);
        assert!(found("@durov #тег /start site.ru https://a.b/c a@b.cc snake_case 5км я").is_empty());
        // A sentence without a space after its end is no address of a site.
        assert_eq!(found("Конец. Начало... (тут)"), ["Конец", "Начало", "тут"]);
        assert!(letters("Ёж") == Letters::Cyrillic && letters("naïve") == Letters::Latin);
        assert!(letters("Пpивет") == Letters::Other && letters_of("sr-Latn-RS") == Letters::Latin);
    }

    #[test]
    fn marks_follow_the_text() {
        let wrong = [0..3, 8..11];
        assert_eq!(carried("abc def ghi", "abc dXef ghi", &wrong), [0..3, 9..12]);
        assert_eq!(carried("abc def ghi", "abc def ghiX", &wrong), [0..3]);
        assert_eq!(carried("abc def ghi", "Xabc def ghi", &wrong), [9..12]);
        assert!(carried("abc def ghi", "", &wrong).is_empty());
        assert_eq!(carried("aaa aaa", "aaa aaa aaa", &[0..3, 4..7]), [0..3]);
    }

    #[test]
    fn a_mark_splits_the_runs() {
        let run = |len| TextRun { len, ..TextRun::default() };
        let runs = mark(vec![run(5), run(5)], &[3..7, 9..10], gpui::red());
        let lens: Vec<_> = runs.iter().map(|run| (run.len, run.underline.is_some())).collect();
        assert_eq!(lens, [(3, false), (2, true), (2, true), (2, false), (1, true)]);
    }

    #[test]
    fn windows_knows_wrong_words() {
        let mut checker = Checker::new();
        let speaks = |checker: &Checker, part: &str| checker.languages.iter().any(|(code, _)| code.starts_with(part));
        // Which languages there are depends on the computer.
        if speaks(&checker, "en") {
            let text = "The quick brown fxo jumps";
            assert_eq!(checker.check(text), [16..19]);
            assert!(!checker.suggest("helo").is_empty());
            checker.learn("FXO".into(), false);
            assert!(checker.check(text).is_empty());
        }
        if speaks(&checker, "ru") {
            assert_eq!(checker.check("Корова и малако"), ["Корова и ".len().."Корова и малако".len()]);
            let all = checker.languages.iter().map(|(code, _)| code.clone()).collect();
            checker.without(all);
            assert!(checker.check("малако").is_empty());
        }
    }
}
