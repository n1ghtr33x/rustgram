//! What is remembered between launches: the place of the window and the width
//! of the chat list, which can be dragged or collapsed to the photos.

use crate::{
    kit::theme::{Theme, Themes},
    people::profile::{NARROW, WIDE},
    ui::{FOLDERS, Rustgram},
};
use gpui::{
    App, Bounds, Context, CursorStyle, Div, MouseButton, MouseDownEvent, MouseMoveEvent, Pixels, PlatformDisplay,
    Stateful, Window, WindowBounds, WindowId, WindowOptions, div, point, prelude::*, px, size,
};
use std::{
    cell::{Cell, RefCell}, collections::HashMap, fs, io, path::{Path, PathBuf}, rc::Rc, sync::atomic::Ordering,
    time::Duration,
};

/// A photo of 46 with 10 on both sides
pub const COLLAPSED: f32 = 66.;
/// columnMinimalWidthLeft, columnMaximalWidthLeft, columnMinimalWidthMain
const LEAST: f32 = 260.;
const MOST: f32 = 540.;
const MAIN: f32 = 380.;
/// windowMinWidth, windowMinHeight
pub const SMALLEST: (f32, f32) = (380., 480.);
/// Another file for checks, which is used by the made-up chats too
const FILE: &str = "RUSTGRAM_LAYOUT";

/// Writes a file in one go: if the program or the disk stops in the middle,
/// what was there before is still whole.
pub fn write_whole(path: &Path, bytes: impl AsRef<[u8]>) -> io::Result<()> {
    let fresh = path.with_extension("new");
    let mut file = fs::File::create(&fresh)?;
    io::Write::write_all(&mut file, bytes.as_ref())?;
    file.sync_all()?;
    drop(file);
    fs::rename(fresh, path)
}

/// The words of a file of ours, none if there is no such file. Another program
/// may hold it for a moment, and what is in it must not be taken for lost.
pub fn read_whole(path: &Path) -> io::Result<String> {
    let read = || match fs::read(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(String::new()),
        read => read.map(|bytes| String::from_utf8_lossy(&bytes).into_owned()),
    };
    for _ in 0..10 {
        match read() {
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
            text => return text,
        }
    }
    read()
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    /// Chosen by the user; otherwise it follows the window
    width: Option<f32>,
    pub collapsed: bool,
    /// The archive is one line above the chats
    pub archive_folded: bool,
    /// It is not in the list at all but in the main menu
    pub archive_in_menu: bool,
    /// chatFiltersHorizontal: the folders are tabs above the chats in a wide
    /// window too. And what their buttons show
    pub folders_on_top: bool,
    pub folders_look: crate::chats::folder_look::Look,
    /// The last spans that notifications were put off for, in seconds
    pub mute_periods: Vec<i32>,
    /// The windows beside the main one, whether they open again at the start,
    /// and whether the user was asked about that
    pub rooms: Vec<crate::app::rooms::Closed>,
    pub rooms_come: bool,
    pub rooms_asked: bool,
    dragging: bool,
    /// How wide the profile beside the chat is, if the user has chosen that,
    /// and whether its edge is dragged: thirdColumnWidth
    pub third: Option<f32>,
    pulling: bool,
    /// How much wider the window has become for it: thirdSectionExtendedBy
    grown: f32,
    /// Made-up chats must not change the settings.
    kept: bool,
    /// The layout of a window beside the main one, which alone writes the file
    second: bool,
    /// Left, top, width and height
    window: Option<[f32; 4]>,
    maximized: bool,
    /// The same of the small window with a film, in points of the screen
    pub pip: Option<[f32; 4]>,
    /// The same of the window of a call
    pub call: Option<[f32; 4]>,
    /// Whether the viewer has a window of its own, and where that stood
    pub viewer_apart: bool,
    pub viewer: Option<[f32; 4]>,
    /// No notifications
    pub quiet: bool,
    /// Notifications without a sound, and without the text
    pub no_sound: bool,
    pub no_preview: bool,
    /// And without who has written
    pub no_names: bool,
    /// The button of the taskbar does not flash.
    pub no_flash: bool,
    /// Only the account in front notifies.
    pub one_account: bool,
    /// «Do not disturb» of Windows holds for notifications here too.
    pub focus_assist: bool,
    /// The number of what is unread has chats without notifications as well,
    /// and messages instead of chats.
    pub count_muted: bool,
    pub count_messages: bool,
    /// The numbers of the folders are without them.
    pub folders_no_muted: bool,
    /// How loud notifications are, in percent: all of them, then those of
    /// private chats, groups and channels. Zero stands for the usual.
    pub loud: [u32; 4],
    pub place: crate::app::notify::Place,
    pub themes: Themes,
    /// The family that everything is written in, if not the usual one
    pub font: Option<String>,
    /// The code of the language of the interface, or nothing for Russian
    pub language: String,
    /// Windows says which proxy is used, and another one is used when one stops working,
    /// after so many seconds
    pub proxy_system: bool,
    pub proxy_switch: bool,
    pub proxy_wait: Option<u32>,
    /// The scale of the interface in percent, if it is not that of Windows
    pub scale: Option<u32>,
    /// Size of the text in messages
    pub text: Option<u32>,
    /// Enter starts a new line
    pub ctrl_enter: bool,
    /// Messages go without a sound: Core::Settings::sendSilentByDefault
    pub silent: bool,
    /// What hiding the last visit costs has been told: lastSeenWarningSeen
    pub seen_warned: bool,
    /// A double click reacts instead of answering
    pub quick: bool,
    /// A wide chat has the messages of the user at the right too
    pub no_wide: bool,
    /// No button of reactions at the corner of a message under the mouse
    pub no_corner: bool,
    /// Nor words that answer it: Core::Settings::cornerReply
    pub no_corner_reply: bool,
    /// What the middle button and a swipe do with a chat of the list
    pub quick_action: crate::chats::quick::Quick,
    /// No animations
    pub still: bool,
    /// The cross ends the program, and Windows starts it with an open window
    pub no_tray: bool,
    /// WorkMode and trayIconMonochrome: no icon near the clock, no button on
    /// the taskbar, and the icon as a plain plane. Without an icon the cross
    /// may still leave the button.
    pub no_tray_icon: bool,
    pub no_button: bool,
    pub plain_icon: bool,
    pub to_taskbar: bool,
    /// Windows draws the frame: nativeWindowFrame
    pub native_frame: bool,
    /// Where the program goes has been told: seenTrayTooltip
    pub tray_told: bool,
    pub start_open: bool,
    /// WindowTitleContent: what the title of the window does not name
    pub no_title_chat: bool,
    pub no_title_account: bool,
    pub no_title_count: bool,
    /// What is not downloaded before a click
    pub no_photos: bool,
    pub no_films: bool,
    pub no_voices: bool,
    /// What Windows calls the chosen devices; otherwise its own choice is used
    pub microphone: Option<String>,
    pub speaker: Option<String>,
    /// The devices of calls, and the key that is held to speak in them
    pub calls: crate::calls::Own,
    pub camera: Option<String>,
    /// What the list of the devices calls this one, if the user has named it
    pub device: Option<String>,
    /// Takes the echo of loudspeakers out of calls. It costs some of the own voice.
    pub echo_goes: bool,
    /// Leaves the noise of the room in calls
    pub noise_stays: bool,
    /// Whoever sees the screen also hears the computer.
    pub share_sound: bool,
    /// What is behind the messages by day and by night, if not what the theme has
    pub backdrop: [Option<crate::kit::backdrop::Paper>; 2],
    /// A picture there is repeated by day, and not repeated by night
    pub tile_day: bool,
    pub no_tile_night: bool,
    /// Emoji that were used last, the newest first
    pub recent: Vec<String>,
    /// The rows of the settings that a search has led to, the last one first
    pub recent_settings: Vec<String>,
    /// The accounts that tell nothing: Notifications::System::selectAccounts
    pub quiet_accounts: Vec<u32>,
    /// The brushes of the photo editor, as `Brushes::line` writes them down
    pub brushes: String,
    /// The language to translate messages into, if one was chosen, those that
    /// are not translated, if not only the own one, and no such button at all
    pub translate_to: String,
    pub translate_skip: Vec<String>,
    pub no_translate: bool,
    /// Whole chats are not offered to be translated.
    pub no_translate_chat: bool,
    /// Spelling is not checked at all, or not in these languages.
    pub no_spelling: bool,
    pub spell_skip: Vec<String>,
    /// The passcode as `lock.rs` writes it down
    pub lock: Option<String>,
    /// Minutes without a touch before it is asked for
    pub lock_after: Option<u32>,
    /// Whether Windows Hello may open what the passcode has locked
    pub hello: bool,
    /// The button that lets a recording be played only once was used before
    pub once_known: bool,
    /// Changes with every move of the window
    moves: u64,
}

