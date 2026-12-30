//! Publishing the user's own stories: fitting a photo or video to the tall
//! screen, and the box where the user decides who will see it.

use crate::{
    media::attach::outgoing,
    kit::boxes::{Dialog, checkbox},
    kit::input::TextInput,
    telegram::model,
    media::record::FilmWriter,
    stories::story::Stories,
    kit::theme::c,
    ui::{Rustgram, length_plate},
    media::video,
};
use anyhow::{Context as _, Result, ensure};
use gpui::{
    Context, Div, Entity, FontWeight, ObjectFit, PathPromptOptions, Window, div, img, prelude::*,
    px,
};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage, codecs::jpeg::JpegEncoder, imageops};
use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, SystemTime},
};
use tdlib_rs::{
    enums::{CanPostStoryResult, InputFile, InputStoryContent, StoryPrivacySettings},
    functions, types,
};

/// The sizes that Telegram asks for
const PHOTO: (u32, u32) = (1080, 1920);
const FILM: (u32, u32) = (720, 1280);
/// Telegram's limits for a video
const LONGEST: Duration = Duration::from_secs(60);
const LARGEST: u64 = 30_000_000;
/// Bits per second; a minute stays well below the limit.
const BITRATE: u32 = 3_000_000;
/// How long a story is shown, in seconds. Other times need Premium.
const DAY: i32 = 86400;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Who {
    Everyone,
    Contacts,
    Close,
}

/// Those that were left out stay left out.
pub fn audience(who: Who, old: Option<&StoryPrivacySettings>) -> StoryPrivacySettings {
    let except_user_ids = match old {
        Some(StoryPrivacySettings::Everyone(old)) => old.except_user_ids.clone(),
        Some(StoryPrivacySettings::Contacts(old)) => old.except_user_ids.clone(),
        _ => Vec::new(),
    };
    match who {
        Who::Everyone => {
            StoryPrivacySettings::Everyone(types::StoryPrivacySettingsEveryone { except_user_ids })
        }
        Who::Contacts => {
            StoryPrivacySettings::Contacts(types::StoryPrivacySettingsContacts { except_user_ids })
        }
        Who::Close => StoryPrivacySettings::CloseFriends,
    }
}

#[derive(Clone, Debug)]
struct Ready {
    path: PathBuf,
    still: PathBuf,
    /// Seconds of a video
    seconds: Option<f64>,
    cut: bool,
}

/// A story that has not been published yet.
#[derive(Clone)]
pub struct Post {
    ready: Ready,
    pub caption: Entity<TextInput>,
    who: Who,
    page: bool,
    protect: bool,
}

/// Puts a picture in the middle of a tall one. What is left around it shows the
/// same picture, blurred and darker.
fn tall(picture: &RgbImage, (w, h): (u32, u32)) -> RgbImage {
    let (pw, ph) = picture.dimensions();
    let scale = (w as f32 / pw as f32).min(h as f32 / ph as f32);
    let side = |n: u32, most: u32| ((n as f32 * scale).round() as u32).clamp(1, most);
    let (iw, ih) = (side(pw, w), side(ph, h));
    let inner = if (iw, ih) == (pw, ph) {
        picture.clone()
    } else if scale < 0.6 {
        imageops::thumbnail(picture, iw, ih)
    } else {
        imageops::resize(picture, iw, ih, imageops::FilterType::Triangle)
    };
    if (iw, ih) == (w, h) {
        return inner;
    }
    // Blurring a tiny copy is quick and looks the same.
    let (sw, sh) = (w / 20, h / 20);
    let cover = (sw as f32 / pw as f32).max(sh as f32 / ph as f32);
    let (cw, ch) = (
        ((pw as f32 * cover).ceil() as u32).max(sw),
        ((ph as f32 * cover).ceil() as u32).max(sh),
    );
    let small = imageops::thumbnail(picture, cw, ch);
    let small = imageops::crop_imm(&small, (cw - sw) / 2, (ch - sh) / 2, sw, sh).to_image();
    let mut small = imageops::fast_blur(&small, 3.);
    small.pixels_mut().for_each(|p| p.0 = p.0.map(|v| (v as u32 * 6 / 10) as u8));
    let mut back = imageops::resize(&small, w, h, imageops::FilterType::Triangle);
    imageops::replace(&mut back, &inner, ((w - iw) / 2) as i64, ((h - ih) / 2) as i64);
    back
}

