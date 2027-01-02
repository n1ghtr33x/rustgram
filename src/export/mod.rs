//! Saving a chat, or everything that Telegram keeps about the user, to a
//! folder: export/** of Telegram Desktop. `names.rs` cleans the names that
//! other people have chosen, `page.rs` makes the pages for a browser and
//! `json.rs` the file for programs, `paper.rs` is the folder, `pile.rs` holds
//! what was read until it is written, `run.rs` asks Telegram, and here are the
//! choice, the progress and the line over the chat.
//!
//! Telegram Desktop opens a takeout session first (account.initTakeoutSession),
//! which TDLib does not have. So there is no wait for a day and no request on
//! the other devices, and what only such a session gives is not here: the chats
//! that the user has left, the "other data" and the dates of contacts.

mod json;
mod names;
pub mod page;
mod paper;
mod pile;
mod run;

use crate::{
    kit::{
        boxes::{Dialog, checkbox, label},
        lang::{say, t, tf},
        theme::c,
        toggles::radio,
    },
    messages::dates::{FIRST, Page as Days, date_name},
    settings::window::slider_of,
    telegram::model,
    ui::{Rustgram, key_stop, list_room},
};
use gpui::{AnyElement, Context, Div, FontWeight, PathPromptOptions, SharedString, Stateful, Window, div, prelude::*, px};
use run::{Buttons, Done, Fail, Job, Row};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex, PoisonError},
    time::Duration,
};

/// exportTopBarHeight is that of the player
pub const BAR: f32 = 35.;
/// kShowSkipFileTimeout
const SKIP_AFTER: Duration = Duration::from_secs(5);
/// What is around the list of the box: the title and the buttons
const AROUND: f32 = 150.;
/// exportPanelSize
const HIGH: f32 = 420.;

/// What is saved
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum What {
    #[default]
    Account,
    Chat {
        chat: i64,
        topic: Option<i32>,
    },
}

/// Output::Format
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Format {
    #[default]
    Html,
    Json,
    Both,
}

/// What of it: export_settings.h
#[derive(Clone, Debug, PartialEq)]
pub struct Take {
    info: bool,
    contacts: bool,
    stories: bool,
    music: bool,
    sessions: bool,
    /// Personal chats, bots, private groups and channels, public ones
    chats: [bool; 6],
    /// Of which of them only the messages of the user
    mine: [bool; 6],
    /// Photos, videos, voice messages, video messages, stickers, GIFs, files
    media: [bool; 7],
    /// How far the slider is, from 1 to 100
    limit: u8,
    /// The days between which it was written
    from: Option<i64>,
    till: Option<i64>,
    format: Format,
    place: Option<PathBuf>,
}

/// DefaultTypes, DefaultFullChats and MediaSettings
impl Default for Take {
    fn default() -> Self {
        Self {
            info: true,
            contacts: true,
            stories: true,
            music: true,
            sessions: false,
            chats: [true, false, true, false, false, false],
            mine: [false, false, true, true, true, true],
            media: [true, false, false, false, false, false, false],
            limit: 8,
            from: None,
            till: None,
            format: Format::Html,
            place: None,
        }
    }
}

/// SizeLimitByIndex, in megabytes
fn megabytes(at: u8) -> u64 {
    let at = u64::from(at.clamp(1, 100));
    match at {
        ..=10 => at,
        11..=30 => 10 + 2 * (at - 10),
        31..=40 => 50 + 5 * (at - 30),
        41..=60 => 100 + 10 * (at - 40),
        61..=70 => 300 + 20 * (at - 60),
        71..=80 => 500 + 50 * (at - 70),
        81..=90 => 1000 + 100 * (at - 80),
        _ => 2000 + 200 * (at - 90),
    }
}

impl Take {
    fn bytes(&self) -> u64 {
        megabytes(self.limit) << 20
    }

    /// Everybody can read the public ones, so there only what the user wrote
    /// is theirs.
    fn is_mine(&self, kind: usize) -> bool {
        self.mine[kind] || kind >= 4
    }

