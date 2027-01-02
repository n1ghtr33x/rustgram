//! Windows of their own for a chat, a topic, a part of «Избранное», a forum, the
//! archive and an account: `window/window_separate_id.h` and what
//! `core/application.cpp` does with such windows. Each has a second `Rustgram`
//! on the client of its account. Only the main window notifies, takes calls and
//! writes the settings down.

use crate::{
    app::{
        accounts::{Ask, Brief, Peers, Shell},
        hidden,
        layout::Layout,
        tray,
    },
    kit::{
        anim,
        icons::icon,
        lang::t,
        theme::{c, font::FONT},
    },
    media::attach::Attachment,
    telegram::{
        model::{ALL, ARCHIVE, Message},
        requests,
        written::Written,
    },
    people::profile::Section,
    ui::{Rustgram, TITLE, Thread},
};
use gpui::{
    AnyElement, App, AppContext, AsyncApp, BoxShadow, ClickEvent, Context, Entity, Focusable, FontWeight, MouseButton, Render,
    Task, TitlebarOptions, WeakEntity, Window, WindowHandle, WindowOptions, div, prelude::*,
    px, size,
};
use std::{cell::RefCell, rc::Rc, time::Duration};
use tdlib_rs::{
    enums::{AuthorizationState, MessageContent, NotificationType, Update},
    functions, types,
};

/// ChildSkip: every next window stands this much further to the right and down.
const SKIP: (f32, f32) = (10. + 46. + 10., 24.);
/// kMaxClosedWindows and kMaxSavedWindows
const CLOSED: usize = 16;
const SAVED: usize = 64;

/// What a window is for: SeparateType
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Account,
    Archive,
    Forum(i64),
    Chat(i64),
    /// A topic of a forum
    Topic(i64, i32),
    /// A part of «Избранное»
    Saved(i64),
    /// A section of the shared media of a chat, or of a topic of it
    Media(i64, i32, Section),
}

impl Kind {
    /// SeparateId::hasChatsList
    fn has_list(self) -> bool {
        matches!(self, Self::Account | Self::Archive | Self::Forum(_))
    }

    /// How it is written down
    fn text(self) -> String {
        match self {
            Self::Account => "account".into(),
            Self::Archive => "archive".into(),
            Self::Forum(id) => format!("forum {id}"),
            Self::Chat(id) => format!("chat {id}"),
            Self::Topic(chat, id) => format!("topic {chat} {id}"),
            Self::Saved(id) => format!("saved {id}"),
            Self::Media(chat, topic, section) => {
                let section = Section::SHARED.iter().position(|shared| *shared == section);
                format!("media {chat} {topic} {}", section.unwrap_or(0))
            }
        }
    }

    fn read<'a>(mut words: impl Iterator<Item = &'a str>) -> Option<Self> {
        let name = words.next()?;
        let mut id = || words.next()?.parse::<i64>().ok();
        Some(match name {
            "account" => Self::Account,
            "archive" => Self::Archive,
            "forum" => Self::Forum(id()?),
            "chat" => Self::Chat(id()?),
            "topic" => Self::Topic(id()?, id()?.try_into().ok()?),
            "saved" => Self::Saved(id()?),
            "media" => {
                let (chat, topic, section) = (id()?, id()?.try_into().ok()?, id()?);
                Self::Media(chat, topic, *Section::SHARED.get(usize::try_from(section).ok()?)?)
            }
            _ => return None,
        })
    }

    /// The chat that has to be there before its window can open
    fn chat(self) -> Option<i64> {
        match self {
            Self::Forum(id) | Self::Chat(id) | Self::Topic(id, _) | Self::Media(id, ..) => Some(id),
            _ => None,
        }
    }

    /// The window that a chat, or what is open in it, would have. Comments have none.
    fn of(chat: i64, thread: Option<&Thread>) -> Option<Self> {
        match thread {
            None => Some(Self::Chat(chat)),
            Some(thread) if thread.saved => Some(Self::Saved(thread.root)),
            Some(thread) => thread.topic.map(|topic| Self::Topic(chat, topic)),
        }
    }

    /// nextInitialChildPosition: windowDefaultWidth and windowDefaultHeight for
    /// an account, three quarters of them for a chat, and with a list
    /// columnMinimalWidthLeft more
    fn size(self) -> (f32, f32) {
        match self {
            Self::Account => (800., 600.),
            _ if self.has_list() => (260. + 600., 450.),
            Self::Media(..) => (419., 450.), // maxWidthSharedMediaWindow
            _ => (600., 450.),
        }
    }
}

/// What a `Rustgram` knows about the windows
#[derive(Default)]
pub struct State {
    /// What this one is for, unless it is the main window
    pub kind: Option<Kind>,
    /// Whether it shows that already
    shown: bool,
    pub all: All,
    /// The accounts, whose own `Rustgram`s are drawn in the main window, and
    /// how they look. `peers` of a window beside it are empty: a view that is
    /// looked at while a window is drawn belongs to that one for GPUI, and what
    /// its timers do would be done there.
    mains: Peers,
    pub briefs: Vec<Brief>,
    /// Something is opened in another window instead of this one, and the
    /// message to go to there
    passed: Option<i64>,
    /// The message to go to in a window that is not there yet
    first: i64,
    /// The film that was sent to a small window, and whether the next ones
    /// go there at once
    pub pip: Option<crate::media::pip::Small>,
    pub small: bool,
    /// The viewer, if it is not over the chats
    pub viewer: Option<crate::media::viewer_window::Apart>,
    /// The window of the call, while it opens too, and whether it was there
    /// that something was asked for
    pub call: Option<Option<WindowHandle<crate::calls::window::CallWindow>>>,
    pub asks: bool,
    /// The last message that was shown there, and not in the main window
    pub told: Option<u64>,
    /// Where the window of that video chat stood
    pub stood: Option<(i32, [f32; 4])>,
}

impl State {
    /// The main window of an account, for one that stands beside it
    pub fn main_of(&self, number: u32) -> Option<gpui::WeakEntity<Rustgram>> {
        self.kind?;
        self.mains.borrow().iter().find(|(account, _)| *account == number).map(|(_, view)| view.clone())
    }

