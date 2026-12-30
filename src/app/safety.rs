//! What guards the account: the boxes for a number that is banned, a password
//! that is lost, the terms, the e-mail for signing in and the end of an
//! account, and what Telegram suggests to check.

use crate::{
    app::{entry::Extra, login::Login, passkey, vault},
    kit::{
        anim,
        boxes::{button, checkbox, label, label_rich},
        field::field,
        input::{InputEvent, TextInput},
        lang::{say, t, tf, tn},
        theme::c,
    },
    settings::account::explain,
    settings::window::{danger, gap, note, note_link, plain_row, row},
    telegram::model,
    ui::{Rustgram, active_button, key_stop},
};
use gpui::{AnyElement, AppContext, Context, Div, Entity, Focusable, FontWeight, Window, div, prelude::*, px};
use std::{path::PathBuf, time::{Duration, Instant}};
use tdlib_rs::{
    enums::{self, EmailAddressAuthentication, ResetPasswordResult, SuggestedAction},
    functions, types,
};

/// How long a button that ends something is not pressed by the click before
const GRACE: Duration = Duration::from_millis(500);
/// In the example every account has these.
const PASSWORD: &str = "demo";
const CODE: &str = "12345";

/// What a box asks or says
#[derive(Clone, Debug, PartialEq)]
pub enum What {
    /// phone_banned_box.cpp, with the number
    Banned(String),
    /// The password of the account that somebody signs in to is lost, and
    /// the words tell why no e-mail helps: showResetButton
    Lost(&'static str),
    /// Deleting that account, and whether it is asked for the second time
    Reset { sure: bool },
    /// The e-mail for signing in cannot be opened, and how many seconds its
    /// reset takes
    NoEmail(i32),
    Told(String),
    /// The terms: of a new account, or with an id new ones for everybody
    Terms { id: String, text: String, age: i32, agreed: bool },
    /// They were declined, on the way in or later
    Sorry { new: bool },
    /// Deleting one's own account: the warning, and then the password
    End { sure: bool, why: &'static str },
    LoginEmail,
    LoginEmailCode(String),
    /// Resetting the cloud password, which may have an e-mail
    DropCloud { email: bool },
    KeepCloud,
    /// Whether the user still knows the cloud password
    Remember { done: bool },
    OldNumber,
    NoPasskeys,
    DropPasskey { id: String, name: String },
    /// Encrypting the chats on the disk, or no longer
    Crypt(bool),
    /// The passcode while they are encrypted: a new one, or none
    NewCode,
    NoCode,
    Restart,
}

/// An open box
#[derive(Clone)]
pub struct Safety {
    pub what: What,
    pub fields: Vec<Entity<TextInput>>,
    error: Option<String>,
    /// The field that the error is about
    wrong: usize,
    busy: bool,
    /// Tells late answers which box they were for.
    number: u64,
    since: Instant,
}

/// What an account remembers of all this
#[derive(Default)]
pub struct State {
    last: u64,
    /// What the pages for signing in ask for as soon as they are drawn
    pub next: Option<What>,
    /// The number that signs in
    pub phone: String,
    /// The password is forgotten: whether an e-mail was tried, and whether
    /// the account can be reset
    pub tried: bool,
    pub reset: bool,
    /// The picture of a new account until it is there
    pub picture: Option<PathBuf>,
    /// What Telegram suggests to check
    pub asks: Vec<SuggestedAction>,
    pub passkeys: Option<Vec<types::Passkey>>,
    pub passkey_busy: bool,
    /// The base waits for the passcode: `vault::Door::Shut`
    pub shut: bool,
    /// Whether the chats of the example are encrypted, as it says
    pub encrypted: bool,
}

/// Why an account cannot be reset yet: intro_widget.cpp
#[derive(Debug, PartialEq)]
enum Refusal {
    /// Its owner is asked, for so many seconds more
    Wait(i64),
    /// Its owner has said no
    Cancelled,
    Other,
}

fn refusal(message: &str) -> Refusal {
    // TDLib tells of a long wait in words of its own.
    let wait = ["2FA_CONFIRM_WAIT_", "Too Many Requests: retry after "];
    let wait = wait.iter().find_map(|words| message.strip_prefix(words)?.trim().parse().ok());
    match (wait, message) {
        (Some(seconds), _) => Refusal::Wait(seconds),
        (_, "2FA_RECENT_CONFIRM") => Refusal::Cancelled,
        _ => Refusal::Other,
    }
}

/// lng_signin_reset_wait: the days, hours and minutes that are left
fn wait_words(seconds: i64) -> String {
    let left = seconds.max(0) + 59;
    let (days, hours, minutes) = (left / 86_400, left % 86_400 / 3600, left % 3600 / 60);
    let hours = tn("lng_hours", hours, &[]);
    let minutes = tn("lng_minutes", minutes, &[]);
    let parts = [("hours_count", hours.as_str()), ("minutes_count", minutes.as_str())];
    match days {
        0 => tf("lng_signin_reset_in_hours", &parts),
        _ => tf("lng_signin_reset_in_days", &[&[("days_count", tn("lng_days", days, &[]).as_str())][..], &parts].concat()),
    }
}

/// FormatResetCloudPasswordIn: about how long it still takes
pub fn left_words(seconds: i64) -> String {
    match seconds {
        86_400.. => tn("lng_days", (seconds + 86_399) / 86_400, &[]),
        3600.. => tn("lng_hours", (seconds + 3599) / 3600, &[]),
        _ => tn("lng_minutes", ((seconds + 59) / 60).max(1), &[]),
    }
}

/// Where the reset of the cloud password is
#[derive(Debug, PartialEq)]
enum Pending {
    No,
    /// So many seconds more
    In(i64),
    Ready,
}

impl Pending {
    fn of(date: i32, now: i64) -> Self {
        match i64::from(date) - now {
            _ if date == 0 => Self::No,
            left @ 1.. => Self::In(left),
            _ => Self::Ready,
        }
    }
}

/// The letter to those who help when a number is banned: SendToBannedHelp
fn banned_letter(phone: &str) -> String {
    let coded = |text: &str| {
        let letters = text.bytes().map(|byte| match byte {
            b'a'..=b'z' | b'A'..=b'Z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => char::from(byte).to_string(),
            _ => format!("%{byte:02X}"),
        });
        letters.collect::<String>()
    };
    let subject = format!("Banned phone number: {phone}");
    let version = env!("CARGO_PKG_VERSION");
    let body = format!(
        "I'm trying to use my mobile phone number: {phone}\nBut Telegram says it's banned. Please help.\n\n\
         App version: Rustgram {version}\nOS version: Windows\nLocale: {}",
        crate::kit::lang::code()
    );
    format!("mailto:?to={}&subject={}&body={}", coded("login@stel.com"), coded(&subject), coded(&body))
}

impl What {
    /// The words of the fields, and whether they are secret
    fn fields(&self, password: bool) -> Vec<(&'static str, bool)> {
        match self {
            Self::End { sure: true, .. } if password => vec![(t("lng_signin_password"), true)],
            Self::LoginEmail => vec![(t("lng_settings_cloud_login_email_placeholder"), false)],
            Self::LoginEmailCode(_) => vec![(t("lng_code_ph"), false)],
            Self::Remember { done: false } => vec![(t("lng_signin_password"), true)],
            Self::Crypt(_) | Self::NoCode => vec![(t("own_current_code"), true)],
            Self::NewCode => {
                vec![(t("own_current_code"), true), (t("own_new_code"), true), (t("own_new_code_again"), true)]
            }
            _ => Vec::new(),
        }
    }

    /// What is wrong with what was typed, as far as it can be seen here, and
    /// in which field
    fn problem(&self, texts: &[String]) -> Option<(usize, &'static str)> {
        let empty = |at: usize| texts.get(at).is_some_and(|text| text.trim().is_empty());
        match self {
            Self::Terms { age: 1.., agreed: false, .. } => Some((0, t("own_say_how_old_you"))),
            Self::End { .. } | Self::Remember { .. } if empty(0) => Some((0, t("lng_cloud_password_enter_old"))),
            Self::LoginEmail if !texts[0].contains('@') => Some((0, t("lng_cloud_password_bad_email"))),
            Self::LoginEmailCode(_) if empty(0) => Some((0, t("lng_change_phone_code_title"))),
            Self::Crypt(_) | Self::NoCode | Self::NewCode if empty(0) => Some((0, t("own_enter_the_current_code"))),
            Self::NewCode if empty(1) => Some((1, t("own_enter_a_new_code"))),
            Self::NewCode if texts[1] != texts[2] => Some((2, t("own_the_codes_do_not"))),
            _ => None,
        }
    }

    /// The button that closes the box. An empty one is the usual.
    fn no(&self) -> &'static str {
        match self {
            Self::Banned(_) => t("lng_signin_banned_help"),
            Self::Terms { .. } => t("lng_terms_decline"),
            Self::Sorry { new: false } => t("lng_terms_back"),
            Self::KeepCloud => t("lng_box_no"),
            Self::Restart => t("lng_settings_restart_later"),
            _ => t("lng_cancel"),
        }
    }

    /// Whether the main button ends something for good
    fn ends(&self) -> bool {
        matches!(self, Self::Reset { sure: true } | Self::End { sure: true, .. })
    }
}

impl Rustgram {
    /// The open box, the top one or one under it. How the boxes of the window
    /// hold it is up to them.
    pub fn safety_box(&mut self) -> Option<&mut Safety> {
        self.open_box(|dialog| match dialog {
            crate::kit::boxes::Dialog::Safety(safety) => Some(&mut **safety),
            _ => None,
        })
    }

