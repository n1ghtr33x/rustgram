//! The key of the chats on this computer. TDLib encrypts its bases with a key
//! that is made here, and the key itself is kept in a file, wrapped by the
//! passcode: storage_domain.cpp. While the file is there, the bases open with
//! the key only, and the program begins with the page for the passcode.

use crate::{app::outside, kit::lang::t, telegram::td};
use base64::{Engine, prelude::BASE64_STANDARD};
use pbkdf2::{
    hmac::{Hmac, KeyInit, Mac},
    pbkdf2_hmac_array,
    sha2::Sha256,
};
use std::{
    fs, io,
    io::Write,
    os::windows::{fs::OpenOptionsExt, io::AsRawHandle},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicBool, Ordering},
    },
};
use tdlib_rs::{functions, types};
use windows::Win32::{
    Foundation::HANDLE,
    Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle},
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
    // A disk that does not answer has not said that there is none.
    !outside::is_demo() && !matches!(path().try_exists(), Ok(false))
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
    // `then_some` would make one even if it is refused, and its end would let
    // the next one in.
    (!BUSY.swap(true, Ordering::SeqCst)).then(|| Claim)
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
    /// One of the bases gets the key, or loses it
    Set(usize, bool),
    /// The file steps aside: `drop_file`
    Drop,
}

/// A base opens with its own key only, and one that has none with an empty
/// one only: TdDb::as_db_key. So the file is there before the first base has
/// the key and goes after the last one has lost it, and `Rustgram::open_base`
/// tries both.
pub fn plan(on: bool, bases: usize) -> Vec<Step> {
    let bases = (0..bases).map(|base| Step::Set(base, on));
    match on {
        true => [Step::Keep].into_iter().chain(bases).collect(),
        false => bases.chain([Step::Keep, Step::Drop]).collect(),
    }
}

/// Gives the base of an account this key, an empty one to make it plain. TDLib
/// says that it has done so even if it could not write the new file, and goes
/// on with the old one: Binlog::do_reindex. Its place is looked at for that.
pub async fn rekey(key: String, client: i32, number: u32) -> Result<(), types::Error> {
    let file = td::folder(number).join("db").join("td.binlog");
    let before = which(&file);
    functions::set_database_encryption_key(key, client).await?;
    match (before, which(&file)) {
        (Some(before), Some(after)) if before != after => Ok(()),
        _ => Err(types::Error { code: 0, message: t("own_could_not_write_the_chats").into() }),
    }
}

/// Which file is there under this name. Nothing in it is read, so it does not
/// matter that TDLib has locked it.
fn which(path: &Path) -> Option<[u32; 3]> {
    let file = fs::OpenOptions::new().access_mode(0).open(path).ok()?;
    let mut about = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the handle is open as long as `file` is there, and Windows fills
    // a structure of ours.
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut about) }.ok()?;
    Some([about.dwVolumeSerialNumber, about.nFileIndexHigh, about.nFileIndexLow])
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
    // First, so that a base that opens as soon as the file is there finds it.
    // Without the file nobody asks for it.
    now().key = Some(key.clone());
    keep_in(&path(), &key, code)?;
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

/// The bases are plain, as far as anybody can tell. The file still only steps
/// aside until all of them have opened without the key: `forget`. The key
/// stays known till then too.
pub fn drop_file() -> io::Result<()> {
    aside(&path())?;
    now().leaving = false;
    Ok(())
}

fn aside(path: &Path) -> io::Result<()> {
    gone(fs::remove_file(path.with_extension("new")))?;
    let old = path.with_extension("old");
    // One that is there from before may be the only key of a base that no
    // account has opened since. It stays under a name of its own.
    if path.try_exists()? && old.try_exists()? {
        let now = std::time::UNIX_EPOCH.elapsed().map_or(0, |time| time.as_millis());
        fs::rename(&old, path.with_extension(format!("{now}.old")))?;
    }
    gone(fs::rename(path, old))
}

/// A base wants a key although there is no file. If that has only stepped
/// aside, it is back now, and the passcode is asked for again.
pub fn come_back() -> bool {
    key().is_none() && !there() && back_in(&path())
}

fn back_in(path: &Path) -> bool {
    fs::rename(path.with_extension("old"), path).is_ok()
}

/// Whether the file has stepped aside at an earlier start, and it is not yet
/// known that nobody needs it
pub fn unsure() -> bool {
    key().is_none() && path().with_extension("old").exists()
}

/// The bases of these accounts have opened without the key. If there are no
/// other ones, nobody needs it any more.
pub fn forget(numbers: &[u32]) {
    // Somebody may be making a new one right now.
    let Some(_claim) = claim() else { return };
    let ours: Vec<PathBuf> = numbers.iter().map(|number| td::folder(*number)).collect();
    if there() || others(&td::root(), &ours) {
        return;
    }
    now().key = None;
    if let Err(error) = gone(fs::remove_file(path().with_extension("old"))) {
        eprintln!("the old file of the key: {error}");
    }
}

