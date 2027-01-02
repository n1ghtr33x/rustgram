//! The passcode of this computer: a page in front of all accounts. It keeps
//! others from looking at the chats. The bases on the disk are encrypted only
//! if the user wants that: `vault` has the key, and the passcode opens it.

use crate::kit::lang::{say, t, tf};
use crate::{
    settings::account::{Step, explain},
    app::accounts::Shell,
    app::{hello, hidden, safety::{GRACE, What}, vault},
    kit::anim,
    kit::field::field,
    kit::icons::icon,
    kit::input::{InputEvent, TextInput},
    kit::tooltip::tip,
    settings::window::{Wheel, choice, gap, head, note, plain_row, toggle},
    kit::theme::c,
    ui::{Rustgram, active_button, key_stop, title_bar},
    bots::webapp::Kind,
};
use gpui::{
    AnyElement, AsyncApp, Context, Div, Entity, Focusable, FontWeight, Window, div, prelude::*, px,
};
use pbkdf2::{pbkdf2_hmac_array, sha2::Sha256};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tdlib_rs::functions;

/// The same work as OWASP asks for, so that a stolen file says little.
const ROUNDS: u32 = 600_000;
/// Stands for the code while the settings could not be read. Nothing fits it.
pub const UNREAD: &str = "";
/// Minutes without a touch; zero means never.
const USUAL: u32 = 60;
/// kDefaultCustom of auto_lock_box.cpp
const FIRST: u32 = 10 * 60;
pub const WAITS: [(u32, &str); 5] =
    [(1, "own_1_minute"), (5, "own_5_minutes"), (60, "own_1_hour"), (300, "own_5_hours"), (0, "lng_local_storage_limit_never")];

/// These three are of the computer and not of an account: there is one
/// passcode, and the page for it is in front of all accounts and windows.
static LOCKED: AtomicBool = AtomicBool::new(false);
/// The passcode was entered since the start. Before that Windows Hello is not
/// asked: PasscodeLockWidget, `Core::App().domain().started()`
static ENTERED: AtomicBool = AtomicBool::new(false);
/// Windows Hello is set up here
static HELLO: AtomicBool = AtomicBool::new(false);

