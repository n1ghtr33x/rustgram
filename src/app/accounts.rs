//! Several accounts in one window. Each has its own `Rustgram` with everything
//! that belongs to it, and stays connected while another one is shown.

use crate::kit::lang::{say, t};
use crate::{
    kit::{boxes::Dialog, icons::icon},
    app::login::Login,
    app::notify::Toasts,
    telegram::{model::ALL, td},
    kit::theme::c,
    stories::post,
    ui::{Rustgram, avatar, badge, menu_item, popup},
};
use gpui::{
    AnyElement, Context, Entity, EventEmitter, Focusable, FontWeight, MouseButton, MouseDownEvent, Render, WeakEntity,
    Window, div, prelude::*, px,
};
use std::{cell::RefCell, fs, path::PathBuf, rc::Rc, time::Duration};
use tdlib_rs::functions;

/// More of them would only slow the computer down.
const MOST: usize = 5;

/// What an account wants from the window around it.
#[derive(Clone, Copy, Debug)]
pub enum Ask {
    /// The user has signed in.
    Ready,
    /// The session is over.
    Gone,
    Show(u32),
    /// The first one takes the place of the second in the list.
    Move(u32, u32),
    /// A notification was clicked, or a chat belongs to another window. Without
    /// a message it is zero.
    Open { chat: i64, message: i64 },
    /// Something of an account in a window of its own, and the message to go
    /// to there, or zero
    Window(u32, crate::app::rooms::Kind, i64),
    /// The window that was closed last comes back.
    Reopen,
    /// Only the main window stays.
    CloseOthers,
    Add,
    /// Away from the page for signing in
    Leave,
    /// The questions about an account that is not shown
    LogOut(u32),
    ReadAll(u32),
    /// Somebody calls.
    Call,
    /// The page that asks for the passcode
    Lock,
    /// The program starts anew, for a language that is written down already
    Restart,
}

impl EventEmitter<Ask> for Rustgram {}

/// The accounts of this computer by their numbers, and the one that is shown.
#[derive(Clone, Debug, PartialEq)]
struct List {
    numbers: Vec<u32>,
    shown: u32,
}

impl List {
    fn path() -> PathBuf {
        td::root().join("accounts.txt")
    }

    fn parse(text: &str) -> Self {
        let mut list = Self { numbers: Vec::new(), shown: 0 };
        for (name, value) in text.lines().filter_map(|line| line.split_once('=')) {
            let mut numbers = value.split_whitespace().filter_map(|n| n.parse().ok()).filter(|n| *n > 0);
            match name.trim() {
                "accounts" => {
                    for number in numbers {
                        if !list.numbers.contains(&number) {
                            list.numbers.push(number);
                        }
                    }
                }
                "shown" => list.shown = numbers.next_back().unwrap_or(0),
                _ => {}
            }
        }
        // Before there were several, the only one was the first.
        if list.numbers.is_empty() {
            list.numbers.push(1);
        }
        if !list.numbers.contains(&list.shown) {
            list.shown = list.numbers[0];
        }
        list
    }

    fn text(&self) -> String {
        let numbers: Vec<String> = self.numbers.iter().map(u32::to_string).collect();
        format!("accounts = {}\nshown = {}\n", numbers.join(" "), self.shown)
    }
}

/// Puts one number in the place of another, as AccountsList::Reorder does.
fn moved(mut numbers: Vec<u32>, number: u32, to: u32) -> Vec<u32> {
    let place = |number| numbers.iter().position(|other| *other == number);
    if let (Some(from), Some(to)) = (place(number), place(to)) {
        numbers.remove(from);
        numbers.insert(to, number);
    }
    numbers
}

/// An account that the mouse carries over the others
#[derive(Clone)]
struct Pulled(u32, String);

impl Render for Pulled {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(6.))
            .shadow(crate::kit::shadow::layer())
            .bg(c("windowBg"))
            .text_color(c("windowBoldFg"))
            .font_family(crate::ui::FONT)
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .child(crate::kit::emoji::text(&self.1))
    }
}

struct Account {
    number: u32,
    view: Entity<Rustgram>,
    /// Whether it has been signed in, now or earlier. Otherwise there is
    /// nothing to lose.
    kept: bool,
}

