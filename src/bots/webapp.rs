//! Mini apps of bots: opening them, and answering what they ask for.

use crate::kit::lang::{say, t};
use crate::{
    kit::boxes::Dialog,
    app::hidden,
    messages::rich::Link,
    telegram::td,
    kit::theme::c,
    ui::Rustgram,
    bots::webview::{Event, Page, WebWindow},
};
use futures::StreamExt as _;
use gpui::{AsyncWindowContext, Context, Rgba, WeakEntity, Window};
use serde_json::{Value, json};
use std::path::PathBuf;
use tdlib_rs::{enums, functions, types};

/// The page of the made-up bot
pub const DEMO: &str = "demo";
const DEMO_PAGE: &str = include_str!("../../assets/demo/miniapp.html");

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
    window: WebWindow,
    launch: Option<Launch>,
    /// What TDLib calls the open app, or zero
    id: i64,
    /// Whether to ask before closing
    confirm: bool,
}

/// What a mini app waits for while a box is open.
pub enum Pending {
    Phone,
    Invoice(String),
}

fn rgb(name: &str) -> u32 {
    let color: Rgba = c(name).into();
    let part = |value: f32| (value * 255.).round() as u32;
    part(color.r) << 16 | part(color.g) << 8 | part(color.b)
}

pub fn theme() -> types::ThemeParameters {
    let color = |name| rgb(name) as i32;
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
fn theme_json() -> Value {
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

/// "#c6613f" as a number
fn color_of(value: &Value) -> Option<u32> {
    let digits = value.as_str()?.strip_prefix('#').filter(|digits| digits.len() == 6)?;
    u32::from_str_radix(digits, 16).ok()
}

/// What a page has sent: the name of the event and its data.
fn parse(message: &str) -> Option<(String, Value)> {
    let (name, data): (String, String) = serde_json::from_str(message).ok()?;
    Some((name, serde_json::from_str(&data).unwrap_or(Value::Null)))
}

/// Answers to requests that this program cannot fulfil.
fn refusal(name: &str, data: &Value) -> Option<(&'static str, Value)> {
    let id = &data["req_id"];
    let unsupported = json!({ "error": "UNSUPPORTED" });
    let named = json!({ "req_id": id, "error": "UNSUPPORTED" });
    Some(match name {
        // A page must not read what the user has copied elsewhere.
        "web_app_read_text_from_clipboard" => ("clipboard_text_received", json!({ "req_id": id })),
        "web_app_request_write_access" => {
            ("write_access_requested", json!({ "status": "cancelled" }))
        }
        "web_app_request_fullscreen" => ("fullscreen_failed", unsupported),
        "web_app_biometry_get_info" => ("biometry_info_received", json!({ "available": false })),
        "web_app_check_location" => ("location_checked", json!({ "available": false })),
        "web_app_request_location" => ("location_requested", json!({ "available": false })),
        "web_app_start_accelerometer" => ("accelerometer_failed", unsupported),
        "web_app_start_gyroscope" => ("gyroscope_failed", unsupported),
        "web_app_start_device_orientation" => ("device_orientation_failed", unsupported),
        "web_app_set_emoji_status" => ("emoji_status_failed", unsupported),
        "web_app_request_emoji_status_access" => {
            ("emoji_status_access_requested", json!({ "status": "cancelled" }))
        }
        "web_app_send_prepared_message" => ("prepared_message_failed", unsupported),
        "web_app_request_file_download" => {
            ("file_download_requested", json!({ "status": "cancelled" }))
        }
        "web_app_add_to_home_screen" => ("home_screen_failed", unsupported),
        "web_app_check_home_screen" => {
            ("home_screen_checked", json!({ "status": "unsupported" }))
        }
        "web_app_open_scan_qr_popup" => ("scan_qr_popup_closed", Value::Null),
        "web_app_request_safe_area" => {
            ("safe_area_changed", json!({ "top": 0, "bottom": 0, "left": 0, "right": 0 }))
        }
        "web_app_request_content_safe_area" => {
            ("content_safe_area_changed", json!({ "top": 0, "bottom": 0, "left": 0, "right": 0 }))
        }
        name if name.starts_with("web_app_device_storage") => ("device_storage_failed", named),
        name if name.starts_with("web_app_secure_storage") => ("secure_storage_failed", named),
        _ => return None,
    })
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

impl Web {
    fn answer(&self, name: &str, data: &Value) {
        // JSON is also JavaScript.
        self.window.run(format!("window.Telegram?.WebView?.receiveEvent?.({}, {data})", json!(name)));
    }
}

/// Where pages keep their own data.
fn data_folder(demo: bool, account: u32) -> PathBuf {
    match account {
        _ if demo => std::env::temp_dir().join("rustgram-web-demo"),
        1 => td::root().join("web-data"),
        // The accounts must not meet in the pages.
        other => td::root().join(format!("web-data-{other}")),
    }
}

impl Rustgram {
    fn client_id(&self) -> Option<i32> {
        self.td.as_ref().map(|td| td.client)
    }

    /// Opens a mini app. The first time the user is asked, because the bot
    /// learns who opens it.
    pub fn launch(&mut self, launch: Launch, window: &mut Window, cx: &mut Context<Self>) {
        // A game may be passed on by anybody, so it is asked about every time.
        let game = matches!(launch.from, From::Game { .. });
        if self.trusted_bots.contains(&launch.bot) && !game {
            self.start_app(launch, window, cx);
        } else {
            self.ask(Dialog::App(launch), window, cx);
        }
    }

    pub fn start_app(&mut self, launch: Launch, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(launch.from, From::Game { .. }) {
            self.trusted_bots.insert(launch.bot);
        }
        self.close_web(Kind::App, cx);
        let title = self.chat_name(launch.bot);
        let Some(client) = self.client_id() else {
            self.show_page(Kind::App, title, Page::Html(DEMO_PAGE), Some(launch), 0, window, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let Launch { chat, bot, from } = launch.clone();
            let address = |found: Result<enums::HttpUrl, _>| {
                found.map(|enums::HttpUrl::HttpUrl(url)| (url.url, 0))
            };
            let found = match from {
                From::Button { url } => {
                    functions::open_web_app(chat, bot, url, None, None, parameters(), client)
                        .await
                        .map(|enums::WebAppInfo::WebAppInfo(info)| (info.url, info.launch_id))
                }
                From::Keyboard { url, .. } => {
                    address(functions::get_web_app_url(bot, url, parameters(), client).await)
                }
                From::Game { message } => game(chat, message, client).await.map(|url| (url, 0)),
                From::Main { start } => {
                    functions::get_main_web_app(chat, bot, start, parameters(), client)
                        .await
                        .map(|enums::MainWebApp::MainWebApp(app)| (app.url, 0))
                }
                From::Link { name, start } => {
                    // It must be known before a link to it can be made.
                    match functions::search_web_app(bot, name.clone(), client).await {
                        Ok(_) => address(
                            functions::get_web_app_link_url(
                                chat,
                                bot,
                                name,
                                start,
                                false,
                                parameters(),
                                client,
                            )
                            .await,
                        ),
                        Err(error) => Err(error),
                    }
                }
            };
            let _ = this.update_in(cx, |this, window, cx| match found {
                Ok((url, id)) => {
                    let page = Page::Url(url);
                    this.show_page(Kind::App, title, page, Some(launch), id, window, cx);
                }
                Err(error) => this
                    .notify_user(say("own_the_mini_app_did", &[("message", &error.message)]), cx),
            });
        })
        .detach();
    }

    fn slot(&mut self, kind: Kind) -> &mut Option<Web> {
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
        // The passcode has closed the pages, and one that was on its way stays away.
        if crate::app::lock::on() {
            if let (true, Some(client)) = (id != 0, self.client_id()) {
                self.request(cx, functions::close_web_app(id, client));
            }
            return;
        }
        let near = hidden::handle(window);
        let folder = data_folder(self.td.is_none(), self.number);
        let colors = (rgb("windowBg"), rgb("windowFg"));
        cx.spawn_in(window, async move |this, cx| {
            let (sender, mut events) = futures::channel::mpsc::unbounded();
            let size = if kind == Kind::App { (420, 720) } else { (520, 720) };
            // Outside of GPUI's work, see `webview`.
            let opened = WebWindow::open(near, &title, size, colors, page, &folder, sender);
            let opened = match opened {
                Ok(opened) => opened,
                Err(error) => {
                    eprintln!("web: {error:#}");
                    let _ = this.update(cx, |this, cx| {
                        this.notify_user(t("own_the_page_did_not").into(), cx)
                    });
                    return;
                }
            };
            let web = Web { window: opened, launch, id, confirm: false };
            let kept = this.update(cx, |this, cx| {
                *this.slot(kind) = Some(web);
                // It takes a while to open, and the passcode may have come.
                if crate::app::lock::on() {
                    this.close_web(kind, cx);
                }
            });
            if kept.is_err() {
                return;
            }
            while let Some(event) = events.next().await {
                if !handle(&this, kind, event, cx) {
                    break;
                }
            }
        })
        .detach();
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

    /// The box that a mini app has asked for was closed.
    pub fn cancel_pending(&mut self) {
        match self.web_pending.take() {
            Some(Pending::Phone) => {
                self.answer_app("phone_requested", json!({ "status": "cancelled" }))
            }
            Some(Pending::Invoice(slug)) => {
                self.answer_app("invoice_closed", json!({ "slug": slug, "status": "cancelled" }))
            }
            None => {}
        }
    }

    /// Brings the main window to the front, because a box has opened there.
    fn come_forward(&self, window: &mut Window) {
        if !hidden::on() {
            window.activate_window();
        }
    }

    fn on_web_link(&mut self, kind: Kind, url: String, window: &mut Window, cx: &mut Context<Self>) {
        // The provider sends the user back to Telegram when it is done.
        if kind != Kind::App && crate::messages::interact::is_telegram(&url) {
            self.close_web(kind, cx);
            return;
        }
        self.come_forward(window);
        self.follow(Link::Hidden(url), window, cx);
    }

    fn on_web_message(
        &mut self,
        kind: Kind,
        name: &str,
        data: Value,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = |name: &str| data[name].as_str().unwrap_or_default().to_string();
        if kind != Kind::App {
            match name {
                "payment_form_submit" if kind == Kind::Card => {
                    self.on_card(text("title"), data["credentials"].to_string(), window, cx)
                }
                "web_app_close" => self.close_web(kind, cx),
                _ => {}
            }
            return;
        }
        let Some(web) = &mut self.web_app else { return };
        match name {
            "web_app_close" => self.close_web(kind, cx),
            "web_app_request_theme" => web.answer("theme_changed", &theme_json()),
            "web_app_setup_closing_behavior" => {
                web.confirm = data["need_confirmation"].as_bool().unwrap_or(false)
            }
            "web_app_setup_main_button" | "web_app_setup_secondary_button" => {
                web.window.set_strip(name == "web_app_setup_secondary_button", |strip| {
                    let flag = |name: &str, old| data[name].as_bool().unwrap_or(old);
                    strip.shown = flag("is_visible", strip.shown);
                    strip.active = flag("is_active", strip.active);
                    if let Some(text) = data["text"].as_str() {
                        strip.text = text.trim().to_string();
                    }
                    if flag("is_progress_visible", false) {
                        strip.active = false;
                    }
                    strip.bg = color_of(&data["color"]).unwrap_or(rgb("windowBgActive"));
                    strip.fg = color_of(&data["text_color"]).unwrap_or(rgb("windowFgActive"));
                    strip.shown &= !strip.text.is_empty();
                })
            }
            "web_app_setup_back_button" => {
                web.window.set_back(data["is_visible"].as_bool().unwrap_or(false))
            }
            "web_app_open_link" => self.on_web_link(kind, text("url"), window, cx),
            "web_app_open_tg_link" => {
                let path = text("path_full");
                if path.starts_with('/') {
                    self.on_web_link(kind, format!("https://t.me{path}"), window, cx);
                }
            }
            "web_app_data_send" => self.send_app_data(text("data"), cx),
            "web_app_request_phone" => {
                let Some(chat) = web.launch.as_ref().map(|launch| launch.bot) else { return };
                if self.web_pending.is_none() && self.dialog.is_none() {
                    self.come_forward(window);
                    self.ask(Dialog::Phone { bot: chat }, window, cx);
                    self.web_pending = Some(Pending::Phone);
                } else {
                    self.answer_app("phone_requested", json!({ "status": "cancelled" }));
                }
            }
            "web_app_open_invoice" => {
                self.come_forward(window);
                self.open_invoice(text("slug"), true, window, cx);
            }
            "web_app_invoke_custom_method" => self.call_custom_method(&data, cx),
            _ => {
                if let Some((name, data)) = refusal(name, &data) {
                    web.answer(name, &data);
                }
            }
        }
    }

    /// Buttons below the composer open apps that give their result this way.
    fn send_app_data(&mut self, data: String, cx: &mut Context<Self>) {
        let launch = self.web_app.as_ref().and_then(|web| web.launch.clone());
        let Some(Launch { bot, from: From::Keyboard { text, .. }, .. }) = launch else { return };
        if data.is_empty() || data.len() > 4096 {
            return;
        }
        if let Some(client) = self.client_id() {
            self.attempt(t("own_the_bot_did_not_get"), cx, async move {
                functions::send_web_app_data(bot, text, data, client).await?;
                Ok(())
            });
        }
        self.close_web(Kind::App, cx);
    }

    /// How apps keep their data at Telegram.
    fn call_custom_method(&mut self, data: &Value, cx: &mut Context<Self>) {
        let id = data["req_id"].clone();
        let method = data["method"].as_str().unwrap_or_default().to_string();
        let params = data["params"].to_string();
        let bot = self.web_app.as_ref().and_then(|web| web.launch.as_ref()).map(|l| l.bot);
        let (Some(client), Some(bot)) = (self.client_id(), bot) else {
            let answer = json!({ "req_id": id, "error": "UNSUPPORTED" });
            self.answer_app("custom_method_invoked", answer);
            return;
        };
        cx.spawn(async move |this, cx| {
            let found = functions::send_web_app_custom_request(bot, method, params, client).await;
            let answer = match found {
                Ok(enums::CustomRequestResult::CustomRequestResult(found)) => {
                    let result: Value = serde_json::from_str(&found.result).unwrap_or_default();
                    json!({ "req_id": id, "result": result })
                }
                Err(error) => json!({ "req_id": id, "error": error.message }),
            };
            let _ = this.update(cx, |this, _| {
                let same = this.web_app.as_ref().and_then(|web| web.launch.as_ref());
                if same.is_some_and(|launch| launch.bot == bot) {
                    this.answer_app("custom_method_invoked", answer);
                }
            });
        })
        .detach();
    }

    /// The button that a bot has instead of the list of its commands.
    pub fn open_bot_app(&mut self, chat: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.chat(chat) else { return };
        let Some((_, url)) = chat.app.clone() else { return };
        if crate::messages::interact::is_telegram(&url) {
            self.open_telegram_link(url, window, cx);
        } else {
            let launch = Launch { chat: chat.id, bot: chat.peer, from: From::Button { url } };
            self.launch(launch, window, cx);
        }
    }

    /// A link to an app of a bot. Without a name it is the main one.
    pub fn open_app_link(
        &mut self,
        bot: String,
        name: Option<String>,
        start: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(client) = self.client_id() else { return };
        cx.spawn_in(window, async move |this, cx| {
            let found = functions::search_public_chat(bot, client).await;
            let user = match found {
                Ok(enums::Chat::Chat(types::Chat {
                    r#type: enums::ChatType::Private(person),
                    ..
                })) => person.user_id,
                _ => {
                    let text = t("own_could_not_find_this").to_string();
                    let _ = this.update(cx, |this, cx| this.notify_user(text, cx));
                    return;
                }
            };
            let from = match name {
                Some(name) => From::Link { name, start },
                None => From::Main { start },
            };
            let launch = Launch { chat: user, bot: user, from };
            let _ = this.update_in(cx, |this, window, cx| this.launch(launch, window, cx));
        })
        .detach();
    }
}

/// Returns whether the window is still there.
fn handle(
    this: &WeakEntity<Rustgram>,
    kind: Kind,
    event: Event,
    cx: &mut AsyncWindowContext,
) -> bool {
    this.update_in(cx, |this, window, cx| {
        if this.slot(kind).is_none() {
            return false;
        }
        match event {
            Event::Message(message) => {
                if let Some((name, data)) = parse(&message) {
                    this.on_web_message(kind, &name, data, window, cx);
                }
            }
            Event::Link(url) => this.on_web_link(kind, url, window, cx),
            Event::Main => this.answer_app("main_button_pressed", Value::Null),
            Event::Second => this.answer_app("secondary_button_pressed", Value::Null),
            Event::Back => this.answer_app("back_button_pressed", Value::Null),
            Event::Closed => match this.slot(kind) {
                Some(web) if web.confirm => web.window.run(
                    "TelegramWebviewProxy.postEvent('rustgram_confirm_close')".into(),
                ),
                _ => this.close_web(kind, cx),
            },
            Event::Failed(error) => {
                this.close_web(kind, cx);
                this.notify_user(say("own_the_page_did_not_open", &[("error", &error)]), cx);
            }
        }
        this.slot(kind).is_some()
    })
    .unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_understood() {
        let (name, data) = parse(r#"["web_app_open_link","{\"url\":\"https://a.b\"}"]"#).unwrap();
        assert_eq!((name.as_str(), data["url"].as_str()), ("web_app_open_link", Some("https://a.b")));
        assert_eq!(parse(r#"["web_app_close",""]"#), Some(("web_app_close".into(), Value::Null)));
        assert!(parse("[1,2]").is_none() && parse("").is_none());
        assert_eq!(color_of(&json!("#c6613f")), Some(0xC6613F));
        assert!(color_of(&json!("red")).is_none() && color_of(&Value::Null).is_none());
    }

    #[test]
    fn copied_text_is_not_given_away() {
        let (name, data) =
            refusal("web_app_read_text_from_clipboard", &json!({ "req_id": "7" })).unwrap();
        assert_eq!((name, data), ("clipboard_text_received", json!({ "req_id": "7" })));
        assert!(refusal("web_app_ready", &Value::Null).is_none());
        let color = theme_json()["theme_params"]["button_color"].as_str().unwrap().to_string();
        assert!(color.len() == 7 && color.starts_with('#'), "{color}");
    }
}
