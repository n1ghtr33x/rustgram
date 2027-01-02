//! The photo of the user, of a group or a channel, or for another person:
//! where it comes from (a file, the camera, the clipboard or an emoji) and
//! setting it. userpic_button.cpp, showPhotoMenu of edit_contact_box.cpp and
//! api_peer_photo.cpp of Telegram Desktop.

use crate::{
    app::{native, tray},
    calls::{
        call_sound::Running,
        call_video::{Picture, show},
        call_view::whole,
    },
    kit::{
        backdrop,
        boxes::Dialog,
        lang::{t, tf},
        theme::c,
    },
    media::{
        attach::{self, Source, outgoing},
        video,
    },
    settings::{
        account::{Step, explain},
        window::{Page, Private},
    },
    stickers::face_maker::Maker,
    telegram::model::StickerItem,
    ui::{Rustgram, menu_item, popup},
};
use anyhow::{Result, ensure};
use gpui::{
    AnyElement, ClipboardEntry, ClipboardItem, Context, Div, PathPromptOptions, Pixels, Point, RenderImage, Window, div,
    prelude::*, px,
};
use image::{RgbImage, imageops};
use std::{
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tdlib_rs::{
    enums::{self, InputChatPhoto, InputFile},
    functions, types,
};

/// kProfilePhotoSize
pub const SIDE: u32 = 640;
/// The file with the picture of the made-up chats
const MADE_UP: i32 = 1;

/// Whose photo it is, and what becomes of it
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Whose {
    /// A group, a channel or another person; zero for the user
    pub chat: i64,
    /// It is a group or a channel.
    pub group: bool,
    /// The person is only asked to take it.
    pub suggest: bool,
    /// It is for those from whom the own photo is hidden.
    pub public: bool,
    /// The group or channel is being made, and gets it later.
    pub making: bool,
}

impl Whose {
    pub fn of(chat: i64) -> Self {
        Self { chat, ..Self::default() }
    }

    pub fn group(chat: i64) -> Self {
        Self { group: true, ..Self::of(chat) }
    }
}

/// A photo that is ready to be set
#[derive(Clone, Debug, PartialEq)]
pub struct Photo {
    /// The picture, also of a film and of a sticker
    pub path: PathBuf,
    pub film: Option<PathBuf>,
    /// What Telegram draws it from, as it plays there
    pub sticker: Option<Box<types::ChatPhotoSticker>>,
}

impl Photo {
    pub fn of(path: PathBuf) -> Self {
        Self { path, film: None, sticker: None }
    }

    pub fn input(self) -> InputChatPhoto {
        let file = |path: PathBuf| InputFile::Local(types::InputFileLocal { path: path.to_string_lossy().into_owned() });
        match (self.sticker, self.film) {
            (Some(sticker), _) => InputChatPhoto::Sticker(types::InputChatPhotoSticker { sticker: *sticker }),
            (None, Some(film)) => InputChatPhoto::Animation(types::InputChatPhotoAnimation {
                animation: file(film),
                main_frame_timestamp: 0.,
            }),
            (None, None) => InputChatPhoto::Static(types::InputChatPhotoStatic { photo: file(self.path) }),
        }
    }
}

/// What the window keeps about photos that are chosen
#[derive(Default)]
pub struct Faces {
    menu: Option<(Whose, Point<Pixels>)>,
    /// The picture that was in the clipboard when the menu opened
    copied: Option<Source>,
    /// There is no camera: known after the first look for one
    blind: bool,
    /// For whom the camera looks, and what it sees. How many times it did
    shot: Option<Shot>,
    shots: u32,
    /// What Telegram offers for people and for groups
    pub(crate) offered: [Option<Vec<StickerItem>>; 2],
    pub(crate) maker: Option<Maker>,
}

struct Shot {
    whose: Whose,
    picture: Option<Picture>,
    shown: Option<Arc<RenderImage>>,
}

impl Faces {
    /// Closes the menu. False if it was not open.
    pub fn shut(&mut self) -> bool {
        self.copied = None;
        self.menu.take().is_some()
    }
}

/// The picture of the clipboard: nothing else of it is looked at.
fn copied(item: ClipboardItem) -> Option<Source> {
    item.into_entries().find_map(|entry| match entry {
        ClipboardEntry::Image(image) => Some(Source::Bytes(image.bytes)),
        ClipboardEntry::String(_) | ClipboardEntry::ExternalPaths(_) => None,
    })
}

/// PrepareProfilePhoto: upright, not smaller than a photo of a profile is, and
/// not larger than is needed to cut a part out of it.
fn prepare(source: &Source) -> Result<PathBuf> {
    let bytes = match source {
        Source::File(path) => backdrop::file_bytes(path)?,
        Source::Bytes(bytes) => bytes.clone(),
    };
    let scaled = |w: u32, h: u32, short: u32| {
        let scale = short as f32 / w.min(h).max(1) as f32;
        ((w as f32 * scale).ceil() as u32, (h as f32 * scale).ceil() as u32)
    };
    let picture = attach::upright(bytes, |w, h| if w.min(h) > SIDE * 3 { scaled(w, h, SIDE * 3) } else { (w, h) })?;
    let (w, h) = picture.dimensions();
    ensure!(w.max(h) <= w.min(h) * 10, "ten times as long as it is wide");
    let picture = if w.min(h) < SIDE {
        let (w, h) = scaled(w, h, SIDE);
        imageops::resize(&picture, w, h, imageops::FilterType::Triangle)
    } else {
        picture
    };
    attach::store(&picture, &outgoing())
}

/// Sends the photo to Telegram. Returns what is told about it.
pub async fn set(photo: Photo, whose: Whose, client: i32) -> Result<&'static str, types::Error> {
    let (photo, Whose { chat, group, suggest, public, .. }) = (photo.input(), whose);
    if chat != 0 && !group {
        if suggest {
            functions::suggest_user_profile_photo(chat, photo, client).await?;
            return Ok(t("own_the_photo_is_suggested"));
        }
        // A bot of the user gets it for everybody.
        let enums::User::User(user) = functions::get_user(chat, client).await?;
        if matches!(user.r#type, enums::UserType::Bot(bot) if bot.can_be_edited) {
            functions::set_bot_profile_photo(chat, Some(photo), client).await?;
            return Ok(t("own_the_photo_is_changed"));
        }
        functions::set_user_personal_profile_photo(chat, Some(photo), client).await?;
        return Ok(t("own_you_see_this_photo"));
    }
    if chat != 0 {
        functions::set_chat_photo(chat, Some(photo), client).await?;
        return Ok(t("own_the_photo_is_changed"));
    }
    functions::set_profile_photo(photo, public, client).await?;
    Ok(done(whose))
}