    fn safety_show(&mut self, safety: Safety, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(crate::kit::boxes::Dialog::Safety(Box::new(safety)), window, cx);
    }

    pub fn safety_ask(&mut self, what: What, window: &mut Window, cx: &mut Context<Self>) {
        self.safety_put(what, true, window, cx);
    }

    /// With `password` the account has one, and its end asks for it.
    fn safety_put(&mut self, what: What, password: bool, window: &mut Window, cx: &mut Context<Self>) {
        let fields = what.fields(password).into_iter().map(|(words, secret)| {
            let new = |cx: &mut Context<TextInput>| match secret {
                true => TextInput::new(words, cx).masked(),
                false => TextInput::new(words, cx),
            };
            let field = cx.new(new);
            cx.subscribe_in(&field, window, |this, field, event, window, cx| match event {
                InputEvent::Submitted => {
                    // Enter goes from field to field, and sends from the last one.
                    let next = this.safety_box().and_then(|safety| {
                        let at = safety.fields.iter().position(|other| other == field)?;
                        safety.fields.get(at + 1).cloned()
                    });
                    match next {
                        Some(next) => window.focus(&next.focus_handle(cx), cx),
                        None => this.safety_submit(window, cx),
                    }
                }
                InputEvent::Changed => {
                    if let Some(safety) = this.safety_box().filter(|safety| !safety.busy) {
                        safety.error = None;
                    }
                    cx.notify();
                }
                _ => {}
            })
            .detach();
            field
        });
        let fields = fields.collect();
        let safety = self.safety_new(what, fields);
        self.safety_show(safety, window, cx);
    }

