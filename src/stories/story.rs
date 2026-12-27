//! Stories: the strip above the chats and watching them on the whole screen.
//! Sizes are dialogsStoriesFull's and those of media_view.style.

use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::input::TextInput,
    messages::interact::story_time,
    telegram::model::{self, Media, MediaKind},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, Context, Div, Focusable, FontWeight, KeyDownEvent, MouseButton, ObjectFit,
    Stateful, Window, div, img, linear_color_stop, linear_gradient, prelude::*, px,
};
use std::time::{Duration, Instant};

const PHOTO_TIME: Duration = Duration::from_secs(5);
const TICK: Duration = Duration::from_millis(33);

/// Everyone's stories that can be watched.
#[derive(Clone, Debug, PartialEq)]
pub struct Stories {
    pub chat: i64,
    pub order: i64,
    /// Stories up to this one have been watched.
    pub read: i32,
    pub ids: Vec<i32>,
}

impl Stories {
    pub fn unread(&self) -> bool {
        self.ids.last().is_some_and(|last| *last > self.read)
    }

    /// The first one that has not been watched, or the very first.
    fn start(&self) -> usize {
        self.ids.iter().position(|id| *id > self.read).unwrap_or(0)
    }
}

/// One story once it is known what is in it.
#[derive(Clone, Debug)]
pub struct Story {
    pub date: i64,
    /// Nothing when this kind is not supported
    pub media: Option<Media>,
    pub caption: String,
    pub liked: bool,
    pub can_reply: bool,
    /// Who may see it, if the user may change that
    pub audience: Option<tdlib_rs::enums::StoryPrivacySettings>,
    /// Whether it stays in the profile, if the user may change that
    pub kept: Option<bool>,
    /// Whether the caption is without formatting, if the user may change it
    pub edit: Option<bool>,
}

#[derive(Clone)]
pub struct Watching {
    /// People and their stories, as of the start
    all: Vec<Stories>,
    who: usize,
    at: usize,
    story: Option<Story>,
    /// How long the current photo has been shown
    spent: Duration,
    paused: bool,
    /// The film has begun; when it is gone, it is over.
    began: bool,
    restore: bool,
}

/// Stories are played like messages, under numbers that no message has.
fn message(id: i32) -> i64 {
    -(1 << 40) - id as i64
}

impl Watching {
    fn now(&self) -> (i64, i32) {
        let stories = &self.all[self.who];
        (stories.chat, stories.ids[self.at])
    }

    pub fn caption(&self) -> Option<String> {
        self.story.as_ref().map(|story| story.caption.clone())
    }

    pub fn kept(&mut self, id: i32, keep: bool) {
        if self.now().1 == id
            && let Some(story) = &mut self.story
        {
            story.kept = Some(keep);
        }
    }

    pub fn shows(&self, chat: i64, id: i64) -> bool {
        let (owner, story) = self.now();
        owner == chat && message(story) == id
    }
}

/// The place of the story `step` further, going on to other people.
fn step(all: &[Stories], who: usize, at: usize, step: isize) -> Option<(usize, usize)> {
    if let Some(at) = at.checked_add_signed(step).filter(|at| *at < all[who].ids.len()) {
        return Some((who, at));
    }
    let who = who.checked_add_signed(step).filter(|who| *who < all.len())?;
    Some((who, all[who].start()))
}

/// What a message with a story shows of it: a still picture, opened by a click.
pub struct Shared {
    media: Option<Media>,
    text: String,
}

impl Shared {
    fn new(story: Option<&tdlib_rs::types::Story>) -> Self {
        let Some(story) = story else {
            return Self { media: None, text: "История больше недоступна".into() };
        };
        let media = crate::telegram::requests::story_media(&story.content).map(|media| Media {
            kind: MediaKind::Photo,
            label: "История".into(),
            clip: None,
            ..media
        });
        let text = match media.is_some() {
            true => story.caption.text.clone(),
            false => "Пересланная история".into(),
        };
        Self { media, text }
    }
}

