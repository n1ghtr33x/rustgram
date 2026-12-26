//! Signing in: the QR code, the two-step password and first-run setup.

use crate::{
    app::entry::Want,
    kit::icons::icon,
    kit::input::TextInput,
    kit::lang::{t, tf},
    kit::theme::c,
    ui::{Rustgram, active_button},
};
use gpui::{
    Bounds, Context, Div, Entity, Focusable, FontWeight, Window, canvas, div, fill, point, prelude::*, px, size,
};
use qrcode::{Color, EcLevel, QrCode};

pub enum Login {
    /// No usable `config.toml` yet, with an explanation if it is invalid.
    NeedConfig(Option<String>),
    Connecting,
    Qr(String),
    /// The phone number, or a code
    Entry(crate::app::entry::Entry),
    Password {
        input: Entity<TextInput>,
        hint: String,
        error: Option<String>,
        /// How Telegram hints at the e-mail for a forgotten password, if there is one
        email: Option<String>,
    },
    Failed(String),
}

fn way(id: &'static str, label: &'static str) -> gpui::Stateful<Div> {
    let link = div().id(id).cursor_pointer().text_color(c("windowActiveTextFg")).child(label);
    // Tab stops at it, and Enter follows it.
    crate::ui::key_stop(link, "windowBgOver")
}

