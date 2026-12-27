//! Notifications in windows of our own, as in Telegram Desktop: up to three in
//! the corner of the screen. Telegram decides what is worth one, by the
//! settings of the account.

use crate::{
    app::accounts::Ask,
    kit::emoji, app::hidden,
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    telegram::model::{self, ChatKind, Mark},
    kit::theme::c,
    ui::{Rustgram, avatar},
};
use gpui::{
    AnyElement, AnyWindowHandle, App, Bounds, Context, Entity, Focusable, FontWeight,
    KeyDownEvent, Render, WeakEntity, Window, WindowBackgroundAppearance, WindowBounds,
    WindowKind, WindowOptions, div, point, prelude::*, px, size,
};
use std::{
    cell::RefCell,
    collections::VecDeque,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};
use tdlib_rs::{
    enums::{NotificationType, OptionValue},
    functions, types,
};
use windows::{
    Win32::{
        Foundation::{HWND, POINT, RECT},
        Graphics::Gdi::ClientToScreen,
        Media::Multimedia::mciSendStringW,
        System::SystemInformation::GetTickCount,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
            Shell::{
                QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN,
                SHQueryUserNotificationState,
            },
            WindowsAndMessaging::{
                GetClientRect, GetWindowRect, HWND_TOPMOST, SWP_NOACTIVATE, SetWindowPos,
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
/// notifyWaitLongHide, notifySlowHide
const WAIT: f32 = 3.;
const FADE: f32 = 4.;
/// How many are shown at once
const COUNT: usize = 3;
const QUEUE: usize = 50;
/// The account and the number that Telegram gave there
pub type Key = (u32, i32);
/// The window that hides all of them; accounts are counted from one.
pub const ALL: Key = (0, 0);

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
}

/// The windows of all accounts, because they share the corner of the screen.
#[derive(Default)]
struct Stack {
    /// Oldest first
    shown: Vec<Shown>,
    hide_all: Option<Shown>,
    queue: VecDeque<(Key, Note, WeakEntity<Rustgram>)>,
    ticking: bool,
}

#[derive(Clone, Default)]
pub struct Toasts(Rc<RefCell<Stack>>);

pub struct Toaster {
    /// Older messages came while the program was closed
    launched: i64,
    pub all: Toasts,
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

/// How visible a window is after waiting for so many seconds.
fn opacity(waited: f32) -> f32 {
    (1. - (waited - WAIT) / FADE).clamp(0., 1.)
}

/// The part of the screen without the taskbar.
fn area(cx: &App) -> Option<(f32, f32)> {
    if hidden::on() {
        return Some((-28000., -28000.));
    }
    let area = cx.primary_display()?.visible_bounds();
    Some((area.right().as_f32(), area.bottom().as_f32()))
}

fn put(handle: isize, x: f32, y: f32, height: f32) {
    if hidden::on() {
        hidden::place(handle, WIDTH as i32, height as i32);
    }
    let hwnd = HWND(handle as *mut _);
    // SAFETY: a stale handle only makes the calls fail.
    unsafe {
        let scale = GetDpiForWindow(hwnd).max(96) as f32 / 96.;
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

/// Games, films and presentations are not disturbed.
fn busy() -> bool {
    // SAFETY: no arguments.
    let state = unsafe { SHQueryUserNotificationState() };
    state.is_ok_and(|state| {
        [QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_RUNNING_D3D_FULL_SCREEN].contains(&state)
    })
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

/// Plays a sound of the user, or the one of Telegram when there is none or it fails.
pub fn play(path: Option<std::path::PathBuf>) {
    let own = path.filter(|path| {
        mci(&format!("open \"{}\" type mpegvideo alias rustgram", path.display()))
    });
    let done = own.is_some_and(|_| {
        let done = mci("play rustgram wait");
        mci("close rustgram");
        done
    });
    if !done {
        sound(true);
    }
}

/// Opens the sound of Telegram, and plays it to the end if asked to.
fn sound(play: bool) -> bool {
    let path = std::env::temp_dir().join("rustgram-incoming.mp3");
    let bytes = include_bytes!("../../assets/sounds/msg_incoming.mp3");
    if std::fs::metadata(&path).is_ok_and(|file| file.len() == bytes.len() as u64)
        || std::fs::write(&path, bytes).is_ok()
    {
        // Threads do not share the names of open sounds.
        if mci(&format!("open \"{}\" type mpegvideo alias rustgram", path.display())) {
            let done = !play || mci("play rustgram wait");
            return mci("close rustgram") && done;
        }
    }
    false
}

impl Toasts {
    fn add(&self, id: Key, note: Note, main: WeakEntity<Rustgram>, cx: &mut App) {
        let mut stack = self.0.borrow_mut();
        stack.queue.push_back((id, note, main));
        if stack.queue.len() > QUEUE {
            stack.queue.pop_front();
        }
        drop(stack);
        self.fill(cx);
    }

    /// Shows what waits in the queue while there is room.
    fn fill(&self, cx: &mut App) {
        loop {
            let next = {
                let mut stack = self.0.borrow_mut();
                if stack.shown.len() < COUNT { stack.queue.pop_front() } else { None }
            };
            let Some((id, note, main)) = next else { break };
            let shown = self.open(id, Some(note), main, cx);
            self.0.borrow_mut().shown.push(shown);
        }
        let (waiting, button) = {
            let stack = self.0.borrow();
            (!stack.queue.is_empty(), stack.hide_all.is_some())
        };
        if waiting && !button {
            let all = self.open(ALL, None, WeakEntity::new_invalid(), cx);
            self.0.borrow_mut().hide_all = Some(all);
        } else if !waiting && button {
            let all = self.0.borrow_mut().hide_all.take();
            remove(all.and_then(|all| all.window), cx);
        }
        self.arrange(cx);
        self.tick(cx);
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
            Popup { id, all, note, main, hovered: false, opacity: 1., reply: None }
        });
        let (right, bottom) = area(cx).unwrap_or((WIDTH, HEIGHT));
        let origin = point(px(right - DELTA_X - WIDTH), px(bottom - DELTA_Y - height));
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
            display_id: cx.primary_display().map(|display| display.id()),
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
                }
                toasts.arrange(cx);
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
        Shown { id, chat, topic, view, window: None, handle: None, born, since: None }
    }

    /// Moves the windows to their places.
    fn arrange(&self, cx: &mut App) {
        let Some((right, bottom)) = area(cx) else { return };
        let places: Vec<_> = {
            let stack = self.0.borrow();
            let all: Vec<&Shown> = stack.hide_all.iter().chain(&stack.shown).collect();
            let heights: Vec<f32> = all.iter().map(|shown| shown.view.read(cx).height()).collect();
            let tops = self::stack(bottom, &heights);
            all.iter()
                .zip(tops.into_iter().zip(heights))
                .filter_map(|(shown, place)| Some((shown.handle?, place)))
                .collect()
        };
        // Windows answers at once, when GPUI must not be busy.
        cx.spawn(async move |_| {
            for (handle, (top, height)) in places {
                put(handle, right - DELTA_X - WIDTH, top, height);
            }
        })
        .detach();
    }

    fn tick(&self, cx: &mut App) {
        {
            let mut stack = self.0.borrow_mut();
            if stack.shown.is_empty() || std::mem::replace(&mut stack.ticking, true) {
                return;
            }
        }
        let toasts = self.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_millis(40)).await;
                let more = cx.update(|cx| {
                    toasts.age(cx);
                    let mut stack = toasts.0.borrow_mut();
                    stack.ticking = !stack.shown.is_empty();
                    stack.ticking
                });
                if !more {
                    break;
                }
            }
        })
        .detach();
    }

    fn age(&self, cx: &mut App) {
        let mut old = Vec::new();
        let mut fading = Vec::new();
        {
            let mut stack = self.0.borrow_mut();
            // While one is looked at or answered, none of them goes away.
            let held = stack.shown.iter().chain(&stack.hide_all).any(|shown| {
                let view = shown.view.read(cx);
                view.hovered || view.reply.is_some()
            });
            for shown in &mut stack.shown {
                if held || shown.since.is_none() {
                    // Nobody touches a hidden check.
                    shown.since = (hidden::on() || touched(shown.born)).then(Instant::now);
                }
                let visible =
                    opacity(shown.since.map_or(0., |since| since.elapsed().as_secs_f32()));
                if visible <= 0. {
                    old.push(shown.id);
                } else if visible != shown.view.read(cx).opacity {
                    fading.push((shown.view.clone(), visible));
                }
            }
        }
        for (view, visible) in fading {
            view.update(cx, |view, cx| {
                view.opacity = visible;
                cx.notify();
            });
        }
        for id in old {
            self.close(id, cx);
        }
    }

    pub fn close(&self, id: Key, cx: &mut App) {
        if id == ALL {
            let mut stack = self.0.borrow_mut();
            stack.queue.clear();
            let stack = &mut *stack;
            let all: Vec<Shown> = stack.shown.drain(..).chain(stack.hide_all.take()).collect();
            for shown in all {
                remove(shown.window, cx);
            }
            return;
        }
        let found = {
            let mut stack = self.0.borrow_mut();
            let at = stack.shown.iter().position(|shown| shown.id == id);
            at.map(|at| stack.shown.remove(at))
        };
        if let Some(shown) = found {
            remove(shown.window, cx);
            self.fill(cx);
        }
    }

    /// Closes those of an account that `over` is true for.
    fn drop_if(&self, account: u32, over: impl Fn(i32, i64, i64) -> bool, cx: &mut App) {
        let old: Vec<Key> = {
            let mut stack = self.0.borrow_mut();
            stack.queue.retain(|((owner, id), note, _)| {
                *owner != account || !over(*id, note.chat, note.topic)
            });
            let mine = stack.shown.iter().filter(|shown| shown.id.0 == account);
            mine.filter(|s| over(s.id.1, s.chat, s.topic)).map(|shown| shown.id).collect()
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
        Self { launched: model::now(), all: Toasts::default() }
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
        if self.layout.quiet || busy() {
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
            let title = match self.forums.topic(chat, message.thread as i32) {
                Some(topic) => format!("{} ({})", topic.name, self.chat_name(chat)),
                None => self.chat_name(chat),
            };
            let found = self.chat(chat);
            let kind = found.map_or(ChatKind::Private, |chat| chat.kind);
            let show = new.show_preview && !self.layout.no_preview;
            let group = kind == ChatKind::Group && show;
            let note = Note {
                chat,
                topic: message.thread,
                message: message.id,
                kind,
                title,
                account: self.receiver(),
                author: Some(message.sender.clone())
                    .filter(|name| group && !name.is_empty() && message.service.is_none()),
                text: if show {
                    message.preview()
                } else {
                    "Новое сообщение".into()
                },
                custom: if show { message.marks() } else { Vec::new() },
                photo: found.and_then(|chat| chat.photo.clone()),
            };
            loud |= !added.is_silent && update.notification_sound_id != 0;
            // Behind the passcode not even the name of the chat is told.
            let note = match crate::app::lock::on() {
                true => Note {
                    kind: ChatKind::Private,
                    title: "Rustgram".into(),
                    account: None,
                    author: None,
                    text: "Новое сообщение".into(),
                    custom: Vec::new(),
                    photo: None,
                    ..note
                },
                false => note,
            };
            self.want_marks(&note.custom, cx);
            self.toast(added.id, note, cx);
        }
        if loud && !self.layout.no_sound {
            self.play_tune(update.notification_sound_id, cx);
        }
    }

    /// With several accounts it is said which one a message came to.
    fn receiver(&self) -> Option<String> {
        self.has_neighbours().then(|| self.brief_name())
    }

    /// The made-up chats have something to say, for `--notify`.
    pub fn show_demo_toasts(&mut self, cx: &mut Context<Self>) {
        let notes: Vec<Note> = self
            .chats
            .iter()
            .filter_map(|chat| {
                let message = chat.messages.iter().rev().find(|message| !message.out)?;
                Some(Note {
                    chat: chat.id,
                    topic: message.thread,
                    message: message.id,
                    kind: chat.kind,
                    title: chat.title.clone(),
                    account: self.receiver(),
                    author: (chat.kind == ChatKind::Group).then(|| message.sender.clone()),
                    text: message.preview(),
                    custom: message.marks(),
                    photo: chat.photo.clone(),
                })
            })
            .take(5)
            .collect();
        for (id, note) in notes.into_iter().enumerate() {
            self.toast(id as i32 + 1, note, cx);
        }
    }

    fn toast(&mut self, id: i32, note: Note, cx: &mut Context<Self>) {
        let main = cx.weak_entity();
        self.toaster.all.add((self.number, id), note, main, cx);
    }

    /// An answer written in a notification.
    fn answer_toast(&mut self, id: Key, note: Note, text: String, cx: &mut Context<Self>) {
        let (chat, message) = (note.chat, note.message);
        if let Some(client) = self.td.as_ref().map(|td| td.client) {
            let reply_to = (note.kind == ChatKind::Group).then_some(message);
            self.answer_in(chat, note.topic, text.into(), reply_to, cx);
            // Who answers has read it, though the main window is not in front.
            let forum = self.chat(chat).is_some_and(|chat| chat.forum);
            let source = forum.then_some(tdlib_rs::enums::MessageSource::ForumTopicHistory);
            let request = functions::view_messages(chat, vec![message], source, true, client);
            self.request(cx, request);
        } else {
            self.add_demo_message(chat, text, None, None, None);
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
            TextInput::new("Написать ответ...", cx)
        });
        let sender = view.clone();
        cx.subscribe(&input, move |_, event, cx| match event {
            InputEvent::Submitted => {
                let view = sender.clone();
                cx.defer(move |cx| Self::send(&view, cx));
            }
            _ => sender.update(cx, |_, cx| cx.notify()),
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
        all.arrange(cx);
    }

    fn send(view: &Entity<Self>, cx: &mut App) {
        let this = view.read(cx);
        let (Some(input), Some(note)) = (&this.reply, this.note.clone()) else { return };
        let text = input.read(cx).text().trim().to_string();
        let (id, main) = (this.id, this.main.clone());
        if !text.is_empty() {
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
        let open = move |cx: &mut App| {
            let _ = main.update(cx, |_, cx| cx.emit(Ask::Open { chat, message }));
            all.close(id, cx);
        };
        let kind = match note.kind {
            ChatKind::Private => None,
            ChatKind::Group => Some("dialogs_dialogs_chat"),
            ChatKind::Channel => Some("dialogs_dialogs_channel"),
        };
        let view = cx.entity();
        let may_reply =
            note.kind != ChatKind::Channel && self.reply.is_none() && !crate::app::lock::on();
        div()
            .id("note")
            .relative()
            .flex_none()
            .w_full()
            .h(px(HEIGHT - 2.))
            .cursor_pointer()
            .on_click(move |_, _, cx| open(cx))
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
            .when(may_reply && self.hovered, |el| {
                el.child(
                    div()
                        .id("reply")
                        .absolute()
                        .right(px(8.))
                        .bottom(px(8.))
                        .h(px(28.))
                        .px(px(10.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .bg(c("notificationBg"))
                        .text_color(c("lightButtonFg"))
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|s| s.bg(c("lightButtonBgOver")))
                        .child("ОТВЕТИТЬ")
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            Self::start_reply(&view, window, cx);
                        }),
                )
            })
            .into_any_element()
    }
}

impl Render for Popup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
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
                    .child("Скрыть все")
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
    }

    #[test]
    fn they_wait_and_fade() {
        assert_eq!((opacity(0.), opacity(WAIT)), (1., 1.));
        assert_eq!(opacity(WAIT + FADE / 2.), 0.5);
        assert_eq!(opacity(60.), 0.);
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
        assert!(sound(false));
    }
}