    pub fn safety_new(&mut self, what: What, fields: Vec<Entity<TextInput>>) -> Safety {
        self.safety.last += 1;
        Safety { what, fields, error: None, wrong: 0, busy: false, number: self.safety.last, since: Instant::now() }
    }

    /// What the pages for signing in want to ask. They hear from Telegram
    /// without a window, so it waits until they are drawn.
    pub fn safety_pending(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(what) = self.safety.next.take() {
            cx.defer_in(window, |this, window, cx| this.safety_ask(what, window, cx));
        }
    }

    fn safety_failed(&mut self, number: u64, text: String, cx: &mut Context<Self>) {
        match self.safety_box().filter(|safety| safety.number == number) {
            // Without words it is only over: the window of Windows was closed.
            Some(safety) => (safety.busy, safety.error) = (false, Some(text).filter(|text| !text.is_empty())),
            None if text.is_empty() => {}
            None => self.notify_user(text, cx),
        }
        cx.notify();
    }

    /// The box is over if it is still there, and with `text` the window tells.
    fn safety_done(&mut self, number: u64, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_box(
            |dialog| matches!(dialog, crate::kit::boxes::Dialog::Safety(safety) if safety.number == number),
            window,
            cx,
        );
        if !text.is_empty() {
            self.notify_user(text.into(), cx);
        }
        cx.notify();
    }

    /// Asks Telegram for what the open box is about. Meanwhile its button
    /// does nothing. In the example `pretend` is the answer.
    fn safety_send<T: 'static, F>(
        &mut self,
        number: u64,
        ask: impl FnOnce(i32) -> F,
        pretend: Result<T, &str>,
        then: impl FnOnce(&mut Self, T, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) where
        F: Future<Output = Result<T, types::Error>> + 'static,
    {
        if let Some(safety) = self.safety_box() {
            (safety.busy, safety.error) = (true, None);
        }
        cx.notify();
        let asked = self.client().map(ask);
        let pretend = pretend.map_err(|message| types::Error { code: 400, message: message.into() });
        cx.spawn_in(window, async move |this, cx| {
            let answer = match asked {
                Some(asked) => asked.await,
                None => {
                    // As long as the button is seen to wait
                    cx.background_executor().timer(Duration::from_millis(600)).await;
                    pretend
                }
            };
            let _ = this.update_in(cx, |this, window, cx| match answer {
                Ok(answer) => then(this, answer, window, cx),
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.safety_failed(number, reason(&error.message), cx);
                }
            });
        })
        .detach();
    }

