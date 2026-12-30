//! Saving a file of a message where the user wants it, and copying pictures.

use crate::{
    kit::lang::t,
    telegram::model::{MediaKind, Message},
    ui::Rustgram,
};
use gpui::{ClipboardItem, Context, Image, ImageFormat};
use std::{
    cell::RefCell,
    ffi::OsString,
    fs, io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
    rc::Rc,
};
use tdlib_rs::{enums, functions, types};
use windows::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};

/// How many copies are remembered, the last ones
const KEPT: usize = 500;

/// Where the files go that the user has asked for (DownloadPathBox)
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Place {
    /// The folder of Windows for downloads
    #[default]
    Usual,
    /// Nowhere: they stay among the files of TDLib.
    Cache,
    Own(PathBuf),
}

/// What `layout.txt` keeps about files that are saved
#[derive(Default)]
struct Saves {
    place: Place,
    /// Every file is asked about.
    ask: bool,
    /// The copies that are on the disk, by the name that Telegram has for a
    /// file everywhere and always (remoteFile.unique_id)
    kept: Vec<(String, PathBuf)>,
}

thread_local! {
    static SAVES: RefCell<Saves> = RefCell::default();
}

/// The lines of `layout.txt` about all of this
pub fn lines() -> String {
    SAVES.with_borrow(|saves| {
        let place = match &saves.place {
            Place::Usual => String::new(),
            Place::Cache => "downloads_place = cache\n".into(),
            Place::Own(folder) => format!("downloads_place = {}\n", folder.display()),
        };
        let ask = if saves.ask { "downloads_ask = true\n" } else { "" };
        let kept = saves.kept.iter().map(|(file, path)| format!("saved_file = {file} {}\n", path.display()));
        place + ask + &kept.collect::<String>()
    })
}

/// Takes one of those lines. Returns whether it was one.
pub fn read(name: &str, value: &str) -> bool {
    SAVES.with_borrow_mut(|saves| match name {
        "downloads_place" => {
            saves.place = match value {
                "" => Place::Usual,
                "cache" => Place::Cache,
                folder => Place::Own(folder.into()),
            };
            true
        }
        "downloads_ask" => {
            saves.ask = value == "true";
            true
        }
        "saved_file" => {
            let kept = value.split_once(' ').map(|(file, path)| (file.to_string(), PathBuf::from(path)));
            saves.kept.extend(kept);
            true
        }
        _ => false,
    })
}

pub fn place() -> Place {
    SAVES.with_borrow(|saves| saves.place.clone())
}

/// Whether every file is asked about
pub fn asks() -> bool {
    SAVES.with_borrow(|saves| saves.ask)
}

/// The copy of a file that has been put where the user wants it, if it is
/// still there and as large as it was.
pub fn copy_of(file: &types::File) -> Option<PathBuf> {
    let path = SAVES.with_borrow(|saves| {
        saves.kept.iter().rev().find(|(known, _)| *known == file.remote.unique_id).map(|(_, path)| path.clone())
    })?;
    let found = fs::metadata(&path).ok()?;
    (found.is_file() && (file.size == 0 || found.len() == file.size as u64)).then_some(path)
}

/// Whether a file really lies in one of the folders, whatever links and dots
/// there are in its path.
fn inside(path: &Path, folders: &[PathBuf]) -> bool {
    let Ok(real) = path.canonicalize() else { return false };
    real.is_file() && folders.iter().filter_map(|folder| folder.canonicalize().ok()).any(|folder| real.starts_with(folder))
}

/// Deletes a file for good, but only out of these folders.
fn erase(path: &Path, folders: &[PathBuf]) -> io::Result<()> {
    if !inside(path, folders) {
        return Err(io::Error::new(io::ErrorKind::PermissionDenied, "outside the folder for downloads"));
    }
    fs::remove_file(path)
}

