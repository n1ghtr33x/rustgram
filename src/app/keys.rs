//! Every key combination in one table, the commands that the keys ask the
//! window for, and the combinations that the user has given other keys.

use crate::{
    app::accounts::{Ask, Shell},
    app::layout::is_single,
    app::rooms::Room,
    kit::boxes::Dialog,
    kit::input,
    kit::lang::{t, tf},
    media::attach::Attachment,
    messages::{later::How, passing::Waiting, quotes::Quoted},
    suggest::Terms,
    telegram::model::{self, ARCHIVE, Message},
    telegram::written::Written,
    ui::{Rustgram, title_height, TOP_BAR},
};
use gpui::{
    Action, App, Context, FocusHandle, Focusable, Global, KeyBinding, KeyBindingContextPredicate,
    Keystroke, KeystrokeEvent, Pixels, PlatformKeyboardMapper, Point, ScrollHandle, Window, WindowId, point, px,
};
use std::{
    collections::HashMap,
    fs,
    mem::{swap, take},
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

/// What a key combination asks the window for. Those with a name are the
/// commands of core/shortcuts.h, and the user may give them other keys.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Command {
    Close,
    Lock,
    Minimize,
    Quit,
    ReopenClosedWindow,
    CloseOtherWindows,
    MediaPlay,
    MediaPause,
    MediaPlayPause,
    MediaStop,
    MediaPrevious,
    MediaNext,
    Search,
    ChatPrevious,
    ChatNext,
    ChatFirst,
    ChatLast,
    ChatSelf,
    /// From one to eight
    ChatPinned(u8),
    /// From one to six
    ShowAccount(u8),
    ShowAllChats,
    /// From one to six
    ShowFolder(u8),
    ShowFolderLast,
    FolderNext,
    FolderPrevious,
    ShowScheduled,
    ShowArchive,
    ShowContacts,
    JustSendMessage,
    SendSilentMessage,
    ScheduleMessage,
    ToggleWebPagePreview,
    StashMessage,
    RecordVoice,
    RecordRound,
    ReadChat,
    ArchiveChat,
    MediaViewerFullscreen,
    ShowHighlightedMessageMenu,
    ShowChatMenu,
    ShowChatPreview,
    ShowAdminLog,
    // What follows has no name: Telegram Desktop reads these keys in its
    // widgets and not from its table of commands, so nobody can change them.
    /// The switcher of chats, forwards or backwards
    Switch(bool),
    /// Answers the message above, or else the one below.
    Reply(bool),
    Attach,
    /// The photo of the message that is being edited goes to the editor.
    EditPhoto,
    /// The next older message that was found in the chat, or a newer one
    Found(bool),
    /// The key that leads back
    Back,
    /// A key of the viewer of photos and videos. Without the viewer it is
    /// the key of whatever else has it.
    Viewer(View),
    /// An article as large as it was. The viewer reads this key itself.
    ZoomReset,
    /// What is selected in a message is made longer or shorter, with `true` by
    /// a word. While nothing is, the key is one of the text field.
    Extend(&'static str, bool),
    /// A key without modifiers that a text field would take. The window is
    /// asked first and gives it to the field if it has no use for it.
    Plain(&'static str),
}

/// What a key asks the viewer of photos and videos for: handleKeyPress of
/// media_view_overlay_widget.cpp. The keys without signs and modifiers it
/// reads itself (`media/viewer.rs`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    /// Asks where to keep the file
    Save,
    /// One step larger, or smaller
    Zoom(bool),
    /// The next picture of a film that stands, or the one before
    Frame(bool),
    /// The next chapter of a film, or the one before
    Chapter(bool),
    /// A film takes the whole screen, or gives it back
    Full,
}

impl Command {
    /// What `shortcuts-custom.json` of Telegram Desktop calls it
    pub fn name(self) -> Option<String> {
        let name = match self {
            Self::Close => "close_telegram",
            Self::Lock => "lock_telegram",
            Self::Minimize => "minimize_telegram",
            Self::Quit => "quit_telegram",
            Self::ReopenClosedWindow => "reopen_closed_window",
            Self::CloseOtherWindows => "close_other_windows",
            Self::MediaPlay => "media_play",
            Self::MediaPause => "media_pause",
            Self::MediaPlayPause => "media_playpause",
            Self::MediaStop => "media_stop",
            Self::MediaPrevious => "media_previous",
            Self::MediaNext => "media_next",
            Self::Search => "search",
            Self::ChatPrevious => "previous_chat",
            Self::ChatNext => "next_chat",
            Self::ChatFirst => "first_chat",
            Self::ChatLast => "last_chat",
            Self::ChatSelf => "self_chat",
            Self::ChatPinned(n) => return Some(format!("pinned_chat{n}")),
            Self::ShowAccount(n) => return Some(format!("account{n}")),
            Self::ShowAllChats => "all_chats",
            Self::ShowFolder(n) => return Some(format!("folder{n}")),
            Self::ShowFolderLast => "last_folder",
            Self::FolderNext => "next_folder",
            Self::FolderPrevious => "previous_folder",
            Self::ShowScheduled => "show_scheduled",
            Self::ShowArchive => "show_archive",
            Self::ShowContacts => "show_contacts",
            Self::JustSendMessage => "message",
            Self::SendSilentMessage => "message_silently",
            Self::ScheduleMessage => "message_scheduled",
            Self::ToggleWebPagePreview => "toggle_webpage_preview",
            Self::StashMessage => "stash_message",
            Self::RecordVoice => "record_voice",
            Self::RecordRound => "record_round",
            Self::ReadChat => "read_chat",
            Self::ArchiveChat => "archive_chat",
            Self::MediaViewerFullscreen => "media_viewer_video_fullscreen",
            Self::ShowHighlightedMessageMenu => "show_highlighted_message_menu",
            Self::ShowChatMenu => "show_chat_menu",
            Self::ShowChatPreview => "show_chat_preview",
            Self::ShowAdminLog => "show_admin_log",
            Self::Switch(_)
            | Self::Reply(_)
            | Self::Attach
            | Self::EditPhoto
            | Self::Found(_)
            | Self::Back
            | Self::Viewer(_)
            | Self::ZoomReset
            | Self::Extend(..)
            | Self::Plain(_) => return None,
        };
        Some(name.into())
    }

    fn named(name: &str) -> Option<Self> {
        let all = groups().into_iter().flatten().chain([Self::CloseOtherWindows]);
        all.into_iter().find(|command| command.name().as_deref() == Some(name))
    }

    /// What the settings call it
    pub fn label(self) -> String {
        let numbered = |key: &str, n: u8| tf(key, &[("index", &n.to_string())]);
        let words = match self {
            Self::Close => t("lng_shortcuts_close"),
            Self::Lock => t("lng_shortcuts_lock"),
            Self::Minimize => t("lng_shortcuts_minimize"),
            Self::Quit => t("lng_shortcuts_quit"),
            Self::ReopenClosedWindow => t("lng_shortcuts_reopen_closed_window"),
            Self::MediaPlay => t("lng_shortcuts_media_play"),
            Self::MediaPause => t("lng_shortcuts_media_pause"),
            Self::MediaPlayPause => t("lng_shortcuts_media_play_pause"),
            Self::MediaStop => t("lng_shortcuts_media_stop"),
            Self::MediaPrevious => t("lng_shortcuts_media_previous"),
            Self::MediaNext => t("lng_shortcuts_media_next"),
            Self::Search => t("lng_shortcuts_search"),
            Self::ChatPrevious => t("lng_shortcuts_chat_previous"),
            Self::ChatNext => t("lng_shortcuts_chat_next"),
            Self::ChatFirst => t("lng_shortcuts_chat_first"),
            Self::ChatLast => t("lng_shortcuts_chat_last"),
            Self::ChatSelf => t("lng_shortcuts_chat_self"),
            Self::ChatPinned(n) => return numbered("lng_shortcuts_chat_pinned_n", n),
            Self::ShowAccount(n) => return numbered("lng_shortcuts_show_account_n", n),
            Self::ShowAllChats => t("lng_shortcuts_show_all_chats"),
            Self::ShowFolder(n) => return numbered("lng_shortcuts_show_folder_n", n),
            Self::ShowFolderLast => t("lng_shortcuts_show_folder_last"),
            Self::FolderNext => t("lng_shortcuts_folder_next"),
            Self::FolderPrevious => t("lng_shortcuts_folder_previous"),
            Self::ShowScheduled => t("lng_shortcuts_scheduled"),
            Self::ShowArchive => t("lng_shortcuts_archive"),
            Self::ShowContacts => t("lng_shortcuts_contacts"),
            Self::JustSendMessage => t("lng_shortcuts_just_send"),
            Self::SendSilentMessage => t("lng_shortcuts_silent_send"),
            Self::ScheduleMessage => t("lng_shortcuts_schedule"),
            Self::ToggleWebPagePreview => t("lng_shortcuts_toggle_link_preview"),
            Self::StashMessage => t("lng_shortcuts_stash_message"),
            Self::RecordVoice => t("lng_shortcuts_record_voice_message"),
            Self::RecordRound => t("lng_shortcuts_record_round_message"),
            Self::ReadChat => t("lng_shortcuts_read_chat"),
            Self::ArchiveChat => t("lng_shortcuts_archive_chat"),
            Self::MediaViewerFullscreen => t("lng_shortcuts_media_fullscreen"),
            Self::ShowHighlightedMessageMenu => t("lng_shortcuts_highlighted_message_menu"),
            Self::ShowChatMenu => t("lng_shortcuts_show_chat_menu"),
            Self::ShowChatPreview => t("lng_shortcuts_show_chat_preview"),
            Self::ShowAdminLog => t("lng_shortcuts_admin_log"),
            // The settings do not list them.
            Self::CloseOtherWindows
            | Self::Switch(_)
            | Self::Reply(_)
            | Self::Attach
            | Self::EditPhoto
            | Self::Found(_)
            | Self::Back
            | Self::Viewer(_)
            | Self::ZoomReset
            | Self::Extend(..)
            | Self::Plain(_) => "",
        };
        words.into()
    }

    /// AutoRepeatCommands, and the keys that move or write: a key that is
    /// held does every other command only once. The viewer says itself which
    /// of its keys come again.
    fn repeats(self) -> bool {
        matches!(
            self,
            Self::MediaPrevious
                | Self::MediaNext
                | Self::ChatPrevious
                | Self::ChatNext
                | Self::ChatFirst
                | Self::ChatLast
                | Self::Switch(_)
                | Self::Reply(_)
                | Self::Found(_)
                | Self::Viewer(_)
                | Self::Extend(..)
                | Self::Plain(_)
        )
    }

    /// Which command of a key is asked first: Request::check. What the open
    /// chat does comes before what the list of chats does, and the folders
    /// before the pinned chats. The viewer lies over all of them.
    fn rank(self) -> u8 {
        match self {
            Self::Viewer(_) => 3,
            Self::RecordVoice | Self::RecordRound => 2,
            Self::ShowAllChats | Self::ShowFolder(_) | Self::ShowFolderLast => 1,
            _ => 0,
        }
    }
}

/// The commands as the settings list them, group after group: Entries of
/// settings_shortcuts.cpp. Two of its commands are not here, because TDLib
/// 1.8.61 has nothing for them: the AI style and the editor of articles.
pub fn groups() -> Vec<Vec<Command>> {
    use Command::*;
    let folders = [ShowFolderLast, FolderNext, FolderPrevious, ShowArchive, ShowContacts];
    vec![
        vec![Close, Lock, Minimize, Quit, ReopenClosedWindow],
        vec![Search],
        vec![ChatPrevious, ChatNext, ChatFirst, ChatLast, ChatSelf],
        (1..=8).map(ChatPinned).collect(),
        (1..=6).map(ShowAccount).collect(),
        [ShowAllChats].into_iter().chain((1..=6).map(ShowFolder)).chain(folders).collect(),
        vec![
            ReadChat,
            ArchiveChat,
            ShowScheduled,
            ShowHighlightedMessageMenu,
            ShowChatMenu,
            ShowChatPreview,
        ],
        vec![JustSendMessage, SendSilentMessage, ScheduleMessage],
        vec![ToggleWebPagePreview, StashMessage],
        vec![RecordVoice, RecordRound],
        vec![ShowAdminLog],
        vec![MediaViewerFullscreen],
        vec![MediaPlay, MediaPause, MediaPlayPause, MediaStop, MediaPrevious, MediaNext],
    ]
}

/// The keys that Telegram Desktop gives its commands: fillDefaults of
/// core/shortcuts.cpp, the first keys of a command first. The keys Search and
/// Find are left out, because GPUI never tells about them; so are the keys of
/// its support mode. The media keys come from Windows (`media/system_media.rs`).
fn defaults() -> Vec<(String, Command)> {
    use Command::*;
    let mut keys: Vec<(String, Command)> = [
        ("ctrl-w", Close),
        ("ctrl-f4", Close),
        ("ctrl-l", Lock),
        ("ctrl-m", Minimize),
        ("ctrl-q", Quit),
        ("ctrl-shift-t", ReopenClosedWindow),
        ("ctrl-shift-w", CloseOtherWindows),
        ("ctrl-f", Search),
        ("ctrl-pagedown", ChatNext),
        ("alt-down", ChatNext),
        ("ctrl-pageup", ChatPrevious),
        ("alt-up", ChatPrevious),
        ("ctrl-alt-home", ChatFirst),
        ("ctrl-alt-end", ChatLast),
        ("ctrl-shift-down", FolderNext),
        ("ctrl-shift-up", FolderPrevious),
        ("ctrl-0", ChatSelf),
        ("ctrl-9", ShowArchive),
        ("ctrl-j", ShowContacts),
        ("ctrl-space", ShowHighlightedMessageMenu),
        ("ctrl-r", ReadChat),
        ("ctrl-\\", ShowChatMenu),
        ("ctrl-]", ShowChatPreview),
        ("ctrl-r", RecordVoice),
        ("ctrl-s", StashMessage),
    ]
    .into_iter()
    .map(|(keys, command)| (keys.to_string(), command))
    .collect();
    for n in 1..=8u8 {
        keys.push((format!("ctrl-{n}"), ChatPinned(n)));
        // kShowFolder: all chats, six folders and the last one
        let folder = match n {
            1 => ShowAllChats,
            8 => ShowFolderLast,
            n => ShowFolder(n - 1),
        };
        keys.push((format!("ctrl-{n}"), folder));
    }
    keys
}

/// The keys that no setting changes, in the place where Telegram Desktop
/// reads them. The last ones are keys of text fields too. The window with all
/// the keys is not here: it opens by the sign «?» and not by a key
/// (`ui/frame.rs`). The viewer has the plus, the star and the minus of the
/// numbers too: Windows tells of them as of the signs.
const FIXED: &[(&str, Command)] = &[
    ("ctrl-tab", Command::Switch(true)),
    ("ctrl-shift-tab", Command::Switch(false)),
    ("ctrl-up", Command::Reply(true)),
    ("ctrl-down", Command::Reply(false)),
    ("ctrl-o", Command::Attach),
    ("ctrl-e", Command::EditPhoto),
    ("f3", Command::Found(true)),
    ("shift-f3", Command::Found(false)),
    ("back", Command::Back),
    ("ctrl-s", Command::Viewer(View::Save)),
    ("ctrl-=", Command::Viewer(View::Zoom(true))),
    ("ctrl-shift-=", Command::Viewer(View::Zoom(true))),
    ("ctrl-shift-8", Command::Viewer(View::Zoom(true))),
    ("ctrl-]", Command::Viewer(View::Zoom(true))),
    ("ctrl--", Command::Viewer(View::Zoom(false))),
    ("ctrl-shift--", Command::Viewer(View::Zoom(false))),
    ("ctrl-0", Command::ZoomReset),
    (",", Command::Viewer(View::Frame(false))),
    (".", Command::Viewer(View::Frame(true))),
    ("alt-left", Command::Viewer(View::Chapter(false))),
    ("alt-right", Command::Viewer(View::Chapter(true))),
    ("ctrl-enter", Command::Viewer(View::Full)),
    ("alt-enter", Command::Viewer(View::Full)),
    ("shift-left", Command::Extend("left", false)),
    ("shift-right", Command::Extend("right", false)),
    ("shift-home", Command::Extend("home", false)),
    ("shift-end", Command::Extend("end", false)),
    ("ctrl-shift-left", Command::Extend("left", true)),
    ("ctrl-shift-right", Command::Extend("right", true)),
    ("ctrl-shift-home", Command::Extend("home", true)),
    ("ctrl-shift-end", Command::Extend("end", true)),
    ("up", Command::Plain("up")),
    ("down", Command::Plain("down")),
    ("enter", Command::Plain("enter")),
    ("backspace", Command::Plain("backspace")),
    ("delete", Command::Plain("delete")),
];

/// kCountLimit: how many lines of the user's file are read
const LIMIT: usize = 256;
/// The files beside `layout.txt`
const CUSTOM: &str = "shortcuts-custom.txt";
const USUAL: &str = "shortcuts-default.txt";
const HEADER: &str = "# The key combinations of Rustgram that differ from the usual ones.\n\
                      # Settings > Keyboard shortcuts changes them.\n\
                      # A line is `keys = commands`; keys without commands do nothing.\n\
                      # shortcuts-default.txt names every command.\n";

/// What is held and the key itself, which may be a minus: `ctrl--`.
fn parts(keys: &str) -> (&str, &str) {
    match keys.strip_suffix("--") {
        Some(held) => (held, "-"),
        None if keys == "-" => ("", "-"),
        None => keys.rsplit_once('-').unwrap_or(("", keys)),
    }
}

/// Whether GPUI tells of such a key: a letter or a sign, or one of the names
/// of `parse_immutable` in its `events.rs` for Windows.
fn is_key(key: &str) -> bool {
    const NAMED: [&str; 18] = [
        "space", "backspace", "enter", "tab", "up", "down", "right", "left", "home", "end", "pageup",
        "pagedown", "back", "forward", "escape", "insert", "delete", "menu",
    ];
    let number = key.strip_prefix('f').filter(|number| !number.starts_with('0'));
    let function = number.and_then(|number| number.parse::<u8>().ok()).is_some_and(|n| (1..=24).contains(&n));
    key.chars().count() == 1 || NAMED.contains(&key) || function
}

/// Writes keys the one way that the table knows: `ctrl-alt-shift-key`, the
/// key as the English layout has it. `ctrl+w` is read too.
pub fn spell(keys: &str) -> Option<String> {
    let keys = keys.trim().to_lowercase().replace('+', "-");
    let (held, key) = parts(&keys);
    let mut on = [false; 3];
    for name in held.split('-').filter(|name| !name.is_empty()) {
        let at = ["ctrl", "alt", "shift"].iter().position(|known| *known == name)?;
        on[at] = true;
    }
    let key = match key {
        "pgup" => "pageup",
        "pgdown" => "pagedown",
        "esc" => "escape",
        "return" => "enter",
        "del" => "delete",
        "ins" => "insert",
        key => key,
    };
    if key.contains(char::is_whitespace) || !is_key(key) {
        return None;
    }
    let held: String =
        on.into_iter().zip(["ctrl-", "alt-", "shift-"]).filter(|(on, _)| *on).map(|(_, name)| name).collect();
    Some(held + key)
}

/// The keys of a combination as the user reads them, one by one: `Ctrl`, `↓`.
pub fn caps(keys: &str) -> Vec<String> {
    let (held, key) = parts(keys);
    let title = |word: &str| {
        let mut letters = word.chars();
        letters.next().map(|first| first.to_uppercase().chain(letters).collect::<String>())
    };
    let mut caps: Vec<String> = held.split('-').filter_map(title).collect();
    // ToDisplayString: arrows for the arrow keys, and the word for the space bar
    caps.push(match key {
        "up" => "↑".into(),
        "down" => "↓".into(),
        "left" => "←".into(),
        "right" => "→".into(),
        "space" => t("lng_keys_legend_space").into(),
        "pageup" => "PgUp".into(),
        "pagedown" => "PgDown".into(),
        "escape" => "Esc".into(),
        "delete" => "Del".into(),
        "insert" => "Ins".into(),
        key => title(key).unwrap_or_default(),
    });
    caps
}

pub fn show(keys: &str) -> String {
    caps(keys).join("+")
}

/// A pressed key written as the table writes its keys: by its place on the
/// English layout. Nothing for a modifier on its own.
pub fn place(keystroke: &Keystroke, cx: &App) -> Option<String> {
    place_by(keystroke, &**cx.keyboard_mapper())
}

fn place_by(keystroke: &Keystroke, mapper: &dyn PlatformKeyboardMapper) -> Option<String> {
    let held = keystroke.modifiers;
    if keystroke.is_modifier_key() || held.platform || held.function {
        return None;
    }
    let spelled = |shift: bool, key: &str| {
        let names = [(held.control, "ctrl-"), (held.alt, "alt-"), (shift, "shift-")];
        names.into_iter().filter(|(on, _)| *on).map(|(_, name)| name).collect::<String>() + key
    };
    let key = keystroke.key.as_str();
    // Letters and the keys with names are the same in every layout.
    if key.chars().count() > 1 || key.chars().all(|c| c.is_ascii_alphabetic()) {
        return Some(spelled(held.shift, key));
    }
    // A sign is found by asking where each key of the English layout is now.
    for sign in "`1234567890-=[]\\;',./".chars() {
        for shift in [false, true] {
            let mut asked = Keystroke { modifiers: held, key: sign.to_string(), key_char: None };
            asked.modifiers.shift = shift;
            let found = mapper.map_key_equivalent(asked, true);
            if found.inner().key == key && found.inner().modifiers == held {
                return Some(spelled(shift, &sign.to_string()));
            }
        }
    }
    None
}

/// The key combinations and their commands, as they are now.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcuts {
    /// The first keys of a command first
    now: Vec<(String, Vec<Command>)>,
}