    /// Whether the window is for one chat and has no list of them
    pub fn is_alone(&self) -> bool {
        self.kind.is_some_and(|kind| !kind.has_list())
    }
}

/// What is done in a chat as soon as it is open
type Then = Box<dyn FnOnce(&mut Rustgram, &mut Window, &mut Context<Rustgram>)>;

thread_local! {
    /// The chat opens in another window of that account, and this goes along.
    static THEN: RefCell<Option<(u32, Then)>> = const { RefCell::new(None) };
}

/// What was not sent yet when a window had to close
struct Unsent {
    photos: Vec<Attachment>,
    /// Whether they go as files, and covered, and what they cost
    how: (bool, bool, i64),
    caption: Written,
    edit: Option<(Message, Written)>,
}

/// All windows beside the main one, for everybody
pub type All = Rc<RefCell<Vec<Open>>>;

pub struct Open {
    number: u32,
    kind: Kind,
    view: WeakEntity<Rustgram>,
    window: WindowHandle<Room>,
    /// The settings that it has in common with the main window
    settings: Layout,
}

/// A window and its place, to be opened again
#[derive(Clone, Debug, PartialEq)]
pub struct Closed {
    number: u32,
    kind: Kind,
    place: [f32; 4],
}

impl Closed {
    pub fn text(&self) -> String {
        let [x, y, w, h] = self.place;
        format!("{} {x} {y} {w} {h} {}", self.number, self.kind.text())
    }

    pub fn read(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let number = words.next()?.parse().ok()?;
        let mut place = [0.; 4];
        for n in &mut place {
            *n = words.next()?.parse().ok().filter(|n: &f32| n.is_finite())?;
        }
        let kind = Kind::read(words)?;
        (place[2] > 0. && place[3] > 0.).then_some(Self { number, kind, place })
    }
}

/// What is done about the windows of the last time
#[derive(Clone, Copy, Default, PartialEq)]
enum Back {
    /// The account is not there yet.
    #[default]
    Unknown,
    /// The user is asked.
    Asks,
    /// Each opens as soon as its account is there.
    Comes,
    Over,
}

/// What the main window remembers about the others
#[derive(Default)]
pub struct Rooms {
    pub all: All,
    /// Those that the user has closed, the last one at the end
    closed: Vec<Closed>,
    /// Those that wait until the passcode is typed
    behind: Vec<Closed>,
    /// Those that come back right now
    coming: Vec<Closed>,
    unsent: Vec<(u32, Kind, Unsent)>,
    /// Those of the last time that have not been opened again
    waiting: Vec<Closed>,
    back: Back,
    /// They are about to be written down.
    noting: Option<Task<()>>,
    /// Where the window stood that the last ones were opened from, and how many
    from: ([f32; 2], u8),
}

/// The window itself
pub struct Room {
    pub view: Entity<Rustgram>,
    title: String,
}

impl Room {
    fn new(
        main: &Entity<Rustgram>,
        (kind, first): (Kind, i64),
        layout: Layout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let view = cx.new(|cx| {
            let mut this = Rustgram::new(window, cx);
            {
                let main = main.read(cx);
                this.number = main.number;
                this.toaster.all = main.toaster.all.clone();
                let (all, mains) = (main.windows.all.clone(), main.peers.clone());
                this.windows = State { kind: Some(kind), all, mains, first, ..State::default() };
            }
            this.layout = layout;
            // `new` has read the file, which the made-up chats know nothing of.
            this.layout.apply();
            (this.shown, this.active) = (true, window.is_window_active());
            this.share_client(main, window, cx);
            this
        });
        cx.observe_window_bounds(window, |room, window, cx| {
            room.view.update(cx, |this, cx| {
                if this.note_window(window) {
                    cx.notify();
                }
            });
        })
        .detach();
        let weak = view.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            weak.update(cx, |this, cx| this.room_cross(window, cx)).unwrap_or(true)
        });
        cx.on_release(|room, cx| room.view.update(cx, |this, cx| this.room_end(cx))).detach();
        Self { view, title: String::new() }
    }

    /// The window comes to the front with what it is for, at a message unless
    /// it is zero.
    fn raise(&self, message: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.view.update(cx, |this, cx| {
            if this.windows.is_alone() && (message != 0 || !this.room_at_home()) {
                this.close_viewer(window, cx);
                this.close_story(window, cx);
                this.windows.first = message;
                this.room_show(window, cx);
            }
            this.room_does(window, cx);
        });
        if !hidden::on() {
            window.activate_window();
        }
    }
}

impl Render for Room {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::kit::scale::keep(window, cx);
        let title = self.view.read(cx).room_title();
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
        div().size_full().child(self.view.clone())
    }
}

/// A window that was opened without showing it goes where nobody can see it
/// with `RUSTGRAM_HIDDEN=1`. GPUI must not be busy.
pub fn hide_away<V: 'static>(window: WindowHandle<V>, (w, h): (f32, f32), cx: &mut AsyncApp) {
    if hidden::on()
        && let Ok((Some(handle), scale)) = window.update(cx, |_, window, _| (hidden::handle(window), window.scale_factor()))
    {
        hidden::place(handle, (w * scale) as i32, (h * scale) as i32);
    }
}

/// «Open in new window» in a menu, with the line below it: addNewWindow
pub fn room_item(id: &'static str, scale: f32) -> gpui::Stateful<gpui::Div> {
    let line = div().absolute().left_0().right_0().bottom(px(-6.)).h(px(1.)).bg(c("menuSeparatorFg"));
    let words = t("lng_context_new_window");
    crate::ui::menu_item(id, "menu_new_window", words, scale).mb(px(11.)).child(line)
}

