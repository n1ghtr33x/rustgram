//! Telegram Business: what a company shows of itself and what it answers by
//! itself. settings_business.cpp and settings/business of Telegram Desktop.
//!
//! Other people see all of this, so nothing leaves this program before the
//! user presses «Save». What is being changed on a page is a `Draft`, which
//! knows what Telegram has and what the page shows now; leaving it with
//! changes asks first. Telegram Desktop has no such button: it sends the page
//! when it is left.

mod auto;
mod bots;
mod demo;
mod hours;
mod intro;
mod links;
mod place;
mod recipients;
mod replies;
mod stickers;

use crate::{
    kit::{
        anim, backdrop,
        boxes::{Dialog, label, label_rich},
        input::{InputEvent, TextInput},
        lang::{say, t, tf},
        theme::c,
    },
    premium::{cover, draw, feature_line, premium_button},
    settings::window::{Page, note, plain_row, tell},
    ui::{Rustgram, active_button},
};
use auto::Auto;
use bots::Bot;
use gpui::{
    AnyElement, ClickEvent, Context, Div, Entity, FocusHandle, Focusable, ListState, ScrollHandle, SharedString, Stateful,
    Window, div, prelude::*, px,
};
use hours::{Hours, Time};
pub use intro::Intro;
use place::Place;
pub use replies::Kind;
use std::collections::HashMap;
use tdlib_rs::{enums::UserFullInfo, functions, types};

/// A page about the company
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Area {
    /// The list of the others
    Home,
    Hello,
    Away,
    /// The quick replies, and the messages of one of them
    Replies,
    Reply(Kind),
    Hours,
    Place,
    Links,
    Intro,
    Bots,
}

impl Area {
    pub fn title(self) -> &'static str {
        t(match self {
            Self::Home => "lng_business_title",
            Self::Hello | Self::Reply(Kind::Hello) => "lng_greeting_title",
            Self::Away | Self::Reply(Kind::Away) => "lng_away_title",
            Self::Replies | Self::Reply(Kind::Own) => "lng_replies_title",
            Self::Hours => "lng_hours_title",
            Self::Place => "lng_location_title",
            Self::Links => "lng_chat_links_title",
            Self::Intro => "lng_chat_intro_title",
            Self::Bots => "lng_chat_automation_title",
        })
    }

    /// Everybody may have a bot; the rest is for Premium only.
    pub fn needs_premium(self) -> bool {
        !matches!(self, Self::Home | Self::Bots)
    }

    pub fn up(self) -> Option<Self> {
        match self {
            Self::Home => None,
            Self::Reply(Kind::Hello) => Some(Self::Hello),
            Self::Reply(Kind::Away) => Some(Self::Away),
            Self::Reply(Kind::Own) => Some(Self::Replies),
            _ => Some(Self::Home),
        }
    }
}

/// What a page is filled in with
#[derive(Clone, Debug)]
enum Form {
    Auto(Auto),
    Bot(Bot),
    Hours(Hours),
    Intro(Intro),
    Place(Place),
}

impl Form {
    /// Whether Telegram would get the same. What is switched off may have been
    /// changed, and nobody would know.
    fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Auto(a), Self::Auto(b)) => a.same(b),
            (Self::Bot(a), Self::Bot(b)) => a.wire() == b.wire(),
            (Self::Hours(a), Self::Hours(b)) => a.wire() == b.wire(),
            (Self::Intro(a), Self::Intro(b)) => a.wire() == b.wire(),
            (Self::Place(a), Self::Place(b)) => a.wire() == b.wire() && a.wrong() == b.wrong(),
            _ => false,
        }
    }

    /// The page after Telegram has got something else than it had when the page
    /// was opened: what the user has not touched here becomes as it is there.
    fn joined(&self, first: &Self, other: &Self) -> Self {
        match (self, first, other) {
            (Self::Auto(now), Self::Auto(first), Self::Auto(other)) => Self::Auto(now.joined(first, other)),
            (Self::Bot(now), Self::Bot(first), Self::Bot(other)) => Self::Bot(now.joined(first, other)),
            (Self::Hours(now), Self::Hours(first), Self::Hours(other)) => Self::Hours(now.joined(first, other)),
            (Self::Intro(now), Self::Intro(first), Self::Intro(other)) => Self::Intro(now.joined(first, other)),
            (Self::Place(now), Self::Place(first), Self::Place(other)) => Self::Place(now.joined(first, other)),
            _ => self.clone(),
        }
    }

    /// What stands in the fields of the page
    fn texts(&self) -> Vec<&str> {
        match self {
            Self::Auto(_) | Self::Hours(_) => Vec::new(),
            Self::Bot(bot) => vec![&bot.typed],
            Self::Intro(intro) => vec![&intro.title, &intro.message],
            Self::Place(place) => vec![&place.address, &place.typed],
        }
    }
}

