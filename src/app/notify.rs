//! Notifications in windows of our own, as in Telegram Desktop: up to three in
//! the corner of the screen. Telegram decides what is worth one, by the
//! settings of the account.

use crate::{
    app::accounts::Ask,
    app::rooms::Kind,
    app::system_notes::{self, Act, Words},
    kit::anim::{self, Run},
    kit::emoji, app::hidden,
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::lang::{t, tf, tn},
    telegram::model::{self, CardKind, ChatKind, Mark, MediaKind, ReactionKind},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use futures::{StreamExt as _, channel::mpsc};
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, Focusable, FontWeight,
    KeyDownEvent, PlatformDisplay, Render, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, linear_color_stop, linear_gradient, point, prelude::*, px, size,
};
use std::{
    cell::RefCell,
    collections::{HashMap, VecDeque},
    path::PathBuf,
    rc::Rc,
    sync::atomic::Ordering,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{NotificationType, OptionValue, ReactionNotificationSource},
    functions, types,
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::{ClientToScreen, GetMonitorInfoW, HMONITOR, MONITORINFO},
        Media::Multimedia::mciSendStringW,
        System::SystemInformation::GetTickCount,
        UI::{
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            Shell::{
                QUNS_BUSY, QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
                SHQueryUserNotificationState,
            },
            WindowsAndMessaging::{
                FLASHW_TRAY, FLASHWINFO, FlashWindowEx, GetClientRect, GetForegroundWindow, GetWindowRect,
                HWND_TOPMOST, SWP_NOACTIVATE, SetWindowPos,
            },
        },
    },
    core::HSTRING,
};

const WIDTH: f32 = 320.; // notifyWidth
const HEIGHT: f32 = 80.; // notifyMinHeight
const REPLY: f32 = 37.; // notifySendReply and notifyBorderWidth
const HIDE_ALL: f32 = 36.; // notifyHideAllHeight
const DELTA_X: f32 = 6.;
const DELTA_Y: f32 = 7.;
const PHOTO: f32 = 62.;
/// notifyWaitLongHide, notifySlowHide and notifyFastAnim, in ms
const WAIT: u64 = 3000;
const SLOW: u64 = 4000;
const FAST: u64 = 150;
/// notifyActionsDuration
const ACTIONS: u64 = 200;
/// How many can be shown at once: kMaxNotificationsCount
pub const MOST: usize = 5;
const QUEUE: usize = 50;
/// The account and the number that Telegram gave there
pub type Key = (u32, i32);
/// The window that hides all of them; accounts are counted from one.
pub const ALL: Key = (0, 0);

/// Where on the screen they come up: ScreenCorner
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Corner {
    TopLeft,
    TopRight,
    #[default]
    BottomRight,
    BottomLeft,
}

impl Corner {
    pub const ALL: [(Self, &str); 4] = [
        (Self::TopLeft, "top-left"),
        (Self::TopRight, "top-right"),
        (Self::BottomRight, "bottom-right"),
        (Self::BottomLeft, "bottom-left"),
    ];

    pub fn is_left(self) -> bool {
        matches!(self, Self::TopLeft | Self::BottomLeft)
    }

    pub fn is_top(self) -> bool {
        matches!(self, Self::TopLeft | Self::TopRight)
    }
}

/// Where notifications come up, and how many at once
#[derive(Clone, Debug, PartialEq)]
pub struct Place {
    pub corner: Corner,
    pub count: usize,
    /// What Windows calls the screen, if it is not the main one
    pub display: Option<String>,
    /// Windows shows them instead.
    pub system: bool,
}

impl Default for Place {
    fn default() -> Self {
        Self { corner: Corner::default(), count: 3, display: None, system: false }
    }
}

impl Place {
    /// Reads a line of the settings, if it is about this.
    pub fn read(&mut self, name: &str, value: &str) -> bool {
        match name {
            "notification_corner" => {
                let found = Corner::ALL.into_iter().find(|(_, name)| *name == value);
                self.corner = found.map_or(self.corner, |(corner, _)| corner);
            }
            "notification_count" => self.count = value.parse().unwrap_or(self.count).clamp(1, MOST),
            "notification_display" => self.display = Some(value.to_string()).filter(|id| !id.is_empty()),
            "notification_system" => self.system = value == "true",
            _ => return false,
        }
        true
    }

    /// The lines that differ from the usual
    pub fn text(&self) -> String {
        let usual = Self::default();
        let mut text = String::new();
        if self.corner != usual.corner {
            let (_, name) = Corner::ALL[self.corner as usize];
            text += &format!("notification_corner = {name}\n");
        }
        if self.count != usual.count {
            text += &format!("notification_count = {}\n", self.count);
        }
        if let Some(display) = &self.display {
            text += &format!("notification_display = {display}\n");
        }
        if self.system {
            text += "notification_system = true\n";
        }
        text
    }
}

thread_local! {
    static PLACE: RefCell<Place> = RefCell::default();
}

/// The windows of all accounts come up where the user has chosen.
pub fn set_place(place: &Place) {
    PLACE.with_borrow_mut(|now| now.clone_from(place));
}

fn corner() -> Corner {
    PLACE.with_borrow(|place| place.corner)
}

/// The screens: what Windows calls them, and how many pixels they have
pub fn screens(cx: &App) -> Vec<(String, (i32, i32))> {
    let screen = |display: std::rc::Rc<dyn PlatformDisplay>| {
        let mut info = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
        // SAFETY: the structure knows its size, and a stale handle is an error.
        let known = unsafe { GetMonitorInfoW(HMONITOR(u64::from(display.id()) as _), &mut info) };
        let area = info.rcMonitor;
        let size = (area.right - area.left, area.bottom - area.top);
        Some((display.uuid().ok()?.to_string(), known.as_bool().then_some(size)?))
    };
    cx.displays().into_iter().filter_map(screen).collect()
}

/// The screen for notifications: the main one if the chosen one is not there
fn screen(cx: &App) -> Option<Rc<dyn PlatformDisplay>> {
    let wanted = PLACE.with_borrow(|place| place.display.clone());
    let same = |display: &Rc<dyn PlatformDisplay>| {
        wanted.as_ref().is_some_and(|wanted| display.uuid().is_ok_and(|id| id.to_string() == *wanted))
    };
    cx.displays().into_iter().find(same).or_else(|| cx.primary_display())
}

#[derive(Clone)]
struct Note {
    chat: i64,
    /// The topic of a forum, or zero
    topic: i64,
    message: i64,
    kind: ChatKind,
    title: String,
    /// Who got it, when there are several accounts
    account: Option<String>,
    author: Option<String>,
    text: String,
    custom: Vec<Mark>,
    photo: Option<PathBuf>,
    /// It is not said what has been written, or nothing has, so it cannot be
    /// answered or marked as read here: hideMarkAsRead
    hides: bool,
    /// The user cannot write in the chat, has to wait or would pay
    mute: bool,
    /// The last notification of Telegram that is in this one
    newest: i32,
    pack: Option<Pack>,
}

/// Messages that come together and are one notification: System::showNext
#[derive(Clone, Copy, Debug, PartialEq)]
enum Pack {
    Album(i64),
    /// Who has passed them on, when, and how many there are
    Forwards { from: i64, date: i64, count: i64 },
}

impl Note {
    /// hideReplyButton: what is written in a channel would be a post of it.
    fn answers(&self) -> bool {
        !self.hides && !self.mute && self.kind != ChatKind::Channel
    }

    /// Says only that there is something: hideNameAndPhoto
    fn covered(self) -> Self {
        Self {
            kind: ChatKind::Private,
            title: "Rustgram".into(),
            account: None,
            author: None,
            text: t("lng_notification_preview").into(),
            custom: Vec::new(),
            photo: None,
            hides: true,
            ..self
        }
    }

