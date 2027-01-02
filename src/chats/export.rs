//! Saves a whole chat as pages for the browser, with its files next to them.

use crate::kit::lang::{say, t};
use crate::{
    kit::boxes::{Dialog, checkbox},
    telegram::model::{self, Card, CardKind, MediaKind, Message, ReactionKind},
    messages::rich::{Entity, Kind, Link},
    kit::theme::c,
    ui::Rustgram,
};
use gpui::{Context, Div, PathPromptOptions, div, prelude::*, px};
use std::{
    cell::Cell,
    collections::HashMap,
    fmt::Write as _,
    fs, io,
    path::{Path, PathBuf},
    rc::Rc,
    time::Duration,
};
use tdlib_rs::{enums, functions, types};

/// Browsers get slow with longer pages.
const PAGE: usize = 1000;
/// Megabytes; zero means that the size does not matter.
const LIMITS: [(i64, &str); 4] = [(10, "own_10_mb"), (100, "own_100_mb"), (1000, "own_1_gb"), (0, "own_any")];

/// What goes along with the text
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Take {
    photos: bool,
    films: bool,
    voices: bool,
    files: bool,
    limit: i64,
}

impl Default for Take {
    fn default() -> Self {
        Self { photos: true, films: false, voices: true, files: false, limit: 100 }
    }
}

struct Running {
    chat: i64,
    words: String,
    stop: Rc<Cell<bool>>,
}

#[derive(Default)]
pub struct Export {
    take: Take,
    running: Option<Running>,
}

impl Export {
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }
}

/// The file of a message, if it is wanted
struct Wanted {
    file: i32,
    folder: &'static str,
    /// Its own name, otherwise the name on the disk gives the ending
    name: Option<String>,
}

fn wanted(message: &Message, take: Take) -> Option<Wanted> {
    if message.vanishes {
        return None;
    }
    if let Some(media) = &message.media {
        let clip = media.clip.as_ref().map(|clip| clip.file);
        let (on, file, folder) = match media.kind {
            MediaKind::Photo => {
                (take.photos, if media.full != 0 { media.full } else { media.file }, "photos")
            }
            MediaKind::Video | MediaKind::Gif | MediaKind::Circle => (take.films, clip?, "videos"),
            MediaKind::Sticker => return None,
        };
        return (on && file != 0).then_some(Wanted { file, folder, name: None });
    }
    let Card { file, kind, .. } = message.card.as_ref()?;
    let (on, folder, name) = match kind {
        CardKind::Voice { .. } => (take.voices, "voices", None),
        CardKind::Document { name, .. } => (take.files, "files", Some(name.clone())),
        CardKind::Song { name, .. } => (take.files, "files", Some(name.clone())),
        _ => return None,
    };
    (on && *file != 0).then_some(Wanted { file: *file, folder, name })
}

/// A name that Windows and links accept
fn plain(name: &str) -> String {
    let bad = |ch: char| ch.is_control() || "<>:\"/\\|?*#%&".contains(ch);
    let name: String = name.chars().map(|ch| if bad(ch) { '_' } else { ch }).take(80).collect();
    name.trim_matches([' ', '.']).to_string()
}

/// `123_name.ext`; the number keeps apart files with the same name.
fn file_name(id: i64, own: Option<&str>, disk: &Path) -> String {
    let end = disk.extension().map(|end| plain(&end.to_string_lossy()));
    let end = end.filter(|end| !end.is_empty()).map(|end| format!(".{end}")).unwrap_or_default();
    // The numbers of messages are multiples of 2^20 on the server.
    let id = if id % (1 << 20) == 0 { id >> 20 } else { id };
    match own.map(plain).filter(|own| !own.is_empty()) {
        Some(own) => {
            let stem = own.strip_suffix(&end).filter(|_| !end.is_empty()).unwrap_or(&own);
            format!("{id}_{stem}{end}")
        }
        None => format!("{id}{end}"),
    }
}

fn escape(text: &str) -> String {
    let mut safe = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '&' => safe.push_str("&amp;"),
            '<' => safe.push_str("&lt;"),
            '>' => safe.push_str("&gt;"),
            '"' => safe.push_str("&quot;"),
            ch => safe.push(ch),
        }
    }
    safe
}

