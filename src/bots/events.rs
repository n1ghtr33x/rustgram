//! What the page of a mini app may ask for. The page is a stranger: whatever
//! it sends is looked at for its kind and its length first, and what touches
//! the user, the account or the computer waits for a yes, which only the
//! window around the page can hear.

use crate::{
    app::{hidden, lock},
    bots::{
        asks::Goal,
        files::{self, Stage},
        panel::{self, Entry, Item, Question, Side, Strip, Tint},
        storage,
        webapp::{From, Kind, Launch, Web, color_of, data_folder, on_panel, theme_json, tint},
        webview::{Event, Job, Permit},
    },
    kit::{
        lang::{t, tf},
        theme::c,
    },
    messages::interact::{is_telegram, web_address},
    ui::Rustgram,
};
use gpui::{Context, Window};
use serde_json::{Value, json};
use std::time::Duration;
use tdlib_rs::{enums, functions, types};

/// kProcessClickTimeout of the clipboard
const PASTE: Duration = Duration::from_secs(10);
/// The longest address that is taken
const ADDRESS: usize = 4096;

/// One request of a page
#[derive(Debug, PartialEq)]
enum Wish {
    Close,
    Theme,
    Viewport,
    /// Where nothing covers the page
    Area { content: bool },
    Full(bool),
    /// Whether the user is asked before the window closes
    Guard(bool),
    Button { second: bool, strip: Strip, side: Side },
    Back(bool),
    Settings(bool),
    Header(Option<Tint>),
    Ground(Option<Tint>),
    Bottom(Option<Tint>),
    Link(String),
    /// A question of the page's own, and what it calls the answers
    Popup(Question, Vec<String>),
    Scan,
    Write,
    Phone,
    Invoice(String),
    Paste(String),
    Method { id: String, name: String, params: String },
    /// A custom emoji as the status, for so many seconds or for good
    Status { emoji: i64, lasts: i64 },
    StatusAccess,
    File { url: String, name: String },
    Keep { id: String, key: String, value: Option<String> },
    Kept { id: String, key: String },
    Forget(String),
    /// A message that the bot has made ready
    Prepared(String),
    /// Something to ask the bot in the chat where the user writes, or in one
    /// that the user chooses
    Inline { query: String, to: Option<types::TargetChatTypes> },
    Story { url: String, text: String },
    /// What the bot is told instead of a message
    Data(String),
    Score,
    /// What cannot be done here, or not with these words
    No(&'static str, Value),
}

/// What the user is asked over a page
#[derive(Clone, Debug, PartialEq)]
pub enum Asked {
    Popup(Vec<String>),
    Link(String),
    Scan,
    Close,
    Write,
    Phone,
    Permit(u32),
    Status { emoji: i64, until: i64 },
    StatusAccess,
    File { url: String, name: String },
    /// Takes the bot out of the menus
    Remove,
}

impl Asked {
    /// What the page hears when the user says no
    fn no(&self) -> Option<(&'static str, Value)> {
        let cancelled = json!({ "status": "cancelled" });
        Some(match self {
            Self::Popup(_) => ("popup_closed", Value::Null),
            Self::Scan => ("scan_qr_popup_closed", Value::Null),
            Self::Write => ("write_access_requested", cancelled),
            Self::Phone => ("phone_requested", cancelled),
            Self::Status { .. } => ("emoji_status_failed", json!({ "error": "USER_DECLINED" })),
            Self::StatusAccess => ("emoji_status_access_requested", cancelled),
            Self::File { .. } => ("file_download_requested", cancelled),
            Self::Link(_) | Self::Close | Self::Permit(_) | Self::Remove => return None,
        })
    }
}

/// What a page has sent: the name of the event and its data.
fn parse(message: &str) -> Option<(String, Value)> {
    let (name, data): (String, String) = serde_json::from_str(message).ok()?;
    Some((name, serde_json::from_str(&data).unwrap_or(Value::Null)))
}

/// A text that is there and not too long
fn text(data: &Value, name: &str, most: usize) -> Option<String> {
    data[name].as_str().filter(|text| !text.is_empty() && text.len() <= most).map(str::to_string)
}

/// The first characters of a text that is only shown
fn brief(data: &Value, name: &str, most: usize) -> String {
    data[name].as_str().unwrap_or_default().trim().chars().take(most).collect()
}

fn flag(data: &Value, name: &str) -> bool {
    data[name].as_bool().unwrap_or(false)
}

/// showWebviewPopup: every button has a kind, and some have their usual words.
fn popup(data: &Value) -> Option<Wish> {
    let words = brief(data, "message", 1024);
    let given = data["buttons"].as_array().filter(|given| (1..=3).contains(&given.len()))?;
    if words.is_empty() {
        return None;
    }
    let (mut buttons, mut ids) = (Vec::new(), Vec::new());
    // The last of them is the main one, which stands first here.
    for one in given.iter().rev() {
        let own = brief(one, "text", 64);
        let (words, red) = match one["type"].as_str()? {
            "ok" => (t("lng_box_ok").into(), false),
            "close" => (t("lng_close").into(), false),
            "cancel" => (t("lng_cancel").into(), false),
            "default" if !own.is_empty() => (own, false),
            "destructive" if !own.is_empty() => (own, true),
            _ => return None,
        };
        buttons.push((words, red));
        ids.push(one["id"].as_str().unwrap_or_default().chars().take(64).collect());
    }
    Some(Wish::Popup(Question { title: brief(data, "title", 128), text: words, buttons, face: None }, ids))
}

fn chat_types(data: &Value) -> Option<types::TargetChatTypes> {
    let names: Vec<&str> = data.as_array()?.iter().filter_map(Value::as_str).collect();
    let has = |name| names.contains(&name);
    let types = types::TargetChatTypes {
        allow_user_chats: has("users"),
        allow_bot_chats: has("bots"),
        allow_group_chats: has("groups"),
        allow_channel_chats: has("channels"),
    };
    (types != Default::default()).then_some(types)
}

/// What an event is about, or nothing if this program does not know it or it
/// makes no sense.
fn read(name: &str, data: &Value) -> Option<Wish> {
    // Everything that is answered with a number of the page's own
    let id = text(data, "req_id", 128);
    let unsupported = || json!({ "error": "UNSUPPORTED" });
    let strip = || {
        let text = brief(data, "text", 64);
        let strip = Strip {
            shown: flag(data, "is_visible") && !text.is_empty(),
            active: flag(data, "is_active"),
            waits: flag(data, "is_progress_visible"),
            shines: flag(data, "has_shine_effect"),
            text,
            bg: color_of(&data["color"]),
            fg: color_of(&data["text_color"]),
        };
        let side = match data["position"].as_str() {
            Some("right") => Side::Right,
            Some("top") => Side::Top,
            Some("bottom") => Side::Bottom,
            _ => Side::Left,
        };
        (strip, side)
    };
    Some(match name {
        "web_app_close" => Wish::Close,
        "web_app_request_theme" => Wish::Theme,
        "web_app_request_viewport" => Wish::Viewport,
        "web_app_request_safe_area" => Wish::Area { content: false },
        "web_app_request_content_safe_area" => Wish::Area { content: true },
        "web_app_request_fullscreen" => Wish::Full(true),
        "web_app_exit_fullscreen" => Wish::Full(false),
        "web_app_setup_closing_behavior" => Wish::Guard(flag(data, "need_confirmation")),
        "web_app_setup_main_button" | "web_app_setup_secondary_button" => {
            let (strip, side) = strip();
            Wish::Button { second: name == "web_app_setup_secondary_button", strip, side }
        }
        "web_app_setup_back_button" => Wish::Back(flag(data, "is_visible")),
        "web_app_setup_settings_button" => Wish::Settings(flag(data, "is_visible")),
        "web_app_set_header_color" => Wish::Header(tint(data)),
        "web_app_set_background_color" => Wish::Ground(tint(data)),
        "web_app_set_bottom_bar_color" => Wish::Bottom(tint(data)),
        "web_app_open_link" => Wish::Link(text(data, "url", ADDRESS)?),
        "web_app_open_tg_link" => {
            let path = text(data, "path_full", ADDRESS).filter(|path| path.starts_with('/'))?;
            Wish::Link(format!("https://t.me{path}"))
        }
        "web_app_open_popup" => popup(data)?,
        "web_app_open_scan_qr_popup" => Wish::Scan,
        "web_app_request_write_access" => Wish::Write,
        "web_app_request_phone" => Wish::Phone,
        "web_app_open_invoice" => Wish::Invoice(text(data, "slug", 256)?),
        "web_app_read_text_from_clipboard" => Wish::Paste(id?),
        "web_app_invoke_custom_method" => {
            let (id, params) = (id?, data["params"].is_object().then(|| data["params"].to_string())?);
            match text(data, "method", 128) {
                Some(name) if params.len() <= 1 << 20 => Wish::Method { id, name, params },
                _ => Wish::No("custom_method_invoked", json!({ "req_id": id, "error": "INVALID_PARAMS" })),
            }
        }
        "web_app_set_emoji_status" => {
            let emoji = data["custom_emoji_id"].as_str().and_then(|id| id.parse::<u64>().ok()).unwrap_or(0);
            let lasts = data["duration"].as_i64().unwrap_or(0);
            let bad = |error: &str| Wish::No("emoji_status_failed", json!({ "error": error }));
            match emoji {
                0 => bad("SUGGESTED_EMOJI_INVALID"),
                _ if !(0..=i64::from(i32::MAX)).contains(&lasts) => bad("DURATION_INVALID"),
                emoji => Wish::Status { emoji: emoji as i64, lasts },
            }
        }
        "web_app_request_emoji_status_access" => Wish::StatusAccess,
        "web_app_request_file_download" => match (text(data, "url", ADDRESS), text(data, "file_name", 1024)) {
            (Some(url), Some(name)) if super::webview::is_safe(&url) => Wish::File { url, name: files::clean(&name) },
            _ => Wish::No("file_download_requested", json!({ "status": "cancelled" })),
        },
        "web_app_device_storage_save_key" | "web_app_device_storage_get_key" | "web_app_device_storage_clear" => {
            let id = id?;
            let key = text(data, "key", 1024);
            let bad = |error: &str| Wish::No("device_storage_failed", json!({ "req_id": id, "error": error }));
            match (name, key, &data["value"]) {
                ("web_app_device_storage_clear", ..) => Wish::Forget(id),
                (_, None, _) => bad("KEY_INVALID"),
                ("web_app_device_storage_get_key", Some(key), _) => Wish::Kept { id, key },
                (_, Some(key), Value::Null) => Wish::Keep { id, key, value: None },
                (_, Some(key), Value::String(value)) => Wish::Keep { id, key, value: Some(value.clone()) },
                _ => bad("VALUE_INVALID"),
            }
        }
        "web_app_send_prepared_message" => match text(data, "id", 256) {
            Some(id) => Wish::Prepared(id),
            None => Wish::No("prepared_message_failed", json!({ "error": "MESSAGE_EXPIRED" })),
        },
        "web_app_switch_inline_query" => {
            Wish::Inline { query: brief(data, "query", 256), to: chat_types(&data["chat_types"]) }
        }
        "web_app_share_to_story" => {
            Wish::Story { url: text(data, "media_url", ADDRESS)?, text: brief(data, "text", 2048) }
        }
        // sendWebAppData takes no more.
        "web_app_data_send" => Wish::Data(text(data, "data", 4096)?),
        "share_score" | "share_game" => Wish::Score,
        "web_app_biometry_get_info" => Wish::No("biometry_info_received", json!({ "available": false })),
        "web_app_check_location" => Wish::No("location_checked", json!({ "available": false })),
        "web_app_request_location" => Wish::No("location_requested", json!({ "available": false })),
        "web_app_start_accelerometer" => Wish::No("accelerometer_failed", unsupported()),
        "web_app_start_gyroscope" => Wish::No("gyroscope_failed", unsupported()),
        "web_app_start_device_orientation" => Wish::No("device_orientation_failed", unsupported()),
        "web_app_add_to_home_screen" => Wish::No("home_screen_failed", unsupported()),
        "web_app_check_home_screen" => Wish::No("home_screen_checked", json!({ "status": "unsupported" })),
        // TDLib has no request for the button that is behind this one.
        "web_app_request_chat" => {
            Wish::No("requested_chat_failed", json!({ "req_id": id?, "error": "UNSUPPORTED" }))
        }
        name if name.starts_with("web_app_secure_storage") => {
            Wish::No("secure_storage_failed", json!({ "req_id": id?, "error": "UNSUPPORTED" }))
        }
        _ => return None,
    })
}

/// The words of a question, without a title or with one
fn question(title: &str, text: String, buttons: Vec<(String, bool)>) -> Question {
    Question { title: title.into(), text: text.replace("**", ""), buttons, face: None }
}

impl Web {
    fn launched(&self) -> Option<&Launch> {
        self.launch.as_ref()
    }
}

impl Rustgram {
    /// Something has happened in the window of a page.
    pub(super) fn on_web(&mut self, kind: Kind, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        // The passcode closes the pages, and nothing is done behind it.
        if lock::on() {
            return self.close_web(kind, cx);
        }
        let Some(web) = self.slot(kind) else { return };
        match event {
            Event::Message(message) => {
                let Some((name, data)) = parse(&message) else { return };
                if kind == Kind::App {
                    if let Some(wish) = read(&name, &data) {
                        self.on_wish(wish, window, cx);
                    }
                    return;
                }
                match name.as_str() {
                    "payment_form_submit" if kind == Kind::Card && data["credentials"].is_object() => {
                        self.on_card(brief(&data, "title", 128), data["credentials"].to_string(), window, cx)
                    }
                    "web_app_close" => self.close_web(kind, cx),
                    _ => {}
                }
            }
            Event::Touched => web.touched(),
            Event::Loaded => on_panel(self.slot(kind), cx, |panel, cx| panel.load_done(cx)),
            Event::Link(url, clicked) => self.web_link(kind, url, clicked, window, cx),
            Event::Permit(what, number) => {
                // The page of a payment has no use for any of this.
                if kind != Kind::App {
                    return web.tell(Job::Permit(number, false));
                }
                web.permits.push((what, number));
                self.next_permit(cx);
            }
            Event::Main | Event::Second | Event::Back => {
                web.touched();
                web.answer(
                    match event {
                        Event::Main => "main_button_pressed",
                        Event::Second => "secondary_button_pressed",
                        _ => "back_button_pressed",
                    },
                    &Value::Null,
                );
            }
            Event::Menu(entry) => {
                web.touched();
                self.web_entry(entry, window, cx);
            }
            Event::Answer(number, choice) => {
                let Some((_, asked)) = web.asked.take_if(|(asked, _)| *asked == number) else { return };
                if choice.is_some() {
                    web.touched();
                }
                on_panel(self.slot(kind), cx, |panel, cx| panel.drop_question(cx));
                self.web_answered(kind, asked, choice, window, cx);
                self.next_permit(cx);
            }
            Event::Theme => {
                if kind == Kind::App {
                    web.answer("theme_changed", &theme_json());
                }
                self.web_ground(kind, cx);
            }
            Event::Closed => {
                // A page cannot keep its window by asking again and again.
                if web.confirm && web.asked.is_none() {
                    let sure = (t("lng_bot_close_warning_sure").into(), true);
                    let buttons = vec![sure, (t("lng_cancel").into(), false)];
                    let words = question(t("lng_bot_close_warning_title"), t("lng_bot_close_warning").into(), buttons);
                    self.web_ask(kind, Asked::Close, words, cx);
                } else {
                    self.close_web(kind, cx);
                }
            }
            Event::Failed(error) => {
                eprintln!("web: {error}");
                self.close_web(kind, cx);
                self.notify_user(t("own_page_failed").into(), cx);
            }
        }
    }