    /// This one and a later message as one, if they belong together
    fn with(&self, new: &Self) -> Option<Self> {
        let both = match (self.pack?, new.pack?) {
            (Pack::Album(album), Pack::Album(other)) if album == other => Pack::Album(album),
            (Pack::Forwards { from, date, count }, Pack::Forwards { from: other, date: then, count: more })
                if from == other && (then - date).abs() < 2 =>
            {
                Pack::Forwards { from, date: then, count: count + more }
            }
            _ => return None,
        };
        let mut note = Self { message: new.message, newest: new.newest, pack: Some(both), ..self.clone() };
        match both {
            _ if (self.chat, self.topic) != (new.chat, new.topic) => return None,
            _ if self.hides => {}
            Pack::Forwards { count, .. } => (note.text, note.custom) = (tn("lng_forward_messages", count, &[]), Vec::new()),
            // The first words that somebody has written under the album
            Pack::Album(_) if self.text == t("lng_in_dlg_album") => {
                (note.text, note.custom) = (new.text.clone(), new.custom.clone())
            }
            Pack::Album(_) => {}
        }
        Some(note)
    }
}

/// SpoilerLoginCode: hides the first number of at least so many digits, which
/// may have dashes between them, for whoever looks over the shoulder.
fn without_code(text: &str, least: usize) -> String {
    let signs: Vec<char> = text.chars().collect();
    let word = |c: char| c.is_alphanumeric() || ['_', '-', '#'].contains(&c);
    let code = (0..signs.len()).filter(|at| *at == 0 || !word(signs[at - 1])).find_map(|from| {
        let run = signs[from..].iter().take(8).take_while(|c| c.is_ascii_digit() || **c == '-').count();
        let run = signs[from..from + run].iter().rposition(|c| *c != '-')? + 1;
        (signs[from] != '-' && run >= least).then_some(from..from + run)
    });
    let Some(code) = code else { return text.into() };
    signs.iter().enumerate().map(|(at, c)| if code.contains(&at) { model::COVER } else { *c }).collect()
}

/// Manager::ComposeReactionNotification: what somebody has reacted to
fn reacted_to(message: &model::Message, reaction: &str) -> String {
    let of = |key, more: &[(&str, &str)]| tf(key, &[&[("reaction", reaction)][..], more].concat());
    if let Some(poll) = &message.poll {
        return of(if poll.quiz.is_some() { "lng_reaction_quiz" } else { "lng_reaction_poll" }, &[("title", &poll.question)]);
    }
    if let Some(media) = &message.media {
        return match media.kind {
            MediaKind::Photo => of("lng_reaction_photo", &[]),
            MediaKind::Sticker => of("lng_reaction_sticker", &[("emoji", &media.label)]),
            MediaKind::Video => of("lng_reaction_video", &[]),
            MediaKind::Gif => of("lng_reaction_gif", &[]),
            MediaKind::Circle => of("lng_reaction_video_message", &[]),
        };
    }
    match message.card.as_ref().map(|card| &card.kind) {
        Some(CardKind::Voice { .. }) => of("lng_reaction_voice_message", &[]),
        Some(CardKind::Document { .. } | CardKind::Song { .. }) => of("lng_reaction_document", &[]),
        _ => of("lng_reaction_text", &[("text", &message.covered())]),
    }
}

/// What one of the windows shows.
struct Popup {
    id: Key,
    all: Toasts,
    /// Nothing in the window that hides all of them
    note: Option<Note>,
    main: WeakEntity<Rustgram>,
    hovered: bool,
    opacity: f32,
    reply: Option<Entity<TextInput>>,
    /// It is on its way out and does nothing any more.
    gone: bool,
}

/// How a window comes and goes: the opacity of internal::Widget
#[derive(Clone, Copy, PartialEq)]
enum Fade {
    /// From this opacity on
    Comes(f32),
    /// hideSlow: nobody has cared about it.
    Goes,
    /// hideFast: it was closed.
    Falls,
}

struct Shown {
    id: Key,
    chat: i64,
    topic: i64,
    view: Entity<Popup>,
    window: Option<AnyWindowHandle>,
    handle: Option<isize>,
    /// By the clock that Windows uses for the last input
    born: u32,
    /// When it began to wait, after the user has touched the computer
    since: Option<Instant>,
    fade: (Fade, Instant),
    /// Its lower edge on the way to where it belongs, and where that is now
    foot: Run,
    to: f32,
    at: f32,
    /// The top and the height that its window was given last
    placed: Option<(f32, f32)>,
}

/// The windows of all accounts, because they share the corner of the screen.
#[derive(Default)]
struct Stack {
    /// Oldest first
    shown: Vec<Shown>,
    hide_all: Option<Shown>,
    /// Those that were closed and have not faded away yet
    leaving: Vec<Shown>,
    queue: VecDeque<(Key, Note, WeakEntity<Rustgram>)>,
    /// Those that Windows shows
    given: Vec<(Key, Note)>,
    ticking: bool,
    /// Whether one is looked at or answered
    held: bool,
}

#[derive(Clone, Default)]
pub struct Toasts(Rc<RefCell<Stack>>);

/// What Windows knows a notification by
fn tag((account, id): Key) -> String {
    format!("{account}-{id}")
}

/// The number of the sample in the settings
const SAMPLE: i32 = -1;

pub struct Toaster {
    /// Older messages came while the program was closed
    launched: i64,
    pub all: Toasts,
    /// The messages with a notification about a reaction, when it came and its number
    /// or zero when the reaction has been seen
    reacted: HashMap<(i64, i64), (Instant, i32)>,
    /// The number that the last of them has. The first is the sample of the settings.
    reaction: i32,
    /// The window whose button on the taskbar flashes
    window: Option<isize>,
}

/// Where the windows go, the newest in the corner: tops for the given heights.
fn stack(bottom: f32, heights: &[f32]) -> Vec<f32> {
    let mut bottom = bottom;
    let mut tops: Vec<f32> = heights
        .iter()
        .rev()
        .map(|height| {
            let top = bottom - DELTA_Y - height;
            bottom = top;
            top
        })
        .collect();
    tops.reverse();
    tops
}

/// How visible a window is after the share `t` of its animation.
fn opacity(fade: Fade, t: f32) -> f32 {
    match fade {
        Fade::Comes(from) => from + (1. - from) * t,
        Fade::Goes => 1. - anim::ease_in_circ(t),
        Fade::Falls => 1. - t,
    }
}

/// The share of its animation that is over. Without animations a window waits
/// as long as it would fade, and is gone at once.
fn share((fade, start): (Fade, Instant)) -> f32 {
    match fade {
        Fade::Goes if still() => (start.elapsed() >= Duration::from_millis(SLOW)) as u8 as f32,
        Fade::Goes => anim::progress(start, SLOW),
        _ => anim::progress(start, FAST),
    }
}

fn still() -> bool {
    anim::STILL.load(Ordering::Relaxed)
}

/// Where the windows begin from the left, and the edge that they come from.
/// At the top everything is counted from there downwards, see `top`.
fn area(cx: &App) -> Option<(f32, f32)> {
    let corner = corner();
    // Windows knows no places beyond -32768, whatever the scale.
    let (left, top, right, bottom) = match hidden::on() {
        true => (-20000., -20000., -20000., -20000.),
        false => {
            let screen = screen(cx)?;
            let (area, by) = (screen.visible_bounds(), crate::kit::scale::against(&screen));
            let sides = [area.left(), area.top(), area.right(), area.bottom()];
            <(f32, f32, f32, f32)>::from(sides.map(|n| n.as_f32() / by))
        }
    };
    let x = if corner.is_left() { left + DELTA_X } else { right - DELTA_X - WIDTH };
    Some((x, if corner.is_top() { -top } else { bottom }))
}

/// The upper edge of a window `height` high that has its foot there. In the
/// upper corners the screen is turned upside down for all the counting.
fn top(corner: Corner, foot: f32, height: f32) -> f32 {
    if corner.is_top() { -foot } else { foot - height }
}

