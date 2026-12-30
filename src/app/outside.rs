//! Links that other programs give: in the words of a launch, from there to the
//! copy that runs already, and at last to the account that is shown. A link
//! only opens a place or shows a question, so whoever can start programs can
//! do no more with it than the user sees.

use crate::{
    app::accounts::Shell, app::keys::Keys, app::lock, app::login::Login, kit::boxes::Dialog,
    messages::interact::is_telegram,
};
use gpui::{Context, Window};
use std::{path::Path, sync::Mutex};

/// As much of a link as Telegram Desktop looks at
pub const LONGEST: usize = 8192;

/// Stands before the files that Explorer gives: `-sendpath` of the launcher
pub const SEND: &str = "--send-to";
/// As much as is taken of their names, and how many of them
pub const LONGEST_FILES: usize = 65536;
const MOST_FILES: usize = 100;

/// The link that waits until the user has signed in and typed the passcode.
/// The user looks at one place at a time, so the newest one is enough.
static WAITING: Mutex<Option<String>> = Mutex::new(None);

/// The words that the program was started with. What is behind `--` was
/// written by somebody else and says nothing about how to start.
pub fn words() -> impl Iterator<Item = String> {
    std::env::args().skip(1).take_while(|word| word != "--")
}

/// Whether the chats are made up
pub fn is_demo() -> bool {
    words().any(|word| word.starts_with("--demo"))
}

/// A link that may be followed; anything else is nothing.
pub fn checked(text: &str) -> Option<String> {
    let link = text.trim();
    let whole = !link.contains(|c: char| c.is_control() || c.is_whitespace());
    (whole && link.len() <= LONGEST && !link.starts_with('-') && is_telegram(link)).then(|| link.into())
}

/// Launcher::processArguments: the link behind `--`, which is how Windows is
/// told to write it, or just a link
pub fn given(words: impl Iterator<Item = String>) -> Option<String> {
    words.skip(1).find_map(|word| checked(&word))
}

/// `SEND` and whole paths behind it, one in a line. Only those of files that
/// are there stay, and nothing is sent before the user chooses a chat.
pub fn files(text: &str) -> Option<String> {
    let there = |path: &&str| Path::new(path).is_absolute() && Path::new(path).is_file();
    let paths: Vec<&str> = text.strip_prefix(SEND)?.lines().filter(there).take(MOST_FILES).collect();
    (!paths.is_empty()).then(|| format!("{SEND}\n{}", paths.join("\n")))
}

/// The same from the words of a launch
pub fn sent(words: impl Iterator<Item = String>) -> Option<String> {
    let words: Vec<String> = words.skip_while(|word| word != SEND).collect();
    files(&words.join("\n"))
}

/// Keeps a link until it can be followed.
pub fn wait(link: String) {
    *WAITING.lock().unwrap() = Some(link);
}

/// What a link names after its scheme or its site, and what it says about it:
/// `proxy` and `server=…&port=…`
pub fn parts(link: &str) -> (&str, &str) {
    let rest = match link.split_once(':') {
        Some((scheme, rest)) if scheme.eq_ignore_ascii_case("tg") => rest,
        _ => {
            let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
            rest.split_once('/').map_or("", |(_, rest)| rest)
        }
    };
    let (path, query) = rest.trim_start_matches('/').split_once('?').unwrap_or((rest, ""));
    (path.trim_matches('/'), query.split('#').next().unwrap_or(""))
}

impl Shell {
    /// Application::checkStartUrls: follows the link that waits, if nothing is
    /// locked and somebody is signed in. A proxy may be what is missing for that.
    pub fn follow_outside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut waiting = WAITING.lock().unwrap();
        let Some(link) = waiting.as_deref().filter(|_| !lock::on()) else { return };
        let view = self.view();
        let this = view.read(cx);
        let ready = match &this.login {
            None => this.me != 0,
            Some(Login::NeedConfig(_) | Login::Failed(_)) => false,
            Some(_) => {
                let (path, _) = parts(link);
                let proxy = ["proxy", "socks"].iter().any(|name| path.eq_ignore_ascii_case(name));
                proxy && (this.client().is_some() || is_demo())
            }
        };
        let Some(link) = waiting.take_if(|_| ready) else { return };
        view.update(cx, |this, cx| {
            this.close_viewer(window, cx);
            this.close_story(window, cx);
            // hideSettingsAndLayer
            (this.settings, this.drawer) = (None, false);
            // It is asked here, and not in the window of a call.
            this.windows.asks &= this.dialog.is_some();
            Keys::guard_enter(cx);
            if let Some(files) = link.strip_prefix(SEND) {
                let files = files.lines().skip(1).map(Into::into).collect();
                return this.ask(Dialog::SendFiles(files), window, cx);
            }
            // The link that lets another program in is for `press_oauth` alone.
            match crate::messages::quick::is_outer(&link) {
                true => this.press_oauth(link, window, cx),
                false => this.open_telegram_link(link, false, window, cx),
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_links_to_telegram_come_in() {
        for fine in ["tg://resolve?domain=durov", "TG:join?invite=AbC", " https://t.me/addtheme/night ", "name.t.me"] {
            assert_eq!(checked(fine).as_deref(), Some(fine.trim()), "{fine}");
        }
        for wrong in ["", "--quit", "--photo=a.t.me", "https://example.com/t.me", "file:///C:/t.me", "javascript:tg://x", "C:\\t.me", "tg://a b", "tg://a\0", "tg://a\nb"] {
            assert_eq!(checked(wrong), None, "{wrong}");
        }
        assert_eq!(checked(&format!("tg://{}", "a".repeat(LONGEST - 5))).map(|link| link.len()), Some(LONGEST));
        assert_eq!(checked(&format!("tg://{}", "a".repeat(LONGEST - 4))), None);
    }

    #[test]
    fn the_launch_names_a_link() {
        let given = |words: &str| given(words.split(' ').map(String::from));
        assert_eq!(given("rustgram.exe -- tg://settings").as_deref(), Some("tg://settings"));
        assert_eq!(given("rustgram.exe https://t.me/durov").as_deref(), Some("https://t.me/durov"));
        assert_eq!(given("rustgram.exe --autostart"), None);
        assert_eq!(given("tg://settings"), None);
    }

    #[test]
    fn only_files_that_are_there_come_in() {
        let own = std::env::current_exe().unwrap().to_string_lossy().into_owned();
        let words = |all: &[&str]| sent(all.iter().map(|word| word.to_string()));
        assert_eq!(words(&["rustgram.exe", SEND, &own, "C:\\no such.txt"]), Some(format!("{SEND}\n{own}")));
        assert_eq!(words(&["rustgram.exe", SEND, "Cargo.toml", "tg://resolve?domain=a"]), None);
        assert_eq!(words(&["rustgram.exe", &own]), None);
        assert_eq!(checked(&format!("{SEND}\n{own}")), None);
    }

    #[test]
    fn a_link_has_parts() {
        assert_eq!(parts("tg://proxy?server=a&port=1#x"), ("proxy", "server=a&port=1"));
        assert_eq!(parts("tg:setlanguage?lang=en"), ("setlanguage", "lang=en"));
        assert_eq!(parts("https://t.me/setlanguage/en"), ("setlanguage/en", ""));
        assert_eq!(parts("t.me/socks/?server=a"), ("socks", "server=a"));
        assert_eq!(parts("tg://"), ("", ""));
        assert_eq!(parts("name.t.me"), ("", ""));
    }
}
