//! The program starts anew by itself, as Core::Restart does after a change of
//! the language. The new copy waits until the old one has let the chats go.

use crate::{
    app::{home, outside},
    kit::scale::{SCALE, told},
};
use std::{io, process::Command};
use windows::Win32::{
    Foundation::CloseHandle,
    System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject},
};

/// Stands before the number of the process that has to end first
const AFTER: &str = "--after";
/// How long it may take, in milliseconds. Then the old copy is still there,
/// and the new one only brings it to the front, as any other launch does.
const LONGEST: u32 = 30_000;

/// The number, if the launch says this and nothing else but the scale and the
/// folder. What others give, a link or files, stands behind other words and never gets here.
fn after(words: impl Iterator<Item = String>) -> Option<u32> {
    let words: Vec<String> = words.skip(1).take(7).collect();
    let own = |rest: &[String]| rest.chunks(2).all(|pair| matches!(pair, [flag, _] if flag == SCALE || flag == home::FOLDER));
    match &words[..] {
        [flag, id, rest @ ..] if flag == AFTER && own(rest) => {
            id.parse().ok().filter(|id| *id != 0)
        }
        _ => None,
    }
}

/// Before anything else in a new copy: the old one has to be over.
pub fn wait() {
    let Some(id) = after(std::env::args()) else { return };
    // SAFETY: the handle is used here only and is closed.
    unsafe {
        let Ok(old) = OpenProcess(PROCESS_SYNCHRONIZE, false, id) else { return };
        WaitForSingleObject(old, LONGEST);
        let _ = CloseHandle(old);
    }
}

/// Starts the copy that waits for this one. Who calls quits right after that.
pub fn start() -> io::Result<()> {
    if outside::is_demo() {
        // Without its own word a new copy would open the real chats.
        return Err(io::ErrorKind::Unsupported.into());
    }
    let own = std::env::current_exe()?;
    let mut next = Command::new(own);
    next.args([AFTER, &std::process::id().to_string()]);
    if let Some(percent) = told(outside::words()) {
        next.args([SCALE, &percent.to_string()]);
    }
    if let Some(dir) = home::told() {
        next.arg(home::FOLDER).arg(dir);
    }
    next.spawn().map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_program_itself_can_say_so() {
        let of = |words: &str| after(words.split(' ').map(String::from));
        assert_eq!(of("rustgram.exe --after 4242"), Some(4242));
        assert_eq!(of("rustgram.exe --after 4242 -scale 150"), Some(4242));
        assert_eq!(of(r"rustgram.exe --after 4242 -workdir Q:\a"), Some(4242));
        assert_eq!(of(r"rustgram.exe --after 4242 -scale 150 -workdir Q:\a"), Some(4242));
        for wrong in [
            "rustgram.exe",
            "rustgram.exe --after",
            "rustgram.exe --after 0",
            "rustgram.exe --after -5",
            "rustgram.exe --after x",
            "rustgram.exe --after 5 tg://settings",
            "rustgram.exe --after 5 tg://settings 150",
            "rustgram.exe --after 5 -scale 150 tg://settings",
            r"rustgram.exe --after 5 -scale 150 -workdir Q:\a tg://settings",
            "rustgram.exe --after 5 -workdir",
            "rustgram.exe -- --after 5",
            "rustgram.exe tg://settings --after 5",
            "rustgram.exe --send-to --after 5",
            "--after 5",
        ] {
            assert_eq!(of(wrong), None, "{wrong}");
        }
        // Neither does another copy bring it as a link.
        assert_eq!(outside::checked("--after 5"), None);
    }
}