fn put(handle: isize, x: f32, y: f32, height: f32) {
    if hidden::on() {
        hidden::place(handle, WIDTH as i32, height as i32);
    }
    let hwnd = HWND(handle as *mut _);
    // SAFETY: a stale handle only makes the calls fail.
    unsafe {
        let scale = crate::kit::scale::of(handle);
        let [x, y, w, h] = [x, y, WIDTH, height].map(|n| (n * scale).round() as i32);
        // Windows adds an invisible frame to resize by; it goes around our size.
        let (mut outer, mut inner, mut corner) =
            (RECT::default(), RECT::default(), POINT::default());
        let known = GetWindowRect(hwnd, &mut outer).is_ok()
            && GetClientRect(hwnd, &mut inner).is_ok()
            && ClientToScreen(hwnd, &mut corner).as_bool();
        let (mut left, mut top, mut wide, mut tall) = (0, 0, 0, 0);
        if known {
            (left, top) = (corner.x - outer.left, corner.y - outer.top);
            wide = outer.right - outer.left - inner.right;
            tall = outer.bottom - outer.top - inner.bottom;
        }
        let _ = SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            x - left,
            y - top,
            w + wide,
            h + tall,
            SWP_NOACTIVATE,
        );
    }
}

/// Whether «Do not disturb» of Windows is on. Windows keeps this for itself: 0
/// is off, 1 lets a few programs through and 2 only alarms. The reference
/// asks IQuietHoursSettings, which is not documented either.
fn focus_assist() -> bool {
    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        fn NtQueryWnfStateData(
            name: *const u64,
            kind: *const std::ffi::c_void,
            scope: *const std::ffi::c_void,
            stamp: *mut u32,
            data: *mut u32,
            size: *mut u32,
        ) -> i32;
    }
    /// WNF_SHEL_QUIETHOURS_ACTIVE_PROFILE_CHANGED
    const PROFILE: u64 = 0x0D83_063E_A3BF_1C75;
    let (mut stamp, mut profile, mut size) = (0, 0, size_of::<u32>() as u32);
    let none = std::ptr::null();
    // SAFETY: the buffer is as large as it is said to be.
    let status = unsafe { NtQueryWnfStateData(&PROFILE, none, none, &mut stamp, &mut profile, &mut size) };
    status >= 0 && size == 4 && profile != 0
}

/// Games, films and presentations are not disturbed.
fn busy() -> bool {
    // SAFETY: no arguments.
    let state = unsafe { SHQueryUserNotificationState() };
    state.is_ok_and(|state| {
        [QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN].contains(&state)
    })
}

/// SkipSoundForCustom: nobody is there to hear it, or the screen is shown to others.
fn is_sound_off() -> bool {
    // SAFETY: no arguments.
    let state = unsafe { SHQueryUserNotificationState() };
    super::tray::screen_is_locked()
        || state.is_ok_and(|state| [QUNS_NOT_PRESENT, QUNS_PRESENTATION_MODE].contains(&state))
}

/// Whether the user has touched the mouse or keyboard since then.
fn touched(since: u32) -> bool {
    let mut info =
        LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
    // SAFETY: the structure knows its size.
    unsafe { !GetLastInputInfo(&mut info).as_bool() || info.dwTime.wrapping_sub(since) as i32 > 0 }
}

fn mci(command: &str) -> bool {
    // SAFETY: no answer is asked for.
    unsafe { mciSendStringW(&HSTRING::from(command), None, None) == 0 }
}

/// Plays a sound of the user, or the one of Telegram when there is none or it
/// fails, so many percent loud.
pub fn play(path: Option<std::path::PathBuf>, volume: u32) {
    let own = path.filter(|path| {
        mci(&format!("open \"{}\" type mpegvideo alias rustgram", path.display()))
    });
    let done = own.is_some_and(|_| {
        loud(volume);
        let done = mci("play rustgram wait");
        mci("close rustgram");
        done
    });
    if !done {
        sound(Some(volume));
    }
}

fn loud(volume: u32) {
    mci(&format!("setaudio rustgram volume to {}", volume.min(100) * 10));
}

/// Opens the sound of Telegram, and plays it to the end if asked to.
fn sound(play: Option<u32>) -> bool {
    let path = std::env::temp_dir().join("rustgram-incoming.mp3");
    let bytes = include_bytes!("../../assets/sounds/msg_incoming.mp3");
    if std::fs::metadata(&path).is_ok_and(|file| file.len() == bytes.len() as u64)
        || std::fs::write(&path, bytes).is_ok()
    {
        // Threads do not share the names of open sounds.
        if mci(&format!("open \"{}\" type mpegvideo alias rustgram", path.display())) {
            let done = play.is_none_or(|volume| {
                loud(volume);
                mci("play rustgram wait")
            });
            return mci("close rustgram") && done;
        }
    }
    false
}

impl Toasts {
    fn add(&self, id: Key, note: Note, main: WeakEntity<Rustgram>, cx: &mut App) {
        // Checks must not show anything on the screen.
        if PLACE.with_borrow(|place| place.system) && !hidden::on() {
            return self.give(id, note, main, cx);
        }
        if self.join(id.0, &note, cx) {
            return;
        }
        let mut stack = self.0.borrow_mut();
        stack.queue.push_back((id, note, main));
        if stack.queue.len() > QUEUE {
            stack.queue.pop_front();
        }
        drop(stack);
        self.fill(cx);
    }

    /// Lets Windows show it, together with what belongs to it.
    fn give(&self, id: Key, note: Note, main: WeakEntity<Rustgram>, cx: &mut App) {
        let mut stack = self.0.borrow_mut();
        let mut of_chat = stack.given.iter().filter(|(old, _)| old.0 == id.0);
        let joined = of_chat.find_map(|(old, before)| Some((*old, before.with(&note)?)));
        let silent = joined.is_some();
        let (id, note) = joined.unwrap_or((id, note));
        stack.given.retain(|(old, _)| *old != id);
        let (sender, mut acts) = mpsc::unbounded();
        let title = match &note.account {
            Some(account) => format!("{} ➜ {account}", note.title),
            None => note.title.clone(),
        };
        let words = Words {
            title: &title,
            author: note.author.as_deref(),
            text: &note.text,
            photo: note.photo.as_deref(),
            reads: !note.hides,
            answers: note.answers(),
        };
        system_notes::show(&words, tag(id), silent, sender);
        stack.given.push((id, note));
        let all = self.clone();
        // This ends with the notification, which has the other end.
        cx.spawn(async move |cx| {
            while let Some(act) = acts.next().await {
                cx.update(|cx| all.heard(id, act, &main, cx));
            }
        })
        .detach();
    }

    /// What the user has done with one of Windows
    fn heard(&self, id: Key, act: Act, main: &WeakEntity<Rustgram>, cx: &mut App) {
        let found = self.0.borrow().given.iter().find(|(given, _)| *given == id).cloned();
        let Some((_, note)) = found else { return };
        let may = !note.hides && !crate::app::lock::on();
        let _ = match act {
            Act::Read if may => main.update(cx, |main, cx| main.read_toast(id, &note, cx)),
            Act::Answer(text) if may => main.update(cx, |main, cx| main.answer_toast(id, note, text, cx)),
            Act::Close => Ok(()),
            _ => main.update(cx, |_, cx| cx.emit(Ask::Open { chat: note.chat, message: note.message })),
        };
        self.close(id, cx);
    }

    /// Puts a message to those that it came with, if they are here.
    fn join(&self, account: u32, note: &Note, cx: &mut App) -> bool {
        let found = {
            let stack = &mut *self.0.borrow_mut();
            for (_, old, _) in stack.queue.iter_mut().filter(|(id, ..)| id.0 == account) {
                if let Some(both) = old.with(note) {
                    *old = both;
                    return true;
                }
            }
            stack.shown.iter().filter(|shown| shown.id.0 == account).find_map(|shown| {
                let both = shown.view.read(cx).note.as_ref()?.with(note)?;
                Some((shown.view.clone(), both))
            })
        };
        let Some((view, both)) = found else { return false };
        view.update(cx, |view, cx| {
            view.note = Some(both);
            cx.notify();
        });
        true
    }

