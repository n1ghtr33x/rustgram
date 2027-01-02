//! Sending photos, videos and files: picking, preparing and the box with a caption.

use crate::kit::lang::say;
use crate::{
    editor::{Edits, Scene, can_edit, opens},
    kit::backdrop,
    kit::field::field,
    kit::icons::icon,
    kit::lang::{t, tf},
    messages::attaching,
    telegram::model::{self, ChatKind, fit},
    kit::theme::c,
    ui::{PLAY, Rustgram, length_plate, play_circle},
    media::{recode::Cut, video, voice},
};
use anyhow::{Result, ensure};
use gpui::{
    ClipboardEntry, Context, Div, DragMoveEvent, Focusable, FontWeight, MouseButton, MouseDownEvent, ObjectFit,
    PathPromptOptions, Render, Stateful, Window, div, img, prelude::*, px,
};
use image::{DynamicImage, ImageDecoder, ImageReader, Rgb, RgbImage, codecs::jpeg::JpegEncoder};
use std::{
    cell::Cell,
    fs,
    io::{Cursor, Read},
    path::{Path, PathBuf},
    rc::Rc,
    sync::{
        Arc,
        atomic::{AtomicU32, AtomicU64, Ordering},
    },
    time::{Duration, SystemTime},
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
    /// What it is known by in the box, where one file may lie twice. What the
    /// editor makes of it has the same.
    pub number: u64,
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    /// Present for videos.
    pub film: Option<Film>,
    /// The first frame of a video, if it could be decoded.
    pub still: Option<Still>,
    /// The picture that a video is shown by instead of it
    pub cover: Option<PathBuf>,
    /// The file as it was picked, for sending without compression.
    pub original: PathBuf,
    pub size: i64,
    /// Can only be sent as a file.
    pub plain: bool,
    /// Ogg with Opus inside, which may go as a voice message
    pub voice: bool,
    /// It goes as one: how long it is, and its shape
    pub spoken: Option<(i32, Vec<u8>)>,
    /// What the editor did to it, to which file, and the steps back from there
    pub edits: Option<Arc<(PathBuf, Edits, Scene)>>,
    /// The same for a film
    pub cut: Option<Arc<(PathBuf, Cut)>>,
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
    pub fn plain(path: PathBuf) -> Self {
        static MADE: AtomicU64 = AtomicU64::new(1);
        Self {
            number: MADE.fetch_add(1, Ordering::Relaxed),
            original: path.clone(),
            path,
            width: 0,
            height: 0,
            film: None,
            still: None,
            cover: None,
            size: 0,
            plain: true,
            voice: false,
            spoken: None,
            edits: None,
            cut: None,
        }
    }

    /// A film without any sound goes as a GIF, and never in an album.
    pub fn gif(&self) -> bool {
        self.cut.as_ref().is_some_and(|cut| cut.1.gif)
    }

    pub fn name(&self) -> String {
        self.original.file_name().map_or_else(String::new, |name| name.to_string_lossy().into_owned())
    }

    /// The file with its picture. A GIF goes without the cover of its film.
    pub fn shown(&self) -> Option<&PathBuf> {
        match self.film {
            Some(_) => self.cover.as_ref().filter(|_| !self.gif()).or(self.still.as_ref().map(|still| &still.path)),
            None => Some(&self.path),
        }
    }
}

pub enum Source {
    File(PathBuf),
    Bytes(Vec<u8>),
}

/// A file of the box while the mouse carries it to another place there.
#[derive(Clone)]
struct DragFile {
    /// Its place, which changes on the way
    at: Rc<Cell<usize>>,
    shown: Option<PathBuf>,
    name: String,
}

impl Render for DragFile {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let plate = div().opacity(0.8).rounded(px(6.)).bg(c("boxBg")).shadow(crate::kit::shadow::layer());
        match &self.shown {
            Some(shown) => {
                plate.size(px(100.)).child(img(shown.clone()).size_full().rounded(px(6.)).object_fit(ObjectFit::Cover))
            }
            None => plate.px(px(12.)).py(px(8.)).text_color(c("windowFg")).child(self.name.clone()),
        }
    }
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
        backdrop::file_bytes(&path).and_then(|bytes| prepare_photo(bytes, dir))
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

