//! Publishing the user's own stories: fitting a photo or video to the tall
//! screen, and the box where the user decides who will see it. boxes/send_story_box.cpp

use crate::{
    kit::{
        boxes::Dialog,
        field::{field, search},
        input::TextInput,
        lang::{t, tf, tn},
        theme::c,
        toggles,
    },
    editor::Edited,
    media::{attach::{Attachment, outgoing}, record::FilmWriter, video},
    messages::forward::finding,
    people::profile::{Profile, Section},
    settings::window::slider,
    stories::{areas::{Area, Carried, QUICK}, menu::Which, story::Stories, uploads::Upload},
    telegram::{model::{self, ReactionKind}, written::Written},
    ui::{Rustgram, length_plate},
};
use anyhow::{Context as _, Result, bail, ensure};
use gpui::{
    ClickEvent, Context, Div, DragMoveEvent, Entity, ObjectFit, PathPromptOptions, Stateful, Window, div, img, prelude::*, px,
};
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage, codecs::jpeg::JpegEncoder, imageops};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::{Duration, SystemTime},
};
use tdlib_rs::{
    enums::{self, CanPostStoryResult, InputFile, InputStoryContent, StoryPrivacySettings},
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
/// How many hours a story is shown. Any but the third needs Premium.
const HOURS: [i32; 4] = [6, 12, 24, 48];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Who {
    Everyone,
    #[default]
    Contacts,
    Close,
    Chosen,
}

/// Who sees a story. The people of the other choices are kept, as the box may
/// come back to them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Audience {
    pub who: Who,
    /// Those left out of everybody, those left out of the contacts, and those
    /// who alone see it
    people: [Vec<i64>; 3],
}

impl Audience {
    pub fn read(settings: &StoryPrivacySettings) -> Self {
        let (who, people) = match settings {
            StoryPrivacySettings::Everyone(all) => (Who::Everyone, all.except_user_ids.clone()),
            StoryPrivacySettings::Contacts(all) => (Who::Contacts, all.except_user_ids.clone()),
            StoryPrivacySettings::SelectedUsers(some) => (Who::Chosen, some.user_ids.clone()),
            StoryPrivacySettings::CloseFriends => return Self { who: Who::Close, ..Self::default() },
        };
        let mut read = Self { who, ..Self::default() };
        *read.people_mut(who) = people;
        read
    }

    pub fn settings(&self) -> StoryPrivacySettings {
        let people = self.people(self.who).to_vec();
        match self.who {
            Who::Everyone => {
                StoryPrivacySettings::Everyone(types::StoryPrivacySettingsEveryone { except_user_ids: people })
            }
            Who::Contacts => {
                StoryPrivacySettings::Contacts(types::StoryPrivacySettingsContacts { except_user_ids: people })
            }
            Who::Close => StoryPrivacySettings::CloseFriends,
            Who::Chosen => {
                StoryPrivacySettings::SelectedUsers(types::StoryPrivacySettingsSelectedUsers { user_ids: people })
            }
        }
    }

    fn people(&self, who: Who) -> &[i64] {
        match who {
            Who::Everyone => &self.people[0],
            Who::Contacts => &self.people[1],
            Who::Close => &[],
            Who::Chosen => &self.people[2],
        }
    }

    fn people_mut(&mut self, who: Who) -> &mut Vec<i64> {
        &mut self.people[match who {
            Who::Everyone => 0,
            Who::Contacts => 1,
            Who::Close | Who::Chosen => 2,
        }]
    }
}

/// A photo or a film that is ready for Telegram
#[derive(Clone, Debug)]
pub struct Ready {
    /// What the user has chosen
    source: PathBuf,
    path: PathBuf,
    pub still: PathBuf,
    /// Seconds of a video
    seconds: Option<f64>,
    /// How long the video was before, and where the part begins
    whole: f64,
    begin: f64,
    /// What the editor has done to a photo, and the links among that
    edits: Option<Arc<Edited>>,
    links: Vec<Area>,
}

/// What a story consists of
#[derive(Clone)]
pub enum Made {
    File(Ready),
    /// Somebody's story that is published again: its author and number, its
    /// picture and film, and how long the film is
    Repost { from: (i64, i32), media: model::Media },
}

/// A story that has not been published yet
#[derive(Clone)]
pub struct Draft {
    pub made: Made,
    who: Audience,
    page: bool,
    protect: bool,
    albums: Vec<i32>,
    hours: i32,
    /// The reaction that the story asks for
    widget: Option<Area>,
    /// Which story this is, here and among those put aside
    pub number: u64,
    /// In whose name it is published
    pub chat: i64,
    /// The words, once the box is gone
    pub words: Written,
}

impl Draft {
    pub fn new(made: Made, chat: i64) -> Self {
        let who = Audience::default();
        Self { made, who, page: false, protect: false, albums: Vec::new(), hours: 24, widget: None, number: 0, chat, words: Written::default() }
    }

    fn is_film(&self) -> bool {
        match &self.made {
            Made::File(ready) => ready.seconds.is_some(),
            Made::Repost { media, .. } => media.clip.is_some(),
        }
    }
}

/// What a box about stories is for
#[derive(Clone)]
pub enum Task {
    New(Box<Draft>),
    /// Changes who sees a story
    Privacy { story: (i64, i32), who: Audience },
    /// Changes the words of a story, and its picture if there is another.
    /// As long as that is made ready, it is busy.
    Edit { story: (i64, i32), old: Written, ready: Option<Ready>, busy: bool },
    /// Chooses people for a choice of the box below
    People { whom: Who, chosen: Vec<i64> },
    /// Why no story can be published
    Limit(String),
    /// Asks whether to stop an upload
    Stop(u64),
    /// Asks whether to throw a draft away
    Forget(u64),
    Stealth,
    /// Stories that were put aside
    Drafts,
}

/// A box about stories
#[derive(Clone)]
pub struct Post {
    /// The words of the story, or who is looked for
    pub caption: Entity<TextInput>,
    pub task: Task,
}

