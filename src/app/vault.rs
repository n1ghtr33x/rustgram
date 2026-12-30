//! The key of the chats on this computer. TDLib encrypts its bases with a key
//! that is made here, and the key itself is kept in a file, wrapped by the
//! passcode: storage_domain.cpp. While the file is there, the bases open with
//! the key only, and the program begins with the page for the passcode.

use crate::{app::outside, telegram::td};
use base64::{Engine, prelude::BASE64_STANDARD};
use pbkdf2::{
    hmac::{Hmac, KeyInit, Mac},
    pbkdf2_hmac_array,
    sha2::Sha256,
};
use std::{
    fs, io,
    io::Write,
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};

/// As much work as for the passcode itself: whoever has the file guesses the
/// code just as slowly.
const ROUNDS: u32 = 600_000;
const FORMAT: &str = "1";

/// What the bases are encrypted with. It is never printed: there is no Debug.
#[derive(Clone, PartialEq)]
pub struct Key([u8; 32]);

impl Key {
    fn new() -> io::Result<Self> {
        let mut key = [0; 32];
        getrandom::fill(&mut key).map_err(io::Error::other)?;
        Ok(Self(key))
    }

    /// As TDLib takes it
    pub fn word(&self) -> String {
        BASE64_STANDARD.encode(self.0)
    }
}

/// What this copy of the program knows of the key. There is one for all
/// accounts and windows, as the passcode is one.
struct Now {
    /// The key, once the passcode was entered
    key: Option<Key>,
    /// The file is about to go: a base that is opened meanwhile opens
    /// without the key.
    leaving: bool,
}

static NOW: Mutex<Now> = Mutex::new(Now { key: None, leaving: false });
static BUSY: AtomicBool = AtomicBool::new(false);

fn now() -> std::sync::MutexGuard<'static, Now> {
    NOW.lock().unwrap_or_else(|broken| broken.into_inner())
}

/// How a base opens
pub enum Door {
    Plain,
    With(Key),
    /// Not before the passcode is entered
    Shut,
}

/// The key, once the passcode was entered
pub fn key() -> Option<Key> {
    now().key.clone()
}

/// The file with the wrapped key. Its name is one of those that git ignores.
fn path() -> PathBuf {
    td::root().join("tdlib-data.key")
}

/// Whether the bases are encrypted
pub fn there() -> bool {
    !outside::is_demo() && path().exists()
}

pub fn door() -> Door {
    let (there, now) = (there(), now());
    match &now.key {
        _ if !there || now.leaving => Door::Plain,
        Some(key) => Door::With(key.clone()),
        None => Door::Shut,
    }
}

/// Two of the plans below at once would trip over one another.
pub struct Claim;

pub fn claim() -> Option<Claim> {
    (!BUSY.swap(true, Ordering::SeqCst)).then_some(Claim)
}

impl Drop for Claim {
    fn drop(&mut self) {
        BUSY.store(false, Ordering::SeqCst);
    }
}

/// What encrypting the bases takes, or making them plain again. The steps go
/// one after another, and none begins before the one before it is on the disk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Step {
    /// The file is written. In front of `Drop` that is only to have the disk
    /// keep what was done to the bases before the file goes.
    Keep,
    /// The base of a client gets the key, or loses it
    Set(i32, bool),
    /// The file goes.
    Drop,
}

/// A base without a key opens with one and is encrypted by that, but not the
/// other way round. So the file is there before the first base has the key,
/// and goes after the last one has lost it.
pub fn plan(on: bool, clients: &[i32]) -> Vec<Step> {
    let bases = clients.iter().map(|client| Step::Set(*client, on));
    match on {
        true => [Step::Keep].into_iter().chain(bases).collect(),
        false => bases.chain([Step::Keep, Step::Drop]).collect(),
    }
}

/// The key of the file, which `code` opens from now on: a new one if there is
/// none yet. It takes a while.
pub fn keep(code: &str) -> io::Result<Key> {
    let known = now().key.clone();
    let key = match known {
        Some(key) => key,
        // A file whose key nobody knows is never written over.
        None if there() => return Err(io::ErrorKind::AlreadyExists.into()),
        None => Key::new()?,
    };
    keep_in(&path(), &key, code)?;
    now().key = Some(key.clone());
    Ok(key)
}