    fn is_empty(&self) -> bool {
        ![self.info, self.contacts, self.stories, self.music, self.sessions].contains(&true) && !self.chats.contains(&true)
    }
}

/// What the box shows while nothing goes on
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Page {
    #[default]
    Main,
    From,
    Till,
    /// Whether the work shall really end
    Sure,
}

/// How it has ended, and where it lies
#[derive(Clone, Debug)]
enum End {
    Done(Done, PathBuf),
    Broken(String, PathBuf),
}

#[derive(Default)]
pub struct Export {
    what: What,
    take: Take,
    page: Page,
    /// The month that the calendar shows
    pub month: (i64, u32),
    running: Option<Buttons>,
    rows: Vec<Row>,
    /// The file takes long, so it may be left out.
    may_skip: bool,
    end: Option<End>,
}

impl Export {
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// The box was closed: how it has ended is known now.
    pub fn closed(&mut self) {
        self.end = None;
        self.page = Page::Main;
    }
}

/// What the user is told when it did not work
fn words_of(fail: &Fail) -> String {
    match fail {
        Fail::Stopped => t("own_the_export_was_stopped").into(),
        Fail::Protected => t("own_copying_is_not_allowed").into(),
        Fail::Disk(error) if matches!(error.kind(), std::io::ErrorKind::StorageFull | std::io::ErrorKind::QuotaExceeded) => {
            t("own_export_full").into()
        }
        Fail::Disk(error) => say("own_export_disk", &[("message", error)]),
        Fail::Telegram(error) => say("own_export_refused", &[("message", &error.message)]),
    }
}