impl Shell {
    /// ensureSeparateWindowFor: opens a window, or raises the one that is
    /// there, and goes to a message in it.
    pub fn room_open(
        &mut self,
        number: u32,
        (kind, message): (Kind, i64),
        place: Option<[f32; 4]>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.lock.is_some() {
            return;
        }
        // The main window has this account already.
        if kind == Kind::Account && number == self.view().read(cx).number {
            return tray::show(window, cx);
        }
        if let Some(open) = self.room_of(number, kind) {
            let _ = open.update(cx, |room, window, cx| room.raise(message, window, cx));
            return;
        }
        let Some(main) = self.views().find(|view| view.read(cx).number == number).cloned() else { return };
        let place = place.unwrap_or_else(|| self.room_place(kind, window, cx));
        let layout = main.read(cx).layout.beside(place);
        let mut options = WindowOptions {
            window_min_size: Some(size(px(380.), px(480.))),
            titlebar: Some(TitlebarOptions {
                title: Some("Rustgram".into()),
                appears_transparent: true,
                traffic_light_position: None,
            }),
            focus: !hidden::on(),
            show: !hidden::on(),
            ..Default::default()
        };
        layout.place(&mut options, cx);
        let real = options.window_bounds.map(|bounds| bounds.get_bounds().size);
        let real = real.map_or((place[2], place[3]), |size| (size.width.as_f32(), size.height.as_f32()));
        let what = (kind, message);
        let opened = cx.open_window(options, move |window, cx| cx.new(|cx| Room::new(&main, what, layout, window, cx)));
        cx.spawn_in(window, async move |shell, cx| {
            let room = match opened.await {
                Ok(room) => room,
                Err(error) => return eprintln!("window: {error:#}"),
            };
            let _ = shell.update_in(cx, |shell, window, cx| shell.room_opened(number, kind, room, window, cx));
            hide_away(room, real, cx);
        })
        .detach();
    }

    fn room_opened(
        &mut self,
        number: u32,
        kind: Kind,
        room: WindowHandle<Room>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.rooms.coming.retain(|closed| (closed.number, closed.kind) != (number, kind));
        let Ok(view) = room.read_with(cx, |room, _| room.view.clone()) else { return };
        if self.lock.is_some() || self.room_of(number, kind).is_some() {
            let _ = room.update(cx, |_, window, _| window.remove_window());
            return;
        }
        cx.subscribe_in(&view, window, move |shell, _, ask, window, cx| {
            shell.room_says((number, kind), *ask, window, cx)
        })
        .detach();
        cx.observe(&view, |shell, view, cx| shell.room_changed(&view, cx)).detach();
        cx.observe_release(&view, move |shell, this, cx| {
            shell.rooms_note(cx);
            shell.rooms.all.borrow_mut().retain(|open| (open.number, open.kind) != (number, kind));
            // Behind the passcode it waits elsewhere, and without its account
            // it never comes back.
            let back = shell.lock.is_none() && shell.views().any(|view| view.read(cx).number == number);
            if let Some(place) = this.layout.spot().filter(|_| back) {
                shell.rooms.closed.push(Closed { number, kind, place });
                let more = shell.rooms.closed.len().saturating_sub(CLOSED);
                shell.rooms.closed.drain(..more);
            }
        })
        .detach();
        let settings = view.read(cx).layout.clone();
        self.rooms.all.borrow_mut().push(Open { number, kind, view: view.downgrade(), window: room, settings });
        if let Some(at) = self.rooms.unsent.iter().position(|(of, what, _)| (*of, *what) == (number, kind)) {
            let (.., unsent) = self.rooms.unsent.swap_remove(at);
            let _ = room.update(cx, |room, window, cx| room.view.update(cx, |this, cx| this.room_resume(unsent, window, cx)));
        }
        self.rooms_tell(cx);
        self.rooms_note(cx);
    }

    /// Those that are open, and those that will be again
    fn rooms_there(&self, cx: &App) -> Vec<Closed> {
        let spot = |open: &Open| {
            let place = open.view.upgrade()?.read(cx).layout.spot()?;
            Some(Closed { number: open.number, kind: open.kind, place })
        };
        let open: Vec<_> = self.rooms.all.borrow().iter().filter_map(spot).collect();
        let more = self.rooms.behind.iter().chain(&self.rooms.waiting).chain(&self.rooms.coming);
        let mut there = open;
        for closed in more {
            if !there.iter().any(|open| (open.number, open.kind) == (closed.number, closed.kind)) {
                there.push(closed.clone());
            }
        }
        there.truncate(SAVED);
        there
    }

    /// scheduleSave: a second after something has changed
    fn rooms_note(&mut self, cx: &mut Context<Self>) {
        if self.rooms.noting.is_some() {
            return;
        }
        self.rooms.noting = Some(cx.spawn(async move |shell, cx| {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let _ = shell.update(cx, |shell, cx| {
                shell.rooms.noting = None;
                shell.rooms_write(cx);
            });
        }));
    }

    fn rooms_write(&mut self, cx: &mut Context<Self>) {
        // Those of the last time have not even been read.
        if self.rooms.back == Back::Unknown {
            return;
        }
        let rooms = self.rooms_there(cx);
        self.view().update(cx, |this, _| {
            if this.layout.rooms != rooms {
                this.layout.rooms = rooms;
                this.layout.save();
            }
        });
    }

    /// writeNow: what was offered and not wanted is not offered again.
    pub fn rooms_quit(&mut self, cx: &mut Context<Self>) {
        if self.rooms.back == Back::Asks {
            self.rooms.waiting.clear();
        }
        self.rooms_write(cx);
    }

