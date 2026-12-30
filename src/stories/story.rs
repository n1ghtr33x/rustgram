//! Stories: the strip above the chats and watching them on the whole screen.
//! Sizes are dialogsStoriesFull's and those of media_view.style.

use crate::{
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    messages::rich::Kind,
    stories::{
        beside::{self, Near, Over, RADIUS},
        menu::Which,
        ring::{Ring, ring, sending},
        viewers::Viewers,
    },
    telegram::{model::{self, Media, MediaKind, ReactionKind}, written::Written},
    kit::theme::c,
    ui::{Rustgram, avatar, menu_shown, rounded_avatar},
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, Focusable, KeyDownEvent, MouseButton, MouseDownEvent, ObjectFit,
    Stateful, Window, div, img, prelude::*, px,
};
use std::{
    collections::HashMap,
    rc::Rc,
    time::{Duration, Instant},
};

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

    /// How many have not been watched
    pub fn news(&self) -> usize {
        self.ids.iter().filter(|id| **id > self.read).count()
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
    pub caption: Written,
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
    pub all: Vec<Stories>,
    pub who: usize,
    pub at: usize,
    /// Which story of each of them is shown when it is their turn (shownId)
    pub last: Vec<usize>,
    /// What is known of the stories around this one, by chat and number
    pub near: Rc<HashMap<(i64, i32), Near>>,
    /// What the mouse is over beside the story
    pub over: Option<Over>,
    /// The whole caption lies over the story.
    pub full: bool,
    /// The click in the whole caption is for a link and does not fold it.
    pub followed: bool,
    /// Which watching this is: answers to an earlier one are dropped.
    pub number: u64,
    story: Option<Story>,
    /// How long the current photo has been shown
    spent: Duration,
    pub paused: bool,
    /// The film has begun; when it is gone, it is over.
    began: bool,
    restore: bool,
    /// What was open under the stories: a link in a caption changes it.
    beneath: Beneath,
    /// There is a box over the story.
    boxed: bool,
    /// What is open over the story
    pub layer: Layer,
    /// The strip of reactions sends them as messages.
    pub as_message: bool,
    /// The reactions that a story may be given
    pub kinds: Rc<Vec<ReactionKind>>,
    /// Which reaction on the story has been given, and when: the last number
    /// is the button below it.
    pub burst: Option<(usize, Instant)>,
    pub viewers: Option<Viewers>,
    /// An answer was sent, and the focus has to leave the field.
    pub leave: bool,
    /// Files for an answer are being made ready: _choosingAttach.
    pub busy: bool,
    /// The mouse is over what tells something of the story: _tooltipShown.
    pub tip: bool,
    /// The story that is shown has been deleted.
    gone: bool,
    press: Press,
}

/// What is open over a story; there is only one thing at a time.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Layer {
    #[default]
    None,
    /// Emoji, stickers and GIFs
    Panel,
    /// Reactions, all of them if `wide`
    Strip { wide: bool },
    Volume,
    Viewers,
}

/// The last press on the story
#[derive(Clone, Copy)]
struct Press {
    since: Instant,
    /// The button is still down, and the story stands.
    down: bool,
    /// It has closed something and does nothing else.
    spent: bool,
}

/// A press that is longer only stops the story.
const HOLD: Duration = Duration::from_millis(250);

/// The chat, the profile and what is looked for
type Beneath = (Option<i64>, Option<i64>, String);

/// Stories are played like messages, under numbers that no message has.
pub fn message(id: i32) -> i64 {
    -(1 << 40) - id as i64
}

/// The story that has such a number
pub fn number(message: i64) -> Option<i32> {
    i32::try_from(-(1 << 40) - message).ok().filter(|id| *id > 0)
}

impl Watching {
    pub fn new(number: u64, all: Vec<Stories>, who: usize, at: usize) -> Self {
        Self {
            last: all.iter().map(Stories::start).collect(),
            all,
            who,
            at,
            near: Rc::default(),
            over: None,
            full: false,
            followed: false,
            number,
            story: None,
            spent: Duration::ZERO,
            paused: false,
            began: false,
            restore: false,
            beneath: Default::default(),
            boxed: false,
            layer: Layer::None,
            as_message: false,
            kinds: Rc::default(),
            burst: None,
            viewers: None,
            leave: false,
            busy: false,
            tip: false,
            gone: false,
            press: Press { since: Instant::now(), down: false, spent: false },
        }
    }

