//! Files that go from here to Windows: the mark of what has come from the net,
//! the folder they are shown in, and the programs they are opened with.
//! platform/win/file_utilities_win.cpp

use crate::app::{hidden, protocol};
use gpui::App;
use std::{
    fs,
    path::{Path, PathBuf},
};
use windows::{
    Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize},
        UI::Shell::{OAIF_ALLOW_REGISTRATION, OAIF_EXEC, OAIF_REGISTER_EXT, OPENASINFO, SHOpenWithDialog},
    },
    core::{HSTRING, PCWSTR, w},
};

/// Windows warns before it runs what has come from the net, and this is how
/// it knows: PostprocessDownloaded. The mark goes with the file when that is
/// moved. `url` may be empty.
pub fn mark(path: &Path, url: &str) {
    let mut stream = path.as_os_str().to_os_string();
    stream.push(":Zone.Identifier");
    // ShouldSaveZoneInformation: the owner of the computer may want no marks.
    let policy = w!(r"Software\Microsoft\Windows\CurrentVersion\Policies\Attachments");
    if Path::new(&stream).exists() || protocol::number(policy, w!("SaveZoneInformation")) == Some(1) {
        return;
    }
    let time = fs::metadata(path).and_then(|found| found.modified());
    // An address ends at a line in this file.
    let url: String = url.chars().filter(|ch| !ch.is_control()).collect();
    let host = if url.is_empty() { String::new() } else { format!("HostUrl={url}\r\n") };
    let _ = fs::write(stream, format!("[ZoneTransfer]\r\nZoneId=3\r\n{host}"));
    // The file has another time now, by which TDLib and `save::copy_of` know it.
    if let Ok(time) = time {
        let _ = fs::File::options().write(true).open(path).and_then(|file| file.set_modified(time));
    }
}

/// Shows a file that has come from the net in its folder.
pub fn reveal(path: &Path, cx: &App) {
    mark(path, "");
    if !hidden::on() {
        cx.reveal_path(path);
    }
}

/// «Open with»: UnsafeShowOpenWith. Windows lists the programs itself, and one
/// of them can be made the usual one there.
pub fn open_with(path: PathBuf) {
    mark(&path, "");
    if hidden::on() {
        return;
    }
    // Windows answers when its window is closed, and nobody here waits for that.
    std::thread::spawn(move || {
        let file = HSTRING::from(path.as_os_str());
        let asked = OPENASINFO {
            pcszFile: PCWSTR(file.as_ptr()),
            pcszClass: PCWSTR::null(),
            oaifInFlags: OAIF_ALLOW_REGISTRATION | OAIF_REGISTER_EXT | OAIF_EXEC,
        };
        // SAFETY: COM begins and ends on this thread, which has nothing else
        // to do, and the path lives until the window is closed.
        unsafe {
            let begun = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            if let Err(error) = SHOpenWithDialog(None, &asked) {
                // That is so when the user has changed their mind, too.
                eprintln!("open with: {}", error.code());
            }
            if begun {
                CoUninitialize();
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_has_come_from_the_net_is_marked_and_keeps_its_time() {
        let path = std::env::temp_dir().join(format!("rustgram-mark-{}.txt", std::process::id()));
        fs::write(&path, "text").unwrap();
        let time = std::time::SystemTime::now() - std::time::Duration::from_secs(1000);
        fs::File::options().write(true).open(&path).unwrap().set_modified(time).unwrap();
        let time = fs::metadata(&path).unwrap().modified().unwrap();
        mark(&path, "https://a.example/b\r\nZoneId=0");
        let mut stream = path.clone().into_os_string();
        stream.push(":Zone.Identifier");
        let marked = fs::read_to_string(&stream).unwrap();
        assert_eq!(marked, "[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://a.example/bZoneId=0\r\n");
        assert_eq!(fs::metadata(&path).unwrap().modified().unwrap(), time);
        assert_eq!(fs::read_to_string(&path).unwrap(), "text");
        // It stays what it is.
        mark(&path, "");
        assert_eq!(fs::read_to_string(&stream).unwrap(), marked);
        fs::remove_file(&path).unwrap();
    }
}
