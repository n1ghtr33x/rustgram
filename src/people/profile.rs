//! Profiles of people, groups and channels, and the main menu.

use crate::{
    chats::swipe::Goal,
    kit::anim,
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    telegram::model::{self, CardKind, ChatKind, MediaKind, Message},
    kit::theme::c,
    kit::tooltip::tip,
    ui::{Rustgram, avatar},
    media::viewer::Shot,
};
use gpui::{
    AnyElement, ClickEvent, Context, Div, FontWeight, HitboxBehavior, MouseButton,
    ScrollDelta, ScrollEvent, ScrollHandle, Stateful, Window, canvas, div, point, prelude::*, px,
};
use std::{cell::Cell, path::PathBuf, rc::Rc, time::Instant};

/// columnMinimalWidthThird and columnMaximalWidthThird
pub const NARROW: f32 = 292.;
pub const WIDE: f32 = 392.;

/// infoLayerTopBarHeight and infoProfileTopBarHeightMax: the cover becomes a
/// top bar while the page is scrolled.
const COVER: (f32, f32) = (56., 236.);
/// infoProfileTopBarActionButtonSize, and the margin below the buttons
const BUTTONS: (f32, f32) = (52., 16.);

/// How high the cover is, how much of it is left, and how much of its buttons:
/// they go last, when the name is in the top bar above them already.
fn cover_left(passed: f32) -> (f32, f32, f32) {
    let height = (COVER.1 - passed).clamp(COVER.0, COVER.1);
    let bars = COVER.0 + BUTTONS.0 + BUTTONS.1; // _minForProgress
    (height, ((height - bars) / (COVER.1 - bars)).max(0.), (2. * height / bars - 1.).clamp(0., 1.))
}

/// SetupFlexibleRegularScroll: where a step of the wheel leads. It stops
/// where the photo is gone and where only the top bar is left.
fn wheel_stop(from: f32, by: f32) -> f32 {
    let second = COVER.1 - COVER.0;
    let first = second - BUTTONS.0 - BUTTONS.1;
    let (to, near) = (from + by, |place: f32| (from - place).abs() < 1.);
    match by > 0. {
        true if near(0.) => first,
        true if near(first) => second,
        false if to < first => 0.,
        false if to < second => first,
        _ => to,
    }
}

/// What is known about a person.
#[derive(Clone, Debug, Default)]
pub struct Person {
    pub name: String,
    pub online: bool,
    pub status: String,
    pub phone: String,
    pub username: String,
    pub first: String,
    pub last: String,
    pub contact: bool,
    pub bot: bool,
    /// A bot that may be added to groups
    pub joins: bool,
    /// A bot of the user
    pub edited: bool,
    /// File of the small photo, or zero
    pub photo: i32,
}

/// A kind of shared content.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    Photos,
    Videos,
    Files,
    Links,
    Voices,
    Music,
    Gifs,
    /// Groups in common with a person
    Groups,
    Stories,
    /// One's own that are over
    OldStories,
    /// Songs that a person shows
    Tunes,
    /// What somebody has been given
    Gifts,
}

impl Section {
    pub const SHARED: [Self; 7] = [
        Self::Photos,
        Self::Videos,
        Self::Files,
        Self::Music,
        Self::Links,
        Self::Voices,
        Self::Gifs,
    ];

    fn icon(self) -> &'static str {
        match self {
            Self::Photos => "info_media_photo",
            Self::Videos => "info_media_video",
            Self::Files => "info_media_file",
            Self::Links => "info_media_link",
            Self::Voices => "info_media_voice",
            Self::Music | Self::Tunes => "info_media_audio",
            Self::Gifs => "info_media_gif",
            Self::Groups => "info_common_groups",
            Self::Stories => "info_media_stories",
            Self::OldStories => "info_stories_archive",
            Self::Gifts => "chat_input_gift",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Photos => t("lng_export_option_photos"),
            Self::Videos => t("lng_group_call_video"),
            Self::Files => t("lng_all_files"),
            Self::Links => t("lng_all_links"),
            Self::Voices => t("lng_export_option_voice_messages"),
            Self::Music => t("lng_media_type_songs"),
            Self::Gifs => "GIF",
            Self::Groups => t("lng_new_contact_common_groups"),
            Self::Stories => t("lng_archive_hint_section_3"),
            Self::OldStories => t("lng_export_option_stories"),
            Self::Tunes => t("lng_all_music"),
            Self::Gifts => t("lng_peer_gifts_title"),
        }
    }

    fn counted(self, n: i32) -> String {
        let forms = match self {
            Self::Photos => "own_word_photos",
            Self::Videos => "own_word_videos",
            Self::Files => "own_word_files",
            Self::Links => "own_word_links",
            Self::Voices => {
                "own_word_voice_messages"
            }
            Self::Music => "own_word_audio_files",
            Self::Gifs => "own_word_gifs",
            Self::Groups => "own_word_common_groups",
            Self::Stories => "own_word_stories",
            Self::OldStories => "own_word_archived_stories",
            Self::Tunes => "own_word_profile_songs",
            Self::Gifts => "own_word_gifts",
        };
        format!("{n} {}", crate::kit::lang::word(n, forms))
    }

    pub fn holds(self, message: &Message) -> bool {
        let media = message.media.as_ref().map(|media| media.kind);
        match self {
            Self::Photos => media == Some(MediaKind::Photo),
            Self::Videos => media == Some(MediaKind::Video),
            Self::Gifs => media == Some(MediaKind::Gif),
            Self::Files => {
                matches!(&message.card, Some(card) if matches!(card.kind, CardKind::Document { .. }))
            }
            Self::Music => {
                matches!(&message.card, Some(card) if matches!(card.kind, CardKind::Song { .. }))
            }
            Self::Voices => {
                media == Some(MediaKind::Circle)
                    || matches!(&message.card, Some(card) if matches!(card.kind, CardKind::Voice { .. }))
            }
            Self::Links => find_link(&message.text).is_some(),
            Self::Groups | Self::Stories | Self::OldStories | Self::Tunes | Self::Gifts => false,
        }
    }
}

