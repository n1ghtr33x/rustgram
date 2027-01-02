//! What the interface shows, independent of where it came from.

use crate::kit::lang::{say, t, tf};
use crate::messages::rich::{Entity, Kind, Link};
use std::collections::HashMap;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ChatKind {
    Private,
    Group,
    Channel,
}

#[derive(Clone, Debug)]
pub struct Reply {
    pub message_id: i64,
    pub author_id: i64,
    pub author: String,
    pub text: String,
    /// Custom emoji in `text`
    pub custom: Vec<Mark>,
    /// Where `text` begins in the original, in UTF-16 units, when the user
    /// has chosen it as a quote
    pub quote: Option<i32>,
    /// False while the original message still has to be requested.
    pub loaded: bool,
}

/// Where a custom emoji stands in a line, and its id.
pub type Mark = (std::ops::Range<usize>, i64);

pub fn marks(entities: &[Entity]) -> Vec<Mark> {
    let mark = |entity: &Entity| match entity.kind {
        Kind::Custom(id) => Some((entity.range.clone(), id)),
        _ => None,
    };
    entities.iter().filter_map(mark).collect()
}

/// What stands for each sign that is hidden, where a text is shown in short
/// and nothing opens it
pub const COVER: char = '\u{259A}';

/// A text with its spoilers covered: TextWithPermanentSpoiler of
/// notifications_manager.cpp. With it are the custom emoji still seen in it.
pub fn covered(text: &str, entities: &[Entity]) -> (String, Vec<Mark>) {
    let hidden = |at: usize| entities.iter().any(|e| e.kind == Kind::Spoiler && e.range.contains(&at));
    let until = |end: usize| -> String {
        let seen = text.char_indices().take_while(|(at, _)| *at < end);
        seen.map(|(at, sign)| if hidden(at) { COVER } else { sign }).collect()
    };
    let moved = |(range, id): Mark| {
        let start = until(range.start).len();
        (start..start + range.len(), id)
    };
    let marks = marks(entities).into_iter().filter(|(range, _)| !hidden(range.start));
    (until(text.len()), marks.map(moved).collect())
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MediaKind {
    Photo,
    Sticker,
    Video,
    /// A silent film that plays on its own
    Gif,
    /// A round video message
    Circle,
}

/// A voice message or file: a button with a name or waveform beside it.
#[derive(Clone, Debug)]
pub struct Card {
    pub file: i32,
    pub size: i64,
    pub kind: CardKind,
}

#[derive(Clone, Debug)]
pub enum CardKind {
    /// `shape` holds loudness from 0 to 31.
    Voice { seconds: i32, shape: Vec<u8>, heard: bool },
    /// `thumb` is the small picture that came with it.
    Document { name: String, thumb: Option<Box<Media>> },
    /// A call that is over; `lost` when nobody answered
    Call {
        title: String,
        video: bool,
        lost: bool,
        seconds: i32,
        /// Whether it is a call by link, which can be joined
        group: bool,
    },
    /// Music; `cover` is the file of its small picture.
    Song { name: String, seconds: i32, cover: Option<i32> },
    /// A point on a map
    Place {
        latitude: f64,
        longitude: f64,
        title: String,
        about: String,
        live: crate::messages::places::Live,
    },
    /// A person; `user` is zero when they are not in Telegram.
    Contact { user: i64, name: String, phone: String },
}

impl Card {
    pub fn label(&self) -> &str {
        match &self.kind {
            CardKind::Voice { .. } => t("lng_in_dlg_audio"),
            CardKind::Document { name, .. } | CardKind::Song { name, .. } => name,
            CardKind::Call { title, .. } | CardKind::Place { title, .. } => title,
            CardKind::Contact { .. } => t("lng_in_dlg_contact"),
        }
    }
}

/// The film behind a video's picture.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Clip {
    pub file: i32,
    pub seconds: i32,
}

/// A picture inside a message.
#[derive(Clone, Debug)]
pub struct Media {
    pub kind: MediaKind,
    /// What stands for the picture where only text fits.
    pub label: String,
    /// Key of the downloaded file in `Rustgram::files`. Zero if there is no picture.
    pub file: i32,
    /// The largest version of a photo, for the whole screen
    pub full: i32,
    /// A small version for the grid in a profile
    pub thumb: i32,
    /// The file of an animated sticker; `file` is then its still picture.
    pub motion: Option<i32>,
    pub clip: Option<Clip>,
    pub width: f32,
    pub height: f32,
    /// A tiny blurred version shown until the file arrives.
    pub preview: Option<std::sync::Arc<gpui::Image>>,
    /// Covered until the user clicks it
    pub veiled: bool,
}

/// A custom emoji: the usual one that stands for it, and its own picture.
#[derive(Clone, Debug)]
pub struct CustomEmoji {
    pub emoji: String,
    pub media: Option<Media>,
}

/// A sticker in the panel.
#[derive(Clone, Debug)]
pub struct StickerItem {
    /// TDLib file ids: what to send and what to show.
    pub file: i32,
    pub thumbnail: i32,
    pub animated: bool,
    pub width: f32,
    pub height: f32,
    pub emoji: String,
    /// The set it is from, or zero
    pub set: i64,
    /// The file with the effect of a Premium sticker, or zero
    pub effect: i32,
    /// The number of a custom emoji, or zero
    pub custom: i64,
}

impl StickerItem {
    pub fn media(&self) -> Media {
        let file = if self.animated { self.thumbnail } else { self.file };
        Media {
            kind: MediaKind::Sticker,
            label: say("own_sticker", &[("emoji", &self.emoji)]),
            file,
            full: file,
            thumb: file,
            motion: self.animated.then_some(self.file),
            clip: None,
            width: self.width,
            height: self.height,
            preview: None,
            veiled: false,
        }
    }
}

/// Shrinks a picture to fit the limits, keeping its proportions.
pub fn fit(width: f32, height: f32, max_width: f32, max_height: f32) -> (f32, f32) {
    let (width, height) = (width.max(1.), height.max(1.));
    let ratio = (max_width / width).min(max_height / height).min(1.);
    ((width * ratio).round().max(1.), (height * ratio).round().max(1.))
}

#[derive(Clone, Debug, PartialEq)]
pub enum ReactionKind {
    Emoji(String),
    /// A custom emoji by its id
    Custom(i64),
    Paid,
}

#[derive(Clone, Debug)]
pub struct Reaction {
    pub kind: ReactionKind,
    pub count: i32,
    pub chosen: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ButtonLook {
    Usual,
    Primary,
    Danger,
    Success,
}

/// What pressing a button of a bot does.
#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    /// Like `Callback`, but the password has to be entered
    Secret(String),
    Url(String),
    /// Opens a site and may sign the user in there.
    Login { url: String, button: i64 },
    /// The bot gets this data.
    Callback(String),
    Copy(String),
    User(i64),
    /// Sends the text of the button.
    Text(String),
    /// Sends the user's phone number.
    Phone,
    /// Opens this mini app.
    App(String),
    /// Opens it from below the composer, where it may answer the bot.
    KeyboardApp { url: String, text: String },
    /// Pays the invoice of the message.
    Buy,
    /// Opens the game of the message.
    Game,
    /// Begins a question to the bot, in this chat or in one of these kinds.
    Inline { question: String, to: Option<tdlib_rs::types::TargetChatTypes> },
    /// Sends a place.
    Place,
    /// Makes a poll, or only a quiz.
    Poll { quiz: bool },
    /// Decides about the suggested post above it.
    Suggest(crate::suggest::Choice),
    /// Chooses people or a chat for the bot.
    Hand { button: i32, want: crate::bots::asks::Want },
}

#[derive(Clone, Debug)]
pub struct Button {
    pub text: String,
    pub look: ButtonLook,
    pub press: Press,
}