thread_local! {
    /// Whether the folders have a column of their own in the window that is
    /// being drawn, or that `known` was asked about last
    static ASIDE: Cell<bool> = const { Cell::new(true) };
    /// The same for every window as it was drawn last, and whether it is a
    /// window for one chat, which has no list at all
    static KNOWN: RefCell<HashMap<WindowId, (bool, bool)>> = RefCell::default();
}

/// What is known about the columns of a window. From then on `folders_width`
/// is about this one.
fn known(window: &Window) -> (bool, bool) {
    let id = window.window_handle().window_id();
    let known = KNOWN.with_borrow(|known| known.get(&id).copied()).unwrap_or((ASIDE.get(), false));
    ASIDE.set(known.0);
    known
}

/// How a window `total` wide is divided: whether there is room for only one
/// column, and whether the folders, if there are any, have theirs beside it.
/// Otherwise they are tabs above the chats: enoughSpaceForFilters, where the
/// least width of a window is that of a chat.
fn divided(total: f32, folders: bool) -> (bool, bool) {
    let aside = folders && total >= FOLDERS + MAIN;
    (total - if aside { FOLDERS } else { 0. } < LEAST + MAIN, aside)
}

/// Whether there is room for only one column: the chats, a chat or a profile.
pub fn is_single(window: &Window) -> bool {
    let (aside, alone) = known(window);
    !alone && divided(window.viewport_size().width.as_f32(), aside).0
}

/// Whether the folders have a column of their own. Without it the list of the
/// chats has the button of the main menu.
pub fn folders_aside() -> bool {
    ASIDE.get()
}

/// How wide the column of the folders is
pub fn folders_width() -> f32 {
    if folders_aside() { FOLDERS } else { 0. }
}

impl Layout {
    /// The layout of a window beside the main one, which stands at `place`
    pub fn beside(&self, place: [f32; 4]) -> Self {
        let own = Self { second: true, window: Some(place), maximized: false, dragging: false, ..self.clone() };
        Self { pulling: false, grown: 0., ..own }
    }

    /// Takes the settings of another window. The place of this one and its
    /// columns stay as they are. Returns whether anything has changed.
    pub fn follow(&mut self, other: &Self) -> bool {
        let new = Self {
            width: self.width,
            collapsed: self.collapsed,
            dragging: self.dragging,
            third: self.third,
            pulling: self.pulling,
            grown: self.grown,
            second: self.second,
            window: self.window,
            maximized: self.maximized,
            moves: self.moves,
            rooms: self.rooms.clone(),
            ..other.clone()
        };
        let changed = new != *self;
        *self = new;
        changed
    }

    /// Where the window stands, as it is written down
    pub fn spot(&self) -> Option<[f32; 4]> {
        self.window
    }

    fn path() -> PathBuf {
        std::env::var_os(FILE)
            .map_or_else(|| crate::telegram::td::root().join("layout.txt"), PathBuf::from)
    }

    /// Where files that belong to the settings are kept. Made-up chats have their own.
    pub fn folder(&self) -> PathBuf {
        match Self::path().parent() {
            Some(folder) if self.kept => folder.into(),
            _ => crate::media::attach::outgoing(),
        }
    }

    pub fn for_demo() -> Self {
        if std::env::var_os(FILE).is_some() {
            return Self::load();
        }
        crate::kit::scale::start(None);
        let mut layout = Self::parse("");
        layout.themes.follow_system();
        layout.apply();
        layout
    }

    pub fn load() -> Self {
        let read = read_whole(&Self::path());
        let text = read.as_deref().unwrap_or_default();
        let mut layout = Self { kept: true, ..Self::parse(text) };
        if let Err(error) = &read {
            // Nobody knows whether there is a passcode, so nothing is shown,
            // and what could not be read is not written over.
            eprintln!("layout.txt: {error}");
            (layout.kept, layout.lock) = (false, Some(crate::app::lock::UNREAD.into()));
        }
        // Copies of wallpapers that the settings no longer name. A file that
        // could not be read names none, and then none is removed.
        // Every window reads the settings, and a wallpaper may be tried on by then.
        static TIDY: std::sync::Once = std::sync::Once::new();
        if !text.trim().is_empty() {
            TIDY.call_once(|| crate::kit::backdrop::tidy(&layout.folder(), &layout.backdrop));
        }
        // The words have to be known before the first of them.
        crate::kit::lang_pack::start(&layout.language, &layout.folder());
        crate::kit::scale::start(layout.scale);
        let folder = layout.folder();
        crate::kit::theme::own::start(&folder, &mut layout.themes);
        layout.themes.follow_system();
        layout.share_microphone();
        layout.apply();
        layout
    }

    /// ChatBackground::tile: whether a picture behind the messages is repeated
    pub fn backdrop_tiled(&self) -> bool {
        if self.themes.dark { !self.no_tile_night } else { self.tile_day }
    }