/// Where a link in a message leads. Anything but the usual schemes would be a trap.
fn address(link: &Link) -> Option<String> {
    Some(match link {
        Link::Url(url) | Link::Hidden(url) => {
            let low = url.to_lowercase();
            match ["http://", "https://", "tg://"].iter().any(|scheme| low.starts_with(scheme)) {
                true => url.clone(),
                false if low.contains("://") => return None,
                false => format!("http://{url}"),
            }
        }
        Link::Mention(name) => format!("https://t.me/{}", name.trim_start_matches('@')),
        Link::Email(mail) => format!("mailto:{mail}"),
        Link::Phone(phone) => format!("tel:{phone}"),
        Link::User(_) | Link::Tag(_) | Link::Command(_) | Link::Time(_) => return None,
    })
}

fn tag(kind: &Kind) -> Option<(String, &'static str)> {
    Some(match kind {
        Kind::Bold => ("<b>".into(), "</b>"),
        Kind::Italic => ("<i>".into(), "</i>"),
        Kind::Underline => ("<u>".into(), "</u>"),
        Kind::Strike => ("<s>".into(), "</s>"),
        Kind::Spoiler => ("<span class=\"spoiler\">".into(), "</span>"),
        Kind::Code => ("<code>".into(), "</code>"),
        Kind::Pre(_) => ("<pre>".into(), "</pre>"),
        Kind::Quote(_) => ("<blockquote>".into(), "</blockquote>"),
        Kind::Link(link) => (format!("<a href=\"{}\">", escape(&address(link)?)), "</a>"),
        Kind::Custom(_) => return None,
    })
}

/// The text with its look. Blocks go around everything else.
fn markup(text: &str, entities: &[Entity]) -> String {
    let block = |entity: &&Entity| matches!(entity.kind, Kind::Pre(_) | Kind::Quote(_));
    let mut blocks: Vec<&Entity> = entities.iter().filter(block).collect();
    blocks.sort_by_key(|entity| entity.range.start);
    let mut html = String::new();
    let mut at = 0;
    for entity in blocks {
        let (from, to) = (entity.range.start.max(at), entity.range.end.min(text.len()));
        if from >= to {
            continue;
        }
        inline(text, at, from, entities, &mut html);
        let (open, close) = tag(&entity.kind).unwrap_or_default();
        html.push_str(&open);
        inline(text, from, to, entities, &mut html);
        html.push_str(close);
        at = to;
        // The block ends its line itself.
        if text.get(at..).is_some_and(|rest| rest.starts_with('\n')) {
            at += 1;
        }
    }
    inline(text, at, text.len(), entities, &mut html);
    html
}

fn inline(text: &str, from: usize, to: usize, entities: &[Entity], html: &mut String) {
    let inside = |entity: &&Entity| {
        !matches!(entity.kind, Kind::Pre(_) | Kind::Quote(_))
            && entity.range.start < to
            && entity.range.end > from
    };
    let inside: Vec<&Entity> = entities.iter().filter(inside).collect();
    let mut cuts = vec![from, to];
    for entity in &inside {
        cuts.extend([entity.range.start.clamp(from, to), entity.range.end.clamp(from, to)]);
    }
    cuts.sort_unstable();
    cuts.dedup();
    for part in cuts.windows(2) {
        let Some(piece) = text.get(part[0]..part[1]) else { continue };
        let around = inside
            .iter()
            .filter(|entity| entity.range.start <= part[0] && entity.range.end >= part[1])
            .filter_map(|entity| tag(&entity.kind));
        let around: Vec<_> = around.collect();
        around.iter().for_each(|(open, _)| html.push_str(open));
        html.push_str(&escape(piece));
        around.iter().rev().for_each(|(_, close)| html.push_str(close));
    }
}

fn page_name(page: usize) -> String {
    if page == 0 { "messages.html".into() } else { format!("messages{}.html", page + 1) }
}

