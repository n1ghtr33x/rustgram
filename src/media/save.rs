//! Saving a file of a message where the user wants it, and copying pictures.

use crate::{
    kit::lang::t,
    telegram::model::{MediaKind, Message},
    ui::Rustgram,
};
use gpui::{ClipboardItem, Context, Image, ImageFormat};
use std::{
    ffi::OsString,
    fs, io,
    os::windows::ffi::OsStringExt,
    path::{Path, PathBuf},
};
use windows::Win32::{
    System::Com::CoTaskMemFree,
    UI::Shell::{FOLDERID_Downloads, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
};

/// The folder for downloads, wherever the user has moved it. Hidden checks
/// have one of their own, so that they leave the user's files alone.
pub fn downloads() -> Option<PathBuf> {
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
    Some(folder).filter(|folder| folder.is_dir())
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

impl Rustgram {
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
    fn pictures_are_known_by_their_bytes() {
        assert!(matches!(format(b"\x89PNG\r\n\x1a\n0000"), Some(ImageFormat::Png)));
        assert!(matches!(format(&[0xff, 0xd8, 0xff, 0xe0, 0, 0]), Some(ImageFormat::Jpeg)));
        assert!(format(b"text").is_none());
    }
}