    /// Asks the user over the page. There is one question at a time, and the
    /// page hears a no about another one. False when it could not be asked.
    fn web_ask(&mut self, kind: Kind, asked: Asked, question: Question, cx: &mut Context<Self>) -> bool {
        self.bots.asked += 1;
        let number = self.bots.asked;
        let Some(web) = self.slot(kind) else { return false };
        if web.asked.is_some() {
            if let Some((name, data)) = asked.no() {
                web.answer(name, &data);
            }
            return false;
        }
        web.asked = Some((number, asked));
        on_panel(self.slot(kind), cx, |panel, cx| panel.ask(number, question, cx));
        true
    }

    /// The camera and the microphone come one after the other when a page
    /// wants both.
    fn next_permit(&mut self, cx: &mut Context<Self>) {
        let Some(web) = self.web_app.as_mut().filter(|web| web.asked.is_none() && !web.permits.is_empty()) else {
            return;
        };
        let (what, number) = web.permits.remove(0);
        let words = match what {
            Permit::Camera => "lng_bot_allow_camera",
            Permit::Microphone => "lng_bot_allow_microphone",
            Permit::Place => "lng_bot_allow_location",
        };
        let words = question("", t(words).into(), panel::yes_or_no("lng_bot_allow_permission_confirm"));
        self.web_ask(Kind::App, Asked::Permit(number), words, cx);
    }

