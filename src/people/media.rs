//! What has been sent to a chat, by kind: a section of a profile with its
//! search, choosing several and the menu of one. info_media_list_widget.cpp.

use crate::kit::lang::say;
use crate::{
    app::rooms::Kind,
    kit::{
        boxes::Dialog,
        emoji,
        icons::icon,
        input::TextInput,
        lang::{t, tf, tn},
        theme::c,
    },
    media::{autoplay, playback::Action, power, viewer::shots},
    messages::{forward::Parcel, rich},
    people::{
        contacts::toggle,
        profile::{Profile, Section, find_link, top_button},
    },
    telegram::{
        model::{self, CardKind, ChatKind, Media, MediaKind, Message},
        td::{convert, section_filter},
    },
    search::{Wanted, in_chat},
    ui::{Rustgram, menu_item, popup},
};
use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, DispatchPhase, Div, Entity, Focusable, FontWeight, MouseButton,
    MouseDownEvent, ObjectFit, Pixels, Point, ScrollEvent, ScrollHandle, Stateful, Window, canvas, div, img, point,
    prelude::*, px,
};
use std::{
    cell::Cell,
    ops::{Range, RangeInclusive},
};
use tdlib_rs::{
    enums::{MessageProperties, SearchMessagesFilter},
    functions,
};

const PAGE: i32 = 60;
/// How far below the window the next page begins to come
const AHEAD: f32 = 600.;
/// linksPhotoSize, and the room around it
const THUMB: f32 = 46.;
/// fileThumbSize and songThumbSize of overviewFileLayout
const FILE: f32 = 70.;
const SONG: f32 = 36.;

/// overviewCheck and defaultPeerListCheck: the sign that one is chosen
const CHECK: f32 = 29.;
const SMALL_CHECK: f32 = 20.;
/// kStepMin and kStepMax
const STEPS: RangeInclusive<i32> = -2..=3;

thread_local! {
    /// How large the tiles are, the same for all accounts (mediaGridZoomStep)
    static ZOOM: Cell<i32> = const { Cell::new(0) };
}

/// The line of `layout.txt` about the tiles
pub fn lines() -> String {
    match ZOOM.get() {
        0 => String::new(),
        step => format!("media_grid = {step}\n"),
    }
}

/// Takes that line. Returns whether it was it.
pub fn read(name: &str, value: &str) -> bool {
    if let Some(step) = value.parse().ok().filter(|step| name == "media_grid" && STEPS.contains(step)) {
        ZOOM.set(step);
    }
    name == "media_grid"
}

/// Which of the voice messages are shown (VoiceFilterFlag)
#[derive(Clone, Copy, Default, PartialEq, Debug)]
enum Spoken {
    #[default]
    Both,
    Voice,
    Round,
}

impl Spoken {
    /// One of the two kinds is wanted or not. The last one stays.
    fn turned(self, round: bool) -> Self {
        match (self, round) {
            (Self::Both, true) => Self::Voice,
            (Self::Both, false) => Self::Round,
            (Self::Voice, true) | (Self::Round, false) => Self::Both,
            (same, _) => same,
        }
    }

    fn shows(self, round: bool) -> bool {
        self == Self::Both || (self == Self::Round) == round
    }
}

/// The tiles of a section: how many stand side by side, and how large
/// they are (ListZoom::columnsForGridSize)
#[derive(Clone, Copy, PartialEq, Debug)]
struct Grid {
    columns: usize,
    side: f32,
}

impl Grid {
    fn new(section: Section, width: f32, step: i32) -> Self {
        // infoMediaMinGridSize and infoMediaGridSizeStep; minVideoGridSize
        let least = 82. + step as f32 * 16.;
        let least = if section == Section::Videos { least.max(65.) } else { least };
        // infoMediaLeft 3, infoMediaSkip 2
        let columns = ((width - 6. + 2.) / (least + 2.)).floor().max(1.);
        // Rounded to the dots of the screen, a tile more would not fit.
        Self { columns: columns as usize, side: ((width - 7. - (columns - 1.) * 2.) / columns).floor() }
    }

    /// The step at which there are fewer tiles in a row, or more of them
    fn next(section: Section, width: f32, step: i32, larger: bool) -> Option<i32> {
        let now = Self::new(section, width, step).columns;
        let mut steps: Vec<i32> = STEPS.filter(|next| if larger { *next > step } else { *next < step }).collect();
        if !larger {
            steps.reverse();
        }
        steps.into_iter().find(|next| Self::new(section, width, *next).columns != now)
    }

    /// Where the middle of the row of a tile is, by the months above it
    fn middle(self, months: &[Range<usize>], at: usize) -> f32 {
        let mut top = 0.;
        for month in months {
            let rows = |count: usize| count.div_ceil(self.columns) as f32 * (self.side + 2.);
            top += HEAD;
            if month.contains(&at) {
                return top + ((at - month.start) / self.columns) as f32 * (self.side + 2.) + self.side / 2.;
            }
            top += rows(month.len()) - 2.;
        }
        top
    }

    /// The first tile of the row that is nearest to a place
    fn at(self, months: &[Range<usize>], place: f32) -> usize {
        let all = months.iter().flat_map(|month| month.clone().step_by(self.columns));
        let far = |at: usize| (self.middle(months, at) - place).abs();
        all.min_by(|a, b| far(*a).total_cmp(&far(*b))).unwrap_or(0)
    }
}

/// infoMediaHeaderHeight and the room above it
const HEAD: f32 = 28. + 6.;

/// How the section that is open is looked through
#[derive(Default)]
pub struct Looking {
    find: Option<Entity<TextInput>>,
    /// Which of the voice messages are looked at
    spoken: Spoken,
    scroll: ScrollHandle,
    /// How wide it was drawn
    width: Cell<f32>,
    query: String,
    /// The messages that something will be done with, as they were clicked
    pub chosen: Vec<i64>,
    /// The one whose menu is open; zero for that of the section itself
    menu: Option<i64>,
    /// The section that a menu of the profile would open in its own window
    apart: Option<Section>,
    /// Whether what is shown was found by words that are gone now
    stale: bool,
}

impl Looking {
    /// For the bar over a section that draws itself
    pub fn scrolled(&self) -> &ScrollHandle {
        &self.scroll
    }

    /// The menu of a gift, by its place among the others: messages have
    /// numbers over zero.
    pub fn gift_menu(&mut self, at: usize) {
        self.menu = Some(-(at as i64) - 1);
    }

    /// One step out of what is done in a section: the choice goes first, then
    /// the search. Returns whether there was one.
    pub fn back(&mut self) -> bool {
        if !self.chosen.is_empty() {
            self.chosen.clear();
            return true;
        }
        let searched = self.find.take().is_some();
        self.stale |= !std::mem::take(&mut self.query).is_empty();
        searched
    }
}

/// What Telegram allows with some messages, all of them together
#[derive(Clone, Copy)]
struct Rights {
    /// Deleting for the user alone, and for everybody
    alone: bool,
    all: bool,
    forward: bool,
    copy: bool,
}

/// The month and year of every message, newest first, and which ones are from it
fn months(messages: &[Message]) -> Vec<((i64, u32), Range<usize>)> {
    let mut found: Vec<((i64, u32), Range<usize>)> = Vec::new();
    for (at, message) in messages.iter().enumerate() {
        let (year, month, _) = model::civil(model::day(message.date));
        match found.last_mut() {
            Some((last, range)) if *last == (year, month) => range.end = at + 1,
            _ => found.push(((year, month), at..at + 1)),
        }
    }
    found
}