    /// maybeBeginRestore: opens the windows of the last time or asks whether
    /// to. Called when something has changed.
    pub fn rooms_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.rooms.back == Back::Over || self.lock.is_some() || !tray::is_visible(window) {
            return;
        }
        let before = self.rooms.back;
        let ready = |view: &Rustgram| view.login.is_none() && view.me != 0;
        let main = self.view();
        let main = main.read(cx);
        if self.rooms.back == Back::Unknown {
            if !ready(main) {
                return;
            }
            self.rooms.waiting = main.layout.rooms.clone();
            self.rooms.back = match (main.layout.rooms_asked, main.layout.rooms_come) {
                (true, true) => Back::Comes,
                (false, _) => Back::Asks,
                _ => Back::Over,
            };
        }
        // A chat was chosen instead.
        let chosen = main.selected.is_some_and(|id| main.chat(id).is_some());
        if self.rooms.back == Back::Over || self.rooms.back == Back::Asks && chosen {
            self.rooms.waiting.clear();
        }
        let known: Vec<u32> = self.views().filter(|view| ready(view.read(cx))).map(|view| view.read(cx).number).collect();
        let there: Vec<u32> = self.views().map(|view| view.read(cx).number).collect();
        self.rooms.waiting.retain(|closed| there.contains(&closed.number));
        if self.rooms.back == Back::Comes {
            for closed in self.rooms.waiting.extract_if(.., |closed| known.contains(&closed.number)).collect::<Vec<_>>() {
                self.room_back(closed, window, cx);
            }
        }
        if self.rooms.waiting.is_empty() {
            self.rooms.back = Back::Over;
        }
        if self.rooms.back != before {
            cx.notify();
        }
    }

    /// startStep: TDLib is asked for the chat of a window first.
    fn room_back(&mut self, closed: Closed, window: &mut Window, cx: &mut Context<Self>) {
        let Closed { number, kind, place } = closed.clone();
        // It has moved into the main window.
        if kind == Kind::Account && number == self.view().read(cx).number {
            return;
        }
        let Some(view) = self.views().find(|view| view.read(cx).number == number) else { return };
        let there = kind.chat().is_none_or(|id| view.read(cx).chat(id).is_some());
        let ask = view.read(cx).client().zip(kind.chat()).filter(|_| !there);
        self.rooms.coming.push(closed);
        cx.spawn_in(window, async move |shell, cx| {
            let there = match ask {
                Some((client, id)) => functions::get_chat(id, client).await.is_ok(),
                None => there,
            };
            let _ = shell.update_in(cx, |shell, window, cx| match there {
                true => shell.room_open(number, (kind, 0), Some(place), window, cx),
                false => {
                    shell.rooms.coming.retain(|closed| (closed.number, closed.kind) != (number, kind));
                    let words = t("lng_restore_windows_unavailable");
                    shell.view().update(cx, |this, cx| this.notify_user(words.into(), cx));
                }
            });
        })
        .detach();
    }

    /// What was chosen in the offer: whether they open, and whether that is so
    /// from now on
    fn rooms_choose(&mut self, open: bool, always: Option<bool>, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(always) = always {
            self.view().update(cx, |this, cx| {
                (this.layout.rooms_asked, this.layout.rooms_come) = (true, always);
                this.layout.save();
                let words = if always { "lng_restore_windows_enabled_toast" } else { "lng_restore_windows_disabled_toast" };
                this.notify_user(t(words).into(), cx);
            });
        }
        if open {
            self.rooms.back = Back::Comes;
            self.rooms_back(window, cx);
        } else {
            self.rooms.back = Back::Over;
            self.rooms.waiting.clear();
        }
        self.rooms_note(cx);
        cx.notify();
    }

    /// RestoreWindowsOffer: the card in the corner of the main window
    pub fn rooms_offer(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        // What lies over the chats lies over it too.
        if self.rooms.back != Back::Asks || self.view().read(cx).keys_covered(cx) {
            return None;
        }
        // dialogsUnconfirmedAuthButton
        let button = |id: &'static str, words: &'static str, [fg, over, bg, ripple]: [&'static str; 4]| {
            div()
                .id(id)
                .relative()
                .h(px(26.))
                .px(px(8.))
                .rounded(px(10.))
                .flex()
                .items_center()
                .cursor_pointer()
                .text_size(px(11.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(fg))
                .hover(|s| s.bg(c(bg)).text_color(c(over)))
                .child(anim::ripple_of("ripple", anim::Shape::Rounded(10.), ripple))
                .child(t(words))
        };
        let light = ["lightButtonFg", "lightButtonFgOver", "lightButtonBgOver", "lightButtonBgRipple"];
        let red = ["attentionButtonFg", "attentionButtonFgOver", "attentionButtonBgOver", "attentionButtonBgRipple"];
        let choose = |open, always| cx.listener(move |this: &mut Self, _: &ClickEvent, window, cx| this.rooms_choose(open, always, window, cx));
        let close = div()
            .id("rooms-close")
            .relative()
            .group("rooms-close")
            .w(px(28.))
            .h(px(29.))
            .flex()
            .items_center()
            .justify_center()
            .cursor_pointer()
            .child(anim::ripple_of("ripple", anim::Shape::Circle(14.), "windowBgOver"))
            .child(icon("dialogs_cancel_search", c("dialogsMenuIconFg"), scale))
            .on_click(choose(false, None));
        // PaintPillOutline
        let bg = c("dialogsBg");
        let edge = if bg.l >= 0.5 { gpui::black().opacity(20. / 255.) } else { gpui::white().opacity(20. / 255.) };
        let shadow = BoxShadow::new(px(0.), px(1.), c("windowShadowFg").opacity(0.09)).blur_radius(px(1.5));
        let card = div()
            .absolute()
            .top(px(TITLE + 10.)) // restoreWindowsOfferPosition
            .right(px(10.))
            .occlude()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .px(px(18. - 8.)) // the sides of the buttons stand out
            .pt(px(6.))
            .pb(px(8.))
            .rounded(px(22.)) // PillRadius
            .border_1()
            .border_color(edge)
            .bg(bg)
            .shadow(vec![shadow])
            .font_family(FONT)
            .text_color(c("windowFg"))
            .flex()
            .flex_col()
            .gap(px(2.)) // restoreWindowsOfferSkip
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .pl(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(t("lng_restore_windows_question"))
                    .child(close),
            )
            .child(
                div()
                    .flex()
                    .justify_between()
                    .gap(px(6.)) // restoreWindowsOfferButtonSkip
                    .child(button("rooms-always", "lng_restore_windows_always", light).on_click(choose(true, Some(true))))
                    .child(button("rooms-once", "lng_restore_windows_restore", light).on_click(choose(true, None)))
                    .child(button("rooms-never", "lng_restore_windows_never", red).on_click(choose(false, Some(false)))),
            );
        Some(anim::show("rooms-offer", anim::USUAL, card, |el, t| el.opacity(t)).into_any_element())
    }

    /// The other windows are told what they show of the accounts.
    pub fn rooms_tell(&mut self, cx: &mut Context<Self>) {
        if self.rooms.all.borrow().is_empty() {
            return;
        }
        let briefs: Vec<_> = self.views().map(|view| view.read(cx).brief()).collect();
        let views: Vec<_> = self.rooms.all.borrow().iter().filter_map(|open| open.view.upgrade()).collect();
        for view in views {
            if view.read(cx).windows.briefs != briefs {
                view.update(cx, |this, cx| {
                    this.windows.briefs = briefs.clone();
                    cx.notify();
                });
            }
        }
    }

    fn room_of(&self, number: u32, kind: Kind) -> Option<WindowHandle<Room>> {
        let all = self.rooms.all.borrow();
        all.iter().find(|open| (open.number, open.kind) == (number, kind)).map(|open| open.window)
    }

    /// nextInitialChildPosition: beside the window that is in front
    fn room_place(&mut self, kind: Kind, window: &Window, cx: &mut Context<Self>) -> [f32; 4] {
        let front = cx.active_window().and_then(|front| front.update(cx, |_, window, _| window.bounds()).ok());
        let origin = front.unwrap_or(window.bounds()).origin;
        let at = [origin.x.as_f32(), origin.y.as_f32()];
        let (from, last) = self.rooms.from;
        let near = (at[0] - from[0]).abs() < SKIP.0 && (at[1] - from[1]).abs() < SKIP.1;
        let next = if near && last > 0 { last.saturating_add(1) } else { 1 };
        self.rooms.from = (at, next);
        let (w, h) = kind.size();
        [at[0] + SKIP.0 * next as f32, at[1] + SKIP.1 * next as f32, w, h]
    }

    /// What such a window wants from the program
    fn room_says(&mut self, (number, kind): (u32, Kind), ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Ask::Gone => self.rooms_close(|open| (open.number, open.kind) == (number, kind), cx),
            // The page of another account is in the main window.
            Ask::Show(_) | Ask::Add => {
                tray::show(window, cx);
                self.on_ask(number, ask, window, cx);
            }
            Ask::Open { .. } | Ask::Move(..) | Ask::Lock | Ask::Restart | Ask::Window(..) | Ask::Reopen | Ask::CloseOthers => {
                self.on_ask(number, ask, window, cx)
            }
            // Only the main window has the menu with these.
            Ask::Ready | Ask::Leave | Ask::Call | Ask::LogOut(_) | Ask::ReadAll(_) => {}
        }
    }

    /// The window of an account comes to the front, if there is one.
    pub fn room_raise_account(&mut self, number: u32, cx: &mut Context<Self>) -> bool {
        let room = self.room_of(number, Kind::Account);
        room.is_some_and(|room| room.update(cx, |room, window, cx| room.raise(0, window, cx)).is_ok())
    }

    /// Does something in the window of an account.
    pub fn room_within(
        &mut self,
        number: u32,
        act: impl FnOnce(&mut Rustgram, &mut Window, &mut Context<Rustgram>),
        cx: &mut Context<Self>,
    ) {
        if let Some(room) = self.room_of(number, Kind::Account) {
            let _ = room.update(cx, |room, window, cx| room.view.update(cx, |this, cx| act(this, window, cx)));
        }
    }

    /// Shows a message in the window of its chat, if it has one.
    pub fn room_shows(&mut self, number: u32, chat: i64, message: i64, cx: &mut Context<Self>) -> bool {
        let account = (number != self.view().read(cx).number).then(|| self.room_of(number, Kind::Account)).flatten();
        let forum = self.room_of(number, Kind::Forum(chat));
        let Some(room) = self.room_of(number, Kind::Chat(chat)).or(forum).or(account) else { return false };
        room.update(cx, |room, window, cx| {
            room.view.update(cx, |this, cx| {
                this.close_viewer(window, cx);
                this.close_story(window, cx);
                this.section_forward();
                match message {
                    0 => this.open(chat, window, cx),
                    _ => this.show_message(chat, message, window, cx),
                }
                this.room_does(window, cx);
            });
            if !hidden::on() {
                window.activate_window();
            }
        })
        .is_ok()
    }

    /// Whether something is so in one of the other windows
    pub fn rooms_any(&self, so: impl Fn(&Rustgram) -> bool, cx: &App) -> bool {
        self.rooms.all.borrow().iter().filter_map(|open| open.view.upgrade()).any(|view| so(view.read(cx)))
    }

    pub fn rooms_close(&mut self, which: impl Fn(&Open) -> bool, cx: &mut Context<Self>) {
        let gone: Vec<_> = self.rooms.all.borrow().iter().filter(|open| which(open)).map(|open| open.window).collect();
        for room in gone {
            let _ = room.update(cx, |_, window, _| window.remove_window());
        }
    }

    /// Closes all of them as their crosses do: a recording is not lost, its
    /// window asks about it.
    pub fn rooms_close_asking(&mut self, cx: &mut Context<Self>) {
        let all: Vec<_> = self.rooms.all.borrow().iter().map(|open| open.window).collect();
        for room in all {
            let _ = room.update(cx, |room, window, cx| {
                let asks = room.view.update(cx, |view, cx| view.record_first(window, cx, |_, window, _| window.remove_window()));
                match asks {
                    false => window.remove_window(),
                    true if !hidden::on() => window.activate_window(),
                    true => {}
                }
            });
        }
    }

    /// Another account is in the main window, or this one is over: its chats
    /// have no windows any more. The window of the account itself stays.
    pub fn rooms_leave(&mut self, number: u32, over: bool, cx: &mut Context<Self>) {
        self.rooms_close(|open| open.number == number && (over || open.kind != Kind::Account), cx);
        if over {
            // Its number may be given to another account at the next start.
            let Rooms { closed, behind, waiting, coming, unsent, .. } = &mut self.rooms;
            for list in [closed, behind, waiting, coming] {
                list.retain(|closed| closed.number != number);
            }
            unsent.retain(|(of, ..)| *of != number);
        }
    }

    /// reopenLastClosedWindow
    pub fn room_reopen(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        while let Some(Closed { number, kind, place }) = self.rooms.closed.pop() {
            if self.room_of(number, kind).is_none() {
                return self.room_open(number, (kind, 0), Some(place), window, cx);
            }
        }
    }

    /// Behind the passcode there is no other window. They come back after it.
    pub fn rooms_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lock.is_some() {
            // Neither a picture nor a sound of it stays in front of the lock.
            for view in self.views().filter(|view| view.read(cx).pip_plays()).collect::<Vec<_>>() {
                view.update(cx, |view, cx| view.stop_playing(cx));
            }
            if self.view().read(cx).windows.viewer.is_some() {
                self.view().update(cx, |view, cx| view.close_viewer(window, cx));
            }
        }
        if self.lock.is_none() {
            for closed in std::mem::take(&mut self.rooms.behind) {
                self.rooms.coming.push(closed.clone());
                self.room_open(closed.number, (closed.kind, 0), Some(closed.place), window, cx);
            }
            self.rooms_back(window, cx);
        } else if !self.rooms.all.borrow().is_empty() {
            let waiting = std::mem::take(&mut self.rooms.waiting);
            self.rooms.behind = self.rooms_there(cx);
            (self.rooms.waiting, self.rooms.coming) = (waiting, Vec::new());
            for open in self.rooms.all.borrow().iter() {
                let unsent = open.view.upgrade().and_then(|view| view.update(cx, |this, cx| this.room_unsent(cx)));
                self.rooms.unsent.extend(unsent.map(|unsent| (open.number, open.kind, unsent)));
            }
            self.rooms_close(|_| true, cx);
        }
    }

    /// The settings were changed in such a window: they are those of the main
    /// one, which writes them down and tells the rest.
    fn room_changed(&mut self, view: &Entity<Rustgram>, cx: &mut Context<Self>) {
        self.rooms_note(cx);
        let layout = {
            let mut all = self.rooms.all.borrow_mut();
            let Some(open) = all.iter_mut().find(|open| open.view == *view) else { return };
            if !open.settings.follow(&view.read(cx).layout) {
                return;
            }
            open.settings.clone()
        };
        self.view().update(cx, |main, cx| {
            if main.layout.follow(&layout) {
                main.layout.save();
                cx.notify();
            }
        });
    }

    /// The main window has been drawn or changed: the others have its settings.
    pub fn rooms_follow(&mut self, cx: &mut Context<Self>) {
        if self.rooms.all.borrow().is_empty() {
            return;
        }
        let layout = self.view().read(cx).layout.clone();
        let changed: Vec<_> = {
            let mut all = self.rooms.all.borrow_mut();
            all.iter_mut().filter_map(|open| open.settings.follow(&layout).then(|| open.view.clone())).collect()
        };
        for view in changed {
            let _ = view.update(cx, |this, cx| {
                this.layout.follow(&layout);
                cx.notify();
            });
        }
    }
}