/// The buttons of a bot below the composer.
#[derive(Clone, Debug, Default)]
pub struct Keyboard {
    /// The message that brought it
    pub message: i64,
    pub rows: Vec<Vec<Button>>,
    pub one_time: bool,
    /// Nothing hides it in a chat with the bot
    pub lasting: bool,
    /// The bot did not ask to make it as small as it can be
    pub tall: bool,
    /// The bot waits for an answer to its message
    pub force: bool,
    /// What the empty field says
    pub hint: String,
    /// The user has hidden it, or used one that is for one time
    pub hidden: bool,
}

#[derive(Clone, Debug)]
pub struct PollChoice {
    pub text: String,
    pub votes: i32,
    pub percent: i32,
    pub chosen: bool,
}

#[derive(Clone, Debug)]
pub struct Poll {
    pub question: String,
    pub options: Vec<PollChoice>,
    pub total: i32,
    pub anonymous: bool,
    pub closed: bool,
    pub multiple: bool,
    /// The right answer of a quiz, negative while it is unknown
    pub quiz: Option<i32>,
}

impl Poll {
    pub fn shows_results(&self) -> bool {
        self.closed || self.options.iter().any(|option| option.chosen)
    }

    /// Votes without Telegram, in the made-up chats.
    pub fn vote(&mut self, options: &[usize]) {
        self.total += 1;
        for (i, option) in self.options.iter_mut().enumerate() {
            if options.contains(&i) {
                option.chosen = true;
                option.votes += 1;
            }
            option.percent = (option.votes * 100 + self.total / 2) / self.total;
        }
    }

    /// Takes that vote back.
    pub fn unvote(&mut self) {
        self.total -= 1;
        for option in &mut self.options {
            option.votes -= i32::from(std::mem::take(&mut option.chosen));
            let whole = self.total.max(1);
            option.percent = (option.votes * 100 + whole / 2) / whole;
        }
    }
}

/// Who wrote a forwarded message first
#[derive(Clone, Debug, PartialEq)]
pub struct Origin {
    /// Zero when it is hidden
    pub id: i64,
    pub name: String,
}

#[derive(Clone, Debug, Default)]
pub struct Message {
    pub id: i64,
    pub out: bool,
    pub sender_id: i64,
    pub sender: String,
    pub text: String,
    /// Unix time.
    pub date: i64,
    /// When it was changed last, zero if it was not
    pub edited: i64,
    pub pinned: bool,
    pub origin: Option<Origin>,
    /// When a forwarded one was written first, and when the one it was taken from was
    pub written: Option<(i64, i64)>,
    pub reply: Option<Reply>,
    /// `text` is the caption when there is a picture or card.
    pub media: Option<Media>,
    /// The moving picture of a single emoji, or the effect of a Premium sticker
    pub lively: Option<Media>,
    pub card: Option<Card>,
    /// The photos and videos that cost stars; the first one is `media` too.
    pub paid: Option<crate::stars::post::Paid>,
    /// A gift, shown as a card under the words
    pub gift: Option<crate::gifts::Told>,
    /// Links and formatting of `text`
    pub entities: Vec<Entity>,
    pub buttons: Vec<Vec<Button>>,
    /// What is offered for it to be published by the channel
    pub offer: Option<crate::suggest::Offer>,
    /// What is told of the decision about such a post, with `**bold**` words
    pub decided: Option<String>,
    /// A post that somebody has paid the channel for, with Toncoins if so
    pub sold: Option<bool>,
    pub reactions: Vec<Reaction>,
    pub poll: Option<Poll>,
    pub tasks: Option<crate::messages::tasks::Tasks>,
    /// A giveaway, or how one has ended
    pub raffle: Option<Box<crate::premium::giveaway::Raffle>>,
    /// The chat and number of a story that was passed on
    pub story: Option<(i64, i32)>,
    /// The number of comments, if a post can have them
    pub comments: Option<i32>,
    /// The last ones who commented, up to three, and whether the user has
    /// read the comments before and not all of them now
    pub repliers: Vec<i64>,
    pub fresh_comments: bool,
    /// Who has given each reaction, where Telegram tells it: up to three for one
    pub given: Vec<(ReactionKind, Vec<i64>)>,
    /// The first message of the thread this one belongs to, or zero
    pub thread: i64,
    /// Pictures sent together have the same number; zero for all others
    pub album: i64,
    /// The picture disappears after it was looked at, so it is only shown on request.
    pub vanishes: bool,
    /// It is deleted after a while: the timer of the chat was on when it came.
    pub deletes: bool,
    /// Its text may not be copied: `noforwards` of the message or its chat
    pub kept: bool,
    /// Said in the middle of the chat, without a bubble. The number is that of
    /// the message it is about, or zero.
    pub service: Option<i64>,
    /// What is behind the link in the text
    pub page: Option<crate::messages::previews::Page>,
    /// Whether Telegram can tell in short what it says
    pub sums: bool,
    /// What was found out about the text by others
    pub fact: Option<gpui::SharedString>,
    /// How many answers a message of a group has
    pub replies: i32,
    /// How many people have seen a post, and who signed it
    pub views: i32,
    pub signature: String,
    /// The number of the effect it came with, or zero
    pub effect: i64,
    /// The username of the bot that helped to write it
    pub via: String,
    pub way: Way,
}

/// How far a message of the user has come
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Way {
    #[default]
    Sent,
    Sending,
    /// Telegram did not take it; it can be sent again.
    Failed,
}

/// Room for the eye before the number of views
pub const EYE: &str = "\u{2003}\u{2002}";

/// The same room for the arrow before the number of answers
pub const ARROW: &str = "\u{2002}\u{2003}";

impl Message {
    /// The message in one line, for the chat list and quotes.
    /// Whether another photo, video or file can take the place of this one
    pub fn may_swap(&self) -> bool {
        let media = self.media.as_ref().is_some_and(|media| {
            media.kind == MediaKind::Photo
                || media.clip.is_some() && media.kind != MediaKind::Circle
        });
        let card = self.card.as_ref().is_some_and(|card| {
            matches!(card.kind, CardKind::Document { .. } | CardKind::Song { .. })
        });
        (media || card) && !self.vanishes
    }

    pub fn preview(&self) -> String {
        if let Some(poll) = &self.poll {
            return format!("📊 {}", poll.question).replace('\n', " ");
        }
        if let Some(tasks) = &self.tasks {
            return format!("☑ {}", tasks.title).replace('\n', " ");
        }
        if let Some(raffle) = &self.raffle {
            return raffle.title();
        }
        // The picture of a gift has no name.
        let label = self.media.as_ref().map(|media| media.label.as_str());
        let label = label.filter(|label| !label.is_empty());
        let text = match label.or(self.card.as_ref().map(Card::label)) {
            Some(label) if self.text.is_empty() => label.to_string(),
            Some(label) => format!("{label}, {}", self.text),
            None => self.text.clone(),
        };
        text.replace('\n', " ")
    }

    /// Whether its author has hidden a part of the text. Such a message
    /// never is large emoji: String::toIsolatedEmoji of text.cpp.
    pub fn hides(&self) -> bool {
        self.entities.iter().any(|entity| entity.kind == Kind::Spoiler)
    }

    /// The preview for wherever nothing opens a spoiler: what is hidden stays so.
    pub fn covered(&self) -> String {
        let mut line = self.preview();
        if self.hides() && self.poll.is_none() && self.tasks.is_none() {
            // The text stands at the end, after what the message is.
            line.truncate(line.len() - self.text.len());
            line += &covered(&self.text, &self.entities).0.replace('\n', " ");
        }
        line
    }

    /// The custom emoji in what `covered` gives.
    pub fn marks(&self) -> Vec<Mark> {
        let mut marks = covered(&self.text, &self.entities).1;
        if marks.is_empty() || self.poll.is_some() || self.tasks.is_some() {
            return Vec::new();
        }
        // The text stands at the end, after what the message is.
        let skip = self.preview().len() - self.text.len();
        for (range, _) in &mut marks {
            *range = range.start + skip..range.end + skip;
        }
        marks
    }

