//! Mini apps of bots: who may open one, what it is told at first, and the
//! window that it gets. What a page asks for later is in `events`.

use crate::{
    app::{accounts::Ask, hidden},
    bots::{
        asks::Goal,
        events::Asked,
        panel::{self, Panel, Tint, number},
        webview::{Job, Page, Permit, WebPage, is_safe},
    },
    kit::{boxes::Dialog, lang::t, theme::c},
    telegram::td,
    ui::Rustgram,
};
use futures::{FutureExt as _, StreamExt as _, channel::mpsc};
use gpui::{App, AsyncApp, Bounds, Context, Entity, Window, WindowHandle, px, size};
use serde_json::{Value, json};
use std::{collections::HashSet, path::PathBuf, rc::Rc, time::{Duration, Instant}};
use tdlib_rs::{enums, functions, types};

/// The page of the made-up bot
pub const DEMO: &str = "demo";
const DEMO_PAGE: &str = include_str!("../../assets/demo/miniapp.html");
/// The option of TDLib with the bots that the user trusts. TDLib keeps it with
/// the account, so every account has its own, and it goes with the log out.
const TRUSTED: &str = "x_trusted_bots";
/// The page looks at its size again: viewport_changed of attach_bot_webview.cpp
pub const VIEWPORT: &str = "window.Telegram?.WebView?.receiveEvent?.('viewport_changed', \
    { height: window.innerHeight, is_state_stable: true, is_expanded: true })";

/// Where a mini app was opened from.
#[derive(Clone, Debug)]
pub enum From {
    /// A button under a message, or the menu button of the bot
    Button { url: String },
    /// A button below the composer. It may send data to the bot with its text.
    Keyboard { url: String, text: String },
    /// The bot's profile or a link to its main app
    Main { start: String },
    /// The button under a game
    Game { message: i64 },
    /// A link to one of the bot's apps
    Link { name: String, start: String },
    /// The menu of the paper clip, or a link to what the bot has there
    Attach { url: String },
    /// The main menu
    Side,
    /// The button over the answers of an inline bot
    Switch { url: String },
}

#[derive(Clone, Debug)]
pub struct Launch {
    pub chat: i64,
    pub bot: i64,
    pub from: From,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    App,
    /// Where the payment provider asks for the card
    Card,
    /// Where the bank wants to make sure
    Check,
}

/// An open window with a page.
pub struct Web {
    /// Another one for every window: answers that come late are for this one.
    pub(super) serial: u64,
    pub(super) window: WindowHandle<Panel>,
    pub(super) panel: Entity<Panel>,
    /// The page goes when this is dropped, and the window after it.
    page: Rc<WebPage>,
    pub(super) launch: Option<Launch>,
    /// What TDLib calls the open app, or zero
    id: i64,
    /// Whether to ask before closing
    pub(super) confirm: bool,
    /// When the user has touched the page or what is around it, and whether
    /// that has opened a link already
    touch: Option<(Instant, bool)>,
    /// The question over the page, and its number
    pub(super) asked: Option<(u64, Asked)>,
    /// What the page wants of the computer, one after the other
    pub(super) permits: Vec<(Permit, u32)>,
    pub(super) full: bool,
    /// The page has settings of its own: an entry in the menu
    pub(super) settings: bool,
    /// The bot is in a menu of the user, who has put it there.
    pub(super) in_menu: Option<Place>,
    /// Whether the page has sent a preview of a story, or is getting it
    pub(super) busy: bool,
}

/// Where the user has put a bot
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    pub side: bool,
    pub attach: bool,
}