/// Whether this is the passcode. If so, the bases can be opened.
pub fn enter(code: &str) -> bool {
    let key = fs::read_to_string(path()).ok().and_then(|text| unwrap(&text, code));
    let right = key.is_some();
    if right {
        now().key = key;
    }
    right
}

/// The bases are plain, or about to be.
pub fn leave(leaving: bool) {
    now().leaving = leaving;
}

/// The bases are plain, and nobody needs the key any more.
pub fn drop_file() -> io::Result<()> {
    drop_in(&path())?;
    *now() = Now { key: None, leaving: false };
    Ok(())
}

/// Without the passcode: everything that TDLib has kept here goes, and the
/// key after it. The accounts have to sign in anew.
pub fn wipe(accounts: &[u32]) -> io::Result<()> {
    let folders: Vec<PathBuf> = accounts.iter().map(|number| td::folder(*number)).collect();
    wipe_in(&folders, &path())?;
    *now() = Now { key: None, leaving: false };
    Ok(())
}

fn wipe_in(folders: &[PathBuf], path: &Path) -> io::Result<()> {
    for folder in folders {
        gone(fs::remove_dir_all(folder))?;
    }
    drop_in(path)
}

fn drop_in(path: &Path) -> io::Result<()> {
    gone(fs::remove_file(path))
}

/// What is not there does not have to go.
fn gone(result: io::Result<()>) -> io::Result<()> {
    result.or_else(|error| if error.kind() == io::ErrorKind::NotFound { Ok(()) } else { Err(error) })
}