/// exportHeaderLabel
fn header(text: &str) -> Div {
    div().pt(px(20.)).pb(px(1.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD).child(text.to_string())
}

fn quiet(text: impl Into<SharedString>) -> Div {
    div().text_color(c("windowSubTextFg")).child(text.into())
}

fn link(id: &'static str, text: impl Into<SharedString>) -> Stateful<Div> {
    let link = div().id(id).rounded(px(4.)).cursor_pointer().text_color(c("windowActiveTextFg")).hover(|s| s.underline());
    key_stop(link, "windowBgOver").child(text.into())
}

/// exportProgressWidth and its two colours
fn line(part: f32, high: f32) -> Div {
    div().w_full().h(px(high)).bg(c("mediaPlayerInactiveFg")).child(
        div().h_full().w(gpui::relative(part.clamp(0., 1.))).bg(c("mediaPlayerActiveFg")),
    )
}

impl Rustgram {
    /// PeerData::canExportChatHistory
    pub fn may_export(&self, chat: i64) -> bool {
        self.chat(chat).is_some_and(|chat| chat.secret.is_none() && !chat.protected)
    }

    /// Opens the box. While something is being saved it shows that.
    pub fn export_ask(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) {
        if !self.export.is_running() {
            if self.export.what != what {
                // The days of one chat say nothing about another one.
                (self.export.take.from, self.export.take.till) = (None, None);
            }
            (self.export.what, self.export.end) = (what, None);
        }
        self.export.page = Page::Main;
        self.ask(Dialog::Export, window, cx);
    }

    /// From a page inside of the box back to the first one
    pub fn export_back(&mut self) -> bool {
        let inside = matches!(self.dialog, Some(Dialog::Export)) && self.export.page != Page::Main;
        if inside {
            self.export.page = Page::Main;
        }
        inside
    }

    /// What the other button says. `acts` when there is a main one.
    pub fn export_refusal(&self, acts: bool) -> &'static str {
        let export = &self.export;
        match export.page {
            Page::From | Page::Till => t("lng_go_back"),
            Page::Sure => t("lng_cancel"),
            Page::Main if acts && !export.is_running() && export.end.is_none() => t("lng_cancel"),
            Page::Main => t("lng_close"),
        }
    }

    pub fn export_day(&mut self, day: Option<i64>, cx: &mut Context<Self>) {
        let take = &mut self.export.take;
        match self.export.page {
            Page::From => take.from = day,
            Page::Till => take.till = day,
            _ => return,
        }
        // The first day is never after the last one.
        if let (Some(from), Some(till)) = (take.from, take.till)
            && from > till
        {
            (take.from, take.till) = (Some(till), Some(from));
        }
        self.export.page = Page::Main;
        cx.notify();
    }

    /// The main button of the box
    pub fn export_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(End::Done(_, place) | End::Broken(_, place)) = self.export.end.clone() {
            crate::app::files::reveal(&place, cx);
            return self.close_dialog(window, cx);
        }
        if let Some(running) = &self.export.running {
            if self.export.page == Page::Sure {
                running.stop.set(true);
                self.export.page = Page::Main;
            } else {
                self.export.page = Page::Sure;
            }
            return cx.notify();
        }
        if self.export.page != Page::Main || self.export_has_nothing() {
            return;
        }
        match self.export.take.place.clone() {
            Some(place) => self.export_start(place, cx),
            // Made-up chats write only where the tests do.
            None if self.td.is_none() => self.export_start(crate::media::attach::outgoing(), cx),
            None => self.export_choose(true, cx),
        }
    }

    fn export_has_nothing(&self) -> bool {
        self.export.what == What::Account && self.export.take.is_empty()
    }

    /// Asks for the folder. Nothing is ever written anywhere else.
    fn export_choose(&mut self, start: bool, cx: &mut Context<Self>) {
        if self.td.is_none() {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("lng_export_folder").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(place) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.export.take.place = Some(place.clone());
                    if start {
                        this.export_start(place, cx);
                    }
                    cx.notify();
                });
            }
        })
        .detach();
    }

    fn export_start(&mut self, place: PathBuf, cx: &mut Context<Self>) {
        if self.export.is_running() {
            return;
        }
        let Export { what, take, .. } = &self.export;
        let (what, take) = (*what, take.clone());
        let buttons = Buttons::default();
        self.export.running = Some(buttons.clone());
        self.export.rows = Vec::new();
        self.export.end = None;
        cx.notify();
        let client = self.td.as_ref().map(|td| td.client);
        let single = what != What::Account;
        let name = if single { "ChatExport" } else { "DataExport" };
        let name = format!("{name}_{}", &json::date(model::now())[..10]);
        cx.spawn(async move |this, cx| {
            let (html, as_json) = (take.format != Format::Json, take.format != Format::Html);
            let (at, demo) = (place.clone(), client.is_none());
            let begun = cx.background_executor().spawn(async move {
                if demo {
                    std::fs::create_dir_all(&at)?;
                }
                paper::Paper::begin(&at, &name, html, as_json, single)
            });
            let end = match begun.await {
                Err(error) => End::Broken(words_of(&error.into()), place),
                Ok(paper) => {
                    let root = paper.root().to_path_buf();
                    let paper = Arc::new(Mutex::new(paper));
                    let mut job =
                        Job { this: this.clone(), cx: cx.clone(), client, take, buttons, paper: paper.clone(), done: Done::default() };
                    let mut result = job.run(what).await;
                    let done = std::mem::take(&mut job.done);
                    drop(job);
                    let whole = result.is_ok();
                    // Everything that was written is over by now, so nobody else has it.
                    if let Some(paper) = Arc::into_inner(paper) {
                        let paper = paper.into_inner().unwrap_or_else(PoisonError::into_inner);
                        let closed = cx.background_executor().spawn(async move { paper.finish(whole) }).await;
                        result = result.and(closed.map_err(Fail::Disk));
                    }
                    match result {
                        Ok(()) => End::Done(done, root),
                        Err(fail) => {
                            eprintln!("export: {fail:?}");
                            End::Broken(words_of(&fail), root)
                        }
                    }
                }
            };
            let _ = this.update(cx, |this, cx| this.export_over(end, cx));
        })
        .detach();
    }

    fn export_over(&mut self, end: End, cx: &mut Context<Self>) {
        self.export.running = None;
        self.export.may_skip = false;
        self.export.page = Page::Main;
        if !matches!(self.dialog, Some(Dialog::Export)) {
            // The line over the chat stays until somebody looks at it.
            let words = match &end {
                End::Done(..) => t("lng_export_finished").to_string(),
                End::Broken(words, _) => words.clone(),
            };
            self.notify_user(words, cx);
        }
        self.export.end = Some(end);
        cx.notify();
    }

    fn export_name(&self, what: What) -> String {
        match what {
            What::Account => t("lng_export_progress_title").into(),
            What::Chat { chat, topic } => topic
                .and_then(|id| self.forums.topic(chat, id))
                .map_or_else(|| self.chat_name(chat), |topic| topic.name.clone()),
        }
    }

    /// Its title, what it shows, its main button and the colour of that
    pub fn export_box(&self, scale: f32, cx: &mut Context<Self>) -> (&'static str, Div, &'static str, &'static str) {
        let export = &self.export;
        if let Some(end) = &export.end {
            let title = match end {
                End::Done(..) => t("lng_export_title"),
                End::Broken(..) => t("own_export_broken"),
            };
            return (title, export_ended(end), t("lng_export_done"), "lightButtonFg");
        }
        if export.is_running() {
            return match export.page {
                Page::Sure => (t("lng_export_title"), label(t("lng_export_sure_stop")), t("lng_export_stop"), "attentionButtonFg"),
                _ => (t("lng_export_progress_title"), self.export_progress(cx), t("lng_export_stop"), "attentionButtonFg"),
            };
        }
        let title = match export.what {
            What::Account => t("lng_export_title"),
            What::Chat { topic: None, .. } => t("lng_export_header_chats"),
            What::Chat { .. } => t("lng_export_header_topic"),
        };
        let action = if self.export_has_nothing() { "" } else { t("lng_export_start") };
        match export.page {
            Page::From | Page::Till => (title, self.export_calendar(scale, cx), "", "lightButtonFg"),
            _ => (title, self.export_settings(scale, cx), action, "lightButtonFg"),
        }
    }

    fn export_calendar(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let first = self.export.page == Page::From;
        let take = &self.export.take;
        let chosen = if first { take.from } else { take.till };
        let days = (model::days(FIRST.0, FIRST.1, 1), model::day(model::now()));
        let reset = t(if first { "lng_export_from_beginning" } else { "lng_export_till_end" });
        self.calendar(Days { shown: self.export.month, days }, chosen.unwrap_or(i64::MIN), None, scale, cx).child(
            div().w_full().child(link("export-reset", reset).on_click(cx.listener(|this, _, _, cx| this.export_day(None, cx)))),
        )
    }

    /// SettingsWidget
    fn export_settings(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        type Flag = fn(&mut Take) -> &mut bool;
        let take = &self.export.take;
        let all = self.export.what == What::Account;
        let check = |id: &'static str, words: &'static str, on: bool, flag: Box<dyn Fn(&mut Take) -> &mut bool>, cx: &mut Context<Self>| {
            checkbox(id, t(words).into(), on, scale).mt(px(16.)).on_click(cx.listener(move |this, _, _, cx| {
                let on = flag(&mut this.export.take);
                *on = !*on;
                cx.notify();
            }))
        };
        let mut list: Vec<AnyElement> = Vec::new();
        if all {
            let parts: [(&'static str, &'static str, &'static str, bool, Flag); 4] = [
                ("export-info", "lng_export_option_info", "lng_export_option_info_about", take.info, |take| &mut take.info),
                ("export-contacts", "lng_export_option_contacts", "lng_export_option_contacts_about", take.contacts, |take| &mut take.contacts),
                ("export-stories", "lng_export_option_stories", "lng_export_option_stories_about", take.stories, |take| &mut take.stories),
                ("export-music", "lng_export_option_profile_music", "lng_export_option_profile_music_about", take.music, |take| &mut take.music),
            ];
            for (id, words, about, on, flag) in parts {
                list.push(check(id, words, on, Box::new(flag), cx).into_any_element());
                list.push(quiet(t(about)).pt(px(6.)).into_any_element());
            }
            list.push(header(t("lng_export_header_chats")).into_any_element());
            let kinds = [
                ("export-people", "lng_export_option_personal_chats", ""),
                ("export-bots", "lng_export_option_bot_chats", ""),
                ("export-groups", "lng_export_option_private_groups", "export-groups-mine"),
                ("export-channels", "lng_export_option_private_channels", "export-channels-mine"),
                ("export-open-groups", "lng_export_option_public_groups", "export-open-groups-mine"),
                ("export-open-channels", "lng_export_option_public_channels", "export-open-channels-mine"),
            ];
            for (at, (id, words, mine)) in kinds.into_iter().enumerate() {
                let on = take.chats[at];
                list.push(check(id, words, on, Box::new(move |take| &mut take.chats[at]), cx).into_any_element());
                if on && !mine.is_empty() {
                    let row = if at < 4 {
                        check(mine, "lng_export_option_only_my", take.mine[at], Box::new(move |take| &mut take.mine[at]), cx)
                    } else {
                        // Nothing else of a public one can be taken.
                        checkbox(mine, t("lng_export_option_only_my").into(), true, scale).mt(px(16.)).opacity(0.5).cursor_default()
                    };
                    list.push(row.ml(px(34.)).into_any_element());
                }
            }
        }
        list.push(self.export_days(cx).pt(px(if all { 20. } else { 4. })).into_any_element());
        list.push(header(t("lng_export_header_media")).into_any_element());
        let media = [
            ("export-photos", "lng_export_option_photos"),
            ("export-films", "lng_export_option_video_files"),
            ("export-voices", "lng_export_option_voice_messages"),
            ("export-circles", "lng_export_option_video_messages"),
            ("export-stickers", "lng_export_option_stickers"),
            ("export-gifs", "lng_export_option_gifs"),
            ("export-files", "lng_export_option_files"),
        ];
        for (at, (id, words)) in media.into_iter().enumerate() {
            list.push(check(id, words, take.media[at], Box::new(move |take| &mut take.media[at]), cx).into_any_element());
        }
        let size = format!("{} {}", megabytes(take.limit), t("lng_size_megabytes"));
        let move_limit = cx.listener(|this, (part, _): &(f32, bool), _, cx| {
            this.export.take.limit = (part * 99.).round() as u8 + 1;
            cx.notify();
        });
        list.push(div().pt(px(18.)).pb(px(4.)).child(tf("lng_export_option_size_limit", &[("size", &size)])).into_any_element());
        list.push(slider_of("export-limit", f32::from(take.limit - 1) / 99., 99, move_limit).into_any_element());
        if all {
            list.push(header(t("lng_export_header_other")).into_any_element());
            list.push(check("export-sessions", "lng_export_option_sessions", take.sessions, Box::new(|take| &mut take.sessions), cx).into_any_element());
            list.push(quiet(t("lng_export_option_sessions_about")).pt(px(6.)).into_any_element());
        }
        list.push(header(t("lng_export_header_format")).into_any_element());
        let place = match &take.place {
            Some(place) => tf("lng_export_option_location", &[("path", &place.to_string_lossy())]),
            None => t("lng_export_folder").into(),
        };
        list.push(
            div()
                .pt(px(8.))
                .child(link("export-place", place).on_click(cx.listener(|this, _, _, cx| this.export_choose(false, cx))))
                .into_any_element(),
        );
        let formats = [
            ("export-html", "lng_export_option_html", Format::Html),
            ("export-json", "lng_export_option_json", Format::Json),
            ("export-both", "lng_export_option_html_and_json", Format::Both),
        ];
        for (id, words, format) in formats {
            let row = div().id(id).mt(px(16.)).rounded(px(4.)).flex().items_center().gap(px(12.)).cursor_pointer();
            list.push(
                key_stop(row, "windowBgOver")
                    .child(radio(format!("{id}-mark"), take.format == format))
                    .child(t(words))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.export.take.format = format;
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        let list = div().id("export").max_h(px(list_room(AROUND, HIGH))).overflow_y_scroll().pb(px(8.)).children(list);
        // The bar stands at the edge of the box.
        div().mr(px(-24.)).child(crate::kit::scroll::scrolled("export-scroll", list.pr(px(24.)), |bar| bar.solid().edges()))
    }

    /// addLimitsLabel: the two days are links in its words
    fn export_days(&self, cx: &mut Context<Self>) -> Div {
        let take = &self.export.take;
        let day = |id: &'static str, page: Page, day: Option<i64>, none: &'static str, cx: &mut Context<Self>| {
            let words = day.map_or_else(|| t(none).to_string(), date_name);
            link(id, words).on_click(cx.listener(move |this, _, _, cx| {
                let (year, month, _) = model::civil(day.unwrap_or_else(|| model::day(model::now())));
                (this.export.page, this.export.month) = (page, (year, month));
                cx.notify();
            }))
        };
        let mut from = Some(day("export-from", Page::From, take.from, "lng_export_beginning", cx));
        let mut till = Some(day("export-till", Page::Till, take.till, "lng_export_end", cx));
        let words = tf("lng_export_limits", &[("from", "\u{1}"), ("till", "\u{2}")]);
        // The words between the links bring their own spaces, which a line of
        // its own would lose at its end.
        let plain = |words: &str| (!words.is_empty()).then(|| div().child(words.replace(' ', "\u{a0}")));
        let mut row = div().flex().flex_wrap();
        let mut rest = words.as_str();
        while let Some(at) = rest.find(['\u{1}', '\u{2}']) {
            let (before, after) = rest.split_at(at);
            let first = after.starts_with('\u{1}');
            row = row.children(plain(before)).children(if first { from.take() } else { till.take() });
            rest = &after[1..];
        }
        row.children(plain(rest))
    }

    /// ProgressWidget
    fn export_progress(&self, cx: &mut Context<Self>) -> Div {
        let export = &self.export;
        let rows = export.rows.iter().map(|row| {
            div()
                .h(px(30.)) // exportProgressRowHeight
                .mb(px(10.))
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(12.))
                        .child(div().min_w_0().truncate().font_weight(FontWeight::SEMIBOLD).child(crate::kit::emoji::text(&row.label)))
                        .child(quiet(row.info.clone()).flex_none()),
                )
                .child(line(row.part, 3.))
        });
        let name = self.export_name(export.what);
        div()
            .child(quiet(if export.what == What::Account { t("lng_export_progress").to_string() } else { name }).pb(px(16.)))
            // Three lines at most, and the box keeps its height.
            .child(div().min_h(px(3. * 40.)).children(rows))
            .children(self.link.as_ref().map(|(words, _)| quiet(*words).pb(px(6.))))
            .child(div().h(px(22.)).when(export.may_skip, |el| {
                el.child(link("export-skip", t("lng_export_skip_file")).on_click(cx.listener(|this, _, _, cx| {
                    if let Some(running) = &this.export.running {
                        running.skip.set(true);
                    }
                    this.export.may_skip = false;
                    cx.notify();
                })))
            }))
            .when(export.what != What::Account, |el| el.child(quiet(t("lng_export_progress"))))
    }

    /// TopBar: what goes on while the box is closed. A press brings it back.
    pub fn export_bar(&self, width: f32, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let export = &self.export;
        let (words, info, part) = match (&export.end, export.is_running()) {
            (Some(End::Done(..)), _) => (t("lng_export_finished").to_string(), String::new(), 1.),
            (Some(End::Broken(words, _)), _) => (words.clone(), String::new(), 0.),
            (None, false) => return None,
            (None, true) => {
                // ContentFromState: the line that says most about it
                let whole = export.rows.first().map_or(0., |row| row.part);
                let row = export.rows.last().cloned().unwrap_or_default();
                let part = if export.what == What::Account { whole } else { row.part };
                (self.export_name(export.what), format!(" – {} {}", row.label, row.info), part)
            }
        };
        Some(
            div()
                .id("export-bar")
                .relative()
                .flex_none()
                .w_full()
                .h(px(BAR))
                .px(px(18.)) // exportTopBarLabelPosition
                .flex()
                .items_center()
                .cursor_pointer()
                .bg(c("mediaPlayerBg"))
                .border_b_1()
                .border_color(c("shadowFg"))
                .child(div().flex_none().max_w(px(width / 2.)).truncate().font_weight(FontWeight::SEMIBOLD).child(crate::kit::emoji::text(&words)))
                .child(div().min_w_0().truncate().child(crate::kit::emoji::text(&info)))
                .child(line(part, 2.).absolute().left_0().bottom(px(-1.)))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.export.page = Page::Main;
                    this.ask(Dialog::Export, window, cx)
                })),
        )
    }
}