/// How an account looks in the list.
#[derive(Clone, PartialEq)]
pub struct Brief {
    pub number: u32,
    id: i64,
    name: String,
    photo: Option<PathBuf>,
    pub unread: u32,
    calls: bool,
}

/// All accounts by their numbers. They may look at each other even while the
/// window is busy.
pub type Peers = Rc<RefCell<Vec<(u32, WeakEntity<Rustgram>)>>>;

/// The window with all accounts.
pub struct Shell {
    accounts: Vec<Account>,
    shown: u32,
    /// The one that was shown before
    before: u32,
    /// The largest number given since the start; none is given twice.
    last: u32,
    toasts: Toasts,
    peers: Peers,
    /// The windows beside this one
    pub rooms: crate::app::rooms::Rooms,
    demo: bool,
    /// In front of everything while it is there
    pub lock: Option<crate::app::lock::Lock>,
}

impl Shell {
    pub fn new(demo: bool, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let list = match demo {
            true => List::parse(""),
            false => List::parse(&crate::app::layout::read_whole(&List::path()).unwrap_or_default()),
        };
        let mut shell = Self {
            accounts: Vec::new(),
            shown: 0,
            before: 0,
            last: 1,
            toasts: Toasts::default(),
            peers: Peers::default(),
            rooms: Default::default(),
            demo,
            lock: None,
        };
        for number in list.numbers {
            shell.insert(number, true, window, cx);
        }
        shell.show(list.shown, window, cx);
        cx.observe_window_bounds(window, |shell, window, cx| {
            shell.view().update(cx, |this, cx| this.on_moved(window, cx));
        })
        .detach();
        let weak = cx.weak_entity();
        window.on_window_should_close(cx, move |window, cx| {
            let view = weak.read_with(cx, |shell, _| shell.view());
            view.map_or(true, |view| view.update(cx, |this, cx| this.on_cross(window, cx)))
        });
        cx.on_app_quit(|shell, cx| {
            shell.rooms_quit(cx);
            async {}
        })
        .detach();
        crate::app::native::listen(window);
        // The passcode closes the other windows at once, drawn or not.
        cx.observe_in(&cx.entity(), window, |shell, _, window, cx| {
            crate::app::taskbar::cover(window);
            shell.rooms_lock(window, cx);
            for view in shell.views().cloned().collect::<Vec<_>>() {
                shell.call_window(&view, window, cx);
            }
        })
        .detach();
        shell
    }

    /// The account that is shown
    pub fn view(&self) -> Entity<Rustgram> {
        let shown = self.accounts.iter().find(|account| account.number == self.shown);
        shown.unwrap_or(&self.accounts[0]).view.clone()
    }

    pub fn others(&self, number: u32) -> impl Iterator<Item = &Entity<Rustgram>> {
        self.accounts.iter().filter(move |a| a.number != number).map(|account| &account.view)
    }

    pub fn views(&self) -> impl Iterator<Item = &Entity<Rustgram>> {
        self.others(0)
    }

    pub fn connect(&self, cx: &mut Context<Self>) {
        for account in &self.accounts {
            account.view.update(cx, |this, cx| this.connect(cx));
        }
    }

    fn insert(&mut self, number: u32, kept: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.last = self.last.max(number);
        let layout = self.accounts.first().map(|_| self.view().read(cx).layout.clone());
        let (peers, toasts, rooms) = (self.peers.clone(), self.toasts.clone(), self.rooms.all.clone());
        let view = cx.new(|cx| {
            let mut this = Rustgram::new(window, cx);
            (this.number, this.peers) = (number, peers);
            this.toaster.all = toasts;
            this.windows.all = rooms;
            this.active = false;
            if let Some(layout) = layout {
                this.layout = layout;
            }
            this
        });
        cx.subscribe_in(&view, window, move |shell, _, ask, window, cx| {
            shell.on_ask(number, *ask, window, cx)
        })
        .detach();
        // The settings of this computer are the same for all of them.
        let mut unread = (0, false);
        cx.observe_in(&view, window, move |shell, view, window, cx| {
            shell.call_window(&view, window, cx);
            // The button of the main menu tells of the other accounts.
            let now = view.read(cx).unread_sign();
            if std::mem::replace(&mut unread, now) != now && shell.shown != number {
                shell.view().update(cx, |_, cx| cx.notify());
            }
            if shell.shown == number {
                shell.rooms_follow(cx);
            }
            shell.rooms_tell(cx);
            shell.rooms_back(window, cx);
            if shell.shown != number || shell.accounts.len() < 2 {
                return;
            }
            let layout = view.read(cx).layout.clone();
            let other = |view: &&Entity<Rustgram>| view.read(cx).layout != layout;
            let changed: Vec<_> = shell.others(number).filter(other).cloned().collect();
            for view in changed {
                view.update(cx, |this, _| this.layout = layout.clone());
            }
        })
        .detach();
        self.peers.borrow_mut().push((number, view.downgrade()));
        self.accounts.push(Account { number, view, kept });
    }