    /// The main button, or Enter in the last field.
    pub fn safety_submit(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(safety) = self.safety_box().filter(|safety| !safety.busy).cloned() else { return };
        let number = safety.number;
        // Somebody who clicks on and on has not read the last question.
        if safety.what.ends() && safety.since.elapsed() < GRACE {
            return;
        }
        let texts: Vec<String> = safety.fields.iter().map(|field| field.read(cx).text().to_string()).collect();
        let problem = safety.what.problem(&texts);
        if let Some(safety) = self.safety_box() {
            safety.wrong = problem.map_or(0, |(at, _)| at);
        }
        if let Some((_, problem)) = problem {
            return self.safety_failed(number, problem.into(), cx);
        }
        // A password or a code is not left in the field once it is used.
        if safety.what != What::LoginEmail {
            for field in &safety.fields {
                field.update(cx, |field, cx| drop(field.take(cx)));
            }
        }
        let text = texts.first().cloned().unwrap_or_default();
        let known = |right: &str| if text == right { Ok(()) } else { Err("PASSWORD_HASH_INVALID") };
        match safety.what {
            What::Banned(_) | What::Lost(_) | What::Told(_) | What::OldNumber | What::Sorry { new: true } => {
                self.close_dialog(window, cx)
            }
            What::Remember { done: true } => self.safety_done(number, "", window, cx),
            What::Reset { sure: false } => self.safety_ask(What::Reset { sure: true }, window, cx),
            What::Reset { .. } => {
                let ask = |client| functions::delete_account("Forgot password".into(), String::new(), client);
                self.safety_reset(number, ask, window, cx)
            }
            What::NoEmail(wait) => self.safety_send(
                number,
                functions::reset_authentication_email_address,
                Ok(()),
                move |this, (), window, cx| {
                    this.safety_done(number, "", window, cx);
                    // The next state says until when; the example says it itself.
                    if this.client().is_none() && let Some(Login::Entry(entry)) = &mut this.login {
                        entry.extra = Extra::Email { wait, runs: true };
                    }
                },
                window,
                cx,
            ),
            What::Terms { id, .. } if id.is_empty() => {
                self.close_dialog(window, cx);
                self.entry_agreed(cx);
            }
            What::Terms { id, .. } => {
                self.close_dialog(window, cx);
                self.accept_terms(id, cx);
            }
            What::Sorry { new: false } => {
                self.safety_ask(What::End { sure: false, why: "Decline ToS update" }, window, cx)
            }
            What::End { sure: false, why } => self.safety_end(why, window, cx),
            What::End { why, .. } => {
                let pretend = if safety.fields.is_empty() { Ok(()) } else { known(PASSWORD) };
                self.safety_send(
                    number,
                    |client| functions::delete_account(why.into(), text.clone(), client),
                    pretend,
                    move |this, (), window, cx| {
                        // The account goes with its next state.
                        let words = if this.client().is_none() { t("own_in_the_example_nothing_is_deleted") } else { "" };
                        this.safety_done(number, words, window, cx);
                    },
                    window,
                    cx,
                )
            }
            What::LoginEmail => {
                let email = text.trim().to_string();
                let info = enums::EmailAddressAuthenticationCodeInfo::EmailAddressAuthenticationCodeInfo(
                    types::EmailAddressAuthenticationCodeInfo { email_address_pattern: email.clone(), length: 6 },
                );
                self.safety_send(
                    number,
                    |client| functions::set_login_email_address(email, client),
                    Ok(info),
                    move |this, info, window, cx| {
                        let enums::EmailAddressAuthenticationCodeInfo::EmailAddressAuthenticationCodeInfo(info) = info;
                        if this.safety_box().is_some_and(|safety| safety.number == number) {
                            this.safety_ask(What::LoginEmailCode(info.email_address_pattern), window, cx);
                        }
                    },
                    window,
                    cx,
                )
            }
            What::LoginEmailCode(pattern) => {
                let code = text.trim().to_string();
                let pretend = if code == CODE { Ok(()) } else { Err("CODE_INVALID") };
                let code = EmailAddressAuthentication::Code(types::EmailAddressAuthenticationCode { code });
                self.safety_send(
                    number,
                    |client| functions::check_login_email_address_code(code, client),
                    pretend,
                    move |this, (), window, cx| {
                        this.safety_done(number, t("lng_settings_cloud_login_email_set_success"), window, cx);
                        this.safety_cloud(|state| state.login_email_address_pattern = pattern, cx);
                    },
                    window,
                    cx,
                )
            }
            What::DropCloud { .. } => self.safety_drop_cloud(number, window, cx),
            What::KeepCloud => self.safety_send(
                number,
                functions::cancel_password_reset,
                Ok(()),
                move |this, (), window, cx| {
                    this.safety_done(number, "", window, cx);
                    this.safety_cloud(|state| state.pending_reset_date = 0, cx);
                },
                window,
                cx,
            ),
            What::Remember { .. } => {
                // Only the server knows whether it is right, and this is what
                // it is asked for; the address that comes with it is not used.
                let recovery = types::RecoveryEmailAddress::default();
                let recovery = enums::RecoveryEmailAddress::RecoveryEmailAddress(recovery);
                self.safety_send(
                    number,
                    |client| functions::get_recovery_email_address(text.clone(), client),
                    known(PASSWORD).map(|()| recovery),
                    move |this, _, window, cx| {
                        this.safety_answered(false, cx);
                        if this.safety_box().is_some_and(|safety| safety.number == number) {
                            this.safety_ask(What::Remember { done: true }, window, cx);
                        }
                    },
                    window,
                    cx,
                )
            }
            What::NoPasskeys => self.passkey_make(number, window, cx),
            What::DropPasskey { id, .. } => {
                let gone = id.clone();
                self.safety_send(
                    number,
                    |client| functions::remove_login_passkey(id, client),
                    Ok(()),
                    move |this, (), window, cx| {
                        if let Some(keys) = &mut this.safety.passkeys {
                            keys.retain(|key| key.id != gone);
                        }
                        this.safety_done(number, "", window, cx);
                    },
                    window,
                    cx,
                )
            }
            What::Crypt(on) => self.crypt(on, false, text, number, window, cx),
            What::NoCode => self.crypt(false, true, text, number, window, cx),
            What::NewCode => self.crypt_code(text, texts[1].clone(), number, window, cx),
            What::Restart => {
                self.close_dialog(window, cx);
                cx.emit(crate::app::accounts::Ask::Restart);
            }
        }
    }

    /// The box waits while something is done that no request does alone.
    pub fn safety_wait(&mut self, cx: &mut Context<Self>) {
        if let Some(safety) = self.safety_box() {
            (safety.busy, safety.error) = (true, None);
        }
        cx.notify();
    }