/// What is told once the own photo is set
pub fn done(whose: Whose) -> &'static str {
    match whose {
        Whose { suggest: true, .. } => t("own_the_photo_is_suggested"),
        Whose { public: true, .. } => t("own_public_photo_set"),
        Whose { group: true, .. } => t("own_the_photo_is_changed"),
        Whose { chat: 0, .. } => t("own_the_profile_photo_is"),
        _ => t("own_you_see_this_photo"),
    }
}

impl Rustgram {
    /// Opens the menu of where a photo comes from: choosePhotoLocally.
    pub fn face_ask(&mut self, whose: Whose, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.faces.copied = match self.client() {
            Some(_) => cx.read_from_clipboard().and_then(copied),
            // The made-up chats leave the clipboard of the user alone.
            None => self.files.get(&MADE_UP).cloned().map(Source::File),
        };
        self.faces.menu = Some((whose, at));
        self.face_offers(whose.group || whose.making, cx);
        if self.client().is_some() {
            let cameras = cx.background_spawn(async { crate::media::record::cameras() });
            cx.spawn(async move |this, cx| {
                let blind = cameras.await.is_empty();
                let _ = this.update(cx, |this, cx| {
                    this.faces.blind = blind;
                    cx.notify();
                });
            })
            .detach();
        }
        cx.notify();
    }