    /// The time in the corner.
    pub fn stamp(&self) -> String {
        // A message that was not sent to anybody yet: a quick reply
        let time = if self.date == 0 { String::new() } else { clock(self.date) };
        let time = if self.edited != 0 { say("own_edited_2", &[("time", &time)]) } else { time };
        let time = match self.signature.as_str() {
            "" => time,
            name => format!("{}, {time}", name.chars().take(24).collect::<String>()),
        };
        let time = match self.views {
            ..=0 if self.effect != 0 => format!("{}{time}", crate::messages::effects::ROOM),
            ..=0 => time,
            count => format!("{EYE}{}  {time}", crate::messages::interact::short_count(count)),
        };
        match self.replies {
            ..=0 => time,
            count => format!("{ARROW}{}  {time}", crate::messages::interact::short_count(count)),
        }
    }

    pub fn as_reply(&self) -> Reply {
        Reply {
            message_id: self.id,
            author_id: self.sender_id,
            author: self.sender.clone(),
            text: self.covered(),
            custom: self.marks(),
            quote: None,
            loaded: true,
        }
    }
}

/// The usual list and the archive among the folders
pub const ALL: i32 = 0;
pub const ARCHIVE: i32 = -1;

/// A folder of chats.
#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub id: i32,
    pub name: String,
    pub icon: &'static str,
    /// Of its label on chats; negative without one
    pub color: i32,
    /// Whether the user has given links to it: hasMyLinks
    pub links: bool,
}

/// Telegram Desktop's icon for the name that Telegram gives to it.
pub fn folder_icon(name: &str) -> &'static str {
    match name {
        "All" => "folders_folders_all",
        "Unread" => "folders_folders_unread",
        "Unmuted" => "folders_folders_unmuted",
        "Bots" => "folders_folders_bots",
        "Channels" => "folders_folders_channels",
        "Groups" => "folders_folders_group",
        "Private" => "folders_folders_private",
        "Setup" => "folders_folders_setup",
        "Cat" => "folders_folders_cat",
        "Crown" => "folders_folders_crown",
        "Favorite" => "folders_folders_favorite",
        "Flower" => "folders_folders_flower",
        "Game" => "folders_folders_game",
        "Home" => "folders_folders_home",
        "Love" => "folders_folders_love",
        "Mask" => "folders_folders_mask",
        "Party" => "folders_folders_party",
        "Sport" => "folders_folders_sport",
        "Study" => "folders_folders_study",
        "Trade" => "folders_folders_trade",
        "Travel" => "folders_folders_travel",
        "Work" => "folders_folders_work",
        "Airplane" => "folders_folders_airplane",
        "Book" => "folders_folders_book",
        "Light" => "folders_folders_light",
        "Like" => "folders_folders_like",
        "Money" => "folders_folders_money",
        "Note" => "folders_folders_note",
        "Palette" => "folders_folders_palette",
        _ => "folders_folders_custom",
    }
}

#[derive(Clone, Debug)]
pub struct Chat {
    pub id: i64,
    /// The person in a private chat, otherwise the chat itself
    pub peer: i64,
    pub kind: ChatKind,
    pub title: String,
    pub photo: Option<std::path::PathBuf>,
    pub status: String,
    pub online: bool,
    pub muted: bool,
    pub unread: i32,
    /// Marked as unread by the user
    pub marked: bool,
    pub draft: Option<crate::chats::drafts::Draft>,
    /// Whether its messages may be deleted for the user alone, and for everyone
    pub erase: (bool, bool),
    /// Whether its messages may not be passed on or copied
    pub protected: bool,
    /// Whether the bar that translates all of it is wanted there
    pub translatable: bool,
    /// Outgoing messages up to this id have been read.
    pub read_outbox: i64,
    /// Incoming ones up to this id have been read.
    pub read_inbox: i64,
    /// Mentions of the user and reactions to their messages that were not seen
    pub mentions: i32,
    pub hearts: i32,
    /// The folders the chat is in, with its sort key there and whether it is pinned
    pub lists: HashMap<i32, (i64, bool)>,
    pub last: Option<Message>,
    /// Oldest first.
    pub messages: Vec<Message>,
    pub loaded: bool,
    /// Older messages are only known from comments, with gaps between them.
    pub start: i64,
    /// Newer messages are not shown yet, after an old one was opened.
    pub end: i64,
    /// Whether there is nothing older
    pub complete: bool,
    /// Whether the next part has been asked for
    pub loading: bool,
    /// Whether the user is in the group or channel
    pub joined: bool,
    /// Whether the group has topics, and whether the user runs it
    pub forum: bool,
    pub manages: bool,
    /// What the user may do there
    pub power: crate::groups::manage::Power,
    /// The number of its call, or zero
    pub room: i32,
    /// People who wait to be let in
    pub requests: i32,
    /// How many of a group are there now, and what is offered above the chat
    pub present: i32,
    pub offer: Option<crate::people::strangers::Offer>,
    pub secret: Option<crate::chats::secret::Secret>,
    /// After how many seconds messages disappear, or zero
    pub timer: i32,
    /// Commands of a bot and what they do
    pub commands: Vec<(String, String)>,
    /// The text and address of the mini app that a bot offers instead of them
    pub app: Option<(String, String)>,
    pub keyboard: Option<Keyboard>,
    /// The message whose keyboard should be shown, or zero
    pub keyboard_message: i64,
    /// The theme and the wallpaper of this chat alone
    pub look: String,
    pub wall: Option<crate::chats::wall::Wall>,
    /// A bot, and whether it has an app of its own to open
    pub bot: bool,
    pub main_app: bool,
    /// Whether somebody is in its call now, and whether somebody speaks there
    pub calling: bool,
    pub speaking: bool,
    /// Whether the user pays stars to be in the channel
    pub subscribed: bool,
    /// Why Telegram has put it above the other chats
    pub promo: Option<Promo>,
}

/// A chat that stands on top without the user having put it there
#[derive(Clone, Debug, PartialEq)]
pub enum Promo {
    /// The channel of those who run the proxy
    Proxy,
    /// An announcement, with its words
    News(String),
}

impl Chat {
    pub fn new(id: i64, kind: ChatKind, title: impl Into<String>) -> Self {
        Self {
            id,
            peer: id,
            kind,
            title: title.into(),
            photo: None,
            status: String::new(),
            online: false,
            muted: false,
            unread: 0,
            marked: false,
            draft: None,
            erase: (true, true),
            protected: false,
            translatable: false,
            read_outbox: 0,
            read_inbox: 0,
            mentions: 0,
            hearts: 0,
            lists: HashMap::new(),
            last: None,
            messages: Vec::new(),
            loaded: false,
            start: i64::MAX,
            end: i64::MAX,
            complete: false,
            loading: false,
            joined: true,
            forum: false,
            manages: false,
            power: Default::default(),
            room: 0,
            requests: 0,
            present: 0,
            offer: None,
            secret: None,
            timer: 0,
            commands: Vec::new(),
            app: None,
            keyboard: None,
            keyboard_message: 0,
            look: String::new(),
            wall: None,
            bot: false,
            main_app: false,
            calling: false,
            speaking: false,
            subscribed: false,
            promo: None,
        }
    }

    /// An order of zero takes the chat out of the folder.
    pub fn place(&mut self, folder: i32, order: i64, pinned: bool) {
        if order == 0 {
            self.lists.remove(&folder);
        } else {
            self.lists.insert(folder, (order, pinned));
        }
    }
}

/// Telegram glues messages of one author sent within this many seconds.
const ATTACH_SECONDS: i64 = 900;

pub fn attached(earlier: &Message, later: &Message) -> bool {
    earlier.service.is_none()
        && later.service.is_none()
        && earlier.out == later.out
        && earlier.sender_id == later.sender_id
        && later.date - earlier.date < ATTACH_SECONDS
        && day(earlier.date) == day(later.date)
}