impl Default for Shortcuts {
    fn default() -> Self {
        let mut shortcuts = Self { now: Vec::new() };
        for (keys, command) in defaults() {
            shortcuts.add(&keys, command);
        }
        shortcuts
    }
}

impl Shortcuts {
    pub fn commands(&self, keys: &str) -> &[Command] {
        let found = self.now.iter().find(|(known, _)| known == keys);
        found.map_or(&[][..], |(_, commands)| commands.as_slice())
    }

    /// The keys of a command
    pub fn keys(&self, command: Command) -> Vec<String> {
        let has = |(_, commands): &&(String, Vec<Command>)| commands.contains(&command);
        self.now.iter().filter(has).map(|(keys, _)| keys.clone()).collect()
    }

    /// One more command for the keys
    fn add(&mut self, keys: &str, command: Command) {
        let mut commands = self.commands(keys).to_vec();
        if !commands.contains(&command) {
            commands.push(command);
            self.put(keys, commands);
        }
    }

    /// The keys do these commands and no others.
    fn put(&mut self, keys: &str, commands: Vec<Command>) {
        let at = self.now.iter().position(|(known, _)| known == keys);
        match (at, commands.is_empty()) {
            (Some(at), true) => drop(self.now.remove(at)),
            (Some(at), false) => self.now[at].1 = commands,
            (None, true) => {}
            (None, false) => self.now.push((keys.into(), commands)),
        }
    }