/// What a mini app waits for while a box is open.
pub enum Pending {
    /// The name of an invoice, and how its box ends when it is closed now
    Invoice(String, &'static str),
    /// A message of the bot, for a chat that the user chooses
    Message,
}

/// What an app needs to be allowed before it opens
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gate {
    /// The user has to say yes even to a bot that is trusted.
    pub always: bool,
    /// The bot wants to write to the user, and what the user has ticked.
    pub write: Option<bool>,
    /// The bot is not in the menu yet that it is opened from.
    pub menu: Option<Join>,
    /// Whether the user has ticked the terms of `Join::Warned`, or has
    /// pressed the button without that
    pub agreed: bool,
    pub missed: bool,
}

/// How a bot asks for its place in a menu
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Join {
    Attach,
    Side,
    /// Telegram wants its own words there about apps that are not from it.
    /// The bot may be in the menu already.
    Warned { added: bool },
}

pub fn theme() -> types::ThemeParameters {
    let color = |name| number(c(name)) as i32;
    types::ThemeParameters {
        background_color: color("windowBg"),
        secondary_background_color: color("boxDividerBg"),
        header_background_color: color("windowBg"),
        bottom_bar_background_color: color("windowBg"),
        section_background_color: color("windowBg"),
        section_separator_color: color("shadowFg"),
        text_color: color("windowFg"),
        accent_text_color: color("windowActiveTextFg"),
        section_header_text_color: color("windowActiveTextFg"),
        subtitle_text_color: color("windowSubTextFg"),
        destructive_text_color: color("attentionButtonFg"),
        hint_color: color("windowSubTextFg"),
        link_color: color("windowActiveTextFg"),
        button_color: color("windowBgActive"),
        button_text_color: color("windowFgActive"),
    }
}

/// The same colours as a page expects them.
pub(super) fn theme_json() -> Value {
    let color = |value: i32| format!("#{value:06x}");
    let t = theme();
    json!({ "theme_params": {
        "bg_color": color(t.background_color),
        "secondary_bg_color": color(t.secondary_background_color),
        "header_bg_color": color(t.header_background_color),
        "bottom_bar_bg_color": color(t.bottom_bar_background_color),
        "section_bg_color": color(t.section_background_color),
        "section_separator_color": color(t.section_separator_color),
        "text_color": color(t.text_color),
        "accent_text_color": color(t.accent_text_color),
        "section_header_text_color": color(t.section_header_text_color),
        "subtitle_text_color": color(t.subtitle_text_color),
        "destructive_text_color": color(t.destructive_text_color),
        "hint_color": color(t.hint_color),
        "link_color": color(t.link_color),
        "button_color": color(t.button_color),
        "button_text_color": color(t.button_text_color),
    }})
}

fn parameters() -> types::WebAppOpenParameters {
    types::WebAppOpenParameters {
        theme: Some(theme()),
        application_name: "rustgram".into(),
        mode: Some(enums::WebAppOpenMode::FullSize),
    }
}

/// The address of the game in a message
async fn game(chat: i64, message: i64, client: i32) -> Result<String, types::Error> {
    let refuse = |text: &str| Err(types::Error { code: 400, message: text.into() });
    let enums::Message::Message(found) = functions::get_message(chat, message, client).await?;
    let enums::MessageContent::MessageGame(content) = found.content else {
        return refuse(t("own_the_message_has_no"));
    };
    let name = types::CallbackQueryPayloadGame { game_short_name: content.game.short_name };
    let payload = enums::CallbackQueryPayload::Game(name);
    let enums::CallbackQueryAnswer::CallbackQueryAnswer(answer) =
        functions::get_callback_query_answer(chat, message, payload, client).await?;
    match crate::messages::interact::web_address(&answer.url) {
        Some(url) => Ok(url),
        None => refuse(t("own_the_bot_did_not_send")),
    }
}

/// The address of an app, its number at Telegram, and whether it fills the screen
async fn address(launch: &Launch, write: bool, client: i32) -> Result<(String, i64, bool), types::Error> {
    let Launch { chat, bot, from } = launch.clone();
    let plain = |enums::HttpUrl::HttpUrl(url)| (url.url, 0, false);
    Ok(match from {
        From::Button { url } | From::Attach { url } => {
            let enums::WebAppInfo::WebAppInfo(info) =
                functions::open_web_app(chat, bot, url, None, None, parameters(), client).await?;
            (info.url, info.launch_id, false)
        }
        From::Keyboard { url, .. } | From::Switch { url } => {
            plain(functions::get_web_app_url(bot, url, parameters(), client).await?)
        }
        From::Side => plain(functions::get_web_app_url(bot, String::new(), parameters(), client).await?),
        From::Game { message } => (game(chat, message, client).await?, 0, false),
        From::Main { start } => {
            let enums::MainWebApp::MainWebApp(app) =
                functions::get_main_web_app(chat, bot, start, parameters(), client).await?;
            (app.url, 0, app.mode == enums::WebAppOpenMode::FullScreen)
        }
        From::Link { name, start } => {
            plain(functions::get_web_app_link_url(chat, bot, name, start, write, parameters(), client).await?)
        }
    })
}

/// The trusted bots as they are kept: their numbers with commas between them
fn read_trusted(text: &str) -> HashSet<i64> {
    text.split(',').filter_map(|id| id.parse().ok()).filter(|id| *id > 0).collect()
}

/// Where pages keep their own data.
pub(super) fn data_folder(demo: bool, account: u32) -> PathBuf {
    match account {
        _ if demo => std::env::temp_dir().join("rustgram-web-demo"),
        1 => td::root().join("web-data"),
        // The accounts must not meet in the pages.
        other => td::root().join(format!("web-data-{other}")),
    }
}

impl Web {
    pub(super) fn answer(&self, name: &str, data: &Value) {
        // JSON is also JavaScript.
        self.page.tell(Job::Run(format!("window.Telegram?.WebView?.receiveEvent?.({}, {data})", json!(name))));
    }

