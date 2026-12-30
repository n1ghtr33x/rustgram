//! The passcode of this computer: a page in front of all accounts. It keeps
//! others from looking at the chats, but the files on the disk stay as they are.

use crate::kit::lang::{say, t, tf};
use crate::{
    settings::account::Step,
    app::accounts::Shell,
    kit::field::field,
    kit::input::{InputEvent, TextInput},
    settings::window::{Wheel, choice, gap, head, note, plain_row},
    kit::theme::c,
    ui::{Rustgram, active_button, title_bar},
    bots::webapp::Kind,
};
use gpui::{
    AnyElement, Context, Div, Entity, Focusable, FontWeight, Window, div, prelude::*, px,
};
use pbkdf2::{pbkdf2_hmac_array, sha2::Sha256};
use std::{
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tdlib_rs::functions;

/// The same work as OWASP asks for, so that a stolen file says little.
const ROUNDS: u32 = 600_000;
/// Minutes without a touch; zero means never.
const USUAL: u32 = 60;
/// kDefaultCustom of auto_lock_box.cpp
const FIRST: u32 = 10 * 60;
pub const WAITS: [(u32, &str); 5] =
    [(1, "own_1_minute"), (5, "own_5_minutes"), (60, "own_1_hour"), (300, "own_5_hours"), (0, "lng_local_storage_limit_never")];

static LOCKED: AtomicBool = AtomicBool::new(false);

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

/// The page that asks for the code
pub struct Lock {
    field: Entity<TextInput>,
    error: Option<String>,
    wrong: u32,
    until: Instant,
    busy: bool,
    /// The user has forgotten the code and is asked once more.
    forgot: bool,
}

impl Shell {
    /// After the settings are known: locked from the start if there is a code.
    pub fn start_lock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lock(window, cx);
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
        if self.lock.is_some() || view.read(cx).layout.lock.is_none() {
            return;
        }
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
        self.lock = Some(Lock {
            field,
            error: None,
            wrong: 0,
            until: Instant::now(),
            busy: false,
            forgot: false,
        });
        cx.notify();
    }

    fn unlock(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.lock = None;
        LOCKED.store(false, Ordering::Relaxed);
        self.bring(window, cx);
        for view in self.views().cloned().collect::<Vec<_>>() {
            view.update(cx, |this, cx| this.star_unlocked(window, cx));
        }
        cx.notify();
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
        cx.notify();
        let work = cx.background_executor().spawn(async move {
            sealed.is_none_or(|sealed| fits(&code, &sealed))
        });
        cx.spawn_in(window, async move |this, cx| {
            let right = work.await;
            let _ = this.update_in(cx, |shell, window, cx| {
                if right {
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

    /// Without the code the only way in is to sign in anew.
    fn give_up(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let clients: Vec<i32> = self
            .views()
            .filter_map(|view| view.read(cx).td.as_ref().map(|td| td.client))
            .collect();
        let Some(lock) = self.lock.as_mut().filter(|lock| !lock.busy) else { return };
        if !lock.forgot {
            lock.forgot = true;
            cx.notify();
            return;
        }
        if clients.is_empty() {
            lock.error = Some(t("own_these_chats_are_made").into());
            cx.notify();
            return;
        }
        (lock.busy, lock.error) = (true, None);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let mut failed = false;
            for client in clients {
                if let Err(error) = functions::log_out(client).await {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    failed = true;
                }
            }
            let _ = this.update_in(cx, |shell, window, cx| {
                // The chats must not open to somebody without the code.
                if failed {
                    if let Some(lock) = &mut shell.lock {
                        lock.busy = false;
                        lock.error = Some(t("own_could_not_log_out").into());
                    }
                    cx.notify();
                    return;
                }
                for view in shell.views().cloned().collect::<Vec<_>>() {
                    view.update(cx, |this, cx| {
                        // The page of the bank is not for whoever came without the code.
                        this.stars.verify = None;
                        this.change_layout(|layout| layout.lock = None, cx)
                    });
                }
                shell.unlock(window, cx);
            });
        })
        .detach();
    }

    pub fn lock_page(&self, window: &Window, cx: &mut Context<Self>) -> Option<Div> {
        let lock = self.lock.as_ref()?;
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
        let scale = window.scale_factor();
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
                div().w(px(260.)).child(field(&lock.field).intro(3.).wrong(lock.error.is_some())),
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
            .children(lock.forgot.then(|| {
                quiet(
                    t("own_without_the_code_you"),
                )
            }))
            .child(
                match lock.forgot {
                    true => link(t("own_log_out_of_all"), "attentionButtonFg"),
                    false => link(t("own_forgot_the_code"), "windowActiveTextFg"),
                }
                .on_click(cx.listener(|shell, _, window, cx| shell.give_up(window, cx))),
            );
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
        let old = self.layout.lock.clone();
        if let Some(old) = &old
            && !fits(texts.first().map_or("", String::as_str), old)
        {
            return Err(t("own_the_current_code_is").into());
        }
        if *step == Step::DropCode {
            self.change_layout(|layout| layout.lock = None, cx);
            return Ok(t("own_the_passcode_is_off"));
        }
        let new = texts.get(old.is_some() as usize).filter(|text| !text.is_empty());
        let sealed = new.and_then(|new| seal(new)).ok_or(t("own_could_not_save_the"))?;
        self.change_layout(|layout| layout.lock = Some(sealed), cx);
        Ok(t("own_the_passcode_is_saved"))
    }

    pub fn code_page(&self, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let set = self.layout.lock.is_some();
        let ask = |id: &'static str, label: &'static str, step: Step, cx: &mut Context<Self>| {
            plain_row(id)
                .child(label)
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ask_form(step.clone(), window, cx)
                }))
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
            ask("code-change", t("own_change_the_code"), Step::Code { old: true }, cx),
            ask("code-off", t("own_turn_the_passcode_off"), Step::DropCode, cx),
            words.into_any_element(),
            gap().into_any_element(),
            head(t("own_lock_when_the_computer")).into_any_element(),
        ];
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

#[cfg(test)]
mod tests {
    use super::*;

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