/// A time zone and the days on which its clocks are turned, as Windows has it
#[repr(C)]
struct Zone {
    bias: i32,
    standard_name: [u16; 32],
    standard_date: [u16; 8],
    standard_bias: i32,
    daylight_name: [u16; 32],
    daylight_date: [u16; 8],
    daylight_bias: i32,
    key: [u16; 128],
    /// The days are the same in every year.
    fixed: u8,
}

/// What a clock in that zone, or in the one of this computer, shows at a
/// moment, in seconds more than the time of Unix
fn offset_in(zone: Option<&Zone>, date: i64) -> i64 {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn SystemTimeToTzSpecificLocalTimeEx(zone: *const Zone, utc: *const [u16; 8], local: *mut [u16; 8]) -> i32;
    }
    // Telegram tells of no others.
    let date = date.clamp(0, u32::MAX.into());
    let ((year, month, day), second) = (civil(date.div_euclid(86400)), date.rem_euclid(86400));
    let [hour, minute, rest] = [second / 3600, second / 60 % 60, second % 60].map(|part| part as u16);
    let utc = [year as u16, month as u16, 0, day as u16, hour, minute, rest, 0];
    let mut local = [0; 8];
    // SAFETY: the structs mirror DYNAMIC_TIME_ZONE_INFORMATION and SYSTEMTIME
    // and are plain data; no zone means the one of this computer.
    let done = unsafe { SystemTimeToTzSpecificLocalTimeEx(zone.map_or(std::ptr::null(), |zone| zone), &utc, &mut local) };
    let [year, month, _, day, hour, minute, second, _] = local.map(i64::from);
    if done == 0 { 0 } else { days(year, month as u32, day as u32) * 86400 + hour * 3600 + minute * 60 + second - date }
}

/// Seconds to add to this moment to get what the clock here shows then: in
/// summer it may be an hour more than in winter.
pub fn utc_offset(date: i64) -> i64 {
    /// Nobody turns the clocks twice in so short a time.
    const PART: i64 = 6 * 3600;
    thread_local! {
        /// The same from the beginning to the end of a part of a day, or nothing
        static KNOWN: std::cell::RefCell<HashMap<i64, Option<i64>>> = Default::default();
    }
    let part = date.div_euclid(PART);
    let known = KNOWN.with_borrow_mut(|known| {
        *known.entry(part).or_insert_with(|| {
            let first = offset_in(None, part * PART);
            (first == offset_in(None, (part + 1) * PART)).then_some(first)
        })
    });
    known.unwrap_or_else(|| offset_in(None, date))
}

/// The moment at which the clock here shows `local`, given as seconds since
/// 1970 by that clock
pub fn from_local(local: i64) -> i64 {
    from_clock(utc_offset, local)
}

fn from_clock(offset: impl Fn(i64) -> i64, local: i64) -> i64 {
    // The first step may be on the wrong side of the hour that is turned.
    local - offset(local - offset(local))
}

pub fn now() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs() as i64)
}

/// Local day number since the epoch.
pub fn day(date: i64) -> i64 {
    (date + utc_offset(date)).div_euclid(86400)
}

/// The length of a video, as `1:05` or `1:02:03`.
pub fn duration(seconds: i32) -> String {
    let s = seconds.max(0);
    match s / 3600 {
        0 => format!("{}:{:02}", s / 60, s % 60),
        hours => format!("{hours}:{:02}:{:02}", s / 60 % 60, s % 60),
    }
}

/// How much of a file has been transferred, as `3,2 / 10,1 МБ`.
pub fn transferred(done: i64, total: i64) -> String {
    let tenths = |bytes: i64| {
        let tenths = bytes.max(0) * 10 / (1 << 20);
        format!("{},{}", tenths / 10, tenths % 10)
    };
    say("own_mb", &[("value", &tenths(done)), ("value2", &tenths(total))])
}

pub fn file_size(bytes: i64) -> String {
    let (unit, name) = match bytes {
        ..1024 => return say("own_b", &[("value", &bytes.max(0))]),
        ..0x10_0000 => (1 << 10, t("lng_size_kilobytes")),
        ..0x4000_0000 => (1 << 20, t("lng_size_megabytes")),
        _ => (1 << 30, t("lng_size_gigabytes")),
    };
    let tenths = bytes / (unit / 10).max(1);
    format!("{},{} {name}", tenths / 10, tenths % 10)
}

pub fn clock(date: i64) -> String {
    let s = (date + utc_offset(date)).rem_euclid(86400);
    format!("{:02}:{:02}", s / 3600, s / 60 % 60)
}

/// Days since the epoch to (year, month, day), proleptic Gregorian.
pub fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719468;
    let era = z.div_euclid(146097);
    let doe = z.rem_euclid(146097);
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

/// The number of a day in the same calendar.
pub fn days(year: i64, month: u32, day: u32) -> i64 {
    let year = year - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let yoe = year.rem_euclid(400);
    let month = month as i64;
    let doy = (153 * (if month > 2 { month - 3 } else { month + 9 }) + 2) / 5 + day as i64 - 1;
    era * 146097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719468
}

/// The date column of the chat list: time today, weekday this week, else a date.
pub fn list_date(date: i64) -> String {
    let d = day(date);
    let age = day(now()) - d;
    if age <= 0 {
        clock(date)
    } else if age < 7 {
        // 1970-01-01 was a Thursday.
        [t("lng_weekday1"), t("lng_weekday2"), t("lng_weekday3"), t("lng_weekday4"), t("lng_weekday5"), t("lng_weekday6"), t("lng_weekday7")][(d + 3).rem_euclid(7) as usize].into()
    } else {
        let (y, m, d) = civil(d);
        format!("{d:02}.{m:02}.{y}")
    }
}

/// A date with its time in numbers, as `05.01.2026 12:38`.
pub fn exact(date: i64) -> String {
    let (year, month, day) = civil(day(date));
    format!("{day:02}.{month:02}.{year} {}", clock(date))
}

/// A date with its time, as `сегодня в 12:38`.
pub fn date_time(date: i64) -> String {
    let day = match day(now()) - day(date) {
        0 => t("own_today_2").into(),
        1 => t("lng_polls_vote_yesterday").into(),
        _ => day_label(date),
    };
    say("own_at", &[("day", &day), ("value", &clock(date))])
}

/// The floating day label inside a chat.
pub fn day_label(date: i64) -> String {
    let (y, m, d) = civil(day(date));
    day_words(d as i32, m as i32, (y != civil(day(now())).0).then_some(y as i32))
}

/// A day of a month (1 to 12) in the order of the chosen language.
pub fn day_words(day: i32, month: i32, year: Option<i32>) -> String {
    let (day, month) = (day.to_string(), tf(&format!("lng_month_day{}", month.clamp(1, 12)), &[]));
    match year.map(|year| year.to_string()) {
        Some(year) => tf("lng_month_day_year", &[("day", &day), ("month", &month), ("year", &year)]),
        None => tf("lng_month_day", &[("day", &day), ("month", &month)]),
    }
}

/// Up to two initials, as on Telegram's placeholder avatars.
pub fn initials(name: &str) -> String {
    let mut words = name
        .split_whitespace()
        .filter_map(|w| w.chars().find(|ch| ch.is_alphanumeric()));
    let first = words.next();
    let last = words.next_back();
    first.into_iter().chain(last).flat_map(char::to_uppercase).collect()
}

/// Files of the made-up chats, under the ids that `demo_media` uses.
/// Somewhere in the sea, so that it is nobody's home
pub const DEMO_PLACE: (f64, f64) = (10., -30.);

pub const DEMO_FILES: [(i32, &str); 10] = [
    (77, "map.png"),
    (1, "photo.jpg"),
    (2, "sticker.webp"),
    (3, "sticker.tgs"),
    (4, "sticker.webm"),
    (5, "video.jpg"),
    (6, "video.mp4"),
    (7, "circle.mp4"),
    (8, "voice.ogg"),
    (9, "photo.jpg"),
];