    fn save(&self) {
        if self.demo {
            return;
        }
        let kept = self.accounts.iter().filter(|account| account.kept);
        let list = List { numbers: kept.map(|account| account.number).collect(), shown: self.shown };
        if !list.numbers.is_empty()
            && let Err(error) = crate::app::layout::write_whole(&List::path(), list.text())
        {
            eprintln!("accounts.txt: {error}");
        }
    }

    pub fn on_ask(&mut self, number: u32, ask: Ask, window: &mut Window, cx: &mut Context<Self>) {
        // It may have been removed meanwhile.
        let Some(at) = self.accounts.iter().position(|account| account.number == number) else {
            return;
        };
        if self.lock.is_some() {
            match ask {
                Ask::Open { .. } => return crate::app::tray::show(window, cx),
                Ask::Show(_) | Ask::Move(..) | Ask::Add | Ask::Call | Ask::Lock | Ask::Restart => return,
                Ask::LogOut(_) | Ask::ReadAll(_) => return,
                Ask::Window(..) | Ask::Reopen | Ask::CloseOthers => return,
                Ask::Ready | Ask::Gone | Ask::Leave => {}
            }
        }
        match ask {
            Ask::Lock => self.lock(window, cx),
            Ask::Restart => self.view().update(cx, |this, cx| {
                // It may be another window that wants it.
                if this.quit_for(true, window, cx) {
                    crate::app::tray::show(window, cx);
                }
            }),
            Ask::Ready => self.signed_in(at, window, cx),
            Ask::Gone => self.gone(at, window, cx),
            Ask::Show(number) => drop(self.may_show(number, window, cx)),
            Ask::Move(number, to) => {
                let numbers = self.accounts.iter().map(|account| account.number).collect();
                let numbers = moved(numbers, number, to);
                let place = |number: u32| numbers.iter().position(|other| *other == number);
                self.accounts.sort_by_key(|account| place(account.number));
                self.peers.borrow_mut().sort_by_key(|(number, _)| place(*number));
                self.save();
                self.view().update(cx, |_, cx| cx.notify());
            }
            Ask::Open { chat, message } if self.room_shows(number, chat, message, cx) => {}
            Ask::Open { chat, message } => {
                crate::app::tray::show(window, cx);
                if self.may_show(number, window, cx) {
                    self.accounts[at].view.update(cx, |this, cx| {
                        this.close_viewer(window, cx);
                        this.close_story(window, cx);
                        this.section_forward();
                        match message {
                            0 => this.open(chat, window, cx),
                            _ => this.show_message(chat, message, window, cx),
                        }
                        this.room_does(window, cx);
                    });
                }
            }
            Ask::Window(number, kind, message) => self.room_open(number, (kind, message), None, window, cx),
            Ask::Reopen => self.room_reopen(window, cx),
            Ask::CloseOthers => self.rooms_close_asking(cx),
            Ask::Add => self.add(window, cx),
            Ask::LogOut(number) => {
                self.ask_within(number, |this, window, cx| this.ask(Dialog::LogOut, window, cx), window, cx)
            }
            Ask::ReadAll(number) => {
                self.ask_within(number, |this, window, cx| this.ask_read_all(ALL, window, cx), window, cx)
            }
            Ask::Leave => self.leave(at, window, cx),
            // A call has a window of its own, whatever account it is for.
            Ask::Call if self.accounts[at].view.read(cx).call.is_some() => {}
            Ask::Call => drop(self.may_show(number, window, cx)),
        }
    }