    /// Whether the messages have a wallpaper that the theme does not have itself
    pub fn has_backdrop(&self) -> bool {
        let night = self.themes.dark;
        self.backdrop[night as usize].is_some() || crate::kit::theme::own::tried_paper(night).is_some()
    }

    pub fn tile_backdrop(&mut self, night: bool, tiled: bool) {
        if night { self.no_tile_night = !tiled } else { self.tile_day = tiled }
    }

    /// How loud a kind of chats notifies, in percent
    pub fn volume(&self, kind: Option<crate::telegram::model::ChatKind>) -> u32 {
        let own = kind.map(|kind| self.loud[kind as usize + 1]);
        [own.unwrap_or(0), self.loud[0]].into_iter().find(|n| *n > 0).unwrap_or(100)
    }

    pub fn text_size(&self) -> u32 {
        self.text.unwrap_or(13)
    }

    /// Tells the parts that draw and listen what the user has chosen.
    pub fn apply(&self) {
        crate::messages::rich::set_size(self.text_size());
        crate::kit::theme::set(self.themes);
        crate::kit::theme::font::set(self.font.as_deref());
        crate::kit::input::CTRL_ENTER.store(self.ctrl_enter, Ordering::Relaxed);
        crate::kit::anim::STILL.store(self.still, Ordering::Relaxed);
        crate::media::power::apply(self.still);
        crate::app::notify::set_place(&self.place);
        crate::app::native::set_framed(self.native_frame);
        crate::messages::translate::apply(self);
        crate::kit::spelling::apply(self.no_spelling, &self.spell_skip, self.folder());
    }