    /// The bot of the open app, and the number of its window
    fn app_bot(&self) -> Option<(i64, u64)> {
        let web = self.web_app.as_ref()?;
        Some((web.launched()?.bot, web.serial))
    }

    /// Whether the app that has asked is still there and may ask on
    pub(super) fn app_is(&self, serial: u64) -> bool {
        !lock::on() && self.web_app.as_ref().is_some_and(|web| web.serial == serial)
    }

    /// An address that a page wants to open outside of its window
    fn web_link(&mut self, kind: Kind, url: String, clicked: bool, window: &mut Window, cx: &mut Context<Self>) {
        let telegram = is_telegram(&url);
        // The provider sends the user back to Telegram when it is done.
        if kind != Kind::App && telegram {
            return self.close_web(kind, cx);
        }
        // Without `http` before it, it is an address inside of the page.
        if url.len() > ADDRESS || !url.contains(':') {
            return;
        }
        let Some(url) = web_address(&url).or(telegram.then_some(url)) else { return };
        let Some(web) = self.slot(kind) else { return };
        let touched = web.may_link();
        if clicked || touched {
            return self.open_web_link(url, window, cx);
        }
        let mut words = question(t("lng_open_this_link"), url.clone(), panel::yes_or_no("lng_open_link"));
        words.text = url.clone();
        self.web_ask(kind, Asked::Link(url), words, cx);
    }

