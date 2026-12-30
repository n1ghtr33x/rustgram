//! What has been sent to a chat, by kind: a section of a profile with its
//! search, choosing several and the menu of one. info_media_list_widget.cpp.

use crate::kit::lang::say;
use crate::{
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
    AnyElement, ClickEvent, ClipboardItem, Context, Div, Entity, Focusable, FontWeight, MouseButton, MouseDownEvent,
    ObjectFit, Pixels, Point, Stateful, Window, canvas, div, img, prelude::*, px,
};
use std::ops::Range;
use tdlib_rs::{
    enums::MessageProperties,
    functions,
};

const PAGE: i32 = 60;
/// How far below the window the next page begins to come
const AHEAD: f32 = 600.;
/// linksPhotoSize, and the room around it
const THUMB: f32 = 46.;

/// How the section that is open is looked through
#[derive(Default)]
pub struct Looking {
    find: Option<Entity<TextInput>>,
    query: String,
    /// The messages that something will be done with, as they were clicked
    pub chosen: Vec<i64>,
    /// The one whose menu is open
    menu: Option<i64>,
    /// Whether what is shown was found by words that are gone now
    stale: bool,
}

impl Looking {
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
        self.media_again(cx);
    }

    /// Loads the open section from its beginning.
    fn media_again(&mut self, cx: &mut Context<Self>) {
        let Some(profile) = &mut self.profile else { return };
        profile.shared.clear();
        (profile.next, profile.loading, profile.media.stale) = (0, false, false);
        let (section, query) = (profile.section, profile.media.query.to_lowercase());
        if self.td.is_none() {
            let (peer, thread) = self.profile.as_ref().map_or((0, 0), |profile| (profile.peer, profile.topic as i64));
            let shared = match section {
                Some(Section::Tunes) => self.demo_tunes(),
                Some(section) => self.chat(peer).map_or(Vec::new(), |chat| {
                    let mine = |m: &&Message| section.holds(m) && (thread == 0 || m.thread == thread);
                    let found = chat.messages.iter().rev().filter(mine);
                    found.filter(|m| m.preview().to_lowercase().contains(&query) || m.text.to_lowercase().contains(&query)).cloned().collect()
                }),
                None => Vec::new(),
            };
            if let Some(profile) = &mut self.profile {
                profile.shared = shared;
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
        if self.load_album(cx) || self.load_songs(cx) {
            return;
        }
        let Some(client) = self.client() else { return };
        let Some(profile) = &mut self.profile else { return };
        let Some(section) = profile.section.filter(|section| *section != Section::Groups) else { return };
        profile.loading = true;
        let (peer, since, from, query) = (profile.peer, profile.since, profile.next, profile.media.query.clone());
        let topic = (profile.topic != 0).then(|| crate::telegram::requests::forum_topic(profile.topic));
        let secret = self.chat(peer).is_some_and(|chat| chat.secret.is_some());
        cx.spawn(async move |this, cx| {
            let kind = Some(section_filter(section));
            let wanted = Wanted { chat: peer, secret, topic, query: query.clone(), sender: None, kind };
            let start = if from == 0 { String::new() } else { from.to_string() };
            let found = in_chat(wanted, start, PAGE, client).await;
            Self::update_profile(&this, since, cx, |this, profile, cx| {
                // Another section or another search has begun.
                if profile.section != Some(section) || profile.media.query != query || profile.next != from {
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
                    .filter(|message| profile.shared.iter().all(|old| old.id != message.id))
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
        let peer = profile.peer;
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
            let _ = this.update_in(cx, |this, window, cx| then(this, peer, messages, rights, window, cx));
        })
        .detach();
    }

    fn media_forward(&mut self, ids: Vec<i64>, window: &mut Window, cx: &mut Context<Self>) {
        self.media_rights(ids, window, cx, |this, from, messages, rights, window, cx| {
            if !rights.forward {
                return this.notify_user(t("own_some_of_the_chosen").into(), cx);
            }
            this.ask_forward(Parcel { from, messages, nameless: false, may_hide: rights.copy }, window, cx);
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
        let (peer, id) = (profile.peer, profile.media.menu?);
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
            let (icon, words, action) = match () {
                _ if self.files.contains_key(&file) => {
                    ("menu_show_in_folder", t("lng_context_show_in_folder"), Action::Reveal)
                }
                // A press while it comes stops it.
                _ if self.progress.contains_key(&file) => {
                    ("menu_cancel", t("lng_context_cancel_download"), Action::Load)
                }
                _ => ("menu_download", t("lng_media_download"), Action::Load),
            };
            // AddSaveDocumentAction: a protected file is not offered to be saved.
            if icon != "menu_download" || !self.is_file_kept(peer, id) {
                let press: Press = Box::new(move |this, _, cx| this.press(peer, id, file, action, cx));
                add("shared-file", icon, words, press);
            }
        }
        if own {
            if !message.kept {
                let ids = ids.clone();
                let press: Press = Box::new(move |this, window, cx| this.media_forward(ids.clone(), window, cx));
                add("shared-forward", "menu_forward", t("lng_context_forward_msg"), press);
            }
            let press: Press = Box::new(move |this, window, cx| this.media_delete(ids.clone(), window, cx));
            add("shared-delete", "menu_delete", t("lng_context_delete_msg"), press);
            add("shared-choose", "menu_select", t("lng_context_select_msg"), Box::new(move |this, _, cx| this.media_choose(id, cx)));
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

    /// Whether the menu that is open is of something in a section
    pub fn media_menu_open(&self) -> bool {
        self.profile.as_ref().is_some_and(|profile| profile.media.menu.is_some())
    }

    pub fn media_menu_shut(&mut self) {
        if let Some(profile) = &mut self.profile {
            profile.media.menu = None;
        }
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
            .child(top_button("profile-back", back, scale).on_click(cx.listener(|this, _, _, cx| {
                this.profile_back();
                cx.notify();
            })));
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
            .when(!alone, |el| {
                el.child(top_button("profile-close", "info_close", scale).on_click(cx.listener(|this, _, _, cx| {
                    this.profile = None;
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
        let base = div().id("section").flex_1().min_h_0().overflow_y_scroll().pb(px(2.));
        let album = matches!(section, Section::Stories | Section::OldStories);
        let grid = matches!(section, Section::Photos | Section::Videos | Section::Gifs);
        // infoMediaLeft 3, infoMediaSkip 2
        // Row by row: rounded to the dots of the screen, a tile more would not fit.
        let columns = ((width - 6.) / 110.).floor().max(3.);
        let side = ((width - 7. - (columns - 1.) * 2.) / columns).floor();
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
                        part.chunks(columns as usize).map(|row| {
                            let tiles = row.iter().map(|m| self.media_tile(peer, m, side, scale, cx));
                            div().flex().gap(px(2.)).children(tiles.collect::<Vec<_>>())
                        }),
                    ),
                    false if section == Section::Links => {
                        div().px(px(17.)).children(part.iter().map(|m| self.link_row(m, cx)))
                    }
                    false => div().children(part.iter().map(|m| self.shared_row(peer, m, section, scale, cx))),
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
            .when(profile.loading, |el| el.child(note(t("lng_contacts_loading"))))
            .when(!profile.loading && empty, |el| el.child(note(section.nothing(!profile.media.query.is_empty()))))
            .when(!profile.loading && more, |el| {
                el.child(self.when_near(cx, move |this, cx| match section {
                    Section::Groups => this.load_groups(cx),
                    _ => this.load_media(cx),
                }))
            });
        crate::kit::scroll::scrolled("section-scroll", base, |bar| bar).into_any_element()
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
    fn media_marked(&self, el: Stateful<Div>, id: i64, corner: (f32, f32), cx: &mut Context<Self>) -> Stateful<Div> {
        let chosen = self.profile.as_ref().map_or(&[][..], |profile| &profile.media.chosen);
        let on = chosen.contains(&id);
        let circle = || div().absolute().left(px(corner.0)).top(px(corner.1)).size(px(20.));
        let free = || circle().rounded_full().border_2().border_color(c("overviewCheckBorder")).bg(c("overviewCheckBg"));
        el.when(on, |el| el.child(circle().child(crate::groups::manage::mark())))
            .when(!on && !chosen.is_empty(), |el| el.child(free()))
            .on_mouse_down(MouseButton::Right, cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                if let Some(profile) = &mut this.profile {
                    profile.media.menu = Some(id);
                    this.profile_menu = Some(event.position);
                }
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
        self.media_marked(tile, id, (side - 25., 5.), cx) // overviewCheckSkip
    }

    /// Link::paint of overview_layout.cpp: the picture of the page or the
    /// first letter of the site, what the page is about, and the addresses.
    fn link_row(&self, message: &Message, cx: &mut Context<Self>) -> Stateful<Div> {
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
        self.media_marked(row, id, (THUMB - 15., 8. + THUMB - 15.), cx)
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
        let row = div()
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
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if this.media_click(id, event, cx) {
                    return;
                }
                let play = matches!(section, Section::Voices | Section::Music | Section::Tunes);
                this.press(chat, id, file, if play { Action::Play } else { Action::Reveal }, cx)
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
            });
        self.media_marked(row, id, (45., 35.), cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
