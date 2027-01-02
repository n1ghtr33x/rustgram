//! The pages of an export for the browser: export_output_html.cpp, with its
//! styles and pictures. Whatever a person has written or chosen goes through
//! `escape`, links only lead to the usual kinds of addresses, and the pages
//! forbid every script: unlike the ones of Telegram Desktop they have none.

use crate::{
    kit::{
        lang::{self, say, t, tn},
        theme::peer_index,
    },
    messages::rich::{Entity, Kind, Link},
    telegram::model::{self, CardKind, MediaKind, Message, ReactionKind},
};
use serde_json::{Map, Value};
use std::fmt::Write as _;

/// kMessagesInFile: browsers get slow with longer pages.
pub const PAGE: usize = 1000;
/// kJoinWithinSeconds: what somebody writes in that time stands together.
const TOGETHER: i64 = 900;
/// kPhotoMaxWidth and kStickerMaxWidth, which are for two pixels in one
const PHOTO: f32 = 260.;
const STICKER: f32 = 192.;
/// kHistoryUserpicSize, kEntryUserpicSize and kPersonalUserpicSize
const FACE: u32 = 42;
const ENTRY_FACE: u32 = 48;
pub const OWN_FACE: u32 = 90;

/// Why a file is not there: Data::File::SkipReason
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Why {
    /// The user does not want files of this kind.
    Off,
    /// It is larger than the limit.
    Large,
    /// Telegram did not give it, the disk did not take it, or the user did not
    /// want to wait for it.
    Lost,
    /// It goes away by itself, so it is not for keeping: with any time, as in
    /// ParseMessage.
    Timer,
}

/// Where a file lies, from the folder of the export, or why it is not there
pub type Had = Result<String, Why>;

/// A message with its file and what only the JSON tells of it
pub struct Entry {
    pub message: Message,
    pub file: Option<Had>,
    pub more: Map<String, Value>,
}

/// Data::DialogInfo::Type
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sort {
    Saved,
    Replies,
    Codes,
    Person,
    Bot,
    Group,
    Supergroup,
    OpenGroup,
    Channel,
    OpenChannel,
}

/// The chat of an export
#[derive(Clone, Debug)]
pub struct About {
    pub id: i64,
    pub name: String,
    pub sort: Sort,
    /// Only what the user has written there was taken.
    pub mine: bool,
}

/// The number that a message has in its chat: TDLib shifts those of Telegram
/// by 20 bits, and keeps the lower ones for what has not been sent.
pub fn number(id: i64) -> i64 {
    if id % (1 << 20) == 0 { id >> 20 } else { id }
}