    /// Asks about an account where the question is seen: in the window that it
    /// has of its own, or here once it is shown. Otherwise it is not asked.
    fn ask_within(
        &mut self,
        number: u32,
        ask: impl FnOnce(&mut Rustgram, &mut Window, &mut Context<Rustgram>),
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if number != self.shown && self.room_raise_account(number, cx) {
            self.room_within(number, ask, cx);
        } else if self.may_show(number, window, cx) {
            self.view().update(cx, |this, cx| ask(this, window, cx));
        }
    }

    /// Shows an account unless something would be lost.
    fn may_show(&mut self, number: u32, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // showAccount: one that has a window of its own is shown there. But an
        // invitation to a group call is answered in the main one.
        let invited = self.accounts.iter().any(|a| a.number == number && a.view.read(cx).invited.is_some());
        if number != self.shown && !invited && self.room_raise_account(number, cx) {
            return false;
        }
        if number != self.shown {
            let name = self.accounts.iter().find(|account| account.number == number);
            let name = name.map(|account| account.view.read(cx).brief_name()).unwrap_or_default();
            // The windows of its chats go with it.
            let shown = self.shown;
            let there = self.rooms_any(|view| view.number == shown && view.recordings.current.is_some(), cx);
            let refused = self.view().update(cx, |this, cx| {
                let records = there || this.recordings.current.is_some();
                if records {
                    let text = say("own_finish_the_recording_first", &[("name", &name)]);
                    this.notify_user(text, cx);
                }
                records
            });
            if refused {
                return false;
            }
        }
        self.show(number, window, cx);
        true
    }

    fn show(&mut self, number: u32, window: &mut Window, cx: &mut Context<Self>) {
        if number == self.shown || !self.accounts.iter().any(|a| a.number == number) {
            return;
        }
        if self.accounts.iter().any(|account| account.number == self.shown) {
            let layout = self.view().update(cx, |this, cx| {
                this.step_back(window, cx);
                this.layout.clone()
            });
            self.rooms_leave(self.shown, false, cx);
            self.before = self.shown;
            self.shown = number;
            self.view().update(cx, |this, _| this.layout = layout);
        } else {
            self.shown = number;
        }
        self.bring(window, cx);
        self.save();
        cx.notify();
    }

    /// The shown account hears and sees the user again.
    pub fn bring(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.lock.is_some() {
            return;
        }
        self.view().update(cx, |this, cx| {
            this.shown = true;
            this.set_active(window.is_window_active(), cx);
            let boxes = this.settings.is_some() || this.dialog.is_some();
            let field = this.login.is_none() && this.selected.is_some() && !boxes;
            let field = field.then(|| match this.photos.is_empty() {
                true => this.composer.focus_handle(cx),
                false => this.caption.focus_handle(cx),
            });
            // What is over the chat hears the keys, and not the field under it.
            let focus = this.editor_focus(cx).or(field).unwrap_or(this.root_focus.clone());
            window.focus(&focus, cx);
            cx.notify();
        });
    }

    /// Another account in place of the one that goes away.
    fn show_other(&mut self, number: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown != number {
            return;
        }
        let others = || self.accounts.iter().filter(|account| account.number != number);
        let next = others().find(|account| account.number == self.before).or(others().next());
        if let Some(next) = next.map(|account| account.number) {
            self.view().update(cx, |this, cx| this.cancel_recording(cx));
            self.show(next, window, cx);
        }
    }

    fn remove(&mut self, number: u32, cx: &mut Context<Self>) {
        self.toasts.forget(number, cx);
        self.rooms_leave(number, true, cx);
        self.peers.borrow_mut().retain(|(other, _)| *other != number);
        self.accounts.retain(|account| account.number != number);
        self.save();
        cx.notify();
    }

