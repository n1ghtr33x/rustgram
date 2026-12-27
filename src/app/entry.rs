//! Signing in by phone number, step by step as Telegram asks.

use crate::{
    settings::account::{describe, explain, phone_number},
    kit::input::{InputEvent, TextInput},
    kit::lang::t,
    app::login::Login,
    ui::Rustgram,
};
use gpui::{AppContext, Context, Entity, FocusHandle, Focusable, Window};
use std::time::Instant;
use tdlib_rs::{
    enums::{AuthenticationCodeType, AuthorizationState, EmailAddressAuthentication},
    functions, types,
};

/// What Telegram waits for
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Phone,
    Code,
    Email,
    EmailCode,
}

#[derive(Clone)]
pub struct Entry {
    pub want: Want,
    pub field: Entity<TextInput>,
    /// The cells of a code whose length is known, in the place of the field,
    /// and their focus
    pub code: Option<(Code, FocusHandle)>,
    pub words: String,
    pub error: Option<String>,
    pub busy: bool,
}

/// CodeInput of intro_code_input.cpp: a code that is typed digit by digit,
/// every digit into a cell of its own.
#[derive(Clone)]
pub struct Code {
    pub digits: Vec<Option<u8>>,
    /// The cell that the next digit goes into
    pub at: usize,
    /// The code was wrong, and nothing was typed since
    pub wrong: bool,
    /// The cell that shakes, or all of them, and since when
    pub shaken: Option<(Option<usize>, Instant)>,
}

impl Code {
    fn new(length: usize) -> Self {
        // kMaxDigitsCount
        Self { digits: vec![None; length.clamp(1, 32)], at: 0, wrong: false, shaken: None }
    }

    fn collected(&self) -> String {
        self.digits.iter().flatten().map(|digit| char::from(b'0' + digit)).collect()
    }

    fn first_empty(&self) -> Option<usize> {
        self.digits.iter().position(Option::is_none)
    }

    /// requestCode: the code if it is whole; otherwise its first empty cell shakes.
    fn whole(&mut self) -> Option<String> {
        let empty = self.first_empty();
        self.shaken = empty.map(|at| (Some(at), Instant::now()));
        empty.is_none().then(|| self.collected())
    }

    /// processDigit: returns the code when its last digit has come.
    fn digit(&mut self, digit: u8) -> Option<String> {
        let count = self.digits.len();
        self.digits[self.at] = Some(digit);
        self.at = (self.at + 1) % count;
        if self.at != 0 {
            return None;
        }
        self.at = self.first_empty().unwrap_or(count - 1);
        self.first_empty().is_none().then(|| self.collected())
    }

    /// insertCodeAndSubmit: the digits of a text that was pasted.
    fn paste(&mut self, text: &str) -> Option<String> {
        let digits = text.chars().filter_map(|sign| sign.to_digit(10)).take(self.digits.len());
        let mut pasted = 0;
        for (cell, digit) in self.digits.iter_mut().zip(digits) {
            *cell = Some(digit as u8);
            pasted += 1;
        }
        if pasted == 0 {
            return None;
        }
        self.at = self.first_empty().unwrap_or(self.digits.len() - 1);
        self.first_empty().is_none().then(|| self.collected())
    }

    /// showError: the cells are empty again, and all of them shake.
    fn refuse(&mut self) {
        self.digits.fill(None);
        (self.at, self.wrong, self.shaken) = (0, true, Some((None, Instant::now())));
    }

    /// CodeInput::keyPressEvent. Returns whether the key was one of its own,
    /// and the code if the key has made it whole.
    fn key(&mut self, key: &str) -> (bool, Option<String>) {
        let (count, at) = (self.digits.len(), self.at);
        let mut whole = None;
        match key {
            "down" | "right" | "space" => self.at = (at + 1) % count,
            "up" | "left" => self.at = (at + count - 1) % count,
            "delete" => self.digits[at] = None,
            "backspace" => {
                // An empty cell lets the one before it be emptied.
                let was = self.digits[at].take();
                self.at = at.saturating_sub(1);
                if was.is_none() {
                    self.digits[self.at] = None;
                }
            }
            "enter" => whole = self.whole(),
            "home" | "pageup" => self.at = 0,
            "end" | "pagedown" => self.at = count - 1,
            _ => match key.as_bytes() {
                [digit @ b'0'..=b'9'] => whole = self.digit(digit - b'0'),
                // A letter is no digit: the cell says no.
                [b'a'..=b'z'] => self.shaken = Some((Some(at), Instant::now())),
                _ => return (false, None),
            },
        }
        self.wrong = false;
        (true, whole)
    }
}

/// How many signs the code has, when Telegram tells.
fn code_length(kind: &AuthenticationCodeType) -> usize {
    use AuthenticationCodeType as Kind;
    let length = match kind {
        Kind::TelegramMessage(code) => code.length,
        Kind::Sms(code) => code.length,
        Kind::Call(code) => code.length,
        Kind::MissedCall(code) => code.length,
        Kind::Fragment(code) => code.length,
        Kind::FirebaseAndroid(code) => code.length,
        Kind::FirebaseIos(code) => code.length,
        // A word, a phrase or the number of a call that is not answered
        _ => 0,
    };
    length.max(0) as usize
}