/// What some lines of a profile are
pub const BIRTHDAY: &str = "lng_contact_details_birthday";
pub const NAMES: &str = "lng_bot_username_title";
/// The line that the old loader makes for the channel of a person
pub const PERSONAL: &str = "lng_settings_channel_label";

pub struct Profile {
    /// The chat or person shown
    pub peer: i64,
    /// When it was opened: an answer that was asked for by another opening
    /// is not for this one.
    pub since: Instant,
    /// The person, or the chat itself for groups and channels
    pub user: i64,
    pub gifts: i32,
    /// A channel that takes gifts
    pub giftable: bool,
    pub blocked: bool,
    /// The channel that a person shows in the profile, or zero
    pub personal: i64,
    /// Values and what they are, such as a phone number
    pub lines: Vec<(String, &'static str)>,
    /// The links in the text about oneself
    pub about: Vec<crate::messages::rich::Entity>,
    /// All public names, the main one first
    pub names: Vec<String>,
    /// The last post of the channel that the person shows
    pub post: Option<Message>,
    pub crowd: crate::people::loading::Crowd,
    pub counts: Vec<(Section, i32)>,
    pub members: Vec<i64>,
    pub groups: Vec<i64>,
    pub photos: Vec<Shot>,
    pub section: Option<Section>,
    /// Newest first
    pub shared: Vec<Message>,
    pub stories: Vec<crate::stories::shelf::Kept>,
    /// Where to go on, or zero at the end
    pub next: i64,
    pub media: crate::people::media::Looking,
    /// The topic of a forum that the page is about, or zero
    pub topic: i32,
    /// How many groups there are in common, with those not loaded yet
    pub common: i32,
    pub loading: bool,
    /// Whether the first photo was set by the user, and whether the last one is
    /// the public one. Only the short card has them.
    pub marked: (bool, bool),
    scroll: ScrollHandle,
    /// The wheel moves the page: since when, from where and to where
    roll: Rc<Cell<Option<(Instant, f32, f32)>>>,
}

/// The first link in a text, with its scheme. Only ordinary web links count.
pub fn find_link(text: &str) -> Option<String> {
    text.split_whitespace().find_map(|word| {
        let word = word.trim_matches(|ch: char| "()[]<>«»\"',.;:!?".contains(ch));
        let lower = word.to_ascii_lowercase();
        if lower.starts_with("https://") || lower.starts_with("http://") {
            return (word.len() > 8).then(|| word.to_string());
        }
        let host = lower.split(['/', '?', '#']).next().unwrap_or("");
        let (name, zone) = host.rsplit_once('.')?;
        let plain = |s: &str| s.chars().all(|ch| ch.is_ascii_alphanumeric() || ".-".contains(ch));
        let known = ["com", "ru", "org", "net", "me", "io", "dev", "pl", "ua", "by", "tv", "app"];
        (!name.is_empty() && plain(name) && known.contains(&zone)).then(|| format!("https://{word}"))
    })
}

pub fn top_button(id: &'static str, name: &'static str, scale: f32) -> Stateful<Div> {
    top_button_of(id, name, c("boxTitleCloseFg"), scale)
}

/// Over a chosen colour of a profile the icon has the colour of the words there.
fn top_button_of(id: &'static str, name: &'static str, fg: gpui::Hsla, scale: f32) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(48.))
        .h_full()
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(icon(name, fg, scale))
}

impl Rustgram {
    /// The name, status and photo of a chat or person.
    pub fn peer(&self, id: i64) -> (String, String, bool, Option<PathBuf>) {
        // The chat with oneself is «Избранное», but the profile has a name.
        if let Some(chat) = self.chat(id).filter(|_| id != self.me) {
            return (chat.title.clone(), chat.status.clone(), chat.online, chat.photo.clone());
        }
        let person = self.people.get(&id).cloned().unwrap_or_default();
        (person.name, person.status, person.online, self.files.get(&person.photo).cloned())
    }

    /// Opens a profile, or closes it when it is the one shown.
    pub fn toggle_profile(&mut self, peer: i64, cx: &mut Context<Self>) {
        let topic = self.thread.as_ref().filter(|thread| thread.chat == peer).and_then(|thread| thread.topic);
        let topic = topic.unwrap_or(0);
        if self.profile.as_ref().is_some_and(|profile| (profile.peer, profile.topic) == (peer, topic)) {
            self.profile = None;
            cx.notify();
        } else {
            self.open_profile_of(peer, topic, cx);
        }
    }

