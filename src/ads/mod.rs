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
    ui::{LINE, Row, Rustgram},
};
use gpui::{AnyElement, Context, ListOffset, Window, prelude::*, px};
use std::{
    cell::{Cell, RefCell},
    collections::{HashMap, HashSet},
    rc::Rc,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{MessageContent, MessageSource, SponsoredMessages, UserFullInfo},
    functions, types,
};

/// kRequestTimeLimit: how long an answer about the ads of a chat is good for
const KEEP: Duration = Duration::from_secs(5 * 60);

thread_local! {
    /// The ads that Telegram has heard of, by client. Another window of the
    /// account gets the same ads, and each of them is told of once.
    static SEEN: RefCell<HashSet<(i32, Which)>> = RefCell::default();
}

/// Whether Telegram has not heard yet that an ad was seen. Now it does.
fn first_look(client: i32, which: Which) -> bool {
    SEEN.with_borrow_mut(|seen| seen.insert((client, which)))
}

/// Which ad it is, as Telegram wants to be told
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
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
    /// Whether the beginning and the end of it were on the screen
    pub ends: Cell<(bool, bool)>,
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
            media.motion = is_light(&m.video.video).then_some(m.video.video.id);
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
            ends: Cell::default(),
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
    /// Whether the user had Premium when it was asked, for whom there are
    /// others or none
    premium: bool,
    list: Vec<Rc<Ad>>,
    /// At least how many messages lie between two of them; zero is one ad
    /// after all messages.
    between: usize,
}

impl Told {
    /// Whether it can still be shown
    fn good(&self, premium: bool) -> bool {
        self.premium == premium && self.at.elapsed() < KEEP
    }
}

/// All of it belongs to one account and goes with it.
#[derive(Default)]
pub struct State {
    known: HashMap<i64, Told>,
    /// The requests on their way, by chat, and how many there have been
    asked: HashMap<i64, u64>,
    requests: u64,
    /// After which messages of the open channel the ads stand, where zero is
    /// after all of them. Nothing while none of them is among the rows.
    placed: Vec<(i64, Rc<Ad>)>,
    pub menu: Option<Menu>,
    pub found: found::State,
    /// Whether somebody with Premium wants to see ads anyway, once that is known
    wanted: Option<bool>,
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

    /// What is known about the ads of a chat and can still be shown
    fn good(&self, chat: i64, premium: bool) -> Option<&Told> {
        self.known.get(&chat).filter(|told| told.good(premium))
    }

    /// Whether what is known about a chat is too old by now, or for somebody
    /// without Premium when the user has it
    fn stale(&self, chat: i64, premium: bool) -> bool {
        self.known.get(&chat).is_some_and(|told| !told.good(premium))
    }

    /// Whether there are ads for a chat that no row shows yet
    fn waits(&self, chat: i64, premium: bool) -> bool {
        self.placed.is_empty() && self.good(chat, premium).is_some_and(|told| !told.list.is_empty())
    }