const STYLE: &str = "body{margin:0;background:#262624;color:#f5f4ef;font:14px/1.45 'Open Sans',\
'Segoe UI',sans-serif}main{max-width:720px;margin:0 auto;padding:24px 16px}h1{font-size:20px}\
a{color:#e08a6d}.day,.said{text-align:center;color:#a6a39a;margin:18px 0 10px}\
.m{background:#30302e;border-radius:12px;padding:8px 12px;margin:6px 0;width:fit-content;\
max-width:85%;overflow-wrap:anywhere}.out{background:#4a3129;margin-left:auto}\
.m:target{outline:2px solid #d97757}.who{font-weight:600;color:#e08a6d}.when{color:#a6a39a;\
font-size:12px;margin-top:4px}.text{white-space:pre-wrap}.re{border-left:3px solid #d97757;\
padding-left:8px;margin:4px 0;color:#c9c6bc}img,video{max-width:100%;max-height:480px;\
border-radius:8px;display:block;margin:6px 0}pre,code{font-family:Consolas,monospace;\
background:#1f1e1d;border-radius:4px;padding:1px 4px}pre{white-space:pre-wrap;padding:8px}\
blockquote{margin:4px 0;border-left:3px solid #d97757;padding-left:8px}\
.spoiler:not(:hover){background:#6b6860;color:transparent;border-radius:4px}\
nav{display:flex;justify-content:space-between;margin:20px 0}";

/// One saved chat while it is written.
struct Book<'a> {
    title: &'a str,
    messages: &'a [Message],
    /// Where the files of messages are, from the page
    files: &'a HashMap<i64, String>,
    /// On which page a message is
    pages: HashMap<i64, usize>,
}

impl<'a> Book<'a> {
    fn new(title: &'a str, messages: &'a [Message], files: &'a HashMap<i64, String>) -> Self {
        let pages = messages.iter().enumerate().map(|(i, m)| (m.id, i / PAGE)).collect();
        Self { title, messages, files, pages }
    }

    fn count(&self) -> usize {
        self.messages.len().div_ceil(PAGE).max(1)
    }

    fn page(&self, page: usize) -> String {
        let title = escape(self.title);
        let mut html = format!(
            "<!DOCTYPE html>\n<html lang=\"ru\"><head><meta charset=\"utf-8\">\
             <meta name=\"viewport\" content=\"width=device-width\"><title>{title}</title>\
             <style>{STYLE}</style></head><body><main><h1>{title}</h1>\n"
        );
        let mut way = String::from("<nav>");
        if page > 0 {
            let _ = write!(way, "<a href=\"{}\">{}</a>", page_name(page - 1), t("own_export_earlier"));
        }
        way.push_str("<span></span>");
        if page + 1 < self.count() {
            let _ = write!(way, "<a href=\"{}\">{}</a>", page_name(page + 1), t("own_export_later"));
        }
        way.push_str("</nav>\n");
        html.push_str(&way);
        let mut day = None;
        for message in self.messages.iter().skip(page * PAGE).take(PAGE) {
            let today = model::day(message.date);
            if day.replace(today) != Some(today) {
                let (year, month, day) = model::civil(today);
                let _ = writeln!(html, "<div class=\"day\">{day:02}.{month:02}.{year}</div>");
            }
            self.message(message, page, &mut html);
        }
        html.push_str(&way);
        html.push_str("</main></body></html>\n");
        html
    }