impl Want {
    pub fn title(self) -> &'static str {
        match self {
            Want::Phone => t("lng_phone_title"),
            Want::Code => t("own_intro_code_title"),
            Want::Email => t("lng_intro_email_setup_title"),
            Want::EmailCode => t("own_intro_email_code_title"),
        }
    }

    fn hint(self) -> &'static str {
        match self {
            Want::Phone => "Номер вместе с кодом страны, например +7...",
            Want::Code | Want::EmailCode => "Код",
            Want::Email => "Адрес почты",
        }
    }
}

impl Rustgram {
    /// A step that asks for something. With `digits` it is a code of that
    /// length, typed into cells.
    fn show_entry(&mut self, want: Want, words: String, digits: usize, cx: &mut Context<Self>) {
        let code = (digits > 0).then(|| (Code::new(digits), cx.focus_handle().tab_stop(true)));
        let field = cx.new(|cx| TextInput::new(want.hint(), cx));
        cx.subscribe(&field, |this, _, event, cx| match event {
            InputEvent::Submitted => this.submit_entry(cx),
            InputEvent::Changed => {
                if let Some(Login::Entry(entry)) = &mut this.login {
                    entry.error = None;
                }
                cx.notify();
            }
            _ => {}
        })
        .detach();
        self.login = Some(Login::Entry(Entry { want, field, code, words, error: None, busy: false }));
        cx.notify();
    }

    /// A key that went down while the cells of the code have the focus.
    /// Returns whether it was theirs.
    pub fn entry_code_key(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let Some(Login::Entry(Entry { code: Some((code, _)), busy: false, error, .. })) = &mut self.login else {
            return false;
        };
        let (own, whole) = code.key(key);
        if own {
            *error = None;
            cx.notify();
        }
        if whole.is_some() {
            self.submit_entry(cx);
        }
        own
    }

    /// Ctrl+V in the cells: the digits of what was copied, and on with a whole code.
    pub fn entry_code_paste(&mut self, cx: &mut Context<Self>) {
        let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        let Some(Login::Entry(Entry { code: Some((code, _)), busy: false, .. })) = &mut self.login else { return };
        let whole = code.paste(&text);
        (code.wrong, code.shaken) = (false, None);
        cx.notify();
        if whole.is_some() {
            self.submit_entry(cx);
        }
    }

    /// A click on a cell: the next digit goes there.
    pub fn entry_code_at(&mut self, at: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(Login::Entry(Entry { code: Some((code, focus)), .. })) = &mut self.login {
            code.at = at;
            window.focus(focus, cx);
            cx.notify();
        }
    }

    fn ask_number(&mut self, cx: &mut Context<Self>) {
        let words = "Сторонним программам Telegram не всегда присылает SMS: код может прийти в \
                     сам Telegram на другом устройстве.";
        self.show_entry(Want::Phone, words.into(), 0, cx);
    }