    /// Shows what waits in the queue while there is room.
    fn fill(&self, cx: &mut App) {
        loop {
            let next = {
                let mut stack = self.0.borrow_mut();
                if stack.shown.len() < PLACE.with_borrow(|place| place.count) { stack.queue.pop_front() } else { None }
            };
            let Some((id, note, main)) = next else { break };
            let shown = self.open(id, Some(note), main, cx);
            self.0.borrow_mut().shown.push(shown);
        }
        // moveWidgets
        let (several, button) = {
            let stack = self.0.borrow();
            (!stack.queue.is_empty() || stack.shown.len() > 1, stack.hide_all.is_some())
        };
        if several && !button {
            let all = self.open(ALL, None, WeakEntity::new_invalid(), cx);
            self.0.borrow_mut().hide_all = Some(all);
        } else if !several && button {
            let all = self.0.borrow_mut().hide_all.take();
            self.leave(all, cx);
        } else if let Some(all) = self.0.borrow_mut().hide_all.as_mut().filter(|all| all.fade.0 == Fade::Goes) {
            all.fade = (Fade::Comes(all.view.read(cx).opacity), Instant::now());
        }
        self.arrange(false, cx);
    }

    fn open(&self, id: Key, note: Option<Note>, main: WeakEntity<Rustgram>, cx: &mut App) -> Shown {
        let (chat, topic) = note.as_ref().map_or((0, 0), |note| (note.chat, note.topic));
        let height = if note.is_some() { HEIGHT } else { HIDE_ALL };
        // Moving emoji are played by the main window.
        let moves = note.as_ref().is_some_and(|note| !note.custom.is_empty());
        let source = main.upgrade().filter(|_| moves);
        let all = self.clone();
        let view = cx.new(|cx| {
            if let Some(source) = source {
                cx.observe(&source, |_, _, cx| cx.notify()).detach();
            }
            Popup { id, all, note, main, hovered: false, opacity: 0., reply: None, gone: false }
        });
        let (left, bottom) = area(cx).unwrap_or((0., HEIGHT));
        // A new one comes from the edge of the screen, the button from the oldest.
        let oldest = self.0.borrow().shown.first().map(|shown| shown.at);
        let foot = oldest.filter(|_| id == ALL).unwrap_or(bottom);
        let origin = point(px(left), px(top(corner(), foot, height)));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                origin,
                size(px(WIDTH), px(height)),
            ))),
            titlebar: None,
            focus: false,
            show: !hidden::on(),
            kind: WindowKind::PopUp,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            display_id: screen(cx).map(|display| display.id()),
            window_background: WindowBackgroundAppearance::Transparent,
            ..Default::default()
        };
        let root = view.clone();
        let opening = cx.open_window(options, move |_, _| root);
        let toasts = self.clone();
        cx.spawn(async move |cx| {
            let window = match opening.await {
                Ok(window) => window,
                Err(error) => {
                    eprintln!("notification: {error:#}");
                    cx.update(|cx| toasts.close(id, cx));
                    return;
                }
            };
            let handle = window.update(cx, |_, window, _| hidden::handle(window)).ok().flatten();
            let known = cx.update(|cx| {
                {
                    let mut stack = toasts.0.borrow_mut();
                    let stack = &mut *stack;
                    let mut all = stack.shown.iter_mut().chain(&mut stack.hide_all);
                    let Some(shown) = all.find(|shown| shown.id == id) else { return false };
                    (shown.window, shown.handle) = (Some(window.into()), handle);
                    shown.fade.1 = Instant::now();
                }
                toasts.tick(cx);
                true
            });
            if !known {
                // It was closed before it could open.
                let _ = window.update(cx, |_, window, _| window.remove_window());
            }
        })
        .detach();
        // SAFETY: no arguments.
        let born = unsafe { GetTickCount() };
        let now = Instant::now();
        Shown {
            id,
            chat,
            topic,
            view,
            window: None,
            handle: None,
            born,
            since: None,
            fade: (Fade::Comes(0.), now),
            foot: Run::at(foot),
            to: foot,
            at: foot,
            placed: None,
        }
    }

    /// Tells the windows where they belong. They go there, or stand there at
    /// once when only the height of one of them is another.
    fn arrange(&self, at_once: bool, cx: &mut App) {
        let Some((_, bottom)) = area(cx) else { return };
        {
            let stack = &mut *self.0.borrow_mut();
            let all: Vec<&mut Shown> = stack.hide_all.iter_mut().chain(&mut stack.shown).collect();
            let heights: Vec<f32> = all.iter().map(|shown| shown.view.read(cx).height()).collect();
            let tops = self::stack(bottom, &heights);
            for (shown, (top, height)) in all.into_iter().zip(tops.into_iter().zip(heights)) {
                shown.to = top + height;
                if at_once || still() {
                    shown.foot = Run::at(shown.to);
                }
            }
        }
        self.tick(cx);
    }

    /// Goes on while there is a window: often while one comes, leaves or moves.
    fn tick(&self, cx: &mut App) {
        if std::mem::replace(&mut self.0.borrow_mut().ticking, true) {
            return;
        }
        let toasts = self.clone();
        cx.spawn(async move |cx| {
            loop {
                let (moves, places) = cx.update(|cx| {
                    let moves = toasts.age(cx);
                    (moves, toasts.places(cx))
                });
                // Windows answers at once, when GPUI must not be busy.
                for (handle, x, top, height) in places {
                    put(handle, x, top, height);
                }
                {
                    let stack = &mut *toasts.0.borrow_mut();
                    stack.ticking =
                        !(stack.shown.is_empty() && stack.leaving.is_empty() && stack.hide_all.is_none());
                    if !stack.ticking {
                        break;
                    }
                }
                let pause = Duration::from_millis(if moves { 12 } else { 40 });
                cx.background_executor().timer(pause).await;
            }
        })
        .detach();
    }

    /// The windows that have moved since they were asked last.
    fn places(&self, cx: &App) -> Vec<(isize, f32, f32, f32)> {
        let Some((left, _)) = area(cx) else { return Vec::new() };
        let corner = corner();
        let stack = &mut *self.0.borrow_mut();
        let all = stack.hide_all.iter_mut().chain(&mut stack.shown);
        all.filter_map(|shown| {
            let handle = shown.handle?;
            let height = shown.view.read(cx).height();
            let place = (top(corner, shown.at.round(), height), height);
            (shown.placed.replace(place) != Some(place))
                .then_some((handle, left, place.0, place.1))
        })
        .collect()
    }

    /// Lets the windows wait, fade and move. Returns whether something is in a hurry.
    fn age(&self, cx: &mut App) -> bool {
        let (now, mut hurry) = (Instant::now(), false);
        let (mut fading, mut over) = (Vec::new(), Vec::new());
        let gone = {
            let stack = &mut *self.0.borrow_mut();
            // While one is looked at or answered, none of them goes away.
            let held = stack.shown.iter().chain(&stack.hide_all).any(|shown| {
                let view = shown.view.read(cx);
                view.hovered || view.reply.is_some()
            });
            // startAllHiding: afterwards they do not wait again.
            let let_go = std::mem::replace(&mut stack.held, held) && !held;
            let queued = stack.queue.len() > 1;
            for shown in stack.shown.iter_mut().chain(&mut stack.hide_all) {
                let goes = shown.fade.0 == Fade::Goes;
                let button = shown.id == ALL;
                // Nobody touches a hidden check.
                if shown.since.is_none() && (hidden::on() || touched(shown.born)) {
                    shown.since = Some(now);
                }
                let waited = shown.since.is_some_and(|since| since.elapsed().as_millis() as u64 >= WAIT);
                if held {
                    shown.since = None;
                    if goes {
                        // hideStop
                        shown.fade = (Fade::Comes(shown.view.read(cx).opacity), now);
                    }
                } else if !goes && if button { let_go && !queued } else { let_go || waited } {
                    shown.fade = (Fade::Goes, now);
                }
                if shown.handle.is_some() {
                    let (at, moves) = shown.foot.step(shown.to, FAST, now);
                    shown.at = at;
                    hurry |= moves;
                }
            }
            let all = stack.shown.iter().chain(&stack.hide_all).chain(&stack.leaving);
            for shown in all.filter(|shown| shown.handle.is_some()) {
                let t = share(shown.fade);
                let visible = opacity(shown.fade.0, t);
                if visible != shown.view.read(cx).opacity {
                    fading.push((shown.view.clone(), visible));
                }
                hurry |= t < 1. && shown.fade.0 != Fade::Goes;
            }
            let before = stack.shown.len();
            let mut stays = |shown: &Shown| {
                let ends = !matches!(shown.fade.0, Fade::Comes(_)) && share(shown.fade) >= 1.;
                if ends {
                    over.push(shown.window);
                }
                !ends
            };
            stack.shown.retain(&mut stays);
            stack.leaving.retain(&mut stays);
            stack.hide_all = stack.hide_all.take().filter(&mut stays);
            stack.shown.len() < before
        };
        for (view, visible) in fading {
            view.update(cx, |view, cx| {
                view.opacity = visible;
                cx.notify();
            });
        }
        for window in over {
            remove(window, cx);
        }
        if gone {
            self.fill(cx);
        }
        hurry || gone
    }

    /// Lets a window fade away where it stands.
    fn leave(&self, shown: impl IntoIterator<Item = Shown>, cx: &mut App) {
        for mut shown in shown {
            if still() || shown.window.is_none() {
                remove(shown.window, cx);
                continue;
            }
            shown.fade = (Fade::Falls, Instant::now());
            shown.view.update(cx, |view, cx| {
                view.gone = true;
                cx.notify();
            });
            self.0.borrow_mut().leaving.push(shown);
        }
        self.tick(cx);
    }

    /// Takes everything away at once: behind the passcode nothing may fade.
    pub fn clear(&self, cx: &mut App) {
        let stack = &mut *self.0.borrow_mut();
        stack.queue.clear();
        stack.given.drain(..).for_each(|(id, _)| system_notes::hide(tag(id)));
        for shown in stack.shown.drain(..).chain(stack.leaving.drain(..)).chain(stack.hide_all.take()) {
            remove(shown.window, cx);
        }
    }

    pub fn close(&self, id: Key, cx: &mut App) {
        if id == ALL {
            let all: Vec<Shown> = {
                let stack = &mut *self.0.borrow_mut();
                stack.queue.clear();
                stack.given.drain(..).for_each(|(id, _)| system_notes::hide(tag(id)));
                stack.shown.drain(..).chain(stack.hide_all.take()).collect()
            };
            self.leave(all, cx);
            return;
        }
        let found = {
            let mut stack = self.0.borrow_mut();
            if let Some(at) = stack.given.iter().position(|(given, _)| *given == id) {
                stack.given.remove(at);
                system_notes::hide(tag(id));
            }
            let at = stack.shown.iter().position(|shown| shown.id == id);
            at.map(|at| stack.shown.remove(at))
        };
        if found.is_some() {
            self.leave(found, cx);
            self.fill(cx);
        }
    }

    /// Closes those of an account that `over` is true for.
    fn drop_if(&self, account: u32, over: impl Fn(i32, i64, i64) -> bool, cx: &mut App) {
        let old: Vec<Key> = {
            let mut stack = self.0.borrow_mut();
            stack.queue.retain(|((owner, _), note, _)| {
                *owner != account || !over(note.newest, note.chat, note.topic)
            });
            let mine = stack.shown.iter().filter(|shown| shown.id.0 == account);
            let newest = |shown: &Shown| shown.view.read(cx).note.as_ref().map_or(shown.id.1, |note| note.newest);
            let given = stack.given.iter().filter(|((owner, _), _)| *owner == account);
            let given = given.filter(|(_, note)| over(note.newest, note.chat, note.topic)).map(|(id, _)| *id);
            mine.filter(|s| over(newest(s), s.chat, s.topic)).map(|shown| shown.id).chain(given).collect()
        };
        for id in old {
            self.close(id, cx);
        }
    }

    /// Read here or on another device, or deleted
    fn gone(&self, account: u32, chat: i64, ids: &[i32], cx: &mut App) {
        self.drop_if(account, |id, from, _| from == chat && ids.contains(&id), cx);
    }

    fn seen(&self, account: u32, sees: impl Fn(i64, i64) -> bool, cx: &mut App) {
        self.drop_if(account, |_, chat, topic| sees(chat, topic), cx);
    }

    /// The account is not here any more.
    pub fn forget(&self, account: u32, cx: &mut App) {
        self.drop_if(account, |_, _, _| true, cx);
    }
}

