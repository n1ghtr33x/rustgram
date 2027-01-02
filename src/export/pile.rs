//! What was read of a chat and is still to be written. Telegram gives a chat
//! from its end, and an export is written from its beginning, so what comes
//! lies in a file in between: however long a chat is, only a part of it is in
//! memory. Windows deletes the file with the pile, also when the program is ended
//! in the middle.

use std::{
    fs,
    io::{self, Read, Seek, SeekFrom, Write},
    os::windows::fs::OpenOptionsExt,
    path::Path,
};
use tdlib_rs::types;
use windows::Win32::Storage::FileSystem::FILE_FLAG_DELETE_ON_CLOSE;

pub const NAME: &str = "messages.part";

pub struct Pile {
    file: fs::File,
    /// Where each part ends
    ends: Vec<u64>,
}

impl Pile {
    pub fn begin(root: &Path) -> io::Result<Self> {
        let mut how = fs::File::options();
        how.read(true).write(true).create_new(true).custom_flags(FILE_FLAG_DELETE_ON_CLOSE.0);
        Ok(Self { file: how.open(root.join(NAME))?, ends: Vec::new() })
    }

    /// Lays a part on the others. Its newest message comes first.
    pub fn put(&mut self, part: &[types::Message]) -> io::Result<()> {
        let bytes = serde_json::to_vec(part)?;
        self.file.write_all(&bytes)?;
        let from = self.ends.last().copied().unwrap_or_default();
        self.ends.push(from + bytes.len() as u64);
        Ok(())
    }

    /// Takes the part that came last, which is the oldest one, with its oldest
    /// message first. Nothing when there is no other.
    pub fn take(&mut self) -> io::Result<Option<Vec<types::Message>>> {
        let Some(end) = self.ends.pop() else { return Ok(None) };
        let from = self.ends.last().copied().unwrap_or_default();
        let mut bytes = vec![0; (end - from) as usize];
        self.file.seek(SeekFrom::Start(from))?;
        self.file.read_exact(&mut bytes)?;
        // The pages need the room now.
        self.file.set_len(from)?;
        self.file.seek(SeekFrom::Start(from))?;
        let mut part: Vec<types::Message> = serde_json::from_slice(&bytes)?;
        part.sort_by_key(|message| message.id);
        Ok(Some(part))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::groups::journal::raw;

    #[test]
    fn the_last_part_comes_back_first_and_nothing_stays() {
        let root = std::env::temp_dir().join(format!("rustgram-pile-{}", std::process::id()));
        fs::create_dir_all(&root).unwrap();
        let mut pile = Pile::begin(&root).unwrap();
        // From the newest, as Telegram gives them
        let parts = [[9, 8], [6, 5], [2, 1]].map(|ids| ids.map(|id| raw(id, 5, 7, 1_600_000_000, &format!("\"т{id}\"\n"))));
        for part in &parts {
            pile.put(part).unwrap();
        }
        let size = || fs::metadata(root.join(NAME)).unwrap().len();
        let whole = size();
        let mut all = Vec::new();
        while let Some(part) = pile.take().unwrap() {
            assert!(size() < whole);
            all.extend(part);
        }
        let mut wanted: Vec<types::Message> = parts.concat();
        wanted.reverse();
        // Every field of them, and not only the text
        assert_eq!(all, wanted);
        drop(pile);
        assert!(!root.join(NAME).exists());
        fs::remove_dir_all(&root).unwrap();
    }
}
