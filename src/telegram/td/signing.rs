//! Signing in, step by step as Telegram asks.

use crate::kit::lang::{say, t};
use super::*;
use crate::{
    app::accounts::Ask,
    app::vault::{self, Door, door},
    kit::input::{InputEvent, TextInput},
    app::login::Login,
    settings::window::interface,
    ui::Rustgram,
};
use gpui::{Context};
use tdlib_rs::{
    enums::AuthorizationState,
    functions,
};

impl Rustgram {
    pub fn submit_password(&mut self, cx: &mut Context<Self>) {
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        if let Some(Login::Password { input, error, .. }) = &mut self.login {
            *error = None;
            let password = input.update(cx, |input, cx| input.take(cx));
            if !password.is_empty() {
                self.request(cx, functions::check_authentication_password(password, client));
            }
        }
    }

    /// The page for the cloud password of the account
    pub fn ask_password(&mut self, hint: String, email: Option<String>, cx: &mut Context<Self>) {
        (self.safety.tried, self.safety.reset) = (false, false);
        let input = cx.new(|cx| {
            TextInput::new(t("lng_connection_password_ph"), cx).masked()
        });
        cx.subscribe(&input, |this, _, event, cx| match event {
            InputEvent::Submitted => this.submit_password(cx),
            _ => cx.notify(),
        })
        .detach();
        self.login = Some(Login::Password { input, hint, error: None, email });
        cx.notify();
    }

    /// TDLib opens the base of the account, with the key if there is one.
    /// Before the passcode is entered it waits: the page for it is in front
    /// of everything, and begins this anew. A base may still be plain although
    /// there is a key, or the other way round, if something has come between:
    /// `vault::plan`. A key that does not fit leaves it as it is, so the other
    /// one is tried then.
    pub fn open_base(&mut self, cx: &mut Context<Self>) {
        let Some(td) = &self.td else { return };
        let (client, config) = (td.client, td.config.clone());
        let door = door();
        self.safety.shut = matches!(door, Door::Shut);
        let none = Some(String::new());
        let keys = match door {
            Door::Shut => return,
            Door::Plain => [none, vault::key().map(|key| key.word())],
            Door::With(key) => [Some(key.word()), none],
        };
        let data = folder(self.number);
        let device = self.layout.device.clone().unwrap_or_else(|| "Desktop".into());
        let open = move |key| {
            functions::set_tdlib_parameters(
                false,
                data.join("db").to_string_lossy().into_owned(),
                data.join("files").to_string_lossy().into_owned(),
                key,
                true,
                true,
                true,
                // Secret chats
                true,
                config.api_id,
                config.api_hash.clone(),
                interface::cloud().into(),
                device.clone(),
                String::new(),
                env!("CARGO_PKG_VERSION").into(),
                client,
            )
        };
        cx.spawn(async move |this, cx| {
            let mut refused = None;
            for key in keys.into_iter().flatten() {
                let plain = key.is_empty();
                let Err(error) = open(key).await else {
                    let _ = this.update(cx, |this, cx| this.opened(plain, cx));
                    return;
                };
                // Binlog: the base has another key.
                let other = error.message.contains("encryption key");
                refused = Some((error, other));
                if !other {
                    break;
                }
            }
            let Some((error, other)) = refused else { return };
            let _ = this.update(cx, |this, cx| {
                // Without the code such a base can only be deleted.
                this.safety.shut = other;
                if other && vault::come_back() {
                    return cx.emit(Ask::Lock);
                }
                this.on_error(error, cx);
                if other {
                    let folder = folder(this.number);
                    let words = say("own_the_key_does_not_fit", &[("folder", &folder.display())]);
                    this.login = Some(Login::Failed(words));
                }
                cx.notify();
            });
        })
        .detach();
        cx.spawn(async move |_, _| interface::aim(client).await).detach();
    }

    /// The base is open, with the key or without it.
    fn opened(&mut self, plain: bool, cx: &mut Context<Self>) {
        self.safety.plain = plain;
        if let Some(numbers) = self.all_plain(cx) {
            vault::forget(&numbers);
        }
        self.give_key(cx);
    }

    /// All accounts, if the base of each one has opened without the key
    pub fn all_plain(&self, cx: &Context<Self>) -> Option<Vec<u32>> {
        let others = self.room_others(cx);
        let all = others.iter().map(|view| view.read(cx)).chain([self]);
        let mains = all.filter(|view| view.windows.kind.is_none());
        mains.map(|view| view.safety.plain.then_some(view.number)).collect()
    }

    /// A base that has opened without the key gets it, if there is one. TDLib
    /// does that only for an account that is signed in, so this is asked for
    /// again whenever one is.
    pub fn give_key(&mut self, cx: &mut Context<Self>) {
        let ready = self.safety.plain && self.login.is_none();
        let (Some(client), Door::With(key)) = (self.client().filter(|_| ready), door()) else { return };
        let given = vault::rekey(key.word(), client, self.number);
        cx.spawn(async move |this, cx| match given.await {
            Ok(()) => drop(this.update(cx, |this, _| this.safety.plain = false)),
            Err(error) => {
                eprintln!("TDLib: {} {}", error.code, error.message);
                // The page of the passcode says that the chats are encrypted.
                let words = t("own_the_rest_is_encrypted_later");
                drop(this.update(cx, |this, cx| this.notify_user(words.into(), cx)))
            }
        })
        .detach();
    }

    pub fn on_auth(&mut self, state: AuthorizationState, cx: &mut Context<Self>) {
        let Some(td) = &self.td else { return };
        let client = td.client;
        if self.on_entry(&state, cx) {
            return;
        }
        match state {
            AuthorizationState::WaitTdlibParameters => self.open_base(cx),
            AuthorizationState::WaitPhoneNumber => {
                self.drop_web_data();
                let others = self.other_users(cx);
                self.request(cx, functions::request_qr_code_authentication(others, client));
            }
            AuthorizationState::WaitOtherDeviceConfirmation(s) => {
                self.login = Some(Login::Qr(s.link));
            }
            AuthorizationState::WaitPassword(s) => {
                let email =
                    s.has_recovery_email_address.then_some(s.recovery_email_address_pattern);
                self.ask_password(s.password_hint, email, cx);
            }
            AuthorizationState::Ready => {
                self.login = None;
                self.by_phone = false;
                self.give_key(cx);
                self.entry_send_picture(cx);
                self.load_lists(cx);
                self.load_stories(cx);
                self.load_recent(cx);
                self.want_notifications(cx);
                cx.emit(Ask::Ready);
            }
            AuthorizationState::LoggingOut => {
                self.by_phone = false;
                self.leaving_session = true;
                (self.settings, self.call) = (None, None);
                self.forget_web(cx);
                self.drop_boxes();
                self.login = Some(Login::Connecting);
            }
            AuthorizationState::Closed if self.leaving_session => cx.emit(Ask::Gone),
            AuthorizationState::Closing if self.leaving_session => {}
            AuthorizationState::Closing | AuthorizationState::Closed => {
                self.settings = None;
                self.close_all_web(cx);
                self.login = Some(Login::Failed(t("own_the_session_is_over_restart").into()));
            }
            _ => {
                self.login = Some(Login::Failed(
                    t("own_telegram_asks_for_a").into(),
                ));
            }
        }
    }
}