    fn message(&self, message: &Message, page: usize, html: &mut String) {
        let id = message.id;
        if message.service.is_some() {
            let text = escape(&message.text);
            let _ = writeln!(html, "<div class=\"said\" id=\"m{id}\">{text}</div>");
            return;
        }
        let out = if message.out { " out" } else { "" };
        let who = escape(&message.sender);
        let _ = write!(html, "<div class=\"m{out}\" id=\"m{id}\"><div class=\"who\">{who}</div>");
        if let Some(origin) = &message.origin {
            let _ = write!(html, "<div class=\"when\">{}{}</div>", t("own_forwarded_from"), escape(&origin.name));
        }
        if let Some(reply) = &message.reply {
            let text = match (reply.loaded, reply.text.is_empty()) {
                (true, false) => escape(&format!("{}: {}", reply.author, reply.text)),
                _ => t("own_in_reply_to_a").into(),
            };
            let text = match self.pages.get(&reply.message_id) {
                Some(on) => {
                    let to = if *on == page { String::new() } else { page_name(*on) };
                    format!("<a href=\"{to}#m{}\">{text}</a>", reply.message_id)
                }
                None => text,
            };
            let _ = write!(html, "<div class=\"re\">{text}</div>");
        }
        html.push_str(&self.thing(message));
        if !message.text.is_empty() {
            let text = markup(&message.text, &message.entities);
            let _ = write!(html, "<div class=\"text\">{text}</div>");
        }
        let hearts: Vec<String> = message
            .reactions
            .iter()
            .map(|reaction| match &reaction.kind {
                ReactionKind::Emoji(emoji) => format!("{} {}", escape(emoji), reaction.count),
                ReactionKind::Custom(_) => format!("❤ {}", reaction.count),
                ReactionKind::Paid => format!("⭐ {}", reaction.count),
            })
            .collect();
        if !hearts.is_empty() {
            let _ = write!(html, "<div class=\"when\">{}</div>", hearts.join(" · "));
        }
        let edited = if message.edited != 0 { t("own_edited") } else { "" };
        let time = model::clock(message.date);
        let _ = writeln!(html, "<div class=\"when\">{edited}{time}</div></div>");
    }

    /// The picture, file, poll or list of a message
    fn thing(&self, message: &Message) -> String {
        let file = self.files.get(&message.id).map(|file| escape(file));
        if let Some(poll) = &message.poll {
            let mut html = format!("<b>📊 {}</b><ul>", escape(&poll.question));
            for option in &poll.options {
                let _ = write!(html, "<li>{}: {}%</li>", escape(&option.text), option.percent);
            }
            return html + "</ul>";
        }
        if let Some(tasks) = &message.tasks {
            let mut html = format!("<b>{}</b>", escape(&tasks.title));
            for task in &tasks.list {
                let mark = if task.done { "☑" } else { "☐" };
                let _ = write!(html, "<div>{mark} {}</div>", escape(&task.text));
            }
            return html;
        }
        if let Some(media) = &message.media {
            return match (file, media.kind) {
                (Some(file), MediaKind::Photo) => {
                    format!("<a href=\"{file}\"><img src=\"{file}\" loading=\"lazy\" alt=\"\"></a>")
                }
                (Some(file), _) => {
                    format!("<video src=\"{file}\" controls preload=\"none\"></video>")
                }
                // The file was not taken.
                (None, _) => format!("<div class=\"when\">{}</div>", escape(&media.label)),
            };
        }
        let Some(card) = &message.card else { return String::new() };
        match (&card.kind, file) {
            (CardKind::Voice { .. }, Some(file)) => {
                format!("<audio src=\"{file}\" controls preload=\"none\"></audio>")
            }
            (CardKind::Document { name, .. } | CardKind::Song { name, .. }, Some(file)) => {
                format!("<div>📎 <a href=\"{file}\">{}</a></div>", escape(name))
            }
            (CardKind::Document { name, .. } | CardKind::Song { name, .. }, None) => {
                let size = model::file_size(card.size);
                say("own_not_saved", &[("value", &escape(name)), ("size", &size)])
            }
            (CardKind::Place { latitude, longitude, title, .. }, _) => {
                let name = if title.is_empty() { t("lng_info_location_label") } else { title };
                let at = format!("https://www.google.com/maps?q={latitude},{longitude}");
                format!("<div>📍 <a href=\"{at}\">{}</a></div>", escape(name))
            }
            (CardKind::Contact { name, phone, .. }, _) => {
                format!("<div>👤 {}, {}</div>", escape(name), escape(phone))
            }
            _ => format!("<div class=\"when\">{}</div>", escape(card.label())),
        }
    }
}

/// How long Telegram asks to wait, in seconds
fn told_to_wait(error: &types::Error) -> Option<u64> {
    error.message.strip_prefix("Too Many Requests: retry after ")?.trim().parse().ok()
}

fn broken(error: types::Error) -> io::Error {
    io::Error::other(format!("{} {}", error.code, error.message))
}

