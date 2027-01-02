//! Saving a file of a message where the user wants it, and copying pictures.

use crate::{
    app::files,
    kit::lang::t,
    messages::batch::file_kept,
    telegram::model::{CardKind, MediaKind, Message},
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
    sync::atomic::{AtomicUsize, Ordering},
    time::UNIX_EPOCH,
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

/// Where the user wants one file that is still on its way
#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// Into a folder, under its own name
    Folder(PathBuf),
    /// To a place of its own. `true` when there was a file already, and the
    /// user has agreed to lose it.
    File(PathBuf, bool),
}

/// A copy that is on the disk
#[derive(Clone, Debug, PartialEq)]
struct Kept {
    /// The name that Telegram has for a file everywhere and always
    /// (remoteFile.unique_id)
    file: String,
    /// When it was written, in milliseconds. Another file that has come in
    /// its place has another time (FileLocation::check).
    time: u64,
    path: PathBuf,
}

/// What `layout.txt` keeps about files that are saved
#[derive(Default)]
struct Saves {
    place: Place,
    /// Every file is asked about.
    ask: bool,
    kept: Vec<Kept>,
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
        let kept = saves.kept.iter();
        let kept = kept.map(|Kept { file, time, path }| format!("saved_file = {file} {time} {}\n", path.display()));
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
            // Without a time nobody knows whose file is there now, so such a
            // line is forgotten, and the file is left alone.
            let kept = value.split_once(' ').and_then(|(file, rest)| {
                let (time, path) = rest.split_once(' ')?;
                Some(Kept { file: file.into(), time: time.parse().ok()?, path: path.into() })
            });
            // Every account reads the settings anew.
            if let Some(kept) = kept {
                saves.kept.retain(|old| old.file != kept.file);
                saves.kept.push(kept);
            }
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

/// When a file was written, in milliseconds
fn written(found: &fs::Metadata) -> Option<u64> {
    Some(found.modified().ok()?.duration_since(UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// The copy of a file that has been put where the user wants it, if it is
/// still there, as large as it was and not written since.
pub fn copy_of(file: &types::File) -> Option<PathBuf> {
    let kept = SAVES.with_borrow(|saves| saves.kept.iter().rev().find(|kept| kept.file == file.remote.unique_id).cloned())?;
    let found = fs::metadata(&kept.path).ok()?;
    let same = found.is_file() && (file.size == 0 || found.len() == file.size as u64) && written(&found) == Some(kept.time);
    same.then_some(kept.path)
}

/// Whether a file may be shown in its folder, or given to another program. Of
/// what is protected Telegram Desktop has no file at all, unless the user has
/// clicked it to have it: here the others lie among the files of TDLib. A
/// click on a picture only shows it.
pub fn may_reveal(kept: bool, message: &Message, path: &Path) -> bool {
    let file = message.card.as_ref().is_some_and(|card| matches!(card.kind, CardKind::Document { .. }));
    let clicked = || file && !message.vanishes && super::viewer::picture_file(message).is_none();
    !kept || clicked() || is_copy(path)
}

/// Whether a file is one of the copies that were put where the user wants them
pub fn is_copy(path: &Path) -> bool {
    SAVES.with_borrow(|saves| saves.kept.iter().any(|kept| kept.path == path))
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

/// Copies a file into a folder under its name.
pub fn copy_free(from: &Path, dir: &Path) -> io::Result<PathBuf> {
    copy_beside(from, dir, from.file_name().map(PathBuf::from).unwrap_or_else(|| "photo.jpg".into()))
}

/// Copies a file into a folder under a name, or under one that is not
/// taken yet, as `photo (2).jpg`. A name is taken by making the file, so two
/// copies at once never write to one file, and nothing that is there is
/// written over. Returns where the copy is.
fn copy_beside(from: &Path, dir: &Path, name: PathBuf) -> io::Result<PathBuf> {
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
                return done.map(|_| to).inspect(|to| files::mark(to, ""));
            }
            // A folder of that name is refused in another way.
            Err(error) if error.kind() != io::ErrorKind::AlreadyExists && !to.exists() => return Err(error),
            Err(_) => n += 1,
        }
    }
}

/// How many copies are being made at this moment
static COPIES: AtomicUsize = AtomicUsize::new(0);

struct Copying;

impl Copying {
    fn begin() -> Self {
        COPIES.fetch_add(1, Ordering::Relaxed);
        Self
    }
}

impl Drop for Copying {
    fn drop(&mut self) {
        COPIES.fetch_sub(1, Ordering::Relaxed);
    }
}

/// Whether a file is on its way to where the user wants it: half of it would
/// stay there if the program ended now.
pub fn copies() -> bool {
    COPIES.load(Ordering::Relaxed) > 0
}

/// Copies a file where the user wants it, and tells where that is now. `came`
/// is `files::came` of it, which only the thread of the windows can tell.
fn put(from: &Path, to: Target, came: bool) -> io::Result<PathBuf> {
    match to {
        Target::Folder(folder) => copy_free(from, &folder),
        // The user may have chosen the very file that was sent, and that is theirs.
        Target::File(to, true) => copy(from, &to).map(|_| to).inspect(|to| if came { files::mark(to, "") }),
        Target::File(to, false) => match (to.parent(), to.file_name()) {
            // Somebody else may have made a file there since it was chosen.
            (Some(folder), Some(name)) => copy_beside(from, folder, name.into()),
            _ => Err(io::ErrorKind::InvalidInput.into()),
        },
    }
}

impl Rustgram {
    pub fn set_place(&mut self, place: Place, cx: &mut Context<Self>) {
        SAVES.with_borrow_mut(|saves| saves.place = place);
        self.media_settings_save(cx);
        cx.notify();
    }

    pub fn set_ask_place(&mut self, ask: bool, cx: &mut Context<Self>) {
        SAVES.with_borrow_mut(|saves| saves.ask = ask);
        self.media_settings_save(cx);
        cx.notify();
    }

    /// Puts a copy of a file that the user has asked for where it belongs: to
    /// the place chosen for it, or into the folder for downloads. From then on
    /// the copy is what is opened and shown.
    /// ponytail: the file stays in the cache of TDLib too, until that is
    /// cleared; TDLib knows no other place for its files.
    pub fn keep_download(&mut self, file: i32, to: Option<Target>, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let Some(from) = self.files.get(&file).cloned() else { return };
        let kept = is_copy(&from);
        let usual = || downloads().filter(|_| place() != Place::Cache && !kept).map(Target::Folder);
        let Some(to) = to.or_else(usual) else { return };
        let (copying, came) = (Copying::begin(), files::came(&from));
        let copied = cx.background_executor().spawn(async move {
            let _copying = copying;
            let path = put(&from, to, came)?;
            let time = written(&fs::metadata(&path)?).ok_or(io::ErrorKind::Unsupported)?;
            io::Result::Ok((path, time))
        });
        cx.spawn(async move |this, cx| {
            let done = copied.await;
            let found = functions::get_file(file, client).await;
            let _ = this.update(cx, |this, cx| match (done, found) {
                (Ok((path, time)), Ok(enums::File::File(found))) => {
                    SAVES.with_borrow_mut(|saves| {
                        let id = found.remote.unique_id;
                        saves.kept.retain(|kept| kept.file != id);
                        saves.kept.push(Kept { file: id, time, path: path.clone() });
                        let old = saves.kept.len().saturating_sub(KEPT);
                        saves.kept.drain(..old);
                    });
                    this.media_settings_save(cx);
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
                SAVES.with_borrow_mut(|saves| saves.kept.retain(|kept| !gone.contains(&kept.path)));
                this.media_settings_save(cx);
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

    /// The same for a file of a message of a chat
    pub fn may_reveal(&self, chat: i64, message: &Message, path: &Path) -> bool {
        may_reveal(file_kept(self.chat(chat).is_some_and(|chat| chat.protected), message), message, path)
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

    /// Asks where to put a file of a message.
    pub fn save_as(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let came = files::came(&path);
        self.save_to(path, came, cx);
    }

    /// Asks where to put the file. It gets a mark if it has come from the net.
    pub fn save_to(&mut self, path: PathBuf, came: bool, cx: &mut Context<Self>) {
        let home = || std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let folder = downloads().unwrap_or_else(home);
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned());
        let answer = cx.prompt_for_new_path(&folder, name.as_deref());
        cx.spawn(async move |this, cx| {
            let done = match answer.await {
                Ok(Ok(Some(to))) => {
                    let _copying = Copying::begin();
                    let copied = async move { copy(&path, &to).inspect(|_| if came { files::mark(&to, "") }) };
                    cx.background_executor().spawn(copied).await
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
    use crate::telegram::model::Card;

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
    fn a_saved_file_is_written_down_once() {
        // Two accounts read the same settings.
        for _ in 0..2 {
            assert!(read("saved_file", "abc 5 C:\\a b.jpg"));
        }
        assert!(read("saved_file", "abc 6 C:\\c.jpg") && read("saved_file", "without a time"));
        let kept = SAVES.with_borrow(|saves| saves.kept.iter().map(|kept| (kept.time, kept.path.clone())).collect::<Vec<_>>());
        assert_eq!(kept, [(6, PathBuf::from("C:\\c.jpg"))]);
    }

    #[test]
    fn what_is_protected_is_shown_in_a_folder_only_if_it_was_clicked() {
        let card = |kind| Some(Card { file: 8, size: 1, kind });
        let file = |name: &str| Message { card: card(CardKind::Document { name: name.into(), thumb: None }), ..Message::default() };
        let song = Message { card: card(CardKind::Song { name: "song".into(), seconds: 3, cover: None }), ..Message::default() };
        let inside = Path::new("C:\\tdlib\\music\\song.mp3");
        assert!(may_reveal(false, &song, inside) && !may_reveal(true, &song, inside));
        // A click on a file saves it, and a click on a picture shows it.
        assert!(may_reveal(true, &file("list.pdf"), inside) && !may_reveal(true, &file("a.png"), inside));
        // The user has saved it before.
        assert!(read("saved_file", "song 5 C:\\music\\song.mp3"));
        assert!(may_reveal(true, &song, Path::new("C:\\music\\song.mp3")) && !may_reveal(true, &song, inside));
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
    fn a_chosen_place_is_written_over_only_with_leave() {
        let dir = std::env::temp_dir().join(format!("rustgram-target-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let (from, to) = (dir.join("from.txt"), dir.join("to.txt"));
        fs::write(&from, "new").unwrap();
        assert_eq!(put(&from, Target::File(to.clone(), false), true).unwrap(), to);
        // Another file has come there while this one was on its way.
        fs::write(&to, "theirs").unwrap();
        assert_eq!(put(&from, Target::File(to.clone(), false), true).unwrap(), dir.join("to (2).txt"));
        assert_eq!(fs::read_to_string(&to).unwrap(), "theirs");
        assert_eq!(put(&from, Target::File(to.clone(), true), true).unwrap(), to);
        assert_eq!(fs::read_to_string(&to).unwrap(), "new");
        assert_eq!(put(&from, Target::Folder(dir.clone()), true).unwrap(), dir.join("from (2).txt"));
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
        let time = written(&fs::metadata(&path).unwrap()).unwrap();
        assert!(read("saved_file", &format!("AgAD {time} {}", path.display())));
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
        assert_eq!(copy_of(&file("AgAD", 5)), None);
        assert_eq!(copy_of(&file("AgAE", 4)), None);
        // Another file has come in its place, as large as the copy was.
        let later = std::time::SystemTime::now() + std::time::Duration::from_secs(5);
        fs::File::options().write(true).open(&path).unwrap().set_modified(later).unwrap();
        assert_eq!(copy_of(&file("AgAD", 4)), None);
        // An old line has no time: whose file that is nobody knows.
        SAVES.set(Saves::default());
        assert!(read("saved_file", &format!("AgAD {}", path.display())) && lines().is_empty());
        assert_eq!(copy_of(&file("AgAD", 4)), None);
        fs::remove_file(&path).unwrap();
        SAVES.set(Saves::default());
    }

    #[test]
    fn pictures_are_known_by_their_bytes() {
        assert!(matches!(format(b"\x89PNG\r\n\x1a\n0000"), Some(ImageFormat::Png)));
        assert!(matches!(format(&[0xff, 0xd8, 0xff, 0xe0, 0, 0]), Some(ImageFormat::Jpeg)));
        assert!(format(b"text").is_none());
    }
}
