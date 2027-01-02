//! Ads of Telegram in channels, in chats with bots and among what is found.
//! An ad is never a message: it has a row, a bar or a line of its own, so it
//! cannot be chosen, passed on, found, counted or read.

pub mod demo;
mod found;
mod menu;
pub mod view;

pub use menu::{About, Menu};

use crate::{
    messages::{
        interact::is_telegram,
        previews::of_photo,
        rich::{Entity, Kind, Link},
    },
    telegram::{
        model::{ChatKind, Media},
        requests::entities,
        td::{content_media, is_light},
    },
    kit::lang::{t, tf},
    settings::window::{gap, head, note_link, toggle},
    ui::{Row, Rustgram},
};
use gpui::{AnyElement, Context, ListOffset, Window, prelude::*, px};
use std::{cell::Cell, collections::HashMap, rc::Rc, time::{Duration, Instant}};
use tdlib_rs::{
    enums::{MessageContent, MessageSource, SponsoredMessages, UserFullInfo},
    functions, types,
};

/// kRequestTimeLimit: how long an answer about the ads of a chat is good for
const KEEP: Duration = Duration::from_secs(5 * 60);

/// Which ad it is, as Telegram wants to be told
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Which {
    /// Over a film
    Film(i64),
    /// In a channel or in a chat with a bot
    Post { chat: i64, id: i64 },
    /// Among what is found
    Found(i64),
}

#[derive(Debug, Default)]
pub struct Ad {
    pub id: i64,
    /// Telegram itself recommends it: nobody has paid
    pub recommended: bool,
    /// Whether one can complain of it
    pub reported: bool,
    pub title: String,
    pub text: String,
    pub entities: Vec<Entity>,
    pub button: String,
    pub url: String,
    /// What is told about who pays for it
    pub payer: Vec<String>,
    pub photo: Option<i32>,
    pub media: Option<Media>,
    pub color: i32,
    /// Telegram is told once that the whole of it was on the screen
    pub seen: Cell<bool>,
}

impl Ad {
    /// Comes with the files to download for it.
    fn read(ad: &types::SponsoredMessage) -> (Self, Vec<i32>) {
        let blank = types::FormattedText { text: String::new(), entities: Vec::new() };
        let text = match &ad.content {
            MessageContent::MessageText(m) => &m.text,
            MessageContent::MessagePhoto(m) => &m.caption,
            MessageContent::MessageVideo(m) => &m.caption,
            MessageContent::MessageAnimation(m) => &m.caption,
            _ => &blank,
        };
        let mut media = content_media(&ad.content).map(|(media, _)| media);
        // It plays by itself and without a sound, as a GIF does.
        // ponytail: a click leads to what the ad is about; Telegram Desktop
        // opens the film with its sound first.
        if let (Some(media), MessageContent::MessageVideo(m)) = (&mut media, &ad.content) {
            media.motion = Some(m.video.video.id).filter(|_| is_light(&m.video.video));
        }
        let photo = ad.sponsor.photo.as_ref().and_then(of_photo).map(|(media, _)| media.file);
        let files = media.iter().flat_map(|media| [Some(media.file), media.motion]).chain([photo]).flatten().collect();
        let ad = Self {
            id: ad.message_id,
            recommended: ad.is_recommended,
            reported: ad.can_be_reported,
            title: ad.title.clone(),
            text: text.text.clone(),
            entities: entities(text),
            button: ad.button_text.clone(),
            url: ad.sponsor.url.clone(),
            payer: payer(&ad.sponsor.info, &ad.additional_info),
            photo,
            media,
            color: ad.accent_color_id,
            seen: Cell::new(false),
        };
        (ad, files)
    }
}

/// The lines about who pays for an ad
fn payer(info: &str, more: &str) -> Vec<String> {
    [info, more].map(str::trim).into_iter().filter(|line| !line.is_empty()).map(String::from).collect()
}

/// What Telegram has answered about the ads of a chat
struct Told {
    at: Instant,
    /// Whether the user had Premium then, for whom there are others or none
    premium: bool,
    list: Vec<Rc<Ad>>,
    /// At least how many messages lie between two of them; zero is one ad
    /// after all messages.
    between: usize,
}