/// Whether there are bases beside these ones: the list of the accounts may be
/// lost, or shorter than it was.
fn others(root: &Path, ours: &[PathBuf]) -> bool {
    let Ok(mut all) = fs::read_dir(root) else { return true };
    all.any(|entry| {
        // What the disk did not tell may be a base too.
        let Ok(entry) = entry else { return true };
        let name = entry.file_name().to_string_lossy().starts_with("tdlib-data");
        let base = entry.path().join("db").join("td.binlog");
        name && !ours.contains(&entry.path()) && !matches!(base.try_exists(), Ok(false))
    })
}

/// Without the passcode: everything that TDLib has kept here of accounts whose
/// bases are not open goes. They have to sign in anew.
pub fn wipe(accounts: &[u32]) -> io::Result<()> {
    accounts.iter().try_for_each(|number| gone(fs::remove_dir_all(td::folder(*number))))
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
        // Turned off, it steps aside and can come back, but only once.
        aside(&path).unwrap();
        aside(&path).unwrap();
        assert!(!path.exists() && back_in(&path) && !back_in(&path));
        assert!(unwrap(&fs::read_to_string(&path).unwrap(), "two").as_ref() == Some(&key));
        // An earlier one is not lost for that.
        fs::write(path.with_extension("old"), "earlier").unwrap();
        aside(&path).unwrap();
        let earlier = |entry: fs::DirEntry| fs::read(entry.path()).is_ok_and(|text| text == b"earlier");
        assert!(fs::read_dir(&folder).unwrap().any(|entry| earlier(entry.unwrap())) && back_in(&path));
        fs::remove_dir_all(folder).unwrap();
    }

    /// What the disk has: the file by the key in it, the one that has stepped
    /// aside, and for every base the key that it is encrypted with.
    #[derive(Clone)]
    struct Disk {
        file: Option<u8>,
        old: Option<u8>,
        bases: Vec<Option<u8>>,
    }

    impl Disk {
        fn act(&mut self, step: Step, key: u8) {
            match step {
                Step::Keep => self.file = Some(key),
                Step::Set(base, on) => self.bases[base] = on.then_some(key),
                Step::Drop => (self.file, self.old) = (None, self.file),
            }
        }

        /// The next start, as Binlog::init opens a base: with its own key
        /// only, and an empty one is a key too. `open_base` tries that of the
        /// file and the empty one, then the file that has stepped aside.
        fn starts(&self) -> bool {
            let file = self.file.or(self.old);
            self.bases.iter().all(|base| *base == file || base.is_none())
        }
    }

    #[test]
    fn a_power_cut_after_any_step_leaves_every_base_to_be_opened() {
        const KEY: u8 = 7;
        for (on, before) in [(true, None), (false, Some(KEY))] {
            // One of the bases may be as plain as a cut has left it before.
            for odd in [before, None] {
                let mut disk = Disk { file: before, old: None, bases: vec![odd, before, before] };
                assert!(disk.starts());
                let steps = plan(on, 3);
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
                // TDLib has said that a base is plain, and it is not.
                disk.bases[2] = Some(KEY);
                assert!(disk.starts());
            }
        }
        // An account that is not signed in is in no plan, and opens with the
        // file as well; without it only what never had a key does.
        let alone = Disk { file: Some(KEY), old: None, bases: vec![None] };
        assert!(alone.starts() && plan(true, 0) == [Step::Keep]);
        assert!(!Disk { file: None, old: None, bases: vec![Some(KEY)] }.starts());
    }

    #[test]
    fn a_base_that_was_not_written_anew_is_noticed() {
        let folder = folder("which");
        let (base, fresh) = (folder.join("td.binlog"), folder.join("td.binlog.new"));
        fs::write(&base, "old").unwrap();
        let before = which(&base);
        assert!(before.is_some() && which(&fresh).is_none());
        // More is written into the same file.
        fs::OpenOptions::new().append(true).open(&base).unwrap().write_all(b" and more").unwrap();
        assert_eq!(which(&base), before);
        // Binlog::do_reindex
        fs::write(&fresh, "new").unwrap();
        fs::remove_file(&base).unwrap();
        fs::rename(&fresh, &base).unwrap();
        assert!(which(&base).is_some() && which(&base) != before);
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_base_that_nobody_has_opened_still_needs_the_key() {
        let folder = folder("others");
        let account = |name: &str| folder.join(name);
        let ours = [account("tdlib-data"), account("tdlib-data-2")];
        for path in &ours {
            fs::create_dir_all(path.join("db")).unwrap();
            fs::write(path.join("db").join("td.binlog"), "x").unwrap();
        }
        fs::write(account("tdlib-data.old"), "x").unwrap();
        assert!(!others(&folder, &ours) && others(&folder, &ours[..1]) && others(&account("never"), &ours));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn one_plan_at_a_time() {
        let first = claim();
        // Whoever is refused does not let the next one in.
        assert!(first.is_some() && claim().is_none() && claim().is_none());
        drop(first);
        assert!(claim().is_some());
    }
}