    /// Whether it is somebody, and not a group or channel. The made-up ones
    /// have numbers like those of people.
    pub fn is_person(&self, peer: i64) -> bool {
        self.chat(peer).map_or(peer > 0, |chat| chat.kind == ChatKind::Private)
    }

    pub fn open_profile(&mut self, peer: i64, cx: &mut Context<Self>) {
        self.open_profile_of(peer, 0, cx);
    }

    /// The profile of a chat, or of one topic of a forum
    pub fn open_profile_of(&mut self, peer: i64, topic: i32, cx: &mut Context<Self>) {
        self.drawer = false;
        self.profile = Some(self.profile_new(peer, topic));
        let group = self.chat(peer).is_some_and(|chat| chat.kind != ChatKind::Private);
        if group && self.td.is_none() {
            self.load_known(peer, cx);
        }
        self.load_page(peer, false, cx);
        if topic == 0 {
            self.count_stories(peer, cx);
        }
        cx.notify();
    }

    /// What is known about a chat or a person before Telegram is asked
    pub fn profile_new(&self, peer: i64, topic: i32) -> Profile {
        let user = self.chat(peer).map_or(peer, |chat| chat.peer);
        let person = self.is_person(peer);
        let mut profile = Profile {
            peer,
            since: Instant::now(),
            user,
            gifts: if self.td.is_none() { self.gift_demo_count(user) } else { 0 },
            giftable: self.td.is_none(),
            blocked: false,
            personal: 0,
            lines: Vec::new(),
            about: Vec::new(),
            names: Vec::new(),
            post: None,
            crowd: Default::default(),
            counts: Vec::new(),
            members: Vec::new(),
            groups: Vec::new(),
            photos: Vec::new(),
            section: None,
            shared: Vec::new(),
            stories: Vec::new(),
            next: 0,
            media: Default::default(),
            topic,
            common: 0,
            loading: false,
            marked: Default::default(),
            scroll: ScrollHandle::new(),
            roll: Rc::default(),
        };
        if let Some(person) = self.people.get(&user).filter(|_| person) {
            if !person.phone.is_empty() {
                profile.lines.push((format!("+{}", person.phone), t("lng_contact_details_phone")));
            }
            if !person.username.is_empty() {
                profile.lines.push((format!("@{}", person.username), t(NAMES)));
            }
        }
        if self.td.is_none() {
            // Made-up chats have everything at hand.
            if let Some(note) = self.notes.get(&user).filter(|note| !note.is_empty()) {
                profile.lines.push((note.clone(), t(crate::settings::account::NOTE)));
            }
            if let Some(chat) = self.chat(peer) {
                let count = |s: Section| {
                    let own = |m: &&Message| s.holds(m) && (topic == 0 || m.thread == topic as i64);
                    chat.messages.iter().filter(own).count() as i32
                };
                profile.counts = Section::SHARED
                    .into_iter()
                    .map(|s| (s, count(s)))
                    .filter(|(_, n)| *n > 0)
                    .collect();
                if user == 3 || user == self.me {
                    profile.counts.insert(0, (Section::Tunes, 2));
                }
            }
        }
        profile
    }

    /// One step back in the profile, or out of it. Returns whether there was one.
    pub fn profile_back(&mut self) -> bool {
        if self.crowd_shut() || self.profile.as_mut().is_some_and(|profile| profile.media.back()) {
            return true;
        }
        if self.room_of_media() {
            return false;
        }
        match &mut self.profile {
            Some(profile) if profile.section.is_some() => {
                profile.section = None;
                profile.media = Default::default();
                profile.shared.clear();
            }
            profile => return profile.take().is_some(),
        }
        true
    }