/// One thing of a page: what the user has made of it, or else what Telegram has now
fn pick<T: Clone + PartialEq>(now: &T, first: &T, other: &T) -> T {
    if now == first { other.clone() } else { now.clone() }
}

/// A page that is being changed
#[derive(Clone)]
pub struct Draft {
    area: Area,
    /// What Telegram has, and what the page shows
    first: Form,
    now: Form,
    /// The fields of the page, whose texts are in `now` too
    fields: Vec<Entity<TextInput>>,
    /// What is on its way to Telegram, and the number of the request: an
    /// answer is for the draft that has asked, and for no later one.
    sent: Option<(u64, Form)>,
    error: Option<String>,
}

impl Draft {
    fn is_changed(&self) -> bool {
        !self.first.same(&self.now)
    }

    /// Whether something would be lost with the page. What is on its way goes on without it.
    fn is_unsent(&self) -> bool {
        !self.sent.as_ref().map_or(&self.first, |(_, sent)| sent).same(&self.now)
    }

    /// Telegram has something else by now. Says whether the user has to know:
    /// not if it is only what stands on the page anyway.
    fn follow(&mut self, form: Form) -> bool {
        let told = !self.now.same(&form);
        self.now = self.now.joined(&self.first, &form);
        self.first = form;
        told
    }

    /// Whether it is still wanted on that page: the messages that a page
    /// speaks of have a page of their own behind it.
    fn covers(&self, area: Area) -> bool {
        self.area == area || area.up() == Some(self.area)
    }
}

#[derive(Default)]
pub struct State {
    /// What Telegram has, by the page it is for. Nothing before it has told.
    known: HashMap<Area, Form>,
    draft: Option<Draft>,
    /// The number of the last request to save a page
    request: u64,
    /// Why the open page cannot be shown
    trouble: Option<String>,
    zones: Vec<types::TimeZone>,
    pub replies: replies::Replies,
    links: links::Links,
    pub bars: bots::Bars,
}

impl State {
    /// The draft that this request was made for, which has its answer now.
    /// Another page may be open by then, or the same one may have been left
    /// and opened again.
    fn answered(&mut self, number: u64) -> Option<&mut Draft> {
        let draft = self.draft.as_mut()?;
        draft.sent.take_if(|sent| sent.0 == number)?;
        Some(draft)
    }
}

/// What a menu over the pages is about
#[derive(Clone)]
pub enum Menu {
    /// A message of the open quick reply
    Message(i64),
    /// The open quick reply itself
    Reply,
    /// A link to the chat
    Link(String),
}

/// What a box is about. All of them are `Dialog::Business`.
#[derive(Clone)]
pub enum Ask {
    /// Whether what was changed is thrown away, and the page that is next. No
    /// page closes the settings.
    Leave(Option<Page>),
    /// The same where a bot was found and not added
    LeaveBot(Option<Page>),
    /// What a right that was given means
    Warned(String),
    Day { day: usize, spans: Vec<hours::Span> },
    Time(Time),
    Zone { scroll: ScrollHandle },
    People(recipients::Choosing),
    /// After how many days somebody is greeted again
    Period,
    /// The name of a new quick reply, or of an old one
    Name { old: Option<i32>, field: Entity<TextInput>, error: Option<String> },
    DeleteReply(i32),
    DeleteMessage(i64),
    /// A link to the chat that is made or changed
    Link(links::Writing),
    DeleteLink(String),
    Stickers { goal: stickers::For, list: ListState },
}

impl Ask {
    pub fn focus(&self, cx: &gpui::App) -> Option<FocusHandle> {
        match self {
            Self::Name { field, .. } => Some(field.focus_handle(cx)),
            Self::Link(writing) => Some(writing.text.focus_handle(cx)),
            _ => self.find().map(|field| field.focus_handle(cx)),
        }
    }

    /// The field that Esc empties first
    pub fn find(&self) -> Option<&Entity<TextInput>> {
        match self {
            Self::People(choosing) => Some(&choosing.find),
            _ => None,
        }
    }
}

/// Why Telegram has refused
fn explained(error: &types::Error) -> String {
    eprintln!("business: {} {}", error.code, error.message);
    match error.message.as_str() {
        "BUSINESS_RECIPIENTS_EMPTY" => t("lng_greeting_recipients_empty").into(),
        "PREMIUM_ACCOUNT_REQUIRED" => t("own_business_premium").into(),
        "BOT_BUSINESS_MISSING" => t("lng_chatbots_not_supported").into(),
        message => say("own_it_did_not_work", &[("message", &message)]),
    }
}

/// The height of the bar with the button, and of the words over it
const SAVE: f32 = 58.;
const WRONG: f32 = 44.;