    fn take(&mut self, keys: &str, command: Command) {
        let left = self.commands(keys).iter().copied().filter(|other| *other != command).collect();
        self.put(keys, left);
    }

    /// Other keys for a command, or none: Manager::change. The new keys leave
    /// what they did before.
    pub fn change(&mut self, was: Option<&str>, now: Option<&str>, command: Command) {
        if let Some(was) = was {
            self.take(was, command);
        }
        if let Some(now) = now {
            self.put(now, vec![command]);
        }
    }

    /// A command gets its usual keys back, beside what they do now:
    /// Manager::restoreDefaultFor.
    pub fn restore(&mut self, was: Option<&str>, now: &str, command: Command) {
        if let Some(was) = was {
            self.take(was, command);
        }
        self.add(now, command);
    }

    /// Reads the file of the user: every line says all that its keys do.
    fn read(&mut self, text: &str) {
        let lines = text.lines().map(str::trim).filter(|line| !line.starts_with('#'));
        for line in lines.take(LIMIT) {
            // A key can be the sign of equality itself.
            let Some((keys, names)) = line.rsplit_once('=') else { continue };
            let Some(keys) = spell(keys).filter(|keys| is_own_key(keys)) else { continue };
            let commands: Vec<Command> = names.split_whitespace().filter_map(Command::named).collect();
            // Names that nobody knows must not take the keys away from the rest.
            if commands.is_empty() && !names.trim().is_empty() {
                continue;
            }
            self.put(&keys, commands);
        }
    }

    fn lines<'a>(keys: impl Iterator<Item = &'a (String, Vec<Command>)>) -> String {
        let names = |commands: &[Command]| {
            let names: Vec<String> = commands.iter().filter_map(|command| command.name()).collect();
            names.join(" ")
        };
        keys.map(|(keys, commands)| format!("{keys} = {}\n", names(commands))).collect()
    }

    /// What differs from the usual keys, as `read` reads it.
    fn text(&self) -> String {
        let usual = Self::default();
        let changed = |(keys, commands): &&(String, Vec<Command>)| usual.commands(keys) != commands.as_slice();
        let gone = usual.now.iter().filter(|(keys, _)| self.commands(keys).is_empty());
        let gone: String = gone.map(|(keys, _)| format!("{keys} =\n")).collect();
        Self::lines(self.now.iter().filter(changed)) + &gone
    }

    pub fn is_usual(&self) -> bool {
        self.text().is_empty()
    }
}

/// The usual keys for the user to look at: shortcuts-default.json of
/// Telegram Desktop.
fn usual_text() -> String {
    let usual = Shortcuts::default();
    let keyless = groups().into_iter().flatten().filter(|command| usual.keys(*command).is_empty());
    let keyless: Vec<String> = keyless.filter_map(Command::name).collect();
    format!(
        "# version {}\n\
         # The key combinations of Rustgram before any change.\n\
         # Nothing reads this file: your own combinations belong in {CUSTOM}.\n\
         {}\
         # Commands without keys: {}\n",
        env!("CARGO_PKG_VERSION"),
        Shortcuts::lines(usual.now.iter()),
        keyless.join(" "),
    )
}

/// Where a file of the keys is kept: beside `layout.txt`. The made-up chats
/// have no files unless a check names its own `layout.txt`.
fn file(name: &str) -> Option<PathBuf> {
    let layout = match std::env::var_os("RUSTGRAM_LAYOUT") {
        Some(path) => PathBuf::from(path),
        None if std::env::args().any(|arg| arg.starts_with("--demo")) => return None,
        None => crate::telegram::td::root().join("layout.txt"),
    };
    Some(layout.with_file_name(name))
}

/// A command on its way from the keys to the window: all that its keys do.
#[derive(Clone, PartialEq, Debug, Action)]
#[action(namespace = keys, no_json)]
pub struct Key(pub Vec<Command>);