impl Toaster {
    pub fn new(window: &mut Window, cx: &mut Context<Rustgram>) -> Self {
        cx.observe_window_activation(window, |this, window, cx| {
            this.set_active(this.shown && window.is_window_active(), cx);
        })
        .detach();
        Self {
            launched: model::now(),
            all: Toasts::default(),
            reacted: HashMap::new(),
            reaction: SAMPLE,
            window: hidden::handle(window),
        }
    }

    /// Lets the button of the taskbar flash while another window is in front,
    /// as often as Qt does it. Checks have no button there.
    fn flash(&self) {
        let Some(handle) = self.window.filter(|_| !hidden::on()) else { return };
        let hwnd = HWND(handle as *mut _);
        let info = FLASHWINFO {
            cbSize: size_of::<FLASHWINFO>() as u32,
            hwnd,
            dwFlags: FLASHW_TRAY,
            uCount: 10,
            dwTimeout: 0,
        };
        // SAFETY: the structure knows its size, and a stale handle does nothing.
        unsafe {
            if GetForegroundWindow() != hwnd {
                let _ = FlashWindowEx(&info);
            }
        }
    }
}

impl Rustgram {
    /// Asks Telegram to say what should be notified about.
    pub fn want_notifications(&self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        for (name, value) in
            [("notification_group_size_max", 10), ("notification_group_count_max", 25)]
        {
            let value = OptionValue::Integer(types::OptionValueInteger { value });
            self.request(cx, functions::set_option(name.into(), Some(value), client));
        }
    }

    pub fn on_notifications(
        &mut self,
        update: types::UpdateNotificationGroup,
        cx: &mut Context<Self>,
    ) {
        let chat = update.chat_id;
        // Read here or on another device, or deleted
        self.toaster.all.gone(self.number, chat, &update.removed_notification_ids, cx);
        if self.toasts_off() {
            return;
        }
        let mut loud = false;
        for added in update.added_notifications {
            let NotificationType::NewMessage(new) = added.r#type else { continue };
            if new.message.is_outgoing || (added.date as i64) < self.toaster.launched {
                continue;
            }
            let mut message = crate::telegram::td::convert(&new.message, &self.chats, &self.people);
            if chat == self.me {
                // A part of «Избранное» is no topic to answer in.
                message.thread = 0;
            }
            if self.sees(chat, message.thread) {
                continue;
            }
            let show = new.show_preview && !self.layout.no_preview;
            loud |= !added.is_silent && update.notification_sound_id != 0;
            let note = self.cover_note(self.note_about(chat, &message, show));
            self.want_marks(&note.custom, cx);
            self.toast(added.id, note, cx);
        }
        if loud && !self.layout.no_flash {
            self.toaster.flash();
        }
        if loud && !self.layout.no_sound && !is_sound_off() {
            let volume = self.layout.volume(self.chat(chat).map(|chat| chat.kind));
            self.play_tune(update.notification_sound_id, volume, cx);
        }
    }

    /// Whether nothing may come up now
    fn toasts_off(&self) -> bool {
        let layout = &self.layout;
        layout.quiet
            || layout.quiet_accounts.contains(&self.number)
            || layout.one_account && !self.shown
            || busy()
            || layout.focus_assist && focus_assist()
    }