/// Whether nothing may be seen now, in notifications either.
pub fn on() -> bool {
    LOCKED.load(Ordering::Relaxed)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn work(code: &str, salt: &str) -> String {
    hex(&pbkdf2_hmac_array::<Sha256, 32>(code.as_bytes(), salt.as_bytes(), ROUNDS))
}

/// What is written down instead of the code
fn seal(code: &str) -> Option<String> {
    let mut salt = [0u8; 16];
    getrandom::fill(&mut salt).ok()?;
    let salt = hex(&salt);
    Some(format!("{salt}:{}", work(code, &salt)))
}

fn fits(code: &str, sealed: &str) -> bool {
    let Some((salt, right)) = sealed.split_once(':') else { return false };
    let tried = work(code, salt);
    // Always as long, wherever they differ
    tried.len() == right.len()
        && tried.bytes().zip(right.bytes()).fold(0, |all, (a, b)| all | (a ^ b)) == 0
}

/// How long to wait after so many wrong codes
fn pause(wrong: u32) -> Duration {
    match wrong {
        0..3 => Duration::ZERO,
        _ => Duration::from_secs((5 << (wrong - 3).min(5)).min(120)),
    }
}

/// How long nobody has touched the computer
fn idle() -> Duration {
    use windows::Win32::{
        System::SystemInformation::GetTickCount,
        UI::Input::KeyboardAndMouse::{GetLastInputInfo, LASTINPUTINFO},
    };
    let mut last = LASTINPUTINFO { cbSize: size_of::<LASTINPUTINFO>() as u32, dwTime: 0 };
    // SAFETY: the size is that of the structure.
    let ticks = unsafe {
        if !GetLastInputInfo(&mut last).as_bool() {
            return Duration::ZERO;
        }
        GetTickCount().wrapping_sub(last.dwTime)
    };
    Duration::from_millis(ticks.into())
}

/// What Windows Hello is on the page
#[derive(Clone, Copy, Debug, PartialEq)]
enum Hello {
    /// It is turned off, or this computer has none.
    No,
    /// Only once the passcode was entered: lng_passcode_winhello
    Later,
    Ready,
}

impl Hello {
    fn of(on: bool, there: bool, entered: bool) -> Self {
        match (on && there, entered) {
            (false, _) => Self::No,
            (_, false) => Self::Later,
            (_, true) => Self::Ready,
        }
    }
}

/// The page that asks for the code
pub struct Lock {
    field: Entity<TextInput>,
    error: Option<String>,
    wrong: u32,
    until: Instant,
    busy: bool,
    /// The user has forgotten the code and is asked once more, since when
    forgot: Option<Instant>,
    hello: Hello,
    /// The question of Windows is open, or not to be asked before this moment
    asking: bool,
    after: Instant,
    /// Whether the window had the keys when it was drawn last, and whether
    /// Windows was asked because they came back
    awake: bool,
    offered: bool,
    /// Tells the answers for this page from late ones.
    since: Instant,
}

impl Shell {
    /// After the settings are known: locked from the start if there is a code.
    pub fn start_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lock(window, cx);
        if crate::app::outside::is_demo() {
            HELLO.store(true, Ordering::Relaxed);
        } else {
            cx.spawn(async move |_, _| HELLO.store(hello::there().await, Ordering::Relaxed)).detach();
        }
        cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(5)).await;
                let done = this.update_in(cx, |shell, window, cx| {
                    let wait = shell.view().read(cx).layout.lock_after.unwrap_or(USUAL);
                    // Nothing may be interrupted.
                    let busy = shell.views().any(|view| view.read(cx).is_busy()) || shell.rooms_any(Rustgram::is_busy, cx);
                    if wait > 0 && !busy && idle() >= Duration::from_secs(wait as u64 * 60) {
                        shell.lock(window, cx);
                    }
                });
                if done.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub fn lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let view = self.view();
        // The key asks for the passcode even if the settings were lost.
        if self.lock.is_some() || view.read(cx).layout.lock.is_none() && !vault::there() {
            return;
        }
        let on = view.read(cx).layout.hello;
        // At the start it is not known yet, and the passcode comes first then.
        let entered = ENTERED.load(Ordering::Relaxed);
        let hello = Hello::of(on, !entered || HELLO.load(Ordering::Relaxed), entered);
        LOCKED.store(true, Ordering::Relaxed);
        view.update(cx, |this, cx| {
            this.step_back(window, cx);
            this.toaster.all.clear(cx);
        });
        for view in self.views().cloned().collect::<Vec<_>>() {
            view.update(cx, |this, cx| {
                for kind in [Kind::App, Kind::Card, Kind::Check] {
                    this.close_web(kind, cx);
                }
            });
        }
        let field = cx.new(|cx| TextInput::new(t("lng_passcode_ph"), cx).masked());
        cx.subscribe_in(&field, window, |shell, _, event, window, cx| match event {
            InputEvent::Submitted => shell.try_code(window, cx),
            InputEvent::Changed => {
                if let Some(lock) = &mut shell.lock {
                    lock.error = None;
                }
                cx.notify();
            }
            _ => {}
        })
        .detach();
        window.focus(&field.focus_handle(cx), cx);
        let why = match view.read(cx).layout.lock.as_deref() {
            // There is a key, but the settings know of no passcode: one of the
            // bases was not made plain after all, or the settings are lost.
            None => Some(t("own_some_chats_are_still_encrypted")),
            Some(UNREAD) => Some(t("own_could_not_read_the_settings")),
            Some(_) => None,
        };
        self.lock = Some(Lock {
            field,
            error: why.map(Into::into),
            wrong: 0,
            until: Instant::now(),
            busy: false,
            forgot: None,
            hello,
            asking: false,
            after: Instant::now(),
            awake: true,
            offered: false,
            since: Instant::now(),
        });
        cx.notify();
    }

    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lock = None;
        LOCKED.store(false, Ordering::Relaxed);
        self.bring(window, cx);
        // The bases have waited for the key.
        for view in self.views().cloned().collect::<Vec<_>>() {
            view.update(cx, |this, cx| {
                if this.safety.shut { this.open_base(cx) } else { this.give_key(cx) }
                this.star_unlocked(window, cx)
            });
        }
        cx.notify();
    }

    /// PasscodeLockWidget::suggestSystemUnlock. The field for the passcode
    /// stays as it is meanwhile.
    fn ask_hello(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let demo = self.view().read(cx).client().is_none();
        let ready = |lock: &&mut Lock| {
            lock.hello == Hello::Ready && !lock.busy && !lock.asking && lock.after <= Instant::now()
        };
        let Some(lock) = self.lock.as_mut().filter(ready) else { return };
        if demo {
            // The example never asks Windows.
            return self.unlock(window, cx);
        }
        let Some(handle) = hidden::handle(window).filter(|_| !hidden::on()) else { return };
        (lock.asking, lock.error) = (true, None);
        let since = lock.since;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let answer = hello::ask(handle).await;
            let _ = this.update_in(cx, |shell, window, cx| {
                let Some(lock) = shell.lock.as_mut().filter(|lock| lock.since == since) else { return };
                if answer == hello::Answer::Yes {
                    return shell.unlock(window, cx);
                }
                // kSystemUnlockDelay
                (lock.asking, lock.after) = (false, Instant::now() + Duration::from_secs(1));
                lock.error = answer.words().map(Into::into);
                cx.notify();
            });
        })
        .detach();
    }

    fn try_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let sealed = self.view().read(cx).layout.lock.clone();
        let Some(lock) = self.lock.as_mut().filter(|lock| !lock.busy) else { return };
        let left = lock.until.saturating_duration_since(Instant::now());
        if !left.is_zero() {
            let seconds = left.as_secs() + 1;
            lock.error = Some(say("own_too_many_attempts_please", &[("seconds", &seconds)]));
            cx.notify();
            return;
        }
        let code = lock.field.update(cx, |field, cx| field.take(cx));
        if code.is_empty() {
            return;
        }
        lock.busy = true;
        let since = lock.since;
        cx.notify();
        let work = cx.background_executor().spawn(async move {
            let old = |sealed: Option<String>| sealed.is_some_and(|sealed| fits(&code, &sealed));
            if !vault::there() {
                return (sealed.is_none() || old(sealed), None);
            }
            // The file with the key is what counts. The settings may be older
            // than that, if the power went between the two, or lost.
            let right = vault::enter(&code);
            let fresh = (right && !old(sealed)).then(|| seal(&code)).flatten();
            (right, fresh)
        });
        cx.spawn_in(window, async move |this, cx| {
            let (right, fresh) = work.await;
            let _ = this.update_in(cx, |shell, window, cx| {
                // Windows Hello may have been faster, and the window locked again.
                if shell.lock.as_ref().is_none_or(|lock| lock.since != since) {
                    return;
                }
                if right {
                    ENTERED.store(true, Ordering::Relaxed);
                    if fresh.is_some() {
                        shell.view().update(cx, |this, cx| this.change_layout(|layout| layout.lock = fresh, cx));
                    }
                    shell.unlock(window, cx);
                } else if let Some(lock) = &mut shell.lock {
                    lock.busy = false;
                    lock.wrong += 1;
                    lock.until = Instant::now() + pause(lock.wrong);
                    lock.error = Some(t("lng_passcode_wrong").into());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Without the code the only way in is to sign in anew: the accounts sign
    /// out, and those whose bases are not open leave nothing here.
    fn give_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (mut clients, mut shut) = (Vec::new(), Vec::new());
        for view in self.views() {
            let view = view.read(cx);
            match view.safety.shut {
                true => shut.push(view.number),
                false => clients.extend(view.td.as_ref().map(|td| td.client)),
            }
        }
        let Some(lock) = self.lock.as_mut().filter(|lock| !lock.busy) else { return };
        let Some(asked) = lock.forgot else {
            lock.forgot = Some(Instant::now());
            return cx.notify();
        };
        // Whoever clicks twice has not read the warning.
        if asked.elapsed() < GRACE {
            return;
        }
        let Some(claim) = vault::claim() else {
            lock.error = Some(t("own_wait_until_it_is_done").into());
            return cx.notify();
        };
        if clients.is_empty() && shut.is_empty() {
            lock.error = Some(t("own_these_chats_are_made").into());
            return cx.notify();
        }
        (lock.busy, lock.error) = (true, None);
        cx.notify();
        // Whoever signs in after that has a base without the key.
        vault::leave(true);
        cx.spawn_in(window, async move |this, cx| {
            let _claim = claim;
            let mut failed = None;
            for client in clients {
                if let Err(error) = functions::log_out(client).await {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    failed = Some(t("own_could_not_log_out"));
                }
            }
            if failed.is_none() {
                let work = cx.background_executor().spawn(async move { vault::wipe(&shut) });
                if let Err(error) = work.await {
                    eprintln!("the folders of the accounts: {error}");
                    failed = Some(t("own_could_not_delete_the_chats"));
                } else if let Err(error) = vault::drop_file() {
                    eprintln!("the file of the key: {error}");
                    failed = Some(t("own_could_not_delete_the_chats"));
                }
            }
            vault::leave(false);
            let _ = this.update_in(cx, |shell, window, cx| match failed {
                None => shell.forget_code(window, cx),
                // The chats must not open to somebody without the code.
                Some(words) => {
                    if let Some(lock) = &mut shell.lock {
                        (lock.busy, lock.error) = (false, Some(words.into()));
                    }
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Nobody needs the code any more: there is nothing behind it.
    fn forget_code(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        for view in self.views().cloned().collect::<Vec<_>>() {
            view.update(cx, |this, cx| {
                // The page of the bank is not for whoever came without the code.
                this.stars.verify = None;
                this.change_layout(|layout| (layout.lock, layout.hello) = (None, false), cx)
            });
        }
        self.unlock(window, cx);
    }

    pub fn lock_page(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        // Nobody can sign out of a base that does not open.
        let shut = self.views().any(|view| view.read(cx).safety.shut);
        let (lose, warning) = match shut {
            true => (t("own_delete_the_chats_here"), t("own_without_the_code_nobody")),
            false => (t("own_log_out_of_all"), t("own_without_the_code_you")),
        };
        let lock = self.lock.as_mut()?;
        // It is offered once by itself, when the user comes back to the window.
        let came = window.is_window_active() && !std::mem::replace(&mut lock.awake, window.is_window_active());
        if came && lock.hello == Hello::Ready && !std::mem::replace(&mut lock.offered, true) {
            cx.defer_in(window, |shell, window, cx| shell.ask_hello(window, cx));
        }
        let lock = self.lock.as_ref()?;
        // There may be no code at all then, and the next start tells.
        let unread = self.view().read(cx).layout.lock.as_deref() == Some(UNREAD);
        let scale = window.scale_factor();
        let quiet = |text: &'static str| {
            div()
                .max_w(px(320.))
                .text_center()
                .line_height(px(20.))
                .text_color(c("introDescriptionFg"))
                .child(text)
        };
        let link = |label: &'static str, color: &str| {
            div().id("lock-forgot").cursor_pointer().text_color(c(color)).child(label)
        };
        let page = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .bg(c("introBg"))
            .child(
                div()
                    .text_size(px(20.))
                    .line_height(px(27.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("introTitleFg"))
                    .child(t("lng_passcode_enter_first")),
            )
            .child(
                div()
                    .w(px(260.))
                    .relative()
                    .child(field(&lock.field).intro(3.).wrong(lock.error.is_some()))
                    .children((lock.hello == Hello::Ready).then(|| {
                        // passcodeSystemUnlock at the right end of the field
                        let button = div()
                            .id("lock-hello")
                            .absolute()
                            .right_0()
                            .bottom(px(4.))
                            .size(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            // A long code ends under it.
                            .bg(c("introBg"))
                            .child(anim::ripple_of("ripple", anim::Shape::Circle(16.), "lightButtonBgOver"))
                            .child(icon("menu_passcode_winhello", c("lightButtonFg"), scale));
                        let button = tip(key_stop(button, "lightButtonBgOver"), t("lng_settings_use_winhello"));
                        button.on_click(cx.listener(|shell, _, window, cx| shell.ask_hello(window, cx)))
                    })),
            )
            .child(
                div()
                    .h(px(20.))
                    .text_color(c("attentionButtonFg"))
                    .children(lock.error.clone()),
            )
            .child(
                active_button("unlock", if lock.busy { t("own_intro_wait") } else { t("lng_animated_emoji_saved_open") })
                    .w(px(260.))
                    .on_click(cx.listener(|shell, _, window, cx| shell.try_code(window, cx))),
            )
            .children((lock.hello == Hello::Later).then(|| quiet(t("lng_passcode_winhello"))))
            .children(lock.forgot.is_some().then(|| quiet(warning)))
            .children((!unread).then(|| {
                match lock.forgot.is_some() {
                    true => link(lose, "attentionButtonFg"),
                    false => link(t("own_forgot_the_code"), "windowActiveTextFg"),
                }
                .on_click(cx.listener(|shell, _, window, cx| shell.give_up(window, cx)))
            }));
        Some(
            div()
                .size_full()
                .flex()
                .flex_col()
                .font_family(crate::ui::FONT)
                .text_size(px(13.))
                .text_color(c("windowFg"))
                .child(title_bar(window, scale))
                .child(page),
        )
    }
}

impl Rustgram {
    /// Whether locking now would interrupt something.
    fn is_busy(&self) -> bool {
        self.in_call() || self.recordings.current.is_some()
    }

    /// Whether something is recorded in any window, and whether there is a call
    pub fn what_goes_on(&self, cx: &Context<Self>) -> (bool, bool) {
        let others = self.room_others(cx);
        let any = |so: fn(&Self) -> bool| so(self) || others.iter().any(|view| so(view.read(cx)));
        (any(|this| this.recordings.current.is_some()), any(Self::in_call))
    }

    pub fn ask_lock(&mut self, cx: &mut Context<Self>) {
        self.drawer = false;
        let (records, calls) = self.what_goes_on(cx);
        if records {
            self.notify_user(t("own_finish_the_recording_first_2").into(), cx);
        } else if calls {
            self.notify_user(t("own_cant_lock_during_a").into(), cx);
        } else {
            cx.emit(crate::app::accounts::Ask::Lock);
        }
        cx.notify();
    }

    /// Sets, changes or takes away the code. The error is for the box.
    pub fn change_code(
        &mut self,
        step: &Step,
        texts: &[String],
        cx: &mut Context<Self>,
    ) -> Result<&'static str, String> {
        // Without the file of the key a new code would be good for nothing:
        // `crypt_code` and `crypt` know how to change both.
        if self.encrypted() {
            return Err(t("own_could_not_save_the").into());
        }
        let old = self.layout.lock.clone();
        if let Some(old) = &old
            && !fits(texts.first().map_or("", String::as_str), old)
        {
            return Err(t("own_the_current_code_is").into());
        }
        if *step == Step::DropCode {
            self.keep_code(None, false, cx)?;
            return Ok(t("own_the_passcode_is_off"));
        }
        let new = texts.get(old.is_some() as usize).filter(|text| !text.is_empty());
        let sealed = new.and_then(|new| seal(new)).ok_or(t("own_could_not_save_the"))?;
        self.keep_code(Some(sealed), self.layout.hello, cx)?;
        ENTERED.store(true, Ordering::Relaxed);
        Ok(t("own_the_passcode_is_saved"))
    }

    /// The settings get the code, or stay as they were if the disk does not
    /// take them: a code that is gone after the next start guards nothing.
    fn keep_code(&mut self, code: Option<String>, hello: bool, cx: &mut Context<Self>) -> Result<(), String> {
        let before = (self.layout.lock.clone(), self.layout.hello);
        (self.layout.lock, self.layout.hello) = (code, hello);
        if !self.layout.save_code() {
            (self.layout.lock, self.layout.hello) = before;
            return Err(t("own_could_not_save_the").into());
        }
        // The disk has it; the other windows and the pages follow.
        self.change_layout(|_| (), cx);
        Ok(())
    }

    /// The clients of all accounts that are signed in, with the numbers of
    /// these, and whether there is no other one. TDLib changes the key of a
    /// base only for these. This may be a window beside the main one, so all
    /// windows are asked.
    fn bases(&self, cx: &Context<Self>) -> (Vec<(i32, u32)>, bool) {
        let signed = |view: &Self| Some((view.client().filter(|_| view.login.is_none())?, view.number));
        let mut all: Vec<_> = self.room_others(cx).iter().map(|view| signed(view.read(cx))).collect();
        all.push(signed(self));
        let mut bases: Vec<(i32, u32)> = all.iter().flatten().copied().collect();
        bases.sort();
        bases.dedup();
        (bases, all.iter().all(Option::is_some))
    }

    /// Encrypts the bases of all accounts, or makes them plain again and,
    /// with `off`, takes the code away after that. `number` is the box.
    pub fn crypt(
        &mut self,
        on: bool,
        off: bool,
        code: String,
        number: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sealed = self.layout.lock.clone();
        let demo = self.client().is_none();
        // The box that began the first one may be closed already.
        let Some(claim) = vault::claim() else {
            return self.safety_result(number, Err(t("own_wait_until_it_is_done").into()), window, cx);
        };
        self.safety_wait(cx);
        let tried = code.clone();
        let check = cx.background_executor().spawn(async move {
            match on || demo {
                true => sealed.is_some_and(|sealed| fits(&tried, &sealed)),
                false => vault::enter(&tried),
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let _claim = claim;
            let mut count = 0;
            let result = match check.await {
                false => Err(t("own_the_current_code_is").to_string()),
                true if demo => {
                    let done = this.update(cx, |this, _| this.safety.encrypted = on);
                    done.map(|()| Vec::new()).map_err(|_| String::new())
                }
                true => {
                    // From here on a base that is opened gets no key, so that
                    // none is left behind with it.
                    let begun = this.update(cx, |this, cx| {
                        vault::leave(!on);
                        let (bases, all) = this.bases(cx);
                        // One of them may still need the last key.
                        let wait = on && vault::unsure() && this.all_plain(cx).is_none();
                        // Without the file of the key the settings count, and
                        // they may still have the code before the last one.
                        let saved = on || this.layout.save_code();
                        (bases, all, wait, saved)
                    });
                    match begun {
                        Ok((_, false, ..)) if !on => Err(t("own_sign_in_everywhere_first").into()),
                        Ok((.., true, _)) => Err(t("own_wait_until_it_is_done").into()),
                        Ok((.., false)) => Err(t("own_could_not_save_the").into()),
                        Ok((bases, ..)) => {
                            count = bases.len();
                            run(on, &bases, code, cx).await
                        }
                        Err(_) => Err(String::new()),
                    }
                }
            };
            vault::leave(false);
            let _ = this.update_in(cx, |this, window, cx| {
                let given = result.as_deref().unwrap_or_default();
                // What has opened without the key meanwhile, or has not got
                // it, gets it now or as soon as it can.
                for view in this.room_others(cx) {
                    view.update(cx, |view, cx| view.got_key(given, cx));
                }
                this.got_key(given, cx);
                let words = match (on, off) {
                    (true, _) if given.len() < count => t("own_the_rest_is_encrypted_later"),
                    (true, _) => t("own_the_chats_are_encrypted"),
                    (_, true) => t("own_the_passcode_is_off"),
                    _ => t("own_the_chats_are_not_encrypted"),
                };
                // The code goes last: until then it opens what is there.
                let result = match result {
                    Ok(_) if off => this.keep_code(None, false, cx),
                    result => result.map(drop),
                };
                this.safety_result(number, result.map(|()| words), window, cx);
            });
        })
        .detach();
    }

    /// These clients have the key. One that has none, although it should, is
    /// asked once more.
    fn got_key(&mut self, given: &[i32], cx: &mut Context<Self>) {
        self.safety.plain &= !self.client().is_some_and(|client| given.contains(&client));
        self.give_key(cx);
    }

    /// Another code while the bases are encrypted. They keep their key, and
    /// only the file with it is written anew, before the settings.
    pub fn crypt_code(
        &mut self,
        old: String,
        new: String,
        number: u64,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let sealed = self.layout.lock.clone();
        let demo = self.client().is_none();
        let Some(claim) = vault::claim() else {
            return self.safety_result(number, Err(t("own_wait_until_it_is_done").into()), window, cx);
        };
        self.safety_wait(cx);
        let work = cx.background_executor().spawn(async move {
            let _claim = claim;
            let right = if demo { sealed.is_some_and(|sealed| fits(&old, &sealed)) } else { vault::enter(&old) };
            if !right {
                return Err(t("own_the_current_code_is"));
            }
            // The file counts, whatever went wrong after it was written.
            if !demo && let Err(error) = vault::keep(&new) && !vault::enter(&new) {
                eprintln!("the file of the key: {error}");
                return Err(t("own_could_not_save_the"));
            }
            seal(&new).ok_or(t("own_could_not_save_the"))
        });
        cx.spawn_in(window, async move |this, cx| {
            let result = work.await;
            let _ = this.update_in(cx, |this, window, cx| {
                let result = result.map(|sealed| {
                    this.change_layout(|layout| layout.lock = Some(sealed), cx);
                    t("own_the_passcode_is_saved")
                });
                this.safety_result(number, result.map_err(Into::into), window, cx);
            });
        })
        .detach();
    }

    pub fn code_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let encrypted = self.encrypted();
        let set = self.layout.lock.is_some() || encrypted;
        let ask = |id: &'static str, label: &'static str, step: Step, cx: &mut Context<Self>| {
            plain_row(id)
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ask_form(step.clone(), window, cx)
                }))
                .into_any_element()
        };
        // While the chats are encrypted, the code is more than a page.
        let guard = |id: &'static str, label: &'static str, what: What, cx: &mut Context<Self>| {
            plain_row(id)
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| this.safety_ask(what.clone(), window, cx)))
                .into_any_element()
        };
        let words = note(
            t("own_the_code_hides_the"),
        );
        if !set {
            return vec![
                ask("code-on", t("own_turn_the_passcode_on"), Step::Code { old: false }, cx),
                words.into_any_element(),
            ];
        }
        let mut page = vec![
            plain_row("code-now").child(t("own_lock_now_ctrl_l"))
                .on_click(cx.listener(|this, _, _, cx| this.ask_lock(cx)))
                .into_any_element(),
            match encrypted {
                true => guard("code-change", t("own_change_the_code"), What::NewCode, cx),
                false => ask("code-change", t("own_change_the_code"), Step::Code { old: true }, cx),
            },
            match encrypted {
                true => guard("code-off", t("own_turn_the_passcode_off"), What::NoCode, cx),
                false => ask("code-off", t("own_turn_the_passcode_off"), Step::DropCode, cx),
            },
            words.into_any_element(),
            gap().into_any_element(),
            toggle("code-encrypt", t("own_encrypt_the_chats"), encrypted)
                .on_click(cx.listener(move |this, _, window, cx| this.safety_ask(What::Crypt(!encrypted), window, cx)))
                .into_any_element(),
            note(t("own_encrypt_the_chats_about")).into_any_element(),
            gap().into_any_element(),
            head(t("own_lock_when_the_computer")).into_any_element(),
        ];
        if HELLO.load(Ordering::Relaxed) {
            let on = self.layout.hello;
            let hello = toggle("code-hello", t("lng_settings_use_winhello"), on)
                .on_click(cx.listener(move |this, _, _, cx| this.change_layout(|layout| layout.hello = !on, cx)));
            let rows = [hello.into_any_element(), note(t("lng_settings_use_winhello_about")).into_any_element()];
            let at = page.len() - 2;
            page.splice(at..at, [gap().into_any_element()].into_iter().chain(rows));
        }
        let now = self.layout.lock_after.unwrap_or(USUAL);
        for (minutes, name) in WAITS {
            page.push(
                choice(format!("code-after-{minutes}"), t(name), now == minutes)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.change_layout(|layout| layout.lock_after = Some(minutes), cx)
                    }))
                    .into_any_element(),
            );
        }
        // AutoLockBox: a time of one's own is the last choice.
        let own = WAITS.iter().all(|(minutes, _)| *minutes != now);
        let mut label = t("own_lock_after_own").to_string();
        if own {
            let [hours, minutes] = [now / 60, now % 60].map(|part| part.to_string());
            let parts = [("hours_count", hours.as_str()), ("minutes_count", minutes.as_str())];
            label += &format!(": {}", tf("lng_passcode_autolock_hours_minutes", &parts));
        }
        page.push(
            choice("code-after-own", label, own)
                .on_click(cx.listener(move |this, _, window, cx| {
                    let at = if own { now } else { FIRST } as usize;
                    let wheels = [Wheel::new(24, at / 60), Wheel::new(60, at % 60)];
                    this.ask_form(Step::Away { wheels }, window, cx)
                }))
                .into_any_element(),
        );
        page
    }
}