/// The user has pressed the button.
fn stopped() -> io::Error {
    io::ErrorKind::Interrupted.into()
}

impl Rustgram {
    pub fn may_export(&self, chat: i64) -> bool {
        self.chat(chat).is_some_and(|chat| chat.secret.is_none())
    }

    fn tell_export(&mut self, words: String, cx: &mut Context<Self>) {
        if let Some(running) = &mut self.export.running {
            running.words = words;
            cx.notify();
        }
    }

    /// The main button of the box: starts or stops.
    pub fn submit_export(&mut self, chat: i64, cx: &mut Context<Self>) {
        if let Some(running) = &self.export.running {
            running.stop.set(true);
            return;
        }
        if self.td.is_none() {
            self.run_export(chat, crate::media::attach::outgoing(), cx);
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(t("own_save_here").into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = picked.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.run_export(chat, folder, cx));
            }
        })
        .detach();
    }

    fn run_export(&mut self, chat: i64, folder: PathBuf, cx: &mut Context<Self>) {
        if self.export.running.is_some() {
            return;
        }
        let title = self.chat_name(chat);
        let stop = Rc::new(Cell::new(false));
        self.export.running =
            Some(Running { chat, words: t("own_reading_the_messages").into(), stop: stop.clone() });
        cx.notify();
        let take = self.export.take;
        let when = model::exact(model::now());
        let folder = folder.join(plain(&format!("Rustgram {title} {when}")));
        cx.spawn(async move |this, cx| {
            let done = save_chat(chat, &title, &folder, take, &stop, &this, cx).await;
            let words = match &done {
                Ok((messages, 0)) => say("own_the_chat_is_saved", &[("messages", &messages)]),
                Ok((messages, lost)) => {
                    say("own_the_chat_is_saved_messages", &[("messages", &messages), ("lost", &lost)])
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {
                    t("own_the_export_was_stopped").into()
                }
                Err(error) if error.to_string() == PROTECTED => {
                    t("own_copying_is_not_allowed").into()
                }
                Err(error) => {
                    eprintln!("export: {error}");
                    t("own_could_not_save_the_chat").into()
                }
            };
            let _ = this.update(cx, |this, cx| {
                this.export.running = None;
                if done.is_ok() && matches!(this.dialog, Some(Dialog::Export { .. })) {
                    this.drop_boxes();
                }
                this.notify_user(words, cx);
                cx.notify();
            });
        })
        .detach();
    }

    pub fn export_box(&self, chat: i64, scale: f32, cx: &mut Context<Self>) -> (Div, &'static str) {
        let quiet = |text: String| div().text_color(c("windowSubTextFg")).child(text);
        if let Some(running) = &self.export.running {
            let mut body = div().child(running.words.clone());
            if running.chat != chat {
                let name = self.chat_name(running.chat);
                body = body.child(quiet(say("own_is_being_saved_now", &[("name", &name)])));
            }
            let note = t("own_you_can_close_this");
            return (body.child(quiet(note.into()).mt(px(10.))), t("lng_bot_languages_stop"));
        }
        let take = self.export.take;
        let mut body = div().child(quiet(
            t("own_the_whole_history_will")
                .into(),
        ));
        type Flag = fn(&mut Take) -> &mut bool;
        let kinds: [(&'static str, &str, bool, Flag); 4] = [
            ("export-photos", t("lng_story_draft_photo"), take.photos, |take| &mut take.photos),
            ("export-films", t("own_videos_gifs_and_video"), take.films, |take| &mut take.films),
            ("export-voices", t("lng_all_voice"), take.voices, |take| &mut take.voices),
            ("export-files", t("own_files_and_music"), take.files, |take| &mut take.files),
        ];
        for (id, label, on, flag) in kinds {
            body = body.child(checkbox(id, label.into(), on, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    let on = flag(&mut this.export.take);
                    *on = !*on;
                    cx.notify();
                },
            )));
        }
        let limits = LIMITS.map(|(limit, label)| {
            let on = take.limit == limit;
            div()
                .id(label)
                .px(px(12.))
                .py(px(5.))
                .rounded(px(12.))
                .cursor_pointer()
                .when(on, |el| el.bg(c("activeButtonBg")).text_color(c("activeButtonFg")))
                .when(!on, |el| el.bg(c("windowBgOver")))
                .child(t(label))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.export.take.limit = limit;
                    cx.notify();
                }))
        });
        let body = body
            .child(div().mt(px(18.)).mb(px(8.)).child(t("own_files_up_to")))
            .child(div().flex().gap(px(8.)).children(limits));
        (body, t("own_choose_a_folder"))
    }
}

