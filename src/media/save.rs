//! Saving a file of a message where the user wants it, and copying pictures.

use crate::{
    telegram::model::{MediaKind, Message},
    ui::Rustgram,
};
use gpui::{ClipboardItem, Context, Image, ImageFormat};
use std::{
    fs, io,
    path::{Path, PathBuf},
};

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
                        "Изображение скопировано"
                    }
                    None => "Не удалось скопировать изображение",
                };
                this.notify_user(text.into(), cx);
            });
        })
        .detach();
    }

    /// Asks where to put the file.
    pub fn save_as(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        let home = std::env::var_os("USERPROFILE").map(PathBuf::from).unwrap_or_default();
        let folder = home.join("Downloads");
        let folder = if folder.is_dir() { folder } else { home };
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
                Ok(()) => "Файл сохранён",
                Err(error) => {
                    eprintln!("save: {error}");
                    "Не удалось сохранить файл"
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