    /// Telegram's steps on the way in. Returns whether it was one of them.
    pub fn on_entry(&mut self, state: &AuthorizationState, cx: &mut Context<Self>) -> bool {
        match state {
            AuthorizationState::WaitPhoneNumber if self.by_phone => self.ask_number(cx),
            AuthorizationState::WaitCode(state) => {
                let info = &state.code_info;
                let words = format!("+{}. {}", info.phone_number, describe(&info.r#type));
                self.show_entry(Want::Code, words, code_length(&info.r#type), cx);
            }
            AuthorizationState::WaitEmailAddress(_) => self.show_entry(
                Want::Email,
                "Telegram просит привязать почту. На неё придёт код для входа.".into(),
                0,
                cx,
            ),
            AuthorizationState::WaitEmailCode(state) => {
                let (to, digits) = (&state.code_info.email_address_pattern, state.code_info.length.max(0) as usize);
                self.show_entry(Want::EmailCode, format!("Мы отправили код на {to}."), digits, cx);
            }
            AuthorizationState::WaitRegistration(_) => {
                self.ask_number(cx);
                self.entry_failed(
                    "На этом номере ещё нет аккаунта. Создайте его в Telegram на телефоне.".into(),
                    cx,
                );
            }
            // The client was closed to begin anew with the phone number.
            AuthorizationState::Closing if self.by_phone => {}
            AuthorizationState::Closed if self.by_phone => self.connect(cx),
            _ => return false,
        }
        true
    }

    pub fn entry_failed(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(Login::Entry(entry)) = &mut self.login {
            (entry.busy, entry.error) = (false, Some(text));
            // CodeWidget::showCodeError
            if let Some((code, _)) = &mut entry.code {
                code.refuse();
            }
        }
        cx.notify();
    }

    pub fn submit_entry(&mut self, cx: &mut Context<Self>) {
        let Some(Login::Entry(entry)) = &mut self.login else { return };
        if entry.busy {
            return;
        }
        let text = match &mut entry.code {
            // CodeInput::requestCode: a code with empty cells is not sent.
            Some((code, _)) => match code.whole() {
                Some(code) => code,
                None => return cx.notify(),
            },
            None => entry.field.read(cx).text().trim().to_string(),
        };
        let want = entry.want;
        let phone = phone_number(&text);
        let problem = match want {
            Want::Phone if phone.is_none() => "Введите номер целиком, вместе с кодом страны",
            Want::Email if !text.contains('@') => "Введите адрес почты",
            _ if text.is_empty() => "Введите код",
            _ => "",
        };
        if !problem.is_empty() {
            self.entry_failed(problem.into(), cx);
            return;
        }
        (entry.busy, entry.error) = (true, None);
        cx.notify();
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            match want {
                Want::Phone => self.show_entry(
                    Want::Code,
                    format!("{}. В примере код всегда 12345.", phone.unwrap_or_default()),
                    5,
                    cx,
                ),
                _ if text == "12345" => self.login = None,
                _ => self.entry_failed(t("lng_bad_code").into(), cx),
            }
            return;
        };
        cx.spawn(async move |this, cx| {
            let result = match want {
                Want::Phone => {
                    let phone = phone.unwrap_or_default();
                    functions::set_authentication_phone_number(phone, None, client).await
                }
                Want::Code => functions::check_authentication_code(text, client).await,
                Want::Email => functions::set_authentication_email_address(text, client).await,
                Want::EmailCode => {
                    let code = types::EmailAddressAuthenticationCode { code: text };
                    let code = EmailAddressAuthentication::Code(code);
                    functions::check_authentication_email_code(code, client).await
                }
            };
            // The next step comes as an update.
            if let Err(error) = result {
                eprintln!("TDLib: {} {}", error.code, error.message);
                let _ = this.update(cx, |this, cx| {
                    this.entry_failed(explain(&error.message), cx)
                });
            }
        })
        .detach();
    }

    pub fn entry_again(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        cx.spawn(async move |this, cx| {
            let result = functions::resend_authentication_code(None, client).await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(()) => {}
                Err(error) if error.message.contains("can't be resent") => this.entry_failed(
                    "Пока нельзя отправить код ещё раз, подождите немного".into(),
                    cx,
                ),
                Err(error) => this.entry_failed(explain(&error.message), cx),
            });
        })
        .detach();
    }

    /// From the QR code to the phone number. TDLib allows it only from the start.
    pub fn enter_by_phone(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.by_phone = true;
        match self.td.as_ref().map(|td| td.client) {
            Some(client) => {
                self.login = Some(Login::Connecting);
                self.attempt("Не получилось начать вход заново", cx, functions::close(client));
            }
            None => {
                self.ask_number(cx);
                if let Some(Login::Entry(entry)) = &self.login {
                    window.focus(&entry.field.focus_handle(cx), cx);
                }
            }
        }
        cx.notify();
    }

    pub fn enter_by_qr(&mut self, cx: &mut Context<Self>) {
        self.by_phone = false;
        let others = self.other_users(cx);
        match self.td.as_ref().map(|td| td.client) {
            Some(client) => {
                self.request(cx, functions::request_qr_code_authentication(others, client))
            }
            None => self.login = Some(Login::Qr("tg://login?token=primer".into())),
        }
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(code: &mut Code, keys: &[&str]) -> Option<String> {
        keys.iter().fold(None, |_, key| code.key(key).1)
    }

    #[test]
    fn a_code_is_typed_cell_by_cell() {
        let mut code = Code::new(5);
        // The last digit makes the code whole, and the cursor stays on it.
        assert_eq!(typed(&mut code, &["1", "2", "3", "4"]), None);
        assert_eq!(typed(&mut code, &["5"]).as_deref(), Some("12345"));
        assert_eq!(code.at, 4);
        // Backspace empties the cell, then the one before it.
        typed(&mut code, &["backspace", "backspace"]);
        assert_eq!((code.collected().as_str(), code.at), ("123", 2));
        // The arrows go round, Delete leaves a hole, and Enter with a hole
        // shakes the first empty cell and sends nothing.
        typed(&mut code, &["left", "left", "left"]);
        assert_eq!(code.at, 4);
        assert_eq!(typed(&mut code, &["home", "delete", "enter"]), None);
        assert_eq!(code.shaken.map(|(cell, _)| cell), Some(Some(0)));
        // A digit at the end goes on to the first hole.
        typed(&mut code, &["end", "9"]);
        assert_eq!((code.collected().as_str(), code.at), ("239", 0));
        // A letter is not typed, and other keys are not its own.
        assert_eq!(code.key("q"), (true, None));
        assert_eq!(code.key("tab"), (false, None));
        // What is pasted loses all but its digits, and a whole code is sent.
        assert_eq!(code.paste("Code: 54-321.").as_deref(), Some("54321"));
        assert_eq!(code.paste("no digits"), None);
        code.refuse();
        assert_eq!((code.collected().as_str(), code.at, code.wrong), ("", 0, true));
        assert_eq!(code.paste("77").as_deref(), None);
        assert_eq!((code.collected().as_str(), code.at), ("77", 2));
    }
}