    /// The ad over the chat with a bot: the first one
    fn first(&self, chat: i64, premium: bool) -> Option<&Rc<Ad>> {
        self.good(chat, premium)?.list.first()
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

/// Whether the first and the last line of a text are in the view. Those of a
/// text that is higher than the view cannot be there at once, so it counts that
/// they were: `before`.
fn ends(text: (f32, f32), view: (f32, f32), before: (bool, bool)) -> (bool, bool) {
    let high = text.1 - text.0;
    let line = LINE.min(high);
    let inside = |from: f32| high > 0. && from >= view.0 - 0.5 && from + line <= view.1 + 0.5;
    let now = (inside(text.0), inside(text.1 - line));
    if high > view.1 - view.0 { (before.0 || now.0, before.1 || now.1) } else { now }
}

/// The first message on the screen and where it stands, to keep it there when
/// an ad comes below
pub struct Place {
    /// The first row on the screen, and how far its top is from that of the view
    first: usize,
    top: gpui::Pixels,
    row: usize,
    message: i64,
    /// The whole chat is on the screen, and nothing has to be kept.
    fits: bool,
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
        if self.ads.good(chat, premium).is_some() {
            return self.ad_settle(false, cx);
        }
        self.ads.known.remove(&chat);
        if self.may_have_status() && self.ads.wanted != Some(true) {
            // Somebody with Premium has none, unless they are wanted.
            if self.ads.wanted.is_none() {
                self.ad_read_wish(cx);
            }
            return;
        }
        // The answer to the same question is on its way.
        if self.ads.asked.contains_key(&chat) {
            return;
        }
        let Some(client) = self.client() else {
            let (list, between) = demo::ads(chat);
            return self.ad_come(chat, premium, list, between, cx);
        };
        self.ads.requests += 1;
        let number = self.ads.requests;
        self.ads.asked.insert(chat, number);
        cx.spawn(async move |this, cx| {
            let found = functions::get_chat_sponsored_messages(chat, client).await;
            let _ = this.update(cx, |this, cx| {
                // What is wanted may have changed since.
                if this.ads.asked.get(&chat) != Some(&number) {
                    return;
                }
                this.ads.asked.remove(&chat);
                // No answer is as good as no ads. The next opening asks again.
                let Ok(SponsoredMessages::SponsoredMessages(found)) = found else { return };
                let (list, files): (Vec<_>, Vec<_>) = found.messages.iter().map(Ad::read).unzip();
                this.want_files(&files.concat(), cx);
                let marks = list.iter().flat_map(|ad| &ad.entities).filter_map(|entity| match entity.kind {
                    Kind::Custom(id) => Some((entity.range.clone(), id)),
                    _ => None,
                });
                this.want_marks(&marks.collect::<Vec<_>>(), cx);
                this.ad_come(chat, premium, list, found.messages_between.max(0) as usize, cx);
            });
        })
        .detach();
    }

    fn ad_come(&mut self, chat: i64, premium: bool, list: Vec<Ad>, between: usize, cx: &mut Context<Self>) {
        let list = list.into_iter().map(Rc::new).collect();
        self.ads.known.insert(chat, Told { at: Instant::now(), premium, list, between });
        self.ad_settle(false, cx);
        cx.notify();
    }

    /// Whatever is known about ads is wrong now, and none of them stays.
    fn ad_forget(&mut self, cx: &mut Context<Self>) {
        self.ads.known.clear();
        self.ads.asked.clear();
        self.ads.placed.clear();
        self.refresh();
        cx.notify();
    }

    /// Looks after the ads of the open chat each time it is drawn: those that
    /// are too old, or that the user has no more with Premium, go at once, and
    /// others are asked for. No timer runs for that.
    fn ad_watch(&self, cx: &mut Context<Self>) {
        let (Some(chat), premium) = (self.selected, self.has_premium()) else { return };
        let stale = self.ads.stale(chat, premium);
        if !stale && !self.ads.waits(chat, premium) {
            return;
        }
        // The rows of the chat are drawn only after this.
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = view.update(cx, |this, cx| {
                if !stale {
                    return this.ad_settle(false, cx);
                }
                if this.selected == Some(chat) && !this.ads.placed.is_empty() {
                    this.ads.placed.clear();
                    this.refresh();
                }
                this.ad_load(chat, cx);
                cx.notify();
            });
        });
    }

    /// Where the open chat stands. Nothing before it is drawn.
    pub fn ad_place(&self) -> Option<Place> {
        let spots = self.bar.shown.spots.borrow();
        let view = self.list.viewport_bounds();
        let (first, top) = spots.iter().next().map(|(ix, spot)| (*ix, spot.top() - view.top()))?;
        let (row, message) = spots.keys().find_map(|ix| match self.rows.get(*ix) {
            Some(Row::Message { message, .. }) => Some((*ix, message.id)),
            _ => None,
        })?;
        let fits = spots.len() == self.rows.len() && top >= px(0.);
        Some(Place { first, top, row, message, fits })
    }

    /// The list would follow its end, which is an ad now.
    pub fn ad_keep(&mut self, place: &Place) {
        let same = |row: &Row| matches!(row, Row::Message { message, .. } if message.id == place.message);
        if let Some(now) = self.rows.iter().position(same).filter(|_| !place.fits) {
            let (item_ix, offset_in_item) = (place.first + now - place.row, (-place.top).max(px(0.)));
            self.list.scroll_to(ListOffset { item_ix, offset_in_item });
        }
    }

    /// Puts the ads among the messages of the open channel. Whoever is at the
    /// end of it sees the messages stay where they are: the ad is below them,
    /// and only comes when the chat is `scrolled` once more.
    pub fn ad_settle(&mut self, scrolled: bool, cx: &mut Context<Self>) {
        let here = self.selected.filter(|_| self.ads.placed.is_empty() && self.thread.is_none() && self.log_shown().is_none());
        let Some(chat) = here.and_then(|id| self.chat(id)).filter(|chat| chat.kind == ChatKind::Channel && chat.loaded) else {
            return;
        };
        let told = self.ads.good(chat.id, self.has_premium()).filter(|told| !told.list.is_empty());
        let (Some(told), Some(place)) = (told, self.ad_place()) else { return };
        // A chat that fits into the view has nothing to be scrolled.
        let at_end = self.list.logical_scroll_top().item_ix >= self.rows.len();
        if at_end && !scrolled && !place.fits {
            return;
        }
        let spots = self.bar.shown.spots.borrow();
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
        if at_end {
            self.ad_keep(&place);
        }
        cx.notify();
    }

    /// The text of an ad is drawn in a view. Telegram is told once that the
    /// whole of it was seen, and only if somebody can have done that.
    fn ad_seen(&mut self, chat: i64, ad: &Ad, text: (f32, f32), view: (f32, f32), cx: &mut Context<Self>) {
        if !self.ad_visible() || self.ads.good(chat, self.has_premium()).is_none() {
            return;
        }
        ad.ends.set(ends(text, view, ad.ends.get()));
        if ad.ends.get() != (true, true) || !first_look(self.client().unwrap_or(0), Which::Post { chat, id: ad.id }) {
            return;
        }
        match self.client() {
            Some(client) => {
                let seen = functions::view_messages(chat, vec![ad.id], Some(MessageSource::ChatHistory), false, client);
                cx.spawn(async move |_, _| seen.await).detach();
            }
            // That is how the example is looked at: nothing is sent there.
            None => eprintln!("The ad {} of the chat {chat} was seen", ad.id),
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
            let _ = this.update(cx, |this, cx| this.ad_wish(info.has_sponsored_messages_enabled, cx));
        })
        .detach();
    }

    fn ad_wish(&mut self, wanted: bool, cx: &mut Context<Self>) {
        let other = self.ads.wanted.replace(wanted) != Some(wanted);
        // Without Premium it changes nothing.
        if other && self.may_have_status() {
            self.ad_forget(cx);
            self.ad_load_open(cx);
        }
        cx.notify();
    }

    fn ad_load_open(&mut self, cx: &mut Context<Self>) {
        if let Some(chat) = self.selected {
            self.ad_load(chat, cx);
        }
    }

    /// BuildSponsoredSection: a switch for people with Premium, who have no ads
    pub fn ad_switch(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !self.may_have_status() {
            return Vec::new();
        }
        let link = tf("lng_business_about_sponsored_link", &[("emoji", "\u{203a}")]);
        let words = tf("lng_business_about_sponsored", &[("link", &link)]);
        let open = cx.listener(|this, _: &gpui::ClickEvent, _, cx| this.open_address(t("lng_business_about_sponsored_url"), cx));
        let press = cx.listener(|this, _, _, cx| {
            let wanted = this.ads.wanted != Some(true);
            this.ads.wanted = Some(wanted);
            // The answers so far were for the other way, and so are the ads on
            // the screen. New ones are there only after Telegram knows of it.
            this.ad_forget(cx);
            let Some(client) = this.client() else { return this.ad_load_open(cx) };
            cx.spawn(async move |this, cx| {
                let turned = functions::toggle_has_sponsored_messages_enabled(wanted, client).await;
                let _ = this.update(cx, |this, cx| match turned {
                    Ok(_) => this.ad_load_open(cx),
                    Err(error) => {
                        this.ad_wish(!wanted, cx);
                        this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx);
                    }
                });
            })
            .detach();
        });
        vec![
            gap().into_any_element(),
            head(t("lng_business_subtitle_sponsored")).into_any_element(),
            toggle("ads-wanted", t("lng_business_button_sponsored"), self.ads.wanted == Some(true)).on_click(press).into_any_element(),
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
        let now = |text| ends(text, view, (false, false));
        assert!(now((100., 200.)) == (true, true) && now((450., 500.)) == (true, true));
        // One line is missing, at the bottom or at the top. What was there a
        // moment ago does not help.
        assert_eq!(ends((450., 520.), view, (true, true)), (true, false));
        assert_eq!(ends((90., 200.), view, (true, true)), (false, true));
        assert!(now((500., 560.)) == (false, false) && now((40., 100.)) == (false, false));
        // Higher than the view: its end alone is not enough, nor is its beginning.
        assert_eq!(now((0., 490.)), (false, true));
        let begun = now((110., 600.));
        assert_eq!(begun, (true, false));
        assert_eq!(ends((50., 540.), view, begun), (true, false));
        assert_eq!(ends((0., 490.), view, begun), (true, true));
        // Nothing is laid out yet.
        assert_eq!(now((200., 200.)), (false, false));
    }

    #[test]
    fn an_ad_is_told_of_once_by_all_windows() {
        let ad = Which::Post { chat: -7, id: 3 };
        assert!(first_look(-1, ad) && !first_look(-1, ad));
        // Another ad, or the same one of another account
        assert!(first_look(-1, Which::Post { chat: -7, id: 4 }) && first_look(-2, ad));
    }

    #[test]
    fn old_ads_are_not_shown() {
        let told = |at, premium| Told { at, premium, list: vec![Rc::default()], between: 0 };
        let now = Instant::now();
        // A computer that has just been started has no such past.
        let Some(past) = now.checked_sub(KEEP) else { return };
        let known = HashMap::from([(1, told(now, false)), (2, told(past, false))]);
        let state = State { known, ..State::default() };
        assert!(state.waits(1, false) && state.first(1, false).is_some() && !state.stale(1, false));
        assert!(!state.waits(2, false) && state.first(2, false).is_none() && state.stale(2, false));
        // The user has Premium by now.
        assert!(!state.waits(1, true) && state.first(1, true).is_none() && state.stale(1, true));
        // Nothing is known, so nothing is old.
        assert!(!state.stale(3, false) && !state.waits(3, false));
    }

    #[test]
    fn who_pays_is_told_in_lines() {
        assert_eq!(payer(" ООО «Пример» ", ""), ["ООО «Пример»"]);
        assert_eq!(payer("", " \n"), Vec::<String>::new());
    }
}