    pub fn face_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (whose, at) = self.faces.menu?;
        let entry = |id: &'static str, icon: &'static str, words: &'static str| menu_item(id, icon, t(words), scale);
        // Nobody else can be taken with the camera, and a call may have it.
        let camera = (whose.chat == 0 || whose.group) && !self.faces.blind && !self.in_call();
        // Nothing can be asked of Telegram before there is an account.
        let emoji = self.login.is_none();
        let films = if whose.making { "lng_attach_photo" } else { "lng_attach_photo_or_video" };
        let mut items = vec![entry("face-file", "menu_image", films).on_click(cx.listener(move |this, _, window, cx| {
            this.faces.shut();
            this.face_pick(whose, window, cx)
        }))];
        if camera {
            items.push(entry("face-camera", "menu_photo_set", "lng_attach_camera").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.faces.shut();
                    this.face_camera(whose, window, cx)
                },
            )));
        }
        if self.faces.copied.is_some() {
            items.push(entry("face-copied", "menu_image", "lng_profile_photo_from_clipboard").on_click(cx.listener(
                move |this, _, window, cx| {
                    let copied = this.faces.copied.take();
                    this.faces.shut();
                    if let Some(source) = copied {
                        this.face_edit(source, whose, window, cx);
                    }
                },
            )));
        }
        if emoji {
            items.push(entry("face-emoji", "menu_emoji", "lng_attach_profile_emoji").on_click(cx.listener(
                move |this, _, window, cx| {
                    this.faces.shut();
                    this.face_make(whose, window, cx)
                },
            )));
        }
        if whose == Whose::default() && emoji {
            items.push(entry("face-public", "menu_profile", "lng_edit_privacy_profile_photo_public_set").on_click(
                cx.listener(move |this, _, window, cx| {
                    this.faces.shut();
                    this.face_public(window, cx)
                }),
            ));
        }
        Some(popup(at, items, cx.listener(|this, _, _, cx| {
            this.faces.shut();
            cx.notify();
        })))
    }

    /// The page of the settings about who sees the photo has the public one.
    fn face_public(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_boxes(window, cx);
        self.open_settings(window, cx);
        self.turn_to(Page::Rule(Private::Photo), window, cx);
    }

    /// Asks for a file. The window of Windows is not for the made-up chats.
    pub fn face_pick(&mut self, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        if self.client().is_none() && self.login.is_none() {
            let Some(path) = self.files.get(&MADE_UP).cloned() else { return };
            return self.use_picture(path, whose, window, cx);
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("lng_story_choose_media").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| this.use_picture(path, whose, window, cx));
            }
        })
        .detach();
    }

    /// A film has a box where a part of it is chosen, a picture has the editor.
    pub fn use_picture(&mut self, path: PathBuf, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        if !whose.making && self.login.is_none() && video::is_video(&path) {
            return self.use_film(path, whose, window, cx);
        }
        self.face_edit(Source::File(path), whose, window, cx)
    }

    /// Opens the editor, where the photo is turned, cut and drawn on. Its
    /// button sets the photo.
    pub fn face_edit(&mut self, source: Source, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        let work = cx.background_executor().spawn(async move { prepare(&source) });
        cx.spawn_in(window, async move |this, cx| {
            let ready = work.await;
            let _ = this.update_in(cx, |this, window, cx| match ready {
                Ok(path) => {
                    let about = this.face_about(whose);
                    let chat = this.chat(whose.chat);
                    let square = whose.group && chat.is_some_and(|chat| chat.forum);
                    this.editor_open_face(path, (whose, about, square), window, cx)
                }
                Err(error) => {
                    eprintln!("profile photo: {error:#}");
                    this.notify_user(t("lng_bad_photo").into(), cx);
                }
            });
        })
        .detach();
    }

    /// What a photo for another person means. One's own bot gets it for everybody.
    pub fn face_about(&self, whose: Whose) -> String {
        let person = self.people.get(&whose.chat).filter(|_| !whose.group);
        let Some(person) = person.filter(|person| whose.suggest || !person.bot) else { return String::new() };
        let name = if person.first.is_empty() { &person.name } else { &person.first };
        let words = if whose.suggest { "lng_profile_suggest_sure" } else { "lng_profile_set_personal_sure" };
        tf(words, &[("user", name)])
    }

    /// The button with which a photo is set
    pub fn face_button(whose: Whose) -> &'static str {
        t(if whose.suggest { "lng_profile_suggest_button" } else { "lng_profile_set_photo_button" })
    }

    /// The user has pressed the button: the photo goes where it is for.
    pub fn face_ready(&mut self, photo: Photo, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        if whose.making {
            return self.making_pictured(photo, cx);
        }
        // A new account gets it once there is one.
        if self.entry_keeps(photo.path.clone(), cx) {
            return;
        }
        let Some(client) = self.client() else {
            self.face_pretend(photo, whose);
            return self.notify_user(done(whose).into(), cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let done = set(photo, whose, client).await;
            let _ = this.update_in(cx, |this, window, cx| match done {
                Ok(words) => {
                    if whose.public {
                        this.load_guests(cx);
                    }
                    this.notify_user(words.into(), cx);
                    // The message with the photo is there: processChosenPhoto.
                    if whose.suggest {
                        this.close_boxes(window, cx);
                        this.open_peer(whose.chat, window, cx);
                    }
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(explain(&error.message), cx);
                }
            });
        })
        .detach();
    }

    /// The made-up account and its chats have the photo at once.
    pub fn face_pretend(&mut self, photo: Photo, whose: Whose) {
        const PICTURE: i32 = -77;
        if whose.suggest {
            return;
        }
        if whose.public {
            std::rc::Rc::make_mut(&mut self.files).insert(PICTURE - 1, photo.path);
            if let Some(settings) = &mut self.settings {
                settings.public_photo = Some(Some((1, PICTURE - 1)));
            }
            return;
        }
        if let Some(chat) = self.chat_mut(whose.chat) {
            chat.photo = Some(photo.path);
            return;
        }
        let me = self.me;
        if let Some(person) = self.people.get_mut(&me).filter(|_| whose.chat == 0) {
            person.photo = PICTURE;
            std::rc::Rc::make_mut(&mut self.files).insert(PICTURE, photo.path);
        }
    }

    // The camera

    /// CameraBox. The camera is on while the box is open and somebody can see
    /// it, as in the settings of calls.
    fn face_camera(&mut self, whose: Whose, window: &mut Window, cx: &mut Context<Self>) {
        self.face_unseen(cx);
        self.faces.shot = Some(Shot { whose, picture: None, shown: None });
        self.faces.shots += 1;
        let number = self.faces.shots;
        self.ask(Dialog::FaceCamera, window, cx);
        let (demo, camera) = (self.client().is_none(), self.camera());
        cx.spawn_in(window, async move |this, cx| {
            let failed = Arc::new(AtomicBool::new(false));
            let mut film = None::<(tokio::sync::mpsc::Receiver<Picture>, Running)>;
            for step in 0.. {
                let wanted = this.update_in(cx, |this, window, cx| {
                    let shown = matches!(this.dialog, Some(Dialog::FaceCamera)) && this.faces.shots == number;
                    // Nobody looks at it from another account, from behind the
                    // passcode, from the tray or from the taskbar, and a call
                    // needs it more, in whatever window it is.
                    let calls = this.in_call() || this.room_others(cx).iter().any(|view| view.read(cx).in_call());
                    if shown && (!this.is_in_front() || !tray::is_visible(window) || native::is_minimized(window) || calls) {
                        this.drop_boxes();
                        return false;
                    }
                    if shown && failed.load(Ordering::Relaxed) {
                        this.close_dialog(window, cx);
                        this.notify_user(t("lng_call_error_no_camera").into(), cx);
                        return false;
                    }
                    shown
                });
                if !wanted.unwrap_or(false) {
                    break;
                }
                let mut picture = demo.then(|| Picture::sample((640, 360), step));
                if !demo && film.is_none() {
                    let (sender, pictures) = tokio::sync::mpsc::channel(2);
                    let failed = failed.clone();
                    film = Some((pictures, show(&camera, sender, move || failed.store(true, Ordering::Relaxed))));
                }
                while let Some(next) = film.as_mut().and_then(|(pictures, _)| pictures.try_recv().ok()) {
                    picture = Some(next);
                }
                if let Some(picture) = picture {
                    let small = if picture.width > 640 { picture.half() } else { picture.clone() };
                    let image = cx.background_spawn(async move { small.image(true) }).await;
                    let _ = this.update(cx, |this, cx| {
                        let Some(shot) = &mut this.faces.shot else { return };
                        shot.picture = Some(picture);
                        if let Some(old) = shot.shown.replace(image) {
                            cx.drop_image(old, None);
                        }
                        cx.notify();
                    });
                }
                cx.background_executor().timer(Duration::from_millis(40)).await;
            }
            drop(film);
            // The box fades away with the last picture.
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = this.update(cx, |this, cx| {
                if this.faces.shots == number {
                    this.face_unseen(cx);
                }
            });
        })
        .detach();
    }

    fn face_unseen(&mut self, cx: &mut Context<Self>) {
        if let Some(old) = self.faces.shot.take().and_then(|shot| shot.shown) {
            cx.drop_image(old, None);
        }
    }

    /// What the camera sees now goes into the editor, as in a mirror.
    pub fn face_snap(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((whose, picture)) = self.faces.shot.as_mut().and_then(|shot| Some((shot.whose, shot.picture.take()?))) else {
            return;
        };
        self.close_dialog(window, cx);
        let work = cx.background_executor().spawn(async move {
            let bgra = picture.bgra(true);
            let rgb = RgbImage::from_fn(bgra.width(), bgra.height(), |x, y| {
                let [b, g, r, _] = bgra.get_pixel(x, y).0;
                image::Rgb([r, g, b])
            });
            attach::store(&rgb, &outgoing())
        });
        cx.spawn_in(window, async move |this, cx| {
            let stored = work.await;
            let _ = this.update_in(cx, |this, window, cx| match stored {
                Ok(path) => this.face_edit(Source::File(path), whose, window, cx),
                Err(error) => {
                    eprintln!("camera: {error:#}");
                    this.notify_user(t("own_could_not_crop_the").into(), cx);
                }
            });
        })
        .detach();
    }

    pub fn face_camera_box(&self) -> (&'static str, Div, &'static str, &'static str) {
        const WIDE: f32 = 316.;
        let shot = self.faces.shot.as_ref();
        let shown = shot.and_then(|shot| shot.shown.clone());
        let high = shown.as_ref().map_or(WIDE * 0.75, |image| {
            let size = image.size(0);
            WIDE * size.height.0 as f32 / size.width.0.max(1) as f32
        });
        let body = div()
            .w(px(WIDE))
            .h(px(high.min(WIDE)))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(gpui::black())
            .children(shown.map(|image| whole(image).rounded(px(8.))));
        let button = if shot.is_some_and(|shot| shot.picture.is_some()) { t("lng_continue") } else { "" };
        (t("lng_profile_camera_title"), body, button, "lightButtonFg")
    }

    /// What can be done with the photo of a contact: the rows of EditContactBox.
    pub fn face_box(&self, user: i64, cx: &mut Context<Self>) -> Div {
        let person = self.people.get(&user);
        let name = person.map_or("", |person| if person.first.is_empty() { &person.name } else { &person.first });
        let line = |id: &'static str, words: String| {
            crate::settings::window::row(id, words, String::new()).text_color(c("lightButtonFg"))
        };
        let ask = |id, words: &'static str, suggest| {
            line(id, tf(words, &[("user", name)])).on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                this.face_ask(Whose { suggest, ..Whose::of(user) }, event.position(), cx)
            }))
        };
        div()
            .mx(px(-22.))
            .child(ask("face-offer", "lng_suggest_photo_for", true))
            .child(ask("face-own", "lng_set_photo_for_user", false))
            .child(line("face-reset", t("lng_profile_photo_reset").into()).on_click(cx.listener(move |this, _, window, cx| {
                this.ask_form(Step::DropFace { user }, window, cx)
            })))
            .child(div().px(px(22.)).pt(px(8.)).text_color(c("windowSubTextFg")).child(t("own_only_you_see_your")))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{Image, ImageFormat};

    fn png(w: u32, h: u32) -> Vec<u8> {
        let mut bytes = std::io::Cursor::new(Vec::new());
        RgbImage::from_pixel(w, h, image::Rgb([9, 99, 199])).write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    }

    #[test]
    fn a_copied_picture_becomes_a_photo() {
        let picture = |bytes| ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, bytes));
        // Words and the names of files are left alone.
        assert!(copied(ClipboardItem::new_string("a".into())).is_none());
        let source = copied(picture(png(100, 50))).unwrap();
        // What is smaller than a photo of a profile becomes as large.
        let path = prepare(&source).unwrap();
        assert_eq!(image::open(&path).unwrap().into_rgb8().dimensions(), (SIDE * 2, SIDE));
        std::fs::remove_file(path).unwrap();
        for bad in [png(1100, 100), b"no picture".to_vec()] {
            assert!(prepare(&copied(picture(bad)).unwrap()).is_err());
        }
    }

    #[test]
    fn a_photo_says_what_it_is_made_of() {
        let plain = Photo::of("a.jpg".into());
        assert!(matches!(plain.clone().input(), InputChatPhoto::Static(_)));
        let film = Photo { film: Some("a.mp4".into()), ..plain.clone() };
        let InputChatPhoto::Animation(types::InputChatPhotoAnimation { animation: InputFile::Local(file), .. }) = film.input()
        else {
            panic!()
        };
        assert_eq!(file.path, "a.mp4");
        let sticker = types::ChatPhotoSticker {
            r#type: tdlib_rs::enums::ChatPhotoStickerType::CustomEmoji(types::ChatPhotoStickerTypeCustomEmoji { custom_emoji_id: 7 }),
            background_fill: tdlib_rs::enums::BackgroundFill::Solid(types::BackgroundFillSolid { color: 0 }),
        };
        let sticker = Photo { sticker: Some(Box::new(sticker)), ..plain };
        assert!(matches!(sticker.input(), InputChatPhoto::Sticker(_)));
    }

    #[test]
    fn what_is_told_fits_to_whose_it_is() {
        let own = Whose::default();
        let all = [own, Whose { public: true, ..own }, Whose::of(5), Whose { suggest: true, ..Whose::of(5) }, Whose::group(-5)];
        let words = all.map(done);
        assert!((0..words.len()).all(|at| !words[..at].contains(&words[at])), "{words:?}");
    }
}