    /// What is said about a message. Without `show` it is not said what is in it.
    fn note_about(&self, chat: i64, message: &model::Message, show: bool) -> Note {
        let title = match self.forums.topic(chat, message.thread as i32) {
            Some(topic) => format!("{} ({})", topic.name, self.chat_name(chat)),
            None => self.chat_name(chat),
        };
        let found = self.chat(chat);
        let kind = found.map_or(ChatKind::Private, |chat| chat.kind);
        let group = kind == ChatKind::Group && show;
        let (mut text, mut custom) = (t("lng_notification_preview").to_string(), Vec::new());
        if show {
            (text, custom) = (message.covered(), message.marks());
            if message.album != 0 && message.text.is_empty() {
                text = t("lng_in_dlg_album").into();
            }
            // isNotificationsUser and isVerifyCodes
            let least = [(777_000, 5), (333_000, 5), (489_000, 4)].into_iter().find(|(from, _)| *from == chat);
            let covered = least.map(|(_, least)| without_code(&text, least)).filter(|covered| *covered != text);
            if let Some(covered) = covered {
                (text, custom) = (covered, Vec::new());
            }
        }
        let forwards = Pack::Forwards { from: message.sender_id, date: message.date, count: 1 };
        let album = (message.album != 0).then_some(Pack::Album(message.album));
        Note {
            chat,
            topic: message.thread,
            message: message.id,
            kind,
            title,
            account: self.receiver(),
            author: Some(message.sender.clone())
                .filter(|name| group && !name.is_empty() && message.service.is_none()),
            text,
            custom,
            photo: found.and_then(|chat| chat.photo.clone()),
            hides: !show,
            mute: !self.may_answer(chat),
            newest: 0,
            pack: message.origin.as_ref().map(|_| forwards).or(album),
        }
    }

    /// Somebody has reacted to a message of the user, or the user has seen it.
    /// Telegram has no notification for that, only the reactions themselves.
    pub fn on_unread_reactions(&mut self, update: types::UpdateMessageUnreadReactions, cx: &mut Context<Self>) {
        let place = (update.chat_id, update.message_id);
        let Some(last) = update.unread_reactions.into_iter().next_back() else {
            if let Some((_, id)) = self.toaster.reacted.get_mut(&place) {
                let id = (self.number, std::mem::take(id));
                self.toaster.all.close(id, cx);
            }
            return;
        };
        let Some(alerts) = self.reaction_alerts.clone().filter(|_| !self.toasts_off()) else { return };
        let from = crate::calls::group_call::sender(&last.sender_id);
        // Data::ReactionsNotifySettings, and isMuted of who has reacted
        let wanted = match alerts.message_reaction_source {
            ReactionNotificationSource::None => false,
            ReactionNotificationSource::Contacts => self.people.get(&from).is_some_and(|person| person.contact),
            ReactionNotificationSource::All => true,
        };
        if !wanted || self.chat(from).is_some_and(|chat| chat.muted) {
            return;
        }
        // kReactionNotificationEach: one in an hour for a message
        self.toaster.reacted.retain(|_, (since, _)| since.elapsed() < Duration::from_secs(60 * 60));
        if self.toaster.reacted.contains_key(&place) {
            return;
        }
        self.expect_reaction(place);
        let reaction = crate::telegram::requests::reaction_kind(&last.r#type);
        if let Some(message) = self.message(place.0, place.1).cloned() {
            return self.toast_reaction(&message, place.0, from, reaction, alerts.show_preview, cx);
        }
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            let Ok(tdlib_rs::enums::Message::Message(raw)) = functions::get_message(place.0, place.1, client).await
            else {
                let _ = this.update(cx, |this, _| this.toaster.reacted.remove(&place));
                return;
            };
            let _ = this.update(cx, |this, cx| {
                let message = crate::telegram::td::convert(&raw, &this.chats, &this.people);
                this.toast_reaction(&message, place.0, from, reaction, alerts.show_preview, cx);
            });
        })
        .detach();
    }

    /// It can be seen on another device before its message has come here.
    fn expect_reaction(&mut self, place: (i64, i64)) {
        self.toaster.reaction -= 1;
        self.toaster.reacted.insert(place, (Instant::now(), self.toaster.reaction));
    }

    fn toast_reaction(
        &mut self,
        message: &model::Message,
        chat: i64,
        from: i64,
        reaction: ReactionKind,
        show: bool,
        cx: &mut Context<Self>,
    ) {
        let place = (chat, message.id);
        let Some((_, id)) = self.toaster.reacted.get(&place).copied().filter(|(_, id)| *id != 0) else { return };
        if self.sees(chat, message.thread) {
            self.toaster.reacted.remove(&place);
            return;
        }
        // PlaceholderReactionText stands where the custom emoji is drawn.
        let (sign, custom) = match reaction {
            ReactionKind::Emoji(emoji) => (emoji, None),
            ReactionKind::Custom(id) => ("❤".to_string(), Some(id)),
            ReactionKind::Paid => ("⭐".to_string(), None),
        };
        // NativeManager::doShowNotification: Windows is not told of it at all.
        if self.layout.place.system && (self.layout.no_names || crate::app::lock::on()) {
            return;
        }
        let note = self.note_about(chat, message, true);
        let text = match show && !self.layout.no_preview {
            true => reacted_to(message, &sign),
            false => tf("lng_reaction_notext", &[("reaction", &sign)]),
        };
        let mark = custom.and_then(|id| Some((text.find(&sign)?, id)));
        let author = Some(self.chat_name(from)).filter(|name| from != chat && show && !name.is_empty());
        let custom = mark.map(|(at, id)| (at..at + sign.len(), id)).into_iter().collect();
        let note = self.cover_note(Note { author, text, custom, hides: true, pack: None, ..note });
        self.want_marks(&note.custom, cx);
        self.toast(id, note, cx);
    }

    /// The windows go where the user wants them now, and one more shows how
    /// they look there.
    pub fn show_sample_toast(&mut self, cx: &mut Context<Self>) {
        let all = self.toaster.all.clone();
        all.close((self.number, SAMPLE), cx);
        all.arrange(true, cx);
        let note = Note {
            chat: self.me,
            topic: 0,
            message: 0,
            kind: ChatKind::Private,
            title: String::new(),
            account: None,
            author: None,
            text: String::new(),
            custom: Vec::new(),
            photo: None,
            hides: true,
            mute: false,
            newest: SAMPLE,
            pack: None,
        };
        let text = t("lng_notification_sample").into();
        self.toast(SAMPLE, Note { text, ..note.covered() }, cx);
    }

    /// With several accounts it is said which one a message came to.
    fn receiver(&self) -> Option<String> {
        self.has_neighbours().then(|| self.brief_name())
    }

    /// The made-up chats have something to say, for `--notify`. With `more` it
    /// is what comes less often: a login code, messages passed on together,
    /// an album and a reaction.
    pub fn show_demo_toasts(&mut self, more: bool, cx: &mut Context<Self>) {
        let last = |chat: &model::Chat| Some((chat.id, chat.messages.iter().rev().find(|message| !message.out)?.clone()));
        let mut messages: Vec<(i64, model::Message)> = self.chats.iter().filter_map(last).take(5).collect();
        if more {
            let (chat, message) = messages.swap_remove(0);
            let code = "Код для входа: 73921. Не давайте код никому.".to_string();
            messages = vec![(777_000, model::Message { text: code, media: None, card: None, ..message.clone() })];
            for id in 1..=3 {
                let origin = Some(model::Origin { id: 0, name: "Новости".into() });
                messages.push((chat, model::Message { id, origin, ..message.clone() }));
            }
            for id in 4..=6 {
                let text = if id == 5 { "Фото с выходных".to_string() } else { String::new() };
                messages.push((12, model::Message { id, text, album: 7, ..message.clone() }));
            }
        }
        let own = self.chat(3).filter(|_| more).and_then(|chat| chat.messages.iter().rev().find(|m| m.out)).cloned();
        if let Some(own) = own {
            self.expect_reaction((3, own.id));
            self.toast_reaction(&own, 3, 3, ReactionKind::Emoji("🔥".into()), true, cx);
        }
        for (at, (chat, message)) in messages.into_iter().enumerate() {
            let note = Note { newest: at as i32 + 1, ..self.note_about(chat, &message, true) };
            self.toast(at as i32 + 1, self.cover_note(note), cx);
        }
    }

    /// Behind the passcode not even the name of the chat is told.
    fn cover_note(&self, note: Note) -> Note {
        if self.layout.no_names || crate::app::lock::on() { note.covered() } else { note }
    }

    fn toast(&mut self, id: i32, note: Note, cx: &mut Context<Self>) {
        let (main, note) = (cx.weak_entity(), Note { newest: id, ..note });
        self.toaster.all.add((self.number, id), note, main, cx);
    }

    /// An answer written in a notification.
    fn answer_toast(&mut self, id: Key, note: Note, text: String, cx: &mut Context<Self>) {
        // The passcode may have come after Enter.
        if crate::app::lock::on() || !note.answers() {
            return;
        }
        let chat = note.chat;
        if self.td.is_some() {
            let reply_to = (note.kind == ChatKind::Group).then_some(note.message);
            self.answer_in(chat, note.topic, text.into(), reply_to, cx);
        } else {
            self.add_demo_message(chat, text, None, None, None);
        }
        // Who answers has read it.
        self.read_toast(id, &note, cx);
    }

    /// kMarkAsReadId, readInboxTill: the message is read, though the main
    /// window is not in front.
    fn read_toast(&mut self, id: Key, note: &Note, cx: &mut Context<Self>) {
        if crate::app::lock::on() {
            return;
        }
        let forum = self.chat(note.chat).is_some_and(|chat| chat.forum);
        if let Some(client) = self.client() {
            let source = forum.then_some(tdlib_rs::enums::MessageSource::ForumTopicHistory);
            let request = functions::view_messages(note.chat, vec![note.message], source, true, client);
            self.request(cx, request);
        } else if let Some(chat) = self.chat_mut(note.chat) {
            chat.unread = 0;
            self.rebuild();
        }
        self.toaster.all.close(id, cx);
        cx.notify();
    }

    /// Whether the user has this window in front. Only then messages are read.
    pub fn set_active(&mut self, active: bool, cx: &mut Context<Self>) {
        self.active = active;
        if !active {
            return;
        }
        self.theme_follow_accent(cx);
        if let Some((chat, ids)) = self.unseen.take()
            && self.selected == Some(chat)
        {
            self.mark_read(chat, ids, cx);
        }
        self.read_soon(cx);
        // The open chat is seen now.
        let toasts = self.toaster.all.clone();
        toasts.seen(self.number, |chat, topic| self.sees(chat, topic), cx);
    }

    pub fn toggle_notifications(&mut self, cx: &mut Context<Self>) {
        self.layout.quiet = !self.layout.quiet;
        self.layout.save();
        if self.layout.quiet {
            self.toaster.all.close(ALL, cx);
        }
        cx.notify();
    }
}