impl Rustgram {
    /// The open page, if it is one of these
    fn business_area(&self) -> Option<Area> {
        match self.settings.as_ref()?.page() {
            Page::Business(area) => Some(area),
            _ => None,
        }
    }

    /// The box that is open
    fn business_ask(&mut self) -> Option<&mut Ask> {
        match &mut self.dialog {
            Some(Dialog::Business(ask)) => Some(&mut **ask),
            _ => None,
        }
    }

    pub fn business_open(&mut self, area: Area, cx: &mut Context<Self>) {
        self.business.trouble = None;
        if !self.business.draft.as_ref().is_some_and(|draft| draft.covers(area)) {
            self.business.draft = None;
        }
        self.business_read(cx);
        self.business_begin(cx);
        self.business_want_replies(cx);
        match area {
            Area::Hours => self.business_zones(cx),
            Area::Links => self.business_want_links(cx),
            Area::Bots => self.business_want_bot(cx),
            Area::Intro => self.want_greeting_stickers(cx),
            Area::Reply(_) => self.business_reply_begin(cx),
            _ => {}
        }
    }

    /// What Telegram has of this account now
    fn business_read(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        let me = self.me;
        cx.spawn(async move |this, cx| {
            let found = functions::get_user_full_info(me, client).await;
            let _ = this.update(cx, |this, cx| match found {
                Ok(UserFullInfo::UserFullInfo(full)) => this.business_told(full.business_info.as_ref(), cx),
                Err(error) => this.business_failed(explained(&error), cx),
            });
        })
        .detach();
    }

    /// The same when it comes by itself, from another device too
    pub fn business_told(&mut self, info: Option<&types::BusinessInfo>, cx: &mut Context<Self>) {
        let known = &mut self.business.known;
        let hello = Auto::greeting(info.and_then(|info| info.greeting_message_settings.as_ref()));
        let away = Auto::away(info.and_then(|info| info.away_message_settings.as_ref()));
        known.insert(Area::Hello, Form::Auto(hello));
        known.insert(Area::Away, Form::Auto(away));
        known.insert(Area::Hours, Form::Hours(Hours::read(info.and_then(|info| info.opening_hours.as_ref()))));
        known.insert(Area::Place, Form::Place(Place::read(info.and_then(|info| info.location.as_ref()))));
        known.insert(Area::Intro, Form::Intro(Intro::read(info.and_then(|info| info.start_page.as_ref()))));
        self.business_begin(cx);
    }

    /// What Telegram has for one page that it tells of apart
    fn business_knows(&mut self, area: Area, form: Form, cx: &mut Context<Self>) {
        self.business.known.insert(area, form);
        self.business_begin(cx);
    }

    /// The same of anybody: what somebody else shows in an empty chat may change.
    pub fn business_full_told(&mut self, user: i64, full: &types::UserFullInfo, cx: &mut Context<Self>) {
        let info = full.business_info.as_ref();
        if user == self.me {
            return self.business_told(info, cx);
        }
        if let Some(chat) = self.people_chat(user) {
            self.greeting_told(chat, Intro::read(info.and_then(|info| info.start_page.as_ref())), cx);
        }
    }

    fn business_failed(&mut self, words: String, cx: &mut Context<Self>) {
        // A page that is filled in already stays as it is. One that still waits
        // for something says this and offers to ask again.
        if self.business.draft.is_some() {
            self.notify_user(words.clone(), cx);
        }
        self.business.trouble = Some(words);
        cx.notify();
    }

    /// Fills the open page in with what Telegram has. What the user has
    /// changed on it stays, and the rest becomes as it was made elsewhere:
    /// a page is sent as a whole, and must not bring back what was taken away
    /// on another device.
    fn business_begin(&mut self, cx: &mut Context<Self>) {
        let Some(open) = self.business_area() else { return };
        let area = self.business.draft.as_ref().map_or(open, |draft| draft.area);
        let Some(form) = self.business.known.get(&area).cloned() else { return };
        match &mut self.business.draft {
            Some(draft) if draft.sent.is_some() => return,
            // Nothing new: what is typed and not chosen yet stays too.
            Some(draft) if draft.first.same(&form) => {}
            Some(draft) if draft.is_changed() => {
                let told = draft.follow(form).then(|| t("own_business_changed"));
                let asks = draft.is_changed();
                draft.error = told.filter(|_| asks).map(Into::into);
                let texts: Vec<_> = draft.now.texts().into_iter().map(str::to_string).collect();
                for (field, text) in draft.fields.clone().into_iter().zip(texts) {
                    if field.read(cx).text() != text {
                        field.update(cx, |field, cx| field.set(&text, cx));
                    }
                }
                if let Some(words) = told.filter(|_| !asks) {
                    self.notify_user(words.into(), cx);
                }
            }
            _ => {
                let fields = self.business_fields(&form, cx);
                let (first, now) = (form.clone(), form);
                self.business.draft = Some(Draft { area, first, now, fields, sent: None, error: None });
            }
        }
        self.business_auto_follow();
        // The messages of the page may be another quick reply now.
        if matches!(open, Area::Reply(_)) && !self.business_can_write() {
            self.business_reply_begin(cx);
        }
        if area == Area::Hours {
            self.business_zones(cx);
        }
        self.business_want_map(cx);
        self.business_intro_files(cx);
        cx.notify();
    }