    pub(super) fn tell(&self, job: Job) {
        self.page.tell(job);
    }

    pub(super) fn touched(&mut self) {
        self.touch = Some((Instant::now(), false));
    }

    /// Whether the user has done something with the page lately
    pub(super) fn fresh(&self, within: Duration) -> bool {
        self.touch.is_some_and(|(at, _)| at.elapsed() < within)
    }

    /// The same for a link, and only one link opens by one touch.
    pub(super) fn may_link(&mut self) -> bool {
        // kProcessClickTimeout
        let may = self.fresh(Duration::from_secs(3)) && self.touch.is_some_and(|(_, used)| !used);
        if let (true, Some((_, used))) = (may, &mut self.touch) {
            *used = true;
        }
        may
    }
}

impl Rustgram {
    pub(super) fn client_id(&self) -> Option<i32> {
        self.td.as_ref().map(|td| td.client)
    }

    /// Opens a mini app. The first time the user is asked, because the bot
    /// learns who opens it.
    pub fn launch(&mut self, launch: Launch, window: &mut Window, cx: &mut Context<Self>) {
        self.launch_from(launch, false, window, cx)
    }

    /// `hidden` is for a link with other words over it. They may promise
    /// something else, so the user is asked about it every time.
    pub fn launch_from(&mut self, mut launch: Launch, hidden: bool, window: &mut Window, cx: &mut Context<Self>) {
        if crate::app::lock::on() {
            return;
        }
        match &launch.from {
            // Anybody may pass a game on, so it is asked about every time.
            From::Game { .. } => return self.ask(Dialog::App(launch), window, cx),
            From::Button { url } if url.is_empty() => launch.from = From::Attach { url: String::new() },
            _ => {}
        }
        let Some(client) = self.client_id() else {
            let mut gate = Gate { always: hidden, ..Gate::default() };
            match launch.from {
                From::Link { .. } => gate.write = Some(true),
                From::Attach { .. } if !self.trusted_bots.contains(&launch.bot) => gate.menu = Some(Join::Attach),
                From::Side if !self.trusted_bots.contains(&launch.bot) => {
                    gate.menu = Some(Join::Warned { added: false })
                }
                _ => {}
            }
            return self.ask_launch(launch, gate, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            if !this.update(cx, |this, _| this.bots.known).unwrap_or(true) {
                let kept = functions::get_option(TRUSTED.into(), client).await;
                let _ = this.update(cx, |this, _| {
                    // What could not be read must not be written over.
                    this.bots.known = kept.is_ok();
                    if let Ok(enums::OptionValue::String(kept)) = kept {
                        this.trusted_bots.extend(read_trusted(&kept.value));
                    }
                });
            }
            let mut gate = Gate { always: hidden, ..Gate::default() };
            let trouble = match &launch.from {
                // It must be known before a link to it can be made.
                From::Link { name, .. } => match functions::search_web_app(launch.bot, name.clone(), client).await {
                    Ok(enums::FoundWebApp::FoundWebApp(app)) => {
                        gate.always |= !app.skip_confirmation;
                        gate.write = app.request_write_access.then_some(true);
                        None
                    }
                    Err(_) => Some("lng_username_app_not_found"),
                },
                From::Attach { .. } | From::Side => {
                    match functions::get_attachment_menu_bot(launch.bot, client).await {
                        Ok(enums::AttachmentMenuBot::AttachmentMenuBot(bot)) => {
                            let side = matches!(launch.from, From::Side);
                            gate.menu = join(&bot, side);
                            gate.write = bot.request_write_access.then_some(true).filter(|_| gate.menu.is_some());
                            let there = if side { bot.show_in_side_menu } else { bot.show_in_attachment_menu };
                            (!there).then_some("lng_bot_menu_not_supported")
                        }
                        Err(_) => Some("lng_bot_menu_not_supported"),
                    }
                }
                _ => None,
            };
            let _ = this.update_in(cx, |this, window, cx| match trouble {
                Some(words) => this.notify_user(t(words).into(), cx),
                None => this.ask_launch(launch, gate, window, cx),
            });
        })
        .detach();
    }