/// The links of a message as they are written there, the first one with what
/// it says behind other words
fn links(message: &Message) -> Vec<(String, rich::Link)> {
    let entity = |entity: &rich::Entity| match &entity.kind {
        rich::Kind::Link(link @ (rich::Link::Url(url) | rich::Link::Hidden(url))) => Some((url.clone(), link.clone())),
        _ => None,
    };
    let mut found: Vec<_> = message.entities.iter().filter_map(entity).collect();
    if found.is_empty() {
        found.extend(find_link(&message.text).map(|link| (link.clone(), rich::Link::Url(link))));
    }
    found
}

/// The name of a site, without what comes before and after it
fn site(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    host.strip_prefix("www.").unwrap_or(host)
}

impl Section {
    /// Tiles, and not rows
    fn is_grid(self) -> bool {
        matches!(self, Self::Photos | Self::Videos | Self::Gifs)
    }

    /// Only these are looked through by words.
    fn is_searched(self) -> bool {
        matches!(self, Self::Files | Self::Links | Self::Music | Self::Voices)
    }

    /// What is chosen there, in words
    fn chosen(self, count: usize) -> String {
        let key = match self {
            Self::Photos => "lng_media_selected_photo",
            Self::Videos => "lng_media_selected_video",
            Self::Gifs => "lng_media_selected_gif",
            Self::Files => "lng_media_selected_file",
            Self::Links => "lng_media_selected_link",
            Self::Voices => "lng_media_selected_audio",
            Self::Music | Self::Tunes => "lng_media_selected_song",
            _ => "lng_media_selected_media",
        };
        tn(key, count as i64, &[])
    }

    fn nothing(self, searched: bool) -> &'static str {
        t(match (self, searched) {
            (Self::Photos, _) => "lng_media_photo_empty",
            (Self::Videos, _) => "lng_media_video_empty",
            (Self::Gifs, _) => "lng_media_gif_empty",
            (Self::Files, false) => "lng_media_file_empty",
            (Self::Files, true) => "lng_media_file_empty_search",
            (Self::Links, false) => "lng_media_link_empty",
            (Self::Links, true) => "lng_media_link_empty_search",
            (Self::Voices, false) => "lng_media_audio_empty",
            (Self::Voices, true) => "lng_media_audio_empty_search",
            (Self::Music, true) => "lng_media_song_empty_search",
            (Self::Music | Self::Tunes, _) => "lng_media_song_empty",
            _ => return t("own_nothing_here_yet"),
        })
    }
}

impl Rustgram {
    pub fn open_section(&mut self, section: Section, cx: &mut Context<Self>) {
        let Some(profile) = &mut self.profile else { return };
        let peer = profile.peer;
        profile.section = Some(section);
        profile.media = Looking::default();
        profile.stories.clear();
        if section == Section::Stories {
            self.load_albums(peer, cx);
        }
        if section == Section::Gifts {
            self.gifts.shelf = None;
        }
        self.media_again(cx);
    }

    /// Loads the open section from its beginning.
    fn media_again(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = &mut self.profile else { return };
        profile.shared.clear();
        (profile.next, profile.loading, profile.media.stale) = (0, false, false);
        let (section, query, spoken) = (profile.section, profile.media.query.to_lowercase(), profile.media.spoken);
        if self.td.is_none() {
            let (peer, thread) = self.profile.as_ref().map_or((0, 0), |profile| (profile.peer, profile.topic as i64));
            let shared = match section {
                Some(Section::Tunes) => self.demo_tunes(),
                Some(section) => self.chat(peer).map_or(Vec::new(), |chat| {
                    let shown = |m: &Message| !m.vanishes && (section != Section::Voices || spoken.shows(m.media.is_some()));
                    let mine = |m: &&Message| section.holds(m) && shown(m) && (thread == 0 || m.thread == thread);
                    let found = chat.messages.iter().rev().filter(mine);
                    found.filter(|m| m.preview().to_lowercase().contains(&query) || m.text.to_lowercase().contains(&query)).cloned().collect()
                }),
                None => Vec::new(),
            };
            // `--loading-media`: a section whose first page is on its way for ever
            let waits = std::env::args().any(|arg| arg == "--loading-media");
            if let Some(profile) = &mut self.profile {
                (profile.shared, profile.loading) = (if waits { Vec::new() } else { shared }, waits);
            }
        }
        self.load_media(cx);
        cx.notify();
    }