    /// The settings that are only written down when they are on
    fn flags(&mut self) -> [(&'static str, &mut bool); 53] {
        let [day, night] = &mut self.themes.files;
        [
            ("use_system_proxy", &mut self.proxy_system),
            ("switch_proxies", &mut self.proxy_switch),
            ("theme_file_day", day),
            ("theme_file_night", night),
            ("spelling_off", &mut self.no_spelling),
            ("translate_button_off", &mut self.no_translate),
            ("translate_chats_off", &mut self.no_translate_chat),
            ("wallpaper_tile", &mut self.tile_day),
            ("wallpaper_night_tile_off", &mut self.no_tile_night),
            ("auto_night", &mut self.themes.auto),
            ("system_accent", &mut self.themes.system_accent),
            ("archive_folded", &mut self.archive_folded),
            ("archive_in_menu", &mut self.archive_in_menu),
            ("filters_on_top", &mut self.folders_on_top),
            ("notification_sound_off", &mut self.no_sound),
            ("notification_text_off", &mut self.no_preview),
            ("notification_name_off", &mut self.no_names),
            ("notification_flash_off", &mut self.no_flash),
            ("notification_one_account", &mut self.one_account),
            ("notification_focus_assist", &mut self.focus_assist),
            ("unread_with_muted", &mut self.count_muted),
            ("unread_messages", &mut self.count_messages),
            ("unread_folders_without_muted", &mut self.folders_no_muted),
            ("send_with_ctrl_enter", &mut self.ctrl_enter),
            ("send_silently", &mut self.silent),
            ("last_seen_warned", &mut self.seen_warned),
            ("double_click_reacts", &mut self.quick),
            ("adaptive_wide_off", &mut self.no_wide),
            ("corner_reaction_off", &mut self.no_corner),
            ("corner_reply_off", &mut self.no_corner_reply),
            ("animations_off", &mut self.still),
            ("echo_cancellation", &mut self.echo_goes),
            ("noise_suppression_off", &mut self.noise_stays),
            ("share_sound", &mut self.share_sound),
            ("close_to_tray_off", &mut self.no_tray),
            ("clock_icon_off", &mut self.no_tray_icon),
            ("taskbar_button_off", &mut self.no_button),
            ("clock_icon_plain", &mut self.plain_icon),
            ("close_to_taskbar", &mut self.to_taskbar),
            ("told_of_tray", &mut self.tray_told),
            ("native_frame", &mut self.native_frame),
            ("start_in_tray_off", &mut self.start_open),
            ("caption_chat_off", &mut self.no_title_chat),
            ("caption_account_off", &mut self.no_title_account),
            ("caption_unread_off", &mut self.no_title_count),
            ("load_photos_off", &mut self.no_photos),
            ("load_films_off", &mut self.no_films),
            ("load_voices_off", &mut self.no_voices),
            ("play_once_known", &mut self.once_known),
            ("windows_restore", &mut self.rooms_come),
            ("windows_restore_asked", &mut self.rooms_asked),
            ("viewer_apart", &mut self.viewer_apart),
            ("passcode_hello", &mut self.hello),
        ]
    }

    /// What the helper of a call has to know
    pub fn clean(&self) -> serde_json::Value {
        serde_json::json!({ "echo": self.echo_goes, "noise": !self.noise_stays })
    }

    /// Voice messages are recorded elsewhere, with the same microphone.
    pub fn share_microphone(&self) {
        *crate::media::record::CHOSEN.lock().unwrap() = self.microphone.clone();
    }

    fn parse(text: &str) -> Self {
        let mut layout = Self::default();
        // No file, or nothing in it: a new installation, which looks like Telegram Desktop.
        // A file that says nothing about themes is older than the choice of them.
        if text.trim().is_empty() {
            layout.themes = Themes::NEW;
        }
        let theme = |name: &str| Theme::ALL.into_iter().find(|theme| theme.name() == name);
        for (name, value) in text.lines().filter_map(|line| line.split_once('=')) {
            match (name.trim(), value.trim()) {
                ("chats_width", value) => {
                    let width = value.parse().ok().filter(|width: &f32| width.is_finite());
                    layout.width = width.map(|width| width.clamp(LEAST, MOST));
                }
                ("third_width", value) => {
                    let width = value.parse().ok().filter(|width: &f32| width.is_finite());
                    layout.third = width.map(|width| width.clamp(NARROW, WIDE));
                }
                ("chats_collapsed", value) => layout.collapsed = value == "true",
                ("notifications", value) => layout.quiet = value == "off",
                ("notification_volume", value) => {
                    let numbers = value.split_whitespace().map(|n| n.parse::<u32>().unwrap_or(0).min(100));
                    layout.loud.iter_mut().zip(numbers).for_each(|(to, from)| *to = from);
                }
                (name, value) if layout.place.read(name, value) || layout.calls.read(name, value) => {}
                ("language", code) if code != "ru" => layout.language = code.into(),
                ("microphone", id) if !id.is_empty() => layout.microphone = Some(id.into()),
                ("speaker", id) if !id.is_empty() => layout.speaker = Some(id.into()),
                ("device_name", name) if !name.is_empty() => layout.device = Some(name.into()),
                ("camera", id) if !id.is_empty() => layout.camera = Some(id.into()),
                ("font", family) if !family.is_empty() => layout.font = Some(family.into()),
                ("passcode", value) if !value.is_empty() => layout.lock = Some(value.into()),
                ("quick_dialog_action", name) => layout.quick_action = crate::chats::quick::Quick::parse(name),
                ("filters_look", name) => layout.folders_look = crate::chats::folder_look::Look::parse(name),
                ("passcode_after", value) => layout.lock_after = value.parse().ok(),
                // Before there was one for the day and one for the night
                ("chat_background", value) => {
                    layout.backdrop = [false, true].map(|night| crate::kit::backdrop::Paper::old(value, night));
                }
                ("wallpaper_day", value) => {
                    layout.backdrop[0] = crate::kit::backdrop::Paper::parse(value);
                }
                ("wallpaper_night", value) => {
                    layout.backdrop[1] = crate::kit::backdrop::Paper::parse(value);
                }
                ("recent_emoji", value) => {
                    layout.recent = value.split_whitespace().map(String::from).collect();
                }
                ("quiet_accounts", value) => {
                    layout.quiet_accounts = value.split_whitespace().filter_map(|number| number.parse().ok()).collect();
                }
                ("recent_settings", value) => {
                    layout.recent_settings = value.split_whitespace().map(String::from).collect();
                }
                ("brushes", value) => layout.brushes = value.into(),
                ("translate_to", value) => layout.translate_to = value.into(),
                ("spell_skip", value) => {
                    layout.spell_skip = value.split_whitespace().map(String::from).collect();
                }
                ("translate_skip", value) => {
                    layout.translate_skip = value.split_whitespace().map(String::from).collect();
                }
                ("separate_window", value) => layout.rooms.extend(crate::app::rooms::Closed::read(value)),
                ("mute_periods", value) => {
                    let periods = value.split_whitespace().filter_map(|n| n.parse().ok());
                    layout.mute_periods = periods.filter(|n| *n > 0).take(2).collect();
                }
                ("window", value) => {
                    let numbers = value.split_whitespace().map(|n| n.parse::<f32>().ok());
                    let numbers: Option<Vec<f32>> = numbers.collect();
                    layout.window = numbers
                        .and_then(|numbers| <[f32; 4]>::try_from(numbers).ok())
                        .filter(usable);
                }
                ("window_maximized", value) => layout.maximized = value == "true",
                (what @ ("pip" | "call_window" | "viewer_window"), value) => {
                    let numbers: Vec<f32> = value.split_whitespace().filter_map(|n| n.parse().ok()).collect();
                    let place = <[f32; 4]>::try_from(numbers).ok();
                    let place = place.filter(|at| at.iter().all(|n| n.is_finite()) && at[2] > 0. && at[3] > 0.);
                    match what {
                        "pip" => layout.pip = place,
                        "call_window" => layout.call = place,
                        _ => layout.viewer = place,
                    }
                }
                ("switch_proxies_after", value) => {
                    let known = |wait: &u32| crate::settings::proxy_ways::WAITS.contains(wait);
                    layout.proxy_wait = value.parse().ok().filter(known)
                }
                ("scale", value) => layout.scale = value.parse().ok().and_then(crate::kit::scale::known),
                ("text_size", value) => {
                    let size = value.parse().ok();
                    layout.text = size.filter(|size| crate::settings::window::SIZES.contains(size));
                }
                // The theme that is on, after those of the day and of the night
                ("theme", name) => {
                    if let Some(theme) = theme(name) {
                        layout.themes.choose(theme);
                    }
                }
                ("theme_day", name) => {
                    let day = theme(name).filter(|theme| !theme.is_dark());
                    layout.themes.day = day.unwrap_or(layout.themes.day);
                }
                ("theme_night", name) => {
                    let night = theme(name).filter(|theme| theme.is_dark());
                    layout.themes.night = night.unwrap_or(layout.themes.night);
                }
                // How the tinted night theme was written before there was `theme`
                ("night_theme", "true") => layout.themes.choose(Theme::Tinted),
                // The accent colour of a theme of Telegram Desktop, as six hex digits
                (name @ ("accent_classic" | "accent_day" | "accent_tinted" | "accent_night"), color) => {
                    layout.themes.read_accent(name, color)
                }
                (name, value) if crate::media::player_bar::read(name, value) => {}
                (name, value) if crate::media::options::read(name, value) => {}
                (name, value) if crate::media::save::read(name, value) => {}
                (name, value) if crate::stickers::options::read(name, value) => {}
                (name, value) => {
                    for (flag, on) in layout.flags() {
                        if flag == name {
                            *on = value == "true";
                        }
                    }
                }
            }
        }
        layout
    }

    fn text(&self) -> String {
        let wide = |name, width: Option<f32>| width.map(|width| format!("{name} = {width}\n")).unwrap_or_default();
        let width = wide("chats_width", self.width) + &wide("third_width", self.third);
        let window = self
            .window
            .map(|[x, y, w, h]| {
                format!("window = {x} {y} {w} {h}\nwindow_maximized = {}\n", self.maximized)
            })
            .unwrap_or_default();
        let place = |name, at: Option<[f32; 4]>| {
            at.map(|[x, y, w, h]| format!("{name} = {x} {y} {w} {h}\n")).unwrap_or_default()
        };
        let window = window + &place("pip", self.pip) + &place("call_window", self.call) + &place("viewer_window", self.viewer);
        let rooms: String = self.rooms.iter().map(|room| format!("separate_window = {}\n", room.text())).collect();
        let window = window + &rooms;
        let quiet = if self.quiet { "notifications = off\n" } else { "" };
        let loud = match self.loud {
            [0, 0, 0, 0] => String::new(),
            [all, chats, groups, channels] => format!("notification_volume = {all} {chats} {groups} {channels}\n"),
        };
        let quiet = quiet.to_string() + &loud + &self.place.text();
        let language = match self.language.as_str() {
            "" | "ru" => String::new(),
            code => format!("language = {code}\n"),
        };
        let device = |name, id: &Option<String>| {
            id.as_ref().map(|id| format!("{name} = {id}\n")).unwrap_or_default()
        };
        let devices = device("microphone", &self.microphone)
            + &device("speaker", &self.speaker)
            + &self.calls.text()
            + &device("camera", &self.camera)
            + &device("device_name", &self.device);
        let size = self.text.map(|size| format!("text_size = {size}\n")).unwrap_or_default();
        let size = self.scale.map(|scale| format!("scale = {scale}\n")).unwrap_or_default() + &size;
        let size = self.proxy_wait.map(|wait| format!("switch_proxies_after = {wait}\n")).unwrap_or_default() + &size;
        let Themes { day, night, .. } = self.themes;
        let (day, night, theme) = (day.name(), night.name(), self.themes.theme().name());
        let theme = format!("theme_day = {day}\ntheme_night = {night}\ntheme = {theme}\n");
        let theme = theme + &self.themes.accent_lines() + &device("font", &self.font);
        let action = match self.quick_action {
            crate::chats::quick::Quick::Off => String::new(),
            quick => format!("quick_dialog_action = {}\n", quick.name()),
        };
        let look = match self.folders_look {
            crate::chats::folder_look::Look::Usual => String::new(),
            look => format!("filters_look = {}\n", look.name()),
        };
        let mut copy = self.clone();
        let flags: String = copy
            .flags()
            .into_iter()
            .filter(|(_, on)| **on)
            .map(|(name, _)| format!("{name} = true\n"))
            .collect();
        let list = |name, words: &[String]| match words.is_empty() {
            true => String::new(),
            false => format!("{name} = {}\n", words.join(" ")),
        };
        let recent = list("recent_emoji", &self.recent) + &list("recent_settings", &self.recent_settings);
        let numbers: Vec<String> = self.quiet_accounts.iter().map(u32::to_string).collect();
        let recent = recent + &list("quiet_accounts", &numbers);
        let recent = recent + &list("translate_skip", &self.translate_skip) + &list("spell_skip", &self.spell_skip);
        let recent = match self.brushes.is_empty() {
            true => recent,
            false => format!("{recent}brushes = {}\n", self.brushes),
        };
        let recent = match self.translate_to.is_empty() {
            true => recent,
            false => format!("{recent}translate_to = {}\n", self.translate_to),
        };
        let mutes = match &self.mute_periods[..] {
            [] => String::new(),
            periods => format!("mute_periods = {}\n", periods.iter().map(i32::to_string).collect::<Vec<_>>().join(" ")),
        };
        let lock = self.lock.as_ref().map(|lock| format!("passcode = {lock}\n")).unwrap_or_default();
        let after = self.lock_after.map(|n| format!("passcode_after = {n}\n")).unwrap_or_default();
        let collapsed = self.collapsed;
        let back = |name, back: &Option<crate::kit::backdrop::Paper>| {
            back.as_ref().map(|back| format!("{name} = {}\n", back.text())).unwrap_or_default()
        };
        let player = crate::media::player_bar::lines() + &crate::media::options::lines() + &crate::media::save::lines();
        let player = player + &crate::stickers::options::lines();
        let [day, night] = &self.backdrop;
        let back = back("wallpaper_day", day) + &back("wallpaper_night", night);
        format!("{width}chats_collapsed = {collapsed}\n{window}{quiet}{language}{devices}{size}{theme}{back}{recent}{mutes}{action}{look}{lock}{after}{player}{flags}")
    }

    /// Whether the disk has what there is to keep. The example keeps nothing,
    /// and settings that could not be read are not written over.
    pub fn save(&self) -> bool {
        if !self.kept {
            return crate::app::outside::is_demo();
        }
        let done = if self.second { Ok(()) } else { write_whole(&Self::path(), self.text()) };
        done.inspect_err(|error| eprintln!("layout.txt: {error}")).is_ok()
    }

    /// Whether the disk has the passcode. A window beside the main one leaves
    /// the rest of the settings to that one, which writes them a little later
    /// and tells nobody if it could not.
    pub fn save_code(&self) -> bool {
        if !self.second || !self.kept {
            return self.save();
        }
        match read_whole(&Self::path()) {
            Ok(text) => self.with_code(&text).save(),
            Err(error) => {
                eprintln!("layout.txt: {error}");
                false
            }
        }
    }

    /// These settings with the passcode of this window
    fn with_code(&self, text: &str) -> Self {
        Self { kept: true, lock: self.lock.clone(), hello: self.hello, ..Self::parse(text) }
    }

    /// Puts a new window where the last one was.
    pub fn place(&self, options: &mut WindowOptions, cx: &App) {
        let displays = cx.displays();
        // The place is counted in the dots of our scale, GPUI wants those of Windows.
        let by: Vec<f32> = displays.iter().map(crate::kit::scale::against).collect();
        let areas = displays.iter().zip(&by).map(|(d, by)| numbers(&d.visible_bounds()).map(|n| n / by));
        let areas: Vec<[f32; 4]> = areas.collect();
        // The very first window is larger with a larger scale too.
        let usual = options.window_bounds.filter(|_| crate::kit::scale::percent().is_some()).map(|bounds| {
            let size = bounds.get_bounds().size;
            [f32::MIN, 0., size.width.as_f32(), size.height.as_f32()]
        });
        let Some((at, place)) = self.window.or(usual).and_then(|window| fit(window, &areas)) else {
            return;
        };
        let [x, y, w, h] = place.map(|n| n * by[at]);
        let bounds = Bounds::new(point(px(x), px(y)), size(px(w), px(h)));
        // A hidden window has to stay as it is.
        let maximized = self.maximized && !crate::app::hidden::on();
        options.display_id = displays.get(at).map(|display: &Rc<dyn PlatformDisplay>| display.id());
        options.window_bounds = Some(if maximized {
            WindowBounds::Maximized(bounds)
        } else {
            WindowBounds::Windowed(bounds)
        });
    }

    /// Width of the list when the window is `total` wide.
    fn left(&self, total: f32) -> f32 {
        if self.collapsed {
            return COLLAPSED;
        }
        let total = total - folders_width();
        // dialogsWidthRatio 5/14
        let width = self.width.unwrap_or(total * 5. / 14.);
        width.clamp(LEAST, MOST.min(total - MAIN).max(LEAST)).round()
    }

    /// The edge has been dragged so far that the list would be `width` wide.
    fn drag(&mut self, width: f32) {
        self.collapsed = width < (COLLAPSED + LEAST) / 2.;
        if !self.collapsed {
            self.width = Some(width.clamp(LEAST, MOST).round());
        }
    }
}

pub fn numbers(bounds: &Bounds<Pixels>) -> [f32; 4] {
    [bounds.origin.x, bounds.origin.y, bounds.size.width, bounds.size.height].map(|n| n.as_f32())
}

/// A minimized window reports a tiny size, which is not worth remembering.
fn usable(window: &[f32; 4]) -> bool {
    window.iter().all(|n| n.is_finite()) && window[2] >= SMALLEST.0 && window[3] >= SMALLEST.1
}

/// The monitor for a window and its place there. When its monitor is gone,
/// the window keeps its size and comes to the middle of the first one.
fn fit(window: [f32; 4], areas: &[[f32; 4]]) -> Option<(usize, [f32; 4])> {
    let [x, y, w, h] = window;
    // The middle of the title has to be within reach.
    let (cx, cy) = (x + w / 2., y + 10.);
    let inside = |a: &[f32; 4]| cx >= a[0] && cx < a[0] + a[2] && cy >= a[1] && cy < a[1] + a[3];
    let found = areas.iter().position(inside);
    let at = found.unwrap_or(0);
    let area = areas.get(at)?;
    // One that is wider than the monitor begins where the monitor does.
    let x = if w > area[2] { area[0] } else { x };
    let (w, h) = (w.min(area[2]).max(SMALLEST.0), h.min(area[3]).max(SMALLEST.1));
    // GPUI wants the middle on the monitor, so the bottom may not hang too low.
    let y = y.min(area[1] + area[3] - h / 2. - 1.);
    let middle = [area[0] + (area[2] - w) / 2., area[1] + (area[3] - h) / 2., w, h];
    Some((at, if found.is_some() { [x, y, w, h] } else { middle }))
}

impl Layout {
    pub fn is_dragging(&self) -> bool {
        self.dragging
    }
}

impl Rustgram {
    /// Remembers the window whenever it is moved or resized.
    pub fn on_moved(&mut self, window: &Window, cx: &mut Context<Self>) {
        if !self.note_window(window) {
            return;
        }
        // Dragging reports many places; only the last one is written.
        self.layout.moves += 1;
        let moves = self.layout.moves;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_millis(500)).await;
            let _ = this.update(cx, |this, _| {
                if this.layout.moves == moves {
                    this.layout.save();
                }
            });
        })
        .detach();
    }

    /// Whether the window has another place than before.
    pub fn note_window(&mut self, window: &Window) -> bool {
        // It has no real place before it is shown for the first time.
        if !crate::app::tray::is_visible(window) {
            return false;
        }
        // The window of the viewer has a place of its own.
        if self.windows.viewer.is_some() && self.viewer_is_here(window) {
            return false;
        }
        let (bounds, maximized) = match window.window_bounds() {
            WindowBounds::Windowed(bounds) => (bounds, false),
            WindowBounds::Maximized(bounds) => (bounds, true),
            // Photos and videos only borrow the whole screen.
            WindowBounds::Fullscreen(_) => return false,
        };
        let place = numbers(&crate::app::native::place(window).unwrap_or(bounds)).map(f32::round);
        if !usable(&place) || (self.layout.window, self.layout.maximized) == (Some(place), maximized)
        {
            return false;
        }
        (self.layout.window, self.layout.maximized) = (Some(place), maximized);
        true
    }

    /// Divides the window for the next frame.
    pub fn columns_step(&self, window: &Window) {
        // Only a window with all chats has folders.
        let folders = self.windows.kind.is_none_or(|kind| kind == crate::app::rooms::Kind::Account);
        let aside = folders && self.folders.len() > 1 && !self.layout.folders_on_top;
        let aside = divided(window.viewport_size().width.as_f32(), aside).1;
        let id = window.window_handle().window_id();
        KNOWN.with_borrow_mut(|known| known.insert(id, (aside, self.windows.is_alone())));
        ASIDE.set(aside);
    }

    /// Widths of the chat list and of everything to the right of it.
    pub fn columns(&self, window: &Window) -> (f32, f32) {
        self.columns_for(self.profile.is_some() || self.panel_wanted(), window)
    }

    /// The same with or without something beside the chat
    pub fn columns_for(&self, third: bool, window: &Window) -> (f32, f32) {
        let total = window.viewport_size().width.as_f32();
        let single = is_single(window);
        let body = total - folders_width();
        if single {
            return (body, body);
        }
        if self.windows.is_alone() {
            return (0., body);
        }
        let mut left = self.layout.left(total);
        // shrinkDialogsAndThirdColumns: the list makes room for a profile or the panel.
        if third && body >= LEAST + MAIN + NARROW {
            left = left.min(body - MAIN - NARROW);
        }
        (left, body - left)
    }

    pub fn toggle_chats(&mut self, cx: &mut Context<Self>) {
        self.layout.collapsed = !self.layout.collapsed;
        self.layout.save();
        self.hide_search(cx);
        cx.notify();
    }

    /// The collapsed list has no field, so it must not stay filtered.
    fn hide_search(&mut self, cx: &mut Context<Self>) {
        // Each step takes one thing back, as Esc does.
        while self.layout.collapsed && self.clear_search(cx) {}
    }

    pub fn move_edge(&mut self, event: &MouseMoveEvent, window: &Window, cx: &mut Context<Self>) {
        if !self.layout.dragging && !self.layout.pulling {
            return;
        }
        if event.pressed_button != Some(MouseButton::Left) {
            self.release_edge(cx);
            return;
        }
        known(window);
        let before = self.layout.clone();
        if self.layout.pulling {
            let width = (window.viewport_size().width - event.position.x).as_f32();
            self.layout.third = Some(width.clamp(NARROW, WIDE).round());
        } else {
            self.layout.drag(event.position.x.as_f32() - folders_width());
        }
        if self.layout != before {
            cx.notify();
        }
    }

    pub fn release_edge(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.layout.pulling) | std::mem::take(&mut self.layout.dragging) {
            self.layout.save();
            self.hide_search(cx);
            cx.notify();
        }
    }

    /// The edge of the profile beside the chat that can be dragged.
    pub fn edge_third(&self, side: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        let edge = div().id("third-edge").occlude().absolute().right(px(side - 4.)).top_0().bottom_0().w(px(8.));
        edge.cursor(CursorStyle::ResizeLeftRight).on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                cx.stop_propagation();
                this.layout.pulling = true;
            }),
        )
    }

    /// The button of the third column: TopBarWidget::toggleInfoSection
    pub fn press_third(&mut self, peer: i64, window: &Window, cx: &mut Context<Self>) {
        let there = self.profile.is_some();
        self.toggle_profile(peer, cx);
        match self.profile {
            Some(_) if !there => self.widen(window, cx),
            None => self.narrow(window, cx),
            _ => {}
        }
    }

    /// resizeForThirdSection: a window without room for three columns gets
    /// wider by the third one.
    fn widen(&mut self, window: &Window, cx: &Context<Self>) {
        let (left, main) = self.columns_for(false, window);
        if main >= crate::ui::BESIDE || is_single(window) || self.windows.is_alone() {
            return;
        }
        let wanted = self.layout.third.unwrap_or(NARROW);
        if let Some(by) = crate::app::native::widen(window, [wanted, NARROW], cx) {
            self.layout.third = Some(by.clamp(NARROW, WIDE));
            self.layout.grown = by;
            // The list does not take a part of the new room.
            if !self.layout.collapsed {
                self.layout.width = Some(left);
            }
        }
    }

    /// closeThirdSection: the window is as wide as it was.
    pub fn narrow(&mut self, window: &Window, cx: &Context<Self>) {
        let by = std::mem::take(&mut self.layout.grown);
        if by > 0. {
            crate::app::native::narrow(window, by, cx);
        }
    }

    /// The edge of the list that can be dragged.
    pub fn edge(&self, left: f32, cx: &mut Context<Self>) -> Stateful<Div> {
        div()
            .id("chats-edge")
            .occlude()
            .absolute()
            .left(px(folders_width() + left - 4.))
            .top_0()
            .bottom_0()
            .w(px(8.))
            .cursor(CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    if event.click_count == 2 {
                        this.layout.dragging = false;
                        this.toggle_chats(cx);
                    } else {
                        this.layout.dragging = true;
                    }
                }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_fits_the_window() {
        let mut layout = Layout::default();
        assert_eq!(layout.left(1072.), 357.);
        assert_eq!(layout.left(3000.), MOST);
        layout.drag(500.);
        assert_eq!(layout.left(3000.), 500.);
        // The chat keeps its least width.
        assert_eq!(layout.left(FOLDERS + 700.), 320.);
        assert_eq!(layout.left(FOLDERS + LEAST + MAIN), LEAST);
    }

    #[test]
    fn a_window_is_divided_by_its_width() {
        // One column or two, and whether the folders have one more
        for (total, with, without) in [
            (451., (true, false), (true, false)),
            (452., (true, true), (true, false)),
            (639., (true, true), (true, false)),
            (640., (true, true), (false, false)),
            (711., (true, true), (false, false)),
            (712., (false, true), (false, false)),
        ] {
            assert_eq!((divided(total, true), divided(total, false)), (with, without), "{total}");
        }
    }

    /// The settings go from window to window, their places and columns do not,
    /// and only the main window writes the file.
    #[test]
    fn a_second_window_has_its_own_place() {
        let main = Layout { width: Some(300.), quiet: true, window: Some([1., 2., 900., 600.]), kept: true, ..Layout::default() };
        let mut other = main.beside([50., 60., 600., 480.]);
        assert!(other.second && other.kept && !main.second);
        other.collapsed = true;
        assert!(!other.follow(&main));
        assert!(other.follow(&Layout { quiet: false, collapsed: false, width: None, ..main.clone() }));
        assert_eq!((other.quiet, other.collapsed, other.width), (false, true, Some(300.)));
        assert_eq!((other.spot(), other.second), (Some([50., 60., 600., 480.]), true));
        let mut back = main.clone();
        assert!(back.follow(&other));
        assert_eq!((back.spot(), back.second, back.collapsed), (main.spot(), false, false));
        // The passcode is written down by either of them, and nothing but that.
        other.lock = Some("salt:seal".into());
        let text = other.with_code(&main.text());
        assert_eq!(text, Layout { kept: true, lock: other.lock.clone(), ..Layout::parse(&main.text()) });
        assert_eq!((text.spot(), text.second), (main.spot(), false));
    }

    #[test]
    fn dragging_far_collapses() {
        let mut layout = Layout::default();
        layout.drag(400.);
        layout.drag(200.);
        assert_eq!((layout.collapsed, layout.left(2000.)), (false, LEAST));
        layout.drag(90.);
        assert_eq!(layout.left(2000.), COLLAPSED);
        layout.drag(-50.);
        assert!(layout.collapsed);
        layout.drag(300.);
        assert_eq!(layout.left(2000.), 300.);
    }

    #[test]
    fn the_window_is_always_reachable() {
        let screens = [[0., 0., 1920., 1040.], [-1280., 0., 1280., 1000.]];
        let window = [100., 50., 900., 700.];
        assert_eq!(fit(window, &screens), Some((0, window)));
        let left = [-1200., 50., 900., 700.];
        assert_eq!(fit(left, &screens), Some((1, left)));
        // That monitor has been unplugged.
        assert_eq!(fit(left, &screens[..1]), Some((0, [510., 170., 900., 700.])));
        assert_eq!(fit([0., 0., 5000., 3000.], &screens[..1]).unwrap().1[2..], [1920., 1040.]);
        assert_eq!(fit([-5000., 100., 11000., 600.], &screens[..1]).unwrap().1, [0., 100., 1920., 600.]);
        let low = fit([100., 1000., 900., 700.], &screens).unwrap().1;
        assert!(low[1] + low[3] / 2. < 1040.);
        assert_eq!(fit(window, &[]), None);
    }

    #[test]
    fn it_is_remembered() {
        let layout = Layout { width: Some(300.), third: Some(350.), collapsed: true, ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        let window = Some([-1200., 40., 900., 700.]);
        let layout = Layout { window, maximized: true, quiet: true, ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        let microphone = Some("{0.0.1.00000000}.{e2ab-9}".to_string());
        let device = Some("Ноутбук = мой".into());
        let layout = Layout { speaker: microphone.clone(), microphone, device, ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        let mut layout = Layout { speaker: Some("the rest".into()), ..Layout::default() };
        for (name, value) in [("call_devices", "own"), ("call_speaker", "{0}.{b 1}"), ("talk_key", "1 250 17 119")] {
            assert!(layout.calls.read(name, value));
        }
        assert_ne!(layout.calls, Default::default());
        assert_eq!(Layout::parse(&layout.text()), layout);
        let layout = Layout { text: Some(16), no_films: true, ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        let layout = Layout { language: "en".into(), ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        let place = crate::app::notify::Place {
            corner: crate::app::notify::Corner::TopLeft,
            count: 5,
            display: Some("e2ab-9".into()),
            system: true,
        };
        let layout = Layout { loud: [80, 0, 50, 0], place, ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        use crate::telegram::model::ChatKind;
        let volumes = [None, Some(ChatKind::Private), Some(ChatKind::Group)].map(|kind| layout.volume(kind));
        assert_eq!((volumes, Layout::default().volume(None)), ([80, 80, 50], 100));
        let layout = Layout { archive_folded: true, ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        assert!(Layout::parse("archive_folded = true").archive_folded);
        let recent_settings = vec!["proxies".to_string(), "privacy-Phone".to_string()];
        let translate_skip = vec!["ru".to_string(), "uk".into()];
        let spell_skip = vec!["en-GB".to_string()];
        let layout =
            Layout { recent_settings, translate_skip, spell_skip, translate_to: "de".into(), ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        for quick_action in crate::chats::quick::Quick::ALL {
            let layout = Layout { quick_action, ..Layout::default() };
            assert_eq!(Layout::parse(&layout.text()), layout);
        }
        assert_eq!(Layout::parse("quick_dialog_action = dance"), Layout::default());
        for folders_look in crate::chats::folder_look::Look::ALL {
            let layout = Layout { folders_look, ..Layout::default() };
            assert_eq!(Layout::parse(&layout.text()), layout);
        }
        let layout = Layout { scale: Some(150), proxy_wait: Some(30), proxy_switch: true, quiet_accounts: vec![2, 3], no_button: true, ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        assert_eq!(Layout::parse("scale = 7"), Layout::default());
        // Russian is the language until another one is named.
        assert_eq!(Layout::parse("language = ru"), Layout::default());
        let mut layout = Layout::default();
        layout.flags().into_iter().for_each(|(_, on)| *on = true);
        assert_eq!(Layout::parse(&layout.text()), layout);
        let night = crate::kit::backdrop::Paper::parse("colors:17212b,0e1621 angle:45");
        let layout = Layout { backdrop: [Some(crate::kit::backdrop::Paper::usual()), night], ..Layout::default() };
        assert_eq!(Layout::parse(&layout.text()), layout);
        // The one background of older versions was for the day and for the night.
        let old = Layout::parse("chat_background = background-17.jpg").backdrop;
        assert!(old[0].is_some() && old[0] == old[1]);
        let [day, night] = Layout::parse("chat_background = 2").backdrop;
        assert!(day.is_some() && night.is_some() && day != night);
        assert_eq!(Layout::parse("text_size = 900"), Layout::default());
        assert_eq!(Layout::parse("window = 1 2 3"), Layout::default());
        // Minimized
        assert_eq!(Layout::parse("window = -32000 -32000 160 28"), Layout::default());
        assert_eq!(Layout::parse("nothing"), Layout::default());
        assert_eq!(Layout::parse("chats_width = 9999\nchats_collapsed = no").width, Some(MOST));
        assert_eq!(Layout::parse("chats_width = NaN\nnonsense"), Layout::default());
    }

    #[test]
    fn a_file_is_written_whole_or_not_at_all() {
        let folder = std::env::temp_dir().join(format!("rustgram-whole-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let path = folder.join("accounts.txt");
        write_whole(&path, "a longer text").unwrap();
        write_whole(&path, "short").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "short");
        assert_eq!(fs::read_dir(&folder).unwrap().count(), 1);
        // Where nothing can be written the old one stays.
        fs::create_dir(folder.join("accounts.new")).unwrap();
        assert!(write_whole(&path, "lost").is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "short");
        fs::remove_dir_all(folder).unwrap();
    }

    /// A theme that is tried is seen, and nothing of it is written down.
    #[test]
    fn what_is_tried_is_not_written_down() {
        use crate::kit::{backdrop::{Paper, common}, theme::own::{self, Own, Trial}};
        for night in [false, true] {
            let old = Paper::parse("colors:17212b,0e1621 angle:45");
            let mut layout = Layout { backdrop: [old.clone(), old.clone()], ..Layout::default() };
            layout.themes.dark = night;
            let before = (layout.text(), common(&layout), layout.has_backdrop());
            let of = Rc::new(Own::of("a", "windowBg: #010203;").unwrap());
            let paper = Paper { tile: true, ..Paper::usual() };
            own::try_on(Trial { own: of.clone(), night, paper: Some(paper.clone()) });
            assert_eq!((layout.text(), common(&layout)), (before.0.clone(), Some(paper)));
            // The other time of day has nothing to do with it.
            let other = Layout { themes: Themes { dark: !night, ..layout.themes }, ..layout.clone() };
            assert_eq!(common(&other).map(|paper| paper.colors), old.map(|paper| paper.colors));
            assert!(own::take_off(Some(&Rc::new(Own::default()))).is_none() && own::is_tried(&of));
            assert!(own::take_off(Some(&of)).is_some() && !own::is_tried(&of));
            assert_eq!((layout.text(), common(&layout), layout.has_backdrop()), before);
        }
    }

    #[test]
    fn themes_are_remembered() {
        let themes = |text: &str| Layout::parse(text).themes;
        // A new installation, and one from before the themes
        assert_eq!(themes(""), Themes::NEW);
        assert_eq!(themes(" \n"), Themes::NEW);
        assert_eq!(themes("chats_collapsed = false"), Themes::default());
        assert_eq!((Themes::NEW.theme(), Themes::NEW.auto), (Theme::Classic, true));
        assert_eq!((Themes::default().theme(), Themes::default().auto), (Theme::Claude, false));
        for old in [Themes::NEW, Themes::default()] {
            for theme in Theme::ALL {
                let mut layout = Layout { themes: old, ..Layout::default() };
                layout.themes.choose(theme);
                assert_eq!(Layout::parse(&layout.text()), layout);
                assert_eq!(themes(&format!("theme = {}", theme.name())).theme(), theme);
            }
        }
        // One line chooses a theme and leaves the other time of day as it was.
        let day = Themes { day: Theme::Day, dark: false, ..Themes::default() };
        assert_eq!(themes("theme = day"), day);
        assert_eq!(themes("theme = day\nauto_night = true"), Themes { auto: true, ..day });
        // The old key is still read and never written.
        let tinted = Themes { night: Theme::Tinted, ..Themes::default() };
        assert_eq!(themes("night_theme = true"), tinted);
        assert_eq!(themes("night_theme = false\ntheme = nothing"), Themes::default());
        assert!(!Layout { themes: tinted, ..Layout::default() }.text().contains("night_theme"));
        // A theme of the day cannot be that of the night.
        assert_eq!(themes("theme_night = day\ntheme_day = claude"), Themes::default());
        assert_eq!(themes("theme_night = night\ntheme = classic").night, Theme::Night);
    }

    #[test]
    fn accents_are_remembered() {
        let themes = |text: &str| Layout::parse(text).themes;
        let accents = [Some(0xd46c99), None, Some(0x00a0ff), None];
        let layout = Layout { themes: Themes { accents, system_accent: true, ..Themes::NEW }, ..Layout::default() };
        let text = layout.text();
        assert!(text.contains("accent_classic = d46c99\naccent_tinted = 00a0ff\n") && text.contains("system_accent = true"));
        assert_eq!(Layout::parse(&text), layout);
        // A file from before the accents has none, and writes nothing about them.
        let old = "theme_day = day\ntheme_night = tinted\ntheme = tinted\nauto_night = true\n";
        assert_eq!((themes(old).accents, themes(old).system_accent), ([None; 4], false));
        assert!(!Layout::parse(old).text().contains("accent"));
        // Claude has the one accent, and a colour is six hex digits.
        let wrong = "accent_claude = d97757\naccent_day = blue\naccent_night = 1234567\nsystem_accent = yes";
        assert_eq!(themes(wrong), Themes::default());
        assert_eq!(themes("accent_night = 4E9C57").accents[3], Some(0x4e9c57));
    }

    #[test]
    fn the_font_is_remembered() {
        assert_eq!(Layout::parse("chats_collapsed = false\nfont = ").font, None);
        for family in ["Segoe UI", crate::kit::theme::font::SYSTEM, "A = B"] {
            let layout = Layout { font: Some(family.into()), ..Layout::default() };
            assert!(layout.text().contains(&format!("font = {family}\n")));
            assert_eq!(Layout::parse(&layout.text()), layout);
        }
        assert!(!Layout::default().text().contains("font"));
    }
}