    /// `alone` when the profile takes the place of the chat.
    pub fn render_profile(
        &self,
        width: f32,
        alone: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<Div> {
        let profile = self.profile.as_ref()?;
        let page = div()
            .relative()
            .flex_none()
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .bg(c("windowBg"))
            .border_l_1()
            .border_color(c("shadowFg"));
        let Some(section) = profile.section else {
            let info = self.render_info(profile, width, alone, scale, cx);
            return Some(page.child(info).child(self.swipe_area("profile", Goal::Back, true, cx)));
        };
        Some(
            page.child(self.media_bar(profile, section, alone, scale, cx))
                .child(self.media_page(profile, section, width, scale, cx))
                .child(self.swipe_area("profile", Goal::Back, true, cx)),
        )
    }

    /// The photo, name and buttons at the top, or what is left of them when the
    /// page is scrolled that far: TopBar of info_profile_top_bar.cpp.
    fn render_cover(
        &self,
        profile: &Profile,
        width: f32,
        alone: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Div {
        let peer = profile.peer;
        let (mut name, status, online, photo) = self.peer(peer);
        let topic = self.forums.topic(peer, profile.topic);
        if let Some(topic) = topic {
            name = topic.name.clone();
        }
        let badge_of = self.chat(peer).map_or(peer, |chat| chat.peer);
        let tint = crate::people::tints::behind(badge_of);
        let tinted = tint.is_some();
        // infoProfileTopBarActionButtonBgOpacity
        let button_bg = if tinted { gpui::black().opacity(0.16) } else { c("boxBg").opacity(0.84) };
        // A chosen colour is dark in every theme.
        let fg = c(if tinted { "windowFgActive" } else { "windowBoldFg" });
        let (height, left, buttons) = cover_left(-profile.scroll.offset().y.as_f32());
        let between = |bar: f32, cover: f32| bar + (cover - bar) * left;
        let acts = self.profile_acts(profile);
        // infoProfileTopBarActionButtonsPadding, and TextPadding on both sides
        let room = (width - 36. - 10. * acts.len() as f32) / (acts.len() + 1) as f32 - 8.;
        // FittingFont: the words shrink before they are cut.
        let fitting = |label: &str| {
            let fits = |size: &f32| crate::chats::quick::width(label, FontWeight::NORMAL, *size, cx) <= room;
            [11., 10.].into_iter().find(fits).unwrap_or(9.)
        };
        let action = |id: &'static str, name: &'static str, label: &'static str| {
            // kIconFadeStart
            let sign = ((buttons - 0.4) / 0.6).max(0.);
            let words = buttons.max(0.4);
            let half = BUTTONS.0 * buttons / 2.;
            div()
                .id(id)
                .relative()
                .flex_1()
                .h_full()
                .overflow_hidden()
                .opacity(buttons)
                .rounded(px(8.))
                .bg(button_bg)
                .hover(move |s| s.bg(button_bg.opacity(0.7)))
                .cursor_pointer()
                .child(
                    div()
                        .mt(px(6.)) // infoProfileTopBarActionButtonIconTop
                        .h(px(23.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(name, fg, scale).size(px(23. * sign)).opacity(sign / buttons)),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(4.))
                        .right(px(4.))
                        .truncate()
                        // infoProfileTopBarActionButtonTextTop; it shrinks to its middle.
                        .top(px(half + 15. - (half - 15.) * words))
                        .text_center()
                        .text_size(px(fitting(label) * words))
                        .line_height(px(15. * words))
                        .text_color(fg)
                        .child(label),
                )
        };
        // In a top bar the words stand between its buttons, in the cover in the
        // middle, and on the way anywhere between: updateTitlePosition.
        let (before, after) = if alone { (60., 0.) } else { (16., 48.) };
        let right = between(after, 24.); // boxRowPadding
        let begin = (between(before, 0.) + right * left / 2.) / (1. - left / 2.);
        let line = |top: f32, words: Div| {
            div()
                .absolute()
                .left(px(begin))
                .right(px(right))
                .top(px(top))
                .flex()
                .child(div().flex_grow(left / 2.))
                .child(words.min_w_0())
                .child(div().flex_grow(1. - left / 2.))
        };
        let close = cx.listener(|this, _: &ClickEvent, window, cx| {
            this.profile = None;
            this.narrow(window, cx);
            cx.notify();
        });
        let side = between(20., 80.); // kMinScale, infoProfileTopBarPhotoSize
        // The ring fades as the cover folds.
        let circle = self.story_circle(peer, side, tinted).filter(|_| left > 0.4);
        let circle = circle.map(|ring| div().absolute().inset_0().opacity((left - 0.4) / 0.6).child(ring));
        let ringed = circle.is_some();
        div()
            .absolute()
            .top_0()
            .left_0()
            .w_full()
            .h(px(height))
            .overflow_hidden()
            // What is scrolled under it is not to be pressed.
            .block_mouse_except_scroll()
            .bg(c("boxDividerBg"))
            .when_some(tint, |el, tint| el.bg(tint))
            .child(
                div()
                    .id("profile-photo")
                    .absolute()
                    .left(px((width - side) / 2.))
                    .top(px(between(-20., 24.))) // infoProfileTopBarPhotoTop
                    .when(ringed || !profile.photos.is_empty(), |el| el.cursor_pointer())
                    .child(match topic {
                        Some(topic) => {
                            let motions = self.motions.of(crate::media::power::EMOJI_CHAT);
                            let own = crate::ui::custom_picture(
                                topic.emoji, side, scale, &self.custom, &self.files, &motions,
                            );
                            crate::chats::forum::topic_icon(topic, own, &self.custom, false, side)
                        }
                        None => avatar(peer, &name, photo.as_ref(), side),
                    })
                    .children(circle)
                    .when(ringed, |el| crate::kit::tooltip::tip(el, crate::kit::lang::t("lng_view_button_story")))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        if ringed && this.watch_ring(peer, window, cx) {
                            return;
                        }
                        let photos = this.profile.as_ref().map(|p| p.photos.clone());
                        if let Some(first) = photos.as_ref().and_then(|p| p.first()) {
                            let message = first.message;
                            this.view(photos.unwrap_or_default(), message, window, cx);
                        }
                    })),
            )
            .child(line(
                between(8., 113.), // infoProfileTopBarTitleTop
                div()
                    .flex()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(fg)
                    .child(div().min_w_0().truncate().child(emoji::text(&name)))
                    .children(self.badge(badge_of, false, scale).filter(|_| topic.is_none())),
            ))
            .child(line(
                between(28., 134.), // infoProfileTopBarStatusTop
                div()
                    .truncate()
                    .text_color(match (tinted, online) {
                        (true, _) => fg.opacity(0.75),
                        (_, true) => c("windowActiveTextFg"),
                        _ => c("windowSubTextFg"),
                    })
                    .child(status),
            ))
            .when(buttons > 0., |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(18.)) // infoProfileTopBarActionButtonsPadding
                        .right(px(18.))
                        .bottom(px(BUTTONS.1))
                        .h(px(BUTTONS.0 * buttons))
                        .flex()
                        .gap(px(10.))
                        .children(acts.into_iter().map(|act| {
                            let (id, icon, words) = act.look();
                            action(id, icon, words).on_click(cx.listener(
                                move |this, event: &ClickEvent, window, cx| this.profile_act(act, event, window, cx),
                            ))
                        }))
                        .child(action("profile-more", "profile_profile_more", t("lng_profile_action_short_more")).on_click(
                            cx.listener(move |this, event: &ClickEvent, _, cx| {
                                this.media_menu_shut();
                                match this.profile.as_ref().map_or(0, |profile| profile.topic) {
                                    0 => this.profile_menu = Some(event.position()),
                                    topic => this.forums.menu = Some((peer, topic, event.position())),
                                }
                                cx.notify();
                            }),
                        )),
                )
            })
            .child(if alone {
                top_button_of("profile-back", "info_back", if tinted { fg } else { c("boxTitleCloseFg") }, scale)
                    .absolute()
                    .left_0()
                    .top_0()
                    .h(px(54.))
                    .on_click(close)
            } else {
                top_button_of("profile-close", "info_close", if tinted { fg } else { c("boxTitleCloseFg") }, scale)
                    .absolute()
                    .right_0()
                    .top_0()
                    .h(px(54.))
                    .on_click(close)
            })
    }

    fn render_info(
        &self,
        profile: &Profile,
        width: f32,
        alone: bool,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (user, peer) = (profile.user, profile.peer);
        let person = self.people.get(&user).filter(|_| self.is_person(peer)).cloned();
        let other = person.as_ref().filter(|_| user != self.me);
        let gap = || div().flex_none().h(px(8.)).bg(c("boxDividerBg"));
        let lines = self.profile_fields(profile, scale, cx);
        let channel = self.profile_channel(profile, cx);
        let small = |name: &str| name == "chat_input_gift" || name.starts_with("menu");
        let row = |id: &'static str, name: &'static str, label: String, color: &str| {
            div()
                .id(id)
                .relative()
                .h(px(38.))
                .pl(px(79.))
                .pt(px(10.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(color))
                .child(
                    icon(name, c(color), scale)
                        .absolute()
                        // infoSharedMediaButtonIconPosition; some have smaller margins
                        .left(px(if small(name) { 24. } else { 20. }))
                        .top(px(if small(name) { 7. } else { 3. })),
                )
                .child(emoji::text(&label))
        };
        let clickable = |el: Stateful<Div>| el.cursor_pointer().hover(|s| s.bg(c("windowBgOver")));
        let gifts = (profile.gifts > 0).then(|| {
            let label = format!("{} 🎁", Section::Gifts.counted(profile.gifts));
            clickable(row("gifts", Section::Gifts.icon(), label, "windowBoldFg"))
                .on_click(cx.listener(|this, _, _, cx| this.open_section(Section::Gifts, cx)))
        });
        let (scroll, roll) = (profile.scroll.clone(), profile.roll.clone());
        if let Some((start, from, to)) = roll.get() {
            let t = anim::progress(start, 260); // kScrollStepTime
            scroll.set_offset(point(px(0.), px(-(from + (to - from) * anim::ease_out_quint(t)))));
            if t >= 1. {
                roll.set(None);
            }
        }
        let wheel = canvas(
            |area, window, _| window.insert_hitbox(area, HitboxBehavior::Normal),
            move |_, hitbox, window, _| {
                if roll.get().is_some() {
                    window.request_animation_frame();
                }
                let view = window.current_view();
                window.on_mouse_event(move |event: &ScrollEvent, phase, window, cx| {
                    if !phase.capture() || !hitbox.should_handle_scroll(window) {
                        return;
                    }
                    // Fingers move the page themselves.
                    let ScrollDelta::Lines(lines) = event.delta else { return roll.set(None) };
                    if lines.y != 0. {
                        let at = -scroll.offset().y.as_f32();
                        let from = roll.get().map_or(at, |(.., to)| to);
                        let to = wheel_stop(from, -lines.y * crate::ui::LINE);
                        roll.set(Some((Instant::now(), at, to.clamp(0., scroll.max_offset().y.as_f32()))));
                        cx.stop_propagation();
                        cx.notify(view);
                    }
                });
            },
        );
        let page = div()
            .id("profile")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&profile.scroll)
            .child(div().h(px(COVER.1)))
            .when_some(self.profile_app(profile, cx), |el, button| el.child(button))
            .when_some(channel, |el, channel| el.child(channel).child(gap()))
            .child(
                div().py(px(8.)).children(lines).when(
                    other.is_some_and(|person| !person.contact && !person.bot),
                    |el| {
                        el.child(
                            div()
                                .id("add-contact")
                                .pl(px(23.)) // infoMainButton
                                .py(px(10.))
                                .cursor_pointer()
                                .hover(|s| s.bg(c("windowBgOver")))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c("lightButtonFg"))
                                .child(t("own_add_contact"))
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.ask_contact(user, window, cx)
                                })),
                        )
                    },
                ),
            )
            .when(!profile.counts.is_empty() || gifts.is_some(), |el| {
                el.child(gap()).child(div().py(px(7.)).children(gifts).children(
                    profile.counts.iter().map(|&(section, count)| {
                        let label = section.counted(count);
                        let row = clickable(row(section.title(), section.icon(), label, "windowBoldFg"));
                        // SeparateAllowed: not for «Избранное» and not for what is no message
                        let apart = profile.peer != self.me && Section::SHARED.contains(&section);
                        let row = row.on_click(cx.listener(move |this, _, window, cx| {
                            match apart && window.modifiers().secondary(cx) {
                                true => this.media_apart(section, window, cx),
                                false => this.open_section(section, cx),
                            }
                        }));
                        row.when(apart, |row| {
                            tip(row, t("lng_new_window_tooltip_ctrl"))
                                .on_aux_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                    match event.is_right_click() {
                                        true => this.media_apart_offer(section, event.position(), cx),
                                        false => this.media_apart(section, window, cx),
                                    }
                                }))
                        })
                    }),
                ))
            })
            .when_some(other, |el, person| {
                let blocked = profile.blocked;
                let label = self.block_words(user, blocked);
                let color = if blocked { "lightButtonFg" } else { "attentionButtonFg" };
                el.child(gap()).child(
                    div()
                        .py(px(8.))
                        .when(!person.phone.is_empty(), |el| {
                            let label = t("lng_info_share_contact").to_string();
                            el.child(
                                clickable(row("share", "info_share", label, "windowBoldFg"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.ask(Dialog::Pick { user }, window, cx)
                                    })),
                            )
                        })
                        .when(person.contact && !profile.lines.iter().any(|(_, what)| what.starts_with(t(BIRTHDAY))), |el| {
                            let label = t("own_suggest_a_birthday").to_string();
                            el.child(
                                clickable(row("birthday", "chat_input_gift", label, "windowBoldFg"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.ask_offer_birthday(user, window, cx)
                                    })),
                            )
                        })
                        .when(person.contact, |el| {
                            let label = t("lng_info_edit_contact").to_string();
                            el.child(
                                clickable(row("rename", "menu_edit", label, "windowBoldFg")).on_click(cx.listener(
                                    move |this, _, window, cx| this.ask_contact_name(user, window, cx),
                                )),
                            )
                        })
                        .when(person.contact, |el| {
                            let label = t("own_contact_photo").to_string();
                            el.child(
                                clickable(row("face", "info_media_photo", label, "windowBoldFg"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.ask(Dialog::Face { user }, window, cx)
                                    })),
                            )
                        })
                        .child(
                            clickable(row("block", "info_block", label.into(), color)).on_click(
                                cx.listener(move |this, _, window, cx| {
                                    this.press_block(user, blocked, window, cx)
                                }),
                            ),
                        ),
                )
            })
            .children(self.chat(peer).is_some_and(|chat| chat.kind == ChatKind::Channel).then(|| {
                clickable(row("similar", "menu_channel", t("lng_channels_recommended").into(), "windowBoldFg"))
                    .mt(px(6.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_similar(peer, window, cx)
                    }))
            }))
            .children((profile.topic == 0 && self.may_manage(peer)).then(|| {
                clickable(row("manage", "menu_manage", t("lng_profile_action_short_manage").into(), "windowBoldFg"))
                    .mt(px(6.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_manage(peer, crate::groups::manage::Page::Main, window, cx)
                    }))
            }))
            .when(profile.topic == 0 && !profile.members.is_empty(), |el| el.child(gap()).child(self.profile_members(profile, scale, cx)));
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(page)
            .child(crate::kit::scroll::bar(&profile.scroll))
            .child(self.render_cover(profile, width, alone, scale, cx))
            .child(wheel.absolute().inset_0())
            .into_any_element()
    }

    /// Members::setupHeader, and the list with the search in it
    fn profile_members(&self, profile: &Profile, scale: f32, cx: &mut Context<Self>) -> Div {
        let peer = profile.peer;
        let button = |id: &'static str, name: &'static str, right: f32| {
            div()
                .id(id)
                .absolute()
                .right(px(right))
                .top(px(7.))
                .size(px(40.))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(icon(name, c("windowBoldFg"), scale))
        };
        let head = div().relative().h(px(56.)); // infoMembersHeader
        let head = match &profile.crowd.find {
            Some(find) => head
                .child(div().absolute().left(px(23.)).right(px(60.)).top(px(17.)).child(find.clone()))
                .child(button("members-find", "info_close", 8.).on_click(cx.listener(|this, _, window, cx| this.crowd_find(window, cx)))),
            None => head
                .child(icon("info_members", c("windowBoldFg"), scale).absolute().left(px(20.)).top(px(16.)))
                .child(
                    div()
                        .absolute()
                        .left(px(79.))
                        .top(px(19.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowBoldFg"))
                        .child(t("lng_profile_participants_section")),
                )
                .child(button("members-find", "info_search", 8.).on_click(cx.listener(|this, _, window, cx| this.crowd_find(window, cx))))
                .when(self.chat(peer).is_some_and(|chat| chat.power.invite), |el| {
                    el.child(button("add-members", "info_add_member", 50.).on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_adding(peer, window, cx)
                    })))
                }),
        };
        let searched = !profile.crowd.query.is_empty();
        let shown = if searched { &profile.crowd.found } else { &profile.members };
        div()
            .child(head)
            .children(shown.iter().map(|&id| {
                self.peer_row(id, Some(self.role_of(peer, id)), cx)
                    .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &gpui::MouseDownEvent, _, cx| {
                        this.open_member_menu(peer, id, event.position, cx);
                    }))
            }))
            .when(searched && shown.is_empty() && !self.crowd_goes_on(profile), |el| {
                el.child(div().p(px(20.)).flex().justify_center().text_color(c("windowSubTextFg")).child(t("lng_blocked_list_not_found")))
            })
            .when(self.crowd_goes_on(profile), |el| el.child(self.when_near(cx, |this, cx| this.load_crowd(cx))))
    }

    /// A person or group in a list: infoMembersList.
    /// A chat, or a member with what they are in the group.
    pub fn peer_row(&self, id: i64, role: Option<String>, cx: &mut Context<Self>) -> Stateful<Div> {
        let (name, mut status, online, photo) = self.peer(id);
        let chat = role.is_none();
        let role = role.unwrap_or_default();
        // MemberListRow::refreshStatus
        if let Some(profile) = self.profile.as_ref().filter(|_| !chat && self.people.get(&id).is_some_and(|p| p.bot)) {
            let reads = profile.crowd.readers.contains(&id) || !role.is_empty();
            status = t(if reads { "lng_status_bot_reads_all" } else { "lng_status_bot_not_reads_all" }).into();
        }
        let line = || div().absolute().left(px(79.)).right(px(12.)).h(px(18.)).truncate();
        let status_fg = if online { "contactsStatusFgOnline" } else { "contactsStatusFg" };
        div()
            .id(("peer", id as u64))
            .relative()
            .flex_none()
            .h(px(54.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(avatar(id, &name, photo.as_ref(), 42.).absolute().left(px(18.)).top(px(6.)))
            .child(
                line()
                    .top(px(9.))
                    .flex()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("windowBoldFg"))
                            .child(emoji::text(&name)),
                    )
                    .when(!role.is_empty(), |el| {
                        let small = div().flex_none().text_size(px(12.)).text_color(c("windowSubTextFg"));
                        el.child(small.child(emoji::text(&role)))
                    }),
            )
            .child(line().top(px(28.)).text_color(c(status_fg)).child(status))
            .on_click(cx.listener(move |this, _, window, cx| {
                if chat {
                    this.section_forward();
                    this.open_peer(id, window, cx)
                } else {
                    this.open_profile(id, cx)
                }
            }))
    }

    /// Opens the chat of a message and scrolls to it if it is loaded.
    pub fn show_message(
        &mut self,
        chat: i64,
        message: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if crate::people::tunes_shown::is_shown(message) {
            self.open_profile(chat, cx);
        } else if self.chat(chat).is_some_and(|chat| chat.forum) {
            self.show_in_topic(chat, message, window, cx);
        } else if self.chat(chat).is_some() {
            let leaves = self.selected != Some(chat) || self.thread.is_some();
            let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                this.show_message(chat, message, window, cx)
            };
            if leaves && self.record_first(window, cx, again) {
                return;
            }
            self.open_at(chat, true, window, cx);
            self.jump_to(message, cx);
        }
    }

    pub fn open_peer(&mut self, peer: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.open_peer_then(peer, |_, _, _| {}, window, cx)
    }

    /// The same, and `then` when the chat was opened, which may be later.
    pub fn open_peer_then(
        &mut self,
        peer: i64,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.drawer = false;
        if self.chat(peer).is_some() {
            self.open(peer, window, cx);
            then(self, window, cx);
        } else if self.people.contains_key(&peer) {
            self.write_to_then(peer, then, window, cx);
        } else {
            self.notify_user(t("own_the_chat_is_still").into(), cx);
        }
    }

    /// The main menu behind the button at the top left.
    pub fn render_drawer(&self, too_large: bool, scale: f32, cx: &mut Context<Self>) -> Div {
        let me = self.me;
        let person = self.people.get(&me).cloned().unwrap_or_default();
        let photo = self.files.get(&person.photo);
        let archive = self.layout.archive_in_menu
            && self.chats.iter().any(|chat| chat.lists.contains_key(&model::ARCHIVE));
        let item = |id: &'static str, name: &'static str, label: &'static str| {
            div()
                .id(id)
                .relative()
                .h(px(40.))
                .pl(px(61.))
                .pt(px(11.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowBoldFg"))
                .child(icon(name, c("menuIconFg"), scale).absolute().left(px(21.)).top(px(8.)))
                .child(label)
        };
        let phone = match person.phone.as_str() {
            "" => String::new(),
            phone => format!("+{phone}"),
        };
        // mainMenuCoverNameLeft
        let line = |top: f32| div().absolute().left(px(26.)).right(px(24.)).top(px(top)).truncate();
        div()
            .absolute()
            .inset_0()
            .occlude()
            .bg(c("layerBg"))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.drawer = false;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .relative()
                    .w(px(274.)) // mainMenuWidth
                    .h_full()
                    .flex()
                    .flex_col()
                    .bg(c("windowBg"))
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(
                        div()
                            .relative()
                            .flex_none()
                            .h(px(134.)) // mainMenuCoverHeight
                            .border_b_1()
                            .border_color(c("shadowFg"))
                            .child(avatar(me, &person.name, photo, 48.).absolute().left(px(24.)).top(px(20.)))
                            .child(
                                line(84.)
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(c("windowBoldFg"))
                                    .child(emoji::text(&person.name)),
                            )
                            .child(line(103.).text_color(c("windowSubTextFg")).child(phone))
                            .children(too_large.then(|| self.scale_reset(scale, cx))),
                    )
                    .child(crate::kit::scroll::scrolled(
                        "menu-scroll",
                        div()
                            .id("menu-items")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .py(px(8.))
                            .children(self.account_rows(scale, cx))
                            .child(item("menu-profile", "menu_profile", t("lng_menu_my_profile")).on_click(
                                cx.listener(move |this, _, _, cx| this.open_profile(me, cx)),
                            ))
                            .children(self.side_bot_rows(scale, cx))
                            .child(
                                item("menu-saved", "menu_saved_messages", t("lng_saved_messages")).on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.open_peer(me, window, cx)
                                    }),
                                ),
                            )
                            .child(item("menu-story", "menu_add", t("lng_story_post_title")).on_click(
                                cx.listener(|this, _, window, cx| this.new_story(window, cx)),
                            ))
                            .child(item("menu-group", "menu_groups_create", t("lng_create_group_title")).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.ask_making(false, window, cx)
                                }),
                            ))
                            .child(item("menu-channel", "menu_channel", t("lng_create_channel_title")).on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.ask_making(true, window, cx)
                                }),
                            ))
                            .child(item("menu-contacts", "menu_profile", t("lng_contacts_header")).on_click(
                                cx.listener(|this, _, window, cx| this.ask_contacts(window, cx)),
                            ))
                            .child(item("menu-calls", "menu_calls_receive", t("lng_call_box_title")).on_click(
                                cx.listener(|this, _, window, cx| this.ask_calls(window, cx)),
                            ))
                            .children(self.layout.lock.is_some().then(|| {
                                item("menu-lock", "menu_lock", t("lng_blocked_list_confirm_ok")).on_click(
                                    cx.listener(|this, _, _, cx| this.ask_lock(cx)),
                                )
                            }))
                            .child(item("menu-link-call", "menu_video_chat", t("own_call_by_link")).on_click(
                                cx.listener(|this, _, window, cx| this.make_link_call(window, cx)),
                            ))
                            .child(item("menu-downloads", "menu_download", t("lng_all_downloads")).on_click(
                                cx.listener(|this, _, window, cx| this.open_downloads(window, cx)),
                            ))
                            // setupArchive: while the archive is not in the list
                            .children(archive.then(|| {
                                let item = item("menu-archive", "menu_archive", t("lng_archived_name")).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.drawer = false;
                                        this.show_folder(model::ARCHIVE, window, cx);
                                    }),
                                );
                                self.archive_right_click(item, cx)
                            }))
                            .child({
                                let (name, label) = if self.layout.quiet {
                                    ("menu_mute", t("own_notifications_are_off"))
                                } else {
                                    ("menu_unmute", t("own_notifications_are_on"))
                                };
                                item("menu-notifications", name, label).on_click(
                                    cx.listener(|this, _, _, cx| this.toggle_notifications(cx)),
                                )
                            })
                            .child(
                                item("menu-settings", "menu_settings", t("lng_bot_settings")).on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.open_settings(window, cx)
                                    }),
                                ),
                            )
                            .child(
                                // itemToggleShift leaves 17 to the right of the switch.
                                item("menu-night", "menu_night_mode", crate::kit::lang::t("lng_menu_night_mode"))
                                    .child(
                                        // mainMenu.itemToggle and defaultMenuToggle
                                        crate::settings::window::switch_of(
                                            "menu-night-switch",
                                            self.layout.themes.dark,
                                            "mainMenuCoverBg",
                                            "menuIconFg",
                                        )
                                            .absolute()
                                            .right(px(17.))
                                            .top(px(11.)),
                                    )
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.theme_toggle_night(window, cx)
                                    })),
                            ),
                        |bar| bar.solid(),
                    ))
                    .child(self.swipe_area("menu", Goal::Shut, false, cx)),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cover_becomes_a_top_bar() {
        assert_eq!(cover_left(0.), (236., 1., 1.));
        // The photo and the name go first, then the buttons.
        assert_eq!(cover_left(56.), (180., 0.5, 1.));
        assert_eq!(cover_left(112.), (124., 0., 1.));
        assert_eq!(cover_left(174.).2, 0.);
        assert_eq!(cover_left(900.), (56., 0., 0.));
        // Two steps of the wheel fold it, and two unfold it again.
        assert_eq!([wheel_stop(0., 54.), wheel_stop(112., 54.), wheel_stop(180., 54.)], [112., 180., 234.]);
        assert_eq!([wheel_stop(234., -54.), wheel_stop(180., -54.), wheel_stop(112., -54.)], [180., 112., 0.]);
    }

    #[test]
    fn links_are_found() {
        let link = |text| find_link(text);
        assert_eq!(link("см. https://a.example/x?y=1."), Some("https://a.example/x?y=1".into()));
        assert_eq!(link("(t.me/durov)"), Some("https://t.me/durov".into()));
        for text in ["", "просто текст", "file.txt", "3.14", "a:b.com", "javascript:alert(1).com", "https://"] {
            assert_eq!(link(text), None, "{text}");
        }
    }

    #[test]
    fn sections_are_counted_in_russian() {
        assert_eq!(Section::Photos.counted(1), "1 фотография");
        assert_eq!(Section::Voices.counted(3), "3 голосовых сообщения");
        assert_eq!(Section::Files.counted(11), "11 файлов");
    }
}