    fn open_web_link(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if is_telegram(&url) {
            self.come_forward(window, cx);
            // Asks once more where the link leads to another app.
            self.open_telegram_link(url, true, window, cx);
        } else {
            self.open_address(&url, cx);
        }
    }

    /// What is behind the page has the colour that the page has chosen.
    fn web_ground(&mut self, kind: Kind, cx: &mut Context<Self>) {
        let Some(web) = self.slot(kind) else { return };
        let color = web.panel.read(cx).ground.map_or(c("windowBg"), Tint::color);
        web.tell(Job::Back(panel::number(color)));
    }

    fn on_wish(&mut self, wish: Wish, window: &mut Window, cx: &mut Context<Self>) {
        let Some((bot, serial)) = self.app_bot() else { return };
        let name = self.chat_name(bot);
        let Some(web) = &mut self.web_app else { return };
        let client = self.td.as_ref().map(|td| td.client);
        match wish {
            Wish::Close => self.close_web(Kind::App, cx),
            Wish::Theme => web.answer("theme_changed", &theme_json()),
            Wish::Viewport => web.tell(Job::Run(super::webapp::VIEWPORT.into())),
            Wish::Area { content } => web_area(web, content),
            Wish::Full(on) => self.app_full(on, cx),
            Wish::Guard(on) => web.confirm = on,
            Wish::Button { second, strip, side } => on_panel(&self.web_app, cx, |panel, cx| {
                panel.strips[usize::from(second)] = strip;
                if second {
                    panel.side = side;
                }
                cx.notify();
            }),
            Wish::Back(on) => on_panel(&self.web_app, cx, |panel, cx| {
                panel.back = on;
                cx.notify();
            }),
            Wish::Settings(on) => {
                web.settings = on;
                self.app_menu(cx);
            }
            Wish::Header(color) => on_panel(&self.web_app, cx, |panel, cx| {
                panel.header = color;
                cx.notify();
            }),
            Wish::Ground(color) => {
                on_panel(&self.web_app, cx, |panel, cx| {
                    panel.ground = color;
                    cx.notify();
                });
                self.web_ground(Kind::App, cx);
            }
            Wish::Bottom(color) => on_panel(&self.web_app, cx, |panel, cx| {
                panel.bottom = color;
                cx.notify();
            }),
            Wish::Link(url) => self.web_link(Kind::App, url, false, window, cx),
            Wish::Popup(words, ids) => drop(self.web_ask(Kind::App, Asked::Popup(ids), words, cx)),
            Wish::Scan => {
                let ok = vec![(t("lng_box_ok").to_string(), false)];
                self.web_ask(Kind::App, Asked::Scan, question("", t("lng_bot_no_scan_qr").into(), ok), cx);
            }
            Wish::Phone => {
                let words = question("", t("lng_bot_share_phone").into(), panel::yes_or_no("lng_bot_share_phone_confirm"));
                self.web_ask(Kind::App, Asked::Phone, words, cx);
            }
            Wish::Write => {
                let ask = move |this: &mut Self, cx: &mut Context<Self>| {
                    let yes = panel::yes_or_no("lng_bot_allow_write_confirm");
                    let words = question(t("lng_bot_allow_write_title"), t("lng_bot_allow_write").into(), yes);
                    this.web_ask(Kind::App, Asked::Write, words, cx);
                };
                let Some(client) = client else { return ask(self, cx) };
                cx.spawn(async move |this, cx| {
                    let may = functions::can_bot_send_messages(bot, client).await.is_ok();
                    let _ = this.update(cx, |this, cx| match may {
                        _ if !this.app_is(serial) => {}
                        true => this.answer_app("write_access_requested", json!({ "status": "allowed" })),
                        false => ask(this, cx),
                    });
                })
                .detach();
            }
            Wish::Invoice(slug) => self.open_invoice(slug, true, window, cx),
            Wish::Paste(id) => {
                // Only for a bot that the user has put into a menu, and only
                // after a touch; otherwise the page does not even learn why.
                let may = web.in_menu.is_some() && web.fresh(PASTE);
                let mut answer = json!({ "req_id": id });
                if may {
                    // A check on the screen does not read what the user has copied.
                    let made_up = client.is_none() || hidden::on();
                    let copied = if made_up { None } else { cx.read_from_clipboard().and_then(|item| item.text()) };
                    let shown = if made_up { t("own_demo_copied").into() } else { copied.unwrap_or_default() };
                    answer["data"] = shown.into();
                }
                web.answer("clipboard_text_received", &answer);
            }
            Wish::Method { id, name, params } => {
                let Some(client) = client else {
                    return web.answer("custom_method_invoked", &json!({ "req_id": id, "error": "UNSUPPORTED" }));
                };
                cx.spawn(async move |this, cx| {
                    let answer = match functions::send_web_app_custom_request(bot, name, params, client).await {
                        Ok(enums::CustomRequestResult::CustomRequestResult(found)) => {
                            let result: Value = serde_json::from_str(&found.result).unwrap_or_default();
                            json!({ "req_id": id, "result": result })
                        }
                        Err(error) => json!({ "req_id": id, "error": error.message }),
                    };
                    let _ = this.update(cx, |this, _| this.answer_late(serial, "custom_method_invoked", answer));
                })
                .detach();
            }
            Wish::Status { emoji, lasts } => self.app_status(emoji, lasts, (serial, name), cx),
            Wish::StatusAccess => {
                let ask = move |this: &mut Self, cx: &mut Context<Self>| {
                    let words = tf("lng_bot_emoji_status_access_text", &[("bot", &name), ("name", &name)]);
                    let words = question("", words, panel::yes_or_no("lng_bot_emoji_status_access_allow"));
                    this.web_ask(Kind::App, Asked::StatusAccess, words, cx);
                };
                let Some(client) = client else { return ask(self, cx) };
                cx.spawn(async move |this, cx| {
                    let full = functions::get_user_full_info(bot, client).await;
                    let may = full.is_ok_and(|enums::UserFullInfo::UserFullInfo(full)| {
                        full.bot_info.is_some_and(|bot| bot.can_manage_emoji_status)
                    });
                    let _ = this.update(cx, |this, cx| match may {
                        _ if !this.app_is(serial) => {}
                        true => this.answer_app("emoji_status_access_requested", json!({ "status": "allowed" })),
                        false => ask(this, cx),
                    });
                })
                .detach();
            }
            Wish::File { url, name: file } => {
                let ask = move |this: &mut Self, file: String, url: String, cx: &mut Context<Self>| {
                    let host = url.split('/').nth(2).unwrap_or_default().to_string();
                    let words = tf("lng_bot_download_file_sure", &[("bot", &name)]);
                    let yes = panel::yes_or_no("lng_bot_download_file_button");
                    let mut words = question(t("lng_bot_download_file"), words, yes);
                    // The name stays as it is, stars and all.
                    words.text += &format!("\n\n{file}\n{host}");
                    this.web_ask(Kind::App, Asked::File { url, name: file }, words, cx);
                };
                let Some(client) = client else { return ask(self, file, url, cx) };
                cx.spawn(async move |this, cx| {
                    let right = functions::check_web_app_file_download(bot, file.clone(), url.clone(), client).await;
                    let _ = this.update(cx, |this, cx| match right {
                        _ if !this.app_is(serial) => {}
                        Ok(_) => ask(this, file, url, cx),
                        Err(_) => this.answer_app("file_download_requested", json!({ "status": "cancelled" })),
                    });
                })
                .detach();
            }
            Wish::Keep { id, key, value } => {
                let folder = data_folder(client.is_none(), self.number);
                self.app_storage(serial, cx, move || match storage::set(&folder, bot, &key, value.as_deref()) {
                    Ok(()) => ("device_storage_key_saved", json!({ "req_id": id })),
                    Err(error) => ("device_storage_failed", json!({ "req_id": id, "error": error })),
                });
            }
            Wish::Kept { id, key } => {
                let folder = data_folder(client.is_none(), self.number);
                self.app_storage(serial, cx, move || {
                    let value = storage::get(&folder, bot, &key);
                    ("device_storage_key_received", json!({ "req_id": id, "value": value }))
                });
            }
            Wish::Forget(id) => {
                let folder = data_folder(client.is_none(), self.number);
                self.app_storage(serial, cx, move || {
                    storage::clear(&folder, bot);
                    ("device_storage_cleared", json!({ "req_id": id }))
                });
            }
            Wish::Prepared(id) => self.ask_prepared(bot, id, serial, window, cx),
            // These take the user to another window, which a page cannot do
            // when it likes: it would write over what stands in the field.
            Wish::Inline { .. } | Wish::Story { .. } | Wish::Score if !web.fresh(PASTE) => {}
            Wish::Inline { query, to } => {
                let chat = web.launched().map(|launch| launch.chat);
                self.close_web(Kind::App, cx);
                self.come_forward(window, cx);
                match to {
                    Some(types) => self.ask_goal(Goal::Switch { bot, question: query, types }, window, cx),
                    // The chat that the app was opened in
                    None => match chat {
                        Some(chat) => self.ask_bot_in(chat, bot, query, window, cx),
                        None => self.switch_inline(bot, query, false, window, cx),
                    },
                }
            }
            Wish::Story { url, text } => self.app_story(url, text, serial, window, cx),
            Wish::Data(data) => self.send_app_data(data, cx),
            // A box that is open is about something else.
            Wish::Score if self.dialog.is_some() => {}
            Wish::Score => {
                if let Some(Launch { chat, from: From::Game { message }, .. }) = web.launched().cloned() {
                    self.come_forward(window, cx);
                    self.ask_goal(Goal::Score { chat, message }, window, cx);
                }
            }
            Wish::No(name, data) => web.answer(name, &data),
        }
    }