pub fn demo_stickers() -> Vec<StickerItem> {
    [(2, 2, false), (3, 0, true), (4, 0, true)]
        .map(|(file, thumbnail, animated)| StickerItem {
            file,
            thumbnail,
            animated,
            width: 512.,
            height: 512.,
            emoji: "😺".into(),
            set: 1,
            effect: if file == 4 { 3 } else { 0 },
            custom: 0,
        })
        .to_vec()
}

pub fn demo_media(kind: MediaKind) -> Media {
    let (file, label, width, height) = match kind {
        MediaKind::Photo => (1, "Фотография", 800., 534.),
        MediaKind::Sticker => (2, "😺 Стикер", 512., 512.),
        MediaKind::Video => (5, "Видео", 640., 360.),
        MediaKind::Gif => (5, "GIF", 640., 360.),
        MediaKind::Circle => (0, "Видеосообщение", 384., 384.),
    };
    let clip = match kind {
        MediaKind::Video | MediaKind::Gif => Some(Clip { file: 6, seconds: 3 }),
        MediaKind::Circle => Some(Clip { file: 7, seconds: 4 }),
        _ => None,
    };
    let motion = clip.filter(|_| kind != MediaKind::Video).map(|clip| clip.file);
    Media { kind, label: label.into(), file, full: file, thumb: file, motion, clip, width, height, preview: None, veiled: false }
}

pub fn demo_folders() -> Vec<Folder> {
    [(ALL, "Все чаты", "All"), (1, "Личные", "Private"), (2, "Настолки и игры", "Game"), (3, "Новости", "Channels")]
        .map(|(id, name, icon)| Folder { id, name: name.into(), icon: folder_icon(icon), color: id + 1, links: id == 3 })
        .to_vec()
}

impl Chat {
    /// Older messages of the made-up chats, 30 at a time.
    pub fn make_up_older(&mut self) {
        let date = self.messages.first().map_or_else(now, |m| m.date);
        let start = self.start - 30;
        let older = (0..30).map(|i| Message {
            id: start + i,
            sender_id: 21 + i % 3,
            sender: ["Кирилл", "Лена", "Тимур"][(i % 3) as usize].into(),
            text: format!("Старое сообщение {}", start + i),
            date: date - (30 - i) * 1800,
            ..Message::default()
        });
        self.messages.splice(0..0, older);
        self.start = start;
        self.complete = start <= -90;
    }
}

/// The made-up group with the comments of the channel
pub const DEMO_COMMENTS: i64 = 102;
/// Stands for a custom emoji
pub const DEMO_EMOJI: i64 = 9001;

/// Formats the first place where `part` stands.
fn mark(message: &mut Message, part: &str, kind: Kind) {
    let start = message.text.find(part).expect("part of the text");
    message.entities.push(Entity { range: start..start + part.len(), kind });
}

fn demo_bot(bot: &mut Chat) {
    bot.bot = true;
    bot.status = "бот".into();
    bot.app = Some(("Карта".into(), crate::bots::webapp::DEMO.into()));
    bot.commands = [("start", "Начать сначала"), ("weather", "Погода сейчас"), ("help", "Что умеет бот")]
        .map(|(name, about)| (name.to_string(), about.to_string()))
        .to_vec();
    let button = |text: &str, look, press| Button { text: text.into(), look, press };
    let text = |text: &str| button(text, ButtonLook::Usual, Press::Text(text.into()));
    bot.keyboard = Some(Keyboard {
        message: 1,
        rows: vec![
            vec![text("☀️ Сегодня"), text("Завтра"), text("Неделя")],
            vec![
                button("Отправить мой номер", ButtonLook::Usual, Press::Phone),
                button(
                    "Выбрать друзей",
                    ButtonLook::Usual,
                    Press::Hand {
                        button: 1,
                        want: crate::bots::asks::Want::People { bots: Some(false), premium: None, most: 2 },
                    },
                ),
            ],
        ],
        ..Keyboard::default()
    });
    let hello = &mut bot.messages[1];
    mark(hello, "Погодный бот", Kind::Bold);
    mark(hello, "курсив", Kind::Italic);
    mark(hello, "зачёркнутое", Kind::Strike);
    mark(hello, "подчёркнутое", Kind::Underline);
    mark(hello, "секрет 🤫", Kind::Spoiler);
    mark(hello, "example.com", Kind::Link(Link::Url("example.com".into())));
    mark(hello, "на сайте", Kind::Link(Link::Hidden("https://example.com/weather?from=bot".into())));
    mark(hello, "@example", Kind::Link(Link::Mention("@example".into())));
    mark(hello, "/weather", Kind::Link(Link::Command("/weather".into())));
    mark(hello, "#погода", Kind::Link(Link::Tag("#погода".into())));
    mark(hello, "code 42", Kind::Code);
    mark(hello, "Цитата занимает своё место и может быть длиннее одной строки.", Kind::Quote(false));
    mark(hello, "fn main() {\n    println!(\"hi\");\n}", Kind::Pre("rust".into()));
    let folded = "Свёрнутая цитата показывает только начало.\nВторая строка этой цитаты.\nТретья строка.\nЧетвёртую видно после нажатия.\nИ пятую тоже.";
    hello.text += &format!("\n{folded}\nСамое важное с 0:42");
    mark(hello, folded, Kind::Quote(true));
    mark(hello, "0:42", Kind::Link(Link::Time(42)));
    let press = |data: &str| Press::Callback(data.into());
    bot.messages[2].buttons = vec![
        vec![
            button("⬅️ Вчера", ButtonLook::Usual, press("a")),
            button("Завтра ➡️", ButtonLook::Usual, press("b")),
        ],
        vec![button("Открыть сайт", ButtonLook::Primary, Press::Url("https://example.com/".into()))],
        vec![
            button("Код", ButtonLook::Usual, Press::Copy("WEATHER-42".into())),
            button("Карта", ButtonLook::Usual, Press::App(crate::bots::webapp::DEMO.into())),
            button("Отписаться", ButtonLook::Danger, press("c")),
        ],
        vec![button("Заплатить 249 ₽", ButtonLook::Usual, Press::Buy), button("Играть", ButtonLook::Usual, Press::Game)],
        vec![button("Войти на сайт", ButtonLook::Usual, Press::Login { url: "https://example.com/".into(), button: 1 })],
        vec![button("Передать бота", ButtonLook::Usual, Press::Secret("own".into()))],
    ];
}