    /// confirmOpen, confirmAppOpen and confirmAddToMenu
    fn ask_launch(&mut self, launch: Launch, gate: Gate, window: &mut Window, cx: &mut Context<Self>) {
        // It may have been locked while Telegram was asked.
        if crate::app::lock::on() {
            return;
        }
        let known = matches!(launch.from, From::Attach { .. } | From::Side)
            || self.trusted_bots.contains(&launch.bot)
            || self.badges.get(&launch.bot).is_some_and(|badge| badge.verified);
        if known && !gate.always && gate.menu.is_none() {
            return self.run_app(launch, false, window, cx);
        }
        self.ask_goal(Goal::Launch(launch, gate), window, cx);
    }

    /// The user has agreed.
    pub fn launch_agreed(&mut self, launch: Launch, gate: Gate, window: &mut Window, cx: &mut Context<Self>) {
        // The terms allow the bot to write.
        let write = gate.write == Some(true) || matches!(gate.menu, Some(Join::Warned { .. }));
        self.trust(launch.bot, cx);
        let join = match gate.menu {
            None => return self.run_app(launch, write, window, cx),
            Some(Join::Warned { added: true }) => return self.run_app(launch, false, window, cx),
            Some(join) => join,
        };
        let done = if join == Join::Attach { "lng_bot_add_to_menu_done" } else { "lng_bot_add_to_side_menu_done" };
        let Some(client) = self.client_id() else {
            self.notify_user(t(done).into(), cx);
            return self.run_app(launch, write, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let added = functions::toggle_bot_is_added_to_attachment_menu(launch.bot, true, write, client).await;
            let _ = this.update_in(cx, |this, window, cx| match added {
                Ok(_) => {
                    this.notify_user(t(done).into(), cx);
                    this.run_app(launch, write, window, cx);
                }
                Err(error) => this.notify_user(app_trouble(&error.message), cx),
            });
        })
        .detach();
    }

    fn trust(&mut self, bot: i64, cx: &mut Context<Self>) {
        if !self.trusted_bots.insert(bot) {
            return;
        }
        // Each window writes down all that it knows.
        let (number, others) = (self.number, self.room_others(cx));
        cx.defer(move |cx| {
            for view in others {
                view.update(cx, |other, _| {
                    if other.number == number {
                        other.trusted_bots.insert(bot);
                    }
                });
            }
        });
        if let Some(client) = self.client_id().filter(|_| self.bots.known) {
            let all: Vec<String> = self.trusted_bots.iter().map(i64::to_string).collect();
            let value = enums::OptionValue::String(types::OptionValueString { value: all.join(",") });
            self.request(cx, functions::set_option(TRUSTED.into(), Some(value), client));
        }
    }

    /// Opens what the user has agreed to in the box about a game.
    pub fn start_app(&mut self, launch: Launch, window: &mut Window, cx: &mut Context<Self>) {
        self.run_app(launch, false, window, cx);
    }