impl Post {
    /// Whether it cannot be sent yet
    pub fn is_busy(&self) -> bool {
        matches!(self.task, Task::Edit { busy: true, .. })
    }

    /// Whether there is something to type in the box
    pub fn is_typed(&self) -> bool {
        matches!(self.task, Task::New(_) | Task::Edit { .. } | Task::People { .. })
    }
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

/// Of a longer film a minute from `begin` on is taken.
fn prepare(path: &Path, dir: &Path, begin: f64) -> Result<Ready> {
    fs::create_dir_all(dir)?;
    let time = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH)?.as_millis();
    let still = dir.join(format!("story-{time}.jpg"));
    if !video::is_video(path) {
        let mut decoder = ImageReader::open(path)?.with_guessed_format()?.into_decoder()?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        save(&tall(&image.to_rgb8(), PHOTO), &still)?;
        return Ok(Ready { source: path.into(), path: still.clone(), still, seconds: None, whole: 0., begin: 0., edits: None, links: Vec::new() });
    }
    let made = dir.join(format!("story-{time}.mp4"));
    // Telegram asks for H.265, but not every computer can write it.
    let (seconds, whole) = convert(path, &made, &still, true, begin).or_else(|error| {
        eprintln!("story: no H.265: {error:#}");
        convert(path, &made, &still, false, begin)
    })?;
    ensure!(fs::metadata(&made)?.len() <= LARGEST, "the video is too large");
    Ok(Ready { source: path.into(), path: made, still, seconds: Some(seconds), whole, begin, edits: None, links: Vec::new() })
}