    pub fn now(&self) -> (i64, i32) {
        let stories = &self.all[self.who];
        (stories.chat, stories.ids[self.at])
    }

    pub fn story(&self) -> Option<&Story> {
        self.story.as_ref()
    }

    /// That story, if it is the one shown
    pub fn shown_mut(&mut self, key: (i64, i32)) -> Option<&mut Story> {
        if self.now() == key { self.story.as_mut() } else { None }
    }

    /// Remembers whether the user likes the story, until more is known of it.
    pub fn liked(&mut self, liked: bool) {
        if let Some(story) = &mut self.story {
            story.liked = liked;
        }
    }

    /// The caption with its formatting. As in Telegram Desktop quotes are
    /// plain text here (StripQuoteEntities).
    pub fn words(&self) -> Written {
        let Some(story) = &self.story else { return Written::default() };
        let mut words = story.caption.clone();
        words.entities.retain(|entity| !matches!(entity.kind, Kind::Quote(_)));
        words
    }

    /// The key under which the text of the story is marked and played
    pub fn message(&self) -> (i64, i64) {
        let (chat, id) = self.now();
        (chat, message(id))
    }

    /// A story is gone. If it is the one shown, there is nothing more to see:
    /// the change with Flag::Destroyed in media_stories_controller.cpp.
    pub fn forget(&mut self, (chat, id): (i64, i32)) {
        if self.now() == (chat, id) {
            self.gone = true;
            return;
        }
        let place = self.all.iter().position(|stories| stories.chat == chat);
        let place = place.and_then(|who| Some((who, self.all[who].ids.iter().position(|known| *known == id)?)));
        let Some((who, at)) = place else { return };
        if self.all[who].ids.len() == 1 {
            self.all.remove(who);
            self.last.remove(who);
            self.who -= usize::from(who < self.who);
            return;
        }
        self.all[who].ids.remove(at);
        let end = self.all[who].ids.len();
        self.last[who] -= usize::from(self.last[who] > at || self.last[who] == end);
        if who == self.who {
            self.at -= usize::from(self.at > at);
        }
    }

    pub fn shows(&self, chat: i64, id: i64) -> bool {
        let (owner, story) = self.now();
        owner == chat && message(story) == id
    }
}

/// The place of the story `step` further, going on to other people. `last` is
/// where each of them is.
fn step(all: &[Stories], last: &[usize], who: usize, at: usize, step: isize) -> Option<(usize, usize)> {
    if let Some(at) = at.checked_add_signed(step).filter(|at| *at < all[who].ids.len()) {
        return Some((who, at));
    }
    let who = who.checked_add_signed(step).filter(|who| *who < all.len())?;
    Some((who, last[who]))
}

/// What a story is when no account is there
pub fn demo_story(chat: i64, id: i32, me: i64) -> Story {
    let kind = if id % 2 == 0 { MediaKind::Video } else { MediaKind::Photo };
    let own = chat == me;
    Story {
        date: model::now() - 60 * id as i64,
        media: Some(model::demo_media(kind)),
        caption: crate::stories::caption::demo(id),
        liked: false,
        can_reply: true,
        audience: own.then(|| crate::stories::post::Audience::default().settings()),
        kept: own.then_some(id % 2 == 0),
        edit: own.then_some(true),
    }
}

/// What a message with a story shows of it: a still picture, opened by a click.
pub struct Shared {
    media: Option<Media>,
    text: Written,
}

