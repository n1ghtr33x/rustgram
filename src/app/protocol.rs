//! Links that begin with tg:// and the program that Windows opens them with.
//! Rustgram becomes that program only when the user says so in the settings,
//! and gives the links back to the one that had them before.

use crate::{
    app::home,
    kit::lang::t,
    settings::window::{head, note, toggle},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, prelude::*};
use windows::{
    Win32::{
        Foundation::{ERROR_FILE_NOT_FOUND, WIN32_ERROR},
        System::Registry::{
            HKEY_CURRENT_USER, REG_SZ, RRF_RT_REG_DWORD, RRF_RT_REG_SZ, RegDeleteKeyValueW, RegDeleteTreeW, RegGetValueW,
            RegSetKeyValueW,
        },
        UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify, SHDeleteEmptyKeyW},
    },
    core::{HSTRING, PCWSTR},
};

const TG: &str = r"Software\Classes\tg";
/// The same once more under a name of our own, for the page of Windows with
/// the programs to choose from
const OWN: &str = r"Software\Classes\rustgram.tg";
const PROGRAM: &str = r"Software\Rustgram";
const PROGRAMS: &str = r"Software\RegisteredApplications";
/// What `TG` said before
const BEFORE: &str = r"Software\Rustgram\Before";
/// What the user has chosen on the page of Windows. No program may write it.
const CHOICE: &str = r"Software\Microsoft\Windows\Shell\Associations\UrlAssociations\tg\UserChoice";

/// What the settings know about the links
#[derive(Default)]
pub struct Links {
    on: bool,
    /// The user has told Windows to open them with another program.
    elsewhere: bool,
}

/// One change of the settings of Windows. All keys are the user's own, and a
/// value without a name is the main one of its key.
#[derive(Debug, PartialEq)]
pub enum Change {
    Set(String, String, String),
    Forget(String, String),
    /// A key with everything in it
    Drop(String),
    /// A key that has nothing in it any more
    Tidy(String),
}

/// What a protocol says about itself: the part of the key, the name, the value.
fn about(exe: &str) -> [(&'static str, &'static str, String); 4] {
    [
        ("", "", "URL:Telegram Link".into()),
        ("", "URL Protocol", String::new()),
        (r"\DefaultIcon", "", format!("\"{exe}\",0")),
        // Everything behind `--` is somebody else's word, see `outside`.
        (r"\shell\open\command", "", format!("\"{exe}\" {}-- \"%1\"", home::words())),
    ]
}

/// What opens the links of a protocol
fn opens(key: &str, read: impl Fn(&str, &str) -> Option<String>) -> Option<String> {
    read(&format!(r"{key}\shell\open\command"), "")
}

/// Whether the links come to this program, by what the registry says.
fn is_ours(exe: &str, read: impl Fn(&str, &str) -> Option<String>) -> bool {
    let [.., (_, _, command)] = about(exe);
    opens(TG, read) == Some(command)
}

/// base::Platform::RegisterUrlScheme, and what was there before is kept.
fn taken(exe: &str, read: impl Fn(&str, &str) -> Option<String>) -> Vec<Change> {
    let mut changes = Vec::new();
    // An older place of this program is not worth going back to.
    let another = opens(TG, &read).is_none() || opens(TG, &read) != opens(OWN, &read);
    if another {
        changes.push(Change::Drop(BEFORE.into()));
    }
    let mut set = |key: String, name: &str, value: String| changes.push(Change::Set(key, name.into(), value));
    if another {
        for (part, name, _) in about(exe) {
            if let Some(old) = read(&format!("{TG}{part}"), name) {
                set(BEFORE.into(), &format!("{part}|{name}"), old);
            }
        }
    }
    for key in [TG, OWN] {
        for (part, name, value) in about(exe) {
            set(format!("{key}{part}"), name, value);
        }
    }
    let abilities = format!(r"{PROGRAM}\Capabilities");
    set(abilities.clone(), "ApplicationName", "Rustgram".into());
    set(abilities.clone(), "ApplicationDescription", "Rustgram".into());
    set(format!(r"{abilities}\UrlAssociations"), "tg", "rustgram.tg".into());
    set(PROGRAMS.into(), "Rustgram", abilities);
    changes
}