    fn run_app(&mut self, launch: Launch, write: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_web(Kind::App, cx);
        let title = self.chat_name(launch.bot);
        let Some(client) = self.client_id() else {
            self.show_page(Kind::App, title, Page::Html(DEMO_PAGE), Some(launch), 0, window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let found = address(&launch, write, client).await;
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok((url, id, full)) => {
                    let page = Page::Url(url);
                    this.bots.full = full;
                    this.show_page(Kind::App, title, page, Some(launch), id, window, cx);
                }
                Err(error) => this.notify_user(app_trouble(&error.message), cx),
            });
        })
        .detach();
    }

    pub(super) fn slot(&mut self, kind: Kind) -> &mut Option<Web> {
        if kind == Kind::App { &mut self.web_app } else { &mut self.web_card }
    }

    pub fn show_page(
        &mut self,
        kind: Kind,
        title: String,
        page: Page,
        launch: Option<Launch>,
        id: i64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let full = std::mem::take(&mut self.bots.full) && kind == Kind::App;
        // The passcode has closed the pages, and one that was on its way stays away.
        if crate::app::lock::on() || matches!(&page, Page::Url(url) if !is_safe(url)) {
            if let (true, Some(client)) = (id != 0, self.client_id()) {
                self.request(cx, functions::close_web_app(id, client));
            }
            if !crate::app::lock::on() {
                self.stars.verify = None;
                self.notify_user(t("own_page_failed").into(), cx);
            }
            return;
        }
        self.bots.serial += 1;
        let serial = self.bots.serial;
        // Another bank may ask before this page is closed.
        let bank = matches!(kind, Kind::Check).then(|| self.stars.verify.clone()).flatten();
        let folder = data_folder(self.td.is_none(), self.number);
        let back = number(c("windowBg"));
        let bot = launch.as_ref().map(|launch| launch.bot);
        let name = bot.and_then(|bot| match &self.td {
            Some(td) => td.usernames.get(&bot).cloned(),
            None => Some("weather_bot".into()),
        });
        let foot = name.map(|name| format!("@{name}")).unwrap_or_default();
        let in_menu = bot.and_then(|bot| self.menu_place(bot, launch.as_ref().map(|launch| &launch.from)));
        // botWebViewPanelSize
        let room = if kind == Kind::App { size(px(384.), px(694.)) } else { size(px(520.), px(720.)) };
        let near: Bounds<_> = window.bounds();
        cx.spawn_in(window, async move |this, cx| {
            let (sender, mut events) = mpsc::unbounded();
            // Outside of GPUI's work, see `webview`.
            let opened = async {
                let (window, panel, handle) = panel::open(title, foot, (near, room), sender.clone(), cx).await?;
                match WebPage::open(handle, back, page, &folder, sender) {
                    Ok((page, end)) => Ok((window, panel, Rc::new(page), end)),
                    Err(error) => {
                        AsyncApp::update(cx, |cx| panel::close(window, cx));
                        Err(error)
                    }
                }
            };
            let (panel_window, panel, page, end) = match opened.await {
                Ok(opened) => opened,
                Err(error) => {
                    eprintln!("web: {error:#}");
                    let _ = this.update(cx, |this, cx| {
                        this.stars.verify = None;
                        this.notify_user(t("own_page_failed").into(), cx);
                        if let (true, Some(client)) = (id != 0, this.client_id()) {
                            this.request(cx, functions::close_web_app(id, client));
                        }
                    });
                    return;
                }
            };
            let weak = Rc::downgrade(&page);
            let web = Web {
                serial,
                window: panel_window,
                panel: panel.clone(),
                page,
                launch,
                id,
                confirm: false,
                touch: None,
                asked: None,
                permits: Vec::new(),
                full: false,
                settings: false,
                in_menu,
                busy: false,
            };
            let _ = this.update(cx, |this, cx| {
                panel.update(cx, |panel, cx| panel.set_page(weak, cx));
                // One that was opened meanwhile goes.
                this.close_web(kind, cx);
                *this.slot(kind) = Some(web);
                this.app_menu(cx);
                if full {
                    this.app_full(true, cx);
                }
                // It takes a while to open, and the passcode may have come.
                if crate::app::lock::on() {
                    this.close_web(kind, cx);
                }
            });
            // The page is gone when nobody holds it any more, whoever that was.
            let mut end = end.fuse();
            loop {
                futures::select_biased! {
                    _ = end => break,
                    event = events.next() => {
                        let Some(event) = event else { break };
                        let _ = this.update_in(cx, |this, window, cx| {
                            // What a window that is closed has still said
                            if this.slot(kind).as_ref().is_some_and(|web| web.serial == serial) {
                                this.on_web(kind, event, window, cx);
                            }
                        });
                    }
                }
            }
            // The window that it was opened from may be gone already.
            AsyncApp::update(cx, |cx| panel::close(panel_window, cx));
            if kind == Kind::Check && !crate::app::lock::on() {
                let _ = this.update(cx, |this, cx| {
                    this.stars.verify.take_if(|url| bank.as_ref() == Some(url));
                    this.boosters_verified(cx);
                });
            }
        })
        .detach();
    }

    /// The user leaves the account. What its pages have kept is not for
    /// whoever signs in here next.
    pub fn forget_web(&mut self, cx: &mut Context<Self>) {
        self.close_all_web(cx);
        self.trusted_bots.clear();
        self.stars.verify = None;
        self.drop_web_data();
    }

    /// Once more when nobody is signed in: the program could have been closed
    /// before the files were gone.
    pub fn drop_web_data(&self) {
        if self.td.is_none() {
            return;
        }
        let folder = data_folder(false, self.number);
        // ponytail: the browser lets go of its files a while after its window;
        // a program that is closed in these seconds leaves them there.
        std::thread::spawn(move || {
            for _ in 0..20 {
                match std::fs::remove_dir_all(&folder) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                        std::thread::sleep(Duration::from_millis(500))
                    }
                    _ => return,
                }
            }
        });
    }

    /// The account goes, and no page of it stays.
    pub fn close_all_web(&mut self, cx: &mut Context<Self>) {
        for kind in [Kind::App, Kind::Card, Kind::Check] {
            self.close_web(kind, cx);
        }
    }

    pub fn close_web(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let Some(web) = self.slot(kind).take() else { return };
        if let (true, Some(client)) = (web.id != 0, self.client_id()) {
            cx.spawn(async move |_, _| {
                let _ = functions::close_web_app(web.id, client).await;
            })
            .detach();
        }
        if kind == Kind::App {
            self.web_pending = None;
        }
    }

    /// The bot has sent a message on behalf of the user, so the app is done.
    pub fn on_app_message_sent(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.web_app.as_ref().is_some_and(|web| web.id == id) {
            self.close_web(Kind::App, cx);
        }
    }

    pub fn answer_app(&self, name: &str, data: Value) {
        if let Some(web) = &self.web_app {
            web.answer(name, &data);
        }
    }

    /// An answer that took its time, for the window that has asked
    pub(super) fn answer_late(&self, serial: u64, name: &str, data: Value) {
        if let Some(web) = self.web_app.as_ref().filter(|web| web.serial == serial) {
            web.answer(name, &data);
        }
    }

    /// The box that a mini app has asked for was closed.
    pub fn cancel_pending(&mut self) {
        match self.web_pending.take() {
            Some(Pending::Message) => {
                self.answer_app("prepared_message_failed", json!({ "error": "USER_DECLINED" }))
            }
            Some(Pending::Invoice(slug, status)) => {
                self.answer_app("invoice_closed", json!({ "slug": slug, "status": status }))
            }
            None => {}
        }
    }

    /// Brings the window to the front that the page was opened from, because a
    /// box has opened there. The main one shows the account of the page then.
    pub(super) fn come_forward(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.windows.kind.is_none() {
            cx.emit(Ask::Show(self.number));
        }
        crate::app::keys::Keys::guard_enter(cx);
        if !hidden::on() {
            window.activate_window();
        }
    }

    /// Which menus of the user a bot is in
    fn menu_place(&self, bot: i64, from: Option<&From>) -> Option<Place> {
        if self.td.is_none() {
            let side = matches!(from, Some(From::Side));
            return (side || matches!(from, Some(From::Attach { .. }))).then_some(Place { side, attach: !side });
        }
        let known = self.attaching.bots.iter().find(|known| known.bot_user_id == bot && known.is_added)?;
        Some(Place { side: known.show_in_side_menu, attach: known.show_in_attachment_menu })
    }

    /// The button that a bot has instead of the list of its commands.
    pub fn open_bot_app(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat(chat) else { return };
        let Some((_, url)) = chat.app.clone() else { return };
        if crate::messages::interact::is_telegram(&url) {
            self.open_telegram_link(url, false, window, cx);
        } else {
            let launch = Launch { chat: chat.id, bot: chat.peer, from: From::Button { url } };
            self.launch(launch, window, cx);
        }
    }

    /// A link to an app of a bot. Without a name it is the main one. The
    /// words of a hidden link may promise something else.
    pub fn open_app_link(
        &mut self,
        bot: String,
        name: Option<String>,
        start: String,
        hidden: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let from = match name {
            Some(name) => From::Link { name, start },
            None => From::Main { start },
        };
        self.open_bot_link(bot, from, hidden, window, cx);
    }

    /// Finds the bot of a link and opens its app.
    pub fn open_bot_link(
        &mut self,
        bot: String,
        from: From,
        hidden: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client_id() else {
            let known = self.people.iter().find(|(_, person)| person.username == bot).map(|(id, _)| *id);
            let bot = known.or(self.selected).unwrap_or_default();
            return self.launch_from(Launch { chat: bot, bot, from }, hidden, window, cx);
        };
        cx.spawn_in(window, async move |this, cx| {
            let Some(user) = named_user(bot, client).await else {
                let _ = this.update(cx, |this, cx| this.notify_user(t("own_bot_not_found").into(), cx));
                return;
            };
            let launch = Launch { chat: user, bot: user, from };
            let _ = this.update_in(cx, |this, window, cx| this.launch_from(launch, hidden, window, cx));
        })
        .detach();
    }
}