/// All of it belongs to one account and goes with it.
#[derive(Default)]
pub struct State {
    known: HashMap<i64, Told>,
    /// After which messages of the open channel the ads stand, where zero is
    /// after all of them. Nothing while none of them is among the rows.
    placed: Vec<(i64, Rc<Ad>)>,
    pub menu: Option<Menu>,
    pub found: found::State,
    /// The user has Premium and wants to see ads anyway
    wanted: bool,
}

impl State {
    /// The chat was left: its ads come anew with the next opening of it.
    pub fn leave(&mut self) {
        self.placed.clear();
        self.menu = None;
    }

    /// The ads below some messages of the open channel, or below all of them
    pub fn below(&self, ids: impl Fn(i64) -> bool) -> impl Iterator<Item = Row> {
        self.placed.iter().filter(move |(after, _)| ids(*after)).map(|(_, ad)| Row::Ad(ad.clone()))
    }

    /// Whether there are ads for the open chat that no row shows yet
    fn waits(&self, chat: Option<i64>) -> bool {
        self.placed.is_empty() && chat.and_then(|chat| self.known.get(&chat)).is_some_and(|told| !told.list.is_empty())
    }

    /// The ad over the chat with a bot: the first one
    fn first(&self, chat: i64) -> Option<&Rc<Ad>> {
        self.known.get(&chat)?.list.first()
    }

    /// An ad goes for good, by the wish of the user.
    fn drop(&mut self, which: Which) {
        match which {
            Which::Post { chat, id } => {
                self.placed.retain(|(_, ad)| ad.id != id);
                if let Some(told) = self.known.get_mut(&chat) {
                    told.list.retain(|ad| ad.id != id);
                }
            }
            Which::Found(id) => self.found.drop(id),
            Which::Film(_) => {}
        }
    }
}

/// After which of the messages the ads stand: the first one after all of them,
/// every other at least `between` messages higher. Nothing is put between two
/// messages that are `seen` already, so that they do not move.
/// ponytail: only among the messages that are loaded by then.
fn places(ids: &[i64], between: usize, count: usize, seen: impl Fn(i64) -> bool) -> Vec<i64> {
    let (mut places, mut at) = (vec![0], ids.len());
    while between > 0 && places.len() < count && at > between {
        at -= between;
        while at > 0 && ids.get(at).is_some_and(|below| seen(*below)) && seen(ids[at - 1]) {
            at -= 1;
        }
        if at == 0 {
            break;
        }
        places.push(ids[at - 1]);
    }
    places.truncate(count);
    places
}

/// Whether the whole of a text is on the screen. One that is higher than the
/// view was read to its end.
fn whole(text: (f32, f32), view: (f32, f32)) -> bool {
    let higher = text.1 - text.0 > view.1 - view.0;
    text.1 <= view.1 + 0.5 && text.1 > view.0 && (higher || text.0 >= view.0 - 0.5)
}

impl Rustgram {
    /// isTopBarFor: the ads of a bot stand in a bar over the chat.
    fn ad_of_bot(&self, chat: i64) -> bool {
        let chat = self.chat(chat).filter(|chat| chat.kind == ChatKind::Private);
        chat.is_some_and(|chat| chat.app.is_some() || self.people.get(&chat.peer).is_some_and(|who| who.bot))
    }

