//! Sending photos, videos and files: picking, preparing and the box with a caption.

use crate::{
    editor::{Edits, can_edit},
    kit::icons::icon,
    kit::lang::t,
    telegram::model::{self, Card, CardKind, fit},
    kit::theme::c,
    ui::{PLAY, Rustgram, length_plate, play_circle},
    media::{video, voice},
};
use anyhow::{Result, ensure};
use base64::prelude::*;
use gpui::{
    ClipboardEntry, Context, Div, Focusable, FontWeight, MouseButton, MouseDownEvent, ObjectFit, PathPromptOptions,
    Stateful, Window, div, img, prelude::*, px,
};
use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use std::{
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, Ordering},
    },
    time::{Duration, SystemTime},
};
use tdlib_rs::{
    enums::{InputFile, InputMessageContent},
    types,
};

/// Telegram's limit for one album.
const ALBUM: usize = 10;
/// Longest side of a sent photo.
const SIDE: u32 = 1280;
/// Telegram's limit for the still picture of a video.
const STILL_SIDE: u32 = 320;

/// A photo converted to JPEG, or a video or file as it is, ready to be sent.
#[derive(Clone, Debug)]
pub struct Attachment {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    /// Present for videos.
    pub film: Option<Film>,
    /// The first frame of a video, if it could be decoded.
    pub still: Option<Still>,
    /// The file as it was picked, for sending without compression.
    pub original: PathBuf,
    pub size: i64,
    /// Can only be sent as a file.
    pub plain: bool,
    /// Ogg with Opus inside, which may go as a voice message
    pub voice: bool,
    /// What the editor did to it, and to which file
    pub edits: Option<Arc<(PathBuf, Edits)>>,
}

#[derive(Clone, Debug)]
pub struct Film {
    pub seconds: u32,
    /// Whether it can be watched while downloading.
    pub streams: bool,
}

#[derive(Clone, Debug)]
pub struct Still {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
}

impl Attachment {
    fn plain(path: PathBuf) -> Self {
        Self {
            original: path.clone(),
            path,
            width: 0,
            height: 0,
            film: None,
            still: None,
            size: 0,
            plain: true,
            voice: false,
            edits: None,
        }
    }

    pub fn name(&self) -> String {
        self.original.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }

    /// The file with its picture.
    pub fn shown(&self) -> Option<&PathBuf> {
        match self.film {
            Some(_) => self.still.as_ref().map(|still| &still.path),
            None => Some(&self.path),
        }
    }
}

pub enum Source {
    File(PathBuf),
    Bytes(Vec<u8>),
}

pub fn outgoing() -> PathBuf {
    std::env::temp_dir().join("rustgram")
}