/// Goes through the steps, each after the one before it is done, and says
/// which clients have the key now. Whatever stops it, the bases open with the
/// file that is there: vault::plan
async fn run(on: bool, bases: &[(i32, u32)], code: String, cx: &AsyncApp) -> Result<Vec<i32>, String> {
    let set = |key: String, base: usize| async move {
        let (client, number) = bases[base];
        vault::rekey(key, client, number).await.map_err(|error| {
            // TDLib never says the key in its words.
            eprintln!("TDLib: {} {}", error.code, error.message);
            explain(&error.message)
        })
    };
    let said = |error: std::io::Error| {
        eprintln!("the file of the key: {error}");
        t("own_could_not_save_the").to_string()
    };
    let (mut plain, mut given) = (Vec::new(), Vec::new());
    for step in vault::plan(on, bases.len()) {
        let done = match step {
            vault::Step::Keep => {
                let code = code.clone();
                cx.background_executor().spawn(async move { vault::keep(&code) }).await.map(drop).map_err(said)
            }
            vault::Step::Set(base, true) => {
                // A base that stays plain now is encrypted later: `give_key`
                if let Some(key) = vault::key()
                    && set(key.word(), base).await.is_ok()
                {
                    given.push(bases[base].0);
                }
                Ok(())
            }
            vault::Step::Set(base, false) => {
                plain.push(base);
                set(String::new(), base).await
            }
            vault::Step::Drop => vault::drop_file().map_err(said),
        };
        if let Err(error) = done {
            // The file stays, so what is plain already gets the key back.
            if let Some(key) = vault::key() {
                for base in plain {
                    let _ = set(key.word(), base).await;
                }
            }
            return Err(error);
        }
    }
    Ok(given)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_hello_comes_after_the_code() {
        assert_eq!(Hello::of(true, true, false), Hello::Later);
        assert_eq!(Hello::of(true, true, true), Hello::Ready);
        for entered in [false, true] {
            assert_eq!(Hello::of(false, true, entered), Hello::No);
            assert_eq!(Hello::of(true, false, entered), Hello::No);
        }
    }

    #[test]
    fn only_the_right_code_fits() {
        let sealed = seal("кот 12").unwrap();
        assert!(!sealed.contains("кот") && sealed.len() == 32 + 1 + 64);
        assert!(fits("кот 12", &sealed));
        assert!(!fits("кот 13", &sealed) && !fits("", &sealed) && !fits("кот 12", "сломано"));
        assert_ne!(sealed, seal("кот 12").unwrap());
    }

    #[test]
    fn guessing_takes_longer_and_longer() {
        let seconds: Vec<u64> = (0..12).map(|wrong| pause(wrong).as_secs()).collect();
        assert_eq!(seconds, [0, 0, 0, 5, 10, 20, 40, 80, 120, 120, 120, 120]);
    }
}