//! What the viewer asks Telegram about the picture it shows, beyond what the
//! chat knows of it, and what it does with that: the photos of profiles, the
//! stickers on a photo, a new sticker, a film from a moment on.

use crate::{
    kit::{boxes::Dialog, emoji, icons::icon, lang::{say, t, tf}, scroll::scrolled, theme::c},
    media::once::{once_tip, short_name},
    media::viewer::{Shot, Viewer},
    media::viewer_quality::Quality,
    messages::forward::Parcel,
    stickers::{ask::Change, sets::{Pack, SETS, cover, round_button}},
    telegram::model::{ChatKind, Media, MediaKind, demo_media},
    ui::Rustgram,
};
use gpui::{Context, Div, FontWeight, ObjectFit, Window, div, img, prelude::*, px};
use std::{rc::Rc, time::Duration};
use tdlib_rs::{
    enums::{self, ChatPhotos, InputChatPhoto, InputFile, MessageContent, StickerSet, StickerSets},
    functions, types,
};

/// The person whose messages are news of Telegram
const TELEGRAM: i64 = 777_000;

/// What only the message itself tells about the shown one.
#[derive(Clone, Default)]
pub(super) struct More {
    /// The chat and the message it is known for
    of: Option<(i64, i64)>,
    /// There are stickers on it.
    pub stickers: bool,
    /// The film in other sizes, the largest first
    pub qualities: Rc<Vec<Quality>>,
    pub ads: Option<super::viewer_ads::Ads>,
}

/// One of the sets whose stickers are on a photo
#[derive(Clone)]
pub struct Attached {
    pub id: i64,
    title: String,
    /// How many stickers it has
    about: String,
    /// Its picture, or zero
    cover: i32,
    /// Whether it is among the user's own
    pub mine: bool,
}

impl Attached {
    fn new(info: &types::StickerSetInfo) -> Self {
        Self {
            id: info.id,
            title: info.title.clone(),
            about: Pack::of(&info.sticker_type).count(info.size),
            cover: cover(info),
            mine: info.is_installed && !info.is_archived,
        }
    }
}

/// What the menu offers besides what every picture has.
#[derive(Clone, Default, PartialEq, Debug)]
pub(super) struct Offers {
    /// To make a sticker of it, and to see those that are on it
    pub sticker: bool,
    pub stickers: bool,
    /// To send it as it is from this moment on
    pub moment: Option<String>,
    /// Of the photo of a profile: to make it the main one, to delete it and
    /// to tell Telegram that it is bad
    pub main: bool,
    pub delete: bool,
    pub report: bool,
    /// The ad whose menu it is: its number, what is told about who pays for
    /// it, and whether it can be complained of
    pub ad: Option<(i64, String, bool)>,
}

/// What may be done with a photo of a profile: to show it as the main one, to
/// delete it, to complain about it. `mine` is one's own, `group` tells of a
/// group or channel whether its photo may be changed; `first` is the photo
/// that everybody sees now.
fn may_with(mine: bool, group: Option<bool>, first: bool) -> [bool; 3] {
    match group {
        // TDLib takes back only the photo that a group has now.
        Some(true) => [!first, first, false],
        Some(false) => [false, false, true],
        None => [mine && !first, mine, !mine],
    }
}

/// A moment of a film (FormatShareAtTime)
fn moment(seconds: i32) -> String {
    let (hours, minutes, seconds) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    match hours {
        0 => format!("{minutes}:{seconds:02}"),
        _ => format!("{hours}:{minutes:02}:{seconds:02}"),
    }
}

/// How much of a text stays when only so much of it `fits`: with three dots
/// at its end. Nothing if all of it does.
pub(super) fn cut_to(text: &str, fits: impl Fn(&str) -> bool) -> Option<String> {
    if fits(text) {
        return None;
    }
    let ends: Vec<usize> = text.char_indices().map(|(at, _)| at).collect();
    let with_dots = |end: usize| text[..end].trim_end().to_string() + "\u{2026}";
    // The dots are three bytes long: what is selected up to their end has to
    // be a part of the whole text too.
    let whole = |end: &usize| text.is_char_boundary(text[..*end].trim_end().len() + 3);
    let count = ends.partition_point(|end| fits(&with_dots(*end)));
    let end = ends[..count].iter().rev().find(|end| whole(end)).copied().unwrap_or(0);
    Some(with_dots(end))
}

