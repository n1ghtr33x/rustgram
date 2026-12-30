//! What mini apps keep on this device: web_app_device_storage_save_key and the
//! like. Every bot has a file of its own beside the data of its pages.

use serde_json::{Map, Value};
use std::{fs, io, path::{Path, PathBuf}, sync::Mutex};

/// Telegram Desktop gives every bot 5 MB.
const ROOM: usize = 5 << 20;

fn file(folder: &Path, bot: i64) -> PathBuf {
    folder.join("rustgram-storage").join(format!("{bot}.json"))
}

/// The app may be open in two windows, and one of them writes at a time.
static ONE: Mutex<()> = Mutex::new(());

fn load(folder: &Path, bot: i64) -> io::Result<Map<String, Value>> {
    match fs::read(file(folder, bot)) {
        Ok(text) => Ok(serde_json::from_slice(&text).unwrap_or_default()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(Map::new()),
        Err(error) => Err(error),
    }
}

pub fn get(folder: &Path, bot: i64, key: &str) -> Value {
    load(folder, bot).unwrap_or_default().remove(key).unwrap_or_default()
}

/// Puts a value there, or takes it away without one.
pub fn set(folder: &Path, bot: i64, key: &str, value: Option<&str>) -> Result<(), &'static str> {
    let _one = ONE.lock();
    // What cannot be read now is not written over.
    let mut all = load(folder, bot).map_err(|_| "UNKNOWN_ERROR")?;
    match value {
        Some(value) => drop(all.insert(key.into(), value.into())),
        None => drop(all.remove(key)),
    }
    let size: usize = all.iter().map(|(key, value)| key.len() + value.as_str().unwrap_or_default().len()).sum();
    if size > ROOM {
        return Err("QUOTA_EXCEEDED");
    }
    let path = file(folder, bot);
    let write = || {
        fs::create_dir_all(path.parent()?).ok()?;
        // All of it is there, or what was before.
        let part = path.with_extension("part");
        fs::write(&part, Value::Object(all).to_string()).ok()?;
        fs::rename(part, &path).ok()
    };
    write().ok_or("UNKNOWN_ERROR")
}

pub fn clear(folder: &Path, bot: i64) {
    let _ = fs::remove_file(file(folder, bot));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_bot_has_its_own_and_not_too_much() {
        let dir = std::env::temp_dir().join(format!("rustgram-storage-{}", std::process::id()));
        set(&dir, 5, "city", Some("Киев \"\n")).unwrap();
        set(&dir, 5, "../../x", Some("1")).unwrap();
        assert_eq!(get(&dir, 5, "city"), "Киев \"\n");
        // Another bot sees nothing of it.
        assert_eq!(get(&dir, 6, "city"), Value::Null);
        assert_eq!(set(&dir, 5, "big", Some(&"a".repeat(ROOM))), Err("QUOTA_EXCEEDED"));
        assert_eq!((get(&dir, 5, "big"), get(&dir, 5, "../../x")), (Value::Null, "1".into()));
        set(&dir, 5, "city", None).unwrap();
        assert_eq!(get(&dir, 5, "city"), Value::Null);
        clear(&dir, 5);
        assert_eq!(get(&dir, 5, "../../x"), Value::Null);
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 1, "nothing outside of its folder");
        fs::remove_dir_all(&dir).unwrap();
    }
}