impl Rustgram {
    /// What is open here, as a window of its own would show it
    fn room_open_here(&self) -> Option<Kind> {
        Kind::of(self.selected?, self.thread.as_ref())
    }

    /// Whether such a window shows what it is for, so that no way leads back
    pub fn room_at_home(&self) -> bool {
        self.windows.is_alone() && self.room_open_here() == self.windows.kind || self.room_of_media()
    }

    /// Whether the window has nothing but shared media
    pub fn room_of_media(&self) -> bool {
        matches!(self.windows.kind, Some(Kind::Media(..)))
    }

    /// showInNewWindow: what is open here moves to a window of its own.
    pub fn room_ask(&mut self, kind: Kind, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_menu = None;
        if self.room_open_here() == Some(kind) && !self.windows.is_alone() {
            let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| this.room_ask(kind, window, cx);
            if self.record_first(window, cx, again) {
                return;
            }
            self.leave_chat(cx);
        }
        cx.emit(Ask::Window(self.number, kind, 0));
        cx.notify();
    }

    /// Whether the list of the window is this one, so that it has no way back
    pub fn room_lists(&self, kind: Kind) -> bool {
        self.windows.kind == Some(kind)
    }

    /// The window of a chat, or of its topics
    pub fn room_ask_chat(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        // One with tabs is a chat with its topics beside it.
        let forum = self.chat(id).is_some_and(|chat| chat.forum) && !self.forums.tabs.chats.contains(&id);
        self.room_ask(if forum { Kind::Forum(id) } else { Kind::Chat(id) }, window, cx);
    }