/// The folder for downloads that the user has chosen, or that of Windows,
/// wherever it has been moved. Hidden checks have one of their own, so that
/// they leave the user's files alone.
pub fn downloads() -> Option<PathBuf> {
    if let Place::Own(folder) = place()
        && folder.is_dir()
    {
        return Some(folder);
    }
    if crate::app::hidden::on() {
        let folder = std::env::temp_dir().join("rustgram-hidden-downloads");
        return fs::create_dir_all(&folder).ok().map(|_| folder);
    }
    // SAFETY: Windows gives a string, which is freed once it is copied.
    let folder = unsafe {
        let wide = SHGetKnownFolderPath(&FOLDERID_Downloads, KF_FLAG_DEFAULT, None).ok()?;
        let folder = PathBuf::from(OsString::from_wide(wide.as_wide()));
        CoTaskMemFree(Some(wide.0 as *const _));
        folder
    };
    // The folder of the program in it, as the words of the settings say
    let folder = Some(folder).filter(|folder| folder.is_dir())?.join("Rustgram");
    fs::create_dir_all(&folder).ok().map(|_| folder)
}

/// What the picture really is, whatever the file is called.
fn format(bytes: &[u8]) -> Option<ImageFormat> {
    match image::guess_format(bytes).ok()? {
        image::ImageFormat::Png => Some(ImageFormat::Png),
        image::ImageFormat::Jpeg => Some(ImageFormat::Jpeg),
        image::ImageFormat::WebP => Some(ImageFormat::Webp),
        image::ImageFormat::Bmp => Some(ImageFormat::Bmp),
        _ => None,
    }
}

/// Copies a file. Onto itself it would be emptied, so that does nothing.
fn copy(from: &Path, to: &Path) -> io::Result<()> {
    if let (Ok(a), Ok(b)) = (from.canonicalize(), to.canonicalize())
        && a == b
    {
        return Ok(());
    }
    fs::copy(from, to).map(|_| ())
}

/// Copies a file into a folder under its name, or under one that is not
/// taken yet, as `photo (2).jpg`. A name is taken by making the file, so two
/// copies at once never write to one file, and nothing that is there is
/// written over. Returns where the copy is.
pub fn copy_free(from: &Path, dir: &Path) -> io::Result<PathBuf> {
    let name = from.file_name().map(PathBuf::from).unwrap_or_else(|| "photo.jpg".into());
    let stem = name.file_stem().unwrap_or_default().to_string_lossy();
    let extension = name.extension().map(|e| format!(".{}", e.to_string_lossy()));
    let extension = extension.unwrap_or_default();
    let mut source = fs::File::open(from)?;
    let mut n = 1;
    loop {
        let to = match n {
            1 => dir.join(format!("{stem}{extension}")),
            _ => dir.join(format!("{stem} ({n}){extension}")),
        };
        match fs::File::create_new(&to) {
            Ok(mut file) => {
                let done = io::copy(&mut source, &mut file);
                drop(file);
                // Half a file is of no use to anybody.
                if done.is_err() {
                    let _ = fs::remove_file(&to);
                }
                return done.map(|_| to);
            }
            // A folder of that name is refused in another way.
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists && !to.exists() => return Err(error),
            Err(_) => n += 1,
        }
    }
}

impl Rustgram {
    pub fn set_place(&mut self, place: Place, cx: &mut Context<Self>) {
        SAVES.with_borrow_mut(|saves| saves.place = place);
        self.layout.save();
        cx.notify();
    }

    pub fn set_ask_place(&mut self, ask: bool, cx: &mut Context<Self>) {
        SAVES.with_borrow_mut(|saves| saves.ask = ask);
        self.layout.save();
        cx.notify();
    }