pub fn escape(text: &str) -> String {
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

/// What the styles of Telegram Desktop do with its scripts, and the films
/// that are shown here
pub const OWN_STYLE: &str = "
.text { white-space: pre-wrap; }
.spoiler:not(:hover) { background: #808080; color: transparent; border-radius: 3px; }
.message { scroll-margin-top: 70px; }
.message:target { background-color: rgba(56, 146, 219, .2); }
.default video, .default audio { display: block; max-width: 100%; max-height: 320px; margin: 2px 0 5px; border-radius: 4px; }
.warning { padding: 14px 24px; color: #ffffff; background-color: #d14e4e; }
";

/// What begins a page: HtmlWriter::Wrap::composeStart and pushHeader. `base`
/// leads to the folder of the export, and `back` to the page before.
pub fn opening(title: &str, base: &str, back: Option<&str>, kind: &str) -> String {
    let title = escape(title);
    let text = format!("<div class=\"text bold\">{title}</div>");
    let header = match back {
        Some(back) => format!("<a class=\"content block_link\" href=\"{base}{back}\">{text}</a>"),
        None => format!("<div class=\"content\">{text}</div>"),
    };
    format!(
        "<!DOCTYPE html>\n<html lang=\"{}\"><head><meta charset=\"utf-8\">\
         <meta http-equiv=\"Content-Security-Policy\" content=\"script-src 'none'; object-src 'none'; base-uri 'none'; form-action 'none'\">\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1.0\"><title>{title}</title>\
         <link href=\"{base}css/style.css\" rel=\"stylesheet\"></head><body><div class=\"page_wrap\">\
         <div class=\"page_header\">{header}</div><div class=\"page_body{kind}\">\n",
        lang::code()
    )
}

pub const CLOSING: &str = "</div></div></body></html>\n";

/// pushUserpic: the first letters of a name in the colour of the person
pub fn face(id: i64, name: &str, size: u32) -> String {
    let letters = escape(&model::initials(name));
    format!(
        "<div class=\"userpic userpic{}\" style=\"width: {size}px; height: {size}px\">\
         <div class=\"initials\" style=\"line-height: {size}px\">{letters}</div></div>",
        peer_index(id)
    )
}

/// The same with a photo, `path` of which is from the folder of the export
pub fn photo_face(path: &str, base: &str, size: u32) -> String {
    format!("<img class=\"userpic\" style=\"width: {size}px; height: {size}px; object-fit: cover\" src=\"{base}{}\" alt=\"\">", escape(path))
}

/// A line of a list: pushGenericListEntry. Everything but `face` and `link` is
/// plain text.
pub struct Line<'a> {
    pub face: String,
    pub link: Option<&'a str>,
    pub name: &'a str,
    pub second: &'a str,
    pub details: &'a [String],
    pub info: &'a str,
}

/// The picture at the left of a line
pub fn entry_face(id: i64, name: &str) -> String {
    face(id, name, ENTRY_FACE)
}

impl Line<'_> {
    pub fn html(&self) -> String {
        let (open, close) = match self.link {
            Some(link) => (format!("<a class=\"entry block_link clearfix\" href=\"../{}\">", escape(link)), "</a>"),
            None => ("<div class=\"entry clearfix\">".into(), "</div>"),
        };
        let mut html = format!("{open}<div class=\"pull_left userpic_wrap\">{}</div><div class=\"body\">", self.face);
        let parts = [("pull_right info details", self.info), ("name bold", self.name), ("subname bold", self.second)];
        let details = self.details.iter().map(|text| ("details_entry details", text.as_str()));
        for (class, text) in parts.into_iter().chain(details).filter(|(_, text)| !text.is_empty()) {
            let _ = write!(html, "<div class=\"{class}\">{}</div>", escape(text));
        }
        html + "</div>" + close + "\n"
    }
}

/// NoFileDescription
pub fn no_file(why: Why) -> &'static str {
    match why {
        Why::Off => t("own_export_off"),
        Why::Large => t("own_export_large"),
        Why::Lost => t("own_export_lost"),
        Why::Timer => t("own_export_timer"),
    }
}

/// pushGenericMedia: a sign in a circle and up to three lines
fn plate(class: &str, title: &str, about: &str, status: &str, link: Option<&str>) -> String {
    let (open, close) = match link {
        Some(link) => (format!("<a class=\"media clearfix pull_left block_link {class}\" href=\"{}\">", escape(link)), "</a>"),
        None => (format!("<div class=\"media clearfix pull_left {class}\">"), "</div>"),
    };
    let mut html = format!("<div class=\"media_wrap clearfix\">{open}<div class=\"fill pull_left\"></div><div class=\"body\">");
    let parts = [("title bold", title), ("description", about), ("status details", status)];
    for (class, text) in parts.into_iter().filter(|(_, text)| !text.is_empty()) {
        let _ = write!(html, "<div class=\"{class}\">{}</div>", escape(text));
    }
    html + "</div>" + close + "</div>"
}

pub fn page_name(page: usize) -> String {
    if page == 0 { "messages.html".into() } else { format!("messages{}.html", page + 1) }
}

/// A page that is done: the name of its file, and what is in it
pub type Page = (String, String);

/// Where the messages of a page begin
const HISTORY: &str = "<div class=\"history\">\n";

fn turn(html: &mut String, page: usize, words: &str) {
    let _ = writeln!(html, "<a class=\"pagination block_link\" href=\"{}\">{words}</a>", page_name(page));
}

fn service(html: &mut String, id: &str, text: &str) {
    let _ = writeln!(html, "<div class=\"message service\"{id}><div class=\"body details\">{text}</div></div>");
}

/// The same page of a chat that is not there as a whole
pub fn warned(html: &str) -> String {
    let warning = format!("<div class=\"warning\">{}</div>{HISTORY}", escape(t("own_export_unfinished")));
    html.replacen(HISTORY, &warning, 1)
}

/// One chat while it is written, of which only the last page is in memory. The
/// pages lie `base` away from the folder of the export, and `back` leads to the
/// list of chats.
pub struct Book {
    title: String,
    base: &'static str,
    back: Option<&'static str>,
    /// The page that is being filled
    html: String,
    page: usize,
    before: Option<Message>,
    /// The messages that are there by now, the oldest first
    ids: Vec<i64>,
}