/// Closes a window, which may be the one whose click is being handled.
fn remove(window: Option<AnyWindowHandle>, cx: &mut App) {
    let Some(window) = window else { return };
    cx.spawn(async move |cx| {
        let _ = window.update(cx, |_, window, _| window.remove_window());
    })
    .detach();
}

/// The answer that Enter sends. A window that goes away has sent its own already.
fn outgoing(gone: bool, take: impl FnOnce() -> String) -> Option<String> {
    let text = if gone { String::new() } else { take() };
    Some(text.trim().to_string()).filter(|text| !text.is_empty())
}

impl Popup {
    fn height(&self) -> f32 {
        match (&self.note, &self.reply) {
            (None, _) => HIDE_ALL,
            (_, None) => HEIGHT,
            (_, Some(_)) => HEIGHT + REPLY,
        }
    }

    /// Closes a notification. The popup itself must not be in use then, because
    /// its height is looked at.
    fn closing(&self, id: Key) -> impl Fn(&mut App) + 'static {
        let all = self.all.clone();
        move |cx| all.close(id, cx)
    }

    fn start_reply(view: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let input = cx.new(|cx| {
            TextInput::new(t("own_write_a_reply"), cx)
        });
        // The window has the field, so the field may not have the window.
        let sender = view.downgrade();
        cx.subscribe(&input, move |_, event, cx| {
            let Some(view) = sender.upgrade() else { return };
            match event {
                InputEvent::Submitted => cx.defer(move |cx| Self::send(&view, cx)),
                _ => view.update(cx, |_, cx| cx.notify()),
            }
        })
        .detach();
        let all = view.update(cx, |this, cx| {
            this.reply = Some(input.clone());
            cx.notify();
            this.all.clone()
        });
        if !hidden::on() {
            window.activate_window();
        }
        window.focus(&input.focus_handle(cx), cx);
        // changeNotificationHeight
        all.arrange(true, cx);
    }

    fn send(view: &Entity<Self>, cx: &mut App) {
        let this = view.read(cx);
        let (Some(input), Some(note)) = (this.reply.clone(), this.note.clone()) else { return };
        let (id, main, gone) = (this.id, this.main.clone(), this.gone);
        if let Some(text) = outgoing(gone, || input.update(cx, |input, cx| input.take(cx))) {
            let _ = main.update(cx, |main, cx| main.answer_toast(id, note, text, cx));
        }
    }

    fn body(&self, note: &Note, scale: f32, cx: &mut Context<Self>) -> AnyElement {
        let id = self.id;
        let left = 9. + PHOTO + 12.; // notifyPhotoPos, notifyTextLeft
        let own = self.main.upgrade().filter(|_| !note.custom.is_empty());
        let own = own.map_or(Vec::new(), |main| main.read(cx).own_marks(&note.custom));
        let close = self.closing(id);
        let (chat, message) = (note.chat, note.message);
        let (main, all) = (self.main.clone(), self.all.clone());
        // With Ctrl in a window of its own: Manager::openNotificationMessage
        let open = move |apart: bool, cx: &mut App| {
            let _ = main.update(cx, |main, cx| {
                cx.emit(match apart {
                    true => Ask::Window(main.number, Kind::Chat(chat), message),
                    false => Ask::Open { chat, message },
                })
            });
            all.close(id, cx);
        };
        let kind = match note.kind {
            ChatKind::Private => None,
            ChatKind::Group => Some("dialogs_dialogs_chat"),
            ChatKind::Channel => Some("dialogs_dialogs_channel"),
        };
        let view = cx.entity();
        let may_reply = self.reply.is_none() && note.answers() && !crate::app::lock::on();
        div()
            .id("note")
            .relative()
            .flex_none()
            .w_full()
            .h(px(HEIGHT - 2.))
            .cursor_pointer()
            .on_click(move |event, _, cx| open(event.modifiers().control, cx))
            // The border takes one pixel everywhere.
            .child(
                avatar(note.chat, &note.title, note.photo.as_ref(), PHOTO)
                    .absolute()
                    .left(px(8.))
                    .top(px(8.))
                    .text_size(px(22.)),
            )
            .child(
                div()
                    .absolute()
                    .left(px(left - 1.))
                    .right(px(31.))
                    .top(px(6.)) // notifyTextTop
                    .h(px(18.))
                    .flex()
                    .items_center()
                    .gap(px(3.))
                    .children(kind.map(|name| icon(name, c("dialogsChatIconFg"), scale)))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(c("dialogsNameFg"))
                            .child(emoji::text(&note.title)),
                    )
                    .children(note.account.as_ref().map(|name| {
                        div()
                            .flex_none()
                            .max_w(px(100.))
                            .truncate()
                            .text_color(c("dialogsTextFg"))
                            .child(emoji::text(&format!("→ {name}")))
                    })),
            )
            .child(
                div()
                    .absolute()
                    .left(px(left - 1.))
                    .right(px(31.))
                    .top(px(29.)) // notifyItemTop
                    .h(px(36.))
                    .overflow_hidden()
                    .children(note.author.as_ref().map(|author| {
                        div()
                            .truncate()
                            .text_color(c("dialogsTextFgService"))
                            .child(emoji::text(author))
                    }))
                    .child(
                        div()
                            .text_color(c("dialogsTextFg"))
                            .map(|el| {
                                if note.author.is_some() { el.truncate() } else { el.line_clamp(2).text_ellipsis() }
                            })
                            .child(emoji::text_with(&note.text, own)),
                    ),
            )
            // prepareActionsCache: the words fade out before the button.
            .when(may_reply, |el| {
                let bg = c("notificationBg");
                let fade = linear_gradient(90., linear_color_stop(bg.opacity(0.), 0.), linear_color_stop(bg, 1.));
                let reply = div()
                    .id("reply")
                    .h(px(34.)) // defaultBoxButton
                    .px(px(15.))
                    .rounded(px(6.))
                    .flex()
                    .items_center()
                    .text_size(px(14.))
                    .text_color(c("lightButtonFg"))
                    .font_weight(FontWeight::SEMIBOLD)
                    .hover(|s| s.bg(c("lightButtonBgOver")))
                    .child(t("lng_notification_reply").to_uppercase())
                    .when(self.hovered, |el| {
                        el.on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            Self::start_reply(&view, window, cx);
                        })
                    });
                let solid = div().h_full().pr(px(8.)).pb(px(8.)).flex().items_end().bg(bg).child(reply);
                let actions = div().absolute().right_0().top(px(24.)).bottom_0().flex();
                let actions = actions.child(div().w(px(40.)).h_full().bg(fade)).child(solid); // notifyFadeRight
                let shown = [self.hovered as u8 as f32];
                el.child(anim::follow("actions", shown, ACTIONS, actions, |el, [t]| el.opacity(t)))
            })
            .child(
                div()
                    .id("close")
                    .absolute()
                    .right_0()
                    .top(px(1.)) // notifyClosePos
                    .size(px(30.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(icon("simple_close", c("smallCloseIconFg"), scale))
                    .on_click(move |_, _, cx| {
                        cx.stop_propagation();
                        close(cx);
                    }),
            )
            .into_any_element()
    }
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::kit::scale::keep(window, cx);
        let scale = window.scale_factor();
        let id = self.id;
        let close = self.closing(id);
        let body = match self.note.clone() {
            Some(note) => self.body(&note, scale, cx),
            None => {
                let close = self.closing(ALL);
                div()
                    .id("hide-all")
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .text_color(c("lightButtonFg"))
                    .hover(|s| s.bg(c("lightButtonBgOver")))
                    .child(t("lng_admin_log_hide_all"))
                    .on_click(move |_, _, cx| close(cx))
                    .into_any_element()
            }
        };
        let view = cx.entity();
        let reply = self.reply.clone().map(|input| {
            div()
                .flex_none()
                .h(px(REPLY))
                .border_t_1()
                .border_color(c("shadowFg"))
                .flex()
                .items_center()
                .child(div().flex_1().min_w_0().px(px(8.)).child(input))
                .child(
                    div()
                        .id("send")
                        .flex_none()
                        .size(px(36.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(icon("chat_input_send", c("historySendIconFg"), scale))
                        .on_click(move |_, _, cx| Self::send(&view, cx)),
                )
        });
        div()
            .id("popup")
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .bg(c("notificationBg"))
            .text_color(c("windowFg"))
            .border_1() // notifyBorderWidth
            .border_color(c("windowBgOver"))
            .font_family(crate::ui::FONT)
            .text_size(px(13.))
            .line_height(px(18.))
            .opacity(self.opacity)
            .on_hover(cx.listener(|this, hovered, _, cx| {
                this.hovered = *hovered;
                cx.notify();
            }))
            .on_key_down(move |event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    close(cx);
                }
            })
            .child(body)
            .children(reply)
            .when(self.gone, |el| el.child(div().absolute().inset_0().occlude()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_newest_is_in_the_corner() {
        assert_eq!(stack(1000., &[80.]), [913.]);
        assert_eq!(stack(1000., &[36., 80., 117.]), [746., 789., 876.]);
        assert!(stack(1000., &[]).is_empty());
        // At the top of a screen that begins at 30 they go down from there.
        let feet = stack(-30., &[36., 80.]).into_iter().zip([36., 80.]).map(|(top, height)| top + height);
        let tops: Vec<f32> = feet.map(|foot| top(Corner::TopLeft, foot, 80.)).collect();
        assert_eq!(tops, [30. + DELTA_Y + 80. + DELTA_Y, 30. + DELTA_Y]);
        assert_eq!(top(Corner::BottomLeft, 1000., 80.), 920.);
    }

    #[test]
    fn messages_that_come_together_are_one() {
        let one = |id: i64, text: &str, pack| Note {
            chat: 1,
            topic: 0,
            message: id,
            kind: ChatKind::Private,
            title: "Паша".into(),
            account: None,
            author: None,
            text: text.into(),
            custom: Vec::new(),
            photo: None,
            hides: false,
            mute: false,
            newest: id as i32,
            pack,
        };
        let photo = |id, text| one(id, text, Some(Pack::Album(7)));
        let empty = t("lng_in_dlg_album");
        let album = photo(1, empty).with(&photo(2, "У моря")).unwrap().with(&photo(3, empty)).unwrap();
        assert_eq!((album.text.as_str(), album.message, album.newest), ("У моря", 3, 3));
        assert!(album.with(&one(4, "", Some(Pack::Album(8)))).is_none());
        assert!(album.with(&one(4, "", None)).is_none());

        let passed = |id, date| one(id, "что-то", Some(Pack::Forwards { from: 5, date, count: 1 }));
        let two = passed(1, 100).with(&passed(2, 101)).unwrap();
        assert_eq!(two.text, tn("lng_forward_messages", 2, &[]));
        // Two seconds later it is another thing, and so is another chat.
        assert!(two.with(&passed(3, 103)).is_none());
        assert!(two.with(&Note { chat: 2, ..passed(3, 101) }).is_none());
        let hidden = Note { hides: true, text: "Новое сообщение".into(), ..passed(1, 100) };
        assert_eq!(hidden.with(&passed(2, 100)).unwrap().text, "Новое сообщение");
    }

    #[test]
    fn a_login_code_is_not_shown() {
        let hides = |text: &str| without_code(text, 5).replace(model::COVER, "*");
        assert_eq!(hides("Код: 73921. Никому"), "Код: *****. Никому");
        assert_eq!(hides("73-921 is your code"), "****** is your code");
        assert_eq!(hides("Вход в 12:40, 2026-12"), "Вход в 12:40, *******");
        for whole in ["Код 1234", "a73921", "#73921", "", "12--"] {
            assert_eq!(hides(whole), whole);
        }
        assert_eq!(without_code("1234", 4), model::COVER.to_string().repeat(4));
    }

    #[test]
    fn an_answer_is_sent_once() {
        let mut field = " On my way ".to_string();
        let mut enter = |gone| outgoing(gone, || std::mem::take(&mut field));
        assert_eq!(enter(false).as_deref(), Some("On my way"));
        // The window is not closed yet, or it fades away.
        assert_eq!((enter(false), enter(true)), (None, None));
        assert_eq!(outgoing(true, || "again".into()), None);
    }

    #[test]
    fn they_come_and_fade() {
        assert_eq!([0., 0.5, 1.].map(|t| opacity(Fade::Comes(0.), t)), [0., 0.5, 1.]);
        assert_eq!(opacity(Fade::Comes(0.5), 0.5), 0.75);
        assert_eq!([0., 0.5, 1.].map(|t| opacity(Fade::Falls, t)), [1., 0.5, 0.]);
        // anim::easeInCirc: most of the four seconds it is nearly whole.
        assert_eq!([0., 0.6, 1.].map(|t| (opacity(Fade::Goes, t) * 100.).round()), [100., 80., 0.]);
        assert_eq!(share((Fade::Comes(0.), Instant::now() - Duration::from_secs(1))), 1.);
    }

    #[test]
    fn it_knows_when_the_computer_was_touched() {
        // SAFETY: no arguments.
        let now = unsafe { GetTickCount() };
        assert!(!touched(now.wrapping_add(60_000)));
        let mut info =
            LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, ..Default::default() };
        // SAFETY: the structure knows its size.
        if unsafe { GetLastInputInfo(&mut info) }.as_bool() {
            assert!(touched(info.dwTime.wrapping_sub(1)));
        }
    }

    /// Opens the sound but plays nothing.
    #[test]
    #[ignore = "needs a sound card"]
    fn windows_knows_the_sound() {
        assert!(sound(None));
    }
}
