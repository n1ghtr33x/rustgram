//! After a run that has broken off, the next one shows what the log of that run
//! says about it: LastCrashedWindow of crash_report_window.cpp. It is sent
//! nowhere, and only the user can copy it. A panic may quote what it has
//! stumbled over, a piece of a message for one, so nothing quoted is shown.

use crate::{app::hidden, kit::{boxes::Dialog, lang::t, theme::c}, ui::Rustgram};
use gpui::{ClipboardItem, Context, Div, Window, div, prelude::*, px};
use std::{fmt::Write, path::Path, sync::Mutex};
use windows::Win32::{
    Foundation::HMODULE,
    Storage::FileSystem::WriteFile,
    System::{
        Console::{GetStdHandle, STD_ERROR_HANDLE},
        Diagnostics::Debug::{EXCEPTION_POINTERS, RtlPcToFileHeader, SetUnhandledExceptionFilter},
        LibraryLoader::GetModuleHandleW,
    },
};

/// The last word of a run that has ended as it should
const ENDED: &str = "The program has ended.";
/// What begins the line about an error that is not of Rust
const FALLEN: &str = "Exception ";
/// As much of the end of a log as is looked at, and what is shown of it
const LAST: usize = 1 << 20;
const MOST: usize = 3;
const LINE: usize = 300;

static BROKEN: Mutex<Option<String>> = Mutex::new(None);

/// A piece of a log without what it quotes: that may be somebody's words.
fn unquoted(text: &str) -> String {
    let mut text = text.to_string();
    for known in ["`Option::unwrap()` on a `None`", "`Result::unwrap()` on an `Err`", "`Result::expect()` on an `Err`"] {
        text = text.replace(known, &known.replace('`', ""));
    }
    let end = text.find(|c: char| matches!(c, '`' | '"' | '\'' | '\n') || !c.is_ascii()).unwrap_or(text.len());
    let cut: String = text[..end].chars().take(LINE).collect();
    if cut.len() < text.len() { cut + "…" } else { cut }
}

/// Where a panic was, without the folders above: they are named after the user.
/// Of a library its own folder stays, which tells its version.
fn place(whole: &str) -> String {
    let whole = whole.replace('/', r"\");
    if let Some((_, rest)) = whole.split_once(r"\registry\src\") {
        return rest.split_once('\\').map_or(rest, |(_, rest)| rest).into();
    }
    match rooted(&whole) {
        Some(_) => whole.rsplit('\\').next().unwrap_or_default().into(),
        None => whole,
    }
}

/// Where a path begins that counts from a disk, another computer or a folder
/// of the system, if there is one in the text
fn rooted(text: &str) -> Option<usize> {
    // One letter alone before the colon is a disk, and more of them are an address.
    let disk = |(at, _): (usize, &str)| {
        let mut before = text[..at].chars().rev();
        let letter = before.next().is_some_and(|c| c.is_ascii_alphabetic());
        (letter && !before.next().is_some_and(char::is_alphanumeric)).then(|| at - 1)
    };
    let disk = text.match_indices(":\\").chain(text.match_indices(":/")).filter_map(disk);
    let far = ["\\\\", "\\Users\\", "/Users/"].iter().filter_map(|begins| text.find(begins));
    disk.chain(far).min()
}

/// The words of a panic up to the first path: nobody knows where that one ends.
fn pathless(words: &str) -> String {
    rooted(words).map_or_else(|| words.into(), |at| format!("{}…", &words[..at]))
}

/// What the log of a run says about its end, if nobody has asked for that.
fn broken(log: &str) -> Option<String> {
    let lines: Vec<&str> = log.lines().collect();
    if lines.contains(&ENDED) {
        return None;
    }
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if line.starts_with(FALLEN) {
            found.push(unquoted(line));
        }
        let Some((thread, rest)) = line.strip_prefix("thread '").and_then(|rest| rest.split_once('\'')) else { continue };
        if rest.ends_with(" has overflowed its stack") {
            found.push(unquoted(&format!("{thread}: has overflowed its stack")));
        } else if let Some((_, at_file)) = rest.split_once(" panicked at ") {
            let words = lines[at + 1..].iter().take_while(|line| !line.starts_with("note: ") && !line.is_empty());
            let words = words.copied().collect::<Vec<_>>().join("\n");
            found.push(format!("{}: {} {}", unquoted(thread), unquoted(&place(at_file)), pathless(&unquoted(&words))));
        }
    }
    let last = found.split_off(found.len().saturating_sub(MOST));
    let version = lines.iter().find(|line| line.starts_with("Rustgram ")).map(|line| unquoted(line));
    (!last.is_empty()).then(|| version.into_iter().chain(last).collect::<Vec<_>>().join("\n"))
}