impl Book {
    pub fn new(title: &str, base: &'static str, back: Option<&'static str>) -> Self {
        let mut book = Self { title: title.into(), base, back, html: String::new(), page: 0, before: None, ids: Vec::new() };
        book.begin();
        book
    }

    fn begin(&mut self) {
        self.html = opening(&self.title, self.base, self.back, " chat_page") + HISTORY;
        if self.page > 0 {
            turn(&mut self.html, self.page - 1, t("own_export_earlier"));
        }
        self.before = None;
    }

    fn end(&mut self) -> Page {
        (page_name(self.page), std::mem::take(&mut self.html) + "</div>" + CLOSING)
    }

    /// Adds a message that is newer than the others. Returns the page before it
    /// if that one was full.
    pub fn add(&mut self, entry: Entry) -> Option<Page> {
        let full = !self.ids.is_empty() && self.ids.len().is_multiple_of(PAGE);
        let done = full.then(|| {
            turn(&mut self.html, self.page + 1, t("own_export_later"));
            let done = self.end();
            self.page += 1;
            self.begin();
            done
        });
        let message = &entry.message;
        self.ids.push(message.id);
        let mut html = std::mem::take(&mut self.html);
        let before = self.before.as_ref();
        if before.is_none_or(|before| model::day(before.date) != model::day(message.date)) {
            let (year, month, day) = model::civil(model::day(message.date));
            service(&mut html, "", &escape(&model::day_words(day as i32, month as i32, Some(year as i32))));
        }
        if message.service.is_some() {
            service(&mut html, &format!(" id=\"message{}\"", number(message.id)), &escape(&message.text));
        } else {
            self.message(&entry, before.is_some_and(|before| together(before, message)), &mut html);
        }
        (self.html, self.before) = (html, Some(entry.message));
        done
    }

    /// The last page
    pub fn close(mut self) -> Page {
        if self.ids.is_empty() {
            service(&mut self.html, "", t("own_export_empty"));
        }
        self.end()
    }

    /// HtmlWriter::Wrap::pushMessage
    fn message(&self, entry: &Entry, joined: bool, html: &mut String) {
        let message = &entry.message;
        let name = match message.sender.as_str() {
            "" => t("lng_deleted"),
            name => name,
        };
        let class = if joined { " joined" } else { "" };
        let _ = write!(html, "<div class=\"message default clearfix{class}\" id=\"message{}\">", number(message.id));
        if !joined {
            let _ = write!(html, "<div class=\"pull_left userpic_wrap\">{}</div>", face(message.sender_id, name, FACE));
        }
        let (exact, clock) = (model::exact(message.date), model::clock(message.date));
        let edited = if message.edited != 0 { t("own_edited") } else { "" };
        let _ = write!(html, "<div class=\"body\"><div class=\"pull_right date details\" title=\"{exact}\">{edited}{clock}</div>");
        let via = match message.via.as_str() {
            "" => String::new(),
            via => format!(" via @{}", escape(via)),
        };
        if !joined {
            let _ = write!(html, "<div class=\"from_name\">{}{via}</div>", escape(name));
        }
        if let Some(origin) = &message.origin {
            let when = message.written.map(|(date, _)| model::exact(date)).unwrap_or_default();
            let (name, origin) = (escape(&origin.name), face(origin.id, &origin.name, FACE));
            let _ = write!(
                html,
                "<div class=\"pull_left forwarded userpic_wrap\">{origin}</div><div class=\"forwarded body\">\
                 <div class=\"from_name\">{name}<span class=\"date details\"> {when}</span></div>"
            );
        }
        if let Some(reply) = &message.reply {
            // Not what it says: that message may be one that is not for copying.
            let text = t("own_in_reply_to_a");
            let text = match self.ids.binary_search(&reply.message_id) {
                // A message of another chat may have the same number.
                Ok(at) if !entry.more.contains_key("reply_to_peer_id") => {
                    let to = if at / PAGE == self.page { String::new() } else { page_name(at / PAGE) };
                    format!("<a href=\"{to}#message{}\">{text}</a>", number(reply.message_id))
                }
                _ => text.into(),
            };
            let _ = write!(html, "<div class=\"reply_to details\">{text}</div>");
        }
        html.push_str(&self.thing(entry));
        if !message.text.is_empty() {
            let _ = write!(html, "<div class=\"text\">{}</div>", markup(&message.text, &message.entities));
        }
        html.push_str(&buttons(message));
        if !message.signature.is_empty() {
            let _ = write!(html, "<div class=\"signature details\">{}</div>", escape(&message.signature));
        }
        if message.origin.is_some() {
            html.push_str("</div>");
        }
        if !message.reactions.is_empty() {
            html.push_str("<span class=\"reactions\">");
            for reaction in &message.reactions {
                let (class, sign) = match &reaction.kind {
                    ReactionKind::Emoji(emoji) => ("", escape(emoji)),
                    ReactionKind::Custom(_) => ("", "\u{1f44b}".into()),
                    ReactionKind::Paid => (" paid", "\u{2b50}".into()),
                };
                let chosen = if reaction.chosen { " active" } else { "" };
                let _ = write!(
                    html,
                    "<span class=\"reaction{chosen}{class}\"><span class=\"emoji\">{sign}</span><span class=\"count\">{}</span></span>",
                    reaction.count
                );
            }
            html.push_str("</span>");
        }
        html.push_str("</div></div>\n");
    }