    /// The chat has been opened: asks for its ads, unless the answer is still good.
    pub fn ad_load(&mut self, chat: i64, cx: &mut Context<Self>) {
        // canHaveFor
        if !self.ad_of_bot(chat) && self.chat(chat).is_none_or(|chat| chat.kind != ChatKind::Channel) {
            return;
        }
        let premium = self.has_premium();
        let good = self.ads.known.get(&chat);
        if good.is_some_and(|told| told.premium == premium && told.at.elapsed() < KEEP) {
            return self.ad_settle(false, cx);
        }
        self.ads.known.remove(&chat);
        let Some(client) = self.client() else {
            let (list, between) = demo::ads(chat);
            return self.ad_come(chat, list, between, cx);
        };
        cx.spawn(async move |this, cx| {
            // No answer is as good as no ads. The next opening asks again.
            let Ok(SponsoredMessages::SponsoredMessages(found)) = functions::get_chat_sponsored_messages(chat, client).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let (list, files): (Vec<_>, Vec<_>) = found.messages.iter().map(Ad::read).unzip();
                this.want_files(&files.concat(), cx);
                let marks = list.iter().flat_map(|ad| &ad.entities).filter_map(|entity| match entity.kind {
                    Kind::Custom(id) => Some((entity.range.clone(), id)),
                    _ => None,
                });
                this.want_marks(&marks.collect::<Vec<_>>(), cx);
                this.ad_come(chat, list, found.messages_between.max(0) as usize, cx);
            });
        })
        .detach();
    }

    fn ad_come(&mut self, chat: i64, list: Vec<Ad>, between: usize, cx: &mut Context<Self>) {
        let list = list.into_iter().map(Rc::new).collect();
        let told = Told { at: Instant::now(), premium: self.has_premium(), list, between };
        self.ads.known.insert(chat, told);
        self.ad_settle(false, cx);
        cx.notify();
    }

    /// Puts the ads among the messages of the open channel. Whoever is at the
    /// end of it sees the messages stay where they are: the ad is below them,
    /// and only comes when the chat is `scrolled` once more.
    pub fn ad_settle(&mut self, scrolled: bool, cx: &mut Context<Self>) {
        let here = self.selected.filter(|_| self.ads.placed.is_empty() && self.thread.is_none() && self.log_shown().is_none());
        let Some(chat) = here.and_then(|id| self.chat(id)).filter(|chat| chat.kind == ChatKind::Channel && chat.loaded) else {
            return;
        };
        let Some(told) = self.ads.known.get(&chat.id).filter(|told| !told.list.is_empty()) else { return };
        let spots = self.bar.shown.spots.borrow();
        let view = self.list.viewport_bounds();
        let Some((first, top)) = spots.iter().next().map(|(ix, spot)| (*ix, spot.top() - view.top())) else { return };
        let message_at = |rows: &[Row], of: i64| rows.iter().position(|row| matches!(row, Row::Message { message, .. } if message.id == of));
        let held = spots.keys().find_map(|ix| match self.rows.get(*ix) {
            Some(Row::Message { message, .. }) => Some((*ix, message.id)),
            _ => None,
        });
        let Some((held_at, held)) = held else { return };
        // A chat that fits into the view has nothing to be scrolled.
        let fits = spots.len() == self.rows.len() && top >= px(0.);
        let at_end = self.list.logical_scroll_top().item_ix >= self.rows.len();
        if at_end && !scrolled && !fits {
            return;
        }
        let ids: Vec<i64> = chat.messages.iter().filter(|m| (chat.start..=chat.end).contains(&m.id)).map(|m| m.id).collect();
        let on_screen = |id: i64| {
            spots.keys().any(|ix| match self.rows.get(*ix) {
                Some(Row::Message { message, album, .. }) => message.id == id || album.iter().any(|part| part.id == id),
                _ => false,
            })
        };
        let places = places(&ids, told.between, told.list.len(), on_screen);
        let placed = places.into_iter().zip(told.list.iter().cloned()).collect();
        drop(spots);
        self.ads.placed = placed;
        self.refresh();
        // The list would follow its end, which is the ad now.
        if let Some(now) = message_at(&self.rows, held).filter(|_| at_end && !fits) {
            self.list.scroll_to(ListOffset { item_ix: first + now - held_at, offset_in_item: (-top).max(px(0.)) });
        }
        cx.notify();
    }

    /// The whole text of an ad is drawn. Telegram is told of it once, and only
    /// if somebody can have seen it.
    pub fn ad_seen(&mut self, chat: i64, ad: &Ad, cx: &mut Context<Self>) {
        if ad.seen.get() || !self.ad_visible() {
            return;
        }
        ad.seen.set(true);
        if let Some(client) = self.client() {
            let seen = functions::view_messages(chat, vec![ad.id], Some(MessageSource::ChatHistory), false, client);
            cx.spawn(async move |_, _| seen.await).detach();
        }
    }

    /// Whether the window is in front and nothing lies over the chats
    fn ad_visible(&self) -> bool {
        self.active && !self.sections.covered.0 && !crate::app::lock::on()
    }

    /// Whether somebody with Premium sees ads all the same is known to
    /// Telegram only.
    pub fn ad_read_wish(&mut self, cx: &mut Context<Self>) {
        let (Some(client), me) = (self.client(), self.me) else { return };
        cx.spawn(async move |this, cx| {
            let Ok(UserFullInfo::UserFullInfo(info)) = functions::get_user_full_info(me, client).await else { return };
            let _ = this.update(cx, |this, cx| {
                this.ads.wanted = info.has_sponsored_messages_enabled;
                cx.notify();
            });
        })
        .detach();
    }

    /// SetupSponsored: a switch for people with Premium, who have no ads
    pub fn ad_switch(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.may_have_status() {
            return Vec::new();
        }
        let link = tf("lng_business_about_sponsored_link", &[("emoji", "\u{203a}")]);
        let words = tf("lng_business_about_sponsored", &[("link", &link)]);
        let open = cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.open_address(t("lng_business_about_sponsored_url"), cx));
        let press = cx.listener(|this, _, _, cx| {
            let wanted = !this.ads.wanted;
            this.ads.wanted = wanted;
            // The answers so far were for the other way.
            this.ads.known.clear();
            cx.notify();
            let Some(client) = this.client() else { return };
            cx.spawn(async move |this, cx| {
                if let Err(error) = functions::toggle_has_sponsored_messages_enabled(wanted, client).await {
                    let _ = this.update(cx, |this, cx| {
                        this.ads.wanted = !wanted;
                        this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                    });
                }
            })
            .detach();
        });
        vec![
            gap().into_any_element(),
            head(t("lng_business_subtitle_sponsored")).into_any_element(),
            toggle("ads-wanted", t("lng_business_button_sponsored"), self.ads.wanted).on_click(press).into_any_element(),
            note_link("ads-platform", words, &link, open).into_any_element(),
        ]
    }

    /// The ad was clicked: Telegram hears of it first, then its link opens.
    fn ad_press(&mut self, chat: i64, ad: &Ad, media: bool, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(client) = self.client() {
            let id = ad.id;
            cx.spawn(async move |_, _| functions::click_chat_sponsored_message(chat, id, media, false, client).await).detach();
        }
        self.ad_follow(ad.url.clone(), window, cx);
    }

    /// What belongs to Telegram opens at once, and about the rest the user is
    /// asked.
    pub fn ad_follow(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        let link = if is_telegram(&url) { Link::Url(url) } else { Link::Hidden(url) };
        self.follow(link, window, cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ads_stand_apart_and_move_nothing() {
        let ids: Vec<i64> = (1..=10).collect();
        // One after all messages, whatever there are of them
        assert_eq!(places(&ids, 0, 3, |_| false), [0]);
        assert_eq!(places(&ids, 20, 3, |_| false), [0]);
        assert_eq!(places(&[], 5, 1, |_| false), [0]);
        assert_eq!(places(&ids, 4, 9, |_| false), [0, 6, 2]);
        assert_eq!(places(&ids, 4, 2, |_| false), [0, 6]);
        // The last five are on the screen: the second ad goes above them.
        assert_eq!(places(&ids, 4, 3, |id| id > 5), [0, 5, 1]);
        assert_eq!(places(&ids, 4, 3, |_| true), [0]);
        assert!(places(&ids, 4, 0, |_| false).is_empty());
    }

    #[test]
    fn only_a_whole_text_is_seen() {
        let view = (100., 500.);
        assert!(whole((100., 200.), view) && whole((450., 500.), view));
        assert!(!whole((450., 520.), view) && !whole((90., 200.), view));
        // Higher than the view: its end counts.
        assert!(whole((0., 490.), view) && !whole((0., 510.), view));
        assert!(!whole((-900., 50.), view));
    }

    #[test]
    fn who_pays_is_told_in_lines() {
        assert_eq!(payer(" ООО «Пример» ", ""), ["ООО «Пример»"]);
        assert_eq!(payer("", " \n"), Vec::<String>::new());
    }
}