/// The links go back to the program that had them. If another one has taken
/// them since, they stay with it.
fn given_back(exe: &str, read: impl Fn(&str, &str) -> Option<String>) -> Vec<Change> {
    let mut changes = Vec::new();
    if is_ours(exe, &read) {
        changes.extend(about(exe).map(|(part, name, _)| {
            let key = format!("{TG}{part}");
            match read(BEFORE, &format!("{part}|{name}")) {
                Some(old) => Change::Set(key, name.into(), old),
                None => Change::Forget(key, name.into()),
            }
        }));
        // Somebody else may have written more into them.
        let parts = [r"\shell\open\command", r"\shell\open", r"\shell", r"\DefaultIcon", ""];
        changes.extend(parts.map(|part| Change::Tidy(format!("{TG}{part}"))));
    }
    changes.extend([
        Change::Forget(PROGRAMS.into(), "Rustgram".into()),
        Change::Drop(OWN.into()),
        Change::Drop(PROGRAM.into()),
    ]);
    changes
}

fn read(key: &str, name: &str) -> Option<String> {
    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
    let mut text = vec![0u16; 1 << 15];
    let mut size = size_of_val(&text[..]) as u32;
    // SAFETY: the size is that of the buffer.
    let found = unsafe {
        let to = Some(text.as_mut_ptr().cast());
        RegGetValueW(HKEY_CURRENT_USER, &key, &name, RRF_RT_REG_SZ, None, to, Some(&mut size))
    };
    let length = text.iter().position(|c| *c == 0)?;
    found.is_ok().then(|| String::from_utf16_lossy(&text[..length]))
}

/// A number that Windows or the user keeps for this user
pub fn number(key: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut number, mut size) = (0u32, 4);
    let to = Some((&raw mut number).cast());
    // SAFETY: the size is that of the number.
    let found = unsafe { RegGetValueW(HKEY_CURRENT_USER, key, name, RRF_RT_REG_DWORD, None, to, Some(&mut size)) };
    found.is_ok().then_some(number)
}

/// The bytes of a text as the registry keeps them, with the zero at the end
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

/// Changes the settings of Windows. What is not there needs no deleting.
pub fn write(changes: Vec<Change>) -> windows::core::Result<()> {
    let gone = |result: WIN32_ERROR| if result == ERROR_FILE_NOT_FOUND { Ok(()) } else { result.ok() };
    for change in changes {
        // SAFETY: the texts live until the end of the calls, and the size is
        // that of the value with its zero.
        unsafe {
            match change {
                Change::Set(key, name, value) => {
                    let value = wide(&value);
                    let (data, size) = (Some(value.as_ptr().cast()), size_of_val(&value[..]) as u32);
                    let (key, name) = (HSTRING::from(key), HSTRING::from(name));
                    RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, REG_SZ.0, data, size).ok()?
                }
                Change::Forget(key, name) => {
                    gone(RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(key), &HSTRING::from(name)))?
                }
                Change::Drop(key) => gone(RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(key)))?,
                // An error means that there is still something in it.
                Change::Tidy(key) => _ = SHDeleteEmptyKeyW(HKEY_CURRENT_USER, &HSTRING::from(key)),
            }
        }
    }
    // SAFETY: tells everybody that a program for some links has changed.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
    Ok(())
}

fn program() -> String {
    std::env::current_exe().map(|path| path.display().to_string()).unwrap_or_default()
}

impl Rustgram {
    pub fn links_look(&mut self) {
        if self.td.is_some() {
            let elsewhere = read(CHOICE, "ProgId").is_some_and(|name| name != "rustgram.tg");
            self.tg_links = Links { on: is_ours(&program(), read), elsewhere };
        }
    }

    fn links_toggle(&mut self, cx: &mut Context<Self>) {
        let on = !self.tg_links.on;
        // Made-up chats must not change Windows.
        if self.td.is_some() {
            let changes = if on { taken(&program(), read) } else { given_back(&program(), read) };
            if let Err(error) = write(changes) {
                self.notify_user(format!("{}: {}", t("own_links_failed"), error.message()), cx);
            }
            self.links_look();
        } else {
            self.tg_links.on = on;
        }
        cx.notify();
    }