impl Rustgram {
    /// What stands under the sign of what is seen only once (refreshTtlBadge).
    pub(super) fn viewer_once_tip(&self, shot: &Shot, window: &Window) -> Div {
        let out = self.shot_message(shot).is_some_and(|message| message.out);
        let key = match (shot.media.clip.is_some(), out) {
            (false, false) => "lng_ttl_photo_tooltip_in",
            (false, true) => "lng_ttl_photo_tooltip_out",
            (true, false) => "lng_ttl_video_tooltip_in",
            (true, true) => "lng_ttl_video_tooltip_out",
        };
        let name = self.chat(shot.chat).map(|chat| short_name(&chat.title));
        once_tip(key, &name.unwrap_or_default(), window).absolute().left_0().top(px(44. + 8.)) // ttlMediaBadgeSize
    }

    /// Asks for what the message of the shown one tells about it.
    pub(super) fn viewer_ask_more(&mut self, cx: &mut Context<Self>) {
        let client = self.client();
        let Some(viewer) = &mut self.viewer else { return };
        let shot = viewer.shot();
        let (of, kind, clip) = ((shot.chat, shot.message), shot.media.kind, shot.media.clip);
        if viewer.more.of == Some(of) {
            return;
        }
        viewer.more = More { of: Some(of), ..More::default() };
        if of.1 <= 0 {
            return;
        }
        let Some(client) = client else {
            viewer.more.stickers = kind == MediaKind::Gif || kind == MediaKind::Photo && of.1 % 4 != 2;
            if let (MediaKind::Video, Some(clip)) = (kind, clip) {
                viewer.more.qualities = Rc::new(crate::media::viewer_quality::made_up(clip.file));
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let Ok(enums::Message::Message(sent)) = functions::get_message(of.0, of.1, client).await else { return };
            let (stickers, others) = match sent.content {
                MessageContent::MessagePhoto(photo) => (photo.photo.has_stickers, Vec::new()),
                MessageContent::MessageVideo(film) => (film.video.has_stickers, film.alternative_videos),
                MessageContent::MessageAnimation(gif) => (gif.animation.has_stickers, Vec::new()),
                _ => return,
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(viewer) = this.viewer.as_mut().filter(|viewer| viewer.more.of == Some(of)) {
                    viewer.more.stickers = stickers;
                    viewer.more.qualities = Rc::new(crate::media::viewer_quality::of(others));
                    this.viewer_better(cx);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Who has a photo of a profile: the person or the group, whether it is
    /// one's own, and of a group whether its photo may be changed.
    fn viewer_whose(&self, chat: i64) -> (i64, bool, Option<bool>) {
        let known = self.chat(chat);
        let peer = known.map_or(chat, |chat| chat.peer);
        let group = known.filter(|chat| chat.kind != ChatKind::Private).map(|chat| chat.power.info);
        (peer, peer == self.me && group.is_none(), group)
    }

    /// What the menu offers for the shown one.
    pub(super) fn viewer_offers(&self, viewer: &Viewer, here: bool) -> Offers {
        let shot = viewer.shot();
        let picture = shot.media.kind == MediaKind::Photo;
        if shot.message < 0 && shot.chat != 0 {
            let (peer, mine, group) = self.viewer_whose(shot.chat);
            let [main, delete, report] = may_with(mine, group, shot.message == -1);
            return Offers { sticker: here, main, delete, report: report && peer != TELEGRAM, ..Offers::default() };
        }
        let rights = viewer.rights();
        let playing = self.playing.borrow();
        let film = playing.as_ref().filter(|p| shot.media.kind == MediaKind::Video && p.plays(shot.chat, shot.message));
        Offers {
            sticker: picture && here && rights.save && !shot.vanishes,
            stickers: viewer.more.stickers && !shot.vanishes,
            moment: film.filter(|_| rights.forward && !shot.vanishes).map(|film| moment(film.state.position as i32)),
            ad: Self::viewer_ad(viewer),
            ..Offers::default()
        }
    }

    /// Shows the picture of a link in a message, with the others of its album.
    pub fn view_page_pictures(&mut self, chat: i64, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.log_message(id).or_else(|| self.message(chat, id)) else { return };
        let Some(page) = &message.page else { return };
        let (title, date) = (message.sender.clone(), message.date);
        let first = page.picture.iter().map(|media| Shot { chat, message: id, title: title.clone(), date, ..loose(media) });
        // What may be done with the others is known only for the message.
        let kept = message.kept || self.is_file_kept(chat, id);
        let others = page.more.iter().filter(|_| !kept).map(|media| Shot { title: title.clone(), date, ..loose(media) });
        let shots = first.chain(others).collect();
        self.view(shots, id, window, cx);
    }

    /// Shows a picture of the article that is read, among all of its pictures.
    pub fn view_article_picture(&mut self, file: i32, window: &mut Window, cx: &mut Context<Self>) {
        let Some(article) = self.articles.last() else { return };
        self.view(article.pictures().map(loose).collect(), -(file as i64), window, cx);
    }

    /// Without an account the file of a picture comes after a moment.
    pub(super) fn view_file_comes(&mut self, (chat, message): (i64, i64), file: i32, cx: &mut Context<Self>) {
        if self.client().is_some() {
            // It goes to the list and to the folder, as any file that is
            // clicked. Where the user is asked about its place, and in a chat
            // that is protected, it is only looked at: the viewer asks for it
            // by itself.
            if !crate::media::save::asks() && !self.is_file_kept(chat, message) {
                if let Some(td) = &mut self.td {
                    td.wanted.insert(file);
                }
                self.download_listed((chat, message), file, None, cx);
            }
            return;
        }
        Rc::make_mut(&mut self.progress).insert(file, (3 << 18, 4 << 20));
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(3)).await;
            let _ = this.update(cx, |this, cx| {
                Rc::make_mut(&mut this.progress).remove(&file);
                if let Some(path) = this.files.get(&1).cloned() {
                    Rc::make_mut(&mut this.files).insert(file, path);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Lets the user choose who gets the film as it is from this moment on;
    /// it waits meanwhile (shareAtTime).
    pub(super) fn viewer_share_moment(&mut self, shot: &Shot, window: &mut Window, cx: &mut Context<Self>) {
        let Some(message) = self.shot_message(shot).cloned() else { return };
        let may_hide = self.viewer.as_ref().is_some_and(|viewer| viewer.rights().copy);
        let at = {
            let playing = self.playing.borrow();
            let Some(film) = playing.as_ref().filter(|p| p.plays(shot.chat, shot.message)) else { return };
            if !film.state.paused {
                film.toggle();
            }
            film.state.position as i32
        };
        self.viewer_make_way(window, cx);
        let parcel = Parcel { from: shot.chat, messages: vec![message], nameless: false, may_hide, at: Some(at) };
        self.ask_forward(parcel, window, cx);
    }

    /// Where the user is: what comes as an answer when this has changed opens
    /// nothing in front of what is done there.
    pub fn whereabouts(&self) -> impl PartialEq + use<> {
        let viewer = self.viewer.as_ref().map(|viewer| (viewer.born, viewer.at, viewer.shot().media.file));
        (self.selected, viewer, self.dialog.is_some(), crate::app::lock::on())
    }

    /// Shows the sets of the stickers that are on the photo or film (showAttachedStickers).
    pub(super) fn viewer_stickers(&mut self, file: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_make_way(window, cx);
        let Some(client) = self.client() else {
            let set = |(id, title, size): &(i64, &str, i32)| Attached {
                id: *id,
                title: title.to_string(),
                about: Pack::Stickers.count(*size),
                cover: 2,
                mine: *id == SETS[0].0,
            };
            return self.ask(Dialog::AttachedSets(SETS[..3].iter().map(set).collect()), window, cx);
        };
        let asked = self.whereabouts();
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::get_attached_sticker_sets(file, client).await;
            let found = found.map(|StickerSets::StickerSets(found)| found.sets);
            let only = match &found {
                Ok(sets) if sets.len() == 1 => Some(functions::get_sticker_set(sets[0].id, client).await),
                _ => None,
            };
            let _ = this.update_in(cx, |this, window, cx| {
                if this.whereabouts() != asked {
                    return;
                }
                match (only, found) {
                    (Some(Ok(StickerSet::StickerSet(set))), _) => this.present_set(set, window, cx),
                    (Some(Err(error)), _) | (None, Err(error)) => this.viewer_refused(error, cx),
                    (None, Ok(sets)) if sets.is_empty() => this.notify_user(t("lng_stickers_not_found").into(), cx),
                    (None, Ok(sets)) => {
                        let sets: Vec<_> = sets.iter().map(Attached::new).collect();
                        let covers: Vec<i32> = sets.iter().map(|set| set.cover).filter(|file| *file != 0).collect();
                        this.want_files(&covers, cx);
                        this.ask(Dialog::AttachedSets(sets), window, cx);
                    }
                }
            });
        })
        .detach();
    }

    /// StickersBox of the sets whose stickers are on a photo: a click opens one.
    pub fn attached_box(&self, sets: &[Attached], scale: f32, cx: &mut Context<Self>) -> Div {
        let row = |(at, set): (usize, &Attached)| {
            let (id, mine) = (set.id, set.mine);
            let (words, change) =
                if mine { ("lng_box_remove", Change::Remove) } else { ("lng_stickers_featured_add", Change::Add) };
            let cover = match self.files.get(&set.cover) {
                Some(path) => img(path.clone()).size_full().object_fit(ObjectFit::Contain),
                None => icon("menu_stickers", c("menuIconFg"), scale),
            };
            let button = round_button(("attached-add", at), t(words), mine).on_click(cx.listener(move |this, _, _, cx| {
                cx.stop_propagation();
                this.change_sets(vec![id], change, cx)
            }));
            let name = div().truncate().font_weight(FontWeight::SEMIBOLD).child(emoji::text(&set.title));
            let about = div().truncate().text_color(c("windowSubTextFg")).child(set.about.clone());
            div()
                .id(("attached-set", at))
                .px(px(24.))
                .py(px(8.))
                .flex()
                .items_center()
                .gap(px(14.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(div().flex_none().size(px(32.)).flex().items_center().justify_center().child(cover))
                .child(div().flex_1().min_w_0().child(name).child(about))
                .child(button)
                .on_click(cx.listener(move |this, _, window, cx| this.open_set_of(id, window, cx)))
        };
        let list = div().id("attached-sets").max_h(px(400.)).overflow_y_scroll();
        div().mx(px(-24.)).child(scrolled("attached-scroll", list.children(sets.iter().enumerate().map(row)), |bar| bar.solid().edges()))
    }

    fn viewer_refused(&mut self, error: types::Error, cx: &mut Context<Self>) {
        eprintln!("TDLib: {} {}", error.code, error.message);
        self.notify_user(say("own_it_did_not_work", &[("message", &error.message)]), cx);
    }

    /// Makes the shown photo of a profile the main one (lng_mediaview_set_userpic).
    pub(super) fn viewer_set_main(&mut self, shot: &Shot, cx: &mut Context<Self>) {
        let (peer, mine, _) = self.viewer_whose(shot.chat);
        let (chat, message, file) = (shot.chat, shot.message, shot.media.full);
        let Some(client) = self.client() else { return self.profile_photo_moves(chat, (message, file), true, cx) };
        let path = self.files.get(&file).map(|path| path.to_string_lossy().into_owned());
        cx.spawn(async move |this, cx| {
            let lacks = |words: &'static str| types::Error { code: 404, message: t(words).into() };
            let photo = match mine {
                true => own_photo(peer, message, file, client).await.and_then(|found| {
                    let chat_photo_id = found.ok_or_else(|| lacks("own_the_file_was_not"))?;
                    Ok(InputChatPhoto::Previous(types::InputChatPhotoPrevious { chat_photo_id }))
                }),
                false => path.ok_or_else(|| lacks("own_file_loading")).map(|path| {
                    let photo = InputFile::Local(types::InputFileLocal { path });
                    InputChatPhoto::Static(types::InputChatPhotoStatic { photo })
                }),
            };
            let done = match (photo, mine) {
                (Err(error), _) => Err(error),
                (Ok(photo), true) => functions::set_profile_photo(photo, false, client).await,
                (Ok(photo), false) => functions::set_chat_photo(peer, Some(photo), client).await,
            };
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.profile_photo_moves(chat, (message, file), true, cx),
                Err(error) => this.viewer_refused(error, cx),
            });
        })
        .detach();
    }

    /// Deletes a photo of a profile, once that is confirmed.
    fn viewer_delete_photo(&mut self, shot: &Shot, cx: &mut Context<Self>) {
        let (peer, mine, _) = self.viewer_whose(shot.chat);
        let (chat, message, file) = (shot.chat, shot.message, shot.media.full);
        let Some(client) = self.client() else { return self.profile_photo_moves(chat, (message, file), false, cx) };
        cx.spawn(async move |this, cx| {
            let done = match mine {
                true => match own_photo(peer, message, file, client).await {
                    Ok(Some(id)) => functions::delete_profile_photo(id, client).await,
                    // It is not there any more.
                    Ok(None) => Ok(()),
                    Err(error) => Err(error),
                },
                false => functions::set_chat_photo(peer, None, client).await,
            };
            let _ = this.update(cx, |this, cx| match done {
                Ok(()) => this.profile_photo_moves(chat, (message, file), false, cx),
                Err(error) => this.viewer_refused(error, cx),
            });
        })
        .detach();
    }

    /// Asks whether the shown photo of a profile is to go (deleteMedia).
    pub(super) fn viewer_ask_delete_photo(&mut self, shot: Shot, window: &mut Window, cx: &mut Context<Self>) {
        self.viewer_make_way(window, cx);
        self.close_viewer(window, cx);
        self.ask_plainly(
            ("lng_delete_photo_sure", "lng_box_delete"),
            move |this, _, cx| this.viewer_delete_photo(&shot, cx),
            window,
            cx,
        );
    }

    /// More photos of a profile have come: those that are leafed through go
    /// on with them. Returns whether they are still leafed through.
    pub fn viewer_adds_photos(&mut self, chat: i64, more: Vec<Shot>) -> bool {
        // They were opened anew if these are there already: that asks for its own.
        let follow = |viewer: &&mut Viewer| {
            let (last, next) = (viewer.shots.last(), more.first());
            last.zip(next).is_none_or(|(last, next)| next.message < last.message)
        };
        let viewer = self.viewer.as_mut().filter(|viewer| viewer.shot().chat == chat && viewer.shot().message < 0);
        let Some(viewer) = viewer.filter(follow) else { return false };
        let mut all = viewer.shots.to_vec();
        all.extend(more);
        viewer.shots = Rc::new(all);
        true
    }

    /// A photo has become the first of its profile, or has gone from there:
    /// they are numbered by their places.
    fn profile_photo_moves(&mut self, chat: i64, photo: (i64, i32), first: bool, cx: &mut Context<Self>) {
        self.notify_user(t(if first { "own_photo_is_main" } else { "own_photo_is_deleted" }).into(), cx);
        if let Some(profile) = self.profile.as_mut().filter(|profile| [profile.peer, profile.user].contains(&chat)) {
            reorder(&mut profile.photos, photo, first, 0);
        }
        // What is leafed through now has the old places, also without an open
        // profile: by its place a photo is the main one there. The only photo
        // is deleted after its viewer has closed.
        let viewer = self.viewer.as_mut().filter(|viewer| viewer.shot().chat == chat && viewer.shot().message < 0);
        if let Some(viewer) = viewer.filter(|viewer| first || viewer.shots.len() > 1) {
            viewer.at = reorder(Rc::make_mut(&mut viewer.shots), photo, first, viewer.at);
            self.viewer_index();
            self.viewer_strip_moved(cx);
        }
        cx.notify();
    }

    /// Complains about the shown photo of a profile (ReportProfilePhotoBox).
    pub(super) fn viewer_report_photo(&mut self, shot: &Shot, window: &mut Window, cx: &mut Context<Self>) {
        let (chat, file) = (shot.chat, shot.media.full);
        let title = match self.chat(chat).map(|chat| chat.kind) {
            Some(ChatKind::Group) => "lng_report_group_photo_title",
            Some(ChatKind::Channel) => "lng_report_channel_photo_title",
            _ => "lng_report_profile_photo_title",
        };
        self.viewer_make_way(window, cx);
        self.report_photo(chat, file, t(title), window, cx);
    }

    /// The photo as it is shown now, turned and mirrored, for a new sticker.
    pub(super) fn viewer_make_sticker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.shot_file() else { return };
        let Some(viewer) = &self.viewer else { return };
        let look = (viewer.turns(), viewer.flip);
        self.viewer_make_way(window, cx);
        self.sticker_of_picture(path, look, window, cx);
    }

    /// The box of the question that is shown, if it is about nothing else.
    pub(super) fn ask_plainly(
        &mut self,
        (words, act): (&'static str, &'static str),
        then: impl Fn(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let asked = crate::media::record_bar::Discard::plain(words, act, then);
        self.ask(Dialog::Discard(asked), window, cx);
    }
}

/// The photos of a made-up profile, each turned into another one by its shape
pub fn made_up_photos(chat: i64, title: &str) -> Vec<Shot> {
    let shot = |(at, kind): (i64, MediaKind)| Shot {
        vanishes: false,
        chat,
        message: -at - 1,
        title: title.to_string(),
        date: crate::telegram::model::now() - at * 40 * 86400,
        caption: String::new(),
        media: Media { kind: MediaKind::Photo, clip: None, motion: None, ..demo_media(kind) },
    };
    let kinds = [MediaKind::Photo, MediaKind::Video, MediaKind::Sticker];
    (0..).zip(kinds).map(shot).collect()
}

/// A picture of a page, which belongs to no chat and to no message. It is
/// known by its file.
fn loose(media: &Media) -> Shot {
    Shot {
        chat: 0,
        message: -(media.full as i64),
        title: String::new(),
        date: 0,
        caption: String::new(),
        media: media.clone(),
        vanishes: false,
    }
}

/// The number of one of the user's own photos. Its place in the list may have
/// changed since it was loaded, so it is known by its file. There is none
/// only when Telegram has told so.
async fn own_photo(user: i64, message: i64, file: i32, client: i32) -> Result<Option<i64>, types::Error> {
    let same = |photo: &&types::ChatPhoto| photo.sizes.iter().any(|size| size.photo.id == file);
    // Near its old place first, and then everywhere
    let (mut from, mut near) = ((-message - 1 - 10).max(0) as i32, true);
    loop {
        let ChatPhotos::ChatPhotos(found) = functions::get_user_profile_photos(user, from, 50, client).await?;
        let photo = found.photos.iter().find(same).map(|photo| photo.id);
        if photo.is_some() || !near && found.photos.is_empty() {
            return Ok(photo);
        }
        from = if near { 0 } else { from + found.photos.len() as i32 };
        near = false;
    }
}

/// Puts a photo at the front, or takes it out, and numbers all of them anew.
/// Its place may be another one than when that was asked for, its file is not.
/// Returns where the one at `shown` is then, or what has come in its place.
fn reorder(photos: &mut Vec<Shot>, (message, file): (i64, i32), first: bool, shown: usize) -> usize {
    let same = |shot: &Shot| shot.media.full == file;
    let there = photos.iter().position(|shot| shot.message == message && same(shot));
    let Some(from) = there.or_else(|| photos.iter().position(same)) else { return shown };
    let photo = photos.remove(from);
    if first {
        photos.insert(0, photo);
    }
    for (at, shot) in photos.iter_mut().enumerate() {
        shot.message = -(at as i64) - 1;
    }
    match first {
        true if shown == from => 0,
        true if shown < from => shown + 1,
        false if shown > from => shown - 1,
        _ => shown.min(photos.len().saturating_sub(1)),
    }
}

/// The words of the entry that sends a film from a moment on
pub(super) fn moment_words(at: &str) -> String {
    tf("lng_mediaview_share_at_time", &[("time", at)])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_caption_that_is_too_long_ends_with_dots() {
        // Ten letters fit.
        let fits = |text: &str| text.chars().count() <= 10;
        assert_eq!(cut_to("short", fits), None);
        assert_eq!(cut_to("one two three four", fits).unwrap(), "one two t\u{2026}");
        // No space before the dots
        assert_eq!(cut_to("123456789 and more", fits).unwrap(), "123456789\u{2026}");
        // What is selected up to the end of the dots can still be copied.
        let text = "Горы, море и солнце на краю земли";
        let cut = cut_to(text, fits).unwrap();
        assert!(cut.ends_with('\u{2026}') && cut.chars().count() <= 10);
        assert!(text.get(..cut.len()).is_some());
        assert_eq!(cut_to("text", |_| false).unwrap(), "\u{2026}");
    }

    #[test]
    fn photos_of_profiles_allow_what_telegram_does() {
        // One's own: the first is the main one already.
        assert_eq!(may_with(true, None, true), [false, true, false]);
        assert_eq!(may_with(true, None, false), [true, true, false]);
        // Somebody else's can only be complained about.
        assert_eq!(may_with(false, None, true), [false, false, true]);
        assert_eq!(may_with(false, Some(false), false), [false, false, true]);
        // Who may change a group takes its photo away or an old one back.
        assert_eq!(may_with(false, Some(true), true), [false, true, false]);
        assert_eq!(may_with(false, Some(true), false), [true, false, false]);
    }

    #[test]
    fn photos_are_numbered_by_their_places() {
        let shot = |message: i64| Shot {
            chat: 1,
            message,
            title: message.to_string(),
            date: 0,
            caption: String::new(),
            media: Media { full: -message as i32 * 10, ..demo_media(MediaKind::Photo) },
            vanishes: false,
        };
        let look = |photos: &[Shot]| photos.iter().map(|shot| (shot.message, shot.title.clone())).collect::<Vec<_>>();
        let mut photos = vec![shot(-1), shot(-2), shot(-3)];
        // The one that is shown stays so, wherever it goes.
        let place = |message, first, shown| reorder(&mut photos.clone(), (message, -message as i32 * 10), first, shown);
        assert_eq!([0, 1, 2].map(|shown| place(-2, true, shown)), [1, 0, 2]);
        assert_eq!([0, 1, 2].map(|shown| place(-2, false, shown)), [0, 1, 1]);
        assert_eq!(place(-3, false, 2), 1);
        assert_eq!(reorder(&mut photos, (-3, 30), true, 2), 0);
        assert_eq!(look(&photos), [(-1, "-3".into()), (-2, "-1".into()), (-3, "-2".into())]);
        // It was the first when that was asked for, and is known by its file.
        reorder(&mut photos, (-1, 10), false, 0);
        assert_eq!(look(&photos), [(-1, "-3".into()), (-2, "-2".into())]);
        assert_eq!((reorder(&mut photos, (-1, 90), false, 1), photos.len()), (1, 2));
    }

    #[test]
    fn moments_are_written_as_telegram_writes_them() {
        assert_eq!([0, 65, 3725].map(moment), ["0:00", "1:05", "1:02:05"]);
    }
}