    /// Loads the next page of the open section.
    pub fn load_media(&mut self, cx: &mut Context<Self>) {
        if self.profile.as_ref().is_none_or(|profile| profile.loading) {
            return;
        }
        if self.load_album(cx) || self.load_songs(cx) || self.gift_load(cx) {
            return;
        }
        let Some(client) = self.client() else { return };
        let Some(profile) = &mut self.profile else { return };
        let Some(section) = profile.section.filter(|section| *section != Section::Groups) else { return };
        profile.loading = true;
        let (peer, since, from, query) = (profile.peer, profile.since, profile.next, profile.media.query.clone());
        let topic = (profile.topic != 0).then(|| crate::telegram::requests::forum_topic(profile.topic));
        let secret = self.chat(peer).is_some_and(|chat| chat.secret.is_some());
        let spoken = profile_spoken(&self.profile);
        cx.spawn(async move |this, cx| {
            let kind = Some(match (section, spoken) {
                (Section::Voices, Spoken::Voice) => SearchMessagesFilter::VoiceNote,
                (Section::Voices, Spoken::Round) => SearchMessagesFilter::VideoNote,
                _ => section_filter(section),
            });
            let wanted = Wanted { chat: peer, secret, topic, query: query.clone(), sender: None, kind };
            let start = if from == 0 { String::new() } else { from.to_string() };
            let found = in_chat(wanted, start, PAGE, client).await;
            Self::update_profile(&this, since, cx, |this, profile, cx| {
                // Another section or another search has begun.
                let same = profile.section == Some(section) && profile.media.query == query && profile.media.spoken == spoken;
                if !same || profile.next != from {
                    return;
                }
                profile.loading = false;
                let found = match found {
                    Ok(found) => found,
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        profile.next = 0;
                        return this.notify_user(say("own_could_not_load_2", &[("message", &error.message)]), cx);
                    }
                };
                profile.next = found.next_offset.parse().unwrap_or(0);
                let messages: Vec<Message> = found
                    .messages
                    .iter()
                    .map(|message| convert(message, &this.chats, &this.people))
                    // MediaPhoto::sharedMediaTypes: what goes after a time is not there.
                    .filter(|message| !message.vanishes && profile.shared.iter().all(|old| old.id != message.id))
                    .collect();
                let mut files: Vec<i32> = messages.iter().filter_map(|m| Some(m.media.as_ref()?.thumb)).collect();
                files.extend(messages.iter().filter_map(|m| Some(m.page.as_ref()?.picture.as_ref()?.thumb)));
                let kind = this.chat(peer).map_or(ChatKind::Private, |chat| chat.kind);
                files.extend(messages.iter().filter_map(|m| {
                    let media = m.media.as_ref().filter(|media| media.kind == MediaKind::Gif)?;
                    let file = media.clip?.file;
                    autoplay::alone(cx.entity_id(), (peer, kind), media.kind, file).then_some(file)
                }));
                this.want_files(&files, cx);
                profile.shared.extend(messages);
            });
        })
        .detach();
        cx.notify();
    }

    /// Ctrl+F in a section. Returns whether it has a search.
    pub fn media_find_key(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(profile) = self.profile.as_ref().filter(|profile| profile.section.is_some_and(Section::is_searched)) else {
            return false;
        };
        match &profile.media.find {
            Some(find) => window.focus(&find.focus_handle(cx), cx),
            None => self.media_find(window, cx),
        }
        true
    }

    fn media_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let find = cx.new(|cx| TextInput::new(t("lng_participant_filter"), cx));
        cx.subscribe(&find, |this, find, _: &crate::kit::input::InputEvent, cx| {
            let query = find.read(cx).text().trim().to_string();
            let Some(profile) = &mut this.profile else { return };
            if profile.media.query == query || profile.media.find.is_none() {
                return;
            }
            profile.media.query = query.clone();
            // What is chosen may not be among what is found.
            profile.media.chosen.clear();
            if this.td.is_none() {
                return this.media_again(cx);
            }
            // AutoSearchTimeout: not for every letter
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(std::time::Duration::from_millis(900)).await;
                let _ = this.update(cx, |this, cx| {
                    if this.profile.as_ref().is_some_and(|profile| profile.media.query == query) {
                        this.media_again(cx);
                    }
                });
            })
            .detach();
        })
        .detach();
        window.focus(&find.focus_handle(cx), cx);
        if let Some(profile) = &mut self.profile {
            profile.media.find = Some(find);
        }
        cx.notify();
    }

    fn media_choose(&mut self, id: i64, cx: &mut Context<Self>) {
        if let Some(profile) = &mut self.profile {
            toggle(&mut profile.media.chosen, id);
        }
        cx.notify();
    }

    /// Shows more of the tiles or fewer, and leaves the one in its place that
    /// is at `at`, or in the middle (ListZoom::zoomBy).
    fn media_zoom(&mut self, larger: bool, at: Option<Pixels>, cx: &mut Context<Self>) {
        let Some(profile) = &self.profile else { return };
        let Some(section) = profile.section.filter(|section| section.is_grid()) else { return };
        let (scroll, width) = (&profile.media.scroll, profile.media.width.get());
        let old = Grid::new(section, width, ZOOM.get());
        let Some(step) = Grid::next(section, width, ZOOM.get(), larger) else { return };
        let new = Grid::new(section, width, step);
        let months: Vec<Range<usize>> = months(&profile.shared).into_iter().map(|(_, range)| range).collect();
        let bounds = scroll.bounds();
        let held = at.map_or(bounds.size.height / 2., |at| at - bounds.top()).as_f32();
        let place = held - scroll.offset().y.as_f32();
        let tile = old.at(&months, place);
        let moved = new.middle(&months, tile) - old.middle(&months, tile);
        // ponytail: the tiles jump to their new places, in Telegram a picture
        // of the old ones melts into one of the new ones for 200 ms.
        scroll.set_offset(point(px(0.), (scroll.offset().y - px(moved)).min(px(0.))));
        ZOOM.set(step);
        self.media_settings_save(cx);
        cx.notify();
    }

    /// Shows only one kind of the voice messages, or both again.
    fn media_spoken(&mut self, round: bool, cx: &mut Context<Self>) {
        let Some(profile) = &mut self.profile else { return };
        profile.media.spoken = profile.media.spoken.turned(round);
        profile.media.chosen.clear();
        self.media_again(cx);
    }

    /// The menu of the section itself (Widget::fillTopBarMenu)
    fn media_own_menu(&self, profile: &Profile, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let (width, step) = (profile.media.width.get(), ZOOM.get());
        let mut items = Vec::new();
        match profile.section {
            Some(section) if section.is_grid() => {
                let zoom = [
                    (true, "shared-larger", "menu_zoom_in", "lng_media_zoom_in"),
                    (false, "shared-smaller", "menu_zoom_out", "lng_media_zoom_out"),
                ];
                for (larger, id, icon, words) in zoom {
                    if Grid::next(section, width, step, larger).is_some() {
                        items.push(menu_item(id, icon, t(words), scale).on_click(cx.listener(move |this, _, _, cx| {
                            this.profile_menu = None;
                            this.media_zoom(larger, None, cx)
                        })));
                    }
                }
            }
            Some(Section::Voices) => {
                let kinds = [
                    (false, "shared-voices", "menu_sound_enable", "lng_send_text_type_voice_messages"),
                    (true, "shared-rounds", "menu_video_chat", "lng_send_text_type_video_messages"),
                ];
                for (round, id, name, words) in kinds {
                    let check = profile.media.spoken.shows(round).then(|| {
                        icon("player_player_check", c("windowActiveTextFg"), scale).absolute().right(px(12.)).top(px(5.))
                    });
                    items.push(menu_item(id, name, t(words), scale).pr(px(40.)).children(check).on_click(cx.listener(
                        move |this, _, _, cx| {
                            this.profile_menu = None;
                            this.media_spoken(round, cx)
                        },
                    )));
                }
            }
            _ => {}
        }
        items
    }

    /// Looks again whether what may not be saved still may not: that is known
    /// from when the section was loaded.
    fn media_kept_again(&mut self, id: i64, cx: &mut Context<Self>) {
        let (Some(client), Some(profile)) = (self.client(), &self.profile) else { return };
        let (peer, since) = (profile.peer, profile.since);
        if !profile.shared.iter().any(|message| message.id == id && message.kept) {
            return;
        }
        cx.spawn(async move |this, cx| {
            let Ok(tdlib_rs::enums::Message::Message(found)) = functions::get_message(peer, id, client).await else { return };
            Self::update_profile(&this, since, cx, |_, profile, cx| {
                let kept = crate::telegram::td::is_kept(&found);
                profile.shared.iter_mut().filter(|message| message.id == id).for_each(|message| message.kept = kept);
                cx.notify();
            });
        })
        .detach();
    }

    /// Takes messages that were deleted out of the open section.
    pub fn media_gone(&mut self, chat: i64, ids: &[i64]) {
        let Some(profile) = self.profile.as_mut().filter(|profile| profile.peer == chat) else { return };
        // Stories and songs have numbers of their own.
        if profile.section.is_some_and(|section| Section::SHARED.contains(&section)) {
            profile.shared.retain(|message| !ids.contains(&message.id));
            profile.media.chosen.retain(|id| !ids.contains(id));
        }
    }

    /// Asks Telegram what may be done with these messages of the section.
    fn media_rights(
        &mut self,
        ids: Vec<i64>,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, i64, Vec<Message>, Rights, &mut Window, &mut Context<Self>) + 'static,
    ) {
        let Some(profile) = &self.profile else { return };
        let (peer, since) = (profile.peer, profile.since);
        // The newest one is the first in the section, and the last to be sent.
        let messages: Vec<_> = profile.shared.iter().rev().filter(|m| ids.contains(&m.id)).cloned().collect();
        if messages.is_empty() {
            return;
        }
        let mut rights = Rights { alone: true, all: true, forward: true, copy: true };
        let Some(client) = self.client() else {
            rights.alone = self.is_person(peer);
            rights.all = rights.alone || self.chat(peer).is_some_and(|chat| chat.power.erase);
            let kept = messages.iter().any(|message| message.kept);
            (rights.forward, rights.copy) = (!kept, !kept);
            return then(self, peer, messages, rights, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            for message in &messages {
                let found = functions::get_message_properties(peer, message.id, client).await;
                let Ok(MessageProperties::MessageProperties(found)) = found else {
                    rights = Rights { alone: false, all: false, forward: false, copy: false };
                    break;
                };
                rights.alone &= found.can_be_deleted_only_for_self;
                rights.all &= found.can_be_deleted_for_all_users;
                rights.forward &= found.can_be_forwarded;
                rights.copy &= found.can_be_copied;
            }
            let _ = this.update_in(cx, |this, window, cx| {
                // The user may have closed them by now.
                if this.profile.as_ref().is_some_and(|profile| profile.since == since) {
                    then(this, peer, messages, rights, window, cx)
                }
            });
        })
        .detach();
    }

    fn media_forward(&mut self, ids: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.media_rights(ids, window, cx, |this, from, messages, rights, window, cx| {
            if !rights.forward {
                return this.notify_user(t("own_some_of_the_chosen").into(), cx);
            }
            this.ask_forward(Parcel { from, messages, nameless: false, may_hide: rights.copy, at: None }, window, cx);
        });
    }

    fn media_delete(&mut self, ids: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.media_rights(ids, window, cx, |this, chat, messages, rights, window, cx| {
            if !rights.alone && !rights.all {
                return this.notify_user(t("own_some_of_the_chosen_messages").into(), cx);
            }
            let messages = messages.iter().map(|message| message.id).collect();
            let choice = rights.alone && rights.all;
            this.ask(Dialog::Delete { chat, messages, revoke: !rights.alone, choice }, window, cx);
        });
    }

    /// The menu of what was right-clicked in a section
    pub fn media_menu(&self, at: Point<Pixels>, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let profile = self.profile.as_ref()?;
        let shut = cx.listener(|this: &mut Self, _: &MouseDownEvent, _, cx| {
            this.profile_menu = None;
            cx.notify();
        });
        if let Some(section) = profile.media.apart {
            let words = t("lng_context_new_window");
            let item = menu_item("shared-apart", "menu_new_window", words, scale);
            let item = item.on_click(cx.listener(move |this, _, window, cx| {
                this.profile_menu = None;
                this.media_apart(section, window, cx);
            }));
            return Some(popup(at, vec![item], shut));
        }
        let (peer, id) = (profile.peer, profile.media.menu?);
        if profile.section == Some(Section::Gifts) {
            let items = match id {
                0 => self.gift_shelf_menu(scale, cx),
                _ => self.gift_one_menu((-id - 1) as usize, scale, cx),
            };
            return Some(popup(at, items, shut));
        }
        if id == 0 {
            return Some(popup(at, self.media_own_menu(profile, scale, cx), shut));
        }
        let message = profile.shared.iter().find(|message| message.id == id)?;
        let chosen = &profile.media.chosen;
        let choosing = !chosen.is_empty();
        // What is chosen goes together when the click was on a part of it.
        let ids = if chosen.contains(&id) { chosen.clone() } else { vec![id] };
        let mut items = Vec::new();
        type Press = Box<dyn Fn(&mut Rustgram, &mut Window, &mut Context<Rustgram>)>;
        let mut add = |key: &'static str, icon: &'static str, words: &'static str, press: Press| {
            items.push(menu_item(key, icon, words, scale).on_click(cx.listener(move |this, _, window, cx| {
                this.profile_menu = None;
                press(this, window, cx);
                cx.notify();
            })));
        };
        let own = profile.section != Some(Section::Tunes);
        if own && !choosing {
            let press: Press = Box::new(move |this, window, cx| {
                this.section_forward();
                this.show_message(peer, id, window, cx)
            });
            add("shared-show", "menu_show_in_chat", t("lng_context_to_msg"), press);
        }
        if profile.section == Some(Section::Links)
            && let Some((url, _)) = links(message).into_iter().next()
        {
            let press: Press = Box::new(move |this, _, cx| {
                crate::app::hidden::copy(cx, ClipboardItem::new_string(url.clone()));
                this.notify_user(t("lng_username_copied").into(), cx);
            });
            add("shared-copy", "menu_copy", t("lng_context_copy_link"), press);
        }
        if let Some(card) = message.card.as_ref().filter(|card| !matches!(card.kind, CardKind::Voice { .. })) {
            let file = card.file;
            let here = self.files.get(&file);
            let (icon, words, action) = match () {
                _ if here.is_some() => ("menu_show_in_folder", t("lng_context_show_in_folder"), Action::Reveal),
                // A press while it comes stops it.
                _ if self.progress.contains_key(&file) => {
                    ("menu_cancel", t("lng_context_cancel_download"), Action::Load)
                }
                _ => ("menu_download", t("lng_media_download"), Action::Load),
            };
            // AddSaveDocumentAction: a protected file is not offered to be
            // saved, and one that is only played lies in no folder.
            let may = match action {
                Action::Reveal => here.is_some_and(|path| self.may_reveal(peer, message, path)),
                _ => icon != "menu_download" || !self.is_file_kept(peer, id),
            };
            if may {
                let press: Press = Box::new(move |this, _, cx| this.press(peer, id, file, action, cx));
                add("shared-file", icon, words, press);
            }
        }
        if own {
            if !self.is_file_kept(peer, id) {
                let ids = ids.clone();
                let press: Press = Box::new(move |this, window, cx| this.media_forward(ids.clone(), window, cx));
                add("shared-forward", "menu_forward", t("lng_context_forward_msg"), press);
            }
            let press: Press = Box::new(move |this, window, cx| this.media_delete(ids.clone(), window, cx));
            add("shared-delete", "menu_delete", t("lng_context_delete_msg"), press);
            add("shared-choose", "menu_select", t("lng_context_select_msg"), Box::new(move |this, _, cx| this.media_choose(id, cx)));
        }
        Some(popup(at, items, shut))
    }

    /// Whether the menu that is open is of a section or of something in it
    pub fn media_menu_open(&self) -> bool {
        self.profile.as_ref().is_some_and(|profile| profile.media.menu.is_some() || profile.media.apart.is_some())
    }

    pub fn media_menu_shut(&mut self) {
        if let Some(profile) = &mut self.profile {
            (profile.media.menu, profile.media.apart) = (None, None);
        }
    }

    /// showInNewWindow: a section of the open profile gets a window of its own.
    pub fn media_apart(&mut self, section: Section, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = &self.profile else { return };
        let kind = Kind::Media(profile.peer, profile.topic, section);
        self.room_ask(kind, window, cx);
    }

    /// AddContextMenuToButton: the same from a menu
    pub fn media_apart_offer(&mut self, section: Section, at: Point<Pixels>, cx: &mut Context<Self>) {
        self.media_menu_shut();
        if let Some(profile) = &mut self.profile {
            profile.media.apart = Some(section);
            self.profile_menu = Some(at);
        }
        cx.notify();
    }

    /// The top bar of a section: its name, the field for searching, or what
    /// can be done with the chosen ones.
    pub fn media_bar(&self, profile: &Profile, section: Section, alone: bool, scale: f32, cx: &mut Context<Self>) -> Div {
        let looking = &profile.media;
        let choosing = !looking.chosen.is_empty();
        let back = if choosing || looking.find.is_some() { "info_close" } else { "info_back" };
        let bar = div()
            .flex_none()
            .h(px(54.)) // infoTopBarHeight
            .flex()
            .items_center()
            .border_b_1()
            .border_color(c("shadowFg"))
            .map(|el| match back == "info_back" && self.room_of_media() {
                // Its window has nothing else to go back to.
                true => el.child(div().w(px(12.))),
                false => el.child(top_button("profile-back", back, scale).on_click(cx.listener(|this, _, _, cx| {
                    this.profile_back();
                    cx.notify();
                }))),
            });
        let title = |words: String| {
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .pl(px(6.))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowBoldFg"))
                .child(words)
        };
        if choosing {
            // infoTopBarForward
            let act = |id, name| top_button(id, name, scale).w(px(46.));
            return bar
                .child(title(section.chosen(looking.chosen.len())))
                .child(act("shared-forward", "info_media_forward").on_click(cx.listener(|this, _, window, cx| {
                    let ids = this.profile.as_ref().map(|profile| profile.media.chosen.clone());
                    this.media_forward(ids.unwrap_or_default(), window, cx)
                })))
                .child(act("shared-delete", "info_media_delete").on_click(cx.listener(|this, _, window, cx| {
                    let ids = this.profile.as_ref().map(|profile| profile.media.chosen.clone());
                    this.media_delete(ids.unwrap_or_default(), window, cx)
                })));
        }
        if let Some(find) = &looking.find {
            return bar.child(div().flex_1().min_w_0().pl(px(6.)).pr(px(12.)).child(find.clone()));
        }
        bar.child(title(section.title().into()))
            .when(section.is_searched(), |el| {
                el.child(
                    top_button("shared-find", "top_bar_search", scale)
                        .on_click(cx.listener(|this, _, window, cx| this.media_find(window, cx))),
                )
            })
            .when(section.is_grid() || matches!(section, Section::Voices | Section::Gifts), |el| {
                el.child(top_button("shared-more", "title_menu_dots", scale).on_click(cx.listener(
                    |this, event: &ClickEvent, _, cx| {
                        if let Some(profile) = &mut this.profile {
                            profile.media.menu = Some(0);
                            this.profile_menu = Some(event.position());
                        }
                        cx.notify();
                    },
                )))
            })
            .when(!alone, |el| {
                el.child(top_button("profile-close", "info_close", scale).on_click(cx.listener(|this, _, window, cx| {
                    this.profile = None;
                    this.narrow(window, cx);
                    cx.notify();
                })))
            })
    }

    pub fn media_page(
        &self,
        profile: &Profile,
        section: Section,
        width: f32,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let base = div().id("section").flex_1().min_h_0().overflow_y_scroll().track_scroll(&profile.media.scroll).pb(px(2.));
        profile.media.width.set(width);
        if section == Section::Gifts {
            return self.gift_shelf(profile, base, width, cx);
        }
        let album = matches!(section, Section::Stories | Section::OldStories);
        let grid = section.is_grid();
        let Grid { columns, side } = Grid::new(section, width, ZOOM.get());
        let base = if album {
            base.pt(px(6.)).children(self.album_bar(profile, cx)).child(self.render_album(profile, width, cx))
        } else if section == Section::Groups {
            base.pt(px(6.)).children(profile.groups.iter().map(|id| self.peer_row(*id, None, cx)))
        } else {
            let peer = profile.peer;
            base.children(months(&profile.shared).into_iter().map(|((year, month), range)| {
                let part = &profile.shared[range];
                // A song in a profile has no date.
                let head = (section != Section::Tunes).then(|| {
                    let month = t(crate::people::strangers::MONTHS[month as usize - 1]);
                    div()
                        .h(px(28.)) // infoMediaHeaderHeight
                        .pl(px(14.)) // infoMediaHeaderPosition
                        .pt(px(6.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("windowFg"))
                        .child(tf("lng_month_year", &[("month", month), ("year", &year.to_string())]))
                });
                let part = match grid {
                    true => div().px(px(3.)).flex().flex_col().gap(px(2.)).children(
                        part.chunks(columns).map(|row| {
                            let tiles = row.iter().map(|m| self.media_tile(peer, m, side, scale, cx));
                            div().flex().gap(px(2.)).children(tiles.collect::<Vec<_>>())
                        }),
                    ),
                    false if section == Section::Links => {
                        div().px(px(14.)).children(part.iter().map(|m| self.link_row(m, scale, cx)))
                    }
                    false if section == Section::Files => {
                        div().px(px(14.)).children(part.iter().map(|m| self.file_row(peer, m, scale, cx)))
                    }
                    false => div().children(part.iter().map(|m| self.sound_row(peer, m, section, scale, cx))),
                };
                div().pt(px(6.)).children(head).child(part)
            }))
        };
        let note = |text: &'static str| {
            div().p(px(20.)).text_color(c("windowSubTextFg")).flex().justify_center().child(text)
        };
        let empty = profile.shared.is_empty() && profile.stories.is_empty() && section != Section::Groups;
        let more = if section == Section::Groups { self.groups_go_on(profile) } else { profile.next != 0 };
        if profile.media.stale {
            let again = self.when_near(cx, |this, cx| {
                if this.profile.as_ref().is_some_and(|profile| profile.media.stale) {
                    this.media_again(cx);
                }
            });
            return base.child(again).into_any_element();
        }
        let base = base
            // The first of them are not here yet, or the next ones.
            .when(profile.loading, |el| match empty && !album {
                true => el.child(skeleton(section, width, 480.)),
                false => el.child(note(t("lng_contacts_loading"))),
            })
            .when(!profile.loading && empty, |el| el.child(note(section.nothing(!profile.media.query.is_empty()))))
            .when(!profile.loading && more, |el| {
                el.child(self.when_near(cx, move |this, cx| match section {
                    Section::Groups => this.load_groups(cx),
                    _ => this.load_media(cx),
                }))
            });
        let bar = crate::kit::scroll::bar(&profile.media.scroll);
        base.child(bar).when(grid, |el| el.child(self.media_wheel(cx))).into_any_element()
    }

    /// The wheel with Ctrl over the tiles changes how large they are
    /// (ListZoom::processWheel). It is asked before the page scrolls.
    fn media_wheel(&self, cx: &mut Context<Self>) -> Div {
        let view = cx.weak_entity();
        let scroll = self.profile.as_ref().map(|profile| profile.media.scroll.clone());
        let area = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let Some(scroll) = scroll.clone() else { return };
                window.on_mouse_event(move |event: &ScrollEvent, phase, _, cx| {
                    let over = scroll.bounds().contains(&event.position);
                    if phase != DispatchPhase::Capture || !event.modifiers.control || !over {
                        return;
                    }
                    cx.stop_propagation();
                    let up = event.delta.pixel_delta(px(18.)).y;
                    if up != px(0.) {
                        let _ = view.update(cx, |this, cx| this.media_zoom(up > px(0.), Some(event.position.y), cx));
                    }
                });
            },
        );
        div().absolute().size_0().child(area)
    }

    /// The end of a list that goes on: what it does once it comes near the
    /// lower edge of the window
    pub fn when_near(&self, cx: &mut Context<Self>, act: impl Fn(&mut Self, &mut Context<Self>) + 'static) -> Div {
        let view = cx.weak_entity();
        let end = canvas(
            move |area, window, cx| {
                if area.origin.y < window.viewport_size().height + px(AHEAD) {
                    cx.defer(move |cx| drop(view.update(cx, |this, cx| act(this, cx))));
                }
            },
            |_, _, _, _| {},
        );
        div().h(px(1.)).child(end.size_full())
    }

    /// A click on something of a section, unless that chooses it
    fn media_click(&mut self, id: i64, event: &ClickEvent, cx: &mut Context<Self>) -> bool {
        let Some(profile) = &self.profile else { return false };
        // Songs of a profile have numbers of their own.
        let may = profile.section != Some(Section::Tunes);
        let chooses = may && (!profile.media.chosen.is_empty() || event.modifiers().control);
        if chooses {
            self.media_choose(id, cx);
        }
        chooses
    }

    /// The menu of one of them, and the sign that it is chosen
    fn media_marked(&self, el: Stateful<Div>, id: i64, corner: (f32, f32, f32), scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = self.profile.as_ref().map_or(&[][..], |profile| &profile.media.chosen);
        let on = chosen.contains(&id);
        let (left, top, side) = corner;
        let circle = || div().absolute().left(px(left)).top(px(top)).size(px(side)).rounded_full();
        let free = || circle().border_2().border_color(c("overviewCheckBorder")).bg(c("overviewCheckBg"));
        let mark = || match side == CHECK {
            // The check stands 4 to the right and 8 down in its circle.
            true => circle()
                .border_2()
                .border_color(c("overviewCheckBorder"))
                .bg(c("overviewCheckBgActive"))
                .child(icon("overview_photo_check", c("overviewCheckFgActive"), scale).absolute().left(px(2.)).top(px(6.))),
            false => circle().child(crate::groups::manage::mark()),
        };
        el.when(on, |el| el.child(mark()))
            .when(!on && !chosen.is_empty(), |el| el.child(free()))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                if let Some(profile) = &mut this.profile {
                    profile.media.menu = Some(id);
                    this.profile_menu = Some(event.position);
                }
                this.media_kept_again(id, cx);
                cx.notify();
            }))
    }

    fn media_tile(&self, chat: i64, message: &Message, side: f32, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let (id, media) = (message.id, message.media.clone());
        let gif = media.as_ref().is_some_and(|media| media.kind == MediaKind::Gif);
        let clip = media.as_ref().and_then(|media| media.clip);
        let layer = |image: gpui::Img| image.absolute().left_0().top_0().size_full().object_fit(ObjectFit::Cover);
        let picture = |media: &Media| self.files.get(&media.thumb).or_else(|| self.files.get(&media.file)).cloned();
        let kind = self.chat(chat).map_or(ChatKind::Private, |chat| chat.kind);
        let moving = media.as_ref().filter(|_| gif).zip(clip).and_then(|(media, clip)| {
            if self.client().is_some() && !autoplay::alone(cx.entity_id(), (chat, kind), media.kind, clip.file) {
                return None;
            }
            let fit = side * scale / media.width.min(media.height).max(1.);
            let size = (media.width * fit, media.height * fit);
            self.motions.of(power::GIFS_CHAT).show(clip.file, self.files.get(&clip.file)?, size)
        });
        let still = moving.is_none();
        let tile = div()
            .id(("tile", id as u64))
            .relative()
            .flex_none()
            .size(px(side))
            .overflow_hidden()
            .bg(c("windowBgOver"))
            .cursor_pointer()
            .children(media.as_ref().and_then(|m| m.preview.clone()).map(|p| layer(img(p))))
            .children(media.as_ref().filter(|_| still).and_then(picture).map(|path| layer(img(path))))
            .children(moving.map(|frame| layer(img(frame))))
            .children(clip.filter(|_| !gif || still).map(|clip| {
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
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if this.media_click(id, event, cx) {
                    return;
                }
                if gif {
                    this.section_forward();
                    this.show_message(chat, id, window, cx);
                    return;
                }
                let mut found =
                    this.profile.as_ref().map(|profile| shots(chat, &profile.shared)).unwrap_or_default();
                // Older ones to the left, as in the chat.
                found.reverse();
                this.view(found, id, window, cx);
            }));
        // overviewCheckSkip
        self.media_marked(tile, id, (side - 5. - CHECK, 5., CHECK), scale, cx)
    }

    /// Link::paint of overview_layout.cpp: the picture of the page or the
    /// first letter of the site, what the page is about, and the addresses.
    fn link_row(&self, message: &Message, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = message.id;
        let found = links(message);
        let page = message.page.as_ref();
        let first = found.first().map(|(url, _)| url.clone()).unwrap_or_default();
        let title = page.map(|page| page.title.clone()).filter(|title| !title.is_empty());
        let title = title.unwrap_or_else(|| site(&first).to_string());
        // Only what is said besides the address is worth repeating.
        let bare = found.iter().any(|(url, _)| message.text.trim() == url || message.text.trim() == site(url));
        let words = page.map(|page| page.text.clone()).filter(|text| bare && !text.is_empty());
        let words = words.or_else(|| (!bare).then(|| message.text.clone())).unwrap_or_default();
        let picture = page.and_then(|page| page.picture.as_ref());
        let shown = picture.and_then(|media| self.files.get(&media.thumb).or_else(|| self.files.get(&media.file)));
        let letter = site(&first).chars().next().map(|letter| letter.to_uppercase().to_string());
        // LinksLetterBg: one of four, by the letter
        let tints = ["msgFile1Bg", "msgFile2Bg", "msgFile3Bg", "msgFile4Bg"];
        let tint = tints[letter.as_ref().and_then(|letter| letter.chars().next()).map_or(0, |ch| ch as usize % 4)];
        let thumb = div()
            .absolute()
            .left_0()
            .top(px(8.)) // linksMargin and linksBorder
            .size(px(THUMB))
            .rounded(px(4.))
            .overflow_hidden()
            .map(|el| match shown {
                Some(path) => el.child(img(path.clone()).size_full().object_fit(ObjectFit::Cover)),
                None => el
                    .bg(c(tint))
                    .text_color(c("windowFgActive")) // linksLetterFg
                    .text_size(px(24.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(letter.unwrap_or_default()),
            });
        let main = found.first().map(|(_, link)| link.clone());
        let row = div()
            .id(("shared", id as u64))
            .relative()
            .min_h(px(THUMB + 13.))
            .pl(px(THUMB + 12.)) // linksPhotoPadding
            .cursor_pointer()
            .child(thumb)
            .child(
                div()
                    .pt(px(6.)) // linksTextTop
                    .pb(px(6.))
                    .border_b_1()
                    .border_color(c("shadowFg"))
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("windowBoldFg"))
                            .child(emoji::text(&title)),
                    )
                    .when(!words.is_empty(), |el| {
                        let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
                        el.child(div().line_clamp(3).text_color(c("windowFg")).child(emoji::text(&words)))
                    })
                    .children(found.into_iter().enumerate().map(|(at, (url, link))| {
                        div()
                            .id(("link", at))
                            .truncate()
                            .text_color(c("windowActiveTextFg"))
                            .hover(|s| s.underline())
                            .child(url)
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                if !this.media_click(id, event, cx) {
                                    this.follow(link.clone(), window, cx);
                                }
                            }))
                    })),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if let Some(link) = main.clone().filter(|_| !this.media_click(id, event, cx)) {
                    this.follow(link, window, cx);
                }
            }));
        self.media_marked(row, id, (THUMB - 15., 8. + THUMB - 15., SMALL_CHECK), scale, cx)
    }

    /// How much of a file that is on its way is here, or that it has just come
    fn on_way(&self, file: i32) -> Option<f32> {
        self.progress.get(&file).map(|(done, total)| *done as f32 / (*total).max(1) as f32)
    }

    /// Document::paint of overview_layout.cpp for a file: a square with what its
    /// name ends with, and beside it the name, the size and the date
    fn file_row(&self, chat: i64, message: &Message, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = message.id;
        let Some(card) = &message.card else { return div().id(("shared", id as u64)) };
        let small = match &card.kind {
            CardKind::Document { thumb, .. } => thumb.as_ref(),
            _ => None,
        };
        let (file, name) = (card.file, card.label().to_string());
        let loaded = self.files.contains_key(&file);
        let coming = self.on_way(file);
        let transfer = self.progress.get(&file).filter(|_| !loaded);
        let size = transfer.map_or_else(|| model::file_size(card.size), |(done, total)| model::transferred(*done, *total));
        let (tint, ending) = generic_of(&name);
        let button = (coming.is_some() || !loaded).then(|| {
            let sign = if loaded || transfer.is_some() { "history_file_cancel" } else { "history_file_download" };
            div()
                .absolute()
                .left(px((FILE - SONG) / 2.))
                .top(px((FILE - SONG) / 2.))
                .size(px(SONG))
                .rounded_full()
                .bg(match small {
                    Some(_) => c("msgDateImgBg"),
                    None => c(["msgFile1BgDark", "msgFile2BgDark", "msgFile3BgDark", "msgFile4BgDark"][tint]),
                })
                .flex()
                .items_center()
                .justify_center()
                .child(icon(sign, c("historyFileThumbIconFg"), scale))
                .children(coming.map(|share| ring("file-ring", share, "historyFileThumbRadialFg", 1.5)))
        });
        let thumb = div()
            .absolute()
            .left_0()
            .top(px(4.)) // linksBorder and filePadding
            .size(px(FILE))
            .rounded(px(4.))
            .bg(c(["msgFile1Bg", "msgFile2Bg", "msgFile3Bg", "msgFile4Bg"][tint]))
            .children(small.map(|small| {
                let soft = small.preview.as_ref().map(crate::messages::thumb::soft);
                let whole = |image: gpui::Img| image.absolute().inset_0().size_full().object_fit(ObjectFit::Cover).rounded(px(4.));
                let own = self.files.get(&small.file).map(|path| whole(img(path.clone())));
                div().absolute().inset_0().children(soft.map(|soft| whole(img(soft)))).children(own)
            }))
            .when(button.is_none() && small.is_none(), |el| {
                el.px(px(5.)) // overviewFileExtPadding
                    .flex()
                    .items_center()
                    .justify_center()
                    .text_size(px(18.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("windowFgActive"))
                    .child(div().truncate().child(ending))
            })
            .children(button);
        let line = |top: f32| div().absolute().left_0().right_0().top(px(top)).truncate();
        let row = div()
            .id(("shared", id as u64))
            .relative()
            .h(px(4. + FILE + 3.))
            .cursor_pointer()
            .child(thumb)
            .child(
                div()
                    .absolute()
                    .left(px(FILE + 16.))
                    .right_0()
                    .top_0()
                    .bottom_0()
                    .border_t_1()
                    .border_color(c("shadowFg"))
                    .text_color(c("mediaInFg"))
                    .child(line(7.).font_weight(FontWeight::SEMIBOLD).text_color(c("historyFileNameInFg")).child(emoji::text(&name)))
                    .child(line(24.).child(size))
                    .child(line(49.).child(
                        div().id("when").flex().child(div().id("date").hover(|el| el.underline()).child(model::date_time(message.date)))
                            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                                cx.stop_propagation();
                                if !this.media_click(id, event, cx) {
                                    this.section_forward();
                                    this.show_message(chat, id, window, cx);
                                }
                            })),
                    )),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                if !this.media_click(id, event, cx) {
                    this.file_press(chat, id, file, window, cx)
                }
            }));
        self.media_marked(row, id, (FILE - 5. - 20., 4. + FILE - 5. - 20., SMALL_CHECK), scale, cx)
    }

    /// Document::paint for a song and Voice::paint: a round button, a name and
    /// a line about it
    fn sound_row(&self, chat: i64, message: &Message, section: Section, scale: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let id = message.id;
        let file = message.card.as_ref().map(|card| card.file);
        let file = file.or(message.media.as_ref().and_then(|media| media.clip).map(|clip| clip.file)).unwrap_or(0);
        let loaded = self.files.contains_key(&file);
        let transfer = self.progress.get(&file).filter(|_| !loaded);
        let coming = self.on_way(file);
        let playing = self.playing.borrow();
        let player = playing.as_ref().filter(|player| player.plays(chat, id));
        let goes = player.is_some_and(|player| !player.state.paused);
        let voice = section == Section::Voices;
        let (title, seconds, cover, heard) = match message.card.as_ref().map(|card| &card.kind) {
            Some(CardKind::Song { name, seconds, cover }) => (name.clone(), *seconds, *cover, true),
            Some(CardKind::Voice { seconds, heard, .. }) => (message.sender.clone(), *seconds, None, *heard),
            _ => {
                let media = message.media.as_ref();
                let seconds = media.and_then(|media| media.clip).map_or(0, |clip| clip.seconds);
                (message.sender.clone(), seconds, media.map(|media| media.thumb), true)
            }
        };
        let size = message.card.as_ref().map_or(0, |card| card.size);
        let about = match (transfer, player) {
            (Some((done, total)), _) => model::transferred(*done, *total),
            (_, Some(player)) => {
                let whole = if seconds > 0 { seconds } else { player.state.duration as i32 };
                format!("{} / {}", model::duration(player.state.position as i32), model::duration(whole))
            }
            _ if voice => {
                let date = model::date_time(message.date);
                tf("lng_date_and_duration", &[("date", &date), ("duration", &model::duration(seconds))])
            }
            _ if loaded || size == 0 => model::duration(seconds),
            _ => format!("{}, {}", model::duration(seconds), model::file_size(size)),
        };
        // A song that is not here has a small button of its own for coming.
        let corner = !voice && !loaded && section != Section::Tunes;
        let picture = cover.and_then(|cover| self.files.get(&cover)).cloned();
        let name = match (transfer.is_some() && !corner, goes) {
            (true, _) => "player_playlist_cancel",
            (_, true) => "player_playlist_pause",
            _ => "player_playlist_play",
        };
        let chosen = self.profile.as_ref().is_some_and(|profile| !profile.media.chosen.is_empty());
        let row = div()
            .id(("shared", id as u64))
            .relative()
            .h(px(7. + SONG + 6. + if voice { 1. } else { 0. }))
            .cursor_pointer()
            .child(
                div()
                    .absolute()
                    .left(px(17.)) // songPadding
                    .top(px(7.))
                    .size(px(SONG))
                    .rounded_full()
                    .bg(c("msgFileInBg"))
                    .hover(|el| el.bg(c("msgFileInBgOver")))
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(picture.map(|path| {
                        let picture = img(path).size_full().rounded_full().object_fit(ObjectFit::Cover);
                        // songCoverOverlayFg: the button is seen on any picture.
                        let shade = div().absolute().inset_0().rounded_full().bg(c("msgDateImgBg"));
                        div().absolute().inset_0().child(picture).child(shade)
                    }))
                    .child(div().relative().child(icon(name, c("historyFileInIconFg"), scale)))
                    .children(coming.filter(|_| !corner).map(|share| ring("sound-ring", share, "historyFileInRadialFg", 1.5))),
            )
            .when(corner && !chosen, |el| {
                let sign = if transfer.is_some() { "history_audio_cancel" } else { "history_audio_download" };
                el.child(
                    div()
                        .id("song-save")
                        .absolute()
                        .left(px(17. + SONG + 5. - 21.)) // overviewCheckSkip and overviewSmallCheck
                        .top(px(7. + SONG + 5. - 21.))
                        .size(px(21.))
                        .rounded_full()
                        .border_1()
                        .border_color(c("windowBg"))
                        .bg(c("msgFileInBg"))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(sign, c("historyFileInIconFg"), scale))
                        .children(coming.map(|share| ring("song-ring", share, "historyFileInIconFg", 0.)))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.press(chat, id, file, Action::Load, cx)
                        })),
                )
            })
            .child(
                div()
                    .absolute()
                    .left(px(17. + SONG + 10.))
                    .right(px(17.))
                    .top(px(7.))
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("historyFileNameInFg"))
                    .child(emoji::text(&title)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(17. + SONG + 10.))
                    .right(px(17.))
                    .top(px(25.))
                    .flex()
                    .items_center()
                    .gap(px(5.)) // mediaUnreadSkip
                    .text_color(c("mediaInFg"))
                    .child(div().flex_none().child(about))
                    .when(!heard, |el| el.child(div().flex_none().size(px(7.)).rounded_full().bg(c("msgFileInBg"))))
                    .when(voice && !message.text.is_empty(), |el| {
                        let words = message.text.split_whitespace().collect::<Vec<_>>().join(" ");
                        el.child(div().truncate().text_color(c("historyFileNameInFg")).child(emoji::text(&words)))
                    }),
            )
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if !this.media_click(id, event, cx) {
                    this.press(chat, id, file, Action::Play, cx)
                }
            }))
            .when(section == Section::Tunes && chat == self.me, |el| {
                el.child(
                    div()
                        .id(("tune-gone", id as u64))
                        .absolute()
                        .right(px(8.))
                        .top(px(7.))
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
            });
        self.media_marked(row, id, (17. + SONG + 5. - 20., 7. + SONG + 5. - 20., SMALL_CHECK), scale, cx)
    }
}