/// Made-up chats for looking at the interface without an account.
pub fn demo() -> Vec<Chat> {
    let today = now();
    let mut next = 0;
    let mut msg = |out: bool, sender_id: i64, sender: &str, text: &str, ago: i64| {
        next += 1;
        Message {
            id: next,
            out,
            sender_id,
            sender: sender.into(),
            text: text.into(),
            date: today - ago * 60,
            ..Message::default()
        }
    };

    let mut anya = Chat::new(3, ChatKind::Private, "Аня Ветрова");
    anya.status = "в сети".into();
    anya.online = true;
    anya.messages = vec![
        msg(false, 3, "Аня Ветрова", "Привет! 👋 Как продвигается клиент на Rust?", 1500),
        msg(true, 1, "Вы", "Привет. Окно уже рисуется, сейчас сверяю отступы", 1496),
        msg(true, 1, "Вы", "Цвета и иконки взял из исходников Telegram Desktop, поэтому они совпадают, а вот текст рисует другая библиотека, там нужно проверять", 1495),
        msg(false, 3, "Аня Ветрова", "😺", 34),
        msg(false, 3, "Аня Ветрова", "А без браузера внутри?", 34),
        msg(true, 1, "Вы", "Да, всё нативное 👍🏻🔥", 31),
        msg(false, 3, "Аня Ветрова", "🎉 Супер, покажешь вечером?", 12),
        msg(true, 1, "Вы", "Конечно", 11),
        msg(false, 3, "Аня Ветрова", "", 10),
        msg(true, 1, "Вы", "", 9),
        msg(false, 3, "Аня Ветрова", "А это вид с горы, загрузился сразу", 8),
        msg(true, 1, "Вы", "", 7),
    ];
    mark(&mut anya.messages[5], "🔥", Kind::Custom(DEMO_EMOJI));
    anya.messages[6].reply = Some(anya.messages[5].as_reply());
    anya.messages[3].lively = Some(demo_stickers()[1].media());
    anya.messages[8].media = Some(demo_media(MediaKind::Sticker));
    anya.messages[8].reply = Some(anya.messages[7].as_reply());
    anya.messages[9].media = Some(demo_stickers()[1].media());
    anya.messages[10].media = Some(demo_media(MediaKind::Photo));
    anya.messages[11].media = Some(demo_media(MediaKind::Video));
    anya.read_outbox = 6;
    let reaction = |emoji: &str, count, chosen| {
        Reaction { kind: ReactionKind::Emoji(emoji.into()), count, chosen }
    };
    anya.messages[2].reactions = vec![reaction("👍", 1, false)];
    anya.messages[10].reactions = vec![reaction("❤", 1, true)];
    anya.messages[11].reactions = vec![reaction("🔥", 1, false)];

    let mut group = Chat::new(12, ChatKind::Group, "Настолки по пятницам");
    group.status = "14 участников".into();
    group.present = 5;
    group.unread = 3;
    (group.mentions, group.hearts) = (1, 2);
    (group.manages, group.power) = (true, crate::groups::manage::Power::ALL);
    group.messages = vec![
        msg(false, 21, "Кирилл", "Кто сегодня будет?", 95),
        msg(false, 21, "Кирилл", "Я возьму «Каркассон» 🎲🏰", 94),
        msg(false, 33, "Лена Соколова", "Я и ещё один человек", 80),
        msg(true, 1, "Вы", "Буду к семи", 60),
        msg(true, 1, "Вы", "", 59),
        msg(false, 47, "Тимур", "Опоздаю минут на двадцать, начинайте без меня", 25),
        msg(false, 33, "Лена Соколова", "", 20),
        msg(false, 21, "Кирилл", "", 19),
    ];
    group.messages[1].pinned = true;
    group.messages[5].pinned = true;
    group.messages[5].origin = Some(Origin { id: 3, name: "Аня Ветрова".into() });
    let option = |text: &str, votes| PollChoice { text: text.into(), votes, percent: 0, chosen: false };
    let poll = Poll {
        question: "Во что играем сегодня?".into(),
        options: vec![option("Каркассон", 4), option("Колонизаторы 🐑", 2), option("Мафия", 1)],
        total: 7,
        anonymous: false,
        closed: false,
        multiple: true,
        quiz: None,
    };
    group.messages[6].poll = Some(poll.clone());
    group.messages[7].poll = Some(Poll {
        question: "Сколько граней у обычного кубика?".into(),
        options: vec![option("Четыре", 1), option("Шесть", 5)],
        total: 6,
        anonymous: true,
        multiple: false,
        quiz: Some(1),
        ..poll
    });

    group.messages[4].media = Some(demo_media(MediaKind::Photo));

    let mut media = Chat::new(13, ChatKind::Private, "Паша");
    media.status = "был(а) недавно".into();
    media.messages = vec![
        msg(false, 13, "Паша", "", 300),
        msg(true, 1, "Вы", "", 299),
        msg(false, 13, "Паша", "", 298),
        msg(true, 1, "Вы", "", 297),
        msg(false, 13, "Паша", "Вот снимок без сжатия", 296),
        msg(false, 13, "Паша", "", 295),
        msg(false, 13, "Паша", "", 294),
    ];
    let voice = |seconds, heard| {
        let shape = (0..100).map(|i| (i * i * 7 % 32) as u8 * ((i / 9 % 3) as u8 + 1) / 3).collect();
        Card { file: 8, size: 9000, kind: CardKind::Voice { seconds, shape, heard } }
    };
    media.messages[0].card = Some(voice(7, false));
    media.messages[1].card = Some(voice(45, true));
    media.messages[2].media = Some(demo_media(MediaKind::Circle));
    media.messages[3].media = Some(demo_media(MediaKind::Gif));
    let name = "Очень длинное имя файла, которое не влезет.jpg".to_string();
    media.messages[4].card = Some(Card { file: 9, size: 21959, kind: CardKind::Document { name, thumb: None } });

    let song = |name: &str, cover| {
        let kind = CardKind::Song { name: name.into(), seconds: 7, cover };
        Card { file: 8, size: 9000, kind }
    };
    media.messages[5].card = Some(song("Северный ветер – Дорога домой", Some(1)));
    media.messages[6].card = Some(song("Северный ветер – Первый снег", None));

    for (i, (kind, size)) in [
        (MediaKind::Photo, (600., 900.)),
        (MediaKind::Photo, (900., 600.)),
        (MediaKind::Video, (800., 800.)),
        (MediaKind::Photo, (900., 600.)),
        (MediaKind::Photo, (1000., 700.)),
    ]
    .into_iter()
    .enumerate()
    {
        let mut part = msg(false, 13, "Паша", if i == 0 { "Поездка на выходных" } else { "" }, 290);
        part.album = 900;
        part.media = Some(Media { width: size.0, height: size.1, ..demo_media(kind) });
        media.messages.push(part);
    }
    // Two captions are seen only in the menus of their pictures.
    for (text, veiled) in [("Утро на озере", false), ("Вечер там же", true)] {
        let mut part = msg(true, 1, "Вы", text, 280);
        part.album = 901;
        part.media = Some(Media { veiled, ..demo_media(MediaKind::Photo) });
        media.messages.push(part);
    }

    {
        use crate::messages::places::Live;
        let place = |title: &str, about: &str, live| {
            let (latitude, longitude) = DEMO_PLACE;
            CardKind::Place { latitude, longitude, title: title.into(), about: about.into(), live }
        };
        let person = |user, name: &str, phone: &str| {
            CardKind::Contact { user, name: name.into(), phone: phone.into() }
        };
        let cards = [
            (false, place("Геопозиция", "", Live::No)),
            (true, place("Кафе «Маяк»", "Набережная, 12", Live::No)),
            (false, place("Трансляция геопозиции", "", Live::Until(now() + 1800))),
            (false, person(3, "Аня Ветрова", "+1 555 0100")),
            (true, person(0, "Мастер по окнам", "+1 555 0101")),
        ];
        for (at, (out, kind)) in cards.into_iter().enumerate() {
            let (id, name) = if out { (1, "Вы") } else { (13, "Паша") };
            let mut message = msg(out, id, name, "", 289 - at as i64);
            message.card = Some(Card { file: 0, size: 0, kind });
            media.messages.push(message);
        }
    }

    {
        let page = |title: &str, large, film| crate::messages::previews::Page {
            url: "https://www.rust-lang.org/".into(),
            site: "Rust".into(),
            title: title.into(),
            text: "Язык, который помогает писать надёжные и быстрые программы.".into(),
            picture: Some(demo_media(MediaKind::Photo)),
            large,
            film,
            above: false,
            instant: !large,
            more: Vec::new(),
        };
        let mut small = msg(false, 13, "Паша", "Почитай: https://www.rust-lang.org/", 200);
        small.page = Some(page("Rust Programming Language", false, false));
        let mut large = msg(true, 1, "Вы", "https://www.rust-lang.org/", 199);
        large.page = Some(page("Видео о языке Rust", true, true));
        let mut pin = msg(false, 13, "Паша", "Паша закрепил(а) «Вот снимок без сжатия»", 198);
        pin.service = Some(5);
        let mut theme = msg(true, 1, "Вы", "Вы изменили тему чата", 197);
        theme.service = Some(0);
        let mut story = msg(false, 13, "Паша", "Закат 🌅", 202);
        story.story = Some((3, 1));
        story.origin = Some(Origin { id: 3, name: "Аня Ветрова".into() });
        let (width, height) = (720., 1280.);
        story.media = Some(Media { label: "История".into(), width, height, ..demo_media(MediaKind::Photo) });
        let mut gift = msg(false, 13, "Паша", "Паша отправил(а) подарок за 50 звёзд", 201);
        gift.service = Some(0);
        gift.media = Some(Media { label: String::new(), ..demo_media(MediaKind::Sticker) });
        let mut list = msg(false, 13, "Паша", "", 196);
        let task = |id, text: &str, done| crate::messages::tasks::Task { id, text: text.into(), done };
        list.tasks = Some(crate::messages::tasks::Tasks {
            title: "Собраться в поход".into(),
            list: vec![
                task(1, "Купить билеты 🎫", true),
                task(2, "Найти палатку", false),
                task(3, "Проверить погоду", false),
            ],
            mine: true,
            shared: true,
            grows: true,
            open: true,
        });
        let english = msg(false, 13, "Паша", "See you at the station at nine, don't be late!", 195);
        media.messages.extend([story, gift, small, large, pin, theme, list, english]);
    }

    let mut channel = Chat::new(101, ChatKind::Channel, "Новости Rust");
    channel.status = "12 480 подписчиков".into();
    channel.muted = true;
    channel.unread = 128;
    channel.messages = vec![msg(
        false,
        101,
        "Новости Rust",
        "Вышел новый стабильный выпуск компилятора 🦀 Подробности в блоге проекта.",
        180,
    )];

    let post = &mut channel.messages[0];
    (post.views, post.signature) = (12_480, "Редакция".into());
    post.sums = true;
    post.fact = Some("Выпуск и правда вышел, дата в посте верная.".into());
    mark(post, "новый стабильный выпуск", Kind::Bold);
    mark(post, "в блоге проекта", Kind::Link(Link::Hidden("https://blog.rust-lang.org/".into())));
    post.reactions = vec![
        reaction("🔥", 214, true),
        reaction("👍", 96, false),
        reaction("🎉", 1280, false),
        reaction("🦀", 41, false),
    ];
    (post.comments, post.repliers, post.fresh_comments) = (Some(3), vec![47, 33, 21], true);

    let mut comments = Chat::new(DEMO_COMMENTS, ChatKind::Group, "Новости Rust: обсуждение");
    comments.status = "3 210 участников".into();
    let mut root = channel.messages[0].clone();
    (root.id, root.comments, root.sender_id) = (1, None, 101);
    root.repliers.clear();
    comments.messages = vec![
        root,
        msg(false, 21, "Кирилл", "Наконец-то! Обновился за минуту", 170),
        msg(false, 33, "Лена Соколова", "А что с временем сборки?", 160),
        msg(false, 47, "Тимур", "У меня стало быстрее процентов на десять 🚀", 150),
    ];
    comments.messages[3].reply = Some(comments.messages[2].as_reply());
    comments.messages.iter_mut().for_each(|m| m.thread = 1);

    let mut bot = Chat::new(120, ChatKind::Private, "Погодный бот");
    bot.messages = vec![
        msg(true, 1, "Вы", "/start", 50),
        msg(
            false,
            120,
            "Погодный бот",
            "Привет! Я Погодный бот. Умею курсив, зачёркнутое, подчёркнутое и секрет 🤫\n\
             Подробнее: example.com или на сайте, автор @example\n\
             Нажмите /weather, метка #погода, промокод code 42\n\
             Цитата занимает своё место и может быть длиннее одной строки.\n\
             А это код:\nfn main() {\n    println!(\"hi\");\n}",
            49,
        ),
        msg(false, 120, "Погодный бот", "Сейчас −3°, лёгкий снег ❄️", 48),
    ];
    demo_bot(&mut bot);
    bot.messages[1].kept = true;

    let mut forum = Chat::new(77, ChatKind::Group, "Rust на кухне");
    forum.status = "1 204 участника".into();
    forum.unread = 15;
    (forum.forum, forum.manages) = (true, true);
    forum.power = crate::groups::manage::Power::ALL;
    forum.messages = [
        (5, msg(false, 21, "Кирилл", "Пишем по теме и не ругаемся", 9000)),
        (3, msg(false, 33, "Лена Соколова", "Вышла новая версия клиента", 700)),
        (3, msg(true, 1, "Вы", "Отлично, обновляюсь 🚀", 690)),
        (1, msg(false, 47, "Тимур", "Всем привет!", 640)),
        (2, msg(false, 47, "Тимур", "Как передать строку в функцию?", 560)),
        (2, msg(true, 1, "Вы", "Возьми &str, копировать ничего не нужно", 555)),
        (2, msg(false, 47, "Тимур", "Заработало, спасибо!", 550)),
        (4, msg(false, 21, "Кирилл", "Кто на выходных за город?", 500)),
    ]
    .map(|(topic, message)| Message { thread: topic, ..message })
    .to_vec();
    forum.messages[5].reply = Some(forum.messages[4].as_reply());

    let mut own = Chat::new(104, ChatKind::Channel, "Мой блог");
    own.status = "37 подписчиков".into();
    (own.manages, own.power) = (true, crate::groups::manage::Power::ALL);
    own.protected = true;
    own.messages = vec![msg(false, 104, "Мой блог", "Первая запись в блоге ✍️", 9500)];

    group.requests = 3;
    let mut secret = Chat::new(crate::telegram::td::SECRETS, ChatKind::Private, "Марина");
    (secret.peer, secret.secret, secret.timer) = (78, Some(crate::chats::secret::demo()), 3600);
    // Telegram erases it for both or not at all.
    secret.erase = (false, true);
    secret.status = "был(а) недавно".into();
    secret.messages = vec![
        msg(false, 78, "Марина", "Тут можно спокойно обсудить подарок", 3900),
        msg(true, 1, "", "Да, этот чат видим только мы", 3800),
        msg(false, 78, "Марина", "", 3700),
    ];
    let photo = Media {
        file: 0,
        thumb: 0,
        label: "Фотография с таймером".into(),
        ..demo_media(MediaKind::Photo)
    };
    (secret.messages[2].media, secret.messages[2].vanishes) = (Some(photo), true);

    let mut chats = vec![anya, group, media, channel, bot, forum, own, secret];
    for (id, title, text, ago, out, unread) in [
        (40, "Мама ❤️", "Позвони, как освободишься 😘", 240, false, 1),
        (55, "Игорь Панин", "Файл отправил на почту", 1700, true, 0),
        (62, "Доставка", "Ваш заказ передан курьеру", 2900, false, 0),
        (78, "Марина", "Спасибо!", 4400, false, 0),
        (81, "Сергей Дорохов", "Договорились, до понедельника", 7300, true, 0),
        (90, "Спортзал", "Расписание на праздники изменится", 21000, false, 0),
        (95, "Олег", "Ок", 30000, true, 0),
    ] {
        let mut chat = Chat::new(id, ChatKind::Private, title);
        chat.status = "был(а) недавно".into();
        chat.unread = unread;
        chat.messages = vec![msg(out, if out { 1 } else { id }, title, text, ago)];
        chat.read_outbox = i64::MAX;
        if id == 40 {
            for (i, (out, lost, title, seconds)) in [
                (false, false, "Входящий звонок", 3),
                (true, false, "Исходящий звонок", 65),
                (false, true, "Пропущенный звонок", 0),
            ]
            .into_iter()
            .enumerate()
            {
                let mut call = msg(out, if out { 1 } else { id }, chat.title.as_str(), "", 260 - i as i64);
                let kind = CardKind::Call { title: title.into(), video: false, lost, seconds, group: false };
                call.card = Some(Card { file: 0, size: 0, kind });
                chat.messages.insert(i, call);
            }
            mark(chat.messages.last_mut().unwrap(), "😘", Kind::Custom(DEMO_EMOJI));
        }
        if id == 55 {
            let text = "Посмотрел, всё хорошо, только".to_string().into();
            chat.draft = Some(crate::chats::drafts::Draft { text, reply: 0, offer: None, date: now() - 600 });
        }
        chats.push(chat);
    }
    for chat in &mut chats {
        chat.last = chat.messages.last().cloned();
        let order = chat.last.as_ref().map_or(0, |m| m.date);
        let folder = match chat.kind {
            ChatKind::Private => 1,
            ChatKind::Group => 2,
            ChatKind::Channel => 3,
        };
        chat.place(folder, order, false);
        let pinned = matches!(chat.id, 3 | 12 | 13);
        let main = if chat.id == 90 { ARCHIVE } else { ALL };
        chat.place(main, order + if pinned { 1 << 40 } else { 0 }, pinned);
    }
    // Only its post leads there.
    chats.push(comments);
    chats.extend(crate::chats::rows::demo());
    for chat in &mut chats {
        chat.loaded = true;
        chat.start = 0;
        // One chat has something to scroll to.
        chat.complete = chat.id != 12;
    }
    chats
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_dates() {
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(civil(19782), (2024, 2, 29));
        assert_eq!(civil(20089), (2025, 1, 1));
    }

    #[test]
    fn initials_use_first_and_last_word() {
        assert_eq!(initials("Аня Ветрова"), "АВ");
        assert_eq!(initials("олег"), "О");
        assert_eq!(initials("Настолки по пятницам"), "НП");
        assert_eq!(initials(""), "");
    }

    #[test]
    fn pictures_shrink_but_never_grow() {
        assert_eq!(fit(800., 400., 430., 430.), (430., 215.));
        assert_eq!(fit(400., 800., 430., 430.), (215., 430.));
        assert_eq!(fit(100., 50., 430., 430.), (100., 50.));
        assert_eq!(fit(0., 0., 430., 430.), (1., 1.));
    }

    #[test]
    fn previews_name_the_picture() {
        let mut message = demo().remove(0).messages.remove(0);
        message.text = "одна\nдве".into();
        assert_eq!(message.preview(), "одна две");
        message.media = Some(demo_media(MediaKind::Photo));
        assert_eq!(message.preview(), "Фотография, одна две");
        let range = message.text.find("две").unwrap()..message.text.len();
        message.entities = vec![Entity { range, kind: Kind::Custom(5) }];
        let [(range, 5)] = &message.marks()[..] else { panic!("one emoji") };
        assert_eq!(&message.preview()[range.clone()], "две");
        message.text.clear();
        assert_eq!(message.preview(), "Фотография");
    }

    #[test]
    fn hidden_parts_are_covered_and_emoji_keep_their_place() {
        let text = "код ёж🔥\nи 🙂 тут 🙂";
        let at = |part: &str| text.find(part).unwrap();
        let seen = text.rfind("🙂").unwrap();
        let entities = vec![
            Entity { range: at("ёж")..at("\n"), kind: Kind::Spoiler },
            Entity { range: at("🙂")..at("🙂") + 4, kind: Kind::Spoiler },
            Entity { range: at("🙂")..at("🙂") + 4, kind: Kind::Custom(4) },
            Entity { range: seen..seen + 4, kind: Kind::Custom(5) },
        ];
        let mut message = Message { text: text.into(), entities, ..Message::default() };
        assert_eq!(message.covered(), "код ▚▚▚ и ▚ тут 🙂");
        // A search still finds what is hidden.
        assert!(message.preview().contains("ёж"));
        for media in [None, Some(demo_media(MediaKind::Photo))] {
            message.media = media;
            let [(range, 5)] = &message.marks()[..] else { panic!("one emoji") };
            assert_eq!(&message.covered()[range.clone()], "🙂");
            assert_eq!(message.as_reply().text, message.covered());
        }
        assert!(message.covered().starts_with("Фотография, код ▚"));
    }

    #[test]
    fn times_name_the_day() {
        assert_eq!(date_time(now()), format!("сегодня в {}", clock(now())));
        assert!(date_time(now() - 86400).starts_with("вчера в "));
        assert!(date_time(0).ends_with(&format!("1970 в {}", clock(0))));
    }

    #[test]
    fn chats_leave_folders() {
        let mut chat = Chat::new(1, ChatKind::Group, "a");
        chat.place(5, 10, true);
        assert_eq!(chat.lists.get(&5), Some(&(10, true)));
        chat.place(5, 0, false);
        assert!(chat.lists.is_empty());
    }

    #[test]
    fn lengths_and_sizes() {
        assert_eq!(duration(5), "0:05");
        assert_eq!(duration(65), "1:05");
        assert_eq!(duration(3723), "1:02:03");
        assert_eq!(transferred(1 << 20, 21 << 19), "1,0 / 10,5 МБ");
        assert_eq!(file_size(700), "700 Б");
        assert_eq!(file_size(1536), "1,5 КБ");
        assert_eq!(file_size(5 << 30), "5,0 ГБ");
    }

    #[test]
    fn the_clock_is_that_of_the_day_and_not_of_today() {
        // Berlin: an hour more from the last Sunday of March to that of October.
        // Windows wants a zone by a name that it knows.
        let mut key = [0; 128];
        key.iter_mut().zip("W. Europe Standard Time".encode_utf16()).for_each(|(place, letter)| *place = letter);
        let zone = Zone {
            bias: -60,
            standard_name: [0; 32],
            standard_date: [0, 10, 0, 5, 3, 0, 0, 0],
            standard_bias: 0,
            daylight_name: [0; 32],
            daylight_date: [0, 3, 0, 5, 2, 0, 0, 0],
            daylight_bias: -60,
            key,
            fixed: 1,
        };
        let offset = |date| offset_in(Some(&zone), date);
        let at = |month, day, hour: i64, minute: i64| days(2027, month, day) * 86400 + hour * 3600 + minute * 60;
        // On both sides of the two turns, at one in the morning in Greenwich
        for (turn, before) in [(at(3, 28, 1, 0), 3600), (at(10, 31, 1, 0), 7200)] {
            assert_eq!((offset(turn - 1), offset(turn)), (before, 10_800 - before));
            // The day before and the day after, and the hours next to the turn
            for away in [-86_400, -5_400, 5_400, 86_400] {
                let date = turn + away;
                assert_eq!(from_clock(offset, date + offset(date)), date, "{away}");
            }
        }
        // An hour that is left out in March is none the less some moment.
        assert!((from_clock(offset, at(3, 28, 2, 30)) - at(3, 28, 1, 0)).abs() <= 3600);
        // What is shown by the clock of this computer comes back too.
        for month in 1..=12 {
            let date = at(month, 15, 12, 0);
            assert_eq!(from_local(date + utc_offset(date)), date);
        }
    }

    #[test]
    fn messages_attach_by_author_and_time() {
        let mut a = demo().remove(0).messages.remove(1);
        a.date = from_local(20000 * 86400 + 43200);
        let mut b = a.clone();
        b.date += 60;
        assert!(attached(&a, &b));
        b.date += 900;
        assert!(!attached(&a, &b));
        b.date = a.date;
        b.sender_id += 1;
        assert!(!attached(&a, &b));
    }

    #[test]
    fn only_files_and_pictures_are_swapped() {
        let with = |kind| Message { media: Some(demo_media(kind)), ..Message::default() };
        assert!(with(MediaKind::Photo).may_swap());
        assert!(!with(MediaKind::Sticker).may_swap());
        assert!(!with(MediaKind::Circle).may_swap());
        assert!(!Message { vanishes: true, ..with(MediaKind::Photo) }.may_swap());
        let card = Card { file: 1, size: 1, kind: CardKind::Document { name: "a.txt".into(), thumb: None } };
        assert!(Message { card: Some(card), ..Message::default() }.may_swap());
        assert!(!Message::default().may_swap());
    }
}
