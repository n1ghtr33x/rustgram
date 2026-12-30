//! Profiles of people, groups and channels, and the main menu.

use crate::{
    chats::swipe::Goal,
    kit::anim,
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    telegram::model::{self, CardKind, ChatKind, Media, MediaKind, Message},
    media::playback::Action,
    kit::theme::c,
    ui::{Rustgram, avatar, menu_item, popup},
    media::viewer::{Shot, shots},
};
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, Div, FontWeight, HitboxBehavior, MouseButton, ObjectFit,
    Pixels, Point, ScrollDelta, ScrollEvent, ScrollHandle, Stateful, Window, canvas, div, img, point, prelude::*, px,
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
        }
    }

    fn title(self) -> &'static str {
        match self {
            Self::Photos => "Фотографии",
            Self::Videos => "Видео",
            Self::Files => "Файлы",
            Self::Links => "Ссылки",
            Self::Voices => "Голосовые сообщения",
            Self::Music => "Аудиофайлы",
            Self::Gifs => "GIF",
            Self::Groups => "Общие группы",
            Self::Stories => "Истории",
            Self::OldStories => "Архив историй",
            Self::Tunes => "Музыка",
        }
    }

    fn counted(self, n: i32) -> String {
        let forms = match self {
            Self::Photos => ["фотография", "фотографии", "фотографий"],
            Self::Videos => ["видео"; 3],
            Self::Files => ["файл", "файла", "файлов"],
            Self::Links => ["ссылка", "ссылки", "ссылок"],
            Self::Voices => {
                ["голосовое сообщение", "голосовых сообщения", "голосовых сообщений"]
            }
            Self::Music => ["аудиофайл", "аудиофайла", "аудиофайлов"],
            Self::Gifs => ["GIF"; 3],
            Self::Groups => ["общая группа", "общие группы", "общих групп"],
            Self::Stories => ["история", "истории", "историй"],
            Self::OldStories => ["история в архиве", "истории в архиве", "историй в архиве"],
            Self::Tunes => ["песня в профиле", "песни в профиле", "песен в профиле"],
        };
        format!("{n} {}", model::plural(n, forms))
    }

    fn holds(self, message: &Message) -> bool {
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
            Self::Groups | Self::Stories | Self::OldStories | Self::Tunes => false,
        }
    }
}

/// The line of a profile that opens the channel of the person
pub const PERSONAL: &str = "Личный канал";