const PROTECTED: &str = "the chat is protected";

/// Returns how many messages were written, and how many files could not be.
async fn save_chat(
    chat: i64,
    title: &str,
    folder: &Path,
    take: Take,
    stop: &Cell<bool>,
    this: &gpui::WeakEntity<Rustgram>,
    cx: &mut gpui::AsyncApp,
) -> io::Result<(usize, usize)> {
    let gone = |_| stopped();
    let client = this.read_with(cx, |this, _| this.td.as_ref().map(|td| td.client)).map_err(gone)?;
    let mut messages: Vec<Message> = Vec::new();
    if let Some(client) = client {
        let enums::Chat::Chat(about) = functions::get_chat(chat, client).await.map_err(broken)?;
        if about.has_protected_content {
            return Err(io::Error::other(PROTECTED));
        }
        let mut from = 0;
        loop {
            if stop.get() {
                return Err(stopped());
            }
            let found = functions::get_chat_history(chat, from, 0, 100, false, client).await;
            let found = match found {
                Ok(enums::Messages::Messages(found)) => found,
                Err(error) => match told_to_wait(&error) {
                    Some(seconds) => {
                        cx.background_executor().timer(Duration::from_secs(seconds + 1)).await;
                        continue;
                    }
                    None => return Err(broken(error)),
                },
            };
            // The newest come first; the one asked from may come again.
            let part: Vec<_> = found
                .messages
                .into_iter()
                .flatten()
                .filter(|message| from == 0 || message.id < from)
                .collect();
            let Some(last) = part.last() else { break };
            from = last.id;
            this.update(cx, |this, cx| {
                let part = part.iter().map(|m| crate::telegram::td::convert(m, &this.chats, &this.people));
                messages.extend(part);
                this.tell_export(say("own_messages_read", &[("value", &messages.len())]), cx);
            })
            .map_err(gone)?;
        }
        messages.reverse();
    } else {
        let made_up = |this: &Rustgram, _: &gpui::App| {
            this.chat(chat).map(|chat| chat.messages.clone()).unwrap_or_default()
        };
        messages = this.read_with(cx, made_up).map_err(gone)?;
    }
    fs::create_dir_all(folder)?;
    let all: Vec<(i64, Wanted)> =
        messages.iter().filter_map(|m| Some((m.id, wanted(m, take)?))).collect();
    let mut files = HashMap::new();
    let mut lost = 0;
    for (at, (id, wanted)) in all.iter().enumerate() {
        if stop.get() {
            return Err(stopped());
        }
        let words = say("own_file_of", &[("value", &(at + 1)), ("value2", &all.len())]);
        this.update(cx, |this, cx| this.tell_export(words, cx)).map_err(gone)?;
        let from = match client {
            Some(client) => match fetch(wanted.file, take.limit, client, cx).await {
                Ok(Some(path)) => path,
                // Too large
                Ok(None) => continue,
                Err(error) => {
                    eprintln!("export: {error}");
                    lost += 1;
                    continue;
                }
            },
            None => {
                let file = wanted.file;
                let found = this.read_with(cx, |this, _| this.files.get(&file).cloned());
                match found.map_err(gone)? {
                    Some(path) => path,
                    None => continue,
                }
            }
        };
        let name = file_name(*id, wanted.name.as_deref(), &from);
        let place = folder.join(wanted.folder);
        let to = place.join(&name);
        let copied = cx.background_executor().spawn(async move {
            fs::create_dir_all(&place)?;
            fs::copy(&from, &to).map(|_| ())
        });
        match copied.await {
            Ok(()) => drop(files.insert(*id, format!("{}/{name}", wanted.folder))),
            // There is no sense in going on.
            Err(error) if error.kind() == io::ErrorKind::StorageFull => return Err(error),
            Err(error) => {
                eprintln!("export: {error}");
                lost += 1;
            }
        }
    }
    let (title, folder) = (title.to_string(), folder.to_path_buf());
    let work = cx.background_executor().spawn(async move {
        let book = Book::new(&title, &messages, &files);
        for page in 0..book.count() {
            fs::write(folder.join(page_name(page)), book.page(page))?;
        }
        io::Result::Ok(messages.len())
    });
    Ok((work.await?, lost))
}