    /// The picture, file, poll or list of a message: pushMedia
    fn thing(&self, entry: &Entry) -> String {
        let message = &entry.message;
        if message.kept {
            return plate("media_file", t("own_export_kept"), "", "", None);
        }
        let link = entry.file.as_ref().and_then(|file| file.as_ref().ok()).map(|file| format!("{}{file}", self.base));
        let link = link.as_deref();
        let why = entry.file.as_ref().and_then(|file| file.as_ref().err()).map_or("", |why| no_file(*why));
        if let Some(poll) = &message.poll {
            let kind = if poll.closed {
                "lng_polls_closed"
            } else if poll.anonymous {
                "lng_polls_anonymous"
            } else {
                "lng_polls_public"
            };
            let votes = |count: i32| match count {
                0 => t("lng_polls_votes_none").to_string(),
                count => tn("lng_polls_votes_count", count.into(), &[]),
            };
            let answers = poll.options.iter().map(|option| {
                let chosen = if option.chosen { " \u{2714}" } else { "" };
                format!("{} <span class=\"details\">{}{chosen}</span>", escape(&option.text), votes(option.votes))
            });
            return asked(&poll.question, t(kind), answers, &votes(poll.total));
        }
        if let Some(tasks) = &message.tasks {
            let list = tasks.list.iter().map(|task| {
                let mark = if task.done { "\u{2611}" } else { "\u{2610}" };
                format!("{mark} {}", escape(&task.text))
            });
            return asked(&tasks.title, "", list, "");
        }
        if let Some(media) = &message.media {
            let (width, height) = (media.width.max(1.), media.height.max(1.));
            let is = |end: &str| link.is_some_and(|link| link.to_lowercase().ends_with(end));
            return match (link, media.kind) {
                // Browsers do not know how the animated stickers are drawn.
                (Some(link), MediaKind::Sticker) if is(".tgs") => plate("media_photo", &media.label, "", "", Some(link)),
                (Some(link), MediaKind::Photo | MediaKind::Sticker) if !is(".webm") => {
                    let sticker = media.kind == MediaKind::Sticker;
                    let (class, side) = if sticker { ("sticker", STICKER) } else { ("photo", PHOTO) };
                    let (width, height) = model::fit(width, height, side, side);
                    let link = escape(link);
                    format!(
                        "<div class=\"media_wrap clearfix\"><a class=\"{class}_wrap clearfix pull_left\" href=\"{link}\">\
                         <img class=\"{class}\" style=\"width: {width:.0}px; height: {height:.0}px\" src=\"{link}\" loading=\"lazy\" alt=\"\"></a></div>"
                    )
                }
                (Some(link), _) => {
                    format!("<div class=\"media_wrap clearfix\"><video src=\"{}\" controls preload=\"none\"></video></div>", escape(link))
                }
                (None, kind) => {
                    let class = if matches!(kind, MediaKind::Photo | MediaKind::Sticker) { "media_photo" } else { "media_video" };
                    let long = media.clip.map(|clip| model::duration(clip.seconds)).unwrap_or_default();
                    plate(class, &media.label, why, &long, None)
                }
            };
        }
        let Some(card) = &message.card else {
            // A gift, a giveaway or a story, of which there is nothing but words
            let words = if message.text.is_empty() { message.preview() } else { String::new() };
            return match words.as_str() {
                "" => String::new(),
                words => plate("media_file", words, "", "", None),
            };
        };
        let size = if card.size > 0 { model::file_size(card.size) } else { String::new() };
        match &card.kind {
            CardKind::Voice { seconds, .. } => {
                let player = link.map(|link| format!("<audio src=\"{}\" controls preload=\"none\"></audio>", escape(link)));
                plate("media_voice_message", card.label(), why, &model::duration(*seconds), link) + &player.unwrap_or_default()
            }
            CardKind::Document { name, .. } => plate("media_file", name, why, &size, link),
            CardKind::Song { name, seconds, .. } => {
                let status = format!("{}, {size}", model::duration(*seconds));
                plate("media_audio_file", name, why, status.trim_end_matches(", "), link)
            }
            CardKind::Call { title, lost, seconds, .. } => {
                let class = if *lost { "media_call" } else { "media_call success" };
                let long = if *seconds > 0 { model::duration(*seconds) } else { String::new() };
                plate(class, title, "", &long, None)
            }
            CardKind::Place { latitude, longitude, title, about, .. } => {
                let (class, name) = match title.as_str() {
                    "" => ("media_location", t("lng_info_location_label")),
                    title => ("media_venue", title),
                };
                let at = format!("https://maps.google.com/maps?q={latitude},{longitude}&ll={latitude},{longitude}&z=16");
                plate(class, name, about, &format!("{latitude}, {longitude}"), Some(&at))
            }
            CardKind::Contact { name, phone, .. } => plate("media_contact", name, "", phone, None),
        }
    }
}