    /// The user has answered the question over a page.
    fn web_answered(
        &mut self,
        kind: Kind,
        asked: Asked,
        choice: Option<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let yes = choice == Some(0);
        let Some(web) = self.slot(kind) else { return };
        if let Asked::Permit(number) = asked {
            return web.tell(Job::Permit(number, yes));
        }
        if let (Asked::Popup(ids), Some(at)) = (&asked, choice) {
            let id = ids.get(at).cloned().unwrap_or_default();
            return web.answer("popup_closed", &json!({ "button_id": id }));
        }
        if !yes {
            if let Some((name, data)) = asked.no() {
                web.answer(name, &data);
            }
            return;
        }
        match asked {
            Asked::Close => return self.close_web(kind, cx),
            Asked::Link(url) => return self.open_web_link(url, window, cx),
            _ => {}
        }
        let Some((bot, serial)) = self.app_bot() else { return };
        let client = self.client_id();
        // What Telegram says about it is what the page hears.
        let tell = move |this: &mut Self, done: bool, name: &str, yes: &str| {
            let status = if done { yes } else { "cancelled" };
            this.answer_late(serial, name, json!({ "status": status }));
        };
        match asked {
            Asked::Write => {
                let Some(client) = client else { return tell(self, true, "write_access_requested", "allowed") };
                cx.spawn(async move |this, cx| {
                    let done = functions::allow_bot_to_send_messages(bot, client).await.is_ok();
                    let _ = this.update(cx, |this, _| tell(this, done, "write_access_requested", "allowed"));
                })
                .detach();
            }
            Asked::Phone => {
                self.share_contact(self.me, bot, cx);
                tell(self, true, "phone_requested", "sent");
            }
            Asked::Status { emoji, until } => {
                let then = move |this: &mut Self, error: Option<String>| match error {
                    None => this.answer_late(serial, "emoji_status_set", Value::Null),
                    Some(error) => this.answer_late(serial, "emoji_status_failed", json!({ "error": error })),
                };
                self.put_status_then(Some(emoji), until, then, cx);
            }
            Asked::StatusAccess => {
                let name = "emoji_status_access_requested";
                let Some(client) = client else { return tell(self, true, name, "allowed") };
                cx.spawn(async move |this, cx| {
                    let done = functions::toggle_bot_can_manage_emoji_status(bot, true, client).await.is_ok();
                    let _ = this.update(cx, |this, _| tell(this, done, name, "allowed"));
                })
                .detach();
            }
            Asked::File { url, name } => self.take_app_file(bot, name, url, serial, cx),
            Asked::Remove => self.drop_menu_bot(bot, cx),
            _ => {}
        }
    }

