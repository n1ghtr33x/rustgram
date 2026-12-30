//! Signing in, step by step as Telegram asks.

use crate::kit::lang::t;
use super::*;
use crate::{
    app::accounts::Ask,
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

    pub fn on_auth(&mut self, state: AuthorizationState, cx: &mut Context<Self>) {
        let Some(td) = &self.td else { return };
        let (client, config) = (td.client, td.config.clone());
        if self.on_entry(&state, cx) {
            return;
        }
        match state {
            AuthorizationState::WaitTdlibParameters => {
                let data = folder(self.number);
                self.request(
                    cx,
                    functions::set_tdlib_parameters(
                        false,
                        data.join("db").to_string_lossy().into_owned(),
                        data.join("files").to_string_lossy().into_owned(),
                        String::new(),
                        true,
                        true,
                        true,
                        // Secret chats
                        true,
                        config.api_id,
                        config.api_hash,
                        interface::cloud().into(),
                        self.layout.device.clone().unwrap_or_else(|| "Desktop".into()),
                        String::new(),
                        env!("CARGO_PKG_VERSION").into(),
                        client,
                    ),
                );
                cx.spawn(async move |_, _| interface::aim(client).await).detach();
            }
            AuthorizationState::WaitPhoneNumber => {
                self.drop_web_data();
                let others = self.other_users(cx);
                self.request(cx, functions::request_qr_code_authentication(others, client));
            }
            AuthorizationState::WaitOtherDeviceConfirmation(s) => {
                self.login = Some(Login::Qr(s.link));
            }
            AuthorizationState::WaitPassword(s) => {
                let input = cx.new(|cx| {
                    TextInput::new(t("lng_connection_password_ph"), cx).masked()
                });
                cx.subscribe(&input, |this, _, event, cx| match event {
                    InputEvent::Submitted => this.submit_password(cx),
                    _ => cx.notify(),
                })
                .detach();
                let email =
                    s.has_recovery_email_address.then_some(s.recovery_email_address_pattern);
                self.login =
                    Some(Login::Password { input, hint: s.password_hint, error: None, email });
            }
            AuthorizationState::Ready => {
                self.login = None;
                self.by_phone = false;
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