pub struct Profile {
    /// The chat or person shown
    pub peer: i64,
    /// The person, or the chat itself for groups and channels
    pub user: i64,
    pub gifts: i32,
    pub blocked: bool,
    /// The channel that a person shows in the profile, or zero
    pub personal: i64,
    /// Values and what they are, such as a phone number
    pub lines: Vec<(String, &'static str)>,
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
    pub loading: bool,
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

fn top_button(id: &'static str, name: &'static str, scale: f32) -> Stateful<Div> {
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
    fn peer(&self, id: i64) -> (String, String, bool, Option<PathBuf>) {
        // The chat with oneself is «Избранное», but the profile has a name.
        if let Some(chat) = self.chat(id).filter(|_| id != self.me) {
            return (chat.title.clone(), chat.status.clone(), chat.online, chat.photo.clone());
        }
        let person = self.people.get(&id).cloned().unwrap_or_default();
        (person.name, person.status, person.online, self.files.get(&person.photo).cloned())
    }

    /// Opens a profile, or closes it when it is the one shown.
    pub fn toggle_profile(&mut self, peer: i64, cx: &mut Context<Self>) {
        if self.profile.as_ref().is_some_and(|profile| profile.peer == peer) {
            self.profile = None;
            cx.notify();
        } else {
            self.open_profile(peer, cx);
        }
    }

    pub fn open_profile(&mut self, peer: i64, cx: &mut Context<Self>) {
        self.drawer = false;
        let user = self.chat(peer).map_or(peer, |chat| chat.peer);
        let mut profile = Profile {
            peer,
            user,
            gifts: if self.td.is_none() && user > 0 { 2 } else { 0 },
            blocked: false,
            personal: 0,
            lines: Vec::new(),
            counts: Vec::new(),
            members: Vec::new(),
            groups: Vec::new(),
            photos: Vec::new(),
            section: None,
            shared: Vec::new(),
            stories: Vec::new(),
            next: 0,
            loading: false,
            scroll: ScrollHandle::new(),
            roll: Rc::default(),
        };
        if let Some(person) = self.people.get(&user) {
            if !person.phone.is_empty() {
                profile.lines.push((format!("+{}", person.phone), "Телефон"));
            }
            if !person.username.is_empty() {
                profile.lines.push((format!("@{}", person.username), "Имя пользователя"));
            }
        }
        if self.td.is_none() {
            // Made-up chats have everything at hand.
            if user == 3 {
                profile.personal = 101;
                profile.lines.push((self.chat_name(101), PERSONAL));
            }
            if let Some(note) = self.notes.get(&user).filter(|note| !note.is_empty()) {
                profile.lines.push((note.clone(), crate::settings::account::NOTE));
            }
            if let Some(chat) = self.chat(peer) {
                let count = |s: Section| chat.messages.iter().filter(|m| s.holds(m)).count() as i32;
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
        self.profile = Some(profile);
        let group = self.chat(peer).is_some_and(|chat| chat.kind != ChatKind::Private);
        if group && self.td.is_none() {
            self.load_known(peer, cx);
        }
        self.load_profile(peer, cx);
        self.count_stories(peer, cx);
        cx.notify();
    }

    /// One step back in the profile, or out of it. Returns whether there was one.
    pub fn profile_back(&mut self) -> bool {
        match &mut self.profile {
            Some(profile) if profile.section.is_some() => {
                profile.section = None;
                profile.shared.clear();
            }
            profile => return profile.take().is_some(),
        }
        true
    }

    fn open_section(&mut self, section: Section, cx: &mut Context<Self>) {
        let Some(peer) = self.profile.as_ref().map(|profile| profile.peer) else { return };
        let tunes = self.td.is_none() && section == Section::Tunes;
        let tunes = tunes.then(|| self.demo_tunes());
        let demo = self.td.is_none().then(|| self.chat(peer)).flatten().map(|chat| {
            chat.messages.iter().rev().filter(|m| section.holds(m)).cloned().collect::<Vec<_>>()
        });
        let Some(profile) = &mut self.profile else { return };
        profile.section = Some(section);
        profile.shared = tunes.or(demo).unwrap_or_default();
        profile.stories.clear();
        profile.next = 0;
        if section == Section::Stories {
            self.load_albums(peer, cx);
        }
        if section != Section::Groups {
            self.load_shared(cx);
        }
        cx.notify();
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
            page.child(
                div()
                    .flex_none()
                    .h(px(54.)) // infoTopBarHeight
                    .flex()
                    .items_center()
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .child(top_button("profile-back", "info_back", scale).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.profile_back();
                            cx.notify();
                        },
                    )))
                    .child(
                        div()
                            .flex_1()
                            .pl(px(6.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("windowBoldFg"))
                            .child(section.title()),
                    )
                    .when(!alone, |el| {
                        el.child(top_button("profile-close", "info_close", scale).on_click(
                            cx.listener(|this, _, _, cx| {
                                this.profile = None;
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(self.render_section(profile, section, width, scale, cx))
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
        let (name, status, online, photo) = self.peer(peer);
        let chat = self.chat(peer);
        let (user, person) = (profile.user, profile.user > 0);
        let badge_of = self.chat(peer).map_or(peer, |chat| chat.peer);
        let tint = crate::people::tints::behind(badge_of);
        let tinted = tint.is_some();
        // infoProfileTopBarActionButtonBgOpacity
        let button_bg = if tinted { gpui::black().opacity(0.16) } else { c("boxBg").opacity(0.84) };
        // A chosen colour is dark in every theme.
        let fg = c(if tinted { "windowFgActive" } else { "windowBoldFg" });
        let (height, left, buttons) = cover_left(-profile.scroll.offset().y.as_f32());
        let between = |bar: f32, cover: f32| bar + (cover - bar) * left;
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
                        .w_full()
                        // infoProfileTopBarActionButtonTextTop; it shrinks to its middle.
                        .top(px(half + 15. - (half - 15.) * words))
                        .text_center()
                        .text_size(px(11. * words))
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
        let close = cx.listener(|this, _: &ClickEvent, _, cx| {
            this.profile = None;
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
                    .child(avatar(peer, &name, photo.as_ref(), side))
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
                    .children(self.badge(badge_of, false, scale)),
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
                        .child(action("profile-chat", "profile_message", "Чат").on_click(cx.listener(
                            move |this, _, window, cx| {
                                this.section_forward();
                                this.open_peer(peer, window, cx)
                            },
                        )))
                        .children(chat.filter(|_| user != self.me).map(|chat| {
                            let muted = chat.muted;
                            let name = if muted { "profile_unmute" } else { "profile_mute" };
                            action("profile-mute", name, "Звук").on_click(cx.listener(
                                move |this, event: &ClickEvent, _, cx| {
                                    if muted {
                                        this.set_muted(peer, false, cx);
                                        this.notify_user("Уведомления включены".into(), cx);
                                    } else {
                                        let at = event.position();
                                        this.open_chat_menu(peer, at, cx);
                                        this.mute_open((peer, None), at, cx);
                                    }
                                },
                            ))
                        }))
                        .when(person && user != self.me, |el| {
                            el.child(action("profile-call", "profile_call", "Звонок").on_click(
                                cx.listener(move |this, _, _, cx| this.open_call(user, cx)),
                            ))
                        })
                        .child(action("profile-more", "profile_profile_more", "Ещё").on_click(
                            cx.listener(|this, event: &ClickEvent, _, cx| {
                                this.profile_menu = Some(event.position());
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
        let person = self.people.get(&user).filter(|_| user > 0).cloned();
        let other = person.as_ref().filter(|_| user != self.me);
        let gap = || div().flex_none().h(px(8.)).bg(c("boxDividerBg"));
        let id = (user.to_string(), "ID");
        let personal = profile.personal;
        let lines = profile.lines.iter().cloned().chain([id]).enumerate().map(|(i, (value, label))| {
            let copied = value.clone();
            let link = value.strip_prefix('@').map(|name| format!("https://t.me/{name}"));
            div()
                .id(("line", i))
                .relative()
                .pl(px(23.)) // infoProfileLabeledPadding
                .pr(px(if link.is_some() { 60. } else { 20. }))
                .pt(px(9.))
                .pb(px(7.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .child(
                    div()
                        .when(link.is_some() || label == PERSONAL, |el| {
                            el.text_color(c("windowActiveTextFg"))
                        })
                        .child(emoji::text(&value)),
                )
                .child(div().mt(px(3.)).text_color(c("windowSubTextFg")).child(label))
                .on_click(cx.listener(move |this, _, window, cx| {
                    if label == PERSONAL {
                        this.section_forward();
                        return this.open_far(personal, window, cx);
                    }
                    crate::app::hidden::copy(cx, ClipboardItem::new_string(copied.clone()));
                    this.notify_user("Скопировано".into(), cx);
                }))
                .children(link.map(|link| {
                    div()
                        .id("profile-qr")
                        .absolute()
                        .right(px(15.))
                        .top(px(10.))
                        .size(px(34.)) // infoProfileLabeledButtonQr
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("menu_qr_code", c("windowActiveTextFg"), scale))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.ask(Dialog::Qr(link.clone()), window, cx);
                        }))
                }))
        });
        let lines: Vec<_> = lines.collect();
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
                        // infoSharedMediaButtonIconPosition; the gift has smaller margins
                        .left(px(if name == "chat_input_gift" { 24. } else { 20. }))
                        .top(px(if name == "chat_input_gift" { 7. } else { 3. })),
                )
                .child(emoji::text(&label))
        };
        let clickable = |el: Stateful<Div>| el.cursor_pointer().hover(|s| s.bg(c("windowBgOver")));
        let gifts = (profile.gifts > 0).then(|| {
            let forms = ["подарок", "подарка", "подарков"];
            let label = format!("{} {} 🎁", profile.gifts, model::plural(profile.gifts, forms));
            row("gifts", "chat_input_gift", label, "windowBoldFg")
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
                                .child("ДОБАВИТЬ КОНТАКТ")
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
                        clickable(row(section.title(), section.icon(), label, "windowBoldFg"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.open_section(section, cx)
                            }))
                    }),
                ))
            })
            .when_some(other, |el, person| {
                let blocked = profile.blocked;
                let (label, color) = if blocked {
                    ("Разблокировать", "lightButtonFg")
                } else {
                    ("Заблокировать", "attentionButtonFg")
                };
                el.child(gap()).child(
                    div()
                        .py(px(8.))
                        .when(!person.phone.is_empty(), |el| {
                            let label = "Поделиться контактом".to_string();
                            el.child(
                                clickable(row("share", "info_share", label, "windowBoldFg"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.ask(Dialog::Pick { user }, window, cx)
                                    })),
                            )
                        })
                        .when(person.contact && !profile.lines.iter().any(|(_, what)| *what == "День рождения"), |el| {
                            let label = "Предложить день рождения".to_string();
                            el.child(
                                clickable(row("birthday", "chat_input_gift", label, "windowBoldFg"))
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.ask_offer_birthday(user, window, cx)
                                    })),
                            )
                        })
                        .when(person.contact, |el| {
                            let label = "Фото контакта".to_string();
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
            .children(self.chat(peer).is_some_and(|chat| chat.kind == model::ChatKind::Channel).then(|| {
                clickable(row("similar", "menu_channel", "Похожие каналы".into(), "windowBoldFg"))
                    .mt(px(6.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_similar(peer, window, cx)
                    }))
            }))
            .children(self.may_manage(peer).then(|| {
                clickable(row("manage", "menu_manage", "Управление".into(), "windowBoldFg"))
                    .mt(px(6.))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.ask_manage(peer, crate::groups::manage::Page::Main, window, cx)
                    }))
            }))
            .when(!profile.members.is_empty(), |el| {
                el.child(gap())
                    .child(
                        row("members", "info_members", "Участники".into(), "windowBoldFg")
                            .mt(px(6.)),
                    )
                    .children(self.chat(peer).filter(|chat| chat.power.invite).map(|_| {
                        let label = "Добавить участников".to_string();
                        clickable(row("add-members", "menu_invite", label, "lightButtonFg")).on_click(
                            cx.listener(move |this, _, window, cx| {
                                this.ask_manage(peer, crate::groups::manage::Page::Add, window, cx)
                            }),
                        )
                    }))
                    .children(profile.members.iter().map(|&id| {
                        let role = self.role_of(peer, id);
                        self.peer_row(id, false, cx)
                            .when(!role.is_empty(), |el| {
                                el.child(
                                    div()
                                        .absolute()
                                        .right(px(12.))
                                        .top(px(9.))
                                        .pl(px(8.))
                                        .bg(c("windowBg"))
                                        .text_size(px(12.))
                                        .text_color(c("windowSubTextFg"))
                                        .child(emoji::text(&role)),
                                )
                            })
                            .on_mouse_down(MouseButton::Right, cx.listener(
                                move |this, event: &gpui::MouseDownEvent, _, cx| {
                                    this.member_menu = Some((peer, id, event.position));
                                    cx.notify();
                                },
                            ))
                    }))
            });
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

    fn press_block(&mut self, user: i64, blocked: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.profile_menu = None;
        if blocked {
            self.set_blocked(user, false, cx);
        } else {
            self.ask(Dialog::Block { user }, window, cx);
        }
    }

    /// What the button with three dots shows.
    pub fn render_profile_menu(
        &self,
        at: Point<Pixels>,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let profile = self.profile.as_ref()?;
        let (user, blocked) = (profile.user, profile.blocked);
        let person = self.people.get(&user).filter(|_| user > 0 && user != self.me);
        let copy = |id: &'static str, name: &'static str, label: &'static str, text: String| {
            menu_item(id, name, label, scale).on_click(cx.listener(move |this, _, _, cx| {
                this.profile_menu = None;
                crate::app::hidden::copy(cx, ClipboardItem::new_string(text.clone()));
                this.notify_user("Скопировано".into(), cx);
            }))
        };
        let mut items = vec![copy("menu-id", "menu_copy", "Копировать ID", user.to_string())];
        let link = profile.lines.iter().find_map(|(value, _)| match value.strip_prefix('@') {
            Some(name) => Some(format!("https://t.me/{name}")),
            None => value.starts_with("https://t.me/").then(|| value.clone()),
        });
        items.extend(link.map(|link| copy("menu-link", "menu_copy", "Копировать ссылку", link)));
        if let Some(person) = person {
            if !person.phone.is_empty() {
                items.push(
                    menu_item("menu-share", "menu_share", "Поделиться контактом", scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.ask(Dialog::Pick { user }, window, cx)
                        }),
                    ),
                );
            }
            if person.contact {
                items.push(
                    menu_item("menu-contact", "menu_delete", "Удалить контакт", scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.ask(Dialog::RemoveContact { user }, window, cx)
                        }),
                    ),
                );
            } else if !person.bot {
                items.push(
                    menu_item("menu-contact", "menu_invite", "Добавить контакт", scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.profile_menu = None;
                            this.ask_contact(user, window, cx)
                        }),
                    ),
                );
            }
            let secret = self.chat(profile.peer).is_some_and(|chat| chat.secret.is_some());
            if !secret && self.may_be_secret(user) {
                items.push(
                    menu_item("menu-secret", "menu_lock", "Начать секретный чат", scale).on_click(
                        cx.listener(move |this, _, window, cx| {
                            this.ask_secret(crate::chats::secret::Ask::Start { user }, window, cx)
                        }),
                    ),
                );
            }
            let label = if blocked { "Разблокировать" } else { "Заблокировать" };
            items.push(menu_item("menu-block", "menu_block", label, scale).on_click(cx.listener(
                move |this, _, window, cx| this.press_block(user, blocked, window, cx),
            )));
        }
        Some(popup(
            at,
            items,
            cx.listener(|this, _, _, cx| {
                this.profile_menu = None;
                cx.notify();
            }),
        ))
    }

    /// A person or group in a list: infoMembersList.
    fn peer_row(&self, id: i64, chat: bool, cx: &mut Context<Self>) -> Stateful<Div> {
        let (name, status, online, photo) = self.peer(id);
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
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowBoldFg"))
                    .child(emoji::text(&name)),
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

    fn render_section(
        &self,
        profile: &Profile,
        section: Section,
        width: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = div().id("section").flex_1().min_h_0().overflow_y_scroll().py(px(6.));
        let scrolled = |list| crate::kit::scroll::scrolled("section-scroll", list, |bar| bar).into_any_element();
        if section == Section::Groups {
            return scrolled(base.children(profile.groups.iter().map(|id| self.peer_row(*id, true, cx))));
        }
        let album = matches!(section, Section::Stories | Section::OldStories);
        let grid = matches!(section, Section::Photos | Section::Videos | Section::Gifs);
        let base = if album {
            base.children(self.album_bar(profile, cx)).child(self.render_album(profile, width, cx))
        } else if grid {
            // infoMediaLeft 3, infoMediaSkip 2
            let columns = ((width - 6.) / 110.).floor().max(3.);
            let side = ((width - 7. - (columns - 1.) * 2.) / columns).floor();
            base.child(
                div().px(px(3.)).flex().flex_wrap().gap(px(2.)).children(
                    profile.shared.iter().map(|message| self.tile(profile.peer, message, side, cx)),
                ),
            )
        } else {
            base.children(
                profile.shared.iter().map(|m| self.shared_row(profile.peer, m, section, scale, cx)),
            )
        };
        let note = |text: &'static str| {
            div().p(px(20.)).text_color(c("windowSubTextFg")).flex().justify_center().child(text)
        };
        let base = base
            .when(profile.loading, |el| el.child(note("Загрузка...")))
            .when(!profile.loading && profile.shared.is_empty() && profile.stories.is_empty(), |el| {
                el.child(note("Здесь пока ничего нет"))
            })
            .when(!profile.loading && profile.next != 0, |el| {
                el.child(
                    div()
                        .id("more")
                        .p(px(16.))
                        .flex()
                        .justify_center()
                        .cursor_pointer()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowActiveTextFg"))
                        .child("Показать ещё")
                        .on_click(cx.listener(|this, _, _, cx| this.load_shared(cx))),
                )
            });
        scrolled(base)
    }

    fn tile(
        &self,
        chat: i64,
        message: &Message,
        side: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let (id, media) = (message.id, message.media.clone());
        let gif = media.as_ref().is_some_and(|media| media.kind == MediaKind::Gif);
        let clip = media.as_ref().and_then(|media| media.clip);
        let layer = |image: gpui::Img| {
            image.absolute().left_0().top_0().size_full().object_fit(ObjectFit::Cover)
        };
        let picture = |media: &Media| {
            self.files.get(&media.thumb).or_else(|| self.files.get(&media.file)).cloned()
        };
        div()
            .id(("tile", id as u64))
            .relative()
            .flex_none()
            .size(px(side))
            .overflow_hidden()
            .bg(c("windowBgOver"))
            .cursor_pointer()
            .children(media.as_ref().and_then(|m| m.preview.clone()).map(|p| layer(img(p))))
            .children(media.as_ref().and_then(picture).map(|path| layer(img(path))))
            .children(clip.map(|clip| {
                div()
                    .absolute()
                    .left(px(4.))
                    .bottom(px(4.))
                    .px(px(5.))
                    .rounded(px(9.))
                    .bg(c("msgDateImgBg"))
                    .text_color(c("msgDateImgFg"))
                    .text_size(px(12.))
                    .child(if gif { "GIF".into() } else { model::duration(clip.seconds) })
            }))
            .on_click(cx.listener(move |this, _, window, cx| {
                if gif {
                    this.section_forward();
                    this.show_message(chat, id, window, cx);
                    return;
                }
                let mut found = this
                    .profile
                    .as_ref()
                    .map(|profile| shots(chat, &profile.shared))
                    .unwrap_or_default();
                // Older ones to the left, as in the chat.
                found.reverse();
                this.view(found, id, window, cx);
            }))
    }

    fn shared_row(
        &self,
        chat: i64,
        message: &Message,
        section: Section,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = message.id;
        let file = message
            .card
            .as_ref()
            .map(|card| card.file)
            .or(message.media.as_ref().and_then(|media| media.clip).map(|clip| clip.file))
            .unwrap_or(0);
        let playing = self.playing.borrow();
        let player = playing.as_ref().filter(|player| player.plays(chat, id));
        let paused = player.is_none_or(|player| player.state.paused);
        let loaded = self.files.contains_key(&file);
        let transfer = self.progress.get(&file).filter(|_| !loaded);
        let date = model::date_time(message.date);
        let (name, title, detail) = match section {
            Section::Links => {
                let link = find_link(&message.text).unwrap_or_default();
                ("info_media_link", link, format!("{} · {date}", message.sender))
            }
            Section::Voices => {
                let seconds = match (&message.card, &message.media) {
                    (Some(card), _) => match card.kind {
                        CardKind::Voice { seconds, .. } => seconds,
                        _ => 0,
                    },
                    (_, Some(media)) => media.clip.map_or(0, |clip| clip.seconds),
                    _ => 0,
                };
                let name = if paused { "history_file_play" } else { "history_file_pause" };
                (name, message.sender.clone(), format!("{} · {date}", model::duration(seconds)))
            }
            Section::Music | Section::Tunes => {
                let (title, seconds) = match message.card.as_ref().map(|card| &card.kind) {
                    Some(CardKind::Song { name, seconds, .. }) => (name.clone(), *seconds),
                    _ => (String::new(), 0),
                };
                let name = if paused { "history_file_play" } else { "history_file_pause" };
                let length = model::duration(seconds);
                // A song in a profile has no date.
                let about = if message.date == 0 { length } else { format!("{length} · {date}") };
                (name, title, about)
            }
            _ => {
                let (title, size) = match &message.card {
                    Some(card) => match &card.kind {
                        CardKind::Document { name } => (name.clone(), card.size),
                        _ => (String::new(), card.size),
                    },
                    None => (String::new(), 0),
                };
                let name =
                    if loaded { "history_file_document" } else { "history_file_download" };
                (name, title, format!("{} · {date}", model::file_size(size)))
            }
        };
        let name = if transfer.is_some() { "history_file_cancel" } else { name };
        let detail = transfer.map_or(detail, |(done, total)| model::transferred(*done, *total));
        let line = || div().absolute().left(px(74.)).right(px(12.)).h(px(18.)).truncate();
        let text = message.text.clone();
        div()
            .id(("shared", id as u64))
            .relative()
            .h(px(60.))
            .cursor_pointer()
            .hover(|s| s.bg(c("windowBgOver")))
            .child(
                div()
                    .absolute()
                    .left(px(18.))
                    .top(px(8.))
                    .size(px(44.))
                    .rounded(px(22.))
                    .bg(c("msgFileInBg"))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon(name, c("historyFileInIconFg"), scale))
                    .children(transfer.map(|(done, total)| {
                        let share = *done as f32 / (*total).max(1) as f32;
                        crate::kit::radial::radial("radial", share, c("historyFileInRadialFg")).absolute().inset(px(3.))
                    })),
            )
            .child(
                line()
                    .top(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowBoldFg"))
                    .child(emoji::text(&title)),
            )
            .child(line().top(px(31.)).text_color(c("windowSubTextFg")).child(detail))
            .on_click(cx.listener(move |this, _, _, cx| match section {
                Section::Links => {
                    if let Some(link) = find_link(&text) {
                        cx.open_url(&link);
                    }
                }
                Section::Voices | Section::Music | Section::Tunes => {
                    this.press(chat, id, file, Action::Play, cx)
                }
                _ => this.press(chat, id, file, Action::Reveal, cx),
            }))
            .when(section == Section::Tunes && chat == self.me, |el| {
                el.child(
                    div()
                        .id(("tune-gone", id as u64))
                        .absolute()
                        .right(px(8.))
                        .top(px(12.))
                        .size(px(36.))
                        .rounded(px(18.))
                        .bg(c("windowBg"))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon("menu_delete", c("menuIconFg"), scale))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.show_tune(file, false, cx);
                        })),
                )
            })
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
            self.open(chat, window, cx);
            self.jump_to(message, cx);
        }
    }

    pub fn open_peer(&mut self, peer: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.drawer = false;
        if self.chat(peer).is_some() {
            self.open(peer, window, cx);
        } else if self.people.contains_key(&peer) {
            self.write_to(peer, window, cx);
        } else {
            self.notify_user("Чат ещё загружается, попробуйте через секунду".into(), cx);
        }
    }

    /// The main menu behind the button at the top left.
    pub fn render_drawer(&self, scale: f32, cx: &mut Context<Self>) -> Div {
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
                            .child(line(103.).text_color(c("windowSubTextFg")).child(phone)),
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
                            .child(item("menu-profile", "menu_profile", "Мой профиль").on_click(
                                cx.listener(move |this, _, _, cx| this.open_profile(me, cx)),
                            ))
                            .child(
                                item("menu-saved", "menu_saved_messages", "Избранное").on_click(
                                    cx.listener(move |this, _, window, cx| {
                                        this.open_peer(me, window, cx)
                                    }),
                                ),
                            )
                            .child(item("menu-story", "menu_add", "Новая история").on_click(
                                cx.listener(|this, _, window, cx| this.new_story(window, cx)),
                            ))
                            .child(item("menu-group", "menu_groups_create", "Создать группу").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.drawer = false;
                                    let page = crate::groups::manage::Page::Create { channel: false };
                                    this.ask_manage(0, page, window, cx)
                                }),
                            ))
                            .child(item("menu-channel", "menu_channel", "Создать канал").on_click(
                                cx.listener(|this, _, window, cx| {
                                    this.drawer = false;
                                    let page = crate::groups::manage::Page::Create { channel: true };
                                    this.ask_manage(0, page, window, cx)
                                }),
                            ))
                            .child(item("menu-contacts", "menu_profile", "Контакты").on_click(
                                cx.listener(|this, _, window, cx| this.ask_contacts(window, cx)),
                            ))
                            .child(item("menu-calls", "menu_calls_receive", "Звонки").on_click(
                                cx.listener(|this, _, window, cx| this.ask_calls(window, cx)),
                            ))
                            .children(self.layout.lock.is_some().then(|| {
                                item("menu-lock", "menu_lock", "Заблокировать").on_click(
                                    cx.listener(|this, _, _, cx| this.ask_lock(cx)),
                                )
                            }))
                            .child(item("menu-link-call", "menu_video_chat", "Звонок по ссылке").on_click(
                                cx.listener(|this, _, window, cx| this.make_link_call(window, cx)),
                            ))
                            .child(item("menu-downloads", "menu_download", "Загрузки").on_click(
                                cx.listener(|this, _, window, cx| this.open_downloads(window, cx)),
                            ))
                            // setupArchive: while the archive is not in the list
                            .children(archive.then(|| {
                                let item = item("menu-archive", "menu_archive", "Архив").on_click(
                                    cx.listener(|this, _, window, cx| {
                                        this.drawer = false;
                                        this.show_folder(model::ARCHIVE, window, cx);
                                    }),
                                );
                                self.archive_right_click(item, cx)
                            }))
                            .child({
                                let (name, label) = if self.layout.quiet {
                                    ("menu_mute", "Уведомления выключены")
                                } else {
                                    ("menu_unmute", "Уведомления включены")
                                };
                                item("menu-notifications", name, label).on_click(
                                    cx.listener(|this, _, _, cx| this.toggle_notifications(cx)),
                                )
                            })
                            .child(
                                item("menu-settings", "menu_settings", "Настройки").on_click(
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