/// Writes a minute of the video from `begin` on anew in the size of a story.
/// Returns how long that is and how long the video was.
// ponytail: what is before `begin` is decoded and thrown away; teach Film to
// seek if long films take too long.
fn convert(from: &Path, to: &Path, still: &Path, modern: bool, begin: f64) -> Result<(f64, f64)> {
    let mut film = video::Film::open(from)?;
    let begin = Duration::from_secs_f64(begin.max(0.));
    let mut sound = video::sound(from, begin + LONGEST).unwrap_or_else(|error| {
        eprintln!("story: no sound: {error:#}");
        Vec::new()
    });
    sound.drain(..((begin.as_secs_f64() * FilmWriter::RATE as f64) as usize).min(sound.len()));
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
    let whole = film.length.as_secs_f64();
    let (mut next, mut any) = (Duration::ZERO, false);
    while let Some((at, frame)) = film.next_frame()? {
        let Some(at) = at.checked_sub(begin) else { continue };
        if at >= LONGEST {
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
    Ok((end.as_secs_f64(), whole.max(end.as_secs_f64())))
}

/// The picture of a film at a time, as the still of a story
fn still_at(film: &Path, begin: f64, to: &Path) -> Result<()> {
    let mut film = video::Film::open(film)?;
    while let Some((at, frame)) = film.next_frame()? {
        if at.as_secs_f64() >= begin {
            return save(&tall(&frame, FILM), to);
        }
    }
    bail!("the film is shorter")
}

/// Why a story cannot be published now: ShowStoryLimitBox
fn refusal(answer: &CanPostStoryResult, group: bool, premium: bool) -> Option<String> {
    let more = || match premium {
        true => String::new(),
        false => t("lng_story_limit_increase").replace("**{limit}**", "100"),
    };
    let text = match answer {
        CanPostStoryResult::Ok(_) => return None,
        CanPostStoryResult::PremiumNeeded => t("own_story_needs_premium").into(),
        CanPostStoryResult::BoostNeeded if group => t("lng_story_boosts_required_group").into(),
        CanPostStoryResult::BoostNeeded => t("lng_story_boosts_required").into(),
        CanPostStoryResult::ActiveStoryLimitExceeded => format!("{} {}", t("own_story_too_many"), more()),
        CanPostStoryResult::WeeklyLimitExceeded(after) => {
            format!("{} {}", t("own_story_week_limit"), tf("own_story_again_in", &[("left", &left(after.retry_after))]))
        }
        CanPostStoryResult::MonthlyLimitExceeded(after) => {
            format!("{} {}", t("own_story_month_limit"), tf("own_story_again_in", &[("left", &left(after.retry_after))]))
        }
        CanPostStoryResult::LiveStoryIsActive(_) => t("lng_story_live_already").into(),
    };
    Some(text.trim().replace("**", ""))
}

/// How long to wait, in days or in hours
fn left(seconds: i32) -> String {
    match seconds / 86400 {
        0 => tn("lng_hours", (seconds / 3600).max(1).into(), &[]),
        days => tn("lng_days", days.into(), &[]),
    }
}

/// ExcludedText and PeopleText: what the link of a choice says
fn people_words(who: Who, people: &[i64], name: impl Fn(i64) -> String) -> String {
    match (who, people) {
        (Who::Close, _) | (Who::Chosen, []) => t("lng_story_privacy_edit_list").into(),
        (Who::Chosen, [one]) => name(*one),
        (Who::Chosen, some) => tn("lng_story_privacy_people", some.len() as i64, &[]),
        (_, []) => t("lng_story_privacy_exclude").into(),
        (_, [one]) => tf("lng_story_privacy_except_one", &[("user", &name(*one))]),
        (_, some) => tn("lng_story_privacy_excluded", some.len() as i64, &[]),
    }
}

impl Rustgram {
    /// The box about stories that is open, or lies under another one
    fn story_task(&mut self, is: impl Fn(&Task) -> bool) -> Option<&mut Task> {
        self.open_box(|dialog| match dialog {
            Dialog::Story(post) if is(&post.task) => Some(&mut post.task),
            _ => None,
        })
    }

    fn story_draft(&mut self) -> Option<&mut Draft> {
        match self.story_task(|task| matches!(task, Task::New(_)))? {
            Task::New(draft) => Some(draft),
            _ => None,
        }
    }

    fn story_audience(&mut self) -> Option<&mut Audience> {
        match self.story_task(|task| matches!(task, Task::New(_) | Task::Privacy { .. }))? {
            Task::New(draft) => Some(&mut draft.who),
            Task::Privacy { who, .. } => Some(who),
            _ => None,
        }
    }

    /// Whether the box for hidden views is open
    pub fn story_stealth_open(&mut self) -> bool {
        self.story_task(|task| matches!(task, Task::Stealth)).is_some()
    }

    pub fn story_ask(&mut self, caption: Entity<TextInput>, task: Task, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(Dialog::Story(Post { caption, task }), window, cx);
    }

    /// Asks something that needs no field.
    pub fn story_ask_plain(&mut self, task: Task, window: &mut Window, cx: &mut Context<Self>) {
        let none = finding(cx);
        self.story_ask(none, task, window, cx);
    }

    /// Asks for a photo or video for a new story.
    pub fn new_story(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        let (client, me) = (self.td.as_ref().map(|td| td.client), self.me);
        let premium = self.may_have_status();
        cx.spawn_in(window, async move |this, cx| {
            if let Some(client) = client {
                let answer = async {
                    functions::create_private_chat(me, false, client).await?;
                    functions::can_post_story(me, client).await
                };
                let problem = match answer.await {
                    Ok(answer) => refusal(&answer, false, premium),
                    Err(error) => Some(error.message),
                };
                if let Some(problem) = problem {
                    let _ = this.update_in(cx, |this, window, cx| {
                        this.story_ask_plain(Task::Limit(problem), window, cx)
                    });
                    return;
                }
                if let Ok(enums::Chats::Chats(found)) = functions::get_chats_to_post_stories(client).await {
                    let _ = this.update(cx, |this, _| this.tales.places = found.chat_ids);
                }
            }
            if let Some(path) = pick_file(&this, cx).await {
                let _ = this.update_in(cx, |this, window, cx| this.prepare_story(path, String::new(), window, cx));
            }
        })
        .detach();
    }

    /// `said` is what the caption begins with: a mini app may have words for it.
    pub fn prepare_story(&mut self, path: PathBuf, said: String, window: &mut Window, cx: &mut Context<Self>) {
        self.notify_user(t("lng_story_preparing_video").into(), cx);
        let work = cx.background_executor().spawn(async move { prepare(&path, &outgoing(), 0.) });
        cx.spawn_in(window, async move |this, cx| {
            let ready = work.await;
            let _ = this.update_in(cx, |this, window, cx| match ready {
                Ok(ready) => this.story_new_box(Made::File(ready), said.into(), window, cx),
                Err(error) => {
                    eprintln!("story: {error:#}");
                    this.notify_user(t("own_story_wrong_file").into(), cx);
                }
            });
        })
        .detach();
    }

    pub fn story_new_box(&mut self, made: Made, said: Written, window: &mut Window, cx: &mut Context<Self>) {
        if self.td.is_none() {
            // One of the made-up channels
            self.tales.places = vec![self.me, 101];
        }
        // The profile of the user may be open with one of them. Those of
        // another profile stay with it, and are not offered.
        let taken = |profile: &Profile| profile.peer != self.me && profile.section == Some(Section::Stories);
        if !self.albums.of(self.me) && !self.profile.as_ref().is_some_and(taken) {
            self.load_albums(self.me, cx);
        }
        self.tales.count += 1;
        let number = self.tales.count;
        self.story_box_of(Draft { words: said, number, ..Draft::new(made, self.me) }, window, cx);
    }

    fn story_box_of(&mut self, draft: Draft, window: &mut Window, cx: &mut Context<Self>) {
        self.reactions_known(0, QUICK.map(|symbol| ReactionKind::Emoji(symbol.into())).to_vec(), cx);
        let caption = cx.new(|cx| TextInput::new(t("lng_story_caption_ph"), cx).multiline().rich());
        caption.update(cx, |field, cx| field.put(&draft.words, cx));
        self.story_ask(caption, Task::New(Box::new(draft)), window, cx);
    }

    /// Takes another minute of the film. It is made when the story is
    /// published, only its first picture is wanted at once.
    fn story_part(&mut self, begin: f64, cx: &mut Context<Self>) {
        let Some(Draft { made: Made::File(ready), .. }) = self.story_draft() else { return };
        (ready.begin, ready.path) = (begin, PathBuf::new());
        let source = ready.source.clone();
        let still = outgoing().join(format!("story-{begin}-{}.jpg", model::now()));
        let (film, to) = (source.clone(), still.clone());
        let work = cx.background_executor().spawn(async move { still_at(&film, begin, &to) });
        cx.spawn(async move |this, cx| {
            let made = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(Draft { made: Made::File(ready), .. }) = this.story_draft() else { return };
                match made {
                    // It may have been moved on meanwhile.
                    Ok(()) if ready.source == source && ready.begin == begin => ready.still = still,
                    Ok(()) => {}
                    Err(error) => eprintln!("story: {error:#}"),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// Opens the editor over the box.
    fn story_editor(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Draft { made: Made::File(ready), .. }) = self.story_draft() else { return };
        let edited = match &ready.edits {
            Some(edited) => (**edited).clone(),
            None => (ready.source.clone(), Default::default(), Default::default()),
        };
        self.editor_open_story(edited, window, cx);
    }

    /// The editor is done: its picture has to become a tall one, too. Until
    /// then it stands for that itself: if the story is published meanwhile, the
    /// tall one is made then, and what the user has covered stays covered.
    pub fn story_edited(&mut self, photo: Attachment, cx: &mut Context<Self>) {
        let Some(draft) = self.story_draft() else { return };
        let (path, number) = (photo.path.clone(), draft.number);
        let (w, h) = image::image_dimensions(&path).unwrap_or((PHOTO.0, PHOTO.1));
        let links = photo.edits.as_ref().map(|edits| Area::links(&edits.1, (w as f32, h as f32))).unwrap_or_default();
        draft.made = Made::File(Ready {
            source: path.clone(),
            path: PathBuf::new(),
            still: path.clone(),
            seconds: None,
            whole: 0.,
            begin: 0.,
            edits: photo.edits,
            links,
        });
        let work = cx.background_executor().spawn({
            let path = path.clone();
            async move { prepare(&path, &outgoing(), 0.) }
        });
        cx.spawn(async move |this, cx| {
            let made = work.await;
            let _ = this.update(cx, |this, cx| {
                let draft = this.story_draft().filter(|draft| draft.number == number);
                match (made, draft.map(|draft| &mut draft.made)) {
                    // It may have been edited once more.
                    (Ok(made), Some(Made::File(ready))) if ready.still == path => {
                        (ready.source, ready.path, ready.still) = (photo.original, made.path, made.still);
                    }
                    (Err(error), _) => eprintln!("story: {error:#}"),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    /// The box for the audience of a story that has been published
    pub fn story_ask_privacy(
        &mut self,
        story: (i64, i32),
        now: &StoryPrivacySettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.story_ask_plain(Task::Privacy { story, who: Audience::read(now) }, window, cx);
    }

    /// The title of a box about stories, the words on its button and their colour
    pub fn story_titles(&self, post: &Post) -> (&'static str, &'static str, &'static str) {
        let (title, action) = match &post.task {
            Task::New(draft) if matches!(draft.made, Made::Repost { .. }) => {
                ("lng_story_repost", "lng_story_post_button")
            }
            Task::New(_) => ("lng_story_post_title", "lng_story_post_button"),
            Task::Privacy { .. } => ("lng_story_edit_privacy_title", "lng_story_save_settings"),
            Task::Edit { busy: true, .. } => return (t("lng_story_edit"), "", "lightButtonFg"),
            Task::Edit { .. } => ("lng_story_edit", "lng_settings_save"),
            Task::People { whom: Who::Chosen, .. } => ("lng_story_privacy_select_title", "lng_settings_save"),
            Task::People { .. } => ("lng_story_privacy_exclude_title", "lng_settings_save"),
            Task::Limit(_) => return (t("lng_story_limit_title"), "", "lightButtonFg"),
            Task::Stop(_) => {
                return (t("lng_story_sure_stop_title"), t("lng_story_stop_button"), "attentionButtonFg");
            }
            Task::Forget(_) => {
                return (t("lng_story_delete_draft"), t("lng_story_delete_draft"), "attentionButtonFg");
            }
            Task::Drafts => return (t("lng_story_drafts_title"), "", "lightButtonFg"),
            Task::Stealth => return (t("lng_stealth_mode_title"), self.story_stealth_action(), "lightButtonFg"),
        };
        (t(title), t(action), "lightButtonFg")
    }

    /// The button of a box about stories
    pub fn publish_story(&mut self, post: Post, cx: &mut Context<Self>) {
        let words = post.caption.read(cx).written().trim();
        match post.task {
            Task::New(draft) => self.story_upload(Draft { words, ..*draft }, cx),
            Task::Privacy { story, who } => self.set_audience(story, who.settings(), cx),
            Task::Edit { story, old, ready, .. } => self.story_edit(story, (words != old).then_some(words), ready, cx),
            Task::People { whom, chosen } => {
                if let Some(who) = self.story_audience() {
                    *who.people_mut(whom) = chosen;
                    who.who = whom;
                }
                cx.notify();
            }
            Task::Limit(_) | Task::Drafts => {}
            Task::Stop(id) => self.story_upload_stop(id, cx),
            Task::Forget(number) => self.tales.drafts.retain(|draft| draft.number != number),
            Task::Stealth => self.story_stealth(cx),
        }
    }

    /// Sends a story to Telegram. The box below the menu of the uploads shows
    /// how far it is.
    pub fn story_upload(&mut self, draft: Draft, cx: &mut Context<Self>) {
        let id = self.tales.begin(draft.clone());
        cx.notify();
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return self.story_upload_demo(id, cx) };
        let own = draft.chat == self.me;
        // Links need Premium.
        let links = match &draft.made {
            Made::File(ready) if self.may_have_status() => ready.links.as_slice(),
            _ => &[],
        };
        let areas: Vec<_> = links.iter().chain(&draft.widget).filter_map(Area::sent).collect();
        let areas = (!areas.is_empty()).then_some(types::InputStoryAreas { areas });
        let who = if own { draft.who.settings() } else { Audience { who: Who::Everyone, ..Audience::default() }.settings() };
        cx.spawn(async move |this, cx| {
            let sent = async {
                let (content, from) = match draft.made {
                    Made::File(ready) => {
                        // Another part of the film was chosen.
                        let ready = match ready.path.as_os_str().is_empty() {
                            true => {
                                let made = cx.background_executor().spawn(async move {
                                    prepare(&ready.source, &outgoing(), ready.begin)
                                });
                                let wrong = |error: anyhow::Error| types::Error { code: 0, message: format!("{error:#}") };
                                made.await.map_err(wrong)?
                            }
                            false => ready,
                        };
                        (content(local(&ready.path), ready.seconds), None)
                    }
                    Made::Repost { from: (poster_chat_id, story_id), media } => {
                        let id = media.clip.map_or(media.file, |clip| clip.file);
                        let film = media.clip.map(|clip| clip.seconds as f64);
                        let from = types::StoryFullId { poster_chat_id, story_id };
                        (content(InputFile::Id(types::InputFileId { id }), film), Some(from))
                    }
                };
                let mut caption = draft.words.write();
                crate::telegram::written::markdown(&mut caption, client).await;
                // The user may have stopped it while it was made ready.
                if !this.update(cx, |this, _| this.tales.has(id)).unwrap_or(false) {
                    return Err(types::Error { code: 0, message: String::new() });
                }
                functions::post_story(
                    draft.chat,
                    content,
                    areas,
                    Some(caption),
                    who,
                    if draft.page { draft.albums.clone() } else { Vec::new() },
                    draft.hours * 3600,
                    from,
                    draft.page,
                    draft.protect,
                    client,
                )
                .await
            };
            // The end of the upload is told by an update.
            let sent = sent.await;
            let _ = this.update(cx, |this, cx| {
                match sent {
                    Ok(enums::Story::Story(story)) => {
                        let media = crate::telegram::requests::story_media(&story.content);
                        let file = media.map(|media| media.clip.map_or(media.file, |clip| clip.file));
                        // The user has stopped it before Telegram knew of it.
                        if !this.tales.goes(id, story.id, file) {
                            let request = functions::delete_story(draft.chat, story.id, client);
                            this.attempt(t("own_settings_failed"), cx, request);
                        }
                    }
                    Err(error) if this.tales.failed(|upload| upload.id == id) => {
                        this.notify_user(format!("{} {}", t("lng_story_upload_failed"), error.message), cx);
                    }
                    Err(_) => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Telegram has the story, or has refused it. Every window hears that, and
    /// the one where it was published tells it.
    /// `story` is the chat and the number that it had until now.
    pub fn on_story_posted(&mut self, story: (i64, i32), failure: Option<String>, cx: &mut Context<Self>) {
        let (known, said) = match failure {
            None => (self.tales.done(story), t("lng_story_posted").into()),
            Some(why) => {
                (self.tales.failed(|upload| upload.is(story)), format!("{} {why}", t("lng_story_upload_failed")))
            }
        };
        if known {
            self.notify_user(said, cx);
        }
    }

    /// Changes the words of a story, or its picture too.
    fn story_edit(&mut self, story: (i64, i32), words: Option<Written>, ready: Option<Ready>, cx: &mut Context<Self>) {
        if words.is_none() && ready.is_none() {
            return;
        }
        let client = self.client();
        if client.is_none()
            && let Some(shown) = self.story.as_mut().and_then(|watching| watching.shown_mut(story))
            && let Some(words) = &words
        {
            shown.caption = words.clone();
        }
        cx.spawn(async move |this, cx| {
            let done = match client {
                Some(client) => {
                    let content = ready.map(|ready| content(local(&ready.path), ready.seconds));
                    let mut words = words.map(|words| words.write());
                    if let Some(words) = &mut words {
                        crate::telegram::written::markdown(words, client).await;
                    }
                    functions::edit_story(story.0, story.1, content, None, words, client).await
                }
                None => Ok(()),
            };
            let text = match done {
                Ok(()) => t("lng_story_edited").to_string(),
                Err(error) => error.message,
            };
            let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
        })
        .detach();
    }

    /// Chooses another photo or video for a story that is being edited.
    fn story_replace(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Task::Edit { story, .. }) = self.story_task(|task| matches!(task, Task::Edit { .. })) else { return };
        let asked = *story;
        cx.spawn_in(window, async move |this, cx| {
            let Some(path) = pick_file(&this, cx).await else { return };
            let is = move |task: &Task| matches!(task, Task::Edit { story, .. } if *story == asked);
            let _ = this.update(cx, |this, cx| {
                if let Some(Task::Edit { busy, .. }) = this.story_task(is) {
                    *busy = true;
                }
                cx.notify();
            });
            let made = cx.background_executor().spawn(async move { prepare(&path, &outgoing(), 0.) }).await;
            let _ = this.update(cx, |this, cx| {
                let wrong = made.as_ref().err().map(|error| format!("{error:#}"));
                if let Some(Task::Edit { ready, busy, .. }) = this.story_task(is) {
                    (*ready, *busy) = (made.ok().or(ready.take()), false);
                }
                if let Some(error) = wrong {
                    eprintln!("story: {error}");
                    this.notify_user(t("own_story_wrong_file").into(), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn delete_story(&mut self, (chat, id): (i64, i32), cx: &mut Context<Self>) {
        self.drop_story((chat, id), true, cx);
        match self.client() {
            Some(client) => self.attempt(t("own_could_not_delete_the_story"), cx, functions::delete_story(chat, id, client)),
            None => self.story_gone(chat, id, cx),
        }
    }

    /// Changes who may see a story that has been published.
    fn set_audience(&mut self, story: (i64, i32), new: StoryPrivacySettings, cx: &mut Context<Self>) {
        let client = self.td.as_ref().map(|td| td.client);
        cx.spawn(async move |this, cx| {
            let done = match client {
                Some(client) => functions::set_story_privacy_settings(story.1, new.clone(), client).await,
                None => Ok(()),
            };
            let _ = this.update(cx, |this, cx| {
                let text = match done {
                    Ok(()) => {
                        this.story_changed(story, |about| about.badge = crate::stories::about::For::of(&new));
                        if let Some(shown) = this.story.as_mut().and_then(|watching| watching.shown_mut(story)) {
                            shown.audience = Some(new);
                        }
                        t("lng_story_edited").to_string()
                    }
                    Err(error) => error.message,
                };
                this.notify_user(text, cx);
            });
        })
        .detach();
    }

    /// The four choices of who sees a story, with the people of each
    fn story_who_rows(&self, now: &Audience, cx: &mut Context<Self>) -> Div {
        let row = |who: Who, id: &'static str, label: &'static str| {
            let people = people_words(who, now.people(who), |id| self.chat_name(id));
            let on = now.who == who;
            div()
                .id(id)
                .h(px(44.))
                .flex()
                .items_center()
                .gap(px(14.))
                .cursor_pointer()
                .child(toggles::radio(id, on))
                .child(div().min_w_0().child(div().child(label)).child(
                    div().id("people").truncate().text_color(c("windowActiveTextFg")).child(people).on_click(cx.listener(
                        move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.story_ask_people(who, window, cx)
                        },
                    )),
                ))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let Some(now) = this.story_audience() else { return };
                    now.who = who;
                    // Nobody would see it: openOnSelect
                    if who == Who::Chosen && now.people(who).is_empty() {
                        this.story_ask_people(who, window, cx);
                    }
                    cx.notify();
                }))
        };
        div()
            .child(div().mt(px(10.)).text_color(c("windowActiveTextFg")).child(t("lng_story_privacy_header")))
            .child(row(Who::Everyone, "post-all", t("lng_story_privacy_everyone")))
            .child(row(Who::Contacts, "post-contacts", t("lng_story_privacy_contacts")))
            .child(row(Who::Close, "post-close", t("lng_story_privacy_close_friends")))
            .child(row(Who::Chosen, "post-chosen", t("lng_story_privacy_selected")))
    }

    fn story_ask_people(&mut self, whom: Who, window: &mut Window, cx: &mut Context<Self>) {
        if whom == Who::Close {
            return self.ask_friends(window, cx);
        }
        let Some(now) = self.story_audience() else { return };
        let chosen = now.people(whom).to_vec();
        let find = finding(cx);
        self.story_ask(find, Task::People { whom, chosen }, window, cx);
    }

    fn story_people_box(&self, find: &Entity<TextInput>, chosen: &[i64], cx: &mut Context<Self>) -> Div {
        let query = find.read(cx).text().trim().to_lowercase();
        let known = self.people.iter().filter(|(id, person)| person.contact && **id != self.me);
        let mut people: Vec<(bool, String, i64)> = known
            .filter(|(_, person)| person.name.to_lowercase().contains(&query))
            .map(|(id, person)| (!chosen.contains(id), person.name.to_lowercase(), *id))
            .collect();
        people.sort();
        let list = self.picker(people.into_iter().map(|(.., id)| id).collect(), chosen, cx, |this, id, _, cx| {
            if let Some(Task::People { chosen, .. }) = this.story_task(|task| matches!(task, Task::People { .. })) {
                match chosen.iter().position(|known| *known == id) {
                    Some(at) => drop(chosen.remove(at)),
                    None => chosen.push(id),
                }
            }
            cx.notify();
        });
        div()
            .child(div().mx(px(-24.)).child(search(find)))
            .child(list)
    }

    pub fn story_box(&self, post: &Post, scale: f32, cx: &mut Context<Self>) -> Div {
        let text = |words: String| div().text_color(c("windowFg")).child(words);
        match &post.task {
            Task::New(draft) => self.story_new_view(draft, &post.caption, scale, cx),
            Task::Privacy { who, .. } => self.story_who_rows(who, cx),
            Task::Edit { ready, busy, .. } => {
                let still = ready.as_ref().map(|ready| {
                    img(ready.still.clone()).w(px(108.)).h(px(192.)).rounded(px(8.)).object_fit(ObjectFit::Cover)
                });
                div()
                    .children(still.map(|still| div().mb(px(12.)).flex().justify_center().child(still)))
                    .child(field(&post.caption))
                    .child(match busy {
                        true => text(t("lng_story_preparing_video").into()).mt(px(12.)).into_any_element(),
                        false => link("story-replace", t("lng_story_choose_media").into())
                            .mt(px(12.))
                            .on_click(cx.listener(|this, _, window, cx| this.story_replace(window, cx)))
                            .into_any_element(),
                    })
            }
            Task::People { chosen, .. } => self.story_people_box(&post.caption, chosen, cx),
            Task::Limit(why) => text(why.clone()),
            Task::Stop(_) => text(t("lng_story_sure_stop").into()),
            Task::Forget(_) => text(t("lng_story_delete_draft_sure").into()),
            Task::Stealth => self.story_stealth_box(scale, cx),
            Task::Drafts => self.story_drafts_box(cx),
        }
    }

    fn story_new_view(&self, draft: &Draft, caption: &Entity<TextInput>, scale: f32, cx: &mut Context<Self>) -> Div {
        let own = draft.chat == self.me;
        let who = own.then(|| self.story_who_rows(&draft.who, cx));
        let (bubble, reactions) = self.story_widget(draft.widget.as_ref(), (108., 192.), scale, cx);
        let switch = |id: &'static str, label: &'static str, on: bool, change: fn(&mut Draft)| {
            div()
                .id(id)
                .h(px(40.))
                .flex()
                .items_center()
                .justify_between()
                .cursor_pointer()
                .child(label)
                .child(toggles::switch(id, on))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some(draft) = this.story_draft() {
                        change(draft);
                    }
                    cx.notify();
                }))
        };
        let group = self.chat(draft.chat).is_some_and(|chat| chat.kind == model::ChatKind::Group);
        let (keep, about) = match (own, group) {
            (true, _) => ("lng_story_keep", "lng_story_keep_about"),
            (_, true) => ("lng_story_keep_group", "lng_story_keep_group_about"),
            _ => ("lng_story_keep_channel", "lng_story_keep_channel_about"),
        };
        let (seconds, whole, begin) = match &draft.made {
            Made::File(ready) => (ready.seconds, ready.whole, ready.begin),
            Made::Repost { media, .. } => (media.clip.map(|clip| clip.seconds as f64), 0., 0.),
        };
        let picture = self.story_still(draft);
        let still = div()
            .id("story-still")
            .relative()
            .flex_none()
            .w(px(108.))
            .h(px(192.))
            .rounded(px(8.))
            .bg(c("mediaviewVideoBg"))
            .children(picture.map(|still| img(still).size_full().rounded(px(8.)).object_fit(ObjectFit::Cover)))
            .children(seconds.map(|seconds| length_plate(model::duration(seconds.round() as i32))))
            .children(bubble)
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<Carried>, _, cx| {
                let (at, whole) = (event.event.position - event.bounds.origin, event.bounds.size);
                if let Some(widget) = this.story_draft().and_then(|draft| draft.widget.as_mut()) {
                    widget.carry(at.x / whole.width, at.y / whole.height);
                    cx.notify();
                }
            }));
        let edit = matches!(&draft.made, Made::File(ready) if ready.seconds.is_none()).then(|| {
            link("story-editor", t("own_story_editor").into())
                .mt(px(8.))
                .text_center()
                .on_click(cx.listener(|this, _, window, cx| this.story_editor(window, cx)))
        });
        // Which minute of a longer film is taken
        let spare = whole - LONGEST.as_secs_f64();
        let part = (spare > 0.5).then(|| {
            let view = cx.weak_entity();
            let words = format!("{} – {}", model::duration(begin as i32), model::duration((begin + 60.).min(whole) as i32));
            let line = slider("story-part", (begin / spare) as f32, move |(part, done): &(f32, bool), _, cx| {
                let begin = (*part as f64 * spare).round();
                let _ = view.update(cx, |this, cx| {
                    if *done {
                        return this.story_part(begin, cx);
                    }
                    if let Some(Draft { made: Made::File(ready), .. }) = this.story_draft() {
                        ready.begin = begin;
                    }
                    cx.notify();
                });
            });
            div().mt(px(8.)).child(div().text_center().text_color(c("windowSubTextFg")).child(words)).child(div().h(px(15.)).child(line))
        });
        let hours = HOURS.map(|hours| {
            let on = draft.hours == hours;
            div()
                .id(("story-hours", hours as usize))
                .flex_1()
                .h(px(28.))
                .rounded(px(6.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .map(|el| match on {
                    true => el.bg(c("windowBgActive")).text_color(c("windowFgActive")),
                    false => el.bg(c("windowBgOver")),
                })
                .child(tf("own_story_hours", &[("count", &hours.to_string())]))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if hours != 24 && !this.may_have_status() {
                        let words = tn("lng_story_period_premium", hours as i64, &[("link", t("lng_story_period_premium_link"))]);
                        return this.premium_needed("stories", words, cx);
                    }
                    if let Some(draft) = this.story_draft() {
                        draft.hours = hours;
                    }
                    cx.notify();
                }))
        });
        let place = (self.tales.places.len() > 1).then(|| {
            let name = if own { t("lng_story_post_as_personal").into() } else { self.chat_name(draft.chat) };
            line_of("story-place", t("lng_story_post_as"), name)
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| this.story_menu_open(Which::Place, event.position(), cx)))
        });
        let albums = self.albums.names();
        let albums = (own && self.albums.of(self.me) && draft.page && !albums.is_empty()).then(|| {
            let names: Vec<_> = albums.iter().filter(|(id, _)| draft.albums.contains(id)).map(|(_, name)| name.as_str()).collect();
            let label = match names.len() {
                0 => t("lng_stories_album_all").to_string(),
                1 | 2 => names.join(", "),
                count => tn("lng_story_albums_count", count as i64, &[]),
            };
            line_of("story-albums", t("lng_story_albums"), label)
                .on_click(cx.listener(|this, event: &ClickEvent, _, cx| this.story_menu_open(Which::Albums, event.position(), cx)))
        });
        let aside = link("story-aside", t("lng_story_save_draft").into())
            .mt(px(14.))
            .mb(px(4.))
            .on_click(cx.listener(|this, _, window, cx| this.story_put_aside(window, cx)));
        let gray = |words: String| div().text_color(c("windowSubTextFg")).child(words);
        div().child(
            div()
                .id("story-new")
                .mr(px(-16.))
                .pr(px(16.))
                .max_h(px(470.))
                .overflow_y_scroll()
                .child(div().flex().justify_center().child(still))
                .children(edit)
                .child(reactions)
                .children(part)
                .child(div().mt(px(12.)).child(field(caption)))
                .children(place.map(|place| place.mt(px(8.))))
                .children(who)
                .child(switch("post-protect", t("lng_story_screenshots"), !draft.protect, |draft| draft.protect = !draft.protect))
                .child(switch("post-page", t(keep), draft.page, |draft| draft.page = !draft.page))
                .children(albums)
                .child(gray(tn(about, draft.hours as i64, &[])))
                .child(div().mt(px(12.)).child(gray(t("lng_story_period_about").into())))
                .child(div().mt(px(6.)).flex().gap(px(6.)).children(hours))
                .child(aside),
        )
    }

    /// The story asks for this reaction, or for none.
    pub fn story_widget_chosen(&mut self, kind: Option<ReactionKind>, cx: &mut Context<Self>) {
        if let Some(draft) = self.story_draft() {
            draft.widget = kind.map(|kind| {
                let mut widget = Area::reaction(kind);
                // Another one comes to the same place.
                if let Some(old) = &draft.widget {
                    widget.carry(old.x, old.y);
                }
                widget
            });
        }
        cx.notify();
    }

    /// "Save Draft": the box closes, and the story waits.
    fn story_put_aside(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Story(Post { caption, task: Task::New(draft) })) = &self.dialog else { return };
        let draft = Draft { words: caption.read(cx).written().trim(), ..(**draft).clone() };
        self.tales.drafts.retain(|known| known.number != draft.number);
        self.tales.drafts.insert(0, draft);
        self.close_dialog(window, cx);
        self.notify_user(t("lng_story_draft_saved").into(), cx);
    }

    /// StoryDraftsBox: a click goes on with one, which stays here until it is
    /// published, and the link beside it throws it away.
    fn story_drafts_box(&self, cx: &mut Context<Self>) -> Div {
        if self.tales.waiting().next().is_none() {
            return div().text_color(c("windowSubTextFg")).child(t("lng_story_drafts_empty"));
        }
        div().children(self.tales.waiting().enumerate().map(|(at, draft)| {
            let kind = if draft.is_film() { "lng_story_draft_video" } else { "lng_story_draft_photo" };
            let about = match draft.words.text.lines().next() {
                Some(line) if !line.is_empty() => line.to_string(),
                _ => t(kind).to_string(),
            };
            let name = if draft.chat == self.me { t("lng_story_my_story").into() } else { self.chat_name(draft.chat) };
            let number = draft.number;
            div()
                .id(("story-draft", at))
                .h(px(56.))
                .flex()
                .items_center()
                .gap(px(12.))
                .cursor_pointer()
                .child(
                    div().flex_none().size(px(42.)).rounded(px(6.)).bg(c("windowBgOver")).children(
                        self.story_still(draft).map(|still| img(still).size_full().rounded(px(6.)).object_fit(ObjectFit::Cover)),
                    ),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(div().truncate().child(name))
                        .child(div().truncate().text_color(c("windowSubTextFg")).child(about)),
                )
                .child(link("story-draft-drop", t("lng_story_upload_cancel").into()).flex_none().on_click(cx.listener(
                    move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.story_ask_plain(Task::Forget(number), window, cx);
                    },
                )))
                .on_click(cx.listener(move |this, _, window, cx| {
                    let Some(draft) = this.tales.drafts.iter().find(|draft| draft.number == number).cloned() else { return };
                    this.close_dialog(window, cx);
                    this.story_box_of(draft, window, cx);
                }))
        }))
    }

    /// The picture of a story that is not published yet
    fn story_still(&self, draft: &Draft) -> Option<PathBuf> {
        match &draft.made {
            Made::File(ready) => Some(ready.still.clone()),
            Made::Repost { media, .. } => self.files.get(&media.file).cloned(),
        }
    }

    /// What the menus of the box for a new story change
    pub fn story_place(&mut self, chat: i64, cx: &mut Context<Self>) {
        if let Some(draft) = self.story_draft() {
            (draft.chat, draft.albums) = (chat, Vec::new());
        }
        cx.notify();
    }

    pub fn story_album(&mut self, album: i32, cx: &mut Context<Self>) {
        if let Some(draft) = self.story_draft() {
            match draft.albums.iter().position(|id| *id == album) {
                Some(at) => drop(draft.albums.remove(at)),
                None => draft.albums.push(album),
            }
        }
        cx.notify();
    }

    /// The albums of the new story, and in whose name it is
    pub fn story_goes(&self) -> Option<(&[i32], i64)> {
        match &self.dialog {
            Some(Dialog::Story(Post { task: Task::New(draft), .. })) => Some((&draft.albums, draft.chat)),
            _ => None,
        }
    }

    /// A made-up story has been uploaded.
    pub fn story_published_demo(&mut self, upload: Upload, cx: &mut Context<Self>) {
        let chat = upload.draft.chat;
        self.tales.drafts.retain(|draft| draft.number != upload.draft.number);
        let known = self.stories.iter().find(|stories| stories.chat == chat).cloned();
        let blank = Stories { chat, order: model::now(), read: 0, ids: Vec::new() };
        let mut stories = known.unwrap_or(blank);
        stories.ids.push(stories.ids.last().map_or(1, |id| id + 1));
        self.place_stories(stories);
        self.notify_user(t("lng_story_posted").into(), cx);
    }
}

fn local(path: &Path) -> InputFile {
    InputFile::Local(types::InputFileLocal { path: path.to_string_lossy().into_owned() })
}

/// What Telegram is told about the file of a story
fn content(file: InputFile, film: Option<f64>) -> InputStoryContent {
    match film {
        None => InputStoryContent::Photo(types::InputStoryContentPhoto { photo: file, added_sticker_file_ids: Vec::new() }),
        Some(duration) => InputStoryContent::Video(types::InputStoryContentVideo {
            video: file,
            added_sticker_file_ids: Vec::new(),
            duration,
            cover_frame_timestamp: 0.,
            is_animation: false,
        }),
    }
}

/// Lets the user choose a photo or video in the window of Windows.
async fn pick_file(this: &gpui::WeakEntity<Rustgram>, cx: &mut gpui::AsyncWindowContext) -> Option<PathBuf> {
    let options = PathPromptOptions {
        files: true,
        directories: false,
        multiple: false,
        prompt: Some(t("lng_story_choose_media").into()),
    };
    let picked = this.update(cx, |_, cx| cx.prompt_for_paths(options)).ok()?;
    picked.await.ok()?.ok()??.into_iter().next()
}

fn link(id: &'static str, label: String) -> Stateful<Div> {
    div().id(id).cursor_pointer().text_color(c("windowActiveTextFg")).hover(|s| s.underline()).child(label)
}

/// A row with what is chosen at its end
fn line_of(id: &'static str, label: &'static str, value: String) -> Stateful<Div> {
    div()
        .id(id)
        .h(px(36.))
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .cursor_pointer()
        .child(div().flex_none().child(label))
        .child(div().min_w_0().truncate().text_color(c("windowActiveTextFg")).child(value))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn those_left_out_stay_left_out() {
        let old = StoryPrivacySettings::Everyone(types::StoryPrivacySettingsEveryone { except_user_ids: vec![4, 5] });
        let mut who = Audience::read(&old);
        assert_eq!((who.settings(), who.who), (old.clone(), Who::Everyone));
        // Another choice has its own people, and the first ones are not forgotten.
        who.who = Who::Chosen;
        who.people_mut(Who::Chosen).push(7);
        let StoryPrivacySettings::SelectedUsers(some) = who.settings() else { panic!("another audience") };
        assert_eq!(some.user_ids, [7]);
        who.who = Who::Everyone;
        assert_eq!(who.settings(), old);
        assert_eq!(people_words(Who::Contacts, &[], |_| String::new()), t("lng_story_privacy_exclude"));
        assert_eq!(people_words(Who::Chosen, &[3], |_| "Anna".into()), "Anna");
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
        let tone = |n: u32| ((n as f32 / 48000. * 440. * std::f32::consts::TAU).sin() * 9000.) as i16;
        film.sound(&(0..96000).map(tone).collect::<Vec<_>>()).unwrap();
        film.finish().unwrap();

        let ready = prepare(&source, &dir, 0.).unwrap();
        let seconds = ready.seconds.unwrap();
        assert!((1.8..2.3).contains(&seconds) && (ready.whole - seconds).abs() < 0.2, "{seconds}");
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
        let ready = prepare(&silent, &dir, 0.).unwrap();
        assert!(ready.seconds.is_some_and(|seconds| (0.8..1.3).contains(&seconds)));

        let photo = dir.join("photo.png");
        RgbImage::new(300, 300).save(&photo).unwrap();
        let ready = prepare(&photo, &dir, 0.).unwrap();
        assert!(ready.seconds.is_none());
        assert_eq!(image::image_dimensions(&ready.path).unwrap(), PHOTO);
        fs::write(dir.join("notes.txt"), b"text").unwrap();
        assert!(prepare(&dir.join("notes.txt"), &dir, 0.).is_err());
        fs::remove_dir_all(dir).unwrap();
    }
}