fn save(picture: &RgbImage, path: &Path) -> Result<()> {
    let mut jpeg = Vec::new();
    JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(picture)?;
    Ok(fs::write(path, jpeg)?)
}

fn prepare(path: &Path, dir: &Path) -> Result<Ready> {
    fs::create_dir_all(dir)?;
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_millis();
    let still = dir.join(format!("story-{time}.jpg"));
    if !video::is_video(path) {
        let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        save(&tall(&image.to_rgb8(), PHOTO), &still)?;
        return Ok(Ready { path: still.clone(), still, seconds: None, cut: false });
    }
    let made = dir.join(format!("story-{time}.mp4"));
    // Telegram asks for H.265, but not every computer can write it.
    let (seconds, cut) = convert(path, &made, &still, true).or_else(|error| {
        eprintln!("story: no H.265: {error:#}");
        convert(path, &made, &still, false)
    })?;
    ensure!(fs::metadata(&made)?.len() <= LARGEST, "the video is too large");
    Ok(Ready { path: made, still, seconds: Some(seconds), cut })
}

/// Writes the video anew in the size of a story. Returns its length and whether
/// the end had to be left out.
fn convert(from: &Path, to: &Path, still: &Path, modern: bool) -> Result<(f64, bool)> {
    let mut film = video::Film::open(from)?;
    let sound = video::sound(from, LONGEST).unwrap_or_else(|error| {
        eprintln!("story: no sound: {error:#}");
        Vec::new()
    });
    // The writer wants something for its sound in any case.
    let sound = if sound.is_empty() {
        let length = film.length.clamp(Duration::from_millis(200), LONGEST);
        vec![0; (length.as_secs_f64() * FilmWriter::RATE as f64) as usize]
    } else {
        sound
    };
    let mut writer = FilmWriter::create(to, FILM, BITRATE, modern)?;
    let step = Duration::from_micros(1_000_000 / 30);
    let mut end = Duration::ZERO;
    let mut parts = sound.chunks(FilmWriter::RATE as usize / 10);
    let (mut next, mut any, mut cut) = (Duration::ZERO, false, false);
    while let Some((at, frame)) = film.next_frame()? {
        if at >= LONGEST {
            cut = true;
            break;
        }
        // At most 30 pictures a second
        if any && at + step / 2 < next {
            continue;
        }
        let frame = tall(&frame, FILM);
        if !any {
            save(&frame, still)?;
            any = true;
        }
        writer.picture(&frame, at)?;
        (next, end) = (at + step, at + step);
        while writer.heard() < at {
            let Some(part) = parts.next() else { break };
            writer.sound(part)?;
        }
    }
    ensure!(any, "the video has no pictures");
    parts.try_for_each(|part| if writer.heard() < end { writer.sound(part) } else { Ok(()) })?;
    writer.finish()?;
    video::index_first(to).context("the index of the video")?;
    Ok((end.as_secs_f64(), cut))
}

/// Why a story cannot be published now.
fn refusal(answer: &CanPostStoryResult) -> Option<&'static str> {
    Some(match answer {
        CanPostStoryResult::Ok(_) => return None,
        CanPostStoryResult::PremiumNeeded => "Telegram разрешает вам истории только с Premium",
        CanPostStoryResult::BoostNeeded => "Для историй не хватает голосов за этот чат",
        CanPostStoryResult::ActiveStoryLimitExceeded => "Уже опубликовано слишком много историй",
        CanPostStoryResult::WeeklyLimitExceeded(_) => "Лимит историй на неделю исчерпан",
        CanPostStoryResult::MonthlyLimitExceeded(_) => "Лимит историй на месяц исчерпан",
        CanPostStoryResult::LiveStoryIsActive(_) => "Сначала завершите прямой эфир",
    })
}