    /// Puts a text into a field of the page, as if it was typed.
    fn business_field(&mut self, at: usize, text: &str, cx: &mut Context<Self>) {
        if let Some(field) = self.business.draft.as_ref().and_then(|draft| draft.fields.get(at)).cloned() {
            field.update(cx, |field, cx| field.set(text, cx));
        }
    }

    fn business_fields(&self, form: &Form, cx: &mut Context<Self>) -> Vec<Entity<TextInput>> {
        let mut field = |hint, text: &str, put: fn(&mut Form, String)| {
            let field = cx.new(|cx| TextInput::new(hint, cx));
            field.update(cx, |field, cx| field.set(text, cx));
            cx.subscribe(&field, move |this, field, event, cx| {
                if matches!(event, InputEvent::Changed) {
                    let text = field.read(cx).text().to_string();
                    this.business_edit(cx, |form| put(form, text));
                    this.business_want_map(cx);
                }
            })
            .detach();
            field
        };
        match form {
            Form::Auto(_) | Form::Hours(_) => Vec::new(),
            Form::Bot(_) => {
                let field = cx.new(|cx| TextInput::new(t("lng_chatbots_placeholder"), cx));
                cx.subscribe(&field, |this, field, event, cx| {
                    if matches!(event, InputEvent::Changed) {
                        this.business_bot_typed(field.read(cx).text().to_string(), cx);
                    }
                })
                .detach();
                vec![field]
            }
            Form::Intro(intro) => vec![
                field(t("lng_chat_intro_enter_title"), &intro.title, |form, text| {
                    if let Form::Intro(intro) = form {
                        intro.title = text;
                    }
                }),
                field(t("lng_chat_intro_enter_message"), &intro.message, |form, text| {
                    if let Form::Intro(intro) = form {
                        intro.message = text;
                    }
                }),
            ],
            Form::Place(place) => vec![
                field(t("lng_location_address"), &place.address, |form, text| {
                    if let Form::Place(place) = form {
                        place.address = text;
                    }
                }),
                field(t("own_coordinates_or_a_link"), &place.typed, |form, text| {
                    if let Form::Place(place) = form {
                        place.typed = text;
                    }
                }),
            ],
        }
    }