/// Whose name it is, unless it is a group or a channel
pub(super) async fn named_user(name: String, client: i32) -> Option<i64> {
    match functions::search_public_chat(name, client).await {
        Ok(enums::Chat::Chat(types::Chat { r#type: enums::ChatType::Private(person), .. })) => Some(person.user_id),
        _ => None,
    }
}

/// Whether the user has to be asked about the place of a bot in a menu
fn join(bot: &types::AttachmentMenuBot, side: bool) -> Option<Join> {
    match (bot.is_added, side) {
        (added, true) if bot.show_disclaimer_in_side_menu => Some(Join::Warned { added }),
        (true, _) => None,
        (false, true) => Some(Join::Side),
        (false, false) => Some(Join::Attach),
    }
}

fn app_trouble(message: &str) -> String {
    match message {
        "BOT_INVALID" => t("lng_bot_menu_not_supported").into(),
        "BOT_APP_INVALID" | "BOT_APP_SHORTNAME_INVALID" => t("lng_username_app_not_found").into(),
        other => crate::kit::lang::tf("own_app_failed", &[("reason", other)]),
    }
}

/// The colour that a page has chosen for a part of its window
pub(super) fn tint(value: &Value) -> Option<Tint> {
    match value["color_key"].as_str() {
        Some("secondary_bg_color") => return Some(Tint::Named("boxDividerBg")),
        Some("bottom_bar_bg_color" | "bg_color") => return Some(Tint::Named("windowBg")),
        _ => {}
    }
    color_of(&value["color"]).map(Tint::Rgb)
}

/// "#c6613f" as a number
pub(super) fn color_of(value: &Value) -> Option<u32> {
    let digits = value.as_str()?.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    let right = digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    u32::from_str_radix(digits, 16).ok().filter(|_| right)
}

/// Asks a page's window for something, if there is one.
pub(super) fn on_panel(
    web: &Option<Web>,
    cx: &mut App,
    change: impl FnOnce(&mut Panel, &mut Context<Panel>),
) {
    if let Some(web) = web {
        web.panel.update(cx, change);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_real_colours_are_taken() {
        assert_eq!(color_of(&json!("#c6613f")), Some(0xC6613F));
        for bad in [json!("red"), Value::Null, json!("#+12345"), json!("#12345"), json!("#ййй"), json!(7)] {
            assert!(color_of(&bad).is_none(), "{bad}");
        }
        let named = json!({ "color_key": "secondary_bg_color", "color": "#000000" });
        assert_eq!(tint(&named), Some(Tint::Named("boxDividerBg")));
        assert_eq!(tint(&json!({ "color": "#000001" })), Some(Tint::Rgb(1)));
        assert_eq!(tint(&json!({ "color_key": "historyTextInFg" })), None);
        let color = theme_json()["theme_params"]["button_color"].as_str().unwrap().to_string();
        assert!(color.len() == 7 && color.starts_with('#'), "{color}");
    }

    #[test]
    fn trusted_bots_are_read_back() {
        assert_eq!(read_trusted("5,7"), HashSet::from([5, 7]));
        assert_eq!(read_trusted("5,,x,-3, 8,7"), HashSet::from([5, 7]));
        assert!(read_trusted("").is_empty());
    }

    #[test]
    fn a_bot_asks_for_its_place_once() {
        let mut bot = types::AttachmentMenuBot::default();
        assert_eq!(join(&bot, false), Some(Join::Attach));
        assert_eq!(join(&bot, true), Some(Join::Side));
        bot.is_added = true;
        assert_eq!((join(&bot, false), join(&bot, true)), (None, None));
        // Telegram wants its words to be read even about a bot that is there.
        bot.show_disclaimer_in_side_menu = true;
        assert_eq!((join(&bot, false), join(&bot, true)), (None, Some(Join::Warned { added: true })));
    }
}