    /// What such work has come to: words for the window, or for the box.
    pub fn safety_result(
        &mut self,
        number: u64,
        result: Result<&'static str, String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match result {
            Ok(text) => self.safety_done(number, text, window, cx),
            Err(error) => self.safety_failed(number, error, cx),
        }
    }

    /// The button that closes the box, and in some it does more.
    pub fn safety_refuse(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let what = self.safety_box().map(|safety| safety.what.clone());
        self.close_dialog(window, cx);
        match what {
            Some(What::Banned(phone)) if self.client().is_some() => cx.open_url(&banned_letter(&phone)),
            Some(What::Banned(_)) => self.notify_user(t("own_in_the_example_no_letter").into(), cx),
            Some(What::Terms { id, .. }) => self.safety_ask(What::Sorry { new: id.is_empty() }, window, cx),
            _ => {}
        }
    }

    // Signing in without the password

    /// Why the password cannot be had back: from here on the page has the
    /// button that resets the account.
    pub fn safety_lost(&mut self, why: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.safety.reset = true;
        self.safety_ask(What::Lost(why), window, cx);
    }

    fn safety_reset<F>(&mut self, number: u64, ask: impl FnOnce(i32) -> F, window: &mut Window, cx: &mut Context<Self>)
    where
        F: Future<Output = Result<(), types::Error>> + 'static,
    {
        if let Some(safety) = self.safety_box() {
            (safety.busy, safety.error) = (true, None);
        }
        cx.notify();
        let asked = self.client().map(ask);
        cx.spawn_in(window, async move |this, cx| {
            let answer = match asked {
                Some(asked) => asked.await,
                None => {
                    cx.background_executor().timer(Duration::from_millis(600)).await;
                    Err(types::Error { code: 420, message: "2FA_CONFIRM_WAIT_604740".into() })
                }
            };
            let _ = this.update_in(cx, |this, window, cx| {
                let words = match answer {
                    // The next state asks for the name of a new account.
                    Ok(()) => return this.safety_done(number, "", window, cx),
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        match refusal(&error.message) {
                            Refusal::Wait(seconds) => {
                                let parts = [("phone_number", this.safety.phone.as_str()), ("when", &wait_words(seconds))];
                                tf("lng_signin_reset_wait", &parts)
                            }
                            Refusal::Cancelled => t("lng_signin_reset_cancelled").into(),
                            Refusal::Other => return this.safety_failed(number, explain(&error.message), cx),
                        }
                    }
                };
                if this.safety_box().is_some_and(|safety| safety.number == number) {
                    this.safety_ask(What::Told(words), window, cx);
                }
            });
        })
        .detach();
    }

    // The settings

    /// The state of the cloud password after a change: what is known of it
    /// at once, and then what Telegram says.
    fn safety_cloud(&mut self, change: impl FnOnce(&mut types::PasswordState), cx: &mut Context<Self>) {
        self.change_settings(|settings| _ = settings.password.as_mut().map(change), cx);
        self.load_cloud(cx);
    }

    fn load_cloud(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.client() else { return };
        cx.spawn(async move |this, cx| {
            if let Ok(enums::PasswordState::PasswordState(state)) = functions::get_password_state(client).await {
                let _ = this.update(cx, |this, cx| {
                    this.change_settings(|settings| settings.password = Some(state), cx)
                });
            }
        })
        .detach();
    }

    /// The last step has the password in it, so it has to be known whether
    /// there is one.
    fn safety_end(&mut self, why: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        let number = self.safety_box().map_or(0, |safety| safety.number);
        let demo = types::PasswordState { has_password: true, ..Default::default() };
        self.safety_send(
            number,
            functions::get_password_state,
            Ok(enums::PasswordState::PasswordState(demo)),
            move |this, enums::PasswordState::PasswordState(state), window, cx| {
                if this.safety_box().is_none_or(|safety| safety.number != number) {
                    return;
                }
                this.safety_put(What::End { sure: true, why }, state.has_password, window, cx);
            },
            window,
            cx,
        )
    }

    fn safety_drop_cloud(&mut self, number: u64, window: &mut Window, cx: &mut Context<Self>) {
        let state = self.settings.as_ref().and_then(|settings| settings.password.as_ref());
        let ready = state.is_some_and(|state| Pending::of(state.pending_reset_date, model::now()) == Pending::Ready);
        let pretend = match ready {
            true => ResetPasswordResult::Ok,
            false => ResetPasswordResult::Pending(types::ResetPasswordResultPending {
                pending_reset_date: (model::now() + 7 * 86_400) as i32,
            }),
        };
        self.safety_send(
            number,
            functions::reset_password,
            Ok(pretend),
            move |this, result, window, cx| match result {
                ResetPasswordResult::Ok => {
                    this.safety_done(number, t("lng_cloud_password_removed"), window, cx);
                    this.safety_cloud(|state| *state = Default::default(), cx);
                }
                ResetPasswordResult::Pending(until) => {
                    this.safety_done(number, "", window, cx);
                    this.safety_cloud(|state| state.pending_reset_date = until.pending_reset_date, cx);
                }
                ResetPasswordResult::Declined(until) => {
                    let left = left_words(i64::from(until.retry_date) - model::now());
                    this.safety_ask(What::Told(tf("lng_cloud_password_reset_later", &[("duration", &left)])), window, cx);
                }
            },
            window,
            cx,
        )
    }

    /// SetupResetInfo: how long the reset of the cloud password still takes,
    /// and the rows that begin it and call it off
    pub fn reset_rows(&self, state: &types::PasswordState, cx: &mut Context<Self>) -> Vec<AnyElement> {
        if !state.has_password {
            return Vec::new();
        }
        let email = state.has_recovery_email_address;
        let mut rows = vec![gap().into_any_element()];
        let pending = Pending::of(state.pending_reset_date, model::now());
        if pending == Pending::No {
            let begin = plain_row("password-reset").child(t("lng_cloud_password_reset_ready"));
            let begin = begin
                .on_click(cx.listener(move |this, _, window, cx| this.safety_ask(What::DropCloud { email }, window, cx)));
            rows.push(begin.into_any_element());
            return rows;
        }
        if let Pending::In(left) = pending {
            let words = tf("lng_settings_cloud_password_reset_in", &[("duration", &left_words(left))]);
            rows.push(note(words).pt(px(10.)).into_any_element());
        } else {
            let ready = danger("password-reset-now", t("lng_cloud_password_reset_ready"));
            let ready = ready
                .on_click(cx.listener(move |this, _, window, cx| this.safety_ask(What::DropCloud { email }, window, cx)));
            rows.push(ready.into_any_element());
        }
        let keep = plain_row("password-reset-cancel").child(t("lng_cloud_password_reset_cancel_title"));
        let keep = keep.on_click(cx.listener(|this, _, window, cx| this.safety_ask(What::KeepCloud, window, cx)));
        rows.push(keep.into_any_element());
        rows
    }

    /// The e-mail for signing in, for those who have one: login_email_address_pattern
    pub fn login_email_row(&self, state: Option<&types::PasswordState>, cx: &mut Context<Self>) -> Option<AnyElement> {
        let pattern = state.map(|state| &state.login_email_address_pattern).filter(|pattern| !pattern.is_empty())?;
        // One that is not proved yet has a space in it.
        let value = if pattern.contains(' ') { t("own_off_2").into() } else { pattern.clone() };
        let row = row("privacy-email", t("lng_settings_cloud_login_email_section_title"), value);
        Some(row.on_click(cx.listener(|this, _, window, cx| this.safety_ask(What::LoginEmail, window, cx))).into_any_element())
    }

    /// SelfDestructionBox: the account goes now, not after months of silence.
    pub fn delete_account_row(&self, cx: &mut Context<Self>) -> AnyElement {
        danger("account-delete", t("lng_settings_destroy_title"))
            .on_click(cx.listener(|this, _, window, cx| {
                this.safety_ask(What::End { sure: false, why: "Manual" }, window, cx)
            }))
            .into_any_element()
    }

    // What Telegram suggests to check

    pub fn on_suggestions(&mut self, update: types::UpdateSuggestedActions, cx: &mut Context<Self>) {
        let asks = &mut self.safety.asks;
        asks.retain(|ask| !update.removed_actions.contains(ask) && !update.added_actions.contains(ask));
        asks.extend(update.added_actions);
        cx.notify();
    }

    /// The question is answered, about the number or about the password.
    fn safety_answered(&mut self, number: bool, cx: &mut Context<Self>) {
        let ask = if number { SuggestedAction::CheckPhoneNumber } else { SuggestedAction::CheckPassword };
        self.safety.asks.retain(|other| *other != ask);
        cx.notify();
        let Some(client) = self.client() else { return };
        self.request(cx, functions::hide_suggested_action(ask, client));
    }

    /// The card over the settings: SetupValidatePhoneNumberSuggestion, and
    /// without it SetupValidatePasswordSuggestion
    pub fn suggestion_card(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let number = self.safety.asks.contains(&SuggestedAction::CheckPhoneNumber);
        if !number && !self.safety.asks.contains(&SuggestedAction::CheckPassword) {
            return None;
        }
        let me = self.people.get(&self.me);
        let (title, about, yes, no) = match number {
            true => {
                let phone = me.map(|me| format!("+{}", me.phone)).unwrap_or_default();
                let link = t("lng_collectible_learn_more");
                let about = tf("lng_settings_suggestion_phone_number_about", &[("link", link)]);
                let about = note_link("suggestion-more", about, link, |_, _, cx| {
                    cx.open_url(t("lng_settings_suggestion_phone_number_about_link"))
                });
                let title = tf("lng_settings_suggestion_phone_number_title", &[("phone", &phone)]);
                (title, about, t("lng_box_yes"), t("lng_box_no"))
            }
            false => (
                t("lng_settings_suggestion_password_title").into(),
                note(t("lng_settings_suggestion_password_about")),
                t("lng_settings_suggestion_password_yes"),
                t("lng_settings_suggestion_password_no"),
            ),
        };
        let choice = |id: &'static str, label: &'static str| {
            key_stop(active_button(id, label), "activeButtonBgOver").flex_1().h(px(36.)).rounded_full().px(px(8.))
        };
        let yes = choice("suggestion-yes", yes).on_click(cx.listener(move |this, _, _, cx| this.safety_answered(number, cx)));
        let no = choice("suggestion-no", no).on_click(cx.listener(move |this, _, window, cx| {
            let what = if number { What::OldNumber } else { What::Remember { done: false } };
            this.safety_ask(what, window, cx)
        }));
        let head = div().px(px(22.)).pt(px(14.)).pb(px(4.)).text_size(px(15.)).font_weight(FontWeight::SEMIBOLD);
        let card = div()
            .child(head.child(title))
            .child(about)
            .child(div().flex().gap(px(10.)).px(px(22.)).pb(px(14.)).child(yes).child(no))
            .child(gap());
        Some(card.into_any_element())
    }

    // How the boxes look

    /// What the button that closes the box says
    pub fn safety_no(safety: &Safety) -> &'static str {
        safety.what.no()
    }

    /// The title of the box, what is in it, its main button and the colour of that
    pub fn render_safety(
        &self,
        safety: &Safety,
        scale: f32,
        cx: &mut Context<Self>,
    ) -> (&'static str, Div, &'static str, &'static str) {
        let (usual, bad) = ("lightButtonFg", "attentionButtonFg");
        let words = |key: &'static str| label(t(key));
        let terms = |text: &str| {
            let text = div().id("terms").max_h(px(360.)).overflow_y_scroll().child(label(text));
            div().child(crate::kit::scroll::scrolled("terms-scroll", text, |bar| bar.solid().edges()))
        };
        let (title, body, action, color) = match &safety.what {
            What::Banned(_) => ("", words("lng_signin_banned_text"), t("lng_box_ok"), usual),
            What::Lost(why) => ("", words(why), "", usual),
            What::Told(text) => ("", label(text), "", usual),
            What::Reset { sure: false } => ("", words("lng_signin_sure_reset"), t("lng_signin_reset"), bad),
            What::Reset { .. } => {
                (t("lng_settings_destroy_title"), words("own_the_account_goes_for_good"), t("lng_terms_delete_now"), bad)
            }
            What::NoEmail(wait) => {
                let left = left_words((*wait).into());
                let text = say("own_the_email_can_be_reset", &[("duration", &left)]);
                (t("own_i_cannot_open_this_email"), label(&text), t("lng_signin_reset"), usual)
            }
            What::Terms { text, age, agreed, .. } => {
                let body = terms(text).when(*age > 0, |el| {
                    let label = tn("lng_terms_age", (*age).into(), &[]);
                    el.child(checkbox("terms-age", label, *agreed, scale).on_click(cx.listener(|this, _, _, cx| {
                        if let Some(Safety { what: What::Terms { agreed, .. }, error, .. }) = this.safety_box() {
                            (*agreed, *error) = (!*agreed, None);
                        }
                        cx.notify();
                    })))
                });
                (t("lng_terms_header"), body, t("lng_terms_agree"), usual)
            }
            What::Sorry { new: true } => (t("lng_terms_header"), words("lng_terms_signup_sorry"), "", usual),
            What::Sorry { .. } => {
                (t("lng_terms_header"), words("lng_terms_update_sorry"), t("lng_terms_decline_and_delete"), bad)
            }
            What::End { sure: false, .. } => {
                (t("lng_settings_destroy_title"), words("lng_terms_delete_warning"), t("lng_terms_delete_now"), bad)
            }
            What::End { .. } => {
                (t("lng_settings_destroy_title"), words("own_the_account_goes_for_good"), t("lng_theme_delete"), bad)
            }
            What::LoginEmail => (
                t("lng_settings_cloud_login_email_title"),
                words("lng_settings_cloud_login_email_box_about")
                    .child(words("lng_settings_cloud_login_email_about").pt(px(10.))),
                t("lng_continue"),
                usual,
            ),
            What::LoginEmailCode(pattern) => (
                t("lng_settings_cloud_login_email_code_title"),
                label(&tf("lng_settings_cloud_login_email_code_about", &[("email", pattern)])),
                t("lng_settings_cloud_login_email_confirm"),
                usual,
            ),
            What::DropCloud { email } => {
                let why = if *email { "lng_cloud_password_reset_with_email" } else { "lng_cloud_password_reset_no_email" };
                (t("lng_signin_recover_title"), words(why), t("lng_cloud_password_reset_ok"), bad)
            }
            What::KeepCloud => (
                t("lng_cloud_password_reset_cancel_title"),
                words("lng_cloud_password_reset_cancel_sure"),
                t("lng_box_yes"),
                usual,
            ),
            What::Remember { done: false } => (
                t("lng_settings_suggestion_password_step_input_title"),
                words("lng_settings_suggestion_password_step_input_about"),
                t("lng_continue"),
                usual,
            ),
            What::Remember { .. } => (
                t("lng_settings_suggestion_password_step_finish_title"),
                words("lng_settings_suggestion_password_step_finish_about"),
                "",
                usual,
            ),
            What::OldNumber => {
                let text = tf("lng_settings_suggestion_phone_number_change", &[("emoji", "\u{1f64f}")]);
                ("", label(&text), "", usual)
            }
            What::NoPasskeys => {
                let there = self.client().is_none() || passkey::there();
                let action = if there { t("lng_settings_passkeys_none_button") } else { "" };
                ("", self.no_passkeys(there, scale), action, usual)
            }
            What::DropPasskey { name, .. } => {
                let about = match name.is_empty() {
                    true => t("lng_settings_passkeys_delete_sure_about").into(),
                    false => tf("lng_settings_passkeys_delete_sure_about_name", &[("name", &format!("**{name}**"))]),
                };
                let body = label_rich(&format!("{about}\n\n{}", t("lng_settings_passkeys_delete_sure_about2")));
                (t("lng_settings_passkeys_delete_sure_title"), body, t("lng_box_delete"), bad)
            }
            What::Crypt(true) => (t("own_encrypting"), words("own_encrypt_the_chats_sure"), t("own_encrypt"), usual),
            What::Crypt(_) => {
                (t("own_stop_encrypting"), words("own_stop_encrypting_sure"), t("own_turn_off"), bad)
            }
            What::NewCode => {
                (t("own_changing_the_passcode"), words("own_digits_and_letters_are"), t("lng_settings_save"), usual)
            }
            What::NoCode => {
                (t("own_turn_the_passcode_off"), words("own_stop_encrypting_sure"), t("own_turn_off"), bad)
            }
            What::Restart => (t("own_the_chats_are_encrypted"), words("own_restart_to_encrypt"), t("lng_settings_restart_now"), usual),
        };
        let wrong = safety.error.is_some();
        let fields = safety.fields.iter().enumerate().map(|(i, input)| field(input).wrong(wrong && i == safety.wrong));
        let body = div()
            .child(body)
            .children(fields)
            .when(!safety.fields.is_empty() || wrong, |el| {
                let line = div().min_h(px(20.)).pt(px(6.)).text_color(c("attentionButtonFg"));
                el.child(line.children(safety.error.clone()))
            });
        // A button that waits says so and does nothing.
        match safety.busy && !action.is_empty() {
            true => (title, body, t("own_intro_wait"), "windowSubTextFg"),
            false => (title, body, action, color),
        }
    }

    /// The button at the bottom of the page for the password:
    /// Step::showResetButton, introResetButton
    pub fn reset_button(&self, cx: &mut Context<Self>) -> AnyElement {
        let reset = button("reset-account", t("lng_signin_reset_account").to_uppercase(), "attentionButtonFg")
            .on_click(cx.listener(|this, _, window, cx| this.safety_ask(What::Reset { sure: false }, window, cx)));
        anim::show_as("reset-account-in", anim::FADE_WRAP_DURATION, anim::linear, div().child(reset), |el, t| el.opacity(t))
            .into_any_element()
    }
}