    /// The window gets as large as the screen, but keeps its title: a page
    /// must not look like Windows.
    pub(super) fn app_full(&mut self, on: bool, cx: &mut Context<Self>) {
        let Some(web) = &mut self.web_app else { return };
        web.full = on;
        let frame = web.window;
        // The window hears of its new size at once.
        cx.defer(move |cx| {
            let _ = frame.update(cx, |_, window, _| {
                if window.is_fullscreen() != on {
                    hidden::toggle_fullscreen(window);
                }
            });
        });
        web.answer("fullscreen_changed", &json!({ "is_fullscreen": on }));
        web_area(web, false);
        web_area(web, true);
    }

    fn app_storage(
        &mut self,
        serial: u64,
        cx: &mut Context<Self>,
        work: impl FnOnce() -> (&'static str, Value) + Send + 'static,
    ) {
        // One after the other: the next request may want what this one writes.
        let before = self.bots.storage.take();
        self.bots.storage = Some(cx.spawn(async move |this, cx| {
            if let Some(before) = before {
                before.await;
            }
            let (name, data) = cx.background_executor().spawn(async move { work() }).await;
            let _ = this.update(cx, |this, _| this.answer_late(serial, name, data));
        }));
    }

    /// Buttons below the composer open apps that give their result this way.
    fn send_app_data(&mut self, data: String, cx: &mut Context<Self>) {
        let launch = self.web_app.as_ref().and_then(|web| web.launch.clone());
        let Some(Launch { bot, from: From::Keyboard { text, .. }, .. }) = launch else { return };
        if let Some(client) = self.client_id() {
            self.attempt(t("own_the_bot_did_not_get"), cx, async move {
                functions::send_web_app_data(bot, text, data, client).await?;
                Ok(())
            });
        }
        self.close_web(Kind::App, cx);
    }

    /// The page suggests a custom emoji as the status of the user.
    fn app_status(&mut self, emoji: i64, lasts: i64, (serial, name): (u64, String), cx: &mut Context<Self>) {
        let ask = move |this: &mut Self, cx: &mut Context<Self>| {
            let until = if lasts > 0 { crate::telegram::model::now() + lasts } else { 0 };
            let words = tf("lng_bot_emoji_status_text", &[("bot", &name)]);
            let words = question(t("lng_bot_emoji_status_title"), words, panel::yes_or_no("lng_bot_emoji_status_confirm"));
            this.web_ask(Kind::App, Asked::Status { emoji, until }, words, cx);
        };
        if !self.may_have_status() {
            self.answer_app("emoji_status_failed", json!({ "error": "USER_DECLINED" }));
            return self.premium_needed("emoji_status", t("own_status_premium").into(), cx);
        }
        let Some(client) = self.client_id() else { return ask(self, cx) };
        cx.spawn(async move |this, cx| {
            let found = functions::get_custom_emoji_stickers(vec![emoji], client).await;
            let sticker = found.ok().and_then(|enums::Stickers::Stickers(found)| found.stickers.into_iter().next());
            let Some(sticker) = sticker else {
                let error = json!({ "error": "SUGGESTED_EMOJI_INVALID" });
                let _ = this.update(cx, |this, _| this.answer_late(serial, "emoji_status_failed", error));
                return;
            };
            let number = this.update(cx, |this, cx| {
                if this.app_is(serial) {
                    ask(this, cx);
                }
                this.bots.asked
            });
            // The question says at once what it is about, and shows it when it can.
            let Some(picture) = sticker.thumbnail.map(|picture| picture.file.id) else { return };
            if let (Ok(number), Ok(enums::File::File(file))) =
                (number, functions::download_file(picture, 1, 0, 0, true, client).await)
            {
                let _ = this.update(cx, |this, cx| {
                    on_panel(&this.web_app, cx, |panel, cx| panel.set_face(number, file.local.path.into(), cx))
                });
            }
        })
        .detach();
    }

    /// The menu of the window: botWebViewMenu
    pub(super) fn app_menu(&mut self, cx: &mut Context<Self>) {
        let Some((bot, _)) = self.app_bot() else { return };
        let Some(web) = &self.web_app else { return };
        let game = matches!(web.launched().map(|launch| &launch.from), Some(From::Game { .. }));
        let mut items: Vec<Item> = Vec::new();
        for (at, file) in self.bots.files.iter().enumerate().filter(|(_, file)| file.bot == bot) {
            let words = match file.stage() {
                Stage::Loading(done) => format!("{} · {done} %", file.name),
                Stage::Done => file.name.clone(),
                Stage::Failed => format!("{}: {}", file.name, t("lng_bot_download_retry")),
            };
            items.push((Entry::File(at), "menu_download", words));
        }
        let mut add = |entry, icon, words| items.push((entry, icon, t(words).to_string()));
        if web.settings {
            add(Entry::Settings, "menu_settings", "lng_bot_settings");
        }
        if self.selected != Some(bot) {
            add(Entry::Bot, "menu_leave", "lng_bot_open");
        }
        add(Entry::Reload, "menu_restore", "lng_bot_reload_page");
        if game {
            add(Entry::Share, "menu_share", "lng_iv_share");
        } else {
            add(Entry::Terms, "menu_group_log", "lng_bot_terms");
            add(Entry::Privacy, "menu_antispam", "lng_bot_privacy");
            add(Entry::Report, "menu_report", "lng_profile_report");
        }
        match web.in_menu {
            Some(place) if place.side => add(Entry::Remove, "menu_delete", "lng_bot_remove_from_side_menu"),
            Some(_) => add(Entry::Remove, "menu_delete", "lng_bot_remove_from_menu"),
            None => {}
        }
        on_panel(&self.web_app, cx, |panel, cx| {
            panel.items = items;
            cx.notify();
        });
    }

    fn web_entry(&mut self, entry: Entry, window: &mut Window, cx: &mut Context<Self>) {
        let Some((bot, _)) = self.app_bot() else { return };
        let Some(web) = &mut self.web_app else { return };
        match entry {
            Entry::File(at) => self.press_app_file(bot, at, cx),
            Entry::Settings => web.answer("settings_button_pressed", &Value::Null),
            Entry::Bot => {
                self.come_forward(window, cx);
                self.write_to(bot, window, cx);
            }
            Entry::Reload => {
                // The page says again what it wants around it.
                (web.confirm, web.settings) = (false, false);
                web.tell(Job::Reload);
                on_panel(&self.web_app, cx, |panel, cx| {
                    (panel.back, panel.strips) = (false, Default::default());
                    cx.notify();
                });
                self.app_menu(cx);
            }
            Entry::Share => self.on_wish(Wish::Score, window, cx),
            Entry::Terms => self.open_address(t("lng_mini_apps_tos_url"), cx),
            Entry::Privacy => self.app_privacy(bot, window, cx),
            Entry::Report => {
                self.come_forward(window, cx);
                self.report(bot, Vec::new(), 0, String::new(), String::new(), window, cx);
            }
            Entry::Remove => {
                let side = web.in_menu.is_some_and(|place| place.side);
                let words = if side { "lng_bot_remove_from_side_menu_sure" } else { "lng_bot_remove_from_menu_sure" };
                let words = tf(words, &[("bot", &self.chat_name(bot))]);
                let buttons = vec![(t("lng_box_remove").into(), true), (t("lng_cancel").into(), false)];
                self.web_ask(Kind::App, Asked::Remove, question("", words, buttons), cx);
            }
        }
    }

    /// Takes a bot out of the menus of the user.
    pub fn drop_menu_bot(&mut self, bot: i64, cx: &mut Context<Self>) {
        let gone = move |this: &mut Self, cx: &mut Context<Self>| {
            if let Some(web) = this.web_app.as_mut().filter(|web| web.launch.as_ref().is_some_and(|l| l.bot == bot)) {
                web.in_menu = None;
            }
            this.app_menu(cx);
            this.notify_user(t("lng_bot_remove_from_menu_done").into(), cx);
        };
        let Some(client) = self.client_id() else {
            self.trusted_bots.remove(&bot);
            return gone(self, cx);
        };
        cx.spawn(async move |this, cx| {
            let removed = functions::toggle_bot_is_added_to_attachment_menu(bot, false, false, client).await;
            let _ = this.update(cx, |this, cx| match removed {
                Ok(_) => gone(this, cx),
                Err(error) => this.notify_user(tf("own_did_not_work", &[("reason", &error.message)]), cx),
            });
        })
        .detach();
    }

    /// botOpenPrivacyPolicy: a page, a command of the bot or the usual rules
    fn app_privacy(&mut self, bot: i64, window: &mut Window, cx: &mut Context<Self>) {
        let usual = |this: &mut Self, cx: &mut Context<Self>| this.open_address(t("lng_profile_bot_privacy_url"), cx);
        let Some(client) = self.client_id() else { return usual(self, cx) };
        cx.spawn_in(window, async move |this, cx| {
            let full = functions::get_user_full_info(bot, client).await;
            let info = full.ok().and_then(|enums::UserFullInfo::UserFullInfo(full)| full.bot_info);
            let _ = this.update_in(cx, |this, window, cx| match info {
                // It leads out of the program, wherever the bot says.
                Some(info) if !info.privacy_policy_url.is_empty() => {
                    this.come_forward(window, cx);
                    this.follow(crate::messages::rich::Link::Hidden(info.privacy_policy_url), window, cx)
                }
                Some(info) if info.commands.iter().any(|known| known.command.eq_ignore_ascii_case("privacy")) => {
                    this.come_forward(window, cx);
                    this.write_to(bot, window, cx);
                    this.attempt(t("own_could_not_send_the_command"), cx, async move {
                        let text = types::FormattedText { text: "/privacy".into(), entities: Vec::new() };
                        let content = types::InputMessageText { text, clear_draft: false, ..Default::default() };
                        let content = enums::InputMessageContent::InputMessageText(content);
                        functions::send_message(bot, None, None, None, content, client).await?;
                        Ok(())
                    });
                }
                _ => usual(this, cx),
            });
        })
        .detach();
    }
}

/// Nothing of this program covers the page, not even in the full screen.
fn web_area(web: &Web, content: bool) {
    let name = if content { "content_safe_area_changed" } else { "safe_area_changed" };
    web.answer(name, &json!({ "top": 0, "bottom": 0, "left": 0, "right": 0 }));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wish(name: &str, data: &str) -> Option<Wish> {
        let (name, data) = parse(&json!([name, data]).to_string())?;
        read(&name, &data)
    }

    #[test]
    fn messages_that_make_no_sense_are_dropped() {
        for bad in ["", "[1,2]", "[]", "{}", "null", r#"["a"]"#, r#"["a","b","c"]"#, r#"["a",{}]"#, "[\"a\""] {
            assert!(parse(bad).is_none(), "{bad}");
        }
        // The data of an event need not be there, and may be anything.
        assert_eq!(wish("web_app_close", ""), Some(Wish::Close));
        assert_eq!(wish("web_app_close", "{{{"), Some(Wish::Close));
        assert_eq!(wish("web_app_format_disk", "{}"), None);
        // No event makes the program stop, whatever comes with it.
        let kinds = [
            "close", "request_theme", "request_viewport", "request_safe_area", "request_content_safe_area",
            "request_fullscreen", "exit_fullscreen", "setup_closing_behavior", "setup_main_button",
            "setup_secondary_button", "setup_back_button", "setup_settings_button", "set_header_color",
            "set_background_color", "set_bottom_bar_color", "open_link", "open_tg_link", "open_popup",
            "open_scan_qr_popup", "request_write_access", "request_phone", "open_invoice",
            "read_text_from_clipboard", "invoke_custom_method", "set_emoji_status", "request_emoji_status_access",
            "request_file_download", "device_storage_save_key", "device_storage_get_key", "device_storage_clear",
            "secure_storage_save_key", "send_prepared_message", "switch_inline_query", "share_to_story",
            "data_send", "request_chat", "request_location", "add_to_home_screen",
        ];
        let long = "я".repeat(300_000);
        let values = [json!(null), json!(1), json!(-1.5), json!(true), json!([]), json!({}), json!([{}]), json!(long)];
        let keys = [
            "url", "path_full", "slug", "req_id", "method", "params", "custom_emoji_id", "duration", "file_name",
            "key", "value", "id", "query", "chat_types", "media_url", "data", "title", "message", "buttons",
            "text", "color", "color_key", "is_visible", "position",
        ];
        for kind in kinds {
            for value in &values {
                let data: serde_json::Map<String, Value> =
                    keys.iter().map(|key| (key.to_string(), value.clone())).collect();
                let name = format!("web_app_{kind}");
                read(&name, value);
                match read(&name, &Value::Object(data)) {
                    Some(Wish::Link(url)) => panic!("{kind}: a link of {} bytes", url.len()),
                    Some(Wish::File { .. } | Wish::Status { .. } | Wish::Prepared(_) | Wish::Data(_) | Wish::Popup(..)) => {
                        panic!("{kind} was taken with {}", value.to_string().chars().take(9).collect::<String>())
                    }
                    _ => {}
                }
            }
        }
    }

    #[test]
    fn links_and_files_are_only_the_right_ones() {
        assert_eq!(wish("web_app_open_link", r#"{"url":"https://a.b"}"#), Some(Wish::Link("https://a.b".into())));
        assert_eq!(
            wish("web_app_open_tg_link", r#"{"path_full":"/durov"}"#),
            Some(Wish::Link("https://t.me/durov".into()))
        );
        // Not another host with a longer name
        assert_eq!(wish("web_app_open_tg_link", r#"{"path_full":".evil.com/x"}"#), None);
        assert_eq!(wish("web_app_open_tg_link", r#"{"path_full":"@evil.com/x"}"#), None);
        let file = |url: &str| wish("web_app_request_file_download", &json!({ "url": url, "file_name": "../a.exe" }).to_string());
        assert_eq!(
            file("https://a.b/c"),
            Some(Wish::File { url: "https://a.b/c".into(), name: "a.exe".into() })
        );
        for url in ["http://a.b/c", "file:///C:/x", "", "about:blank/x"] {
            assert!(matches!(file(url), Some(Wish::No("file_download_requested", _))), "{url}");
        }
    }

    #[test]
    fn a_question_of_a_page_has_words_and_known_buttons() {
        let ask = |data: Value| read("web_app_open_popup", &data);
        let button = |kind: &str| json!({ "id": kind, "type": kind, "text": "Да" });
        let Some(Wish::Popup(asked, ids)) =
            ask(json!({ "title": "a", "message": "b", "buttons": [button("cancel"), button("destructive")] }))
        else {
            panic!("a good question")
        };
        // The last button is the main one.
        assert_eq!(asked.buttons, [("Да".to_string(), true), (t("lng_cancel").to_string(), false)]);
        assert_eq!(ids, ["destructive", "cancel"]);
        assert!(ask(json!({ "message": "", "buttons": [button("ok")] })).is_none());
        assert!(ask(json!({ "message": "b", "buttons": [] })).is_none());
        assert!(ask(json!({ "message": "b", "buttons": [button("format")] })).is_none());
        assert!(ask(json!({ "message": "b", "buttons": vec![button("ok"); 4] })).is_none());
        assert!(ask(json!({ "message": "b", "buttons": [{ "type": "default" }] })).is_none());
    }

    #[test]
    fn requests_are_read_with_their_numbers() {
        assert_eq!(wish("web_app_read_text_from_clipboard", r#"{"req_id":"7"}"#), Some(Wish::Paste("7".into())));
        assert_eq!(wish("web_app_read_text_from_clipboard", "{}"), None);
        assert_eq!(
            wish("web_app_set_emoji_status", r#"{"custom_emoji_id":"5","duration":60}"#),
            Some(Wish::Status { emoji: 5, lasts: 60 })
        );
        let no = |error: &str| Some(Wish::No("emoji_status_failed", json!({ "error": error })));
        assert_eq!(wish("web_app_set_emoji_status", r#"{"custom_emoji_id":"x"}"#), no("SUGGESTED_EMOJI_INVALID"));
        assert_eq!(wish("web_app_set_emoji_status", r#"{"custom_emoji_id":"5","duration":-1}"#), no("DURATION_INVALID"));
        let keep = |data| wish("web_app_device_storage_save_key", data);
        let failed = |error: &str| Some(Wish::No("device_storage_failed", json!({ "req_id": "1", "error": error })));
        assert_eq!(keep(r#"{"req_id":"1","value":"v"}"#), failed("KEY_INVALID"));
        assert_eq!(keep(r#"{"req_id":"1","key":"k","value":5}"#), failed("VALUE_INVALID"));
        assert_eq!(
            keep(r#"{"req_id":"1","key":"k","value":null}"#),
            Some(Wish::Keep { id: "1".into(), key: "k".into(), value: None })
        );
        let Some(Wish::Inline { to: Some(types), .. }) =
            wish("web_app_switch_inline_query", r#"{"query":"a","chat_types":["users","x"]}"#)
        else {
            panic!("a choice")
        };
        assert!(types.allow_user_chats && !types.allow_group_chats);
        assert!(matches!(
            wish("web_app_switch_inline_query", r#"{"query":"a"}"#),
            Some(Wish::Inline { to: None, .. })
        ));
    }

    #[test]
    fn a_no_is_told_to_the_page() {
        assert_eq!(Asked::Phone.no(), Some(("phone_requested", json!({ "status": "cancelled" }))));
        assert_eq!(Asked::Popup(Vec::new()).no(), Some(("popup_closed", Value::Null)));
        assert_eq!(Asked::Close.no(), None);
    }
}