    /// A page for signing in to one more account.
    fn add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.accounts.len() >= MOST {
            return;
        }
        // An earlier account may have left its folder.
        let number = (self.last + 1..).find(|n| self.demo || !td::folder(*n).exists());
        let number = number.unwrap_or(self.last + 1);
        if !self.demo
            && let Err(error) = fs::create_dir_all(td::folder(number))
        {
            let text = say("own_could_not_create_the", &[("error", &error)]);
            self.view().update(cx, |this, cx| this.notify_user(text, cx));
            return;
        }
        self.insert(number, false, window, cx);
        if !self.may_show(number, window, cx) {
            self.drop_new(number, cx);
            return;
        }
        let demo = self.demo;
        self.view().update(cx, |this, cx| match demo {
            true => this.login = Some(Login::Qr("tg://login?token=primer".into())),
            false => this.connect(cx),
        });
    }

    fn signed_in(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Account { number, view, kept } = &self.accounts[at];
        let (number, view) = (*number, view.clone());
        if *kept {
            return;
        }
        let me = view.read(cx).me;
        let same = self.accounts.iter().find(|account| {
            account.number != number && me != 0 && account.view.read(cx).me == me
        });
        let Some(same) = same.map(|account| account.number) else {
            self.accounts[at].kept = true;
            self.save();
            cx.notify();
            return;
        };
        // The new session is not needed; its folder is emptied by TDLib.
        if let Some(client) = view.read(cx).td.as_ref().map(|td| td.client) {
            cx.spawn(async move |_, _| drop(functions::log_out(client).await)).detach();
        }
        self.show(same, window, cx);
        self.remove(number, cx);
        self.view().update(cx, |this, cx| {
            this.notify_user(t("own_this_account_is_already").into(), cx);
        });
    }

    fn gone(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.accounts[at].number;
        // Whoever gets this number next has not asked for silence.
        self.view().update(cx, |this, cx| {
            if this.layout.quiet_accounts.contains(&number) {
                this.change_layout(|layout| layout.quiet_accounts.retain(|other| *other != number), cx);
            }
        });
        if self.accounts.len() > 1 {
            self.show_other(number, window, cx);
            self.remove(number, cx);
            return;
        }
        // The last one makes room for the next user.
        let old = self.accounts.remove(at);
        self.rooms_leave(number, true, cx);
        self.peers.borrow_mut().clear();
        self.toasts.forget(number, cx);
        self.insert(number, true, window, cx);
        self.shown = 0;
        self.show(number, window, cx);
        let view = self.view();
        view.update(cx, |this, cx| {
            this.layout = old.view.read(cx).layout.clone();
            this.connect(cx);
        });
    }

    fn leave(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Account { number, kept, .. } = self.accounts[at];
        if self.accounts.len() < 2 {
            return;
        }
        self.show_other(number, window, cx);
        if !kept {
            self.drop_new(number, cx);
        }
    }

    /// Forgets an account nobody has signed in to, with its folder. The folder
    /// was made by `add` in this very run.
    fn drop_new(&mut self, number: u32, cx: &mut Context<Self>) {
        let Some(at) = self.accounts.iter().position(|a| a.number == number && !a.kept) else {
            return;
        };
        let client = self.accounts[at].view.read(cx).td.as_ref().map(|td| td.client);
        self.remove(number, cx);
        if self.demo || number < 2 {
            return;
        }
        let folder = td::folder(number);
        cx.spawn(async move |_, cx| {
            if let Some(client) = client {
                let _ = functions::close(client).await;
            }
            // TDLib needs a moment to let the files go.
            for _ in 0..40 {
                cx.background_executor().timer(Duration::from_millis(500)).await;
                if !folder.exists() || fs::remove_dir_all(&folder).is_ok() {
                    break;
                }
            }
        })
        .detach();
    }

    /// One more account with made-up chats, for `--accounts`.
    pub fn add_demo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.insert(self.last + 1, true, window, cx);
        let Some(view) = self.accounts.last().map(|account| account.view.clone()) else { return };
        view.update(cx, |this, cx| {
            this.show_demo(None, window, cx);
            this.chats.retain(|chat| [13, 55, 101].contains(&chat.id));
            this.selected = this.chats.first().map(|chat| chat.id);
            if let Some(mut person) = this.people.remove(&this.me) {
                person.name = "Рабочий".into();
                this.me = 5;
                this.people.insert(this.me, person);
            }
            this.stories.clear();
            this.rebuild();
        });
        let view = self.view();
        window.focus(&view.read(cx).composer.focus_handle(cx), cx);
    }
}