impl Rustgram {
    /// Finds out what is in a story that a message passes on.
    pub fn want_shared_story(&mut self, chat: i64, id: i32, cx: &mut Context<Self>) {
        let key = (chat, id);
        self.put_shared_story(key, cx);
        if self.shared.contains_key(&key) {
            return;
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let found = tdlib_rs::functions::get_story(chat, id, false, client).await;
            let story = match &found {
                Ok(tdlib_rs::enums::Story::Story(story)) => Some(story),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    None
                }
            };
            let shared = Shared::new(story);
            let _ = this.update(cx, |this, cx| {
                this.shared.insert(key, shared);
                this.put_shared_story(key, cx);
                this.refresh();
                cx.notify();
            });
        })
        .detach();
    }

    fn put_shared_story(&mut self, key: (i64, i32), cx: &mut Context<Self>) {
        let Some(shared) = self.shared.get(&key) else { return };
        let owner = self.chat(key.0).map(|chat| chat.title.clone());
        let (media, text) = (shared.media.clone(), shared.text.clone());
        for chat in &mut self.chats {
            for message in chat.messages.iter_mut().chain(chat.last.as_mut()) {
                if message.story == Some(key) {
                    (message.media, message.text) = (media.clone(), text.clone());
                    if let Some(name) = owner.clone() {
                        message.origin = Some(model::Origin { id: key.0, name });
                    }
                }
            }
        }
        if let Some(media) = media.filter(|media| media.file != 0 && !self.layout.no_photos) {
            self.want_files(&[media.file], cx);
        }
    }

    pub fn watch_shared(&mut self, (chat, id): (i64, i32), window: &mut Window, cx: &mut Context<Self>) {
        let all = vec![Stories { chat, order: 1, read: 0, ids: vec![id] }];
        self.watch_all(all, 0, 0, window, cx);
    }

    /// Puts someone's stories in their place, newest people first.
    pub fn place_stories(&mut self, stories: Stories) {
        self.stories.retain(|old| old.chat != stories.chat);
        if stories.order != 0 && !stories.ids.is_empty() {
            self.stories.push(stories);
        }
        self.stories.sort_by_key(|s| std::cmp::Reverse((s.unread(), s.order, s.chat)));
    }

    /// Whether someone has stories, and then whether there are new ones.
    pub fn story_state(&self, chat: i64) -> Option<bool> {
        self.stories.iter().find(|s| s.chat == chat).map(Stories::unread)
    }

    pub fn watch(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let all = self.stories.clone();
        let Some(who) = all.iter().position(|s| s.chat == chat) else { return };
        let at = all[who].start();
        self.watch_all(all, who, at, window, cx);
    }

    pub fn watch_all(
        &mut self,
        all: Vec<Stories>,
        who: usize,
        at: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let again = all.clone();
        if self.record_first(window, cx, move |this, window, cx| this.watch_all(again.clone(), who, at, window, cx)) {
            return;
        }
        self.stop_playing(cx);
        self.cancel_recording(cx);
        self.menu = None;
        self.drawer = false;
        let restore = self.story.as_ref().map_or(!window.is_fullscreen(), |story| story.restore);
        if !window.is_fullscreen() {
            crate::app::hidden::toggle_fullscreen(window);
        }
        self.story = Some(Watching {
            all,
            who,
            at,
            story: None,
            spent: Duration::ZERO,
            paused: false,
            began: false,
            restore,
        });
        window.focus(&self.viewer_focus, cx);
        self.show_story(cx);
        self.story_number += 1;
        let number = self.story_number;
        cx.spawn_in(window, async move |this, cx| {
            let mut last = Instant::now();
            loop {
                cx.background_executor().timer(TICK).await;
                let passed = last.elapsed();
                last = Instant::now();
                let goes_on = this.update_in(cx, |this, window, cx| {
                    this.story_number == number && this.tick_story(passed, window, cx)
                });
                if !goes_on.unwrap_or(false) {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn close_story(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(story) = self.story.take() else { return };
        let (chat, id) = story.now();
        self.leave_story(chat, id, cx);
        self.stop_playing(cx);
        self.story_reply.update(cx, |input, cx| input.set("", cx));
        if story.restore && window.is_fullscreen() {
            crate::app::hidden::toggle_fullscreen(window);
        }
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    /// Asks for the current story.
    fn show_story(&mut self, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        watching.story = None;
        watching.spent = Duration::ZERO;
        (watching.paused, watching.began) = (false, false);
        let (chat, id) = watching.now();
        self.stop_playing(cx);
        self.story_reply.update(cx, |input, cx| input.set("", cx));
        if self.td.is_some() {
            self.load_story(chat, id, cx);
        } else {
            let kind = if id % 2 == 0 { MediaKind::Video } else { MediaKind::Photo };
            let story = Story {
                date: model::now() - 60 * id as i64,
                media: Some(model::demo_media(kind)),
                caption: if id % 2 == 0 { "Проверяю видео 🎬".into() } else { "Закат 🌅".into() },
                liked: false,
                can_reply: true,
                audience: (chat == self.me)
                    .then(|| crate::stories::post::audience(crate::stories::post::Who::Contacts, None)),
                kept: (chat == self.me).then_some(id % 2 == 0),
                edit: (chat == self.me).then_some(true),
            };
            self.story_loaded(chat, id, story, cx);
        }
        cx.notify();
    }

    pub fn story_loaded(&mut self, chat: i64, id: i32, story: Story, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        if watching.now() != (chat, id) {
            return;
        }
        let media = story.media.clone();
        watching.story = Some(story);
        // Watched from now on.
        if let Some(stories) = self.stories.iter_mut().find(|s| s.chat == chat) {
            stories.read = stories.read.max(id);
        }
        if let Some(media) = media {
            match media.clip {
                Some(clip) if self.files.contains_key(&clip.file) => {
                    self.start_playing(chat, message(id), clip.file, cx)
                }
                Some(clip) => self.download_and(clip.file, Some((chat, message(id))), cx),
                None => self.want_files(&[media.file], cx),
            }
        }
        cx.notify();
    }

    fn leaf_story(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        let (chat, id) = watching.now();
        match step(&watching.all, watching.who, watching.at, by) {
            Some((who, at)) => {
                (watching.who, watching.at) = (who, at);
                self.leave_story(chat, id, cx);
                self.show_story(cx);
            }
            // After the last one there is nothing more to see.
            None if by > 0 => self.close_story(window, cx),
            None => self.show_story(cx),
        }
    }

    /// Moves the time on. False when nothing is watched any more.
    fn tick_story(&mut self, passed: Duration, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let writing = self.story_reply.read(cx).focus_handle(cx).is_focused(window);
        let Some(watching) = &mut self.story else { return false };
        let Some(story) = &watching.story else { return true };
        let still = watching.paused || writing;
        let (chat, id) = watching.now();
        let over = match &story.media {
            Some(media) if media.clip.is_some() => {
                let playing = self.playing.borrow();
                let player = playing.as_ref().filter(|p| p.plays(chat, message(id)));
                if let Some(player) = player {
                    watching.began = true;
                    if player.state.paused != still && player.state.duration > 0. {
                        player.toggle();
                    }
                }
                watching.began && player.is_none()
            }
            media => {
                // The time of a photo starts when it can be seen.
                let seen = media.as_ref().is_none_or(|media| self.files.contains_key(&media.file));
                if seen && !still {
                    watching.spent += passed;
                    cx.notify();
                }
                watching.spent >= PHOTO_TIME
            }
        };
        if over {
            self.leaf_story(1, window, cx);
        }
        self.story.is_some()
    }

    /// Returns whether the key was meant for the stories.
    pub fn story_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.story.is_none() {
            return false;
        }
        let writing = self.story_reply.read(cx).focus_handle(cx).is_focused(window);
        match event.keystroke.key.as_str() {
            "escape" if writing => window.focus(&self.viewer_focus, cx),
            "escape" => self.close_story(window, cx),
            _ if writing => return false,
            "left" => self.leaf_story(-1, window, cx),
            "right" => self.leaf_story(1, window, cx),
            "space" => self.pause_story(cx),
            // A letter begins an answer: media_stories_controller.cpp.
            _ => self.story_type(&event.keystroke, window, cx),
        }
        cx.notify();
        true
    }

    /// What is typed while a story is watched goes to the field for an answer.
    fn story_type(&mut self, keystroke: &gpui::Keystroke, window: &mut Window, cx: &mut Context<Self>) {
        let story = self.story.as_ref().and_then(|watching| watching.story.as_ref());
        let own = self.story.as_ref().is_some_and(|watching| watching.now().0 == self.me);
        let field = story.is_some_and(|story| story.can_reply) && !own;
        if let Some(text) = crate::app::keys::typed(keystroke).filter(|_| field) {
            window.focus(&self.story_reply.focus_handle(cx), cx);
            self.story_reply.update(cx, |input, cx| input.insert(text, window, cx));
        }
    }

    fn pause_story(&mut self, cx: &mut Context<Self>) {
        if let Some(watching) = &mut self.story {
            watching.paused = !watching.paused;
            cx.notify();
        }
    }

    fn like_story(&mut self, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        let (chat, id) = watching.now();
        let Some(story) = &mut watching.story else { return };
        story.liked = !story.liked;
        let liked = story.liked;
        self.send_story_like(chat, id, liked, cx);
        cx.notify();
    }

    pub fn answer_story(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((chat, id)) = self.story.as_ref().map(Watching::now) else { return };
        let text = self.story_reply.update(cx, |input, cx| input.take(cx)).trim().to_string();
        window.focus(&self.viewer_focus, cx);
        if text.is_empty() {
            return;
        }
        if self.td.is_some() {
            self.send_story_answer(chat, id, text, cx);
        } else {
            self.add_demo_message(chat, text, None, None, None);
            self.notify_user("Ответ отправлен".into(), cx);
        }
    }

    /// A photo with a ring that tells whether there is something new.
    pub fn ringed(&self, chat: i64, size: f32, back: gpui::Hsla) -> Div {
        let (title, photo) = self
            .chat(chat)
            .map(|chat| (chat.title.clone(), chat.photo.clone()))
            .unwrap_or_default();
        let unread = self.story_state(chat).unwrap_or(false);
        let (line, color) =
            if unread { (2., c("windowBgActive")) } else { (1., c("windowSubTextFg")) };
        div()
            .flex_none()
            .size(px(size))
            .rounded_full()
            .bg(back)
            .border(px(line))
            .border_color(color)
            .p(px(4. - line))
            .child(avatar(chat, &title, photo.as_ref(), size - 8.))
    }

    /// How wide the small photos in the search field are together: left,
    /// photoLeft, photo and shift
    pub fn stories_small_width(&self) -> f32 {
        2. * (4. + 4.) + 21. + self.stories.len().clamp(1, 3) as f32 * 16. - 16.
    }

    /// dialogsStories: up to three small photos at the end of the search field
    /// (kSmallThumbsShown), and how much room they take. New stories have a
    /// ring, the others are pale. A click shows the stories large.
    pub fn story_strip_small(
        &self,
        back: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> Option<(Stateful<Div>, f32)> {
        let count = self.stories.len().min(3);
        if count == 0 {
            return None;
        }
        let width = self.stories_small_width();
        let photos = self.stories.iter().take(count).enumerate().map(|(at, stories)| {
            let id = stories.chat;
            let (title, photo) = self
                .chat(id)
                .map(|chat| (chat.title.clone(), chat.photo.clone()))
                .unwrap_or_default();
            let unread = stories.unread();
            // The ground shows between the photo, its ring and the next photo.
            div()
                .absolute()
                .left(px(8. + at as f32 * 16. - 4.5))
                .top(px(4. - 4.5))
                .size(px(30.))
                .rounded_full()
                .bg(back)
                .p(px(1.5))
                .child(
                    div()
                        .size_full()
                        .rounded_full()
                        .when(unread, |el| el.border(px(1.5)).border_color(c("windowBgActive"))) // lineTwice
                        .p(px(if unread { 1.5 } else { 3. }))
                        .child(avatar(id, &title, photo.as_ref(), 21.).when(!unread, |el| el.opacity(0.6))),
                )
        });
        // The first one lies on top.
        let mut photos: Vec<Div> = photos.collect();
        photos.reverse();
        let strip = div()
            .id("stories-small")
            .absolute()
            .right(px(-2.))
            .top(px(1.)) // in the middle of the field, inside its line
            .w(px(width))
            .h(px(29.))
            .cursor_pointer()
            .children(photos)
            .on_click(cx.listener(|this, _, _, cx| {
                this.chat_list.stories_open = true;
                this.list_glide(0.);
                cx.notify();
            }));
        Some((strip, width))
    }

    /// The strip above the chats.
    pub fn story_strip(&self, scale: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        if self.stories.is_empty() {
            return None;
        }
        let items = self.stories.iter().map(|stories| {
            let id = stories.chat;
            let title = self.chat(id).map(|chat| chat.title.clone()).unwrap_or_default();
            let title = if id == self.me { "Моя история".to_string() } else { title };
            let name = title.split_whitespace().next().unwrap_or_default().to_string();
            div()
                .id(("story", id as u64))
                .flex_none()
                .w(px(62.)) // photoLeft + photo + photoLeft
                .h_full()
                .pt(px(5.))
                .flex()
                .flex_col()
                .items_center()
                .cursor_pointer()
                .child(self.ringed(id, 50., c("dialogsBg")))
                .child(
                    div()
                        .mt(px(1.))
                        .max_w(px(58.))
                        .truncate()
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(c(if stories.unread() { "dialogsNameFg" } else { "dialogsTextFg" }))
                        .child(emoji::text(&name)),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.watch(id, window, cx)))
        });
        let items: Vec<_> = items.collect();
        let new = div()
            .id("new-story")
            .flex_none()
            .w(px(62.))
            .h_full()
            .pt(px(5.))
            .flex()
            .flex_col()
            .items_center()
            .cursor_pointer()
            .child(
                div()
                    .size(px(50.))
                    .rounded_full()
                    .bg(c("windowBgOver"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("menu_add", c("windowActiveTextFg"), scale)),
            )
            .child(
                div()
                    .mt(px(1.))
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .text_color(c("dialogsTextFg"))
                    .child("Добавить"),
            )
            .on_click(cx.listener(|this, _, window, cx| this.new_story(window, cx)));
        let new = crate::kit::tooltip::tip(new, crate::kit::lang::t("lng_story_add_button"));
        Some(
            div()
                .id("stories")
                .flex_none()
                .h(px(77.))
                .px(px(4.))
                .flex()
                .overflow_x_scroll()
                .child(new)
                .children(items),
        )
    }

    pub fn render_story(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let watching = self.story.as_ref()?;
        let scale = window.scale_factor();
        let view = window.viewport_size();
        let (vw, vh) = (view.width.as_f32(), view.height.as_f32());
        // storiesMaxSize 540x960, with the field below
        let h = (vh - 90.).min(960.).min(vw * 16. / 9.).max(200.);
        let w = (h * 9. / 16.).round();
        let (left, top) = ((vw - w) / 2., ((vh - h - 60.) / 2.).max(8.));
        let (chat, id) = watching.now();
        let stories = &watching.all[watching.who];
        let mine = self.people.get(&chat).filter(|_| chat == self.me);
        let title = mine.map_or_else(|| self.chat_name(chat), |me| me.name.clone());
        let photo = match mine {
            Some(me) => self.files.get(&me.photo).cloned(),
            None => self.chat(chat).and_then(|chat| chat.photo.clone()),
        };
        let story = watching.story.as_ref();
        let media = story.and_then(|story| story.media.as_ref());

        let mut playing = self.playing.borrow_mut();
        let player = playing.as_mut().filter(|p| p.plays(chat, message(id)));
        let (frame, progress) = match player {
            Some(player) => {
                player.resize((w * scale, h * scale));
                (player.shown.clone(), player.progress())
            }
            None => (None, watching.spent.as_secs_f32() / PHOTO_TIME.as_secs_f32()),
        };
        drop(playing);
        let picture = frame.map(img).or_else(|| Some(img(self.files.get(&media?.file)?.clone())));
        let transfer = media.and_then(|media| {
            let file = media.clip.map_or(media.file, |clip| clip.file);
            self.progress.get(&file).filter(|_| !self.files.contains_key(&file))
        });
        let layer = |image: gpui::Img, fit| {
            image.absolute().left_0().top_0().size_full().rounded(px(8.)).object_fit(fit)
        };
        let note = match story {
            Some(Story { media: None, .. }) => Some("Эту историю пока нельзя показать".to_string()),
            None => Some("Загрузка...".into()),
            _ => transfer.map(|(done, total)| model::transferred(*done, *total)),
        };

        // storiesSliderMargin, storiesSliderSkip and storiesSliderWidth
        // A long album is shown in parts, or the bars would vanish.
        let first = watching.at / 60 * 60;
        let count = stories.ids.len().min(first + 60) - first;
        let bars = div().absolute().left(px(8.)).right(px(8.)).top(px(7.)).flex().gap(px(if count > 40 { 1. } else { 4. })).children(
            (first..first + count).map(|i| {
                let part = match i.cmp(&watching.at) {
                    std::cmp::Ordering::Less => 1.,
                    std::cmp::Ordering::Equal => progress.clamp(0., 1.),
                    std::cmp::Ordering::Greater => 0.,
                };
                let color = c("mediaviewControlFg");
                div().flex_1().h(px(2.)).rounded(px(1.)).bg(color.opacity(0.35)).child(
                    div().h_full().w(gpui::relative(part)).rounded(px(1.)).bg(color),
                )
            }),
        );
        let shade = |up: bool| {
            let (dark, clear) = (gpui::black().opacity(0.55), gpui::black().opacity(0.));
            let (from, to) = if up { (dark, clear) } else { (clear, dark) };
            div()
                .absolute()
                .left_0()
                .right_0()
                .bg(linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.)))
        };
        let control = |id: &'static str, name: &'static str| {
            div()
                .id(id)
                .size(px(48.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .opacity(0.8)
                .hover(|s| s.opacity(1.))
                .child(icon(name, c("mediaviewControlFg"), scale))
        };
        let zone = |id: &'static str| div().id(id).absolute().top(px(60.)).bottom(px(0.));
        let caption = story.map(|story| story.caption.clone()).filter(|text| !text.is_empty());
        let paused = watching.paused;
        let page = div()
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .rounded(px(8.)) // storiesRadius
            .overflow_hidden()
            .bg(c("mediaviewVideoBg"))
            .children(
                media
                    .and_then(|media| media.preview.clone())
                    .map(|preview| layer(img(preview), ObjectFit::Cover)),
            )
            .children(picture.map(|picture| layer(picture, ObjectFit::Contain)))
            .child(shade(true).top_0().h(px(100.)))
            .when(caption.is_some(), |el| el.child(shade(false).bottom_0().h(px(140.))))
            .children(note.map(|note| {
                div().absolute().inset_0().flex().items_center().justify_center().child(
                    div()
                        .px(px(12.))
                        .py(px(5.))
                        .rounded(px(14.))
                        .bg(c("radialBg"))
                        .child(note),
                )
            }))
            .child(
                zone("story-back")
                    .left_0()
                    .w(px(w / 3.))
                    .on_click(cx.listener(|this, _, window, cx| this.leaf_story(-1, window, cx))),
            )
            .child(
                zone("story-on")
                    .right_0()
                    .w(px(w * 2. / 3.))
                    .on_click(cx.listener(|this, _, window, cx| this.leaf_story(1, window, cx))),
            )
            .child(bars)
            .child(
                // storiesHeaderMargin and the positions in it
                div()
                    .id("story-owner")
                    .absolute()
                    .left(px(12.))
                    .top(px(17.))
                    .right(px(130.))
                    .flex()
                    .gap(px(10.))
                    .cursor_pointer()
                    .child(avatar(chat, &title, photo.as_ref(), 36.))
                    .child(
                        div()
                            .min_w_0()
                            .child(
                                div()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(emoji::text(&title)),
                            )
                            .child(
                                div()
                                    .opacity(0.7)
                                    .children(story.map(|story| story_time(story.date))),
                            ),
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.close_story(window, cx);
                        this.open_peer(chat, window, cx);
                    })),
            )
            .child(
                div()
                    .absolute()
                    .right(px(4.))
                    .top(px(12.))
                    .flex()
                    .child(
                        control(
                            "story-pause",
                            if paused { "player_player_play" } else { "player_player_pause" },
                        )
                        .w(px(40.))
                        .on_click(cx.listener(|this, _, _, cx| this.pause_story(cx))),
                    )
                    .when(chat == self.me, |el| {
                        el.child(control("story-viewers", "history_views").w(px(40.)).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.close_story(window, cx);
                                this.ask_viewers(id, window, cx);
                            }),
                        ))
                        .children(story.and_then(|story| story.audience.clone()).map(|now| {
                            control("story-audience", "menu_lock").w(px(40.)).on_click(cx.listener(
                                move |this, _, window, cx| {
                                    this.close_story(window, cx);
                                    this.ask(Dialog::Audience { id, now: now.clone() }, window, cx);
                                },
                            ))
                        }))
                        .child(control("story-delete", "menu_delete").w(px(40.)).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.close_story(window, cx);
                                this.ask(Dialog::DeleteStory { id }, window, cx);
                            }),
                        ))
                    })
                    .when(chat != self.me && story.is_some(), |el| {
                        el.child(control("story-report", "menu_report").w(px(40.)).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.close_story(window, cx);
                                this.report(chat, vec![], id, String::new(), String::new(), window, cx);
                            }),
                        ))
                    })
                    .when(media.is_some_and(|media| media.clip.is_some()), |el| {
                        let name = if self.muted {
                            "player_player_volume_off"
                        } else {
                            "player_player_volume_on"
                        };
                        el.child(
                            control("story-sound", name)
                                .w(px(40.))
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_mute_player(cx))),
                        )
                    }),
            )
            .children(caption.map(|text| {
                div()
                    .absolute()
                    .left(px(14.))
                    .right(px(14.))
                    .bottom(px(12.))
                    .max_h(px(h * 0.4))
                    .overflow_hidden()
                    .child(emoji::text(&text))
            }));
        let liked = story.is_some_and(|story| story.liked);
        let own = chat == self.me;
        let field = |input: gpui::Entity<TextInput>| {
            div()
                .flex_1()
                .min_w_0()
                .min_h(px(42.))
                .rounded(px(21.)) // storiesComposeRadius
                .bg(c("groupCallMembersBg"))
                .text_color(c("groupCallMembersFg"))
                .px(px(18.))
                .py(px(12.))
                .child(div().max_h(px(90.)).overflow_hidden().child(input))
        };
        let can_reply = story.is_some_and(|story| story.can_reply) && !own;
        let sides = (vw - w) / 2. >= 70.;
        Some(
            div()
                .id("story-view")
                .track_focus(&self.viewer_focus)
                .occlude()
                .absolute()
                .inset_0()
                .bg(gpui::black().opacity(0.94))
                .text_color(c("mediaviewControlFg"))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        // A click beside the field ends writing.
                        let focus = this.story_reply.read(cx).focus_handle(cx);
                        if focus.is_focused(window) && !focus.contains_focused(window, cx) {
                            window.focus(&this.viewer_focus, cx);
                        }
                    }),
                )
                .child(page)
                .when(sides, |el| {
                    el.child(
                        control("story-left", "mediaview_prev")
                            .absolute()
                            .left(px(left - 64.))
                            .top(px(top + h / 2. - 24.))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.leaf_story(-1, window, cx)
                            })),
                    )
                    .child(
                        control("story-right", "mediaview_next")
                            .absolute()
                            .left(px(left + w + 16.))
                            .top(px(top + h / 2. - 24.))
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.leaf_story(1, window, cx)
                            })),
                    )
                })
                .children(story.filter(|_| own).map(|story| {
                    self.own_story_bar(id, story.kept, story.edit, cx)
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(px(top + h + 8.))
                }))
                .when(!own && story.is_some(), |el| {
                    el.child(
                        div()
                            .absolute()
                            .left(px(left))
                            .w(px(w))
                            .top(px(top + h + 8.))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .when(can_reply, |el| el.child(field(self.story_reply.clone())))
                            .when(!can_reply, |el| el.child(div().flex_1()))
                            .child(
                                div()
                                    .id("story-like")
                                    .flex_none()
                                    .size(px(42.))
                                    .rounded(px(21.))
                                    .bg(c("groupCallMembersBg"))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .cursor_pointer()
                                    .child(if liked {
                                        icon("chat_input_liked", c("attentionButtonFg"), scale)
                                    } else {
                                        icon("chat_input_like", c("groupCallMemberInactiveIcon"), scale)
                                    })
                                    .on_click(cx.listener(|this, _, _, cx| this.like_story(cx))),
                            ),
                    )
                })
                .child(
                    control("close-story", "player_panel_close")
                        .absolute()
                        .top_0()
                        .right_0()
                        .on_click(cx.listener(|this, _, window, cx| this.close_story(window, cx))),
                )
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stories_go_on_to_the_next_person() {
        let stories = |chat, read, ids: &[i32]| Stories { chat, order: 1, read, ids: ids.to_vec() };
        let all = [stories(1, 0, &[1, 2]), stories(2, 4, &[3, 4, 5])];
        assert_eq!(step(&all, 0, 0, 1), Some((0, 1)));
        // On to the first new story of the next person
        assert_eq!(step(&all, 0, 1, 1), Some((1, 2)));
        assert_eq!(step(&all, 1, 2, 1), None);
        assert_eq!(step(&all, 1, 0, -1), Some((0, 0)));
        assert_eq!(step(&all, 0, 0, -1), None);
        assert!(all[1].unread() && !stories(1, 2, &[1, 2]).unread());
    }
}