/// HtmlWriter::Wrap::messageNeedsWrap, the other way round
fn together(before: &Message, message: &Message) -> bool {
    let long = if message.origin.is_some() { 1 } else { TOGETHER };
    before.service.is_none()
        && message.sender_id != 0
        && before.sender_id == message.sender_id
        && before.via == message.via
        && before.origin == message.origin
        && model::day(before.date) == model::day(message.date)
        && (message.date - before.date).abs() <= long
}

/// pushPoll and pushTodoList. The answers come escaped.
fn asked(question: &str, kind: &str, answers: impl Iterator<Item = String>, total: &str) -> String {
    let mut html = format!(
        "<div class=\"media_wrap clearfix\"><div class=\"media_poll\"><div class=\"question bold\">{}</div><div class=\"details\">{kind}</div>",
        escape(question)
    );
    for answer in answers {
        let _ = write!(html, "<div class=\"answer\">- {answer}</div>");
    }
    let _ = write!(html, "<div class=\"total details\">{total}</div></div></div>");
    html
}

/// The buttons of a bot. Only an address leads anywhere.
fn buttons(message: &Message) -> String {
    if message.buttons.is_empty() {
        return String::new();
    }
    let mut html = String::from("<table class=\"bot_buttons_table\"><tbody>");
    for row in &message.buttons {
        html.push_str("<tr><td class=\"bot_button_row\">");
        for (at, button) in row.iter().enumerate() {
            if at > 0 {
                html.push_str("<div class=\"bot_button_column_separator\"></div>");
            }
            let to = match &button.press {
                model::Press::Url(url) => address(&Link::Hidden(url.clone())),
                _ => None,
            };
            let to = to.map(|to| format!(" href=\"{}\"", escape(&to))).unwrap_or_default();
            let _ = write!(html, "<div class=\"bot_button\"><a{to}><div>{}</div></a></div>", escape(&button.text));
        }
        html.push_str("</td></tr>");
    }
    html + "</tbody></table>"
}