/// Reads the log of the last run, before this one begins its own.
#[cfg_attr(debug_assertions, allow(dead_code))]
pub fn remember(log: &Path) {
    let Ok(bytes) = std::fs::read(log) else { return };
    *BROKEN.lock().unwrap() = broken(&String::from_utf8_lossy(&bytes[bytes.len().saturating_sub(LAST)..]));
}

/// A line that needs no memory: the heap may be what is broken.
struct Room {
    text: [u8; 128],
    len: usize,
}

impl Write for Room {
    fn write_str(&mut self, text: &str) -> std::fmt::Result {
        let free = &mut self.text[self.len..];
        let some = text.len().min(free.len());
        free[..some].copy_from_slice(&text.as_bytes()[..some]);
        self.len += some;
        Ok(())
    }
}

fn fallen_at(code: u32, address: usize, base: usize, own: usize) -> Room {
    let mut line = Room { text: [0; 128], len: 0 };
    let whose = if base == own { "the program" } else { "a library" };
    let _ = write!(line, "\n{FALLEN}{code:#x} at {:#x} of {whose}\n", address.wrapping_sub(base));
    line
}

/// SetUnhandledExceptionFilter: Windows calls it in the thread that has fallen.
unsafe extern "system" fn fallen(info: *const EXCEPTION_POINTERS) -> i32 {
    // SAFETY: Windows gives pointers that hold for the time of the call. What is
    // called here allocates nothing, and the line lives until it is written.
    unsafe {
        if let Some(record) = info.as_ref().and_then(|info| info.ExceptionRecord.as_ref()) {
            let mut base = std::ptr::null_mut();
            RtlPcToFileHeader(record.ExceptionAddress, &mut base);
            let HMODULE(own) = GetModuleHandleW(None).unwrap_or_default();
            let line = fallen_at(record.ExceptionCode.0 as u32, record.ExceptionAddress as usize, base as usize, own as usize);
            if let Ok(log) = GetStdHandle(STD_ERROR_HANDLE) {
                let _ = WriteFile(log, Some(&line.text[..line.len]), None, None);
            }
        }
    }
    // EXCEPTION_CONTINUE_SEARCH: Windows ends the program as it would have.
    0
}

/// From now on the log says what breaks the program off, and who was running.
#[cfg_attr(debug_assertions, allow(dead_code))]
pub fn listen() {
    eprintln!("Rustgram {}", env!("CARGO_PKG_VERSION"));
    // SAFETY: the function is there as long as the program.
    unsafe { SetUnhandledExceptionFilter(Some(fallen)) };
}

/// The run is over, and it was meant to be.
pub fn ended() {
    eprintln!("{ENDED}");
}

impl Rustgram {
    /// What has broken off the last run, if anything has. In the example the
    /// log is made up.
    pub fn tell_crash(&mut self, demo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let made_up = || {
            broken(concat!(
                "Rustgram 0.1.0\n\nthread 'main' (7) panicked at src\\messages\\rich.rs:12:5:\n",
                "byte index 1 is not a char boundary; it is inside 'П' (bytes 0..2) of `Привет`\n",
            ))
        };
        let told = if demo { made_up() } else { BROKEN.lock().unwrap().take() };
        if let Some(told) = told {
            self.ask(Dialog::Crashed(told), window, cx);
        }
    }

    pub fn crash_box(told: &str) -> Div {
        let log = div().id("crash-log").max_h(px(200.)).overflow_y_scroll().p(px(10.)).rounded(px(6.)).bg(c("windowBgOver"));
        let log = log.text_size(px(12.)).line_height(px(17.)).children(told.lines().map(|line| div().child(line.to_string())));
        div().flex().flex_col().gap(px(12.)).child(t("own_crash_about")).child(log)
    }