    /// Puts a copy of a file that the user has asked for where it belongs: to
    /// the place chosen for it, or into the folder for downloads. From then on
    /// the copy is what is opened and shown.
    /// ponytail: the file stays in the cache of TDLib too, until that is
    /// cleared; TDLib knows no other place for its files.
    pub fn keep_download(&mut self, file: i32, to: Option<PathBuf>, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let Some(from) = self.files.get(&file).cloned() else { return };
        let kept = SAVES.with_borrow(|saves| saves.kept.iter().any(|(_, path)| *path == from));
        let folder = downloads().filter(|_| place() != Place::Cache && !kept);
        if to.is_none() && folder.is_none() {
            return;
        }
        let copied = cx.background_executor().spawn(async move {
            match (to, folder) {
                (Some(to), _) => copy(&from, &to).map(|_| to),
                (None, Some(folder)) => copy_free(&from, &folder),
                (None, None) => Ok(from),
            }
        });
        cx.spawn(async move |this, cx| {
            let done = copied.await;
            let found = functions::get_file(file, client).await;
            let _ = this.update(cx, |this, cx| match (done, found) {
                (Ok(path), Ok(enums::File::File(found))) => {
                    SAVES.with_borrow_mut(|saves| {
                        let id = found.remote.unique_id;
                        saves.kept.retain(|(known, _)| *known != id);
                        saves.kept.push((id, path.clone()));
                        let old = saves.kept.len().saturating_sub(KEPT);
                        saves.kept.drain(..old);
                    });
                    this.layout.save();
                    Rc::make_mut(&mut this.files).insert(file, path);
                    cx.notify();
                }
                (Ok(_), Err(error)) => eprintln!("save: {} {}", error.code, error.message),
                (Err(error), _) => {
                    eprintln!("save: {error}");
                    this.notify_user(t("own_file_save_failed").into(), cx);
                }
            });
        })
        .detach();
    }