/// Removes copies of photos that were sent long ago.
pub fn clean_up() {
    let week = Duration::from_secs(7 * 86400);
    for entry in fs::read_dir(outgoing()).into_iter().flatten().flatten() {
        let old = entry
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age > week));
        if old {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Pictures that can be sent as photos.
fn is_picture(path: &Path) -> bool {
    let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
    ["jpg", "jpeg", "png", "webp", "bmp"].contains(&extension.as_str())
}

/// canSendAsVoice: nothing else goes as a voice message in Telegram Desktop
/// either, so there is nothing to encode anew.
fn is_opus(path: &Path) -> bool {
    let mut start = Vec::new();
    let read = fs::File::open(path).and_then(|file| file.take(64).read_to_end(&mut start));
    read.is_ok() && start.starts_with(b"OggS") && start.windows(8).any(|part| part == b"OpusHead")
}

/// How long a voice message is, and its shape
fn listen(path: &Path) -> Result<(i32, Vec<u8>)> {
    let wav = voice::to_wav(&fs::read(path)?)?;
    let rate = u32::from_le_bytes(wav[24..28].try_into()?);
    let peaks = wav[44..].as_chunks().0.iter().map(|part| i16::from_le_bytes(*part).unsigned_abs());
    let peaks: Vec<u16> = peaks.collect();
    Ok(((peaks.len() as u32).div_ceil(rate) as i32, shape(&peaks)))
}

/// ReduceWaveform: up to a hundred numbers from 0 to 31. One loud click does
/// not make the rest flat, and silence stays flat.
fn shape(peaks: &[u16]) -> Vec<u8> {
    let bars = peaks.chunks(peaks.len().div_ceil(100).max(1)).map(|part| part.iter().copied().max().unwrap_or(0) as u32);
    let bars: Vec<u32> = bars.collect();
    let most = (bars.iter().sum::<u32>() as f32 * 1.8 / bars.len().max(1) as f32).max(2500.) as u32;
    bars.into_iter().map(|bar| (bar.min(most) * 31 / most) as u8).collect()
}

/// Looks at a file and prepares it the way Telegram sends its kind. What is
/// neither a photo nor a playable video goes as a plain file.
pub fn prepare(source: &Source, dir: &Path) -> Result<Attachment> {
    let path = match source {
        Source::Bytes(bytes) => return prepare_photo(bytes.clone(), dir),
        // TDLib needs the whole path.
        Source::File(path) => std::path::absolute(path)?,
    };
    let meta = fs::metadata(&path)?;
    ensure!(meta.is_file() && meta.len() > 0, "not a file, or an empty one");
    let size = meta.len() as i64;
    let ready = if is_picture(&path) {
        fs::read(&path).map_err(Into::into).and_then(|bytes| prepare_photo(bytes, dir))
    } else if video::can_send(&path) {
        prepare_video(&path, dir)
    } else {
        Ok(Attachment { voice: is_opus(&path), ..Attachment::plain(path.clone()) })
    };
    let ready = ready.unwrap_or_else(|error| {
        eprintln!("attachment sent as a file: {error:#}");
        Attachment::plain(path.clone())
    });
    Ok(Attachment { original: path, size, ..ready })
}

/// Turns the picture upright, puts it on white, because JPEG has no
/// transparency, and shrinks it to the size that `fit` tells.
pub fn upright(bytes: Vec<u8>, fit: impl Fn(u32, u32) -> (u32, u32)) -> Result<RgbImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    let (width, height) = fit(image.width(), image.height());
    if width < image.width() || height < image.height() {
        image = image.thumbnail(width, height);
    }
    let rgba = image.to_rgba8();
    Ok(RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0.map(u32::from);
        Rgb([r, g, b].map(|v| ((v * a + 255 * (255 - a)) / 255) as u8))
    }))
}

/// Shrinks the picture and stores it as JPEG in `dir`. Re-encoding also drops
/// metadata such as the place where it was taken.
fn prepare_photo(bytes: Vec<u8>, dir: &Path) -> Result<Attachment> {
    let flat = upright(bytes, |w, h| (w.min(SIDE), h.min(SIDE)))?;
    prepare_flat(&flat, dir)
}

fn prepare_flat(flat: &RgbImage, dir: &Path) -> Result<Attachment> {
    let path = store(flat, dir)?;
    let size = fs::metadata(&path)?.len() as i64;
    let (width, height) = flat.dimensions();
    Ok(Attachment { width, height, size, plain: false, ..Attachment::plain(path) })
}

/// The picture that the editor has made: as it is for sending as a file, and
/// shrunk for sending as a photo.
pub fn prepare_picture(picture: RgbImage, dir: &Path) -> Result<Attachment> {
    let whole = prepare_flat(&picture, dir)?;
    if whole.width <= SIDE && whole.height <= SIDE {
        return Ok(whole);
    }
    let small = DynamicImage::ImageRgb8(picture).thumbnail(SIDE, SIDE).to_rgb8();
    Ok(Attachment { original: whole.original, size: whole.size, ..prepare_flat(&small, dir)? })
}