/// The place of a file on the disk after downloading it, or nothing if it is too large.
async fn fetch(
    file: i32,
    limit: i64,
    client: i32,
    cx: &mut gpui::AsyncApp,
) -> io::Result<Option<PathBuf>> {
    let enums::File::File(about) = functions::get_file(file, client).await.map_err(broken)?;
    if limit > 0 && about.size.max(about.expected_size) > limit << 20 {
        return Ok(None);
    }
    loop {
        match functions::download_file(file, 1, 0, 0, true, client).await {
            Ok(enums::File::File(file)) if file.local.is_downloading_completed => {
                return Ok(Some(file.local.path.into()));
            }
            Ok(_) => return Err(io::Error::other("the download was cancelled")),
            Err(error) => match told_to_wait(&error) {
                Some(seconds) => {
                    cx.background_executor().timer(Duration::from_secs(seconds + 1)).await
                }
                None => return Err(broken(error)),
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entity(range: std::ops::Range<usize>, kind: Kind) -> Entity {
        Entity { range, kind }
    }

    #[test]
    fn text_keeps_its_look_and_cannot_break_the_page() {
        assert_eq!(markup("<b>&", &[]), "&lt;b&gt;&amp;");
        let crossed = [entity(0..4, Kind::Bold), entity(2..6, Kind::Italic)];
        assert_eq!(markup("abcdef", &crossed), "<b>ab</b><b><i>cd</i></b><i>ef</i>");
        let quote = [entity(0..2, Kind::Quote(false)), entity(0..2, Kind::Bold)];
        assert_eq!(markup("ab\ncd", &quote), "<blockquote><b>ab</b></blockquote>cd");
        // Smiles are longer than one byte.
        assert_eq!(markup("😀ё", &[entity(4..6, Kind::Code)]), "😀<code>ё</code>");
    }

    #[test]
    fn only_usual_links_are_kept() {
        let to = |url: &str| address(&Link::Hidden(url.into()));
        assert_eq!(to("example.com").unwrap(), "http://example.com");
        assert_eq!(to("HTTPS://a.b").unwrap(), "HTTPS://a.b");
        assert_eq!(to("javascript:alert(1)").unwrap(), "http://javascript:alert(1)");
        assert_eq!(to("file://c/x"), None);
    }

    #[test]
    fn names_fit_windows() {
        let disk = Path::new("C:/x/file_7.PDF");
        assert_eq!(file_name(7 << 20, Some("отчёт?.PDF"), disk), "7_отчёт_.PDF");
        assert_eq!(file_name(5, None, Path::new("a/photo.jpg")), "5.jpg");
        assert_eq!(plain("  A/B: c. "), "A_B_ c");
        // Nothing can lead out of the folder.
        assert!(!plain("..\\..\\x").contains(['\\', '/']));
    }

    #[test]
    fn long_chats_have_several_pages() {
        let message = |id: i64| Message { id, text: format!("т{id}"), ..Message::default() };
        let mut messages: Vec<Message> = (1..=1001).map(message).collect();
        messages[1000].reply = Some(messages[2].as_reply());
        let files = HashMap::new();
        let book = Book::new("Чат <1>", &messages, &files);
        assert_eq!(book.count(), 2);
        let (first, second) = (book.page(0), book.page(1));
        assert!(first.contains("Чат &lt;1&gt;") && first.contains("href=\"messages2.html\""));
        assert!(second.contains("messages.html#m3") && !second.contains("Дальше"));
        assert_eq!(Book::new("", &[], &files).count(), 1);
    }
}