    pub fn copy_crash(told: String, cx: &mut Context<Self>) {
        hidden::copy(cx, ClipboardItem::new_string(told));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PANIC: &str = "Rustgram 0.1.0\nlayout.txt: no room\n\nthread 'main' (42) panicked at src\\ui\\mod.rs:7:9:\n";

    #[test]
    fn a_log_says_where_it_broke_off_and_nobody_s_words() {
        let of = |rest: &str| broken(&format!("{PANIC}{rest}"));
        let first = "Rustgram 0.1.0\nmain: src\\ui\\mod.rs:7:9: ";
        // The words of a message that a panic quotes stay in the log.
        let slices = "byte index 2 is not a char boundary; it is inside 'е' (bytes 1..3) of `secret words`\n";
        assert_eq!(of(slices), Some(format!("{first}byte index 2 is not a char boundary; it is inside …")));
        assert_eq!(of("begin <= end (4 <= 1) when slicing `secret\nthread of words`\n"),
            Some(format!("{first}begin <= end (4 <= 1) when slicing …")));
        assert_eq!(of("called `Result::unwrap()` on an `Err` value: Error { code: 400, message: \"secret\" }\nnote: run with"),
            Some(format!("{first}called Result::unwrap() on an Err value: Error {{ code: 400, message: …")));
        assert_eq!(of("oops\nsecond line\n"), Some(format!("{first}oops…")));
        assert_eq!(of("секрет\n"), Some(format!("{first}…")));
    }

    #[test]
    fn nothing_shown_says_whose_computer_it_is() {
        let of = |place: &str, words: &str| broken(&format!("thread 'main' (1) panicked at {place}:\n{words}\n")).unwrap();
        let library = r"gpui-0.3.0\src\window.rs:12:5: oops";
        for folder in [r"C:\Users\Some Body\.cargo\registry\src\index.crates.io-19\", "D:/Some Body/.cargo/registry/src/index.crates.io-19/"] {
            assert_eq!(of(&format!("{folder}gpui-0.3.0\\src\\window.rs:12:5"), "oops"), format!("main: {library}"));
        }
        assert_eq!(of(r"C:\Users\Somebody\.cargo\git\checkouts\a-1\src\b.rs:1:2", "oops"), "main: b.rs:1:2: oops");
        assert_eq!(of(r"\\server\Somebody\b.rs:1:2", "oops"), "main: b.rs:1:2: oops");
        assert_eq!(of(r"src\ui\mod.rs:7:9", "oops"), r"main: src\ui\mod.rs:7:9: oops");
        // In the words as well
        for path in [r"C:\Users\Somebody\a b.txt: no", "c:/Users/Somebody/a", r"\\server\Somebody\a", r"\\?\D:\Somebody", r"..\Users\Somebody\a"] {
            let told = of("src\\a.rs:1:2", &format!("cannot open {path}"));
            assert!(told.starts_with("main: src\\a.rs:1:2: cannot open ") && told.ends_with('…') && !told.contains("Some"), "{told}");
        }
        for plain in ["left: 1, right: 2 at std::fs", "https://a.example/b is no address"] {
            assert_eq!(of("src\\a.rs:1:2", plain), format!("main: src\\a.rs:1:2: {plain}"));
        }
        assert_eq!(of(r"C:\Users\Серёжа\й:/b.rs:1:2", "oops"), "main: b.rs:1:2: oops");
    }

    #[test]
    fn only_a_run_that_broke_off_is_told_of() {
        assert_eq!(broken(""), None);
        assert_eq!(broken("Rustgram 0.1.0\nlayout.txt: no room\n"), None);
        // A thread has fallen, but the program went on and has ended as it should.
        assert_eq!(broken(&format!("{PANIC}oops\n{ENDED}\nlate words\n")), None);
        let line = fallen_at(0xC000_0005, 0x7ff6_0000_1234, 0x7ff6_0000_0000, 0x7ff6_0000_0000);
        let line = std::str::from_utf8(&line.text[..line.len]).unwrap();
        assert_eq!(broken(line).as_deref(), Some("Exception 0xc0000005 at 0x1234 of the program"));
        assert_eq!(broken("\nthread 'tdlib' (3) has overflowed its stack\n").as_deref(), Some("tdlib: has overflowed its stack"));
        // The last ones are enough.
        let many = PANIC.repeat(9);
        assert_eq!(broken(&many).unwrap().lines().count(), 1 + MOST);
    }
}