impl Shared {
    fn new(story: Option<&tdlib_rs::types::Story>) -> Self {
        let Some(story) = story else {
            return Self { media: None, text: String::from(t("own_the_story_is_no")).into() };
        };
        let media = crate::telegram::requests::story_media(&story.content).map(|media| Media {
            kind: MediaKind::Photo,
            label: t("lng_in_dlg_story").into(),
            clip: None,
            ..media
        });
        let text = match media.is_some() {
            true => Written::read(&story.caption),
            false => String::from(t("own_a_forwarded_story")).into(),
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
                this.story_emoji(&shared.text, cx);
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
        let mut kinds = Vec::new();
        for chat in &mut self.chats {
            for message in chat.messages.iter_mut().chain(chat.last.as_mut()) {
                if message.story == Some(key) {
                    kinds.push((chat.id, chat.kind));
                    (message.media, message.text, message.entities) = (media.clone(), text.text.clone(), text.entities.clone());
                    if let Some(name) = owner.clone() {
                        message.origin = Some(model::Origin { id: key.0, name });
                    }
                }
            }
        }
        let alone = |kind| self.comes_alone(kind, crate::media::options::Kind::Photo, 0);
        if let Some(media) = media.filter(|media| media.file != 0)
            && kinds.into_iter().any(alone)
        {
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
        self.stories_of(chat).map(Stories::unread)
    }

    pub fn watch(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let hidden = self.story_hidden(chat);
        let all = if hidden { self.tales.hidden.clone() } else { self.stories.clone() };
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
        self.story_number += 1;
        let number = self.story_number;
        let beneath = self.story_beneath(cx);
        self.story = Some(Watching { restore, beneath, ..Watching::new(number, all, who, at) });
        window.focus(&self.viewer_focus, cx);
        self.show_story(cx);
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
        self.story_reply_keep((chat, id), cx);
        // They were for the author, not for the chat under the story.
        if !self.photos.is_empty() {
            self.cancel_photos(window, cx);
        }
        if story.restore && window.is_fullscreen() {
            crate::app::hidden::toggle_fullscreen(window);
        }
        window.focus(&self.composer.focus_handle(cx), cx);
        cx.notify();
    }

    fn story_beneath(&self, cx: &Context<Self>) -> Beneath {
        let profile = self.profile.as_ref().map(|profile| profile.peer);
        (self.selected, profile, self.search.read(cx).text().to_string())
    }

    /// Asks for the current story.
    fn show_story(&mut self, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        watching.last[watching.who] = watching.at;
        (watching.story, watching.full) = (None, false);
        watching.spent = Duration::ZERO;
        (watching.paused, watching.began, watching.tip) = (false, false, false);
        (watching.layer, watching.viewers, watching.burst) = (Layer::None, None, None);
        let (chat, id) = watching.now();
        self.stop_playing(cx);
        let written = self.tales.replies.remove(&(chat, id)).unwrap_or_default();
        self.story_reply.update(cx, |input, cx| input.put(&written, cx));
        if self.td.is_some() {
            self.load_story(chat, id, cx);
        } else {
            let story = demo_story(chat, id, self.me);
            self.story_loaded(chat, id, story, cx);
        }
        self.story_near(cx);
        cx.notify();
    }

    pub fn story_loaded(&mut self, chat: i64, id: i32, story: Story, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        if watching.now() != (chat, id) {
            return;
        }
        let (media, caption) = (story.media.clone(), story.caption.clone());
        watching.story = Some(story);
        // Watched from now on.
        if let Some(stories) = self.stories.iter_mut().chain(&mut self.tales.hidden).find(|s| s.chat == chat) {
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
        self.story_emoji(&caption, cx);
        cx.notify();
    }

    pub fn go_story(&mut self, who: usize, at: usize, cx: &mut Context<Self>) {
        let Some(watching) = &mut self.story else { return };
        let (chat, id) = watching.now();
        if who != watching.who {
            // Somebody else's story is under the mouse now.
            watching.over = watching.over.filter(|over| matches!(over, Over::Arrow(_)));
        }
        (watching.who, watching.at) = (who, at);
        self.leave_story(chat, id, cx);
        self.story_reply_keep((chat, id), cx);
        self.show_story(cx);
    }

    pub fn leaf_story(&mut self, by: isize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(watching) = &self.story else { return };
        match step(&watching.all, &watching.last, watching.who, watching.at, by) {
            Some((who, at)) => self.go_story(who, at, cx),
            // After the last one there is nothing more to see.
            None if by > 0 => self.close_story(window, cx),
            None => self.show_story(cx),
        }
    }

    /// updatePlayingAllowed: whether something else than the story has the user.
    fn story_waits(&self, window: &Window, cx: &Context<Self>) -> bool {
        // Nobody ever has a hidden check in front.
        let away = !self.active && !crate::app::hidden::on();
        let calls = self.call.as_ref().is_some_and(|call| !call.small)
            || self.group.as_ref().is_some_and(|group| !group.small)
            || self.invited.is_some();
        away || calls || self.dialog.is_some() || !self.photos.is_empty() || menu_shown(window, cx)
    }

    /// Moves the time on. False when nothing is watched any more.
    fn tick_story(&mut self, passed: Duration, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.story.as_mut().is_some_and(|watching| std::mem::take(&mut watching.leave)) {
            window.focus(&self.viewer_focus, cx);
        }
        self.story_viewers_step(cx);
        let writing = self.story_writing(window, cx);
        if writing {
            // They stand over the story while nothing is written.
            self.story_kinds(cx);
        }
        // A link in the caption has opened something under the story.
        let beneath = self.story_beneath(cx);
        if self.story.as_ref().is_some_and(|watching| watching.gone || watching.beneath != beneath) {
            self.close_story(window, cx);
        }
        let (waits, boxed) = (self.story_waits(window, cx), self.dialog.is_some() || !self.photos.is_empty());
        let Some(watching) = &mut self.story else { return false };
        if std::mem::replace(&mut watching.boxed, boxed) && !boxed {
            // The box has given the focus to the field of the chat below.
            window.focus(&self.viewer_focus, cx);
        }
        let Some(story) = &watching.story else { return true };
        let open = !matches!(watching.layer, Layer::None | Layer::Volume);
        let still = watching.paused || watching.busy || watching.tip || watching.full || watching.press.down || open || writing || waits;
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
        // What lies over the story has the keys: a box, a menu, a call that asks.
        let covered = self.dialog.is_some() || self.invited.is_some() || !self.photos.is_empty();
        if self.story.is_none() || covered || menu_shown(window, cx) {
            return false;
        }
        let writing = self.story_writing(window, cx);
        let open = self.story.as_ref().is_some_and(|watching| watching.layer != Layer::None);
        // The fields of what is open over the story
        let elsewhere = !writing && open && !self.viewer_focus.is_focused(window);
        match event.keystroke.key.as_str() {
            "escape" if open => {
                self.story_open(Layer::None, cx);
                if elsewhere {
                    window.focus(&self.viewer_focus, cx);
                }
            }
            _ if elsewhere => return false,
            "escape" if writing => window.focus(&self.viewer_focus, cx),
            "escape" if self.story.as_ref().is_some_and(|watching| watching.full) => self.story_unfold(false, cx),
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
        let field = self.story_answers();
        if let Some(text) = crate::app::keys::typed(keystroke).filter(|_| field) {
            window.focus(&self.story_reply.focus_handle(cx), cx);
            self.story_reply.update(cx, |input, cx| input.insert(text, window, cx));
        }
    }

    pub fn pause_story(&mut self, cx: &mut Context<Self>) {
        if let Some(watching) = &mut self.story {
            watching.paused = !watching.paused;
            cx.notify();
        }
    }

    /// The media keys while a story is watched. It has no neighbours for them.
    pub fn story_media(&mut self, command: crate::app::keys::Command, cx: &mut Context<Self>) -> bool {
        use crate::app::keys::Command;
        let Some(watching) = &mut self.story else { return false };
        watching.paused = match command {
            Command::MediaPlay => false,
            Command::MediaPause | Command::MediaStop => true,
            Command::MediaPlayPause => !watching.paused,
            _ => return false,
        };
        cx.notify();
        true
    }

    /// The button goes down over the story or beside it.
    fn story_press(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let writing = self.story_writing(window, cx);
        let menu = menu_shown(window, cx);
        let Some(watching) = &mut self.story else { return };
        let spent = menu || writing || !matches!(watching.layer, Layer::None | Layer::Volume);
        watching.press = Press { since: Instant::now(), down: false, spent };
    }

    /// Whether a click is one: not the end of a long press, nor of one that
    /// has closed something
    pub fn story_tapped(&self) -> bool {
        self.story.as_ref().is_some_and(|watching| !watching.press.spent && watching.press.since.elapsed() < HOLD)
    }

    /// The button goes down on the story, or up again: it stands meanwhile.
    pub fn story_hold(&mut self, down: bool, cx: &mut Context<Self>) {
        if let Some(watching) = self.story.as_mut().filter(|watching| watching.press.down != down) {
            watching.press.down = down;
            cx.notify();
        }
    }

    /// A click on the story: on its left third it leads back.
    pub fn story_tap(&mut self, back: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.story_tapped() {
            self.leaf_story(if back { -1 } else { 1 }, window, cx);
        }
    }

    /// The photo of a chat in its row with the ring of its stories: in the row
    /// the ring is where the edge of the photo of 46 would be, and the photo
    /// is smaller (dialogs_row.cpp).
    pub fn ringed(&self, chat: i64, size: f32, back: gpui::Hsla) -> Div {
        let known = self.chat(chat);
        let (title, photo) = known.map(|chat| (chat.title.clone(), chat.photo.clone())).unwrap_or_default();
        // Groups with topics have rounded squares.
        let corners = known.is_some_and(|chat| chat.forum).then_some(46. * 0.3);
        let active = self.selected == Some(chat);
        let stories = self.stories_of(chat);
        let line = ring(Ring {
            count: stories.map_or(0, |stories| stories.ids.len()),
            new: stories.map_or(0, Stories::news),
            fresh: (2., 23.),
            seen: (1., 23.),
            corners,
            open: 1.,
            seen_fg: c(if active { "dialogsUnreadBgMutedActive" } else { "dialogsUnreadBgMuted" }),
            plain: active.then(|| c("dialogsUnreadBgMutedActive")),
        });
        div()
            .relative()
            .flex_none()
            .size(px(size))
            .bg(back)
            .flex()
            .items_center()
            .justify_center()
            .child(rounded_avatar(chat, &title, photo.as_ref(), 40., corners.map_or(20., |round| round * 40. / 46.)))
            .child(line)
    }

    /// A photo of `photo` px in the strip of the stories, with its ring, on a
    /// ground of `size` px. It goes from the small strip to the large one with
    /// `ratio`: dialogsStories and dialogsStoriesFull.
    pub fn story_photo(&self, stories: &Stories, photo: f32, ratio: f32, back: gpui::Hsla) -> Div {
        let mix = |from: f32, to: f32| from + (to - from) * ratio;
        let chat = stories.chat;
        let known = self.chat(chat);
        let (title, picture) = known.map(|chat| (chat.title.clone(), chat.photo.clone())).unwrap_or_default();
        let unread = stories.unread();
        // lineTwice and lineReadTwice
        let (line, seen) = (mix(1.5, 2.), mix(0., 1.));
        let round = ring(Ring {
            // The small ones have no parts.
            count: if ratio > 0. { stories.ids.len() } else { 1 },
            new: stories.news(),
            fresh: (line, photo / 2. + 1.5 * line),
            seen: (seen, photo / 2. + line + seen / 2.),
            corners: None,
            open: ratio,
            seen_fg: c("dialogsUnreadBgMuted").opacity(ratio),
            plain: None,
        });
        div()
            .flex_none()
            .size(px(photo + 2. * mix(4.5, 4.)))
            .rounded_full()
            .bg(back)
            .flex()
            .items_center()
            .justify_center()
            // The small ones are pale once they were seen.
            .child(avatar(chat, &title, picture.as_ref(), photo).opacity(if unread { 1. } else { mix(0.6, 1.) }))
            // The small ones are closed and stay so.
            .child(match self.tales.sent(chat, &self.progress).filter(|_| ratio > 0.) {
                Some(sent) => sending((line, photo / 2. + 1.5 * line), sent),
                None => round,
            })
    }

    /// How wide the small photos in the search field are together: left,
    /// photoLeft, photo and shift
    pub fn stories_small_width(&self) -> f32 {
        2. * (4. + 4.) + 21. + self.story_row().len().clamp(1, 3) as f32 * 16. - 16.
    }

    /// dialogsStories: up to three small photos at the end of the search field
    /// (kSmallThumbsShown), and how much room they take. New stories have a
    /// ring, the others are pale. A click shows the stories large.
    pub fn story_strip_small(
        &self,
        back: gpui::Hsla,
        cx: &mut Context<Self>,
    ) -> Option<(Stateful<Div>, f32)> {
        let count = self.story_row().len().min(3);
        if count == 0 {
            return None;
        }
        let width = self.stories_small_width();
        // The ground shows between the photo, its ring and the next photo.
        let photos = self.story_row().iter().take(count).enumerate().map(|(at, stories)| {
            self.story_photo(stories, 21., 0., back).absolute().left(px(8. + at as f32 * 16. - 4.5)).top(px(4. - 4.5))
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
        let row = self.story_row();
        if row.is_empty() {
            return None;
        }
        let items = row.iter().map(|stories| {
            let id = stories.chat;
            let title = self.chat(id).map(|chat| chat.title.clone()).unwrap_or_default();
            let title = if id == self.me { t("lng_stories_my_name").to_string() } else { title };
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
                .child(self.story_photo(stories, 42., 1., c("dialogsBg")).relative())
                .child(
                    div()
                        .mt(px(1.))
                        .max_w(px(58.))
                        .truncate()
                        .text_size(px(11.))
                        .line_height(px(15.))
                        .text_color(c(if stories.unread() { "dialogsNameFg" } else { "windowSubTextFg" }))
                        .child(emoji::text(&name)),
                )
                .on_click(cx.listener(move |this, _, window, cx| this.watch(id, window, cx)))
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                        this.story_menu_open(Which::Author(id), event.position, cx)
                    }),
                )
        });
        let items: Vec<_> = items.collect();
        // Somebody without stories has no cell of their own yet.
        let uploader = self.story_uploader();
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
                    .relative()
                    .child(icon("menu_add", c("windowActiveTextFg"), scale))
                    .children(uploader.and_then(|which| {
                        let Which::Author(chat) = which else { return None };
                        Some(sending((2., 24.), self.tales.sent(chat, &self.progress)?))
                    })),
            )
            .child(
                div()
                    .mt(px(1.))
                    .text_size(px(11.))
                    .line_height(px(15.))
                    .text_color(c("dialogsTextFg"))
                    .child(t("lng_chatbots_add")),
            )
            .on_click(cx.listener(|this, _, window, cx| this.new_story(window, cx)))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                    if let Some(which) = uploader {
                        this.story_menu_open(which, event.position, cx)
                    }
                }),
            );
        let new = crate::kit::tooltip::tip(new, t("lng_story_add_button"));
        Some(
            div()
                .id("stories")
                .flex_none()
                .h(px(crate::stories::unfold::FULL + self.chat_list.unfold.over))
                .px(px(4.))
                .flex()
                .overflow_x_scroll()
                // In the archive nothing is published.
                .when(self.folder != model::ARCHIVE, |el| el.child(new))
                .children(items),
        )
    }

    pub fn render_story(&self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let watching = self.story.as_ref()?;
        let scale = window.scale_factor();
        let view = window.viewport_size();
        let (vw, vh) = (view.width.as_f32(), view.height.as_f32());
        let place = beside::place(vw, vh);
        let beside::Place { left, top, w, h, outside } = place;
        let (chat, id) = watching.now();
        let story = watching.story.as_ref();
        let media = story.and_then(|story| story.media.as_ref());

        let mut playing = self.playing.borrow_mut();
        let player = playing.as_mut().filter(|p| p.plays(chat, message(id)));
        let (frame, progress) = match player {
            Some(player) => {
                // As large as the story, whose edges cut off the rest
                let (wide, high) = media.map_or((w, h), |media| (media.width.max(1.), media.height.max(1.)));
                let ratio = (w / wide).max(h / high) * scale;
                player.resize((wide * ratio, high * ratio));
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
        // StoryCropRect
        let layer = |image: gpui::Img| {
            image.absolute().left_0().top_0().size_full().rounded(px(RADIUS)).object_fit(ObjectFit::Cover)
        };
        let note = match story {
            Some(Story { media: None, .. }) => Some(t("own_this_story_cant_be").to_string()),
            None => Some(t("lng_community_chat_loading").into()),
            _ => transfer.map(|(done, total)| model::transferred(*done, *total)),
        };
        // storiesHeaderMargin and the photo of the header
        let head = if outside { 0. } else { 59. };
        let zone = |id: &'static str| div().id(id).absolute().top(px(head)).bottom(px(0.));
        let writing = self.story_writing(window, cx);
        let [shades, words] = self.story_words(watching, (w, h, head), writing, window, cx);
        let page = div()
            .id("story-page")
            .absolute()
            .left(px(left))
            .top(px(top))
            .w(px(w))
            .h(px(h))
            .rounded(px(RADIUS))
            .overflow_hidden()
            .bg(c("mediaviewVideoBg"))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, _, cx| this.story_hold(true, cx)))
            .on_mouse_up(MouseButton::Left, cx.listener(|this, _, _, cx| this.story_hold(false, cx)))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|this, _, _, cx| this.story_hold(false, cx)))
            .children(
                media
                    .and_then(|media| media.preview.clone())
                    .map(|preview| layer(img(preview))),
            )
            .children(picture.map(layer))
            .child(shades)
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
                    .on_click(cx.listener(|this, _, window, cx| this.story_tap(true, window, cx))),
            )
            .child(
                zone("story-on")
                    .right_0()
                    .w(px(w * 2. / 3.))
                    .on_click(cx.listener(|this, _, window, cx| this.story_tap(false, window, cx))),
            )
            .children(self.story_areas(place, scale, cx))
            .child(words);
        let header = self.story_head(&place, progress, scale, cx);
        let own = chat == self.me;
        let below = if own { self.story_seen(&place, scale, cx) } else { self.story_bar(&place, window, scale, cx) };
        Some(
            div()
                .id("story-view")
                .track_focus(&self.viewer_focus)
                .occlude()
                .absolute()
                .inset_0()
                .bg(gpui::black().opacity(0.94))
                .text_color(c("mediaviewControlFg"))
                .capture_any_mouse_down(cx.listener(|this, _, window, cx| this.story_press(window, cx)))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|this, _, window, cx| {
                        // A click beside the field ends writing, and closes what is open.
                        let focus = this.story_reply.read(cx).focus_handle(cx);
                        if focus.is_focused(window) && !focus.contains_focused(window, cx) {
                            window.focus(&this.viewer_focus, cx);
                        }
                        this.story_open(Layer::None, cx);
                    }),
                )
                .on_click(cx.listener(|this, event: &ClickEvent, window, cx| {
                    // The space bar is a click too, and only pauses.
                    if !event.is_keyboard() {
                        this.story_click_out(event.position(), window, cx)
                    }
                }))
                .children([false, true].map(|right| self.story_side(right, &place, window, cx)).into_iter().flatten())
                .child(page)
                .children(header)
                .children([false, true].map(|right| self.story_arrow(right, &place, vh, scale, cx)).into_iter().flatten())
                .children(self.story_corner(scale, window, cx))
                .children(below)
                .child(
                    div()
                        .id("close-story")
                        .absolute()
                        .top_0()
                        .right_0()
                        .size(px(48.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .opacity(0.8)
                        .hover(|s| s.opacity(1.))
                        .child(icon("player_panel_close", c("mediaviewControlFg"), scale))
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
        let mut last: Vec<usize> = all.iter().map(Stories::start).collect();
        let step = |last: &[usize], who, at, by| step(&all, last, who, at, by);
        assert_eq!(step(&last, 0, 0, 1), Some((0, 1)));
        // On to the first new story of the next person
        assert_eq!(step(&last, 0, 1, 1), Some((1, 2)));
        assert_eq!(step(&last, 1, 2, 1), None);
        assert_eq!(step(&last, 0, 0, -1), None);
        // And back to the one that was shown last
        last[0] = 1;
        assert_eq!(step(&last, 1, 0, -1), Some((0, 1)));
        assert_eq!((all[0].news(), all[1].news()), (2, 1));
        assert!(all[1].unread() && !stories(1, 2, &[1, 2]).unread());
    }

    #[test]
    fn a_deleted_story_leaves_those_around_it_in_their_places() {
        let stories = |chat, ids: &[i32]| Stories { chat, order: 1, read: 9, ids: ids.to_vec() };
        let all = vec![stories(1, &[1]), stories(2, &[3, 4, 5]), stories(3, &[6, 7])];
        let mut watching = Watching::new(1, all, 1, 2);
        watching.last[2] = 1;
        watching.forget((2, 3));
        watching.forget((3, 7));
        watching.forget((1, 1));
        watching.forget((5, 1));
        assert_eq!((watching.now(), watching.who, watching.at, watching.gone), ((2, 5), 0, 1, false));
        assert_eq!((watching.all.len(), watching.last[1], watching.all[1].ids.as_slice()), (2, 0, &[6][..]));
        watching.forget((2, 5));
        assert!(watching.gone);
    }
}