fn title(text: &'static str) -> Div {
    // introQrTitle
    div()
        .text_size(px(20.))
        .line_height(px(27.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("introTitleFg"))
        .child(text)
}

fn note(text: impl Into<gpui::SharedString>) -> Div {
    div()
        .max_w(px(340.))
        .line_height(px(20.))
        .text_center()
        .text_color(c("introDescriptionFg"))
        .child(text.into())
}

fn error(text: String) -> Div {
    note(text).text_color(c("attentionButtonFg"))
}

pub fn qr(link: &str, scale: f32) -> Div {
    let Ok(code) = QrCode::with_error_correction_level(link, EcLevel::Q) else {
        return error("Не удалось нарисовать QR-код".into());
    };
    let modules = code.width();
    let dark: Vec<bool> = code.to_colors().into_iter().map(|m| m == Color::Dark).collect();
    // introQrMaxSize 180, in whole device pixels so that the modules stay crisp
    let module = (180. * scale / modules as f32).floor().max(1.) / scale;
    let side = module * modules as f32;
    div()
        .relative()
        .p(px(12.)) // introQrBackgroundSkip
        .rounded(px(8.))
        .bg(gpui::white())
        .child(
            canvas(
                |_, _, _| (),
                move |bounds, _, window, _| {
                    for (i, _) in dark.iter().enumerate().filter(|(_, d)| **d) {
                        let (x, y) = ((i % modules) as f32, (i / modules) as f32);
                        window.paint_quad(fill(
                            Bounds::new(
                                bounds.origin + point(px(x * module), px(y * module)),
                                size(px(module), px(module)),
                            ),
                            gpui::black(),
                        ));
                    }
                },
            )
            .size(px(side)),
        )
        .child(
            div().absolute().inset_0().flex().items_center().justify_center().child(
                div()
                    .size(px(44.)) // introQrCenterSize
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(c("activeButtonBg"))
                    .child(icon("intro_qr_plane", c("activeButtonFg"), scale)),
            ),
        )
}

impl Rustgram {
    pub fn render_login(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let scale = window.scale_factor();
        // A new step has a new field, and nothing else could be typed in.
        if let Some(Login::Entry(entry)) = &self.login
            && self.root_focus.is_focused(window)
        {
            window.focus(&entry.field.focus_handle(cx), cx);
        }
        let page = div()
            .flex_1()
            .min_h_0()
            .w_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(16.))
            .bg(c("introBg"));
        let page = match self.login.as_ref() {
            None => page,
            Some(Login::Connecting) => page.child(note("Подключение...")),
            Some(Login::Failed(message)) => {
                page.child(title("Не удалось войти")).child(error(message.clone()))
            }
            Some(Login::NeedConfig(problem)) => page
                .child(title("Нужен ключ приложения"))
                .child(note(
                    "Получите api_id и api_hash на my.telegram.org, скопируйте файл \
                     config.example.toml под именем config.toml и впишите их туда.",
                ))
                .children(problem.clone().map(error))
                .child(
                    active_button("retry", "Готово, подключиться")
                        .on_click(cx.listener(|this, _, _, cx| this.connect(cx))),
                )
                .child(
                    div()
                        .id("demo")
                        .cursor_pointer()
                        .text_color(c("windowActiveTextFg"))
                        .child("Посмотреть на примере")
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_demo(None, window, cx)
                        })),
                ),
            Some(Login::Qr(link)) => {
                let steps = [
                    "Откройте Telegram на телефоне.",
                    "Перейдите в Настройки, затем Устройства, затем Подключить устройство.",
                    "Наведите телефон на этот экран, чтобы подтвердить вход.",
                ];
                page.child(qr(link, scale)).child(title("Быстрый вход по QR-коду")).child(
                    div().w(px(292.)).flex().flex_col().gap(px(8.)).children(
                        steps.into_iter().enumerate().map(|(i, step)| {
                            div()
                                .flex()
                                .child(div().flex_none().w(px(20.)).child(format!("{}.", i + 1)))
                                .child(div().flex_1().min_w_0().child(step))
                        }),
                    ),
                )
                .child(way("by-phone", "Войти по номеру телефона").on_click(
                    cx.listener(|this, _, window, cx| this.enter_by_phone(window, cx)),
                ))
            }
            Some(Login::Entry(entry)) => {
                let coded = matches!(entry.want, Want::Code | Want::EmailCode);
                page.child(title(entry.want.title()))
                    .child(note(entry.words.clone()))
                    .child(
                        div()
                            .w(px(300.))
                            .py(px(8.))
                            .border_b_2()
                            .border_color(c("activeLineFg"))
                            .text_size(px(16.))
                            .line_height(px(22.))
                            .child(entry.field.clone()),
                    )
                    .children(entry.error.clone().map(error))
                    .child(
                        active_button("entry", if entry.busy { "Подождите..." } else { "Продолжить" })
                            .w(px(300.))
                            .on_click(cx.listener(|this, _, _, cx| this.submit_entry(cx))),
                    )
                    .when(coded, |el| {
                        el.child(
                            way("entry-again", "Отправить код ещё раз")
                                .on_click(cx.listener(|this, _, _, cx| this.entry_again(cx))),
                        )
                    })
                    .child(
                        way("by-qr", "Войти по QR-коду")
                            .on_click(cx.listener(|this, _, _, cx| this.enter_by_qr(cx))),
                    )
            }
            Some(Login::Password { input, hint, error: problem, email }) => page
                .child(title("Облачный пароль"))
                .child(note("Аккаунт защищён двухэтапной аутентификацией. Введите пароль."))
                .child(
                    div()
                        .w(px(300.)) // introPassword
                        .py(px(8.))
                        .border_b_2()
                        .border_color(c("activeLineFg"))
                        .text_size(px(16.))
                        .line_height(px(22.))
                        .child(input.clone()),
                )
                .when(!hint.is_empty(), |el| el.child(note(tf("lng_signin_hint", &[("password_hint", hint)]))))
                .children(problem.clone().map(error))
                .child(
                    active_button("password", "Продолжить")
                        .w(px(300.))
                        .on_click(cx.listener(|this, _, _, cx| this.submit_password(cx))),
                )
                .child(match email.clone() {
                    Some(email) => div()
                        .id("forgot")
                        .cursor_pointer()
                        .text_color(c("windowActiveTextFg"))
                        .child(t("lng_signin_recover"))
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.forgot_password(true, email.clone(), window, cx)
                        }))
                        .into_any_element(),
                    None => note(
                        "К паролю не привязана почта. Если вы его забыли, сбросить его можно \
                         только в официальном приложении.",
                    )
                    .into_any_element(),
                }),
        };
        // Without a proxy there may be no way in at all.
        let reachable = !matches!(self.login, None | Some(Login::NeedConfig(_)));
        let page = page.when(reachable, |el| {
            el.child(
                div()
                    .id("login-proxy")
                    .cursor_pointer()
                    .text_color(c("windowActiveTextFg"))
                    .child("Прокси")
                    .on_click(cx.listener(|this, _, window, cx| this.ask_proxies(window, cx))),
            )
        });
        page.when(self.has_neighbours(), |el| {
            el.child(
                div()
                    .id("leave")
                    .cursor_pointer()
                    .text_color(c("windowActiveTextFg"))
                    .child("Назад к другому аккаунту")
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(crate::app::accounts::Ask::Leave))),
            )
        })
    }
}