/// How long the example waits for the owner of an e-mail
pub const EMAIL_WAIT: i32 = 7 * 86_400;

/// The words for what Telegram has refused
fn reason(message: &str) -> String {
    match message {
        "PASSWORD_HASH_INVALID" => t("lng_signin_bad_password").into(),
        "EMAIL_INVALID" => t("lng_cloud_password_bad_email").into(),
        "EMAIL_NOT_ALLOWED" => t("lng_settings_error_email_not_alowed").into(),
        "CODE_INVALID" | "EMAIL_CODE_INVALID" | "EMAIL_VERIFY_EXPIRED" => t("lng_signin_wrong_code").into(),
        _ => explain(message),
    }
}

/// For the example: what Telegram would suggest
pub fn demo_asks() -> Vec<SuggestedAction> {
    vec![SuggestedAction::CheckPhoneNumber, SuggestedAction::CheckPassword]
}

/// Whether the chats on this disk are encrypted
impl Rustgram {
    pub fn encrypted(&self) -> bool {
        match self.client() {
            Some(_) => vault::there(),
            None => self.safety.encrypted,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_waits_before_it_is_reset() {
        assert_eq!(refusal("2FA_CONFIRM_WAIT_604740"), Refusal::Wait(604_740));
        assert_eq!(refusal("Too Many Requests: retry after 90000"), Refusal::Wait(90_000));
        assert_eq!(refusal("2FA_RECENT_CONFIRM"), Refusal::Cancelled);
        assert_eq!(refusal("2FA_CONFIRM_WAIT_soon"), Refusal::Other);
        // Every part is rounded as in the reference: up to whole minutes.
        let numbers = |text: String| text.split(' ').filter_map(|word| word.parse().ok()).collect::<Vec<i64>>();
        assert_eq!(numbers(wait_words(604_740)), [6, 23, 59]);
        assert_eq!(numbers(wait_words(3 * 3600 + 1)), [3, 1]);
        assert_eq!(numbers(wait_words(-5)), [0, 0]);
        assert_eq!([7 * 86_400, 5400, 1].map(left_words).map(numbers), [[7], [2], [1]]);
    }

    #[test]
    fn the_reset_of_the_cloud_password_goes_through_its_steps() {
        let now = 1_000_000;
        assert_eq!(Pending::of(0, now), Pending::No);
        assert_eq!(Pending::of(1_000_060, now), Pending::In(60));
        assert_eq!((Pending::of(1_000_000, now), Pending::of(5, now)), (Pending::Ready, Pending::Ready));
    }

    #[test]
    fn nothing_is_sent_before_it_is_filled_in() {
        let texts = |texts: &[&str]| texts.iter().map(|text| text.to_string()).collect::<Vec<_>>();
        let wrong = |what: &What, of: &[&str]| what.problem(&texts(of)).is_some();
        let terms = |age, agreed| What::Terms { id: String::new(), text: String::new(), age, agreed };
        assert!(wrong(&terms(16, false), &[]) && !wrong(&terms(16, true), &[]) && !wrong(&terms(0, false), &[]));
        let end = What::End { sure: true, why: "Manual" };
        // Without a cloud password there is no field, and nothing to fill in.
        assert!(wrong(&end, &[""]) && !wrong(&end, &["demo"]) && !wrong(&end, &[]));
        assert!(wrong(&What::LoginEmail, &["name"]) && !wrong(&What::LoginEmail, &["a@b.c"]));
        assert!(wrong(&What::NewCode, &["1", "2", "3"]) && !wrong(&What::NewCode, &["1", "2", "2"]));
        assert!(wrong(&What::NewCode, &["1", "", ""]) && wrong(&What::NewCode, &["", "2", "2"]));
        // Every password and passcode is typed unseen, and only those.
        let secret = |what: &What| what.fields(true).iter().all(|(_, secret)| *secret);
        assert!([end, What::Remember { done: false }, What::NewCode, What::NoCode, What::Crypt(true)].iter().all(secret));
        assert!(!secret(&What::LoginEmail) && !secret(&What::LoginEmailCode(String::new())));
        // Two clear steps before an account goes
        assert!(What::Reset { sure: true }.ends() && !What::Reset { sure: false }.ends());
    }

    #[test]
    fn the_letter_about_a_ban_is_one_address() {
        let letter = banned_letter("+7 999&body=x");
        assert!(letter.starts_with("mailto:?to=login%40stel.com&subject=Banned%20phone%20number%3A%20%2B7%20999%26body%3Dx&"));
        assert_eq!(letter.matches("&body=").count(), 1);
        assert!(letter.is_ascii() && !letter.contains([' ', '\n']));
    }
}