/// DoneWidget, and the same for what was broken off
fn export_ended(end: &End) -> Div {
    match end {
        End::Done(done, place) => {
            let total = [
                tf("lng_export_total_amount", &[("amount", &done.files.to_string())]),
                tf("lng_export_total_size", &[("size", &model::file_size(done.bytes as i64))]),
            ];
            let lost = (done.lost > 0).then(|| say("own_export_files_lost", &[("count", &done.lost)]));
            let missed = (!done.missed.is_empty()).then(|| {
                // A long list would be higher than the window.
                let names = done.missed.iter().take(10).cloned().collect::<Vec<_>>().join(", ");
                let rest = done.missed.len().saturating_sub(10);
                say("own_export_chats_lost", &[("names", &if rest > 0 { format!("{names} +{rest}") } else { names })])
            });
            div()
                .child(label(t("lng_export_finished")).font_weight(FontWeight::SEMIBOLD))
                .children(total.map(|text| label(&text)))
                .children([lost, missed].into_iter().flatten().map(|text| label(&text).pt(px(8.)).text_color(c("attentionButtonFg"))))
                .child(quiet(place.to_string_lossy().into_owned()).pt(px(12.)))
        }
        End::Broken(words, place) => div()
            .child(label(words))
            .child(label(t("own_export_rest")).pt(px(8.)))
            .child(quiet(place.to_string_lossy().into_owned()).pt(px(12.))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_slider_goes_from_one_to_four_thousand() {
        let all: Vec<u64> = (1..=100).map(megabytes).collect();
        assert!(all.is_sorted_by(|a, b| a < b));
        assert_eq!((all[0], all[7], all[9], all[39], all[99]), (1, 8, 10, 100, 4000));
        assert_eq!((megabytes(0), megabytes(255)), (1, 4000));
    }

    #[test]
    fn of_public_chats_only_ones_own_words_are_taken() {
        let take = Take { mine: [false; 6], ..Take::default() };
        assert_eq!([0, 1, 2, 3, 4, 5].map(|kind| take.is_mine(kind)), [false, false, false, false, true, true]);
        assert!(!take.is_empty());
        let none = Take { info: false, contacts: false, stories: false, music: false, chats: [false; 6], ..take };
        assert!(none.is_empty());
    }

    #[test]
    fn every_end_has_its_words() {
        use std::io::{Error, ErrorKind};
        let telegram = tdlib_rs::types::Error { code: 500, message: "Request aborted".into() };
        let fails = [Fail::Stopped, Fail::Protected, Error::from(ErrorKind::StorageFull).into(), Error::other("x").into(), Fail::Telegram(telegram)];
        let words: Vec<String> = fails.iter().map(words_of).collect();
        let different: std::collections::HashSet<&String> = words.iter().collect();
        assert_eq!(different.len(), words.len());
        assert!(words[4].contains("Request aborted"));
    }
}