fn keep_in(path: &Path, key: &Key, code: &str) -> io::Result<()> {
    let fresh = path.with_extension("new");
    let mut file = fs::File::create(&fresh)?;
    file.write_all(wrap(key, code)?.as_bytes())?;
    file.sync_all()?;
    drop(file);
    // What cannot be read back must not take the place of what can.
    if unwrap(&fs::read_to_string(&fresh)?, code).as_ref() != Some(key) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    fs::rename(&fresh, path)?;
    // The disk has the name too before a base is encrypted, and all that was
    // renamed before it.
    fs::OpenOptions::new().write(true).open(path)?.sync_all()
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != N * 2 || !text.is_ascii() {
        return None;
    }
    let mut bytes = [0; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

fn mac(master: &[u8; 32], parts: [&[u8]; 3]) -> Hmac<Sha256> {
    let mut mac = Hmac::<Sha256>::new_from_slice(master).expect("a key of any length will do");
    parts.iter().for_each(|part| mac.update(part));
    mac
}

/// The key and what hides it, or the hidden key and what shows it. The salt
/// is new each time, so nothing is hidden twice by the same.
fn mixed(master: &[u8; 32], salt: &[u8; 16], key: [u8; 32]) -> [u8; 32] {
    let pad = mac(master, [b"key", salt, b""]).finalize().into_bytes();
    std::array::from_fn(|i| key[i] ^ pad[i])
}

/// The words of the file: the salt, the hidden key and what proves both.
fn wrap(key: &Key, code: &str) -> io::Result<String> {
    let mut salt = [0; 16];
    getrandom::fill(&mut salt).map_err(io::Error::other)?;
    let master = pbkdf2_hmac_array::<Sha256, 32>(code.as_bytes(), &salt, ROUNDS);
    let hidden = mixed(&master, &salt, key.0);
    let proof = mac(&master, [b"proof", &salt, &hidden]).finalize().into_bytes();
    Ok(format!("{FORMAT}:{}:{}:{}\n", hex(&salt), hex(&hidden), hex(&proof)))
}

/// Nothing for a wrong code, and for a file that is broken.
fn unwrap(text: &str, code: &str) -> Option<Key> {
    let mut parts = text.trim().split(':');
    let mut part = || parts.next();
    if part()? != FORMAT {
        return None;
    }
    let (salt, hidden, proof) = (unhex::<16>(part()?)?, unhex::<32>(part()?)?, unhex::<32>(part()?)?);
    let master = pbkdf2_hmac_array::<Sha256, 32>(code.as_bytes(), &salt, ROUNDS);
    // This takes as long wherever they differ.
    mac(&master, [b"proof", &salt, &hidden]).verify_slice(&proof).ok()?;
    Some(Key(mixed(&master, &salt, hidden)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("rustgram-vault-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn only_the_code_gives_the_key_back() {
        let key = Key::new().unwrap();
        let text = wrap(&key, "кот 12").unwrap();
        assert!(unwrap(&text, "кот 12").as_ref() == Some(&key));
        assert!(unwrap(&text, "кот 13").is_none() && unwrap(&text, "").is_none());
        // Neither the key nor the code can be read there, and no two are the same.
        assert!(!text.contains(&hex(&key.0)) && !text.contains(&key.word()) && !text.contains("кот"));
        assert_ne!(text, wrap(&key, "кот 12").unwrap());
        // A file that is broken anywhere gives nothing.
        for at in [0, 3, 40, 120] {
            let mut broken = text.clone().into_bytes();
            broken[at] = if broken[at] == b'0' { b'1' } else { b'0' };
            assert!(unwrap(&String::from_utf8(broken).unwrap(), "кот 12").is_none(), "{at}");
        }
        assert!(unwrap("", "").is_none() && unwrap("1:2:3:4", "").is_none() && unwrap("1", "").is_none());
    }

    #[test]
    fn the_file_is_whole_or_as_it_was() {
        let folder = folder("file");
        let path = folder.join("tdlib-data.key");
        let key = Key::new().unwrap();
        keep_in(&path, &key, "one").unwrap();
        // The next code takes the place of the first one at once.
        keep_in(&path, &key, "two").unwrap();
        let text = fs::read_to_string(&path).unwrap();
        assert!(unwrap(&text, "two").as_ref() == Some(&key) && unwrap(&text, "one").is_none());
        assert!(!path.with_extension("new").exists());
        // Without the code all goes, the key last. A second time nothing is wrong.
        let account = folder.join("account");
        fs::create_dir_all(account.join("db")).unwrap();
        fs::write(account.join("db").join("td.binlog"), "x").unwrap();
        for _ in 0..2 {
            wipe_in(&[account.clone(), folder.join("never")], &path).unwrap();
            assert!(!account.exists() && !path.exists());
        }
        fs::remove_dir_all(folder).unwrap();
    }

    /// What the disk has: the file by the key in it, and for every base the
    /// key that it is encrypted with.
    #[derive(Clone)]
    struct Disk {
        file: Option<u8>,
        bases: Vec<Option<u8>>,
    }

    impl Disk {
        fn act(&mut self, step: Step, key: u8) {
            match step {
                Step::Keep => self.file = Some(key),
                Step::Set(client, on) => self.bases[client as usize] = on.then_some(key),
                Step::Drop => self.file = None,
            }
        }

        /// The next start, as Binlog::init opens a base: a plain one opens
        /// with any key and gets it, an encrypted one with its own only.
        fn starts(&self) -> bool {
            self.bases.iter().all(|base| base.is_none() || *base == self.file)
        }
    }

    #[test]
    fn a_power_cut_after_any_step_leaves_every_base_to_be_opened() {
        const KEY: u8 = 7;
        for (on, before) in [(true, None), (false, Some(KEY))] {
            // One of the bases may be as plain as a cut has left it before.
            for odd in [before, None] {
                let mut disk = Disk { file: before, bases: vec![odd, before, before] };
                assert!(disk.starts());
                let steps = plan(on, &[0, 1, 2]);
                for (i, step) in steps.iter().enumerate() {
                    disk.act(*step, KEY);
                    assert!(disk.starts(), "{on} {i}");
                    // The same steps once more from here end in the same way.
                    let mut again = disk.clone();
                    if on || again.file.is_some() {
                        steps.iter().for_each(|step| again.act(*step, KEY));
                        assert!(again.starts() && again.file.is_some() == on);
                    }
                }
                assert!(disk.file.is_some() == on && disk.bases.iter().all(|base| base.is_some() == on));
            }
        }
        // An account that is not signed in is in no plan, and opens with the
        // file as well; without it only what never had a key does.
        let alone = Disk { file: Some(KEY), bases: vec![None] };
        assert!(alone.starts() && plan(true, &[]) == [Step::Keep]);
        assert!(!Disk { file: None, bases: vec![Some(KEY)] }.starts());
    }

    #[test]
    fn one_plan_at_a_time() {
        let first = claim();
        assert!(first.is_some() && claim().is_none());
        drop(first);
        assert!(claim().is_some());
    }
}