    /// The user changes something on the page.
    fn business_edit(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Form)) {
        if let Some(draft) = &mut self.business.draft {
            let old = draft.now.clone();
            change(&mut draft.now);
            // A field tells of every text, of one that was put into it too.
            if !old.same(&draft.now) {
                draft.error = None;
            }
            cx.notify();
        }
    }

    /// Why the page cannot be saved as it stands
    fn business_wrong(&self, form: &Form) -> Option<String> {
        match form {
            Form::Auto(auto) => auto.wrong(self.business_reply_count(auto.kind())).map(Into::into),
            Form::Bot(bot) => bot.wrong().map(Into::into),
            Form::Hours(_) => None,
            Form::Intro(intro) => intro.wrong(self.business_intro_most()),
            Form::Place(place) => place.wrong(),
        }
    }

    /// The button «Save» was pressed.
    fn business_save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(draft) = self.business.draft.clone().filter(|draft| draft.sent.is_none() && draft.is_changed()) else { return };
        let wrong = self.business_wrong(&draft.now);
        let (area, first, sent) = (draft.area, draft.first, draft.now);
        // Who is let go when nobody is connected any more
        let old = match &first {
            Form::Bot(bot) => bot.user.unwrap_or(0),
            _ => 0,
        };
        self.business.request += 1;
        let number = self.business.request;
        let Some(draft) = &mut self.business.draft else { return };
        draft.error = wrong;
        if draft.error.is_some() {
            return cx.notify();
        }
        draft.sent = Some((number, sent.clone()));
        cx.notify();
        let Some(client) = self.client() else { return self.business_saved((number, area), sent, Ok(()), window, cx) };
        cx.spawn_in(window, async move |this, cx| {
            // No update tells that the bot has got or lost a right on another
            // device, so Telegram is asked before all of them are sent.
            if matches!(sent, Form::Bot(_)) {
                let found = bots::connected(client).await;
                let goes = this.update_in(cx, |this, window, cx| match found {
                    Ok(bot) if first.same(&Form::Bot(bot.clone())) => true,
                    Ok(bot) => {
                        this.business_overtaken(number, bot, cx);
                        false
                    }
                    Err(error) => {
                        this.business_saved((number, area), sent.clone(), Err(error), window, cx);
                        false
                    }
                });
                if !goes.unwrap_or(false) {
                    return;
                }
            }
            let result = match &sent {
                Form::Auto(auto) if auto.away => {
                    functions::set_business_away_message_settings(auto.away_wire(), client).await
                }
                Form::Auto(auto) => {
                    functions::set_business_greeting_message_settings(auto.greeting_wire(), client).await
                }
                Form::Bot(bot) => match bot.wire() {
                    Some(bot) => functions::set_business_connected_bot(bot, client).await,
                    None => functions::delete_business_connected_bot(old, client).await,
                },
                Form::Hours(hours) => functions::set_business_opening_hours(hours.wire(), client).await,
                Form::Intro(intro) => functions::set_business_start_page(intro.wire(), client).await,
                Form::Place(place) => functions::set_business_location(place.wire(), client).await,
            };
            let _ = this.update_in(cx, |this, window, cx| this.business_saved((number, area), sent, result, window, cx));
        })
        .detach();
    }

    /// The bot is not the same as when the page was opened. Nothing is sent
    /// then: the page shows what there is now, and waits for the button again.
    fn business_overtaken(&mut self, number: u64, bot: Bot, cx: &mut Context<Self>) {
        if self.business.answered(number).is_none() {
            self.business_unsaved(Area::Bots, t("own_business_changed"), cx);
        }
        self.business_knows(Area::Bots, Form::Bot(bot), cx);
    }

    /// The same words where the page is not seen any more
    fn business_unsaved(&mut self, area: Area, reason: &str, cx: &mut Context<Self>) {
        self.notify_user(tf("own_business_not_saved", &[("page", area.title()), ("reason", reason)]), cx);
    }

    /// Telegram has answered. Only what it has agreed to is taken for saved;
    /// otherwise the page stays with everything that was chosen.
    fn business_saved(
        &mut self,
        (number, area): (u64, Area),
        sent: Form,
        result: Result<(), types::Error>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let open = self.business_area() == Some(area);
        let front = self.is_in_front();
        if result.is_ok() {
            let old = self.business.known.insert(area, sent.clone());
            let words = match (&sent, old) {
                (Form::Bot(Bot { user: Some(bot), .. }), Some(Form::Bot(old))) if old.user != Some(*bot) => {
                    tf("lng_chatbots_added_success", &[("bot", &self.business_name(*bot))])
                }
                _ => t("own_saved").into(),
            };
            self.notify_user(words, cx);
        }
        let draft = self.business.answered(number);
        match result {
            Ok(()) => {
                // Another draft of the same page began with what there was before.
                let Some(draft) = draft else { return self.business_begin(cx) };
                draft.first = sent;
                // Something else may have been changed meanwhile.
                let done = !draft.is_changed();
                if open && done && front && self.dialog.is_none() {
                    self.settings_back(window, cx);
                }
            }
            Err(error) => {
                let words = explained(&error);
                let own = draft.map(|draft| draft.error = Some(words.clone())).is_some();
                if !own || !open {
                    self.business_unsaved(area, &words, cx);
                }
                // Nobody knows what has come through before the line broke.
                self.business_read(cx);
                if area == Area::Bots {
                    self.business_want_bot(cx);
                }
            }
        }
        cx.notify();
    }

    /// Asks before changes are left behind; `to` is the page that is next.
    /// Says whether the settings have to stay as they are until the answer.
    pub fn business_stays(&mut self, to: Option<Page>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(draft) = self.business.draft.as_ref().filter(|_| self.settings.is_some()) else { return false };
        let ask = match &draft.now {
            _ if matches!(to, Some(Page::Business(area)) if draft.covers(area)) => return false,
            _ if draft.is_unsent() => Ask::Leave(to),
            Form::Bot(bot) if draft.sent.is_none() && bot.is_left_out() => Ask::LeaveBot(to),
            _ => return false,
        };
        self.ask(Dialog::Business(Box::new(ask)), window, cx);
        true
    }

    fn business_left(&mut self, to: Option<Page>, window: &mut Window, cx: &mut Context<Self>) {
        self.business.draft = None;
        self.close_boxes(window, cx);
        match to {
            Some(page) => self.turn_to(page, window, cx),
            None => self.close_settings(window, cx),
        }
    }

    // The pages

    /// The wallpaper of all chats behind the messages of a page. It has a
    /// place of its own: the chat under the settings has another size, and two
    /// of them in one place are never ready.
    fn business_wall(&self) -> Div {
        let paper = backdrop::common(&self.layout);
        let tint = self.layout.has_backdrop();
        backdrop::layer(self.business_wall_place(), 0, paper.as_ref(), 0, tint, backdrop::Lines::Tall(480))
    }

    fn business_wall_place(&self) -> SharedString {
        format!("{}-business", self.room_wall()).into()
    }

    pub fn business_rows(&self, area: Area, cx: &mut Context<Self>) -> Vec<AnyElement> {
        match area {
            Area::Home => return self.business_home(cx),
            Area::Replies => return self.business_reply_list(cx),
            Area::Links => return self.business_links_page(cx),
            _ => {}
        }
        let Some(draft) = self.business.draft.as_ref().filter(|draft| draft.area == area) else {
            return self.business_waiting(area, cx);
        };
        match &draft.now {
            // The page tells how many messages there are.
            Form::Auto(_) if !self.business.replies.are_known() && self.client().is_some() => self.business_waiting(area, cx),
            Form::Auto(auto) => self.business_auto_page(auto, cx),
            Form::Bot(bot) => self.business_bot_page(draft, bot, cx),
            Form::Hours(hours) => self.business_hours_page(hours, cx),
            Form::Intro(intro) => self.business_intro_page(draft, intro, cx),
            Form::Place(place) => self.business_place_page(draft, place, cx),
        }
    }

    /// Before Telegram has answered
    fn business_waiting(&self, area: Area, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(trouble) = &self.business.trouble else {
            let wait = anim::infinite_radial("business-wait", 32., 3., c("windowActiveTextFg"));
            return vec![div().flex().justify_center().p(px(30.)).child(wait).into_any_element()];
        };
        let again = plain_row("business-again")
            .text_color(c("windowActiveTextFg"))
            .child(t("lng_bot_download_retry"))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.business_open(area, cx);
                cx.notify();
            }));
        vec![note(trouble.clone()).pt(px(14.)).into_any_element(), again.into_any_element()]
    }

    fn business_home(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let on = self.may_have_status();
        let about = t(if on { "lng_business_unlocked" } else { "lng_business_about" });
        let mut rows = vec![cover(t("lng_business_title"), about).into_any_element()];
        const ROWS: [(&str, Area, &str, &str, &str); 8] = [
            (
                "business-greeting",
                Area::Hello,
                "settings_premium_status",
                "lng_business_subtitle_greeting_messages",
                "lng_business_about_greeting_messages",
            ),
            (
                "business-away",
                Area::Away,
                "settings_business_away",
                "lng_business_subtitle_away_messages",
                "lng_business_about_away_messages",
            ),
            (
                "business-replies",
                Area::Replies,
                "settings_business_quick",
                "lng_business_subtitle_quick_replies",
                "lng_business_about_quick_replies",
            ),
            (
                "business-hours",
                Area::Hours,
                "settings_business_hours",
                "lng_business_subtitle_opening_hours",
                "lng_business_about_opening_hours",
            ),
            (
                "business-location",
                Area::Place,
                "settings_business_location",
                "lng_business_subtitle_location",
                "lng_business_about_location",
            ),
            (
                "business-links",
                Area::Links,
                "settings_business_links",
                "lng_business_subtitle_chat_links",
                "lng_business_about_chat_links",
            ),
            (
                "business-intro",
                Area::Intro,
                "settings_business_intro",
                "lng_business_subtitle_chat_intro",
                "lng_business_about_chat_intro",
            ),
            (
                "business-bots",
                Area::Bots,
                "settings_business_chatbots",
                "lng_business_subtitle_chatbots",
                "lng_business_about_chatbots",
            ),
        ];
        for (at, (id, area, sign, title, about)) in ROWS.into_iter().enumerate() {
            let (title, about) = (t(title), t(about));
            tell(&id.into(), &title.into());
            let color = draw::height_color(at as f32 / ROWS.len() as f32);
            let press = cx.listener(move |this, _: &ClickEvent, window, cx| match !area.needs_premium() || this.may_have_status() {
                true => this.turn_to(Page::Business(area), window, cx),
                false => this.premium_needed("business", about.into(), cx),
            });
            rows.push(feature_line(id.into(), sign, title, about, color).on_click(press).into_any_element());
        }
        if !on && self.premium_offered() {
            let button = premium_button("business-premium", t("lng_premium_summary_title").into())
                .on_click(cx.listener(|this, _, window, cx| this.turn_to(Page::Premium, window, cx)));
            // settingsPremiumButtonPadding
            rows.push(div().p(px(11.)).child(button).into_any_element());
        }
        // BuildSponsoredSection: the switch of ads stands here, for Premium
        // only. It comes with the ads, as `rows.extend(self.ad_switch(cx))`.
        rows
    }

    /// What stands under the page and does not scroll, and how high it is
    pub fn business_footer(&self, page: Page, cx: &mut Context<Self>) -> Option<(f32, AnyElement)> {
        let Page::Business(area) = page else { return None };
        if matches!(area, Area::Reply(_)) {
            return self.business_reply_foot(cx);
        }
        let draft = self.business.draft.as_ref().filter(|draft| draft.area == area)?;
        let busy = draft.sent.is_some();
        if !busy && !draft.is_changed() {
            return None;
        }
        let wrong = draft.error.as_ref().map(|error| {
            div()
                .h(px(WRONG))
                .px(px(22.))
                .pt(px(6.))
                .overflow_hidden()
                .text_color(c("boxTextFgError"))
                .line_height(px(18.))
                .line_clamp(2)
                .child(error.clone())
        });
        let high = SAVE + if wrong.is_some() { WRONG } else { 0. };
        let button = active_button("business-save", if busy { "" } else { t("lng_settings_save") })
            .when(busy, |el| el.child(anim::infinite_radial("business-busy", 20., 2., c("activeButtonFg"))))
            .on_click(cx.listener(|this, _, window, cx| this.business_save(window, cx)));
        let bar = div()
            .flex_none()
            .h(px(high))
            .border_t_1()
            .border_color(c("shadowFg"))
            .children(wrong)
            .child(div().px(px(11.)).py(px(7.)).child(crate::ui::key_stop(button, "activeButtonBgOver")));
        Some((high, bar.into_any_element()))
    }

    // The boxes

    /// The title of a box, what is in it, its main button and the colour of that
    pub fn business_box(&self, ask: &Ask, cx: &mut Context<Self>) -> (&'static str, Div, &'static str, &'static str) {
        let (save, usual) = (t("lng_settings_save"), "lightButtonFg");
        match ask {
            Ask::Leave(_) => (
                t("own_business_unsaved_title"),
                // What was sent before that goes on by itself.
                label(t(match self.business.draft.as_ref().is_some_and(|draft| draft.sent.is_some()) {
                    true => "own_business_unsaved_more",
                    false => "own_business_unsaved",
                })),
                t("own_business_leave"),
                "attentionButtonFg",
            ),
            Ask::LeaveBot(_) => (
                t("lng_chatbots_leave_without_added_title"),
                label(t("lng_chatbots_leave_without_added_text")),
                t("lng_box_leave"),
                "attentionButtonFg",
            ),
            Ask::Warned(words) => (t("lng_chatbots_warning_title"), label_rich(words), "", usual),
            Ask::Day { day, spans } => (hours::day_title(*day), self.business_day_box(spans, cx), save, usual),
            Ask::Time(time) => ("", self.business_time_box(time, cx), save, usual),
            Ask::Zone { scroll } => (t("lng_hours_time_zone_title"), self.business_zone_box(scroll, cx), "", usual),
            Ask::People(choosing) => (choosing.title(), self.business_people_box(choosing, cx), save, usual),
            Ask::Period => (t("lng_greeting_period_title"), self.business_period_box(cx), "", usual),
            Ask::Name { old, field, error } => (
                t(if old.is_some() { "lng_replies_edit_title" } else { "lng_replies_add_title" }),
                self.business_name_box(*old, field, error.as_deref()),
                save,
                usual,
            ),
            Ask::DeleteReply(_) => ("", label(t("lng_replies_delete_sure")), t("lng_box_delete"), "attentionButtonFg"),
            Ask::DeleteMessage(_) => {
                ("", label(t("lng_selected_delete_sure_this")), t("lng_box_delete"), "attentionButtonFg")
            }
            Ask::Link(writing) => (writing.title(), self.business_link_box(writing), save, usual),
            Ask::DeleteLink(_) => ("", label(t("lng_chat_link_delete_sure")), t("lng_box_delete"), "attentionButtonFg"),
            Ask::Stickers { list, .. } => (t("lng_chat_intro_choose_sticker"), self.business_sticker_box(list, cx), "", usual),
        }
    }

    /// The entries of a menu over the pages
    pub fn business_menu(&self, menu: &Menu, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        match menu {
            Menu::Message(id) => self.business_message_menu(*id, scale, cx),
            Menu::Reply => self.business_reply_menu(scale, cx),
            Menu::Link(link) => self.business_link_menu(link, scale, cx),
        }
    }

    /// The main button of the open box, or Enter
    pub fn business_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(ask) = self.business_ask() else { return };
        match ask {
            Ask::Leave(to) | Ask::LeaveBot(to) => {
                let to = *to;
                self.business_left(to, window, cx)
            }
            Ask::Day { .. } => self.business_day_chosen(window, cx),
            Ask::Time(_) => self.business_time_chosen(window, cx),
            Ask::Warned(_) => self.close_dialog(window, cx),
            Ask::Zone { .. } | Ask::Period | Ask::Stickers { .. } => {}
            Ask::People(_) => self.business_chosen(window, cx),
            Ask::Name { .. } => self.business_named(window, cx),
            Ask::DeleteReply(id) => {
                let id = *id;
                self.close_dialog(window, cx);
                self.business_reply_gone(id, window, cx)
            }
            Ask::Link(_) => self.business_link_save(window, cx),
            Ask::DeleteLink(link) => {
                let link = link.clone();
                self.close_dialog(window, cx);
                self.business_link_gone(link, cx)
            }
            Ask::DeleteMessage(id) => {
                let id = *id;
                self.close_dialog(window, cx);
                self.business_reply_delete_message(id, cx)
            }
        }
    }

    /// A wheel of the open box was turned.
    pub fn business_wheel(&mut self, which: usize, change: impl FnOnce(&mut crate::settings::window::Wheel)) {
        if let Some(Ask::Time(time)) = self.business_ask() {
            time.turn(which, change);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn draft(area: Area, form: Form) -> Draft {
        Draft { area, first: form.clone(), now: form, fields: Vec::new(), sent: None, error: None }
    }

    #[test]
    fn a_page_is_changed_when_others_would_see_it() {
        let mut page = draft(Area::Place, Form::Place(Place::default()));
        assert!(!page.is_changed());
        let Form::Place(place) = &mut page.now else { unreachable!() };
        // The map without an address: nothing to send, and it was chosen.
        place.mapped = true;
        assert!(page.is_changed());
        let mut page = draft(Area::Away, Form::Auto(Auto::away(None)));
        let Form::Auto(away) = &mut page.now else { unreachable!() };
        away.offline = true;
        // Nobody is answered anyway.
        assert!(!page.is_changed());
        let Form::Auto(away) = &mut page.now else { unreachable!() };
        away.on = true;
        assert!(page.is_changed());
        let mut page = draft(Area::Bots, Form::Bot(Bot::nobody()));
        let Form::Bot(bot) = &mut page.now else { unreachable!() };
        bot.typed = "@shop".into();
        assert!(!page.is_changed());
        let Form::Bot(bot) = &mut page.now else { unreachable!() };
        bot.user = Some(7);
        assert!(page.is_changed());
    }

    #[test]
    fn what_was_taken_away_elsewhere_is_not_given_back() {
        let of = |user, stars, reply| {
            let mut bot = Bot::nobody();
            (bot.user, bot.rights.can_transfer_stars, bot.rights.can_reply) = (Some(user), stars, reply);
            bot
        };
        let bot = |stars, reply| of(7, stars, reply);
        let rights = |page: &Draft| match &page.now {
            Form::Bot(bot) => (bot.user, bot.rights.can_transfer_stars, bot.rights.can_reply),
            _ => unreachable!(),
        };
        let mut page = draft(Area::Bots, Form::Bot(bot(true, false)));
        page.now = Form::Bot(bot(true, true));
        // The stars were taken away on another device while answers were allowed here.
        assert!(page.follow(Form::Bot(bot(false, false))) && page.is_changed());
        assert_eq!(rights(&page), (Some(7), false, true));
        // The request has come through although its answer was lost: nothing is new.
        assert!(!page.follow(Form::Bot(bot(false, true))) && !page.is_changed());
        // The bot itself is gone: what was chosen was about it, and not about the next one.
        page.now = Form::Bot(bot(true, true));
        assert!(page.follow(Form::Bot(Bot::nobody())) && !page.is_changed());
        assert_eq!(rights(&page).0, None);
        // A bot that is chosen here keeps what it is given here.
        page.now = Form::Bot(bot(false, true));
        assert!(page.follow(Form::Bot(of(8, true, false))) && page.is_changed());
        assert_eq!(rights(&page), (Some(7), false, true));
    }

    #[test]
    fn a_late_answer_is_for_its_own_draft() {
        let place = |address: &str| Form::Place(Place { address: address.into(), ..Place::default() });
        let page = Draft { now: place("one"), sent: Some((1, place("one"))), ..draft(Area::Place, place("")) };
        // It is on its way: nothing is lost with the page, and nobody is told that it is.
        assert!(page.is_changed() && !page.is_unsent());
        let more = Draft { now: place("two"), ..page.clone() };
        assert!(more.is_unsent());
        // The page was left, opened again and sent again.
        let mut state = State { draft: Some(Draft { sent: Some((2, place("two"))), ..more }), ..State::default() };
        assert!(state.answered(1).is_none());
        assert!(state.draft.as_ref().is_some_and(|draft| draft.sent.is_some()));
        assert!(state.answered(2).is_some_and(|draft| draft.sent.is_none()));
        assert!(state.answered(2).is_none());
    }

    #[test]
    fn a_page_waits_while_its_messages_are_open() {
        let page = draft(Area::Hello, Form::Auto(Auto::greeting(None)));
        assert!(page.covers(Area::Hello) && page.covers(Area::Reply(Kind::Hello)));
        assert!(!page.covers(Area::Reply(Kind::Away)) && !page.covers(Area::Home) && !page.covers(Area::Away));
    }
}