/// How many messages a chat has, for the list of chats: CountString
pub fn counted(count: usize, mine: bool) -> String {
    let count = match count {
        0 => t("own_export_empty").to_string(),
        count => tn("lng_forum_messages", count as i64, &[]),
    };
    if mine { say("own_export_mine", &[("count", &count)]) } else { count }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::telegram::model::{Button, ButtonLook, Card, Media, Press};

    fn entity(range: std::ops::Range<usize>, kind: Kind) -> Entity {
        Entity { range, kind }
    }

    fn entry(message: Message) -> Entry {
        Entry { message, file: None, more: Map::new() }
    }

    /// The pages of a chat
    fn pages(title: &str, entries: impl IntoIterator<Item = Entry>) -> Vec<String> {
        let mut book = Book::new(title, "", None);
        let mut pages: Vec<Page> = entries.into_iter().filter_map(|entry| book.add(entry)).collect();
        pages.push(book.close());
        for (at, (name, _)) in pages.iter().enumerate() {
            assert_eq!(*name, page_name(at));
        }
        pages.into_iter().map(|(_, html)| html).collect()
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

    /// Everything that somebody else can choose, in one message: names, files,
    /// answers, buttons. None of it may open a tag or an attribute.
    #[test]
    fn nothing_of_other_people_becomes_markup() {
        const EVIL: &str = "\"><img src=x onerror=alert(1)>'";
        let evil = || EVIL.to_string();
        let sent = |message: Message| Message { sender: evil(), via: evil(), signature: evil(), ..message };
        let mut all = vec![
            sent(Message { text: evil(), entities: vec![entity(0..EVIL.len(), Kind::Link(Link::Hidden(evil())))], ..Message::default() }),
            sent(Message { service: Some(0), text: evil(), ..Message::default() }),
            sent(Message { origin: Some(model::Origin { id: 5, name: evil() }), ..Message::default() }),
            sent(Message {
                buttons: vec![vec![Button { text: evil(), look: ButtonLook::Usual, press: Press::Url(evil()) }]],
                ..Message::default()
            }),
        ];
        let kinds = [
            CardKind::Document { name: evil(), thumb: None },
            CardKind::Song { name: evil(), seconds: 3, cover: None },
            CardKind::Contact { user: 0, name: evil(), phone: evil() },
            CardKind::Call { title: evil(), video: false, lost: true, seconds: 0, group: false },
        ];
        all.extend(kinds.map(|kind| sent(Message { card: Some(Card { file: 1, size: 5, kind }), ..Message::default() })));
        let media = Media { label: evil(), ..model::demo_media(MediaKind::Video) };
        all.push(sent(Message { media: Some(media), ..Message::default() }));
        let mut entries: Vec<Entry> = all.into_iter().map(entry).collect();
        // A name on the disk never has such signs, and the page does not rely on it.
        entries[4].file = Some(Ok(evil()));
        let page = pages(EVIL, entries).remove(0);
        assert!(!page.contains("<img src=x") && !page.contains("\"><img"), "{page}");
        assert!(page.contains("&lt;img src=x onerror=alert(1)&gt;"));
        assert!(page.contains("script-src 'none'") && !page.contains("<script"));
    }

    #[test]
    fn a_file_that_is_missing_says_why() {
        let card = Card { file: 1, size: 5 << 20, kind: CardKind::Document { name: "отчёт.pdf".into(), thumb: None } };
        let shown = |file: Had| {
            let entry = Entry { file: Some(file), ..entry(Message { card: Some(card.clone()), ..Message::default() }) };
            pages("x", [entry]).remove(0)
        };
        assert!(shown(Ok("files/отчёт.pdf".into())).contains("href=\"files/отчёт.pdf\""));
        for why in [Why::Off, Why::Large, Why::Lost, Why::Timer] {
            let page = shown(Err(why));
            assert!(page.contains(no_file(why)) && !page.contains("block_link"), "{page}");
        }
    }

    #[test]
    fn long_chats_have_several_pages() {
        let message = |id: i64| Message { id: id << 20, text: format!("т{id}"), ..Message::default() };
        let mut messages: Vec<Message> = (1..=1001).map(message).collect();
        messages[1000].reply = Some(messages[2].as_reply());
        let pages = self::pages("Чат <1>", messages.into_iter().map(entry));
        let [first, second] = pages.as_slice() else { panic!("{}", pages.len()) };
        assert!(first.contains("Чат &lt;1&gt;") && first.contains("href=\"messages2.html\""));
        assert!(second.contains("href=\"messages.html#message3\"") && !second.contains(t("own_export_later")));
        assert!(second.contains(t("own_export_earlier")) && second.contains("message1001"));
        // Nothing of the message that it answers
        assert!(second.contains(t("own_in_reply_to_a")) && !second.contains("т3<"));
        let empty = self::pages("x", []);
        assert!(empty.len() == 1 && empty[0].contains(t("own_export_empty")));
        // The warning stands once, over the messages.
        let warned = warned(&empty[0]);
        assert_eq!(warned.matches("class=\"warning\"").count(), 1);
        assert!(warned.find("class=\"warning\"") < warned.find("class=\"history\""));
    }

    #[test]
    fn what_may_not_be_copied_is_only_told() {
        let page = pages("x", [entry(Message { id: 7 << 20, sender: "Аня".into(), kept: true, ..Message::default() })]).remove(0);
        assert!(page.contains(t("own_export_kept")) && page.contains("Аня") && page.contains("message7"));
    }
}