/// Videos are sent as they are, together with a small picture.
fn prepare_video(path: &Path, dir: &Path) -> Result<Attachment> {
    let info = video::probe(path)?;
    let still = match info.first_frame {
        Some(frame) => {
            let frame = DynamicImage::ImageRgb8(frame).thumbnail(STILL_SIDE, STILL_SIDE).to_rgb8();
            Some(Still { path: store(&frame, dir)?, width: frame.width(), height: frame.height() })
        }
        None => None,
    };
    Ok(Attachment {
        width: info.width,
        height: info.height,
        film: Some(Film { seconds: info.seconds, streams: video::can_stream(path) }),
        still,
        plain: false,
        ..Attachment::plain(path.into())
    })
}

/// Saves a picture as JPEG under a new name.
pub fn store(picture: &RgbImage, dir: &Path) -> Result<PathBuf> {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    fs::create_dir_all(dir)?;
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_millis();
    let name = format!("{time}-{}.jpg", NEXT.fetch_add(1, Ordering::Relaxed));
    let path = dir.join(name);
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 87).encode_image(picture)?;
    fs::write(&path, jpeg)?;
    Ok(path)
}

impl Rustgram {
    /// Opens the system dialog for picking photos, videos and files.
    pub fn pick_photos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Выбрать файлы".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                let sources = paths.into_iter().map(Source::File).collect();
                let _ = this.update_in(cx, |this, window, cx| this.attach(sources, window, cx));
            }
        })
        .detach();
    }

    /// Takes pictures out of the clipboard after a paste that had no text.
    pub fn paste_photos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(item) = cx.read_from_clipboard() else { return };
        let sources = item
            .into_entries()
            .flat_map(|entry| match entry {
                ClipboardEntry::Image(image) => vec![Source::Bytes(image.bytes)],
                ClipboardEntry::ExternalPaths(paths) => {
                    paths.paths().iter().cloned().map(Source::File).collect()
                }
                ClipboardEntry::String(_) => Vec::new(),
            })
            .collect();
        self.attach(sources, window, cx);
    }

    /// Prepares pictures in the background and shows them in the box.
    pub fn attach(&mut self, mut sources: Vec<Source>, window: &mut Window, cx: &mut Context<Self>) {
        if sources.is_empty() || !self.can_write() {
            return;
        }
        let swap = self.editing.as_ref().is_some_and(crate::telegram::model::Message::may_swap);
        if swap {
            // The new file takes the place of the old one, and the words stay.
            self.photos.clear();
            sources.truncate(1);
            let text = self.composer.read(cx).written();
            self.caption.update(cx, |input, cx| input.put(&text, cx));
        }
        // The box belongs to the chat it was opened in.
        let chat = self.selected;
        let free = ALBUM.saturating_sub(self.photos.len());
        if sources.len() > free {
            sources.truncate(free);
            self.notify_user(format!("За раз можно отправить не больше {ALBUM} файлов"), cx);
        }
        let work = cx.background_executor().spawn(async move {
            sources.iter().map(|source| prepare(source, &outgoing())).collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let results = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.selected != chat {
                    return;
                }
                for result in results {
                    match result {
                        Ok(photo) if this.photos.len() < ALBUM => this.photos.push(photo),
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("attachment: {error:#}");
                            let text = "Это не удалось прикрепить: пустой файл, папка или нет доступа";
                            this.notify_user(text.into(), cx);
                        }
                    }
                }
                if !this.photos.is_empty() {
                    window.focus(&this.caption.focus_handle(cx), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Sends a file of the box as a voice message with the caption, at once.
    /// Telegram Desktop only marks the file until the box is sent.
    pub fn send_voice(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(chat), Some(photo)) = (self.selected, self.photos.get(index)) else { return };
        let path = photo.original.clone();
        let file = path.clone();
        let heard = cx.background_executor().spawn(async move { listen(&file) });
        cx.spawn_in(window, async move |this, cx| {
            let heard = heard.await;
            let _ = this.update_in(cx, |this, window, cx| {
                // The box may have been closed or sent by now.
                let place = this.photos.iter().position(|photo| photo.original == path);
                let Some(place) = place.filter(|_| this.selected == Some(chat) && this.can_write()) else { return };
                let (seconds, shape) = match heard {
                    Ok(heard) => heard,
                    Err(error) => {
                        eprintln!("voice: {error:#}");
                        return this.notify_user(t("own_voice_failed").into(), cx);
                    }
                };
                let caption = this.caption.read(cx).written().trim();
                let reply_to = this.reply_to.take();
                this.photos.remove(place);
                if this.photos.is_empty() {
                    this.cancel_photos(window, cx);
                } else {
                    this.caption.update(cx, |input, cx| input.take(cx));
                }
                cx.notify();
                if this.client().is_none() {
                    let file = 1000 + this.files.len() as i32;
                    let size = fs::metadata(&path).map_or(0, |meta| meta.len() as i64);
                    Rc::make_mut(&mut this.files).insert(file, path);
                    let card = Card { file, size, kind: CardKind::Voice { seconds, shape, heard: true } };
                    return this.add_demo_message(chat, caption.text, None, Some(card), reply_to);
                }
                let path = path.to_string_lossy().into_owned();
                let content = InputMessageContent::InputMessageVoiceNote(types::InputMessageVoiceNote {
                    voice_note: InputFile::Local(types::InputFileLocal { path }),
                    duration: seconds,
                    waveform: BASE64_STANDARD.encode(voice::pack(&shape)),
                    caption: (!caption.text.is_empty()).then(|| caption.write()),
                    self_destruct_type: None,
                });
                this.post(chat, vec![content], reply_to.map(|m| m.id), cx);
            });
        })
        .detach();
    }

    pub fn cancel_photos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.photos.clear();
        (self.as_files, self.veil) = (false, false);
        self.caption.update(cx, |input, cx| input.take(cx));
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    pub fn render_photo_box(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let button = |id: &'static str, label: &'static str| -> Stateful<Div> {
            // defaultBoxButton
            div()
                .id(id)
                .h(px(36.))
                .px(px(14.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("lightButtonFg"))
                .hover(|s| s.bg(c("lightButtonBgOver")))
                .child(label)
        };
        let swap = self.editing.as_ref().is_some_and(crate::telegram::model::Message::may_swap);
        let count = self.photos.len();
        let (files, media): (Vec<_>, Vec<_>) =
            self.photos.iter().partition(|photo| self.as_files || photo.plain);
        let films = media.iter().filter(|photo| photo.film.is_some()).count();
        let title = match (count, films) {
            _ if swap => "Заменить файл".to_string(),
            (1, _) if !files.is_empty() => "Отправить файл".to_string(),
            (n, _) if !files.is_empty() => format!("Отправить файлы: {n}"),
            (1, 0) => "Отправить изображение".to_string(),
            (1, _) => "Отправить видео".to_string(),
            (n, 0) => format!("Отправить фото: {n}"),
            (n, films) if n == films => format!("Отправить видео: {n}"),
            (n, _) => format!("Отправить фото и видео: {n}"),
        };
        let preview = |photo: &Attachment, w: f32, h: f32| {
            let index = self.photos.iter().position(|other| std::ptr::eq(other, photo)).unwrap_or(0);
            div()
                .id(("attachment", index))
                // A photo opens in the editor: canEditPhoto.
                .when(can_edit(photo), |el| {
                    el.cursor_pointer()
                        .on_click(cx.listener(move |this, _, window, cx| this.editor_open(index, window, cx)))
                        .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.editor_offer(index, event.position, cx)
                        }))
                })
                .relative()
                .flex_none()
                .w(px(w))
                .h(px(h))
                .rounded(px(6.))
                .bg(c("msgDateImgBg"))
                .children(photo.shown().map(|path| {
                    // Out of the flow, or tall pictures would stretch the box.
                    img(path.clone())
                        .absolute()
                        .left_0()
                        .top_0()
                        .size_full()
                        .rounded(px(6.))
                        .object_fit(ObjectFit::Cover)
                }))
                .when_some(photo.film.as_ref(), |el, film| {
                    el.child(play_circle("history_file_play", scale).left(px((w - PLAY) / 2.)).top(px((h - PLAY) / 2.)))
                        .child(length_plate(model::duration(film.seconds as i32)))
                })
        };
        let previews = match &media[..] {
            [] => div(),
            [photo] => {
                // sendMediaPreviewSize 308
                let (w, h) = fit(photo.width as f32, photo.height as f32, 308., 360.);
                // editMediaHintLabel
                let hint = (swap && can_edit(photo)).then(|| {
                    let hint = div().pt(px(11.)).text_color(c("windowSubTextFg"));
                    hint.child(t("lng_edit_photo_editor_hint"))
                });
                div()
                    .child(div().flex().justify_center().child(preview(photo, w, h)))
                    .children(hint)
            }
            photos => div()
                .flex()
                .flex_wrap()
                .gap(px(4.))
                .children(photos.iter().map(|photo| preview(photo, 100., 100.))),
        };
        let file_row = |photo: &Attachment| {
            let line = || div().h(px(18.)).truncate();
            let index = self.photos.iter().position(|other| std::ptr::eq(other, photo)).unwrap_or(0);
            div()
                .when(photo.voice && !swap, |el| {
                    el.on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.editor_offer(index, event.position, cx)
                    }))
                })
                .flex()
                .items_center()
                .gap(px(11.))
                .py(px(4.))
                .child(
                    div()
                        .flex_none()
                        .size(px(PLAY))
                        .rounded(px(PLAY / 2.))
                        .bg(c("msgFileInBg"))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("history_file_document", c("historyFileInIconFg"), scale)),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(line().font_weight(FontWeight::SEMIBOLD).child(photo.name()))
                        .child(
                            line()
                                .text_color(c("windowSubTextFg"))
                                .child(model::file_size(photo.size)),
                        ),
                )
        };
        let tick = |id: &'static str, label: &'static str, on: bool| {
            let (bg, border) = if on {
                (c("windowBgActive"), c("windowBgActive"))
            } else {
                (c("boxBg"), c("checkboxFg"))
            };
            div()
                .id(id)
                .mx(px(28.))
                .mt(px(12.))
                .flex()
                .items_center()
                .gap(px(10.))
                .cursor_pointer()
                .child(
                    div()
                        .size(px(18.))
                        .rounded(px(4.))
                        .border_2()
                        .border_color(border)
                        .bg(bg)
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |el| {
                            el.child(icon("history_sent", c("historyFileThumbIconFg"), scale))
                        }),
                )
                .child(label)
        };
        let choice = self.photos.iter().any(|photo| !photo.plain).then(|| {
            let files = tick("as-files", "Отправить как файл, без сжатия", self.as_files);
            let files = files.on_click(cx.listener(|this, _, _, cx| {
                this.as_files = !this.as_files;
                cx.notify();
            }));
            div().child(files).when(!self.as_files, |el| {
                el.child(tick("veil", "Скрыть под спойлером", self.veil).on_click(cx.listener(
                    |this, _, _, cx| {
                        this.veil = !this.veil;
                        cx.notify();
                    },
                )))
            })
        });
        div()
            .absolute()
            .inset_0()
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(c("layerBg"))
            .child(
                div()
                    .w(px(364.)) // boxWideWidth
                    // In a low window only the previews get smaller and scroll.
                    .max_h_full()
                    .flex()
                    .flex_col()
                    .rounded(px(8.)) // boxRadius
                    .bg(c("boxBg"))
                    .shadow(crate::kit::shadow::layer())
                    .child(
                        div()
                            .flex_none()
                            .h(px(48.)) // boxTitleHeight
                            .pl(px(24.)) // boxTitlePosition
                            .pt(px(13.))
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("boxTitleFg"))
                            .child(title),
                    )
                    .child(
                        div()
                            .id("attachments")
                            .px(px(28.)) // boxPhotoPadding
                            .max_h(px(380.))
                            .overflow_y_scroll()
                            .child(previews)
                            .children(files.iter().map(|photo| file_row(photo))),
                    )
                    .children(choice)
                    .child(
                        div()
                            .flex_none()
                            .mx(px(28.))
                            .mt(px(16.))
                            .pb(px(6.))
                            .max_h(px(120.))
                            .overflow_hidden()
                            .border_b_2()
                            .border_color(c("activeLineFg"))
                            .child(self.caption.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .p(px(12.))
                            .child(button("cancel-photos", "Отмена").on_click(
                                cx.listener(|this, _, window, cx| this.cancel_photos(window, cx)),
                            ))
                            .child(button("send-photos", if swap { "Заменить" } else { "Отправить" }).on_click(
                                cx.listener(|this, _, window, cx| this.send_photos(window, cx)),
                            ).on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                this.open_send_menu(event.position, cx)
                            }))),
                    ),
            )
            .children(self.editor_menu(scale, cx))
            .children(self.editor_layer())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, Rgba, RgbaImage};

    #[test]
    fn photos_and_videos_are_prepared() {
        let dir = std::env::temp_dir().join(format!("rustgram-test-{}", std::process::id()));
        let mut png = Vec::new();
        RgbaImage::from_pixel(2560, 640, Rgba([255, 0, 0, 0]))
            .write_to(&mut Cursor::new(&mut png), ImageFormat::Png)
            .unwrap();
        let photo = prepare(&Source::Bytes(png), &dir).unwrap();
        assert_eq!((photo.width, photo.height), (1280, 320));
        let saved = image::open(&photo.path).unwrap().to_rgb8();
        // Fully transparent becomes white.
        assert!(saved.get_pixel(5, 5).0.iter().all(|v| *v > 250));
        assert!(prepare(&Source::Bytes(b"not a picture".to_vec()), &dir).is_err());

        let film = dir.join("film.mp4");
        video::write_sample(&film, 640, 480, 1);
        let sent = prepare(&Source::File(film.clone()), &dir).unwrap();
        assert_eq!((sent.path, sent.width, sent.height), (film.clone(), 640, 480));
        assert_eq!(sent.film.unwrap().seconds, 1);
        let still = sent.still.unwrap();
        assert_eq!((still.width, still.height), (320, 240));
        assert_eq!(image::image_dimensions(still.path).unwrap(), (320, 240));
        assert!(!sent.plain && sent.original == film);

        // Everything else is a plain file, even what only looks like media.
        for name in ["notes.txt", "broken.jpg", "broken.mp4", "film.mkv"] {
            let path = dir.join(name);
            fs::write(&path, b"text").unwrap();
            let sent = prepare(&Source::File(path.clone()), &dir).unwrap();
            assert!(sent.plain && sent.original == path && sent.size == 4, "{name}");
            assert_eq!(sent.name(), name);
        }
        // Ogg with Opus inside may be a voice message.
        let opus = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/demo/voice.ogg"));
        let sent = prepare(&Source::File(opus.clone()), &dir).unwrap();
        assert!(sent.plain && sent.voice);
        // It is seven seconds of silence.
        assert_eq!(listen(&opus).unwrap(), (7, vec![0; 100]));
        let mut peaks = vec![1000u16; 20_000];
        peaks[10_000..].fill(4000);
        peaks[0] = 32_000;
        let shape = shape(&peaks);
        assert_eq!((shape.len(), shape[0], shape[1], shape[99]), (100, 31, 6, 24));
        assert!(prepare(&Source::File(dir.join("missing.txt")), &dir).is_err());
        assert!(prepare(&Source::File(dir.clone()), &dir).is_err());
        fs::write(dir.join("empty.txt"), b"").unwrap();
        assert!(prepare(&Source::File(dir.join("empty.txt")), &dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