    /// showHistoryInDifferentWindow: a chat that has a window of its own is
    /// shown there, and a window for one chat leaves the others to the main
    /// one. Returns whether the chat opens elsewhere.
    pub fn room_elsewhere(&mut self, id: i64, thread: Option<&Thread>, cx: &mut Context<Self>) -> bool {
        // Comments belong to the window of their channel.
        self.room_kind_elsewhere(id, thread.map_or(id, |thread| thread.channel), Kind::of(id, thread), cx)
    }

    /// The same for the topics of a group
    pub fn room_forum_elsewhere(&mut self, id: i64, cx: &mut Context<Self>) -> bool {
        self.room_kind_elsewhere(id, id, Some(Kind::Forum(id)), cx)
    }

    fn room_kind_elsewhere(&mut self, id: i64, channel: i64, kind: Option<Kind>, cx: &mut Context<Self>) -> bool {
        if kind.is_some() && kind == self.windows.kind {
            return false;
        }
        let theirs = {
            let all = self.windows.all.borrow();
            kind.is_some_and(|kind| all.iter().any(|open| (open.number, open.kind) == (self.number, kind)))
        };
        let foreign = match self.windows.kind {
            // There is no place for a list of topics.
            Some(Kind::Chat(_) | Kind::Topic(..) | Kind::Saved(_)) if matches!(kind, Some(Kind::Forum(_))) => true,
            Some(Kind::Media(..)) => true,
            Some(Kind::Chat(own) | Kind::Topic(own, _)) => own != id && own != channel,
            Some(Kind::Saved(_)) => id != self.me,
            _ => false,
        };
        if !theirs && !foreign {
            return false;
        }
        self.windows.passed = Some(0);
        // Whoever has opened the chat may go to a message in it right after.
        let view = cx.entity().downgrade();
        cx.defer(move |cx| {
            let _ = view.update(cx, |this, cx| {
                let message = this.windows.passed.take().unwrap_or(0);
                cx.emit(match kind.filter(|_| theirs) {
                    Some(kind) => Ask::Window(this.number, kind, message),
                    None => Ask::Open { chat: id, message },
                });
            });
        });
        true
    }

    /// Whether the message to go to is in a chat that opens elsewhere
    pub fn room_jumps(&mut self, message: i64) -> bool {
        let passed = self.windows.passed.as_mut();
        passed.map(|passed| *passed = message).is_some()
    }