impl Render for Shell {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::kit::scale::keep(window, cx);
        crate::app::native::keep_frame(window, cx);
        match self.lock_page(window, cx) {
            Some(page) => page,
            None => div().size_full().relative().child(self.view()).children(self.rooms_offer(window.scale_factor(), cx)),
        }
    }
}

impl Rustgram {
    pub fn brief_name(&self) -> String {
        let name = self.people.get(&self.me).map(|person| person.name.clone());
        name.filter(|name| !name.is_empty()).unwrap_or_else(|| t("own_new_account").into())
    }

    pub fn brief(&self) -> Brief {
        let person = self.people.get(&self.me);
        Brief {
            number: self.number,
            id: self.me,
            name: self.brief_name(),
            photo: person.and_then(|person| self.files.get(&person.photo)).cloned(),
            unread: self.unread_chats(),
            calls: self.in_call(),
        }
    }

    /// Another account comes in front.
    pub fn step_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.theme_trial_over(window, cx);
        self.folders_drop(cx);
        self.close_viewer(window, cx);
        // The boxes over a story go with it, unless something is written there.
        let written = match &self.dialog {
            Some(Dialog::Story(post)) => matches!(post.task, post::Task::New(_) | post::Task::Edit { .. }),
            Some(Dialog::Forward { .. }) => true,
            _ => false,
        };
        if self.story.is_some() && !written {
            self.editor_forget();
            self.drop_boxes();
        }
        self.close_story(window, cx);
        self.stop_playing(cx);
        self.play_nothing_later();
        self.dust_forget(cx);
        self.drawer = false;
        self.panel_away(cx);
        (self.menu, self.chat_menu, self.folder_menu) = (None, None, None);
        (self.account_menu, self.business.bars.menu) = (None, None);
        (self.member_menu, self.send_menu, self.profile_menu) = (None, None, None);
        self.filter_menu = None;
        self.sections.leave(window);
        self.forget_media_box();
        // They listen to the microphone and look through the camera.
        if matches!(self.dialog, Some(Dialog::Devices | Dialog::FaceCamera)) {
            self.drop_boxes();
        }
        self.star_leave(cx);
        // Nothing of it fades when it comes back, least of all as it looks in another account.
        self.ghosts = Default::default();
        crate::kit::anim::looks_forget(window);
        self.shown = false;
        self.set_active(false, cx);
    }

    /// Whether the window shows this account and no passcode is asked for. An
    /// answer that comes at another time leaves the focus where it is.
    pub fn is_in_front(&self) -> bool {
        self.shown && !crate::app::lock::on()
    }

    fn other_accounts(&self) -> Vec<Entity<Rustgram>> {
        let peers = self.peers.borrow();
        let others = peers.iter().filter(|(number, _)| *number != self.number);
        others.filter_map(|(_, view)| view.upgrade()).collect()
    }

    pub fn has_neighbours(&self) -> bool {
        self.peers.borrow().len() > 1
    }

    /// The users of the other accounts
    pub fn other_users(&self, cx: &gpui::App) -> Vec<i64> {
        let others = self.other_accounts();
        others.iter().map(|view| view.read(cx).me).filter(|me| *me != 0).collect()
    }

    /// Whether another account has a call.
    pub fn others_call(&self, cx: &gpui::App) -> bool {
        self.other_accounts().iter().any(|view| view.read(cx).in_call())
    }

    /// SetupAccountsWrap: the menu of the right button
    fn account_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let (number, at) = self.account_menu?;
        let own = number == self.number;
        // A window beside the main one only knows how the others look.
        let view = self.other_accounts().into_iter().find(|view| view.read(cx).number == number);
        let phone_of = |this: &Self| this.people.get(&this.me).map(|me| me.phone.clone()).filter(|phone| !phone.is_empty());
        let phone = if own { phone_of(self) } else { view.as_ref().and_then(|view| phone_of(view.read(cx))) };
        let quiet = self.layout.quiet_accounts.contains(&number);
        let shut = |this: &mut Self| (this.account_menu, this.drawer) = (None, false);
        let mut items = Vec::new();
        if !own {
            let label = t("lng_context_new_window");
            items.push(menu_item("account-window", "menu_new_window", label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    shut(this);
                    cx.emit(Ask::Window(number, crate::app::rooms::Kind::Account, 0));
                    cx.notify();
                },
            )));
        }
        let (sign, label) = match quiet {
            true => ("menu_unmute", t("lng_enable_notifications_from_tray")),
            false => ("menu_mute", t("lng_disable_notifications_from_tray")),
        };
        items.push(menu_item("account-quiet", sign, label, scale).on_click(cx.listener(move |this, _, _, cx| {
            this.account_menu = None;
            this.change_layout(
                |layout| match quiet {
                    true => layout.quiet_accounts.retain(|other| *other != number),
                    false => layout.quiet_accounts.push(number),
                },
                cx,
            );
        })));
        if let Some(phone) = phone {
            let label = t("lng_profile_copy_phone");
            items.push(menu_item("account-phone", "menu_copy", label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    this.account_menu = None;
                    this.copy_text(format!("+{phone}"), cx);
                    cx.notify();
                },
            )));
        }
        if !own {
            let label = t("lng_menu_activate");
            items.push(menu_item("account-show", "menu_profile", label, scale).on_click(cx.listener(
                move |this, _, _, cx| {
                    shut(this);
                    cx.emit(Ask::Show(number));
                    cx.notify();
                },
            )));
        }
        if own || view.is_some() {
            let (label, view) = (t("lng_context_mark_read_all"), view.clone());
            items.push(menu_item("account-read", "menu_read", label, scale).on_click(cx.listener(
                move |this, _, window, cx| {
                    shut(this);
                    match &view {
                        None => this.ask_read_all(ALL, window, cx),
                        Some(view) if view.read(cx).asks_to_read_all(ALL) => cx.emit(Ask::ReadAll(number)),
                        Some(view) => view.update(cx, |that, cx| that.ask_read_all(ALL, window, cx)),
                    }
                    cx.notify();
                },
            )));
        }
        if view.is_some() {
            let label = t("lng_settings_logout");
            let item = menu_item("account-leave", "menu_leave", label, scale).text_color(c("attentionButtonFg"));
            items.push(item.on_click(cx.listener(move |this, _, _, cx| {
                shut(this);
                cx.emit(Ask::LogOut(number));
                cx.notify();
            })));
        }
        let close = cx.listener(|this, _: &MouseDownEvent, _, cx| {
            this.account_menu = None;
            cx.notify();
        });
        Some(popup(at, items, close))
    }

    /// The accounts in the main menu.
    pub fn account_rows(&self, scale: f32, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mut briefs: Vec<Brief> =
            self.other_accounts().iter().map(|view| view.read(cx).brief()).collect();
        // A window beside the main one has been told of them.
        briefs.extend(self.windows.briefs.iter().filter(|brief| brief.number != self.number).cloned());
        let room = briefs.len() + 1 < MOST;
        if !briefs.is_empty() {
            briefs.push(self.brief());
            // As the user has put them
            let peers = self.peers.borrow().iter().map(|(number, _)| *number).collect::<Vec<_>>();
            let told = self.windows.briefs.iter().map(|brief| brief.number).collect();
            let order = if self.windows.kind.is_some() { told } else { peers };
            briefs.sort_by_key(|brief| order.iter().position(|number| *number == brief.number));
        }
        let row = |id: (&'static str, u64)| {
            div()
                .id(id)
                .h(px(42.))
                .pl(px(18.))
                .pr(px(16.))
                .flex()
                .items_center()
                .gap(px(15.))
                .cursor_pointer()
                .hover(|s| s.bg(c("windowBgOver")))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("windowBoldFg"))
        };
        let mut rows: Vec<AnyElement> = briefs
            .into_iter()
            .map(|brief| {
                let own = brief.number == self.number;
                let number = brief.number;
                let count = (brief.unread > 0 && !own).then(|| {
                    badge(brief.unread.to_string(), c("dialogsUnreadBg"), c("dialogsUnreadFg"), 19.)
                        .px(px(5.))
                });
                row(("account", number as u64))
                    .on_drag(Pulled(number, brief.name.clone()), |pulled, _, _, cx| cx.new(|_| pulled.clone()))
                    .drag_over::<Pulled>(|el, _, _, _| el.bg(c("windowBgRipple")))
                    .on_drop(cx.listener(move |_, pulled: &Pulled, _, cx| cx.emit(Ask::Move(pulled.0, number))))
                    .on_mouse_down(
                        MouseButton::Right,
                        cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                            this.account_menu = Some((number, event.position));
                            cx.notify();
                        }),
                    )
                    .child(avatar(brief.id, &brief.name, brief.photo.as_ref(), 28.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().truncate().child(crate::kit::emoji::text(&brief.name)))
                            .when(brief.calls, |el| {
                                el.child(
                                    div()
                                        .text_size(px(12.))
                                        .line_height(px(14.))
                                        .font_weight(FontWeight::NORMAL)
                                        .text_color(c("windowActiveTextFg"))
                                        .child(t("own_a_call_is_in")),
                                )
                            }),
                    )
                    .children(count)
                    .when(own, |el| {
                        el.child(icon("poll_select_check", c("windowActiveTextFg"), scale))
                    })
                    .on_click(cx.listener(move |this, event: &gpui::ClickEvent, _, cx| {
                        this.drawer = false;
                        if event.modifiers().control {
                            cx.emit(Ask::Window(number, crate::app::rooms::Kind::Account, 0));
                        } else if !own {
                            cx.emit(Ask::Show(number));
                        }
                        cx.notify();
                    }))
                    .into_any_element()
            })
            .collect();
        if room {
            rows.push(
                row(("account-add", 0))
                    .pl(px(20.))
                    .gap(px(17.))
                    .child(icon("menu_add", c("menuIconFg"), scale))
                    .child(t("lng_menu_add_account"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.drawer = false;
                        cx.emit(Ask::Add);
                        cx.notify();
                    }))
                    .into_any_element(),
            );
        }
        rows.push(div().h(px(1.)).my(px(8.)).bg(c("shadowFg")).into_any_element());
        rows.extend(self.account_menu(scale, cx));
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_list_is_remembered() {
        let list = List { numbers: vec![1, 3], shown: 3 };
        assert_eq!(List::parse(&list.text()), list);
    }

    #[test]
    fn a_dragged_account_takes_the_place_of_another() {
        assert_eq!(moved(vec![1, 2, 3], 1, 3), [2, 3, 1]);
        assert_eq!(moved(vec![1, 2, 3], 3, 1), [3, 1, 2]);
        assert_eq!(moved(vec![1, 2, 3], 2, 2), [1, 2, 3]);
        assert_eq!(moved(vec![1, 2, 3], 7, 1), [1, 2, 3]);
    }

    #[test]
    fn a_broken_list_still_has_an_account() {
        let first = List { numbers: vec![1], shown: 1 };
        for text in ["", "accounts =", "accounts = x -2 0\nshown = 7", "мусор"] {
            assert_eq!(List::parse(text), first, "{text}");
        }
        let list = List::parse("shown = 9\naccounts = 2 2 4");
        assert_eq!(list, List { numbers: vec![2, 4], shown: 2 });
    }

    /// Nobody signs in here: both only say that they wait for their settings.
    #[test]
    fn two_connections_do_not_take_each_others_updates() {
        use futures::StreamExt;
        use tdlib_rs::enums::{AuthorizationState, Update};
        let clients = [tdlib_rs::create_client(), tdlib_rs::create_client()];
        let updates = clients.map(td::listen);
        futures::executor::block_on(async {
            for client in clients {
                functions::set_log_verbosity_level(1, client).await.unwrap();
            }
            for (client, mut updates) in clients.into_iter().zip(updates) {
                let waits = |update: &Update| {
                    matches!(update, Update::AuthorizationState(state)
                        if state.authorization_state == AuthorizationState::WaitTdlibParameters)
                };
                while !waits(&updates.next().await.unwrap()) {}
                functions::close(client).await.unwrap();
                let closed = |update: &Update| {
                    matches!(update, Update::AuthorizationState(state)
                        if state.authorization_state == AuthorizationState::Closed)
                };
                while !closed(&updates.next().await.unwrap()) {}
            }
        });
    }

    #[test]
    fn every_account_has_its_own_folder() {
        assert!(td::folder(1).ends_with("tdlib-data"));
        assert!(td::folder(2).ends_with("tdlib-data-2"));
    }
}