/// A picture as it is to be seen. How large it is, is looked at before anything
/// of it is unpacked: a small file may hold more than there is memory.
pub fn unpacked(bytes: Vec<u8>) -> Result<DynamicImage> {
    backdrop::fits(&bytes)?;
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let orientation = decoder.orientation()?;
    let mut image = DynamicImage::from_decoder(decoder)?;
    image.apply_orientation(orientation);
    Ok(image)
}

/// Turns the picture upright, puts it on white, because JPEG has no
/// transparency, and shrinks it to the size that `fit` tells.
pub fn upright(bytes: Vec<u8>, fit: impl Fn(u32, u32) -> (u32, u32)) -> Result<RgbImage> {
    let mut image = unpacked(bytes)?;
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
pub fn prepare_picture(mut picture: RgbImage, dir: &Path) -> Result<Attachment> {
    // JPEG has no longer sides.
    let most = u16::MAX as u32;
    if picture.width().max(picture.height()) > most {
        picture = DynamicImage::ImageRgb8(picture).thumbnail(most, most).to_rgb8();
    }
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
        self.pick_files(None, window, cx)
    }

    /// The same, where it is known whether photos go as files.
    /// ponytail: the dialog of GPUI has no filter for photos and videos.
    pub fn pick_files(&mut self, files: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        // chooseAttach
        if self.story.is_none() && self.editing.as_ref().is_some_and(|message| !message.may_swap()) {
            return self.notify_user(t("lng_edit_caption_attach").into(), cx);
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some(t("own_choose_files").into()),
        });
        let place = self.attach_place();
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await {
                let sources = paths.into_iter().map(Source::File).collect();
                let _ = this.update_in(cx, |this, window, cx| {
                    if this.attach_place() != place {
                        return;
                    }
                    this.attach(sources, window, cx);
                    this.as_files = files.unwrap_or(this.as_files);
                });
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

    /// Takes a file out of the box, which is closed without the last one.
    fn attach_remove(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if self.photos.len() < 2 {
            return self.cancel_photos(window, cx);
        }
        self.photos.remove(index);
        cx.notify();
    }

    /// The photo of the message that is being edited goes into the box and
    /// into the editor there: EditCaptionBox::StartPhotoEdit.
    pub fn attach_edited(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(media) = self.editing.as_ref().and_then(|message| message.media.as_ref()) else { return };
        let (full, file) = (media.full, media.file);
        match self.files.get(&full).or(self.files.get(&file).filter(|_| full == 0)).cloned() {
            Some(path) => self.attach_to(vec![Source::File(path)], true, window, cx),
            // It opens with the next click, when it has come.
            None => self.want_files(&[full], cx),
        }
    }

    /// Where a file would go: the open chat, or the story that lies over it
    fn attach_place(&self) -> (Option<i64>, Option<(i64, i32)>) {
        (self.selected, self.story.as_ref().map(|watching| watching.now()))
    }

    /// Prepares pictures in the background and shows them in the box.
    /// For a chat that was just told to open, maybe in another window
    pub fn attach_there(&mut self, chat: i64, sources: Vec<Source>, window: &mut Window, cx: &mut Context<Self>) {
        let attach = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
            // A group with topics shows them, and one of them has to be opened.
            if this.selected == Some(chat) {
                this.attach(sources, window, cx);
            }
        };
        self.room_then(attach, window, cx);
    }

    pub fn attach(&mut self, sources: Vec<Source>, window: &mut Window, cx: &mut Context<Self>) {
        self.attach_to(sources, false, window, cx)
    }

    fn attach_to(&mut self, mut sources: Vec<Source>, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        // Nothing gets under the editor.
        let may = if self.story.is_some() { self.story_answers() } else { self.can_write() };
        if sources.is_empty() || !may || self.editor_focus(cx).is_some() {
            return;
        }
        // FileSizeLimitBox
        let most = crate::premium::limits::FILE[usize::from(self.has_premium())];
        let (all, big) = (sources.len(), |path: &PathBuf| fs::metadata(path).is_ok_and(|meta| meta.len() > most));
        sources.retain(|source| !matches!(source, Source::File(path) if big(path)));
        if sources.len() < all {
            self.premium_limit(crate::premium::limits::Kind::File, cx);
        }
        if sources.is_empty() {
            return;
        }
        let edited = self.editing.as_ref().filter(|_| self.story.is_none());
        let swap = edited.is_some_and(crate::telegram::model::Message::may_swap);
        if swap {
            // The new file takes the place of the old one, and the words stay.
            // So does the spoiler, until it is changed in the box.
            if self.photos.is_empty() {
                let text = self.composer.read(cx).written();
                self.caption.update(cx, |input, cx| input.put(&text, cx));
                let old = self.selected.zip(self.editing.as_ref()).and_then(|(chat, message)| self.message(chat, message.id));
                self.veil = old.and_then(|message| message.media.as_ref()).is_some_and(|media| media.veiled);
            }
            self.photos.clear();
            sources.truncate(1);
        }
        // The box belongs to the chat it was opened in, or to the story.
        let place = self.attach_place();
        let known: Vec<u64> = self.photos.iter().map(|photo| photo.number).collect();
        if let Some(watching) = &mut self.story {
            watching.busy = true;
        }
        let free = ALBUM.saturating_sub(self.photos.len());
        if sources.len() > free {
            sources.truncate(free);
            self.notify_user(say("own_you_can_send_no", &[("ALBUM", &ALBUM)]), cx);
        }
        let work = cx.background_executor().spawn(async move {
            sources.iter().map(|source| prepare(source, &outgoing())).collect::<Vec<_>>()
        });
        cx.spawn_in(window, async move |this, cx| {
            let results = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if let Some(watching) = &mut this.story {
                    watching.busy = false;
                }
                // Nor does it outlive the box that it was added to.
                let gone = !known.is_empty() && this.photos.iter().all(|photo| !known.contains(&photo.number));
                if gone || this.attach_place() != place {
                    return;
                }
                for result in results {
                    match result {
                        Ok(photo) if this.photos.len() < ALBUM => this.photos.push(photo),
                        Ok(_) => {}
                        Err(error) => {
                            eprintln!("attachment: {error:#}");
                            let text = t("own_this_could_not_be");
                            this.notify_user(text.into(), cx);
                        }
                    }
                }
                if !this.photos.is_empty() && this.editor_focus(cx).is_none() {
                    window.focus(&this.caption.focus_handle(cx), cx);
                }
                if edit {
                    this.editor_open(0, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Whether films of the box may have covers: one person gets none (canEditCover).
    pub fn attach_covers(&self) -> bool {
        let chat = self.selected.and_then(|id| self.chat(id)).filter(|_| self.story.is_none());
        chat.is_some_and(|chat| chat.kind != ChatKind::Private || chat.bot || chat.id == self.me)
    }

    /// Asks for the picture that a film of the box is to be shown by (editCover).
    pub fn attach_cover(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(photo) = self.photos.get(index) else { return };
        let (film, fit) = (photo.number, (SIDE as f32 / photo.width.max(photo.height).max(1) as f32).min(1.));
        let (width, height) = ((photo.width as f32 * fit) as u32, (photo.height as f32 * fit) as u32);
        // Without an account it is one of the made-up pictures.
        let made_up = self.files.get(&1).filter(|_| self.client().is_none()).cloned();
        let picked = made_up.is_none().then(|| {
            let prompt = Some(t("lng_choose_cover").into());
            cx.prompt_for_paths(PathPromptOptions { files: true, directories: false, multiple: false, prompt })
        });
        cx.spawn(async move |this, cx| {
            let path = match picked {
                Some(picked) => picked.await.ok().and_then(Result::ok).flatten().and_then(|paths| paths.into_iter().next()),
                None => made_up,
            };
            let Some(path) = path else { return };
            // ponytail: the middle of the picture in the shape of the film, in
            // Telegram the editor opens for choosing that part.
            let work = cx.background_executor().spawn(async move {
                let whole = DynamicImage::ImageRgb8(upright(backdrop::file_bytes(&path)?, |w, h| (w, h))?);
                let part = whole.resize_to_fill(width.max(1), height.max(1), image::imageops::FilterType::Triangle);
                store(&part.to_rgb8(), &outgoing())
            });
            let ready = work.await;
            let _ = this.update(cx, |this, cx| {
                match ready {
                    Ok(cover) => {
                        this.photos.iter_mut().filter(|photo| photo.number == film).for_each(|photo| photo.cover = Some(cover.clone()))
                    }
                    Err(_) => this.notify_user(t("lng_choose_cover_bad").into(), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// sendAsVoice: a file of the box goes as a voice message, or as a file again.
    pub fn mark_voice(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(photo) = self.photos.get_mut(index) else { return };
        cx.notify();
        if photo.spoken.take().is_some() {
            return;
        }
        let (number, file) = (photo.number, photo.original.clone());
        let heard = cx.background_executor().spawn(async move { listen(&file) });
        let known = self.selected.and_then(|id| self.chat(id)).map(|chat| (chat.id, chat.peer, chat.kind));
        let (client, me) = (self.client(), self.me);
        cx.spawn(async move |this, cx| {
            if let Some((client, (chat, peer, kind))) = client.zip(known) {
                let private = kind == ChatKind::Private;
                let to = if private { peer } else { chat };
                if !attaching::allowed(to, me, private, client).await.can_send_voice_notes {
                    let _ = this.update(cx, |this, cx| {
                        let name = this.chat_name(peer);
                        let text = match private {
                            true => tf("lng_restricted_send_voice_messages", &[("user", &name)]),
                            false => t("lng_restricted_send_voice_messages_all").into(),
                        };
                        this.notify_user(text, cx);
                    });
                    return;
                }
            }
            let heard = heard.await;
            let _ = this.update(cx, |this, cx| {
                match heard {
                    Ok(heard) => {
                        if let Some(photo) = this.photos.iter_mut().find(|photo| photo.number == number) {
                            photo.spoken = Some(heard);
                        }
                    }
                    Err(error) => {
                        eprintln!("voice: {error:#}");
                        this.notify_user(t("own_voice_failed").into(), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn cancel_photos(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.photos.clear();
        self.editor_forget();
        (self.as_files, self.veil) = (false, false);
        self.stars.price = 0;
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
            _ if swap => t("own_replace_the_file").to_string(),
            (1, _) if !files.is_empty() => t("own_send_the_file").to_string(),
            (n, _) if !files.is_empty() => say("own_send_files_2", &[("n", &n)]),
            (1, 0) => t("lng_send_image").to_string(),
            (1, _) => t("lng_send_video").to_string(),
            (n, 0) => say("own_send_photos_2", &[("n", &n)]),
            (n, films) if n == films => say("own_send_videos_2", &[("n", &n)]),
            (n, _) => say("own_send_photos_and_videos", &[("n", &n)]),
        };
        // sendBoxAlbumGroupDeleteButtonIconFile
        let bin = |index: usize, color| {
            div()
                .id(("attachment-off", index))
                .flex_none()
                .size(px(26.))
                .rounded(px(13.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(icon("history_send_media_delete", color, scale))
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.attach_remove(index, window, cx)
                }))
        };
        // AlbumPreview::startDrag: the others make room on the way.
        let movable = |el: Stateful<Div>, index: usize, photo: &Attachment| {
            if count < 2 {
                return el;
            }
            let shown = photo.shown().filter(|_| !photo.plain && !self.as_files).cloned();
            let file = DragFile { at: Rc::new(Cell::new(index)), shown, name: photo.name() };
            el.on_drag(file, |file, _, _, cx| cx.new(|_| file.clone())).on_drag_move(cx.listener(
                move |this, event: &DragMoveEvent<DragFile>, _, cx| {
                    let at = &event.drag(cx).at;
                    let (from, count) = (at.get(), this.photos.len());
                    if event.bounds.contains(&event.event.position) && from != index && from.max(index) < count {
                        let photo = this.photos.remove(from);
                        this.photos.insert(index, photo);
                        at.set(index);
                        cx.notify();
                    }
                },
            ))
        };
        let preview = |photo: &Attachment, w: f32, h: f32| {
            let index = self.photos.iter().position(|other| std::ptr::eq(other, photo)).unwrap_or(0);
            movable(div().id(("attachment", index)), index, photo)
                // It opens in the editor: canEditPhoto and canEditVideo.
                .when(opens(photo), |el| {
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
                        .child(length_plate(match photo.gif() {
                            true => "GIF".into(),
                            false => model::duration(film.seconds as i32),
                        }))
                })
                // sendBoxAlbumGroupSkip
                .when(!swap, |el| {
                    let bin = bin(index, c("msgDateImgFg")).bg(c("msgDateImgBg"));
                    el.child(bin.absolute().top(px(5.)).right(px(5.)))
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
            movable(div().id(("attachment-row", index)), index, photo)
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
                                .child(match photo.spoken {
                                    Some(_) => t("lng_in_dlg_audio").into(),
                                    None => model::file_size(photo.size),
                                }),
                        ),
                )
                .when(!swap, |el| el.child(bin(index, c("menuIconFg"))))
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
            let files = tick("as-files", t("own_send_as_a_file"), self.as_files);
            let files = files.on_click(cx.listener(|this, _, _, cx| {
                this.as_files = !this.as_files;
                cx.notify();
            }));
            div().child(files).when(!self.as_files, |el| {
                el.child(tick("veil", t("own_hide_with_a_spoiler"), self.veil).on_click(cx.listener(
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
                    .relative()
                    .on_drag_move(cx.listener(|this, event, _, cx| this.files_held(true, event, cx)))
                    .child(self.dropping_room())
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
                        crate::kit::scroll::scrolled(
                            "attachments-scroll",
                            div()
                                .id("attachments")
                                .px(px(28.)) // boxPhotoPadding
                                .max_h(px(380.))
                                .overflow_y_scroll()
                                .child(previews)
                                .children(files.iter().map(|photo| file_row(photo))),
                            |bar| bar.solid().edges(),
                        ),
                    )
                    .children(choice)
                    .children(self.star_price_row(cx))
                    .child(
                        div()
                            .flex_none()
                            .mx(px(28.))
                            .child(field(&self.caption)),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(8.))
                            .p(px(12.))
                            // _addFile: openDialogToAddFileToAlbum
                            .when(!swap, |el| {
                                el.child(button("add-photos", t("lng_stickers_featured_add")).on_click(
                                    cx.listener(|this, _, window, cx| this.pick_photos(window, cx)),
                                ))
                                .child(div().flex_1())
                            })
                            .child(button("cancel-photos", t("lng_cancel")).on_click(
                                cx.listener(|this, _, window, cx| this.cancel_photos(window, cx)),
                            ))
                            .child(button("send-photos", if swap { t("own_replace") } else { t("lng_about_random_send") }).on_click(
                                cx.listener(|this, _, window, cx| this.send_photos(window, cx)),
                            ).on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                                this.open_send_menu(event.position, cx)
                            }))),
                    )
                    .child(self.dropping_layer(None, scale, cx)),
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
        // A picture of 60000 by 60000 points, of which there is only the beginning
        let numbers = [0u32, 0, 54, 40, 60_000, 60_000, 24 << 16 | 1, 0, 0, 0, 0, 0, 0];
        let huge: Vec<u8> = b"BM".iter().copied().chain(numbers.iter().flat_map(|number| number.to_le_bytes())).collect();
        let refused = prepare(&Source::Bytes(huge), &dir).err().unwrap().to_string();
        assert!(refused.contains("too large: 60000x60000"), "{refused}");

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
        // A side that JPEG cannot hold
        let long = prepare_picture(RgbImage::new(70_000, 40), &dir).unwrap();
        assert!(long.width == SIDE && image::image_dimensions(&long.original).unwrap().0 <= u16::MAX as u32);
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