/// A row of the table: the keys, the place where they work, what they do.
type Row = (String, Option<&'static str>, Box<dyn Action>);

/// Every key combination of the program. The keys are written as the English
/// layout has them: a sign means the key in that place, whatever the layout.
/// Of two rows with the same keys the later one is asked first, so the keys
/// of the window come before those of a text field. The window has one row
/// for a key: the user's own commands of it come before those of `FIXED`.
/// Whether a text field does something with these keys. No command of the
/// user gets them: the window is asked before the field, and Ctrl+V would
/// paste nowhere any more. In Telegram Desktop a field keeps such keys too.
pub fn is_field_key(keys: &str) -> bool {
    let table = table(&Shortcuts { now: Vec::new() });
    table.iter().any(|(known, context, _)| context.is_some() && known == keys)
}

/// AllowWithoutModifiers of settings_shortcuts.cpp: whether a key may be a
/// combination on its own, because it writes nothing and moves nothing.
pub fn stands_alone(key: &str) -> bool {
    let function = key.len() > 1 && key.starts_with('f') && key[1..].bytes().all(|b| b.is_ascii_digit());
    function || matches!(key, "back" | "forward" | "menu")
}

/// Whether the file of the user may give these keys to a command: only what
/// the settings take, or a letter there would be lost to every text field.
fn is_own_key(keys: &str) -> bool {
    let (held, key) = parts(keys);
    let strong = held.split('-').any(|name| name == "ctrl" || name == "alt");
    (strong || stands_alone(key)) && !is_field_key(keys)
}

fn table(shortcuts: &Shortcuts) -> Vec<Row> {
    fn row(keys: &str, context: Option<&'static str>, action: impl Action) -> Row {
        (keys.into(), context, Box::new(action))
    }
    let field = Some(input::CONTEXT);
    let mut table: Vec<Row> = vec![
        row("backspace", field, input::Backspace),
        row("delete", field, input::Delete),
        row("left", field, input::Left),
        row("right", field, input::Right),
        row("up", field, input::Up),
        row("down", field, input::Down),
        row("shift-left", field, input::SelectLeft),
        row("shift-right", field, input::SelectRight),
        row("ctrl-a", field, input::SelectAll),
        row("ctrl-v", field, input::Paste),
        // While no field has the focus, it is pasted where a letter would go.
        row("ctrl-v", None, input::Paste),
        row("ctrl-c", field, input::Copy),
        // For text selected in messages when no field has the focus
        row("ctrl-c", None, input::Copy),
        row("ctrl-x", field, input::Cut),
        row("ctrl-b", field, input::Bold),
        row("ctrl-i", field, input::Italic),
        row("ctrl-u", field, input::Underline),
        row("ctrl-shift-x", field, input::Strike),
        row("ctrl-shift-m", field, input::Code),
        row("ctrl-shift-p", field, input::Spoiler),
        row("ctrl-k", field, input::MakeLink),
        row("ctrl-shift-n", field, input::Plain),
        row("ctrl-shift-.", field, input::Quote),
        row("ctrl-shift-k", field, input::CodeBlock),
        row("home", field, input::Home),
        row("end", field, input::End),
        row("enter", field, input::Submit),
        row("ctrl-enter", field, input::Send),
        row("shift-enter", field, input::Newline),
    ];
    // For the time being: the keys that the field has added itself.
    table.extend(input::keys().into_iter().map(|(keys, action)| (keys.into(), field, action)));
    let mut window = shortcuts.clone();
    for (keys, command) in FIXED {
        window.add(keys, *command);
    }
    table.extend(window.now.into_iter().map(|(keys, commands)| row(&keys, None, Key(commands))));
    table
}

/// What choosing a row of a list does
pub type Pick = Rc<dyn Fn(&mut Rustgram, i64, &mut Window, &mut Context<Rustgram>)>;

/// The list of chats in a box, where the arrows choose a row while the field
/// above it keeps the focus. The box tells it with every frame.
#[derive(Default)]
pub struct Picker {
    pub rows: Vec<i64>,
    /// The row that the arrows are at
    pub at: Option<usize>,
    pub scroll: ScrollHandle,
    pub pick: Option<Pick>,
    /// Which of those who are chosen the keys are at: `messages/chips.rs`
    pub chip: Option<usize>,
    /// The height of the window that the box is in
    pub window: f32,
}

/// How soon a key that is held comes again at the latest. Windows waits up
/// to a second before the first time.
const REPEAT: Duration = Duration::from_millis(1100);
/// kEnterGuardQuiet
const QUIET: Duration = Duration::from_millis(1500);

/// The files of the box, how they go (as files, covered) and what they cost
#[derive(Default)]
pub struct Boxed {
    pub photos: Vec<Attachment>,
    how: (bool, bool),
    price: i64,
}

impl Boxed {
    /// The price goes with the files, and not to what is sent meanwhile.
    fn take(photos: &mut Vec<Attachment>, how: (&mut bool, &mut bool), price: &mut i64) -> Self {
        Self { photos: take(photos), how: (take(how.0), take(how.1)), price: take(price) }
    }

    fn put(self, photos: &mut Vec<Attachment>, how: (&mut bool, &mut bool), price: &mut i64) {
        (*photos, (*how.0, *how.1), *price) = (self.photos, self.how, self.price);
    }
}

/// A message that was put aside, with what it answers and passes on, and maybe
/// with the files of the box: Data::ComposeStash
struct Stashed {
    text: Written,
    reply: Option<Message>,
    /// The number of that message as long as it is not here yet
    asked: i64,
    quoted: Option<Quoted>,
    /// The same as in `Passing`
    away: Option<(i64, Message)>,
    passed: Option<Waiting>,
    /// The price and the time that it is suggested to a channel with
    offer: Option<Terms>,
    files: Option<Boxed>,
}

impl Stashed {
    fn is_empty(&self) -> bool {
        let answers = self.reply.is_some() || self.asked != 0 || self.away.is_some();
        self.text.text.is_empty() && !answers && self.passed.is_none() && self.offer.is_none() && self.files.is_none()
    }
}

/// What the keys remember. It belongs to the window and not to an account.
#[derive(Default)]
pub struct Keys {
    pub shortcuts: Shortcuts,
    /// The key that went down last, and when
    held: Option<(Keystroke, Instant)>,
    /// Whether the key that is being looked at is held and has come again
    repeated: bool,
    /// The key that is held has moved the focus elsewhere: when it comes
    /// again, it is not a key of the new place.
    spent: bool,
    /// Till when Enter does nothing: `_enterGuardTill`
    quiet: Option<Instant>,
    /// The file of the user is there and could not be read, so nothing is
    /// written over it.
    frozen: bool,
    /// The chat that was open in the last frame
    opened: Option<i64>,
    /// The row of the settings that waits for its new keys: a command and
    /// which of its combinations
    pub recording: Option<(Command, usize)>,
    /// The row of the settings whose menu is open, and where
    pub shortcut_menu: Option<(Command, usize, Point<Pixels>)>,
    /// The chat that the arrows have chosen in the list of chats
    pub cursor: Option<i64>,
    /// Whether the list has yet to scroll to it
    pub reveal: bool,
    pub switcher: crate::app::switcher::Switcher,
    /// Whether the window with all the keys is open
    pub legend: bool,
    /// What had the focus before the arrows went into a menu, and the entry
    /// of the menu that they are at
    pub before_menu: Option<FocusHandle>,
    pub menu_entry: Option<FocusHandle>,
    pub picker: Picker,
    /// What was put aside, by account, chat and thread; the newest is the last
    stash: HashMap<(u32, i64, i64), Vec<Stashed>>,
    /// The window that this is about, and what belongs to the other ones
    window: Option<WindowId>,
    others: HashMap<WindowId, Keys>,
}

impl Global for Keys {}

impl Keys {
    /// From now on the chosen chat, the switcher and the like are those of
    /// this window: it is drawn next, or the user does something in it.
    pub fn turn_to(window: &Window, cx: &mut App) {
        let id = window.window_handle().window_id();
        if cx.global::<Self>().window == Some(id) {
            return;
        }
        let keys = cx.global_mut::<Self>();
        let mut other = keys.others.remove(&id).unwrap_or_default();
        swap(&mut keys.opened, &mut other.opened);
        swap(&mut keys.recording, &mut other.recording);
        swap(&mut keys.shortcut_menu, &mut other.shortcut_menu);
        swap(&mut keys.cursor, &mut other.cursor);
        swap(&mut keys.reveal, &mut other.reveal);
        swap(&mut keys.switcher, &mut other.switcher);
        swap(&mut keys.legend, &mut other.legend);
        swap(&mut keys.before_menu, &mut other.before_menu);
        swap(&mut keys.menu_entry, &mut other.menu_entry);
        swap(&mut keys.picker, &mut other.picker);
        if let Some(before) = keys.window.replace(id) {
            keys.others.insert(before, other);
        }
    }

    /// Remembers the user's keys and makes the table of them.
    /// As Telegram Desktop does it, the whole file is written anew: what the
    /// user wrote there by hand and nobody understood is gone.
    pub fn save(cx: &mut App) {
        let keys = cx.global::<Self>();
        let (text, frozen) = (keys.shortcuts.text(), keys.frozen);
        if !frozen
            && let Some(path) = file(CUSTOM)
            && let Err(error) = fs::write(path, HEADER.to_string() + &text)
        {
            eprintln!("{CUSTOM}: {error}");
        }
        rebind(cx);
    }

    /// A key has been released, so the next one is pressed anew.
    pub fn released(cx: &mut App) {
        cx.global_mut::<Self>().held = None;
    }

    /// Whether the key that is being looked at is held and has come again.
    pub fn repeats(cx: &App) -> bool {
        cx.global::<Self>().repeated
    }

    /// Application::guardEnter: a page or another program has brought the
    /// window forward, and an Enter that was meant for them is no yes here.
    pub fn guard_enter(cx: &mut App) {
        cx.global_mut::<Self>().quiet = Some(Instant::now() + QUIET);
    }

    /// The key has moved the focus elsewhere. Until it is let go, it does
    /// nothing more: in the new place it would be another key.
    pub fn spend(cx: &mut App) {
        cx.global_mut::<Self>().spent = true;
    }
}

/// Reads the user's keys and binds the table.
pub fn bind(cx: &mut App) {
    let mut shortcuts = Shortcuts::default();
    let frozen = match file(CUSTOM).map(fs::read_to_string) {
        Some(Ok(text)) => {
            shortcuts.read(&text);
            false
        }
        // No file yet: the keys are the usual ones.
        Some(Err(error)) if error.kind() == std::io::ErrorKind::NotFound => false,
        Some(Err(error)) => {
            eprintln!("{CUSTOM}: {error}");
            true
        }
        None => false,
    };
    // The list of the usual keys is written again when the program is another.
    if let Some(path) = file(USUAL) {
        let text = usual_text();
        if fs::read_to_string(&path).ok().as_ref() != Some(&text) {
            let _ = fs::write(path, text);
        }
    }
    cx.set_global(Keys { shortcuts, frozen, ..Keys::default() });
    load(cx);
    cx.on_keyboard_layout_change(rebind).detach();
    cx.intercept_keystrokes(first).detach();
}

/// Binds the table again: after the layout has changed, because what Windows
/// calls a key with a sign depends on it, and after the user has changed keys.
fn rebind(cx: &mut App) {
    cx.clear_key_bindings();
    load(cx);
}

fn load(cx: &mut App) {
    let bindings: Vec<_> = table(&cx.global::<Keys>().shortcuts)
        .into_iter()
        .filter_map(|(keys, context, action)| {
            let context =
                context.map(|context| KeyBindingContextPredicate::parse(context).unwrap().into());
            // `true`: the keys are places on the English layout, not signs.
            // Keys that the user has written badly are left out.
            KeyBinding::load(&keys, action, context, true, None, cx).ok()
        })
        .collect();
    // kBlockquoteSequence goes by the sign too: a layout may have the full
    // stop on another key, as the Russian one has.
    let field = KeyBindingContextPredicate::parse(input::CONTEXT).unwrap().into();
    let quote = KeyBinding::load("ctrl-shift-.", Box::new(input::Quote), Some(field), false, None, cx);
    let bindings = bindings.into_iter().chain(quote.ok());
    cx.bind_keys(bindings);
}

/// Sees every key of a window with chats before the table does.
fn first(event: &KeystrokeEvent, window: &mut Window, cx: &mut App) {
    // Notifications have windows of their own, and the passcode has its page.
    let (shell, room) = (window.root::<Shell>().flatten(), window.root::<Room>().flatten());
    if shell.is_none() && room.is_none() {
        return;
    }
    Keys::turn_to(window, cx);
    let now = Instant::now();
    let keys = cx.global_mut::<Keys>();
    let again = |(key, at): &(Keystroke, Instant)| *key == event.keystroke && now - *at < REPEAT;
    keys.repeated = keys.held.as_ref().is_some_and(again);
    keys.held = Some((event.keystroke.clone(), now));
    keys.spent &= keys.repeated;
    if keys.spent {
        return cx.stop_propagation();
    }
    // skipGuardedEnter: every early one puts the end off.
    if event.keystroke.key == "enter" && let Some(till) = keys.quiet {
        let early = now < till || keys.repeated;
        keys.quiet = early.then_some(now + QUIET);
        if early {
            return cx.stop_propagation();
        }
    }
    let view = match (shell, room) {
        (Some(shell), _) if shell.read(cx).lock.is_none() => shell.read(cx).view(),
        (None, Some(room)) => room.read(cx).view.clone(),
        _ => return,
    };
    if view.update(cx, |this, cx| this.key_first(&event.keystroke, window, cx)) {
        cx.stop_propagation();
    }
}

/// Whether a text field has the focus.
pub fn typing(window: &Window) -> bool {
    window.context_stack().iter().any(|context| context.contains(input::CONTEXT))
}

/// What a key would write in a text field, if anything.
pub fn typed(keystroke: &Keystroke) -> Option<&str> {
    let held = keystroke.modifiers;
    let text = keystroke.key_char.as_deref().filter(|_| !(held.control || held.alt || held.platform))?;
    (!text.is_empty() && !text.chars().any(char::is_control)).then_some(text)
}

/// The commands of one key in the order in which they are asked: Request::check.
fn ordered(commands: &[Command]) -> Vec<Command> {
    let mut commands = commands.to_vec();
    commands.sort_by_key(|command| std::cmp::Reverse(command.rank()));
    commands
}

/// The neighbour in a list that ends: nobody is beyond its edges. Without a
/// place in it the way down begins at the top.
fn beside(list: &[i64], now: Option<i64>, step: isize) -> Option<i64> {
    let Some(now) = now else { return list.first().copied().filter(|_| step > 0) };
    let at = list.iter().position(|id| *id == now)?;
    list.get(at.checked_add_signed(step)?).copied()
}

impl Rustgram {
    /// Keeps what the keys remember in step with the window. Called with
    /// every frame.
    pub fn follow_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        Keys::turn_to(window, cx);
        // Every menu is drawn with this focus, so it has to be there first.
        crate::ui::menu_focus(cx);
        crate::ui::begin_menus(window);
        // Whether what has the focus is still there is known when the frame
        // is drawn.
        let seen = window.focused(cx);
        cx.defer_in(window, move |this, window, cx| this.key_mend_focus(seen, window, cx));
        self.switcher_note_chat(cx);
        // A chat that is opened takes the choice of the arrows away, or the
        // keys would go on to mean a chat that was chosen long ago.
        if cx.global::<Keys>().opened != self.selected {
            let keys = cx.global_mut::<Keys>();
            keys.opened = self.selected;
            if self.selected.is_some() {
                keys.cursor = None;
            }
        }
    }

    /// What had the focus may be gone from the window: a button that the
    /// keys had come to loses the focus when it is drawn no more, and a text
    /// field that is hidden keeps it. GPUI then tells nothing in the window
    /// about the keys, not even Esc. So the focus goes to the open box, or
    /// else to the window itself. `seen` had the focus when the frame was
    /// begun: a key may have moved the focus since, to something that the
    /// next frame draws for the first time.
    fn key_mend_focus(&mut self, seen: Option<FocusHandle>, window: &mut Window, cx: &mut Context<Self>) {
        let now = window.focused(cx);
        if now != seen || now.is_some_and(|focus| focus.is_rendered(window)) {
            return;
        }
        let boxed = self.dialog.is_some() && self.dialog_focus.is_rendered(window);
        window.focus(if boxed { &self.dialog_focus } else { &self.root_focus }, cx);
    }

    /// The keys that are taken before the table is asked: those of a row of
    /// the settings that waits for its keys, and those of the switcher.
    fn key_first(&mut self, keystroke: &Keystroke, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if cx.global::<Keys>().recording.is_some() {
            return self.shortcut_key(keystroke, window, cx);
        }
        if keystroke.key == "escape" && crate::kit::scroll::stop_auto(window) {
            return true;
        }
        self.switcher_key(keystroke, window, cx)
    }

    /// Returns whether a command of the keys was done. The keys of a refused
    /// one go on to the text fields and to the listeners of the window.
    pub fn run(&mut self, commands: &[Command], window: &mut Window, cx: &mut Context<Self>) -> bool {
        let keys = cx.global::<Keys>();
        // HandleEvent: while the switcher is open, only its own keys are heard.
        let (switching, again) = (keys.switcher.is_open(), keys.repeated);
        let heard = |command: &Command| !switching || matches!(command, Command::Switch(_));
        // setAutoRepeat(false): the key is taken, and nothing is done again.
        let mut asked = ordered(commands).into_iter().filter(heard);
        asked.any(|command| (again && !command.repeats()) || self.run_one(command, window, cx))
    }

    /// Something lies over the chats and takes their commands: isLayerShown.
    pub fn keys_covered(&self, cx: &App) -> bool {
        self.dialog.is_some()
            || self.settings.is_some()
            || !self.photos.is_empty()
            || !self.articles.is_empty()
            || self.login.is_some()
            || self.drawer
            || cx.global::<Keys>().legend
    }

    /// Whether an article is read and nothing lies over it.
    fn article_leads(&self, cx: &App) -> bool {
        let over = self.dialog.is_some() || self.settings.is_some() || cx.global::<Keys>().legend;
        !self.articles.is_empty() && !over
    }

    fn run_one(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) -> bool {
        use Command::*;
        // The commands of the program work over everything: startShortcuts.
        match command {
            Quit => {
                self.quit(window, cx);
                return true;
            }
            Lock if self.layout.lock.is_none() => return false,
            Lock => {
                self.ask_lock(cx);
                return true;
            }
            Minimize => {
                window.minimize_window();
                return true;
            }
            Close if self.viewer_is_here(window) => {
                self.close_viewer(window, cx);
                return true;
            }
            Close => {
                // As the cross of the window: to the tray, if there is one.
                let closes = match self.windows.kind {
                    Some(_) => self.room_cross(window, cx),
                    None => self.on_cross(window, cx),
                };
                if closes {
                    window.remove_window();
                }
                return true;
            }
            ReopenClosedWindow | CloseOtherWindows => {
                cx.emit(if command == CloseOtherWindows { Ask::CloseOthers } else { Ask::Reopen });
                return true;
            }
            MediaPlay | MediaPause | MediaPlayPause | MediaStop | MediaPrevious | MediaNext => {
                return self.run_player(command, cx);
            }
            _ => {}
        }
        // Stories and the viewer take every other key themselves.
        if self.viewer_is_here(window) || self.story.is_some() {
            return match command {
                Viewer(key) if self.story.is_none() => self.viewer_command(key, window, cx),
                // The same as its keys Ctrl+Enter and Alt+Enter
                MediaViewerFullscreen if self.story.is_none() => {
                    self.viewer_command(View::Full, window, cx)
                }
                _ => false,
            };
        }
        match command {
            Plain(key) => return self.window_key(key, false, window, cx),
            Switch(forward) => return self.passing_step(forward, cx) || self.switcher_tab(forward, window, cx),
            Back => return self.key_step_out(window, cx),
            // Iv::Controller: the page has these keys while it is read.
            Search | Viewer(View::Zoom(_)) | ZoomReset if self.article_leads(cx) => {
                match command {
                    Viewer(View::Zoom(larger)) => self.article_zoom(Some(larger), cx),
                    ZoomReset => self.article_zoom(None, cx),
                    _ => self.article_find(window, cx),
                }
                return true;
            }
            StashMessage if !self.photos.is_empty() => return self.key_stash_files(window, cx),
            // SendFilesBox::keyPressEvent and EditCaptionBox::keyPressEvent
            Attach | EditPhoto if !self.photos.is_empty() => {
                if self.dialog.is_some() || self.editor_focus(cx).is_some() {
                    return false;
                }
                match command {
                    Attach => self.pick_photos(window, cx),
                    _ if self.editing.is_none() => return false,
                    _ => self.editor_open(0, window, cx),
                }
                return true;
            }
            _ => {}
        }
        if self.keys_covered(cx) {
            return false;
        }
        if let Extend(key, by_word) = command {
            return self.key_extend(key, by_word, window, cx);
        }
        // AdminLog::Widget::setupShortcuts: the log hides its chat, and has
        // only the key of the search.
        let chat = self.selected.filter(|_| self.log_shown().is_none());
        // The open chat has the keys unless the user is in the field above
        // the list of chats.
        let in_chat = chat.is_some() && !self.search.focus_handle(cx).is_focused(window);
        let cursor = cx.global::<Keys>().cursor.filter(|id| self.chat(*id).is_some());
        match command {
            // What the profile has nothing to search in leaves the key to the
            // chat, unless it covers it.
            Search if self.profile_leads(window) && self.profile_search(window, cx) => {}
            Search if self.profile.is_some() && self.sections.hides => return false,
            Search => match self.selected {
                Some(_) => self.open_finder(window, cx),
                // Without a chat the field above the list searches: the
                // narrow list has no such field.
                None if self.layout.collapsed && !is_single(window) => return false,
                None => window.focus(&self.search.focus_handle(cx), cx),
            },
            ChatPrevious => return self.key_step_chat(-1, window, cx),
            ChatNext => return self.key_step_chat(1, window, cx),
            ChatFirst => return self.key_edge_chat(true, window, cx),
            ChatLast => return self.key_edge_chat(false, window, cx),
            ChatSelf => self.open_peer(self.me, window, cx),
            // A window for one chat has no list for these.
            ChatPinned(_) | ShowAllChats | ShowFolder(_) | ShowFolderLast | FolderNext | FolderPrevious | ShowArchive
                if self.windows.is_alone() =>
            {
                return false;
            }
            ChatPinned(n) => {
                let Some(id) = self.key_pinned_chats().get(n as usize - 1).copied() else { return false };
                self.open(id, window, cx);
            }
            ShowAccount(n) => {
                let mut numbers: Vec<u32> =
                    self.peers.borrow().iter().map(|(number, _)| *number).collect();
                numbers.sort_unstable();
                match numbers.get(n as usize - 1) {
                    Some(number) if *number != self.number => cx.emit(Ask::Show(*number)),
                    _ => return false,
                }
            }
            // Without folders these keys open the pinned chats.
            ShowAllChats | ShowFolder(_) | ShowFolderLast if self.folders.len() < 2 => return false,
            ShowAllChats => self.key_show_folder(0, window, cx),
            ShowFolder(n) => self.key_show_folder(n as usize, window, cx),
            ShowFolderLast => self.key_show_folder(usize::MAX, window, cx),
            FolderNext => return self.key_step_folder(1, window, cx),
            FolderPrevious => return self.key_step_folder(-1, window, cx),
            ShowArchive => {
                if !self.chats.iter().any(|chat| chat.lists.contains_key(&ARCHIVE)) {
                    return false;
                }
                self.show_folder(ARCHIVE, window, cx);
            }
            ShowContacts => self.ask_contacts(window, cx),
            ShowScheduled => {
                let Some(chat) = chat.filter(|_| in_chat && self.can_write() && self.thread.is_none())
                else {
                    return false;
                };
                self.ask(Dialog::Later { chat }, window, cx);
            }
            JustSendMessage | SendSilentMessage | ScheduleMessage if !in_chat || !self.can_write() => {
                return false;
            }
            JustSendMessage => self.send(cx),
            // Nobody is told about what the user writes to themselves anyway.
            SendSilentMessage if chat == Some(self.me) => return false,
            SendSilentMessage => self.send_as(How { quiet: Some(true), ..How::default() }, window, cx),
            ScheduleMessage => {
                // The server cannot keep what it cannot read.
                let secret = chat.and_then(|id| self.chat(id)).is_some_and(|chat| chat.secret.is_some());
                let Some(chat) = chat.filter(|_| !secret) else { return false };
                self.ask_when(chat, None, model::now() + 3600, window, cx);
            }
            ToggleWebPagePreview => return in_chat && self.toggle_link_page(cx),
            StashMessage => return in_chat && self.key_stash_message(window, cx),
            // HistoryWidget::setupShortcuts: while the open chat shows the
            // button that records, these keys are its own, and the list of
            // chats does not get them.
            RecordVoice | RecordRound => {
                let idle = self.editing.is_none() && !self.finder.open && !self.may_start();
                if !(in_chat && idle && self.can_write() && self.composer.read(cx).text().is_empty()) {
                    return false;
                }
                self.record_and_lock(command == RecordRound, cx);
            }
            ReadChat => {
                let Some(id) = cursor else { return false };
                if self.chat(id).is_some_and(|chat| chat.is_unread()) {
                    self.read_chat(id, cx);
                }
            }
            ArchiveChat => {
                let Some(id) = cursor.filter(|_| self.forums.open.is_none()) else { return false };
                let archived = self.chat(id).is_some_and(|chat| chat.lists.contains_key(&ARCHIVE));
                self.archive_chat(id, !archived, cx);
            }
            ShowHighlightedMessageMenu => return in_chat && self.key_marked_menu(cx),
            ShowChatMenu => {
                let width = window.viewport_size().width;
                match (chat.filter(|_| in_chat), cursor) {
                    // Where the menu of the top bar opens in Telegram Desktop
                    (Some(id), _) => self.open_chat_menu(id, point(width, px(title_height() + TOP_BAR)), cx),
                    (None, Some(id)) => {
                        let at = self.key_cursor_place(cx).unwrap_or(point(px(0.), px(title_height() + TOP_BAR)));
                        self.open_chat_menu(id, at, cx);
                    }
                    (None, None) => return false,
                }
            }
            ShowChatPreview => return self.preview_by_key(window, cx),
            ShowAdminLog => {
                let Some(found) = chat.and_then(|id| self.chat(id)).filter(|_| in_chat) else {
                    return false;
                };
                let (id, power) = (found.id, found.power);
                let large = self.td.is_none() || id < crate::telegram::td::CHANNELS;
                if !(power.info || power.ban || power.promote) || !large {
                    return false;
                }
                self.ask_journal(id, window, cx);
            }
            Reply(up) if chat.is_some() => self.step_reply(up, window, cx),
            Reply(_) => return false,
            Attach if in_chat && self.can_write() => self.pick_photos(window, cx),
            Attach => return false,
            EditPhoto => {
                let edited = self.editing.as_ref().filter(|message| in_chat && message.may_swap());
                if !edited.and_then(|message| message.media.as_ref()).is_some_and(|media| media.clip.is_none()) {
                    return false;
                }
                self.attach_edited(window, cx);
            }
            Found(older) if self.finder.open => self.step_found(older, cx),
            Found(_) => return false,
            // All of these have returned above.
            Quit | Lock | Minimize | Close | ReopenClosedWindow | CloseOtherWindows => return false,
            MediaPlay | MediaPause | MediaPlayPause | MediaStop | MediaPrevious | MediaNext => {
                return false;
            }
            MediaViewerFullscreen | Viewer(_) | ZoomReset | Extend(..) | Plain(_) | Switch(_) | Back => return false,
        }
        cx.notify();
        true
    }

    /// The media keys: Instance::setupShortcuts.
    pub fn run_player(&mut self, command: Command, cx: &mut Context<Self>) -> bool {
        if self.story.is_some() {
            return self.story_media(command, cx);
        }
        let playing = self.playing.clone();
        let now = playing.borrow().as_ref().map(|player| (player.state.paused, player.track.clone()));
        let Some((paused, track)) = now else { return false };
        match command {
            Command::MediaStop => self.stop_playing(cx),
            Command::MediaPause if paused => {}
            Command::MediaPlay if !paused => {}
            // The viewer leafs through its films itself (smtcNext).
            Command::MediaPrevious | Command::MediaNext if track.film => {
                self.leaf(if command == Command::MediaNext { 1 } else { -1 }, cx);
            }
            Command::MediaPrevious => self.play_neighbour(&track, -1, cx),
            Command::MediaNext => self.play_neighbour(&track, 1, cx),
            _ => {
                if let Some(player) = playing.borrow().as_ref() {
                    player.toggle();
                }
                self.held_by_call = None;
            }
        }
        cx.notify();
        true
    }

    /// A key without modifiers. Returns whether the window had a use for it:
    /// otherwise it belongs to the text field with the focus, if there is one.
    pub fn window_key(&mut self, key: &str, shift: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // A preview is a menu too, but one that scrolls.
        if self.preview_key(key, window, cx) {
            return true;
        }
        if crate::ui::menu_shown(window, cx) {
            return self.menu_key(key, window, cx);
        }
        // The space bar chooses chats, and with Shift it begins to.
        let list = !self.keys_covered(cx) && self.root_focus.is_focused(window);
        if key == "space" && list && self.choice_key(shift, window, cx) {
            return true;
        }
        if self.article_leads(cx) {
            return self.article_key(key, shift, window, cx);
        }
        // With Shift it is another key: `Key_Up && !commonModifiers` of
        // history_widget.cpp. Tab goes back with it, and a page is a page.
        if shift && !matches!(key, "tab" | "pageup" | "pagedown") {
            return false;
        }
        if self.dialog.is_some() {
            return self.chips_key(key, window, cx) || self.dialog_key(key, shift, window, cx);
        }
        if self.settings.is_some() || self.login.is_some() {
            return self.page_key(key, shift, window, cx);
        }
        // SendFilesBox::keyPressEvent, wherever the focus is. In the caption
        // Enter may begin a new line, and the editor over the box has its own.
        let boxed = !self.photos.is_empty() && !typing(window) && self.editor_focus(cx).is_none();
        if key == "enter" && boxed && !cx.global::<Keys>().legend {
            if !Keys::repeats(cx) {
                self.send_photos(window, cx);
            }
            return true;
        }
        if self.keys_covered(cx) {
            return false;
        }
        let focused = |field: &gpui::Entity<input::TextInput>| field.focus_handle(cx).is_focused(window);
        let (search, composer, finder) =
            (focused(&self.search), focused(&self.composer), focused(&self.find_input));
        let panel = focused(&self.panel.find);
        let root = self.root_focus.is_focused(window);
        let page = matches!(key, "pageup" | "pagedown");
        // ContentWidget::processScrollKey
        if (root && !self.choosing() || page && !search && !finder) && self.profile_leads(window) {
            // The page stands at the right edge of the window.
            let size = window.viewport_size();
            let at = point(size.width - px(30.), size.height / 2.);
            if crate::kit::scroll::scroll_key(key, at, window) {
                return true;
            }
        }
        // An empty field has no use for the keys that delete.
        let chosen = !self.chosen.ids.is_empty()
            && (root || (composer && self.composer.read(cx).text().is_empty()));
        match key {
            // The chosen messages are deleted after a question:
            // history_inner_widget.cpp.
            "delete" | "backspace" if chosen => self.delete_chosen(window, cx),
            // The field searches while the user writes; Enter searches anew
            // at once, as requestSearch of history_view_compose_search.cpp
            // does, and F3 goes through what was found.
            "enter" if finder => self.search_inside(cx),
            _ if page && finder && self.found_page(key, cx) => {}
            "up" if composer => return self.key_edit_last(window, cx),
            _ if panel || (root && self.panel.picked.is_some()) => return self.panel_key(key, window, cx),
            _ if search || (root && self.selected.is_none()) => {
                return self.list_key(key, search, window, cx);
            }
            // While chats are chosen the arrows go through their list.
            _ if root && self.choosing() => return self.list_key(key, search, window, cx),
            // The fields of the chat have no use for a page up or down.
            _ if root || (page && (composer || finder)) => return self.chat_key(key, cx),
            _ => return false,
        }
        true
    }

    /// Whether the keys are those of the profile and not of the chat: it takes
    /// the place of the chat, or the pointer is over it.
    /// ponytail: a profile has no focus of its own, so the pointer stands for it.
    fn profile_leads(&self, window: &Window) -> bool {
        let over = window.mouse_position().x > self.list.viewport_bounds().right();
        self.profile.is_some() && (self.sections.hides || over)
    }

    /// Ctrl+F in the profile: among the members
    fn profile_search(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(profile) = &self.profile else { return false };
        match &profile.crowd.find {
            _ if profile.section.is_some() => return self.media_find_key(window, cx),
            Some(find) => window.focus(&find.focus_handle(cx), cx),
            None if profile.members.is_empty() => return false,
            None => self.crowd_find(window, cx),
        }
        true
    }

    /// Shift with the arrows, Home and End change what is selected in a message
    /// of the open chat: keyPressEvent of history_inner_widget.cpp.
    fn key_extend(&mut self, key: &str, by_word: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.root_focus.is_focused(window) || crate::ui::menu_shown(window, cx) {
            return false;
        }
        let selected = self.selecting.clone();
        let (chat, message) = selected.borrow().key();
        let Some(message) = self.message(chat, message).filter(|_| self.selected == Some(chat)) else { return false };
        let done = selected.borrow_mut().stretch(&message.text, key, by_word);
        if done {
            cx.notify();
        }
        done
    }

    /// The arrow up in an empty field edits the last message: keyPressEvent
    /// of history_widget.cpp.
    fn key_edit_last(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let answers = self.reply_to.is_some() || self.passing_away().is_some();
        let busy = self.editing.is_some() || answers || self.log_shown().is_some();
        if busy || !self.can_write() || !self.composer.read(cx).text().is_empty() {
            return false;
        }
        // The suggestions over the field have the arrows while they are there.
        !self.move_hint(0, cx) && self.edit_last_message(window, cx)
    }

    /// Keys of the open chat while no text field has them.
    fn chat_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        // The log over it has its own keys.
        if self.log_shown().is_some() {
            return false;
        }
        // ElasticScroll::keyPressEvent: a page, or twenty pixels for an arrow
        let page = self.list.viewport_bounds().size.height;
        let by = |by| crate::kit::scroll::scroll_list(&self.list, by);
        match key {
            "pageup" => by(-page),
            "pagedown" => by(page),
            "up" => by(px(-20.)),
            "down" => by(px(20.)),
            // The button in place of the field: sendBotStartCommand.
            "enter" if self.may_start() => self.start_bot(cx),
            _ => return false,
        }
        // A list tells its handler of the wheel only.
        self.on_scroll(self.list.logical_scroll_top().item_ix, cx);
        cx.notify();
        true
    }

    /// The chats that Ctrl with a number opens: the pinned ones of the folder.
    fn key_pinned_chats(&self) -> Vec<i64> {
        let pinned = |chat: &crate::telegram::model::Chat| {
            let (order, pinned) = chat.lists.get(&self.folder)?;
            pinned.then_some((*order, chat.id))
        };
        let mut chats: Vec<(i64, i64)> = self.chats.iter().filter_map(pinned).collect();
        chats.sort_by_key(|place| std::cmp::Reverse(*place));
        chats.into_iter().map(|(_, id)| id).collect()
    }

    /// The folder at a place of the list; a place beyond it is the last one.
    fn key_show_folder(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(folder) = self.folders.get(at.min(self.folders.len().saturating_sub(1))) else {
            return;
        };
        self.show_folder(folder.id, window, cx);
    }

    /// CheckAndJumpToNearChatsFilter: the list of folders has two ends.
    fn key_step_folder(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // The archive belongs to the usual list.
        let now = if self.folder == ARCHIVE { model::ALL } else { self.folder };
        let at = self.folders.iter().position(|folder| folder.id == now);
        let Some(at) = at.and_then(|at| at.checked_add_signed(step)).filter(|at| *at < self.folders.len())
        else {
            return false;
        };
        self.key_show_folder(at, window, cx);
        true
    }

    /// The chat after the open one in the list, or before it.
    fn key_step_chat(&mut self, step: isize, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let chats = self.key_list_chats(window, cx);
        let Some(id) = beside(&chats, self.selected, step) else { return false };
        self.open(id, window, cx);
        true
    }

    fn key_edge_chat(&mut self, first: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let chats = self.key_list_chats(window, cx);
        let Some(id) = (if first { chats.first() } else { chats.last() }).copied() else { return false };
        if self.selected != Some(id) {
            self.open(id, window, cx);
        }
        true
    }

    /// Answers the message before the one that is being answered, or after it.
    fn step_reply(&mut self, up: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(chat) = self.selected.and_then(|id| self.chat(id)) else { return };
        let root = self.thread.as_ref().map(|thread| thread.root);
        let shown = || {
            chat.messages
                .iter()
                .filter(|m| m.service.is_none() && root.is_none_or(|root| m.thread == root))
        };
        let next = match (&self.reply_to, up) {
            (None, true) => shown().next_back(),
            (None, false) => return,
            (Some(now), true) => shown().rfind(|m| m.id < now.id),
            (Some(now), false) => shown().find(|m| m.id > now.id),
        };
        match next.cloned() {
            Some(message) => {
                let id = message.id;
                self.start_reply(message, window, cx);
                if self.reply_to.is_some() {
                    self.jump_to(id, cx);
                }
            }
            // Below the last one there is nothing to answer.
            None if !up => self.reply_to = None,
            None => {}
        }
        cx.notify();
    }

    /// What the open chat has put aside belongs there. Nothing is put aside
    /// while a message is edited or a suggested one is written anew.
    fn stash_place(&self) -> Option<(u32, i64, i64)> {
        let free = self.can_write() && self.editing.is_none() && self.suggest.before().is_none();
        let chat = self.selected.filter(|_| free)?;
        Some((self.number, chat, self.thread.as_ref().map_or(0, |thread| thread.root)))
    }

    /// Whether the button that brings it back is wanted: StashManager::updateButton
    pub fn has_stash(&self, cx: &App) -> bool {
        self.stash_place().is_some_and(|place| cx.global::<Keys>().stash.contains_key(&place))
    }

    /// Puts the message that is being written aside, or brings back what was
    /// put aside: StashManager::exchange.
    /// ponytail: the menu of its button, which deletes or sends it unseen, is
    /// not here: it can be brought back and then sent or cleared.
    pub fn key_stash_message(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(place) = self.stash_place() else { return false };
        let written = self.composer.read(cx).written();
        let kept = self.stash_take(place, cx);
        let now = self.stash_now(written, None, cx);
        if !now.is_empty() {
            self.composer.update(cx, |field, cx| field.take(cx));
            cx.global_mut::<Keys>().stash.entry(place).or_default().push(now);
        } else if kept.is_none() {
            return false;
        }
        if let Some(kept) = kept {
            self.stash_put(kept, window, cx);
        }
        cx.notify();
        true
    }

    /// The same for the box with files: StashManager::takeFromBox
    fn key_stash_files(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let busy = self.dialog.is_some() || self.editor_focus(cx).is_some();
        let Some(place) = self.stash_place().filter(|_| !busy) else { return false };
        let kept = self.stash_take(place, cx);
        let (files, caption) = (self.box_take(), self.caption.read(cx).written());
        let now = self.stash_now(caption, Some(files), cx);
        self.cancel_photos(window, cx);
        let empty = self.composer.read(cx).text().is_empty();
        let (back, older) = if empty { (kept, None) } else { (None, kept) };
        cx.global_mut::<Keys>().stash.entry(place).or_default().extend(older.into_iter().chain([now]));
        if let Some(back) = back {
            self.stash_put(back, window, cx);
        }
        true
    }

    /// The files of the box, which goes without them
    pub fn box_take(&mut self) -> Boxed {
        Boxed::take(&mut self.photos, (&mut self.as_files, &mut self.veil), &mut self.stars.price)
    }

    pub fn box_put(&mut self, files: Boxed) {
        files.put(&mut self.photos, (&mut self.as_files, &mut self.veil), &mut self.stars.price);
        // It could be sold there; what Telegram says of the chat comes later.
        self.stars.sells.extend(self.selected.filter(|_| self.stars.price > 0));
    }

    /// Takes all that the message has, so that nothing of it goes with the next
    /// one: HistoryWidget::takeComposeStash.
    fn stash_now(&mut self, text: Written, files: Option<Boxed>, cx: &mut Context<Self>) -> Stashed {
        let reply = self.reply_to.take();
        let quoted = reply.as_ref().and_then(|message| self.take_quoted(message.id));
        let (asked, away) = (take(&mut self.drafts.reply), self.passing_away_take());
        let offer = self.selected.and_then(|chat| self.suggest_take(chat, cx));
        Stashed { text, reply, asked, quoted, away, passed: self.passing_take(), offer, files }
    }

    fn stash_take(&self, place: (u32, i64, i64), cx: &mut App) -> Option<Stashed> {
        let stash = &mut cx.global_mut::<Keys>().stash;
        let last = stash.get_mut(&place)?.pop();
        stash.retain(|_, kept| !kept.is_empty());
        last
    }

    fn stash_put(&mut self, kept: Stashed, window: &mut Window, cx: &mut Context<Self>) {
        (self.reply_to, self.quoted, self.drafts.reply) = (kept.reply, kept.quoted, 0);
        if kept.asked != 0 {
            self.restore_reply(kept.asked, cx);
        }
        if let Some(key) = self.passing_key() {
            self.passing.away.extend(kept.away.map(|away| (key, away)));
            self.passing.waiting.extend(kept.passed.map(|passed| (key, passed)));
        }
        if let Some(chat) = self.selected {
            self.suggest.put(chat, kept.offer);
            self.save_draft_later(cx);
        }
        let field = match kept.files {
            None => self.composer.clone(),
            Some(files) => {
                self.box_put(files);
                self.caption.clone()
            }
        };
        field.update(cx, |field, cx| field.put(&kept.text, cx));
        window.focus(&field.focus_handle(cx), cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn an_offer_is_put_aside_with_its_text() {
        use crate::suggest::Price;
        let (tea, milk) = (Terms { price: Price::Stars(75), at: 0 }, Terms { price: Price::Stars(5), at: 0 });
        let mut suggest = crate::suggest::State::default();
        suggest.put(1, Some(tea));
        let aside = |offer| Stashed {
            text: Written::default(),
            reply: None,
            asked: 0,
            quoted: None,
            away: None,
            passed: None,
            offer,
            files: None,
        };
        let kept = aside(suggest.take(1));
        // It is not lost when there is nothing else, and the next message goes without it.
        assert!(!kept.is_empty() && aside(None).is_empty() && suggest.terms(1).is_none());
        // Nor does it take the place of another offer, or that one its place.
        suggest.put(1, Some(milk));
        assert!(kept.offer == Some(tea) && suggest.take(1) == Some(milk) && suggest.take(2).is_none());
    }

    #[test]
    fn a_price_is_put_aside_with_its_photos() {
        let photo = Attachment::plain("1.jpg".into());
        let (mut photos, mut price) = (vec![photo], 25);
        let (mut as_files, mut veil) = (false, true);
        let kept = Boxed::take(&mut photos, (&mut as_files, &mut veil), &mut price);
        // What goes meanwhile costs nothing.
        assert_eq!((photos.len(), as_files, veil, price), (0, false, false, 0));
        kept.put(&mut photos, (&mut as_files, &mut veil), &mut price);
        assert_eq!((photos.len(), as_files, veil, price), (1, false, true, 25));
    }

    #[test]
    fn the_list_of_chats_has_two_ends() {
        assert_eq!(beside(&[5, 6, 7], Some(5), 1), Some(6));
        assert_eq!(beside(&[5, 6, 7], Some(7), 1), None);
        assert_eq!(beside(&[5, 6, 7], Some(5), -1), None);
        assert_eq!(beside(&[5, 6, 7], Some(7), -1), Some(6));
        // Without an open chat the way down begins at the top.
        assert_eq!(beside(&[5, 6, 7], None, 1), Some(5));
        assert_eq!(beside(&[5, 6, 7], None, -1), None);
        assert_eq!(beside(&[5, 6, 7], Some(9), 1), None);
        assert_eq!(beside(&[], None, 1), None);
    }

    #[test]
    fn every_row_of_the_table_is_a_key_of_its_own() {
        let mut seen = HashSet::new();
        let mut fields = HashSet::new();
        for (keys, context, _) in table(&Shortcuts::default()) {
            // GPUI reads the row, and its key is one that Windows tells of.
            let row: &'static str = Box::leak(keys.clone().into_boxed_str());
            let keystroke = Keystroke::parse(row).expect(row);
            assert!(is_key(&keystroke.key), "{keys}: GPUI has no such key");
            // One way to write a key, and a sign is written as its key with
            // shift: `ctrl->` and `ctrl-shift-.` are one key.
            assert_eq!(spell(&keys).as_deref(), Some(keys.as_str()), "{keys}");
            assert!(!"~!@#$%^&*()_+{}|:\"<>?".contains(keystroke.key.as_str()), "{keys}: write the key and shift");
            assert!(seen.insert((context, keys.clone())), "{keys} is in the table twice");
            if context.is_some() {
                fields.insert(keys);
            }
        }
        // The user cannot take a key of the field for a command, neither in
        // the settings nor in the file.
        assert!(is_field_key("ctrl-v") && is_field_key("ctrl-z") && !is_field_key("ctrl-l"));
        let mut own = Shortcuts::default();
        own.read(&format!("ctrl-v = {}\nctrl-alt-v = {}", Command::Lock.name().unwrap(), Command::Lock.name().unwrap()));
        assert!(own.commands("ctrl-v").is_empty());
        assert_eq!(own.commands("ctrl-alt-v"), [Command::Lock]);
        // A key of the window takes the same key away from the field, unless
        // it is one that gives way.
        let usual = Shortcuts::default();
        let window = FIXED.iter().map(|(keys, command)| (keys.to_string(), vec![*command]));
        for (keys, commands) in window.chain(usual.now.iter().cloned()) {
            let gives_way =
                |command: &Command| matches!(command, Command::Plain(_) | Command::Viewer(_) | Command::Extend(..));
            let gives_way = commands.iter().all(gives_way);
            assert!(gives_way || !fields.contains(&keys), "{keys} is a key of the field");
        }
    }

    #[test]
    fn every_command_has_its_name_and_its_words() {
        let listed: Vec<Command> = groups().into_iter().flatten().collect();
        for command in listed.iter().copied().chain([Command::CloseOtherWindows]) {
            let name = command.name().expect("a command of the settings has a name");
            assert_eq!(Command::named(&name), Some(command), "{name}");
        }
        // That every command is done by something is the compiler's care:
        // `run_one` has no arm for «all the rest». Here are its words.
        assert!(listed.iter().all(|command| !command.label().is_empty()));
        let names: HashSet<String> = listed.iter().filter_map(|command| command.name()).collect();
        assert_eq!(names.len(), listed.len());
        for (keys, command) in defaults() {
            assert!(command.name().is_some(), "{keys}");
        }
        for (keys, command) in FIXED {
            assert!(command.name().is_none(), "{keys}: the settings would not show it");
        }
        // The same key opens a pinned chat or a folder.
        let usual = Shortcuts::default();
        assert_eq!(usual.commands("ctrl-1"), [Command::ChatPinned(1), Command::ShowAllChats]);
        assert_eq!(usual.commands("ctrl-8"), [Command::ChatPinned(8), Command::ShowFolderLast]);
        assert_eq!(usual.commands("ctrl-r"), [Command::ReadChat, Command::RecordVoice]);
        assert_eq!(usual.keys(Command::Close), ["ctrl-w", "ctrl-f4"]);
        assert_eq!(Command::named("folder3"), Some(Command::ShowFolder(3)));
        assert_eq!(Command::named("nothing"), None);
    }

    #[test]
    fn keys_are_written_one_way() {
        assert_eq!(spell(" Shift+Ctrl+W ").as_deref(), Some("ctrl-shift-w"));
        assert_eq!(spell("alt-ctrl-pgdown").as_deref(), Some("ctrl-alt-pagedown"));
        assert_eq!(spell("ctrl--").as_deref(), Some("ctrl--"));
        assert_eq!(spell("ctrl+-").as_deref(), Some("ctrl--"));
        assert_eq!(spell("-").as_deref(), Some("-"));
        assert_eq!(spell("f5").as_deref(), Some("f5"));
        // `pgdn` is no key that GPUI tells of, nor is `f25`.
        for bad in ["", "ctrl-", "meta-w", "ctrl-a b", "ctrl-pgdn", "f25", "f0", "ctrl-return2"] {
            assert_eq!(spell(bad), None, "{bad}");
        }
        assert_eq!(spell("ctrl-f24").as_deref(), Some("ctrl-f24"));
        assert_eq!(spell("ctrl-esc").as_deref(), Some("ctrl-escape"));
        assert_eq!(caps("ctrl-shift-down"), ["Ctrl", "Shift", "↓"]);
        assert_eq!(caps("ctrl--"), ["Ctrl", "-"]);
        assert_eq!(show("ctrl-alt-home"), "Ctrl+Alt+Home");
        assert_eq!(show("ctrl-pagedown"), "Ctrl+PgDown");
        assert_eq!(show("f4"), "F4");
    }

    #[test]
    fn a_pressed_key_is_written_by_its_place() {
        // This mapper leaves every key where the English layout has it.
        let mapper = gpui::DummyKeyboardMapper;
        let place = |keys: &'static str| place_by(&Keystroke::parse(keys).unwrap(), &mapper);
        assert_eq!(place("ctrl-shift-l").as_deref(), Some("ctrl-shift-l"));
        assert_eq!(place("shift-alt-ctrl-pagedown").as_deref(), Some("ctrl-alt-shift-pagedown"));
        assert_eq!(place("f5").as_deref(), Some("f5"));
        assert_eq!(place("ctrl-]").as_deref(), Some("ctrl-]"));
        assert_eq!(place("alt-shift-1").as_deref(), Some("alt-shift-1"));
        // A modifier on its own, the key of Windows, and a sign that no key
        // of the English layout writes
        assert_eq!(place("ctrl"), None);
        assert_eq!(place("win-l"), None);
        assert_eq!(place("ctrl-ъ"), None);
        // What is written down is a row that the table takes.
        for keys in ["ctrl-shift-l", "ctrl-]", "f5"] {
            assert_eq!(spell(&place(keys).unwrap()).as_deref(), Some(keys));
        }
    }

    /// The Russian layout as Windows has it (MapVirtualKeyExW, ToUnicodeEx): a
    /// place of the English one, and what is written there without and with
    /// shift. The letters keep their English names.
    const RUSSIAN: [(&str, &str, &str); 21] = [
        ("`", "ё", "Ё"), ("-", "-", "_"), ("=", "=", "+"), ("[", "х", "Х"), ("]", "ъ", "Ъ"), ("\\", "\\", "/"),
        (";", "ж", "Ж"), ("'", "э", "Э"), (",", "б", "Б"), (".", "ю", "Ю"), ("/", ".", ","),
        ("1", "1", "!"), ("2", "2", "\""), ("3", "3", "№"), ("4", "4", ";"), ("5", "5", "%"),
        ("6", "6", ":"), ("7", "7", "?"), ("8", "8", "*"), ("9", "9", "("), ("0", "0", ")"),
    ];

    /// The press that a row stands for in this layout, by the place of its key
    /// or by its sign: WindowsKeyboardMapper of GPUI
    fn russian(keys: &str, by_place: bool) -> Keystroke {
        let mut keys = Keystroke::parse(Box::leak(keys.to_string().into_boxed_str())).unwrap();
        let key = keys.key.as_str();
        let found = RUSSIAN.iter().find(|(place, plain, shifted)| match by_place {
            true => *place == key,
            false => *plain == key || *shifted == key,
        });
        if let Some((_, plain, shifted)) = found {
            let shift = keys.modifiers.shift || (!by_place && *shifted == key);
            keys.key = if shift { *shifted } else { *plain }.into();
            keys.modifiers.shift = false;
        }
        keys
    }

    #[test]
    fn in_the_russian_layout_the_keys_stay_in_their_places() {
        let mut seen = HashMap::new();
        for (keys, context, _) in table(&Shortcuts::default()) {
            let pressed = russian(&keys, true);
            let before = seen.insert((context, pressed), keys.clone());
            assert_eq!(before, None, "{keys} is the same key");
        }
        let now = |keys: &str| russian(keys, true).key;
        assert_eq!([now("ctrl-e"), now("ctrl-0"), now("ctrl-="), now("ctrl--")], ["e", "0", "=", "-"]);
        // The quote is where the English layout has the full stop, and where
        // the Russian one does. Nothing else is there.
        assert_eq!(russian("ctrl-shift-.", true).key, "Ю");
        let sign = russian("ctrl-shift-.", false);
        assert_eq!((sign.key.as_str(), &sign), (",", &russian("ctrl-shift-/", true)));
        assert!(seen.keys().all(|(_, pressed)| *pressed != sign));
    }

    #[test]
    fn a_key_writes_what_a_field_would_take() {
        let key = |keys: &'static str, text: Option<&str>| Keystroke {
            key_char: text.map(String::from),
            ..Keystroke::parse(keys).unwrap()
        };
        assert_eq!(typed(&key("a", Some("a"))), Some("a"));
        assert_eq!(typed(&key("shift-a", Some("A"))), Some("A"));
        assert_eq!(typed(&key("space", Some(" "))), Some(" "));
        // Enter and Tab write signs that no field wants, a key with Ctrl
        // writes nothing, and an arrow has no sign at all.
        assert_eq!(typed(&key("enter", Some("\r"))), None);
        assert_eq!(typed(&key("tab", Some("\t"))), None);
        assert_eq!(typed(&key("ctrl-a", Some("a"))), None);
        assert_eq!(typed(&key("alt-a", Some("a"))), None);
        assert_eq!(typed(&key("up", None)), None);
    }

    #[test]
    fn the_open_chat_and_the_folders_are_asked_first() {
        use Command::*;
        // The keys of one combination, as the table has them
        let usual = Shortcuts::default();
        assert_eq!(ordered(usual.commands("ctrl-r")), [RecordVoice, ReadChat]);
        assert_eq!(ordered(usual.commands("ctrl-1")), [ShowAllChats, ChatPinned(1)]);
        assert_eq!(ordered(usual.commands("ctrl-8")), [ShowFolderLast, ChatPinned(8)]);
        // Commands of one rank keep the order of the table.
        assert_eq!(ordered(&[Search, Lock, RecordRound, ShowFolder(2)]), [RecordRound, ShowFolder(2), Search, Lock]);
        assert!(ordered(&[]).is_empty());
        // Only what moves or writes is done again while a key is held.
        assert!(ChatNext.repeats() && Plain("up").repeats() && Switch(true).repeats());
        assert!(!Lock.repeats() && !ChatSelf.repeats() && !StashMessage.repeats());
    }

    #[test]
    fn the_keys_of_the_user_are_remembered() {
        let usual = Shortcuts::default();
        assert_eq!(usual.text(), "");
        assert!(usual.is_usual());
        let mut keys = usual.clone();
        // Other keys for a command: the old ones do nothing any more.
        keys.change(Some("ctrl-l"), Some("ctrl-shift-l"), Command::Lock);
        // Keys that did something else do only the new command.
        keys.change(None, Some("ctrl-r"), Command::Search);
        // A command loses one of its keys.
        keys.change(Some("ctrl-f4"), None, Command::Close);
        assert_eq!(keys.commands("ctrl-shift-l"), [Command::Lock]);
        assert!(keys.commands("ctrl-l").is_empty());
        assert_eq!(keys.commands("ctrl-r"), [Command::Search]);
        assert_eq!(keys.keys(Command::Search), ["ctrl-f", "ctrl-r"]);
        assert_eq!(keys.keys(Command::Close), ["ctrl-w"]);
        let text = keys.text();
        assert_eq!(
            text,
            "ctrl-r = search\nctrl-shift-l = lock_telegram\nctrl-f4 =\nctrl-l =\n",
        );
        let mut read = Shortcuts::default();
        read.read(&(HEADER.to_string() + &text));
        assert_eq!(read.text(), text);
        assert_eq!(read.commands("ctrl-r"), [Command::Search]);
        // The usual keys come back beside what the keys do now.
        read.restore(None, "ctrl-r", Command::ReadChat);
        assert_eq!(read.commands("ctrl-r"), [Command::Search, Command::ReadChat]);
        let mut again = Shortcuts::default();
        again.read(&read.text());
        assert_eq!(again, read);
        // What nobody understands changes nothing.
        let mut odd = Shortcuts::default();
        odd.read("ctrl-q = fly_away\nnonsense\nmeta-x = search\n= search\n# ctrl-w =\n");
        assert_eq!(odd, usual);
        odd.read("Ctrl+= = search next_chat");
        assert_eq!(odd.commands("ctrl-="), [Command::Search, Command::ChatNext]);
        // A key that writes or moves in a text field stays with the field,
        // with Shift as without it: the settings take no such key either.
        odd.read("a = search\nshift-a = search\n- = search\nspace = search\nshift-up = search\ndelete = search");
        for keys in ["a", "shift-a", "-", "space", "shift-up", "delete"] {
            assert!(odd.commands(keys).is_empty(), "{keys}");
        }
        odd.read("f5 = search\nshift-f6 = search\nalt-a = search\nmenu = search");
        for keys in ["f5", "shift-f6", "alt-a", "menu"] {
            assert_eq!(odd.commands(keys), [Command::Search], "{keys}");
        }
        assert_eq!(usual_text().lines().next(), Some(concat!("# version ", env!("CARGO_PKG_VERSION"))));
    }
}