    /// Does something in the chat that was just told to open, wherever it does.
    pub fn room_then(&mut self, act: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static, window: &mut Window, cx: &mut Context<Self>) {
        match self.windows.passed {
            Some(_) => THEN.set(Some((self.number, Box::new(act)))),
            None => act(self, window, cx),
        }
    }

    /// A chat has opened here for another window: what was to be done there is done.
    pub fn room_does(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.put_carried(cx);
        if let Some((_, act)) = THEN.take().filter(|(number, _)| *number == self.number) {
            act(self, window, cx);
        }
    }

    /// What a window for one chat has that is not sent yet. The draft is
    /// saved by itself.
    fn room_unsent(&mut self, cx: &mut Context<Self>) -> Option<Unsent> {
        if !self.windows.is_alone() || self.story.is_some() {
            return None;
        }
        let edit = self.editing.clone().map(|message| (message, self.composer.read(cx).written()));
        let photos = std::mem::take(&mut self.photos);
        (edit.is_some() || !photos.is_empty()).then(|| Unsent {
            photos,
            how: (self.as_files, self.veil, std::mem::take(&mut self.stars.price)),
            caption: self.caption.read(cx).written(),
            edit,
        })
    }

    fn room_resume(&mut self, unsent: Unsent, window: &mut Window, cx: &mut Context<Self>) {
        let Unsent { photos, how, caption, edit } = unsent;
        if let Some((message, text)) = edit {
            self.start_edit(message, &text, window, cx);
        }
        if !photos.is_empty() {
            self.photos = photos;
            (self.as_files, self.veil, self.stars.price) = how;
            // It could be sold there; what Telegram says of the chat comes later.
            self.stars.sells.extend(self.selected.filter(|_| how.2 > 0));
            self.caption.update(cx, |field, cx| field.put(&caption, cx));
            window.focus(&self.caption.read(cx).focus_handle(cx), cx);
        }
        cx.notify();
    }

    /// Shows what the window is for: showByInitialId
    pub fn room_show(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.login = None;
        self.windows.shown = true;
        match self.windows.kind {
            None | Some(Kind::Account) => {}
            Some(Kind::Archive) => self.folder = ARCHIVE,
            Some(Kind::Forum(id)) => self.open_forum(id, window, cx),
            Some(Kind::Chat(id)) => self.open_whole(id, window, cx),
            Some(Kind::Topic(chat, id)) => self.open_topic(chat, id, 0, window, cx),
            Some(Kind::Saved(id)) => {
                let demo = self.td.is_none();
                let thread = Thread {
                    chat: self.me,
                    root: id,
                    roots: Vec::new(),
                    channel: self.me,
                    post: 0,
                    count: 0,
                    topic: None,
                    saved: true,
                    direct: false,
                    start: if demo { 0 } else { i64::MAX },
                    end: i64::MAX,
                    complete: demo,
                    loading: false,
                };
                self.enter_thread(thread, window, cx);
                self.load_thread(0, cx);
            }
            // The chat itself is not opened: nothing in it becomes read.
            Some(Kind::Media(chat, topic, section)) => {
                self.open_profile_of(chat, topic, cx);
                self.open_section(section, cx);
            }
        }
        match std::mem::take(&mut self.windows.first) {
            0 => {}
            message => self.jump_to(message, cx),
        }
        cx.notify();
    }

    /// Keeps the window at what it is for. Called with every frame.
    pub fn room_step(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(kind) = self.windows.kind.filter(|_| self.windows.shown) else { return };
        match kind {
            Kind::Archive => self.folder = ARCHIVE,
            Kind::Forum(id) => self.forums.open = self.forums.open.or(Some(id)),
            _ => {}
        }
        if matches!(kind, Kind::Archive | Kind::Forum(_)) {
            // ponytail: without the other folders their tabs are not drawn, but
            // they are missing in «Add to folder» of such a window too.
            self.folders.retain(|folder| folder.id == ALL);
        }
        // closeCurrent: with its chat the window goes too.
        let gone = match kind {
            Kind::Forum(id) | Kind::Media(id, ..) => self.chat(id).is_none(),
            _ => self.windows.is_alone() && self.selected.is_none(),
        };
        if gone {
            cx.defer_in(window, |_, window, _| window.remove_window());
        }
    }

    /// The cross of such a window: whether it may close now. What lies over
    /// the chat goes first, as in the main one.
    pub fn room_cross(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.viewer_covers() || self.story.is_some() {
            self.close_viewer(window, cx);
            self.close_story(window, cx);
            return false;
        }
        !self.record_first(window, cx, |_, window, _| window.remove_window())
    }

    /// The window is gone: the draft is saved, the chat is closed, and nothing
    /// is heard. The pages that bots have opened from it go with it.
    fn room_end(&mut self, cx: &mut Context<Self>) {
        self.viewer_window_close(cx);
        self.close_all_web(cx);
        self.stop_playing(cx);
        self.play_nothing_later();
        (self.shown, self.active) = (false, false);
        self.switch(None, None, cx);
        // Stories that are not published yet
        let tales = std::mem::take(&mut self.tales);
        let main = self.windows.mains.borrow().iter().find(|(number, _)| *number == self.number).and_then(|(_, view)| view.upgrade());
        if let Some(main) = main {
            main.update(cx, |main, _| main.tales.inherit(tales));
        }
    }

    /// Under which name the wallpaper of this window is made: each has its own size
    pub fn room_wall(&self) -> gpui::SharedString {
        self.windows.kind.map_or("chat".into(), |kind| format!("chat-{}-{kind:?}", self.number).into())
    }

    /// Whether another window with this account shows a chat
    pub fn room_shares(&self, id: i64, cx: &Context<Self>) -> bool {
        self.room_others(cx).iter().any(|view| {
            let view = view.read(cx);
            view.number == self.number && view.selected == Some(id)
        })
    }

    /// All the other windows
    pub fn room_others(&self, cx: &Context<Self>) -> Vec<Entity<Self>> {
        let rooms: Vec<_> = self.windows.all.borrow().iter().map(|open| open.view.clone()).collect();
        let mains = if self.windows.kind.is_some() { &self.windows.mains } else { &self.peers };
        let mains = mains.borrow().iter().map(|(_, view)| view.clone()).collect::<Vec<_>>();
        let own = cx.entity_id();
        rooms.into_iter().chain(mains).filter(|view| view.entity_id() != own).filter_map(|view| view.upgrade()).collect()
    }