fn profile_spoken(profile: &Option<Profile>) -> Spoken {
    profile.as_ref().map(|profile| profile.media.spoken).unwrap_or_default()
}

/// The ring of a transfer inside a round button
fn ring(id: &'static str, share: f32, color: &'static str, inset: f32) -> impl IntoElement {
    crate::kit::radial::radial(id, share, c(color)).absolute().inset(px(inset))
}

/// DocumentGenericPreview::Create: which of the four colours a file has by its
/// name, and what the name ends with
fn generic_of(name: &str) -> (usize, String) {
    let low = name.to_lowercase();
    let ending = low.rsplit_once('.').map(|(_, ending)| ending).filter(|ending| !ending.is_empty());
    let tint = match ending {
        Some("doc" | "docx" | "txt" | "psd") => 0,
        Some("xls" | "xlsx" | "csv") => 1,
        Some("pdf" | "ppt" | "pptx" | "key") => 2,
        Some("zip" | "rar" | "ai" | "mp3" | "mov" | "avi") => 3,
        // As QChar, the first half of a pair
        _ => ending.unwrap_or(&low).encode_utf16().next().unwrap_or(b'0'.into()) as usize % 4,
    };
    (tint, ending.unwrap_or(&low).to_string())
}

/// CreateTabSkeleton: grey shapes in the place of what is on its way
fn skeleton(section: Section, width: f32, high: f32) -> Div {
    let shade = c("windowBgOver");
    let shape = move |left: f32, top: f32, wide: f32, high: f32| {
        div().absolute().left(px(left)).top(px(top)).w(px(wide)).h(px(high)).bg(shade)
    };
    let mut shapes = Vec::new();
    if section.is_grid() {
        let columns = Grid::new(section, width, ZOOM.get()).columns;
        let side = (width - (columns - 1) as f32) / columns as f32;
        for row in 0..(high / (side + 1.)).ceil() as usize {
            for column in 0..columns {
                shapes.push(shape(column as f32 * (side + 1.), row as f32 * (side + 1.), side, side));
            }
        }
    } else {
        // infoMediaSkeletonRowHeight and the others
        let (row, thumb, lines) = match section {
            Section::Files => (64., 46., 3),
            Section::Links => (56., 32., 3),
            _ => (56., 42., 2),
        };
        let left = 12. + thumb + 12.;
        let block = lines as f32 * 10. + (lines - 1) as f32 * 5.;
        for at in 0..(high / row).ceil() as usize {
            let top = at as f32 * row;
            let picture = shape(12., top + (row - thumb) / 2., thumb, thumb);
            shapes.push(if lines == 2 { picture.rounded_full() } else { picture.rounded(px(4.)) });
            for line in 0..lines {
                let wide = (width - left - 12.).max(0.) * (3 - line) as f32 / 5.;
                shapes.push(shape(left, top + (row - block) / 2. + line as f32 * 15., wide, 10.).rounded(px(5.)));
            }
        }
    }
    let glare = crate::kit::anim::glare("section-glare", "windowBg");
    div().relative().flex_none().w_full().h(px(high)).overflow_hidden().children(shapes).child(glare)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_has_a_colour_by_its_name() {
        assert_eq!(generic_of("Отчёт.DOCX"), (0, "docx".into()));
        assert_eq!(generic_of("a.b.csv"), (1, "csv".into()));
        assert_eq!(generic_of("слайды.key"), (2, "key".into()));
        assert_eq!(generic_of("x.zip"), (3, "zip".into()));
        // Others go by the first letter of the ending, or of the name.
        assert_eq!([generic_of("x.exe").0, generic_of("Makefile").0, generic_of("a.").0, generic_of("").0], [1, 1, 1, 0]);
    }

    #[test]
    fn tiles_become_larger_and_smaller() {
        let grid = |section, step| Grid::new(section, 345., step);
        assert_eq!(grid(Section::Photos, 0), Grid { columns: 4, side: 83. });
        // They fill the page and do not go beyond it.
        for step in STEPS {
            let Grid { columns, side } = grid(Section::Photos, step);
            let whole = columns as f32 * (side + 2.) - 2. + 6.;
            assert!(whole <= 345. && whole > 345. - columns as f32 - 2., "{step}: {whole}");
        }
        // A step that changes nothing is passed over.
        assert_eq!(Grid::next(Section::Photos, 345., 0, true), Some(1));
        assert_eq!(Grid::next(Section::Photos, 345., 0, false), Some(-1));
        assert_eq!(Grid::next(Section::Photos, 345., 2, true), None);
        assert_eq!(Grid::next(Section::Photos, 345., 3, false), Some(1));
        // The time has to fit on a video.
        assert!(grid(Section::Videos, -2).columns < grid(Section::Photos, -2).columns);
        assert!(Grid::new(Section::Photos, 20., 3).columns == 1);
        // A tile is found by its place, below the months above it.
        let (months, grid) = ([0..5, 5..6, 6..20], Grid { columns: 4, side: 83. });
        for at in [0, 4, 5, 6, 10, 18] {
            assert_eq!(grid.at(&months, grid.middle(&months, at) + 9.), at);
        }
        assert_eq!(grid.middle(&months, 5), HEAD + 2. * 85. - 2. + HEAD + 41.5);
    }

    #[test]
    fn one_kind_of_voices_is_always_shown() {
        assert_eq!(Spoken::Both.turned(true), Spoken::Voice);
        assert_eq!(Spoken::Voice.turned(false), Spoken::Voice);
        assert_eq!(Spoken::Voice.turned(true), Spoken::Both);
        assert_eq!(Spoken::Both.turned(false), Spoken::Round);
        assert!(Spoken::Round.shows(true) && !Spoken::Round.shows(false) && Spoken::Both.shows(false));
    }

    #[test]
    fn messages_are_put_under_their_months() {
        let at = |year, month, day| Message { date: model::days(year, month, day) * 86400 + 43200, ..Message::default() };
        let messages = [at(2026, 3, 9), at(2026, 3, 1), at(2026, 1, 31), at(2025, 3, 5)];
        assert_eq!(months(&messages), [((2026, 3), 0..2), ((2026, 1), 2..3), ((2025, 3), 3..4)]);
        assert!(months(&[]).is_empty());
    }

    #[test]
    fn links_are_taken_from_the_text_and_from_behind_words() {
        let hidden = rich::Link::Hidden("https://a.example/x".into());
        let entity = rich::Entity { range: 0..4, kind: rich::Kind::Link(hidden.clone()) };
        let message = Message { text: "тут".into(), entities: vec![entity], ..Message::default() };
        assert!(links(&message) == [("https://a.example/x".to_string(), hidden)]);
        let plain = Message { text: "см. example.com/y".into(), ..Message::default() };
        assert_eq!(links(&plain)[0].0, "https://example.com/y");
        assert_eq!([site("https://www.example.com/y?z"), site("a.b/c")], ["example.com", "a.b"]);
    }
}