    /// Deletes the copies of these files (deleteFiles of the download manager).
    /// What the user has put outside the folder for downloads stays, and the
    /// user is told so.
    pub fn erase_copies(&mut self, files: Vec<types::File>, cx: &mut Context<Self>) {
        let copies: Vec<PathBuf> = files.iter().filter_map(copy_of).collect();
        let ids: Vec<i32> = files.iter().map(|file| file.id).collect();
        let folders: Vec<PathBuf> = downloads().into_iter().collect();
        let erased = cx.background_executor().spawn(async move {
            let left = |path: &PathBuf| erase(path, &folders).map_err(|error| eprintln!("erase: {error}")).is_err();
            copies.into_iter().partition::<Vec<_>, _>(left)
        });
        cx.spawn(async move |this, cx| {
            let (left, gone) = erased.await;
            let _ = this.update(cx, |this, cx| {
                SAVES.with_borrow_mut(|saves| saves.kept.retain(|(_, path)| !gone.contains(path)));
                this.layout.save();
                let shown = Rc::make_mut(&mut this.files);
                ids.iter().for_each(|id| drop(shown.remove(id)));
                if let Some(td) = &mut this.td {
                    td.wanted.retain(|id| !ids.contains(id));
                }
                if !left.is_empty() {
                    this.notify_user(t("own_downloads_left").into(), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The downloaded photo of a message.
    pub fn picture_file(&self, message: &Message) -> Option<PathBuf> {
        let media = message.media.as_ref().filter(|media| media.kind == MediaKind::Photo)?;
        self.files.get(&media.full).filter(|_| !message.vanishes).cloned()
    }

    pub fn copy_picture(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let read = cx.background_executor().spawn(async move {
            let bytes = fs::read(&path).ok()?;
            Some(Image::from_bytes(format(&bytes)?, bytes))
        });
        cx.spawn(async move |this, cx| {
            let image = read.await;
            let _ = this.update(cx, |this, cx| {
                let text = match image {
                    Some(image) => {
                        crate::app::hidden::copy(cx, ClipboardItem::new_image(&image));
                        t("own_image_copied")
                    }
                    None => t("own_image_copy_failed"),
                };
                this.notify_user(text.into(), cx);
            });
        })
        .detach();
    }

    /// Asks where to put the file.
    pub fn save_as(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let home = || std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let folder = downloads().unwrap_or_else(home);
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
        let answer = cx.prompt_for_new_path(&folder, name.as_deref());
        cx.spawn(async move |this, cx| {
            let done = match answer.await {
                Ok(Ok(Some(to))) => {
                    cx.background_executor().spawn(async move { copy(&path, &to) }).await
                }
                Ok(Err(error)) => Err(io::Error::other(error.to_string())),
                // The user has changed their mind.
                _ => return,
            };
            let text = match done {
                Ok(()) => t("own_file_saved"),
                Err(error) => {
                    eprintln!("save: {error}");
                    t("own_file_save_failed")
                }
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text.into(), cx));
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_not_emptied_by_saving_it_onto_itself() {
        let dir = std::env::temp_dir().join(format!("rustgram-save-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.txt"), dir.join("b.txt"));
        fs::write(&a, "text").unwrap();
        copy(&a, &a).unwrap();
        copy(&a, &b).unwrap();
        assert_eq!(fs::read_to_string(&a).unwrap(), "text");
        assert_eq!(fs::read_to_string(&b).unwrap(), "text");
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn saved_files_never_replace_others() {
        let dir = std::env::temp_dir().join(format!("rustgram-free-name-{}", std::process::id()));
        let to = dir.join("to");
        fs::create_dir_all(&to).unwrap();
        let from = dir.join("a b.jpg");
        fs::write(&from, b"new").unwrap();
        assert_eq!(copy_free(&from, &to).unwrap(), to.join("a b.jpg"));
        // What is there stays as it is, a folder of that name too.
        fs::write(to.join("a b.jpg"), b"old").unwrap();
        fs::create_dir(to.join("a b (2).jpg")).unwrap();
        assert_eq!(copy_free(&from, &to).unwrap(), to.join("a b (3).jpg"));
        assert_eq!(fs::read(to.join("a b.jpg")).unwrap(), b"old");
        assert_eq!(fs::read(to.join("a b (3).jpg")).unwrap(), b"new");
        // Nothing is left of a copy that could not be begun.
        assert!(copy_free(&dir.join("none.jpg"), &to).is_err());
        assert!(!to.join("none.jpg").exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn only_files_of_the_folder_for_downloads_are_deleted() {
        let dir = std::env::temp_dir().join(format!("rustgram-erase-{}", std::process::id()));
        let (folder, other) = (dir.join("downloads"), dir.join("downloads-other"));
        fs::create_dir_all(folder.join("inner")).unwrap();
        fs::create_dir_all(&other).unwrap();
        let folders = [folder.clone()];
        let new = |path: PathBuf| fs::write(&path, "text").map(|_| path).unwrap();
        // Beside the folder, above it and through its dots: they stay.
        for path in [new(other.join("a.txt")), new(dir.join("b.txt")), folder.join("..").join("b.txt")] {
            assert!(erase(&path, &folders).is_err() && path.exists());
        }
        // A folder is not a file, and what is not there is no reason to stop.
        assert!(erase(&folder.join("inner"), &folders).is_err() && folder.join("inner").exists());
        assert!(erase(&folder.join("none.txt"), &folders).is_err());
        assert!(erase(&folder.join("a.txt"), &[]).is_err());
        for path in [new(folder.join("a.txt")), new(folder.join("inner").join("a.txt"))] {
            assert!(erase(&path, &folders).is_ok() && !path.exists());
        }
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copies_are_found_again_by_what_layout_txt_says() {
        let path = std::env::temp_dir().join(format!("rustgram kept {}.txt", std::process::id()));
        fs::write(&path, "text").unwrap();
        assert!(lines().is_empty() && !read("downloads", "x"));
        assert!(read("downloads_place", r"D:\My files") && read("downloads_ask", "true"));
        assert!(read("saved_file", &format!("AgAD {}", path.display())));
        assert_eq!((place(), asks()), (Place::Own(r"D:\My files".into()), true));
        let written = lines();
        SAVES.set(Saves::default());
        written.lines().filter_map(|line| line.split_once(" = ")).for_each(|(name, value)| assert!(read(name, value)));
        assert_eq!(lines(), written);
        let file = |id: &str, size| types::File {
            size,
            remote: types::RemoteFile { unique_id: id.into(), ..Default::default() },
            ..Default::default()
        };
        assert_eq!(copy_of(&file("AgAD", 4)), Some(path.clone()));
        // Another file has come in its place.
        assert_eq!(copy_of(&file("AgAD", 5)), None);
        assert_eq!(copy_of(&file("AgAE", 4)), None);
        fs::remove_file(&path).unwrap();
        assert_eq!(copy_of(&file("AgAD", 4)), None);
        SAVES.set(Saves::default());
    }

    #[test]
    fn pictures_are_known_by_their_bytes() {
        assert!(matches!(format(b"\x89PNG\r\n\x1a\n0000"), Some(ImageFormat::Png)));
        assert!(matches!(format(&[0xff, 0xd8, 0xff, 0xe0, 0, 0]), Some(ImageFormat::Jpeg)));
        assert!(format(b"text").is_none());
    }
}