    /// Calls belong to the main window of the account. Returns whether this is
    /// another one, so that the main one does it.
    pub fn room_to_main(&self, act: impl FnOnce(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) -> bool {
        if self.windows.kind.is_none() {
            return false;
        }
        if let Some(main) = self.windows.main_of(self.number) {
            let _ = main.update(cx, |main, cx| {
                act(main, cx);
                cx.emit(Ask::Call);
            });
        }
        true
    }

    /// The same is done in all the other windows, but later: the one that has
    /// asked for it may still be busy.
    pub fn room_tell_others(&self, act: fn(&mut Self, &mut Context<Self>), cx: &mut Context<Self>) {
        let others = self.room_others(cx);
        cx.defer(move |cx| others.iter().for_each(|view| view.update(cx, act)));
    }

    /// Only one window plays: what is heard in the others stops.
    pub fn room_quiet_others(&self, cx: &mut Context<Self>) {
        for view in self.room_others(cx) {
            view.update(cx, |other, cx| other.stop_playing(cx));
        }
    }

    /// What this window does about an update. The main one notifies, takes
    /// calls and asks the user; the others only show what has changed.
    pub fn room_hears(&mut self, mut update: Update, cx: &mut Context<Self>) -> Option<Update> {
        if self.windows.kind.is_none() {
            if let Update::NotificationGroup(group) = &mut update {
                let chat = group.chat_id;
                group.added_notifications.retain(|added| {
                    let NotificationType::NewMessage(new) = &added.r#type else { return true };
                    let topic = if chat == self.me { 0 } else { requests::thread_of(&new.message.topic_id) };
                    let all = self.windows.all.borrow();
                    let mut mine = all.iter().filter(|open| open.number == self.number).filter_map(|open| open.view.upgrade());
                    !mine.any(|view| view.read(cx).sees(chat, topic))
                });
            }
            return Some(update);
        }
        match update {
            Update::AuthorizationState(state) => {
                if state.authorization_state != AuthorizationState::Ready {
                    cx.emit(Ask::Gone);
                }
                None
            }
            // The same number, but nothing is said about it
            Update::MessageUnreadReactions(u) => {
                let (chat_id, unread_reaction_count) = (u.chat_id, u.unread_reaction_count);
                Some(Update::ChatUnreadReactionCount(types::UpdateChatUnreadReactionCount { chat_id, unread_reaction_count }))
            }
            // The main window rings about it.
            Update::NewMessage(u) if matches!(u.message.content, MessageContent::MessageGroupCall(_)) => {
                if self.chat(u.message.chat_id).is_some_and(|chat| chat.loaded) {
                    self.insert(&u.message, cx);
                    self.refresh();
                }
                None
            }
            Update::NotificationGroup(_)
            | Update::Call(_)
            | Update::NewCallSignalingData(_)
            | Update::GroupCallVerificationState(_)
            | Update::NewGroupCallMessage(_)
            | Update::UnconfirmedSession(_)
            | Update::ServiceNotification(_)
            | Update::TermsOfService(_)
            | Update::SuggestedActions(_)
            | Update::FreezeState(_)
            | Update::SpeedLimitNotification(_) => None,
            update => Some(update),
        }
    }

    /// MainWindow::updateTitle
    fn room_title(&self) -> String {
        let layout = &self.layout;
        // TitleFromSeparateSharedMedia
        if let Some(Kind::Media(chat, topic, section)) = self.windows.kind {
            let topic = self.forums.topic(chat, topic).map(|topic| topic.name.clone());
            let name = topic.or_else(|| self.chat(chat).map(|chat| chat.title.clone()));
            let name = name.filter(|_| !layout.no_title_chat).map(|name| format!("{name} @ "));
            return name.unwrap_or_default() + section.title();
        }
        let chat = self.selected.filter(|_| !layout.no_title_chat).and_then(|id| self.chat(id));
        let topic = self.thread.as_ref().and_then(|thread| self.forums.topic(thread.chat, thread.topic?));
        let name = chat.map(|chat| match topic {
            Some(topic) => (topic.name.clone(), 0),
            None if chat.id == self.me => (t("lng_saved_messages").into(), chat.unread),
            None => (chat.title.clone(), chat.unread),
        });
        let briefs = &self.windows.briefs;
        let user = if briefs.len() > 1 && !layout.no_title_account { self.brief_name() } else { String::new() };
        let all = briefs.iter().map(|brief| brief.unread).sum();
        title(name, &user, if layout.no_title_count { 0 } else { all })
    }
}

fn title(chat: Option<(String, i32)>, user: &str, unread: u32) -> String {
    let added = if unread > 0 { format!(" ({unread})") } else { String::new() };
    let Some((name, own)) = chat else {
        return format!("{}{added}", if user.is_empty() { "Rustgram" } else { user });
    };
    let name = if own > 0 { format!("({own}) {name}") } else { name };
    match user {
        "" if added.is_empty() => name,
        "" => format!("{name} –{added}"),
        user => format!("{name} @ {user}{added}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_is_read_as_it_was_written() {
        let kinds = [Kind::Account, Kind::Archive, Kind::Forum(-7), Kind::Chat(5), Kind::Topic(-7, 3), Kind::Saved(9), Kind::Media(5, 0, Section::Files)];
        for kind in kinds {
            let closed = Closed { number: 2, kind, place: [-10., 20.5, 600., 450.] };
            assert_eq!(Closed::read(&closed.text()), Some(closed));
        }
        for wrong in ["", "1 2 3 4 5", "1 2 3 0 5 chat 5", "1 2 3 4 5 chat", "1 2 3 4 5 window 5", "1 NaN 3 4 5 account", "1 2 3 4 5 media 5 0 9"] {
            assert_eq!(Closed::read(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn a_window_is_named_after_its_chat() {
        let chat = |unread| Some(("Аня".to_string(), unread));
        assert_eq!(title(chat(0), "", 0), "Аня");
        assert_eq!(title(chat(2), "", 5), "(2) Аня – (5)");
        assert_eq!(title(chat(0), "Рабочий", 5), "Аня @ Рабочий (5)");
        assert_eq!(title(None, "", 0), "Rustgram");
    }
}
