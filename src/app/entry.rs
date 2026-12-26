//! Signing in by phone number, step by step as Telegram asks.

use crate::{
    settings::account::{describe, explain, phone_number},
    kit::input::{InputEvent, TextInput},
    app::login::Login,
    ui::Rustgram,
};
use gpui::{AppContext, Context, Entity, Focusable, Window};
use tdlib_rs::{
    enums::{AuthorizationState, EmailAddressAuthentication},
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

pub struct Entry {
    pub want: Want,
    pub field: Entity<TextInput>,
    pub words: String,
    pub error: Option<String>,
    pub busy: bool,
}

impl Want {
    pub fn title(self) -> &'static str {
        match self {
            Want::Phone => "Вход по номеру телефона",
            Want::Code => "Введите код",
            Want::Email => "Почта для входа",
            Want::EmailCode => "Код из письма",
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
    pub fn show_entry(&mut self, want: Want, words: String, cx: &mut Context<Self>) {
        let field = cx.new(|cx| TextInput::new(want.hint(), cx));
        // Tab comes back to the field from the links below it.
        let _ = field.focus_handle(cx).tab_stop(true);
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
        self.login = Some(Login::Entry(Entry { want, field, words, error: None, busy: false }));
        cx.notify();
    }

    fn ask_number(&mut self, cx: &mut Context<Self>) {
        let words = "Сторонним программам Telegram не всегда присылает SMS: код может прийти в \
                     сам Telegram на другом устройстве.";
        self.show_entry(Want::Phone, words.into(), cx);
    }

    /// Telegram's steps on the way in. Returns whether it was one of them.
    pub fn on_entry(&mut self, state: &AuthorizationState, cx: &mut Context<Self>) -> bool {
        match state {
            AuthorizationState::WaitPhoneNumber if self.by_phone => self.ask_number(cx),
            AuthorizationState::WaitCode(state) => {
                let info = &state.code_info;
                let words = format!("+{}. {}", info.phone_number, describe(&info.r#type));
                self.show_entry(Want::Code, words, cx);
            }
            AuthorizationState::WaitEmailAddress(_) => self.show_entry(
                Want::Email,
                "Telegram просит привязать почту. На неё придёт код для входа.".into(),
                cx,
            ),
            AuthorizationState::WaitEmailCode(state) => {
                let to = &state.code_info.email_address_pattern;
                self.show_entry(Want::EmailCode, format!("Мы отправили код на {to}."), cx);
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
        }
        cx.notify();
    }

    pub fn submit_entry(&mut self, cx: &mut Context<Self>) {
        let Some(Login::Entry(entry)) = &mut self.login else { return };
        if entry.busy {
            return;
        }
        let (want, text) = (entry.want, entry.field.read(cx).text().trim().to_string());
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
                    cx,
                ),
                _ if text == "12345" => self.login = None,
                _ => self.entry_failed("Неверный код".into(), cx),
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