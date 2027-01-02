//! The main window. Numbers are Telegram Desktop's own, named in comments
//! after the `.style` entries they come from.

use crate::{
    kit::anim,
    media::attach::Attachment,
    kit::boxes::Dialog,
    search::finder::Finder,
    search::global::Global,
    kit::input::{InputEvent, TextInput},
    messages::interact::{self},
    app::layout::Layout,
    app::login::Login,
    telegram::model::{
        CustomEmoji,
        self, ALL, Chat, ChatKind, Folder, Message, attached,
    },
    media::motion::Motions,
    stickers::panel::Panel,
    media::playback::Playing,
    people::profile::{NARROW, Person, Profile},
    media::record_bar::Recordings,
    messages::rich::{Link, Selected},
    stories::story::{Stories, Watching},
    telegram::td::Td,
    media::viewer::Viewer,
};
use crate::telegram::written::Written;
use gpui::{
    Context, Entity, FocusHandle, ListAlignment, ListState, Pixels, Point, WeakEntity, Window, prelude::*, px,
};
use std::{
    collections::{BTreeSet, HashMap},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

mod bubble;
mod chat_list;
mod composer;
mod conversation;
mod demo;
mod frame;
mod message_menu;
mod opening;
mod pictures;
mod preview;
mod widgets;

pub use bubble::*;
pub use chat_list::*;
pub use composer::*;
pub use frame::*;
pub use message_menu::*;
pub use pictures::*;
pub use preview::{Hold, Preview};
pub use widgets::*;

/// The family of the interface, which the user may change
pub use crate::kit::theme::font::FONT;
pub const TITLE: f32 = 24.; // windowTitleHeight

/// How much of the window the bar at the top takes, which is not there when
/// Windows draws the frame
pub fn title_height() -> f32 {
    if crate::app::native::framed() { 0. } else { TITLE }
}

pub const FOLDERS: f32 = 72.; // windowFiltersWidth
const ROW: f32 = 62.; // dialogsRowHeight
pub const LINE: f32 = 18.; // normalFont->height
pub const TOP_BAR: f32 = 54.; // topBarHeight
pub const BUBBLE_MAX: f32 = 430.; // msgMaxWidth
const LARGE: f32 = 16.; // bubbleRadiusLarge
const SMALL: f32 = 6.; // bubbleRadiusSmall
const PHOTO_SKIP: f32 = 40.; // msgPhotoSkip
const MEDIA_MAX: f32 = 430.; // maxMediaSize
const GIF_MAX: f32 = 320.; // maxGifSize
const STICKER_MAX: f32 = 224.; // maxStickerSize
const PHOTO_MIN: f32 = 100.; // minPhotoSize
const STATE: f32 = 24.; // historySendStateSpace
pub const PLAY: f32 = 44.; // msgFileLayout.thumbSize
/// Room for a profile next to the chat: columnMinimalWidthMain and Third
pub const BESIDE: f32 = 380. + NARROW;

pub enum Row {
    Day(String),
    /// The line above what has not been read
    Unread,
    /// An ad below the messages of a channel
    Ad(Rc<crate::ads::Ad>),
    Message { message: Message, first: bool, last: bool, read: bool, face: Option<PathBuf>, album: Vec<Message> },
}

pub type Files = Rc<HashMap<i32, PathBuf>>;
/// Transferred and total bytes of the files being sent or downloaded.
pub type Progress = Rc<HashMap<i32, (i64, i64)>>;

/// The answers marked in polls that have not been sent, by chat and message.
type Picks = HashMap<(i64, i64), BTreeSet<usize>>;

/// The comments of a post. They live in the group of the channel.
#[derive(Clone, Debug)]
pub struct Thread {
    pub chat: i64,
    pub root: i64,
    /// The copies of the post, several for an album
    pub roots: Vec<i64>,
    pub channel: i64,
    pub post: i64,
    pub count: i32,
    /// Whether there are no older comments
    pub complete: bool,
    pub loading: bool,
    /// The topic of a forum, which is not comments at all
    pub topic: Option<i32>,
    /// A part of «Избранное», which is not comments either
    pub saved: bool,
    /// What one reader has written to a channel of the user
    pub direct: bool,
    /// The part that is loaded. `end` is `i64::MAX` when nothing newer is missing.
    pub start: i64,
    pub end: i64,
}

/// How long the connection may be away before it is told
const QUIET: Duration = Duration::from_millis(1200);

/// What every message row needs to know about its surroundings.
pub struct RowContext {
    pub chat: i64,
    /// Something covers the chat and shows the video instead
    covered: bool,
    kind: ChatKind,
    pub width: f32,
    /// All messages stand at the left: ElementChatMode::Wide
    pub wide: bool,
    pub scale: f32,
    pub files: Files,
    pub progress: Progress,
    pub motions: Motions,
    fresh: HashMap<i64, Instant>,
    leaving: HashMap<i64, Instant>,
    pub burst: Option<interact::Burst>,
    pub effects: crate::messages::effects::Effects,
    flash: Option<(i64, Instant)>,
    pub playing: Playing,
    pub view: WeakEntity<Rustgram>,
    /// The button whose bot has not answered yet
    pub waiting: Option<(i64, i64, String)>,
    pub picks: Picks,
    /// Ordinary emoji for the custom ones in reactions
    pub custom: Rc<HashMap<i64, CustomEmoji>>,
    /// Pictures of maps by their place
    pub maps: Rc<HashMap<crate::messages::places::Key, i32>>,
    /// People on cards who are not contacts yet
    pub strangers: std::collections::HashSet<i64>,
    /// Colour of one's own messages if the chat has a theme
    bubble: Option<gpui::Hsla>,
    pub selecting: Selected,
    /// Words to mark while the user searches
    marked: Option<String>,
    /// The chosen messages, while the user chooses
    pub chosen: Option<Rc<BTreeSet<i64>>>,
    /// The messages whose files may not be saved
    pub kept: std::collections::HashSet<i64>,
}

/// What was open a moment ago and still fades.
#[derive(Default)]
pub struct Ghosts {
    menu: anim::Ghost<Menu>,
    commands: anim::Ghost<Point<Pixels>>,
    send: anim::Ghost<Point<Pixels>>,
    member: anim::Ghost<(i64, i64, Point<Pixels>)>,
    topic: anim::Ghost<(i64, i32, Point<Pixels>)>,
    chat: anim::Ghost<(i64, Point<Pixels>)>,
    folder: anim::Ghost<(i32, Point<Pixels>)>,
    profile: anim::Ghost<Point<Pixels>>,
    photos: anim::Ghost<Vec<Attachment>>,
    drawer: anim::Ghost<()>,
    settings: anim::Ghost<crate::settings::window::Settings>,
    viewer: anim::Ghost<Viewer>,
    story: anim::Ghost<Watching>,
    panel: anim::Ghost<()>,
}

/// A number that changes with the chat, for what unfolds in it.
#[derive(Clone, Copy, Default)]
pub struct Glide {
    pub number: u64,
}

/// The context menu of a message and what it offers.
#[derive(Clone)]
pub struct Menu {
    pub at: Point<Pixels>,
    pub message: Message,
    /// What speaks for the album, if the message is the one picture of it
    /// under the mouse
    pub whole: Option<Message>,
    /// The text or caption, if it may be edited
    pub edit: Option<Written>,
    /// Whom the message may be deleted for
    pub for_self: bool,
    pub for_all: bool,
    pub may_pin: bool,
    pub may_forward: bool,
    /// Forwarding without the name of the author
    pub may_copy: bool,
    pub may_save: bool,
    pub may_link: bool,
    /// Whether it can be shown on a site
    pub may_embed: bool,
    pub may_report: bool,
    /// Whether a price can be offered for it as for a post
    pub may_offer: bool,
    pub may_count: bool,
    /// Whether the message can be chosen, and with it all up to the nearest
    /// chosen one. `show_menu` finds it out.
    pub may_choose: bool,
    pub up_to: bool,
    /// The text to translate, if it is in another language. The server is not
    /// asked to do it in a secret chat.
    pub foreign: Option<String>,
    /// While messages are chosen: whether this is one of them
    pub choosing: Option<bool>,
    /// Whether the message, or one of those chosen, may not be copied
    pub kept: bool,
    /// The file of a sticker and whether it is a favourite
    pub favorite: Option<(i32, bool)>,
    /// Who has read it
    pub seen: crate::messages::seen::Seen,
    /// Emoji to react with
    pub offered: Vec<String>,
    /// The selected part of the text and the link under the mouse
    pub picked: Option<String>,
    pub quoted: Option<crate::messages::quotes::Quoted>,
    pub link: Option<Link>,
}

pub struct Rustgram {
    /// Stories that messages pass on
    pub shared: HashMap<(i64, i32), crate::stories::story::Shared>,
    /// A sign-in that Telegram asks about
    pub entrance: Option<crate::people::strangers::Entrance>,
    /// The page behind the link in the composer
    pub link_bar: crate::messages::link_bar::LinkBar,
    pub greeting: crate::chats::greet::Greeting,
    pub letters: crate::groups::letters::Letters,
    /// Channels whose posts go out without a sound
    pub hushed: std::collections::HashSet<i64>,
    /// The usernames of the user
    pub names: crate::people::names::Names,
    pub albums: crate::stories::albums::Albums,
    pub tales: crate::stories::hidden::Tales,
    pub media_boxes: std::cell::RefCell<crate::media::boxes::Boxes>,
    /// The reaction of a double click, once Telegram has told it
    pub quick: Option<model::ReactionKind>,
    pub reactions: crate::settings::window::Reactions,
    /// The photos of profiles that are being chosen
    pub faces: crate::people::face::Faces,
    /// Whether chats show which folders they are in
    pub folder_tags: bool,
    pub looks: Vec<crate::chats::wall::Look>,
    pub reaction_alerts: Option<tdlib_rs::types::ReactionNotificationSettings>,
    /// What the user has written down about contacts
    pub notes: HashMap<i64, String>,
    /// People whose birthday is today
    pub birthdays: Vec<i64>,
    /// What the connection waits for, and since when
    pub link: Option<(&'static str, Instant)>,
    /// Which of the accounts it is, counted from one
    pub number: u32,
    pub peers: crate::app::accounts::Peers,
    /// Whether it is the account in the window
    pub shown: bool,
    /// Whether Telegram has begun to end the session
    pub leaving_session: bool,
    /// Signing in with a phone number instead of the QR code
    pub by_phone: bool,
    /// A chat that is being saved to the disk
    pub export: crate::export::Export,
    pub chats: Vec<Chat>,
    pub login: Option<Login>,
    pub td: Option<Td>,
    pub selected: Option<i64>,
    /// The comments shown instead of the whole chat
    pub thread: Option<Thread>,
    pub forums: crate::chats::forum::Forums,
    pub selecting: Selected,
    /// Messages to do something with together
    pub chosen: crate::messages::batch::Chosen,
    pub waiting: Option<(i64, i64, String)>,
    pub picks: Picks,
    pub custom: Rc<HashMap<i64, CustomEmoji>>,
    /// Pictures of maps by their place
    pub maps: Rc<HashMap<crate::messages::places::Key, i32>>,
    /// Where the commands of a bot are shown
    pub commands_open: Option<Point<Pixels>>,
    pub call: Option<crate::calls::call::Call>,
    pub call_number: u64,
    /// The call of a group that the user has joined, and those that are known
    pub group: Option<crate::calls::group_call::Group>,
    pub rooms: HashMap<i32, crate::calls::group_call::Info>,
    pub invited: Option<crate::calls::link_call::Invited>,
    pub devices: Option<crate::calls::call::Devices>,
    /// Screens and windows that can be shown in a call
    pub shareable: [Vec<(String, String)>; 2],
    pub calling: crate::calls::Extra,
    pub web_app: Option<crate::bots::webapp::Web>,
    /// The page for a card or for confirming a payment
    pub web_card: Option<crate::bots::webapp::Web>,
    pub web_pending: Option<crate::bots::webapp::Pending>,
    /// Bots whose mini apps the user has allowed since the start
    pub trusted_bots: std::collections::HashSet<i64>,
    pub bots: crate::bots::Bots,
    /// What is paid when the card is known, and the page that asks for the card
    pub bill: Option<(u64, u64)>,
    pub stars: crate::stars::State,
    pub gifts: crate::gifts::State,
    pub premium: crate::premium::State,
    pub ads: crate::ads::State,
    pub suggest: crate::suggest::State,
    pub business: crate::business::State,
    pub talks: crate::messages::translate_chat::State,
    /// What a link asked to start a bot with
    pub start_param: Option<(i64, String)>,
    pub stories: Vec<Stories>,
    pub story: Option<Watching>,
    /// Changes with every opening of the stories
    pub story_number: u64,
    pub story_reply: Entity<TextInput>,
    /// Search inside the open chat
    pub finder: Finder,
    pub tg_links: crate::app::protocol::Links,
    /// The chat and message of the sound that waits for the end of a call
    pub held_by_call: Option<(i64, i64)>,
    pub toaster: crate::app::notify::Toaster,
    /// What this window is for, and the others beside the main one
    pub windows: crate::app::rooms::State,
    /// Whether the window is in front
    pub active: bool,
    /// Messages that appeared while it was not
    pub unseen: Option<(i64, Vec<i64>)>,
    /// What was unread when the chat was opened
    pub bar: crate::messages::unread::Bar,
    /// Suggestions for what is being written
    pub hints: crate::messages::hints::Hints,
    pub pins: crate::messages::pinned::Pins,
    /// Messages that wait to be passed on
    pub passing: crate::messages::passing::Passing,
    pub attaching: crate::messages::attaching::Attaching,
    pub typing: crate::messages::typing::Typing,
    /// Search in all chats
    pub global: Global,
    pub find_input: Entity<TextInput>,
    /// The folder shown, or `ALL` or `ARCHIVE`
    pub folder: i32,
    pub folders: Vec<Folder>,
    /// The user's own id
    pub me: i64,
    pub people: HashMap<i64, Person>,
    /// Groups for discussing channels, and channels of such groups
    pub linked: HashMap<i64, i64>,
    pub inline: crate::bots::inline::Inline,
    pub quoted: Option<crate::messages::quotes::Quoted>,
    /// Close friends in the demonstration
    pub friends: Vec<i64>,
    /// Chats with statistics for the user
    pub counted: std::collections::HashSet<i64>,
    pub effects: crate::messages::effects::Effects,
    pub tunes: crate::settings::tunes::Tunes,
    /// The articles that are read, the last one on top
    pub articles: Vec<crate::messages::article::Article>,
    /// The parts of «Избранное», and whether all of them have come
    pub saved: Vec<crate::chats::saved::Part>,
    pub saved_loaded: bool,
    /// The signs after names, by person or chat
    pub badges: HashMap<i64, crate::kit::badges::Badge>,
    pub profile: Option<Profile>,
    /// Whether the main menu is open
    pub drawer: bool,
    pub settings: Option<crate::settings::window::Settings>,
    pub safety: crate::app::safety::State,
    /// How many boxes for the account have been opened
    pub forms: u64,
    pub viewer: Option<Viewer>,
    /// The message that plays only once and has a layer of its own
    pub once: Option<crate::media::once::Once>,
    pub viewer_focus: FocusHandle,
    pub recordings: Recordings,
    /// Whether what is played has no sound
    pub muted: bool,
    pub rows: Rc<Vec<Row>>,
    pub list: ListState,
    /// Downloaded pictures by TDLib file id.
    pub files: Files,
    pub progress: Progress,
    pub ghosts: Ghosts,
    /// How much is still seen of the emoji panel while it closes
    panel_seen: Option<f32>,
    /// The widths of the chat list and of the profile
    column: anim::Tween,
    side: anim::Tween,
    pub sections: opening::Sections,
    pub glide: Glide,
    /// The message that was jumped to, and when
    pub flash: Option<(i64, Instant)>,
    /// Messages that have just come, and when
    pub fresh: HashMap<i64, Instant>,
    /// Deleted messages of the open chat that still fade
    pub leaving: Vec<(Message, Instant)>,
    /// The reaction that is being celebrated
    pub burst: Option<interact::Burst>,
    /// The newest message seen in the open chat, with the chat and its thread
    pub newest: Option<((Option<i64>, i64), i64)>,
    pub motions: Motions,
    pub playing: Playing,
    /// Changes whenever something else, or nothing, is played.
    pub play_number: u64,
    /// The message that will be played from this second on
    pub start_at: Option<(i64, f64)>,
    /// How the next message is sent
    pub how: crate::messages::later::How,
    /// Messages that wait for their time, by chat
    pub later: HashMap<i64, Vec<Message>>,
    /// What is known about groups and channels
    pub known: HashMap<i64, crate::groups::manage::Known>,
    pub manage_number: u64,
    /// In whose name one can write, by group
    pub speakers: HashMap<i64, crate::groups::speakers::Speakers>,
    /// The recent actions that are shown in the place of the open chat
    pub log: Option<crate::groups::journal::Log>,
    pub recent: crate::chats::recent::Recent,
    /// The list of chats: where it is scrolled to and what is known for its rows
    pub chat_list: crate::chats::list::ListState,
    /// When the user may write again in groups with slow mode
    pub slow: HashMap<i64, Instant>,
    /// Groups that a channel can be discussed in
    pub discussions: Option<Vec<i64>>,
    /// The state of secret chats, by their own numbers
    pub secrets: HashMap<i32, crate::chats::secret::Secret>,
    /// How many join requests there were when their bar was closed
    pub asks_closed: HashMap<i64, i32>,
    /// Public links of the made-up chats
    pub demo_links: HashMap<i64, String>,
    /// The group, the member and where their menu is open
    pub member_menu: Option<(i64, i64, Point<Pixels>)>,
    /// The short profile of a person or chat
    pub card: Option<crate::people::card::Card>,
    /// The programs that a file may be opened with
    pub programs: Option<crate::app::programs::Programs>,
    /// A sticker or GIF of the panel and where its menu is open
    pub thing_menu: Option<(crate::stories::shelf::Thing, Point<Pixels>)>,
    pub sets: crate::stickers::sets::Sets,
    /// Where the menu of the send button is open
    pub send_menu: Option<Point<Pixels>>,
    pub filter_menu: Option<crate::search::filters::FilterMenu>,
    /// The pinned topic a dragged one is over, and whether it is its lower half
    pub pin_over: Option<(i64, bool)>,
    /// The message being answered.
    pub reply_to: Option<Message>,
    /// The message whose context menu is open, and where.
    pub menu: Option<Menu>,
    /// Where the menu of the profile is open
    pub profile_menu: Option<Point<Pixels>>,
    /// The menu of a whole chat
    pub chat_menu: Option<(i64, Point<Pixels>)>,
    /// The menu of an account in the main menu
    pub account_menu: Option<(u32, Point<Pixels>)>,
    pub folder_menu: Option<(i32, Point<Pixels>)>,
    pub dialog: Option<Dialog>,
    pub boxes: crate::kit::boxes::Boxes,
    pub intro: crate::app::login::Intro,
    pub dialog_focus: FocusHandle,
    /// Has the focus when there is no composer, so that keys still work
    pub root_focus: FocusHandle,
    /// The message being edited
    pub editing: Option<Message>,
    /// What was in the composer before that
    pub draft: Written,
    pub drafts: crate::chats::drafts::Drafts,
    /// The emoji and sticker panel.
    pub panel: Panel,
    /// Photos and videos in the send box; it is open while there are any.
    pub photos: Vec<Attachment>,
    pub editor: crate::editor::State,
    /// Whether to send them without compression.
    pub as_files: bool,
    /// Whether the pictures are sent covered
    pub veil: bool,
    pub caption: Entity<TextInput>,
    /// The last short message, its number and when it was first drawn
    notice: Option<(String, u64, std::cell::Cell<Option<Instant>>)>,
    pub composer: Entity<TextInput>,
    pub search: Entity<TextInput>,
    pub layout: Layout,
}

impl Rustgram {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let composer = cx.new(|cx| {
            TextInput::new("", cx)
                .multiline()
                .rich()
        });
        // What these fields say comes from `interface_fields`.
        let search = cx.new(|cx| {
            TextInput::new("", cx)
        });
        let caption = cx.new(|cx| {
            TextInput::new("", cx)
                .multiline()
                .rich()
        });
        let list = ListState::new(0, ListAlignment::Bottom, px(600.));
        list.set_scroll_handler({
            let view = cx.weak_entity();
            move |event, _, cx| {
                // The list is busy until the handler returns.
                let (view, end) = (view.clone(), event.visible_range.end);
                cx.defer(move |cx| {
                    let _ = view.update(cx, |this, cx| this.on_scroll(end, cx));
                });
            }
        });
        let find_input = cx.new(|cx| {
            TextInput::new("", cx)
        });
        cx.subscribe(&find_input, |this, _, _, cx| this.find(cx)).detach();
        let story_reply = cx.new(|cx| {
            TextInput::new("", cx).multiline().rich()
        });
        cx.subscribe_in(&story_reply, window, |this, _, event, window, cx| match event {
            InputEvent::PastedFiles => this.paste_photos(window, cx),
            InputEvent::Submitted => this.answer_story(window, cx),
            _ => cx.notify(),
        })
        .detach();
        cx.subscribe_in(&composer, window, |this, field, event, window, cx| match event {
            InputEvent::Link => this.ask_link(field.clone(), window, cx),
            InputEvent::Code => this.ask_code(field.clone(), window, cx),
            InputEvent::Submitted => this.send(cx),
            InputEvent::PastedFiles => this.paste_photos(window, cx),
            InputEvent::Changed => {
                // A draft that was put there is not typing.
                let typed = this.composer.read(cx).text() != this.drafts.restored;
                this.fold_bot_keyboard(typed, cx);
                if typed {
                    this.tell_typing(cx);
                    this.update_hints(cx);
                    this.update_inline(cx);
                } else {
                    this.close_hints();
                    this.close_inline();
                }
                this.update_link_bar(cx);
                this.save_draft_later(cx);
                cx.notify();
            }
        })
        .detach();
        cx.subscribe_in(&caption, window, |this, field, event, window, cx| match event {
            InputEvent::Link => this.ask_link(field.clone(), window, cx),
            InputEvent::Code => this.ask_code(field.clone(), window, cx),
            InputEvent::Submitted => this.send_photos(window, cx),
            InputEvent::PastedFiles => this.paste_photos(window, cx),
            InputEvent::Changed => cx.notify(),
        })
        .detach();
        cx.subscribe(&search, |this, _, _, cx| this.find_everywhere(cx)).detach();
        let panel_find = cx.new(|cx| TextInput::new("", cx));
        cx.subscribe(&panel_find, |this, _, _, cx| this.find_in_panel(cx)).detach();
        cx.observe_window_activation(window, |this, window, cx| {
            // The button may come up over another window.
            if !window.is_window_active() {
                this.chosen_cancel(cx);
            }
        })
        .detach();
        cx.on_app_quit(|this, cx| this.save_draft_at_exit(cx)).detach();
        cx.on_app_quit(|this, _| this.folders_at_exit()).detach();
        cx.on_app_quit(|this, _| this.hang_up_at_exit()).detach();
        cx.on_app_quit(|this, _| this.leave_room_at_exit()).detach();
        Self::animate(cx);
        let this = Self {
            number: 1,
            peers: Default::default(),
            shown: false,
            leaving_session: false,
            by_phone: false,
            export: Default::default(),
            chats: Vec::new(),
            login: None,
            td: None,
            selected: None,
            thread: None,
            forums: Default::default(),
            selecting: Selected::default(),
            waiting: None,
            picks: Picks::new(),
            custom: Rc::default(),
            maps: Rc::default(),
            link: None,
            shared: HashMap::new(),
            entrance: None,
            birthdays: Vec::new(),
            notes: HashMap::new(),
            link_bar: Default::default(),
            greeting: Default::default(),
            letters: Default::default(),
            hushed: Default::default(),
            names: Default::default(),
            albums: Default::default(),
            tales: Default::default(),
            quick: None,
            reactions: Default::default(),
            faces: Default::default(),
            folder_tags: false,
            looks: Vec::new(),
            reaction_alerts: None,
            commands_open: None,
            call: None,
            call_number: 0,
            group: None,
            invited: None,
            rooms: HashMap::new(),
            devices: None,
            shareable: Default::default(),
            calling: Default::default(),
            web_app: None,
            web_card: None,
            web_pending: None,
            trusted_bots: Default::default(),
            bots: Default::default(),
            bill: None,
            stars: Default::default(),
            gifts: Default::default(),
            premium: Default::default(),
            ads: Default::default(),
            suggest: Default::default(),
            business: Default::default(),
            talks: Default::default(),
            start_param: None,
            stories: Vec::new(),
            story: None,
            story_number: 0,
            story_reply,
            finder: Finder::default(),
            tg_links: Default::default(),
            held_by_call: None,
            toaster: crate::app::notify::Toaster::new(window, cx),
            windows: Default::default(),
            active: window.is_window_active(),
            unseen: None,
            bar: Default::default(),
            hints: Default::default(),
            passing: Default::default(),
            attaching: Default::default(),
            pins: Default::default(),
            typing: Default::default(),
            global: Global::default(),
            layout: Layout::load(),
            find_input,
            folder: ALL,
            folders: Vec::new(),
            me: 0,
            people: HashMap::new(),
            badges: HashMap::new(),
            linked: HashMap::new(),
            inline: Default::default(),
            quoted: None,
            friends: Vec::new(),
            counted: Default::default(),
            effects: Default::default(),
            safety: Default::default(),
            articles: Vec::new(),
            tunes: Default::default(),
            saved: Vec::new(),
            saved_loaded: false,
            profile: None,
            drawer: false,
            settings: None,
            forms: 0,
            viewer: None,
            once: None,
            viewer_focus: cx.focus_handle(),
            recordings: Recordings::default(),
            muted: false,
            rows: Rc::default(),
            list,
            files: Files::default(),
            progress: Progress::default(),
            ghosts: Ghosts::default(),
            panel_seen: None,
            column: Default::default(),
            side: Default::default(),
            sections: Default::default(),
            glide: Glide::default(),
            flash: None,
            fresh: HashMap::new(),
            leaving: Vec::new(),
            burst: None,
            newest: None,
            motions: Motions::default(),
            playing: Playing::default(),
            play_number: 0,
            start_at: None,
            how: Default::default(),
            later: HashMap::new(),
            known: HashMap::new(),
            manage_number: 0,
            speakers: HashMap::new(),
            log: None,
            recent: Default::default(),
            chat_list: Default::default(),
            slow: HashMap::new(),
            discussions: None,
            secrets: HashMap::new(),
            asks_closed: HashMap::new(),
            demo_links: HashMap::new(),
            member_menu: None,
            card: None,
            programs: None,
            thing_menu: None,
            sets: Default::default(),
            send_menu: None,
            filter_menu: None,
            pin_over: None,
            reply_to: None,
            menu: None,
            profile_menu: None,
            chosen: Default::default(),
            chat_menu: None,
            account_menu: None,
            folder_menu: None,
            dialog: None,
            boxes: Default::default(),
            intro: Default::default(),
            dialog_focus: cx.focus_handle(),
            root_focus: cx.focus_handle(),
            editing: None,
            draft: Written::default(),
            drafts: Default::default(),
            panel: Panel::new(panel_find),
            photos: Vec::new(),
            editor: Default::default(),
            media_boxes: Default::default(),
            as_files: false,
            veil: false,
            caption,
            notice: None,
            composer,
            search,
        };
        this.interface_fields(cx);
        this
    }

    /// Keeps the visible animated stickers moving.
    fn animate(cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            loop {
                let Ok(jobs) = this.update(cx, |this, cx| {
                    let (jobs, old) = this.motions.plan();
                    for image in old {
                        cx.drop_image(image, None);
                    }
                    jobs
                }) else {
                    break;
                };
                if !jobs.is_empty() {
                    let executor = cx.background_executor().clone();
                    let work = jobs.into_iter().map(|job| executor.spawn(async move { job.run() }));
                    let done = futures::future::join_all(work).await;
                    let shown = this.update(cx, |this, cx| {
                        let mut new = false;
                        for done in done {
                            let (moved, old) = this.motions.finish(done);
                            new |= moved;
                            if let Some(old) = old {
                                cx.drop_image(old, None);
                            }
                        }
                        if new {
                            cx.notify();
                        }
                    });
                    if shown.is_err() {
                        break;
                    }
                }
                let Ok(rest) = this.read_with(cx, |this, _| this.motions.rest()) else { break };
                // A little later, so that the time of the frame has surely come
                cx.background_executor().timer(rest + Duration::from_millis(1)).await;
            }
        })
        .detach();
    }

    pub fn chat(&self, id: i64) -> Option<&Chat> {
        self.chats.iter().find(|chat| chat.id == id)
    }

    pub fn chat_mut(&mut self, id: i64) -> Option<&mut Chat> {
        self.chats.iter_mut().find(|chat| chat.id == id)
    }

    /// Recomputes the rows of the open chat after its messages changed.
    pub fn rebuild(&mut self) {
        self.update_rows();
        self.bar.shown.dates.moved();
        self.list.reset(self.rows.len());
    }

    pub fn update_rows(&mut self) {
        let mut rows = Vec::new();
        if let Some(chat) = self.selected.and_then(|id| self.chat(id)) {
            let shown = |m: &&Message| match &self.thread {
                Some(thread) => {
                    m.thread == thread.root && (thread.start..=thread.end).contains(&m.id)
                        || thread.roots.contains(&m.id)
                }
                None => (chat.start..=chat.end).contains(&m.id),
            };
            let mut messages: Vec<&Message> = chat.messages.iter().filter(shown).collect();
            if !self.leaving.is_empty() {
                messages.extend(self.leaving.iter().map(|(message, _)| message));
                messages.sort_by_key(|message| message.id);
                messages.dedup_by_key(|message| message.id);
            }
            let read = self.open_topic_info().map_or(chat.read_outbox, |topic| topic.read_outbox);
            let after = if self.thread.is_none() { self.bar.after } else { 0 };
            let unread = crate::messages::unread::first_unread(&messages, after);
            // computeIsAttachToPrevious: messages of two topics stand apart.
            let whole = chat.forum && self.thread.is_none();
            let attached = |a: &Message, b: &Message| attached(a, b) && (!whole || a.thread == b.thread);
            let mut next = 0;
            while let Some(&message) = messages.get(next) {
                let i = next;
                let before = i.checked_sub(1).map(|i| messages[i]);
                let count = crate::media::album::length(messages[i..].iter().copied());
                next += count;
                let mut album = Vec::new();
                if count > 1 {
                    album = messages[i..next].iter().map(|m| self.translated_message(chat, m)).collect();
                }
                if before.is_none_or(|b| model::day(b.date) != model::day(message.date)) {
                    rows.push(Row::Day(model::day_label(message.date)));
                }
                let line = unread == Some(message.id);
                if line {
                    rows.push(Row::Unread);
                }
                rows.push(Row::Message {
                    first: line || !before.is_some_and(|b| attached(b, message)),
                    last: !messages
                        .get(next)
                        .is_some_and(|a| attached(message, a) && unread != Some(a.id)),
                    read: messages[next - 1].id <= read,
                    face: self
                        .people
                        .get(&message.sender_id)
                        .and_then(|person| self.files.get(&person.photo))
                        .cloned(),
                    message: crate::suggest::compared(chat, match album.is_empty() {
                        true => self.translated_message(chat, message),
                        false => crate::media::album::speaker(&album),
                    }),
                    album,
                });
                if self.thread.is_none() {
                    rows.extend(self.ads.below(|id| messages[i..next].iter().any(|m| m.id == id)));
                }
            }
            if self.thread.is_none() && chat.end == i64::MAX {
                rows.extend(self.ads.below(|id| id == 0));
            }
        }
        self.rows = Rc::new(rows);
        self.note_new_rows();
    }

    /// Messages that come one by one make room for themselves; pages do not.
    fn note_new_rows(&mut self) {
        self.fresh.retain(|_, start| anim::growing(*start));
        let key = (self.selected, self.thread.as_ref().map_or(0, |thread| thread.root));
        let ids = || {
            self.rows.iter().rev().filter_map(|row| match row {
                Row::Message { message, .. } => Some(message.id),
                Row::Day(_) | Row::Unread | Row::Ad(_) => None,
            })
        };
        let Some(last) = ids().next() else {
            self.newest = None;
            return;
        };
        let before = self.newest.filter(|(seen, _)| *seen == key).map(|(_, id)| id);
        if let Some(before) = before {
            let new: Vec<i64> = ids().take_while(|id| *id > before).take(4).collect();
            if new.len() < 4 {
                self.fresh.extend(new.into_iter().map(|id| (id, Instant::now())));
            }
        }
        self.newest = Some((key, last.max(before.unwrap_or(last))));
    }

    /// Lets messages fade before they go. Call it while they are still there.
    pub fn depart(&mut self, chat: i64, ids: &[i64], cx: &mut Context<Self>) {
        // Whole histories go at once.
        if self.selected != Some(chat) || ids.len() > 100 {
            return;
        }
        let already = |id: i64| self.leaving.iter().any(|(message, _)| message.id == id);
        let gone: Vec<(Message, Instant)> = self
            .rows
            .iter()
            .filter_map(|row| match row {
                Row::Message { message, .. } => Some(message),
                Row::Day(_) | Row::Unread | Row::Ad(_) => None,
            })
            .filter(|message| ids.contains(&message.id) && !already(message.id))
            .map(|message| (message.clone(), Instant::now()))
            .collect();
        if gone.is_empty() {
            return;
        }
        self.leaving.extend(gone);
        cx.spawn(async move |this, cx| {
            let mut rest = anim::span(anim::USUAL);
            // Only when the window is drawn is it known which of them fall to
            // dust: the rows of those take longer.
            while !rest.is_zero() {
                cx.background_executor().timer(rest + Duration::from_millis(20)).await;
                let left = this.update(cx, |this, cx| {
                    let all = std::mem::take(&mut this.leaving).into_iter();
                    let (left, gone): (Vec<_>, Vec<_>) = all.partition(|leaving| !this.departing(leaving).is_zero());
                    this.leaving = left;
                    if !gone.is_empty() {
                        this.refresh();
                        cx.notify();
                    }
                    this.leaving.iter().map(|leaving| this.departing(leaving)).max()
                });
                rest = left.ok().flatten().unwrap_or_default();
            }
        })
        .detach();
    }

    /// For how long the row of a message that leaves still closes.
    fn departing(&self, (message, start): &(Message, Instant)) -> Duration {
        anim::span(self.dust_closing(message.id)).saturating_sub(start.elapsed())
    }

    /// A message that has been sent gets another number.
    pub fn renumber(&mut self, chat: i64, old: i64, new: i64) {
        if self.selected != Some(chat) {
            return;
        }
        if let Some(start) = self.fresh.remove(&old) {
            self.fresh.insert(new, start);
        }
        if let Some((_, newest)) = &mut self.newest {
            *newest = new.max(*newest);
        }
    }

    /// Shows a message for a moment: the toast of `frame.rs` times itself.
    pub fn notify_user(&mut self, text: String, cx: &mut Context<Self>) {
        // Every message has its own number, so each is shown from its start.
        let number = self.notice.as_ref().map_or(0, |(_, n, _)| n + 1);
        self.notice = Some((text, number, Default::default()));
        cx.notify();
    }

    /// The downloaded film, recording or file of a message of the open chat,
    /// if it may leave the program.
    pub fn message_file(&self, message: &Message) -> Option<PathBuf> {
        let clip = message.media.as_ref().and_then(|media| media.clip.map(|clip| clip.file));
        let path = self.files.get(&clip.or(message.card.as_ref().map(|card| card.file))?)?;
        self.may_reveal(self.selected?, message, path).then(|| path.clone())
    }
}