impl Rustgram {
    /// Asks for a photo or video for a new story.
    pub fn new_story(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        let (client, me) = (self.td.as_ref().map(|td| td.client), self.me);
        cx.spawn_in(window, async move |this, cx| {
            if let Some(client) = client {
                let answer = async {
                    functions::create_private_chat(me, false, client).await?;
                    functions::can_post_story(me, client).await
                };
                let problem = match answer.await {
                    Ok(answer) => refusal(&answer).map(String::from),
                    Err(error) => Some(format!("Не удалось начать: {}", error.message)),
                };
                if let Some(problem) = problem {
                    let _ = this.update(cx, |this, cx| this.notify_user(problem, cx));
                    return;
                }
            }
            let picked = this.update(cx, |_, cx| {
                cx.prompt_for_paths(PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some("Выбрать фото или видео".into()),
                })
            });
            let Ok(picked) = picked else { return };
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| this.prepare_story(path, String::new(), window, cx));
            }
        })
        .detach();
    }

    /// `said` is what the caption begins with: a mini app may have words for it.
    pub fn prepare_story(&mut self, path: PathBuf, said: String, window: &mut Window, cx: &mut Context<Self>) {
        self.notify_user("Готовлю историю...".into(), cx);
        let work = cx.background_executor().spawn(async move { prepare(&path, &outgoing()) });
        cx.spawn_in(window, async move |this, cx| {
            let ready = work.await;
            let _ = this.update_in(cx, |this, window, cx| match ready {
                Ok(ready) => {
                    if ready.cut {
                        this.notify_user("Видео длиннее минуты, взято начало".into(), cx);
                    }
                    let caption = this.box_field("Подпись", &said, window, cx);
                    let post =
                        Post { ready, caption, who: Who::Contacts, page: false, protect: false };
                    this.ask(Dialog::Story(post), window, cx);
                }
                Err(error) => {
                    eprintln!("story: {error:#}");
                    this.notify_user("Из этого файла не получится сделать историю".into(), cx);
                }
            });
        })
        .detach();
    }

    pub fn publish_story(&mut self, post: Post, cx: &mut Context<Self>) {
        let caption = post.caption.read(cx).text().trim().to_string();
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            let mine = self.stories.iter().find(|stories| stories.chat == self.me).cloned();
            let blank = Stories { chat: self.me, order: model::now(), read: 0, ids: Vec::new() };
            let mut mine = mine.unwrap_or(blank);
            mine.ids.push(mine.ids.last().map_or(1, |id| id + 1));
            self.place_stories(mine);
            self.notify_user("История опубликована".into(), cx);
            return;
        };
        let me = self.me;
        let file = |path: &Path| {
            InputFile::Local(types::InputFileLocal { path: path.to_string_lossy().into_owned() })
        };
        let content = match post.ready.seconds {
            None => InputStoryContent::Photo(types::InputStoryContentPhoto {
                photo: file(&post.ready.path),
                added_sticker_file_ids: Vec::new(),
            }),
            Some(duration) => InputStoryContent::Video(types::InputStoryContentVideo {
                video: file(&post.ready.path),
                added_sticker_file_ids: Vec::new(),
                duration,
                cover_frame_timestamp: 0.,
                is_animation: false,
            }),
        };
        let who = audience(post.who, None);
        let caption = types::FormattedText { text: caption, entities: Vec::new() };
        self.notify_user("Публикую историю...".into(), cx);
        cx.spawn(async move |this, cx| {
            let sent = functions::post_story(
                me,
                content,
                None,
                Some(caption),
                who,
                Vec::new(),
                DAY,
                None,
                post.page,
                post.protect,
                client,
            )
            .await;
            // The end of the upload is told by an update.
            if let Err(error) = sent {
                let text = format!("История не опубликована: {}", error.message);
                let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
            }
        })
        .detach();
    }

    pub fn on_story_posted(&mut self, chat: i64, failure: Option<String>, cx: &mut Context<Self>) {
        if chat == self.me {
            let text = match failure {
                None => "История опубликована".to_string(),
                Some(failure) => format!("История не опубликована: {failure}"),
            };
            self.notify_user(text, cx);
        }
    }

    pub fn delete_story(&mut self, id: i32, cx: &mut Context<Self>) {
        let me = self.me;
        self.drop_story(id, true, cx);
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let request = async move {
                functions::delete_story(me, id, client).await?;
                Ok(())
            };
            self.attempt("Не удалось удалить историю", cx, request);
        } else if let Some(mut mine) = self.stories.iter().find(|s| s.chat == me).cloned() {
            mine.ids.retain(|other| *other != id);
            self.place_stories(mine);
        }
    }

    /// Changes who may see a story that has been published.
    fn set_audience(&mut self, id: i32, new: StoryPrivacySettings, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            self.notify_user("Сохранено".into(), cx);
            return;
        };
        cx.spawn(async move |this, cx| {
            let done = functions::set_story_privacy_settings(id, new, client).await;
            let text = match done {
                Ok(()) => "Сохранено".to_string(),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    format!("Не удалось изменить: {}", error.message)
                }
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        })
        .detach();
    }

    pub fn audience_box(&self, id: i32, now: &StoryPrivacySettings, cx: &mut Context<Self>) -> Div {
        let mut list = div().mx(px(-24.));
        for (who, label) in [
            (Who::Everyone, "Все"),
            (Who::Contacts, "Контакты"),
            (Who::Close, "Близкие друзья"),
        ] {
            let on = matches!(
                (who, now),
                (Who::Everyone, StoryPrivacySettings::Everyone(_))
                    | (Who::Contacts, StoryPrivacySettings::Contacts(_))
                    | (Who::Close, StoryPrivacySettings::CloseFriends)
            );
            let new = audience(who, Some(now));
            let row = crate::settings::window::choice(format!("audience-{label}"), label, on);
            list = list.child(row.on_click(cx.listener(move |this, _, window, cx| {
                this.close_dialog(window, cx);
                if !on {
                    this.set_audience(id, new.clone(), cx);
                }
            })));
        }
        let note = match now {
            StoryPrivacySettings::SelectedUsers(some) => {
                format!("Сейчас историю видят только выбранные люди: {}.", some.user_ids.len())
            }
            StoryPrivacySettings::Everyone(old) if !old.except_user_ids.is_empty() => {
                format!("Скрыта от людей: {}. Они не увидят её и дальше.", old.except_user_ids.len())
            }
            StoryPrivacySettings::Contacts(old) if !old.except_user_ids.is_empty() => {
                format!("Скрыта от людей: {}. Они не увидят её и дальше.", old.except_user_ids.len())
            }
            _ => "Тот, кто уже посмотрел историю, останется в списке зрителей.".to_string(),
        };
        let list = list.child(
            crate::settings::window::row("audience-friends", "Список близких друзей", "Изменить".into())
                .on_click(cx.listener(|this, _, window, cx| this.ask_friends(window, cx))),
        );
        div().child(div().text_color(c("windowSubTextFg")).child(note)).child(list.mt(px(8.)))
    }

    pub fn story_box(&self, post: &Post, scale: f32, cx: &mut Context<Self>) -> Div {
        let who = [
            (Who::Everyone, "post-all", "Все"),
            (Who::Contacts, "post-contacts", "Контакты"),
            (Who::Close, "post-close", "Близкие"),
        ]
        .map(|(who, id, label)| {
            let on = post.who == who;
            div()
                .id(id)
                .flex_1()
                .h(px(32.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .font_weight(FontWeight::SEMIBOLD)
                .map(|el| match on {
                    true => el.bg(c("windowBgActive")).text_color(c("historyFileThumbIconFg")),
                    false => el.bg(c("windowBgOver")),
                })
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(Dialog::Story(post)) = &mut this.dialog {
                        post.who = who;
                    }
                    cx.notify();
                }))
        });
        let choice = |id, label: &str, on, change: fn(&mut Post)| {
            checkbox(id, label.to_string(), on, scale).mt(px(12.)).on_click(cx.listener(
                move |this, _, _, cx| {
                    if let Some(Dialog::Story(post)) = &mut this.dialog {
                        change(post);
                    }
                    cx.notify();
                },
            ))
        };
        div()
            .child(
                div().flex().justify_center().child(
                    div()
                        .relative()
                        .w(px(158.))
                        .h(px(280.))
                        .child(
                            img(post.ready.still.clone())
                                .size_full()
                                .rounded(px(8.))
                                .object_fit(ObjectFit::Cover),
                        )
                        .children(post.ready.seconds.map(|seconds| {
                            length_plate(model::duration(seconds.round() as i32))
                        })),
                ),
            )
            .child(
                div()
                    .mt(px(14.))
                    .pb(px(6.))
                    .border_b_2()
                    .border_color(c("activeLineFg"))
                    .child(post.caption.clone()),
            )
            .child(div().mt(px(14.)).text_color(c("windowSubTextFg")).child("Кто увидит"))
            .child(div().mt(px(8.)).flex().gap(px(6.)).children(who))
            .child(choice("post-page", "Оставить в профиле после 24 часов", post.page, |post| {
                post.page = !post.page
            }))
            .child(choice("post-protect", "Запретить пересылку и сохранение", post.protect, |post| {
                post.protect = !post.protect
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn those_left_out_stay_left_out() {
        let old = StoryPrivacySettings::Everyone(types::StoryPrivacySettingsEveryone {
            except_user_ids: vec![4, 5],
        });
        let StoryPrivacySettings::Contacts(new) = audience(Who::Contacts, Some(&old)) else {
            panic!("another audience")
        };
        assert_eq!(new.except_user_ids, [4, 5]);
        assert!(matches!(audience(Who::Close, Some(&old)), StoryPrivacySettings::CloseFriends));
    }

    #[test]
    fn pictures_become_tall() {
        let wide = RgbImage::from_pixel(400, 200, Rgb([200, 100, 0]));
        let made = tall(&wide, PHOTO);
        assert_eq!(made.dimensions(), PHOTO);
        assert_eq!(made.get_pixel(540, 960).0, [200, 100, 0]);
        // Darker around it
        assert!(made.get_pixel(540, 20).0[0] < 140);
        assert_eq!(tall(&RgbImage::new(90, 160), FILM).dimensions(), FILM);
        assert_eq!(tall(&RgbImage::new(1, 3000), FILM).dimensions(), FILM);
    }

    #[test]
    fn videos_become_stories() {
        let dir = std::env::temp_dir().join(format!("rustgram-story-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let source = dir.join("source.mp4");
        // With sound, like a recorded circle
        let mut film = FilmWriter::create(&source, (640, 480), 1_000_000, false).unwrap();
        for n in 0..20 {
            let picture = RgbImage::from_pixel(640, 480, Rgb([200, 40, 40]));
            film.picture(&picture, Duration::from_millis(n * 100)).unwrap();
        }
        let tone = |n: u32| ((n as f32 / 48000. * 440. * 6.283).sin() * 9000.) as i16;
        film.sound(&(0..96000).map(tone).collect::<Vec<_>>()).unwrap();
        film.finish().unwrap();

        let ready = prepare(&source, &dir).unwrap();
        let seconds = ready.seconds.unwrap();
        assert!((1.8..2.3).contains(&seconds) && !ready.cut, "{seconds}");
        let info = video::probe(&ready.path).unwrap();
        assert_eq!((info.width, info.height), FILM);
        let middle = info.first_frame.unwrap().get_pixel(360, 640).0;
        assert!(middle[0] > 150 && middle[1] < 90, "{middle:?}");
        assert!(video::can_stream(&ready.path));
        let heard = video::sound(&ready.path, LONGEST).unwrap();
        assert!(heard.len() > 80000 && heard.iter().any(|s| *s > 5000), "{}", heard.len());
        assert_eq!(image::image_dimensions(&ready.still).unwrap(), FILM);

        // Without sound
        let silent = dir.join("silent.mp4");
        video::write_sample(&silent, 320, 480, 1);
        let ready = prepare(&silent, &dir).unwrap();
        assert!(ready.seconds.is_some_and(|seconds| (0.8..1.3).contains(&seconds)));

        let photo = dir.join("photo.png");
        RgbImage::new(300, 300).save(&photo).unwrap();
        let ready = prepare(&photo, &dir).unwrap();
        assert!(ready.seconds.is_none());
        assert_eq!(image::image_dimensions(&ready.path).unwrap(), PHOTO);
        fs::write(dir.join("notes.txt"), b"text").unwrap();
        assert!(prepare(&dir.join("notes.txt"), &dir).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