    /// The rows of the settings about it
    pub fn links_rows(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let about = if self.tg_links.on && self.tg_links.elsewhere { "own_links_elsewhere" } else { "own_links_about" };
        vec![
            head(t("own_links")).into_any_element(),
            toggle("open-links", t("own_links_open"), self.tg_links.on)
                .on_click(cx.listener(|this, _, _, cx| this.links_toggle(cx)))
                .into_any_element(),
            note(t(about)).into_any_element(),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    type Values = BTreeMap<(String, String), String>;

    /// The registry of a test: nothing is ever written to the real one.
    fn apply(values: &mut Values, changes: Vec<Change>) {
        for change in changes {
            match change {
                Change::Set(key, name, value) => drop(values.insert((key, name), value)),
                Change::Forget(key, name) => drop(values.remove(&(key, name))),
                // Here a key is there only with its values.
                Change::Tidy(_) => {}
                Change::Drop(key) => {
                    let inside = format!("{key}\\");
                    values.retain(|(other, _), _| *other != key && !other.starts_with(&inside));
                }
            }
        }
    }

    fn get(values: &Values) -> impl Fn(&str, &str) -> Option<String> {
        |key, name| values.get(&(key.into(), name.into())).cloned()
    }

    const EXE: &str = r"F:\Мои программы\Rustgram.exe";

    #[test]
    fn the_links_are_taken_and_given_back() {
        let command = |exe: &str| about(exe)[3].2.clone();
        assert_eq!(command(EXE), r#""F:\Мои программы\Rustgram.exe" -- "%1""#);
        let telegram: Values = about(r"C:\Telegram.exe")
            .into_iter()
            .map(|(part, name, value)| ((format!("{TG}{part}"), name.into()), value))
            .chain([((PROGRAMS.to_string(), "Telegram".to_string()), "there".to_string())])
            .collect();
        // Of a program that has left something else there
        let strange = Values::from([((format!(r"{TG}\shell\edit"), String::new()), "there".to_string())]);
        for before in [Values::new(), strange, telegram] {
            let mut now = before.clone();
            let changes = taken(EXE, get(&now));
            apply(&mut now, changes);
            assert!(is_ours(EXE, get(&now)));
            assert_eq!(now[&(PROGRAMS.into(), "Rustgram".into())], r"Software\Rustgram\Capabilities");
            // Once more changes nothing, and what was before is not forgotten.
            let (once, again) = (now.clone(), taken(EXE, get(&now)));
            apply(&mut now, again);
            assert_eq!(now, once);
            // Neither does the program at a new place.
            let moved = taken("D:\\Rustgram.exe", get(&now));
            apply(&mut now, moved);
            let back = given_back("D:\\Rustgram.exe", get(&now));
            apply(&mut now, back);
            assert_eq!(now, before);
        }
    }

    #[test]
    fn links_of_another_program_stay_with_it() {
        let mut now = Values::new();
        let changes = taken(EXE, get(&now));
        apply(&mut now, changes);
        let other = (format!(r"{TG}\shell\open\command"), String::new());
        now.insert(other.clone(), "\"C:\\Telegram.exe\" -- \"%1\"".into());
        assert!(!is_ours(EXE, get(&now)));
        let mut left = now.clone();
        let back = given_back(EXE, get(&left));
        apply(&mut left, back);
        assert!(left.keys().all(|(key, _)| key.starts_with(TG)) && left.contains_key(&other));
        // Taken from it once more, they go back to it and not to nobody.
        let changes = taken(EXE, get(&now));
        apply(&mut now, changes);
        let back = given_back(EXE, get(&now));
        apply(&mut now, back);
        assert_eq!(now.get(&other), left.get(&other));
    }

    /// A program may have written its command with %variables% in it. This one
    /// is in every Windows, and it is only read.
    #[test]
    fn variables_are_read_too() {
        let folder = read("Environment", "TEMP").unwrap();
        assert!(!folder.is_empty() && !folder.contains('%'), "{folder}");
    }

    #[test]
    fn the_registry_keeps_a_text_with_its_zero() {
        assert_eq!(wide("тг"), [0x442, 0x433, 0]);
        assert_eq!(wide(""), [0]);
    }
}
