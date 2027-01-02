//! Signing in: the steps of intro_widget.cpp with their cover and their slide,
//! the QR code, the two-step password and first-run setup.

use crate::{
    app::accounts::Ask,
    app::entry::{Code, Entry, Extra, Name, Robot, Want},
    app::keys::typed,
    app::phone::Phone,
    app::safety::{What, left_words},
    kit::anim,
    kit::boxes::button,
    kit::icons::icon,
    kit::input::{self, Paste, TextInput},
    kit::lang::{say, t, tf},
    kit::theme::c,
    ui::{Rustgram, title_height, active_button, key_stop},
};
use gpui::{
    AnimationExt, AnyElement, Bounds, Context, Div, Entity, FocusHandle, Focusable, FontWeight, KeyDownEvent,
    SharedString, Stateful, Window, canvas, div, fill, linear_color_stop, linear_gradient, point, prelude::*, px,
    size,
};
use qrcode::{Color, EcLevel, QrCode};
use std::{
    hash::{DefaultHasher, Hash, Hasher},
    time::Instant,
};

#[derive(Clone)]
pub enum Login {
    /// No usable `config.toml` yet, with an explanation if it is invalid.
    NeedConfig(Option<String>),
    Connecting,
    /// The page with the cover that the way in begins with. It is only
    /// drawn: what is asked for meanwhile is the QR code.
    Start,
    Qr(String),
    /// The phone number, or a code
    Entry(Entry),
    Password {
        input: Entity<TextInput>,
        hint: String,
        error: Option<String>,
        /// How Telegram hints at the e-mail for a forgotten password, if there is one
        email: Option<String>,
    },
    Failed(String),
}

impl Login {
    /// The place of a step on the way in. The other pages are no steps.
    fn step(&self) -> Option<u8> {
        Some(match self {
            Login::Start => 0,
            Login::Qr(_) => 1,
            Login::Entry(entry) => match entry.want {
                Want::Phone => 2,
                Want::Email => 3,
                Want::Code => 4,
                Want::EmailCode => 5,
                Want::Name => 7,
            },
            Login::Password { .. } => 6,
            Login::NeedConfig(_) | Login::Connecting | Login::Failed(_) => return None,
        })
    }
}

/// introStepWidth and introStepHeight: the part of a page that slides
const STEP: (f32, f32) = (380., 384.);
/// introCoverHeight
const COVER: f32 = 208.;
/// introSlideDuration and introCoverDuration
const SLIDE: u64 = 200;

/// What the pages for signing in remember from one frame to the next. It
/// is forgotten when the account is signed in.
#[derive(Default)]
pub struct Intro {
    /// Whether the page with the cover was left for the QR code
    started: bool,
    /// The step that was drawn last. A page that is no step leaves none.
    shown: Option<Login>,
    /// The step before it while it leaves, since when, and whether the way
    /// leads back
    before: Option<(Login, Instant, bool)>,
    /// The words of the main button, which it keeps while it sinks
    next: &'static str,
}

impl Intro {
    /// Takes note of the step that is drawn now. Returns the step that
    /// leaves, how much of its time has passed and whether the way leads
    /// back: Widget::historyMove. However long the step before was shown,
    /// the new one slides into its place.
    fn follow(&mut self, step: &Login, now: Instant) -> Option<(Login, f32, bool)> {
        if let Some(last) = self.shown.replace(step.clone())
            && last.step() != step.step()
        {
            let back = step.step() < last.step();
            self.before = Some((last, now, back));
        }
        // The steps after the QR code are reached through the cover.
        self.started |= step.step() > Some(1);
        let (before, since, back) = self.before.clone()?;
        let passed = anim::progress(since, SLIDE);
        if passed >= 1. {
            self.before = None;
            return None;
        }
        Some((before, passed, back))
    }

    /// A page that is no step is drawn: the next step only appears.
    fn leave_steps(&mut self) {
        (self.shown, self.before) = (None, None);
    }
}

/// Step::contentTop: where a step begins in a page of this height.
fn content_top(height: f32, cover: bool) -> f32 {
    // introHeight and introStepTopMin
    let top = ((height - 406.) / 2.).max(76.);
    if !cover {
        return top;
    }
    // introNextTop, introContentTopAdd, windowMinHeight and introStepHeightFull
    let added = 1. - ((top + 266. + 30. - 480.) / (590. - 480.)).clamp(0., 1.);
    top + (added * 30.).round()
}

/// defaultLinkButton
fn way(id: &'static str, label: &'static str) -> Stateful<Div> {
    let link = div().id(id).cursor_pointer().text_color(c("windowActiveTextFg")).child(label);
    // Tab stops at it, and Enter follows it.
    key_stop(link, "windowBgOver")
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

fn note(text: impl Into<SharedString>) -> Div {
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

/// A line of a step that is as wide as the step and stands in its middle.
fn across(top: f32) -> Div {
    div().absolute().left_0().w_full().top(px(top)).flex().justify_center()
}

/// introTitle and introDescription of a step without a cover
fn heading(title: &'static str, words: String) -> [Div; 2] {
    // contentLeft and buttonRadius; introTitleTop and introDescriptionTop
    let title = div()
        .absolute()
        .left(px(44.))
        .top(px(1.))
        .text_size(px(17.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(c("introTitleFg"))
        .child(title);
    let line = div().absolute().left(px(44.)).top(px(34.)).w(px(300.)).line_height(px(20.));
    [title, line.text_color(c("introDescriptionFg")).child(SharedString::from(words))]
}

/// A name for what an animation belongs to: it begins anew with new words.
fn named(name: &'static str, words: &str) -> (&'static str, u64) {
    let mut hasher = DefaultHasher::new();
    words.hash(&mut hasher);
    (name, hasher.finish())
}

/// introError: what went wrong, in the colour of the description. With
/// `fades` it comes as a FadeWrap does.
fn trouble(text: &str, top: f32, centered: bool, fades: bool) -> AnyElement {
    let words = SharedString::from(text.to_string());
    let label = match centered {
        // Step::updateLabelsPosition: a centred one is as wide as the step.
        true => across(top).child(div().text_center().child(words)),
        false => div().absolute().left(px(44.)).top(px(top)).w(px(300.)).child(words),
    };
    let label = label.line_height(px(20.)).text_color(c("introDescriptionFg"));
    if !fades {
        return label.into_any_element();
    }
    let id = named("intro-error", text);
    anim::show_as(id, anim::FADE_WRAP_DURATION, anim::linear, label, |el, t| el.opacity(t)).into_any_element()
}

/// introCountry and introPassword: a field of 300 by 61 whose text of 16
/// stands 27 from the top, over a line that is 1 thick, 2 with the focus,
/// and of activeLineFgError after a wrong answer: InputField::showError.
fn field(input: &Entity<TextInput>, wrong: bool) -> Div {
    field_at(input, 3., wrong)
}

/// The same with other margins at the sides of the text
fn field_at(input: &Entity<TextInput>, side: f32, wrong: bool) -> Div {
    let input = crate::kit::field::field(input).intro(side).wrong(wrong);
    div().absolute().left(px(40.)).w(px(300.)).h(px(61.)).child(input)
}

pub fn qr(link: &str, scale: f32) -> Div {
    qr_code(link, scale, false)
}

/// With `fade` a code that has come becomes solid in fadeWrapDuration, and
/// so does every code after it: PrepareQrWidget.
// ponytail: the code before it is gone at once and not kept under the new
// one while that fades in; it is the same picture but for its token.
fn qr_code(link: &str, scale: f32, fade: bool) -> Div {
    let Ok(code) = QrCode::with_error_correction_level(link, EcLevel::Q) else {
        return error(t("own_could_not_draw_the").into());
    };
    let modules = code.width();
    let dark: Vec<bool> = code.to_colors().into_iter().map(|m| m == Color::Dark).collect();
    // introQrMaxSize 180, in whole device pixels so that the modules stay crisp
    let module = (180. * scale / modules as f32).floor().max(1.) / scale;
    let side = module * modules as f32;
    let picture = canvas(
        |_, _, _| (),
        move |bounds, _, window, _| {
            for (i, _) in dark.iter().enumerate().filter(|(_, d)| **d) {
                let (x, y) = ((i % modules) as f32, (i / modules) as f32);
                window.paint_quad(fill(
                    Bounds::new(bounds.origin + point(px(x * module), px(y * module)), size(px(module), px(module))),
                    gpui::black(),
                ));
            }
        },
    )
    .size(px(side));
    let picture = div().child(picture);
    let picture = match fade {
        true => {
            let id = named("qr-in", link);
            anim::show_as(id, anim::FADE_WRAP_DURATION, anim::linear, picture, |el, t| el.opacity(t)).into_any_element()
        }
        false => picture.into_any_element(),
    };
    div()
        .relative()
        .p(px(12.)) // introQrBackgroundSkip
        .rounded(px(8.))
        .bg(gpui::white())
        .child(picture)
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

/// Step::paintCover: the band of the first page, of which the share `shown`
/// is seen. It leaves upwards, its clouds to the sides, and its plane flies
/// off to the right when `flies`.
fn cover(width: f32, shown: f32, flies: bool, scale: f32) -> Div {
    let hidden = COVER * (1. - shown);
    // introCoverMaxWidth and introCoverIconsMinSkip; the clouds are 240 and 280 wide.
    let (mut left, mut right) = (0., 0.);
    if width < 880. {
        let skip = 120. + (880. - 240. - 280. - 120.) * (width - STEP.0) / (880. - STEP.0);
        let outside = skip + 240. + 280. - width;
        left = (-outside / 2.).trunc();
        right = -outside - left;
    }
    if shown < 1. {
        left = (shown * (left + 240.)).round() - 240.;
        right = (shown * (right + 280.)).round() - 280.;
    }
    // introCoverIconLeft and introCoverIconTop; the plane is 202 wide.
    let plane = ((width - 202.) / 2.).trunc() - 50. + if flies { hidden } else { 0. };
    let layers = [
        ("intro_plane_trace", "introCoverPlaneTrace"),
        ("intro_plane_inner", "introCoverPlaneInner"),
        ("intro_plane_outer", "introCoverPlaneOuter"),
        ("intro_plane_top", "introCoverPlaneTop"),
    ];
    let band = div()
        .absolute()
        .left_0()
        .top(px(-hidden))
        .w(px(width))
        .h(px(COVER))
        .bg(linear_gradient(180., linear_color_stop(c("introCoverTopBg"), 0.), linear_color_stop(c("introCoverBottomBg"), 1.)))
        .child(icon("intro_left", c("introCoverIconsFg"), scale).absolute().left(px(left)).bottom_0())
        .child(icon("intro_right", c("introCoverIconsFg"), scale).absolute().right(px(right)).bottom_0())
        .children(layers.map(|(name, color)| icon(name, c(color), scale).absolute().left(px(plane)).top(px(46.))));
    div().absolute().left_0().top_0().w(px(width)).h(px(COVER - hidden)).overflow_hidden().child(band)
}

impl Rustgram {
    /// CodeInput: cells of 40 by 50 with 10 between them, for a digit each.
    /// The cell of the next digit has the colour of what is active, and a
    /// wrong code leaves all of them red until something is typed.
    fn intro_cells(
        &self,
        code: &Code,
        focus: &FocusHandle,
        live: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let focused = focus.is_focused(window);
        let mut moving = false;
        let cells = code.digits.iter().enumerate().map(|(i, digit)| {
            let border = match (code.wrong, focused && i == code.at) {
                (true, _) => "activeLineFgError",
                (false, true) => "windowActiveTextFg",
                (false, false) => "windowBgRipple",
            };
            // Shaker: the cell that says no, or all of them after a wrong code
            let shaken = code.shaken.filter(|(cell, _)| cell.is_none_or(|cell| cell == i));
            let passed = shaken.map_or(1., |(_, since)| anim::progress(since, anim::SHAKE_DURATION));
            moving |= passed < 1.;
            // A digit comes up from a fifth of the cell below while it becomes solid.
            let digit = digit.map(|digit| {
                let sign = div().relative().child(digit.to_string());
                if !live {
                    return sign.into_any_element();
                }
                let come = gpui::Animation::new(anim::span(anim::UNIVERSAL_DURATION));
                let id = ("digit", usize::from(digit));
                sign.with_animation(id, come, |el, t| el.opacity(t).top(px(10. * (1. - t)))).into_any_element()
            });
            div()
                .id(("code-cell", i))
                .relative()
                .left(px(anim::shake(passed)))
                .flex_none()
                .w(px(40.))
                .h(px(50.))
                .rounded(px(8.)) // boxRadius
                .border_2()
                .border_color(c(border))
                .bg(c("windowBgOver"))
                .flex()
                .items_center()
                .justify_center()
                .text_size(px(20.)) // introCodeDigitFont
                .text_color(c("windowFg"))
                .children(digit)
                .on_click(cx.listener(move |this, _, window, cx| this.entry_code_at(i, window, cx)))
        });
        let cells: Vec<_> = cells.collect();
        if moving {
            window.request_animation_frame();
        }
        div()
            .id("code")
            .track_focus(focus)
            .absolute()
            // contentLeft less shakeShift and lineWidth, and the skip before the first cell
            .left(px(45.))
            .top(px(114.)) // introStepFieldTop and three of introPhoneTop
            .flex()
            .gap(px(10.)) // introCodeDigitSkip
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                let stroke = &event.keystroke;
                let held = stroke.modifiers;
                if held.control || held.alt || held.platform {
                    return;
                }
                let digits = |text: &str| text.bytes().all(|sign| sign.is_ascii_digit());
                let key = match typed(stroke) {
                    Some(sign) if digits(sign) => sign,
                    // What Shift makes of a digit is no digit.
                    Some(_) if digits(&stroke.key) => return,
                    _ => stroke.key.as_str(),
                };
                if this.entry_code_key(key, cx) {
                    cx.stop_propagation();
                }
            }))
            .on_action(cx.listener(|this, _: &Paste, _, cx| this.entry_code_paste(cx)))
            .children(cells)
    }

    /// PhoneWidget: the country over its code and the number.
    fn intro_phone(&self, entry: &Entry, phone: &Phone, window: &Window, cx: &mut Context<Self>) -> Div {
        let scale = window.scale_factor();
        let wrong = entry.error.is_some();
        let known = phone.code.read(cx).text().len() > 1;
        let name = match &phone.country {
            Some(country) => country.name.clone(),
            None => t(if known { "lng_bad_country_code" } else { "lng_country_code" }).into(),
        };
        // introCountry with introCountryIcon at introCountryIconPosition
        let country = div()
            .id("country")
            .absolute()
            .left(px(40.))
            .top(px(96.))
            .w(px(300.))
            .h(px(61.))
            .cursor_pointer()
            .text_size(px(16.))
            .line_height(px(22.))
            .child(div().absolute().left(px(3.)).right(px(30.)).top(px(27.)).truncate().child(name))
            .child(icon("intro_country_dropdown", c("menuIconFg"), scale).absolute().right(px(8.)).top(px(37.)))
            .child(div().absolute().left_0().right_0().bottom_0().h(px(1.)).bg(c("inputBorderFg")));
        let country = key_stop(country, "windowBgOver")
            .on_click(cx.listener(|this, _, window, cx| this.ask_country(window, cx)));
        // The dashes stand behind the digits, which take their place unseen.
        let typed = entry.field.read(cx).text().to_string();
        let rest = div()
            .absolute()
            .left(px(12.))
            .top(px(27.))
            .text_size(px(16.))
            .line_height(px(22.))
            .flex()
            .child(div().opacity(0.).child(SharedString::from(typed)))
            .child(div().text_color(c("placeholderFg")).child(phone.rest.replace(' ', "\u{a0}")));
        let to_code = phone.code.clone();
        // introPhoneTop, and introCountryCode and introPhone side by side
        let number = field_at(&entry.field, 12., wrong).left(px(115.)).w(px(225.)).top(px(163.));
        let number = number.child(rest).on_action(cx.listener(move |_, _: &input::Backspace, window, cx| {
            // frontBackspaceEvent: out of an empty number into the code
            window.focus(&to_code.focus_handle(cx), cx);
        }));
        div().child(country).child(field(&phone.code, wrong).w(px(64.)).top(px(163.))).child(number)
    }

    /// SignupWidget: the names under one another, and beside the words the
    /// circle for a picture.
    fn intro_name(&self, entry: &Entry, name: &Name, scale: f32, cx: &mut Context<Self>) -> Div {
        let wrong = entry.error.is_some();
        let picture = self.safety.picture.clone();
        // introPhotoTop, at the right end of the fields
        let circle = div()
            .id("new-photo")
            .absolute()
            .left(px(340. - 76.))
            .top(px(10.))
            .size(px(76.))
            .rounded_full()
            .overflow_hidden()
            .cursor_pointer()
            .bg(c("activeButtonBg"))
            .flex()
            .items_center()
            .justify_center();
        let circle = key_stop(circle, "activeButtonBgOver")
            .child(match picture {
                Some(path) => gpui::img(path).size_full().rounded_full().into_any_element(),
                None => icon("settings_photo", c("activeButtonFg"), scale).into_any_element(),
            })
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, _, cx| this.entry_picture(event.position(), cx)));
        // introStepFieldTop, and introPhoneTop under the first name
        div()
            .child(circle)
            .child(field(&entry.field, wrong).top(px(96.)))
            .child(field(&name.last, false).top(px(163.)))
    }

    /// What a step shows in its 380 by 384, which slide as one. A step that
    /// is not `live` is leaving: nothing in it appears anew.
    fn intro_step(&self, page: &Login, live: bool, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let scale = window.scale_factor();
        let step = div().absolute().w(px(STEP.0)).h(px(STEP.1));
        match page {
            // introCoverTitle and introCoverDescription
            Login::Start => step
                .child(
                    across(136.)
                        .text_size(px(22.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(c("introTitleFg"))
                        .child("Rustgram"),
                )
                .child(
                    across(174.)
                        .text_size(px(15.))
                        .line_height(px(24.))
                        .text_center()
                        .text_color(c("introDescriptionFg"))
                        .child(t("own_intro_about")),
                ),
            Login::Qr(link) => {
                let steps = [t("lng_intro_qr_step1"), t("lng_intro_qr_step2"), t("lng_intro_qr_step3")];
                // introQrTop, introQrTitleTop, introQrStepsTop with introQrStepMargins, introQrSkipTop
                step.child(across(-18.).child(qr_code(link, scale, live)))
                    .child(across(196.).child(title(t("lng_intro_qr_title"))))
                    .child(
                        div().absolute().left(px(44.)).top(px(232.)).w(px(292.)).children(
                            steps.into_iter().enumerate().map(|(i, step)| {
                                let number = div().flex_none().w(px(20.)).font_weight(FontWeight::SEMIBOLD);
                                div()
                                    .mt(px(8.))
                                    .flex()
                                    .child(number.child(format!("{}.", i + 1)))
                                    .child(div().flex_1().min_w_0().child(step))
                            }),
                        ),
                    )
                    .child(
                        across(360.).child(
                            way("by-phone", t("lng_intro_qr_phone"))
                                .on_click(cx.listener(|this, _, window, cx| this.enter_by_phone(window, cx))),
                        ),
                    )
                    // One and a half lines lower: QrWidget::setupControls
                    .children(self.passkeys_there().then(|| {
                        let busy = self.safety.passkey_busy;
                        across(386.).child(
                            way("by-passkey", t(if busy { "own_intro_wait" } else { "lng_intro_qr_passkey" }))
                                .on_click(cx.listener(|this, _, window, cx| this.enter_by_passkey(window, cx))),
                        )
                    }))
            }
            Login::Entry(entry) => {
                let coded = matches!(entry.want, Want::Code | Want::EmailCode);
                let fragment = matches!(entry.extra, Extra::Fragment(_));
                let wrong = entry.error.is_some();
                // introStepFieldTop; under a code the link and then the error
                let input = match (&entry.code, &entry.phone) {
                    (Some((code, focus)), _) => self.intro_cells(code, focus, live, window, cx).into_any_element(),
                    (_, Some(phone)) => self.intro_phone(entry, phone, window, cx).into_any_element(),
                    _ if let Extra::Name(name) = &entry.extra => self.intro_name(entry, name, scale, cx).into_any_element(),
                    _ => field(&entry.field, wrong).top(px(96.)).into_any_element(),
                };
                let below = if entry.code.is_some() { 114. + 50. } else { 96. + 61. };
                // introLinkTop
                let line = || div().absolute().left(px(44.)).top(px(below + 24.));
                let again = coded.then(|| match (entry.robot.words(Instant::now()), entry.robot) {
                    // CodeWidget::updateDescText: only Fragment has this code.
                    _ if fragment => Some(line().child(
                        way("entry-fragment", t("lng_intro_fragment_button"))
                            .on_click(cx.listener(|this, _, _, cx| this.entry_fragment(cx))),
                    )),
                    // The owner of the e-mail is asked while the time passes.
                    _ if let Extra::Email { wait, runs } = entry.extra => Some(match runs {
                        true => {
                            let words = say("own_the_email_is_reset_in", &[("duration", &left_words(wait.into()))]);
                            line().w(px(300.)).line_height(px(20.)).text_color(c("introDescriptionFg")).child(words)
                        }
                        false => line().child(way("entry-email", t("own_i_cannot_open_this_email")).on_click(
                            cx.listener(move |this, _, window, cx| this.safety_ask(What::NoEmail(wait), window, cx)),
                        )),
                    }),
                    (Some(words), _) => Some(line().text_color(c("introDescriptionFg")).child(words)),
                    (_, Robot::Silent(false)) => None,
                    _ => Some(line().child(
                        way("entry-again", t("own_intro_code_again"))
                            .on_click(cx.listener(|this, _, _, cx| this.entry_again(cx))),
                    )),
                });
                let again = again.flatten();
                // introErrorBelowLinkTop and introErrorTop; the error of the phone is centred
                let problem = entry.error.as_deref().map(|text| match entry.want {
                    Want::Phone | Want::Name => trouble(text, 235., true, live),
                    _ if coded => trouble(text, 220., false, live),
                    _ => trouble(text, 235., false, live),
                });
                let to_qr = (entry.want == Want::Phone).then(|| {
                    // introQrLoginLinkTop
                    across(368.).child(
                        way("by-qr", t("lng_phone_to_qr")).on_click(cx.listener(|this, _, _, cx| this.enter_by_qr(cx))),
                    )
                });
                let title = if fragment { t("lng_intro_fragment_title") } else { entry.want.title() };
                step.children(heading(title, (entry.words)()))
                    .child(input)
                    .children(again)
                    .children(problem)
                    .children(to_qr)
            }
            Login::Password { input, hint, error: wrong, email } => {
                let email = email.clone();
                let forgot = way("forgot", t("lng_signin_recover")).on_click(cx.listener(move |this, _, window, cx| {
                    match email.clone() {
                        Some(email) => {
                            this.safety.tried = true;
                            this.forgot_password(true, email, window, cx)
                        }
                        // MakeInformBox of PasswordCheckWidget::toRecover
                        None => this.safety_lost("lng_signin_no_email_forgot", window, cx),
                    }
                }));
                // The page for the code of the e-mail is a box here, so what
                // helps without that e-mail stands under the link to it.
                let lost = (self.safety.tried && !self.safety.reset).then(|| {
                    way("try-password", t("lng_signin_try_password")).on_click(cx.listener(|this, _, window, cx| {
                        this.safety_lost("lng_signin_cant_email_forgot", window, cx)
                    }))
                });
                // introPasswordTop, introPasswordHintTop, the link under the field of a code
                let hint = (!hint.is_empty()).then(|| {
                    let words = tf("lng_signin_hint", &[("password_hint", hint)]);
                    div().absolute().left(px(44.)).top(px(151.)).w(px(300.)).text_color(c("windowFg")).child(words)
                });
                step.children(heading(t("lng_signin_title"), t("lng_signin_desc").into()))
                    .child(field(input, wrong.is_some()).top(px(74.)))
                    .children(hint)
                    .child(div().absolute().left(px(44.)).top(px(96. + 61. + 24.)).child(forgot))
                    .children(lost.map(|lost| div().absolute().left(px(44.)).top(px(200.)).child(lost)))
                    .children(wrong.as_deref().map(|text| trouble(text, 220., false, live)))
            }
            Login::NeedConfig(_) | Login::Connecting | Login::Failed(_) => step,
        }
    }

    /// Whether the cover is shown in the place of the QR code: the way in
    /// begins with it, unless another account is behind it.
    fn intro_covered(&self) -> bool {
        matches!(self.login, Some(Login::Qr(_))) && !self.intro.started && !self.has_neighbours()
    }

    /// The account is signed in: nothing of the pages on the way is kept.
    pub fn intro_forget(&mut self) {
        self.intro = Intro::default();
    }

    /// Widget::backRequested, which Esc asks for too: a step back, and from
    /// the first one to the other account or to the cover. Nothing moves
    /// while a step slides.
    pub fn intro_back(&mut self, cx: &mut Context<Self>) {
        if self.intro.before.is_some() {
            return;
        }
        match &self.login {
            Some(Login::Qr(_)) if self.has_neighbours() => cx.emit(Ask::Leave),
            Some(Login::Qr(_)) => self.intro.started = false,
            Some(Login::Entry(_) | Login::Password { .. }) => self.enter_by_qr(cx),
            _ => {}
        }
        cx.notify();
    }

    /// Step::submit of the step that is shown: its main button, and Enter
    /// and the space bar while no field has the keys.
    pub fn intro_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.intro.before.is_some() {
            return;
        }
        let covered = self.intro_covered();
        match &self.login {
            // StartWidget::submit and QrWidget::submit
            Some(Login::Qr(_)) if covered => self.intro.started = true,
            Some(Login::Qr(_)) => self.enter_by_phone(window, cx),
            Some(Login::Entry(_)) => self.submit_entry(cx),
            Some(Login::Password { .. }) if self.client().is_some() => self.submit_password(cx),
            // In the example every password but the code of the example is wrong.
            Some(Login::Password { input, .. }) => match input.update(cx, |input, cx| input.take(cx)).as_str() {
                "12345" => self.login = None,
                _ => {
                    if let Some(Login::Password { error, .. }) = &mut self.login {
                        *error = Some(t("lng_signin_bad_password").into());
                    }
                }
            },
            _ => {}
        }
        cx.notify();
    }

    /// A page of the way in: its step in the middle, the cover of the first
    /// one above, and around them the buttons that stay while steps change.
    fn intro_page(&mut self, page: Login, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let scale = window.scale_factor();
        let area = window.viewport_size();
        let (width, height) = (area.width.as_f32(), area.height.as_f32() - title_height());
        let leaving = self.intro.follow(&page, Instant::now());
        if leaving.is_some() {
            window.request_animation_frame();
        }
        let covered = |page: &Login| matches!(page, Login::Start);
        let top = |page: &Login| content_top(height, covered(page));
        let left = ((width - STEP.0) / 2.).trunc();
        // The step that leaves lies under a shield: it is only a picture.
        let place = |step: Div, page: &Login, x: f32, y: f32, solid: f32| {
            step.left(px(left + x)).top(px(top(page) + y)).opacity(solid)
        };
        let gone = |step: Div| step.id("step-before").child(div().absolute().inset_0().occlude());
        // How much of the cover is seen, and where the buttons under it are.
        let mut cover_shown = f32::from(u8::from(covered(&page)));
        let mut next_top = top(&page);
        let mut steps = Vec::new();
        match &leaving {
            None => steps.push(place(self.intro_step(&page, true, window, cx), &page, 0., 0., 1.).id("step")),
            // Step::paintAnimated: the cover comes along easeOutCirc and goes
            // linearly. The words of the first page fade, and what the other
            // step shows goes down out of the window, or comes up from there.
            Some((before, passed, _)) if covered(before) != covered(&page) => {
                let comes = covered(&page);
                let progress = if comes { anim::ease_out_circ(*passed) } else { *passed };
                cover_shown = if comes { progress } else { 1. - progress };
                next_top = top(before) + (top(&page) - top(before)) * progress;
                let sunk = |page: &Login, hidden: f32| if covered(page) { 0. } else { (height - top(page)) * hidden };
                let old = self.intro_step(before, false, window, cx);
                steps.push(gone(place(old, before, 0., sunk(before, progress), 1. - progress)));
                let new = self.intro_step(&page, true, window, cx);
                steps.push(place(new, &page, 0., sunk(&page, 1. - progress), progress).id("step"));
            }
            // SlideAnimation::state: the step that leaves goes aside along
            // easeInCirc and fades along easeOutCirc; the new one comes the
            // other way round.
            Some((before, passed, back)) => {
                let (out, into) = (anim::ease_out_circ(*passed), anim::ease_in_circ(*passed));
                let side = if *back { -STEP.0 } else { STEP.0 };
                let old = self.intro_step(before, false, window, cx);
                steps.push(gone(place(old, before, -side * into, 0., 1. - out)));
                let new = self.intro_step(&page, true, window, cx);
                steps.push(place(new, &page, side * (1. - out), 0., into).id("step"));
            }
        }
        let label = match &page {
            Login::Start => Some(t("lng_start_msgs")),
            Login::Qr(_) => None,
            Login::Entry(entry) if entry.busy => Some(t("own_intro_wait")),
            Login::Password { .. } => Some(t("lng_intro_submit")),
            Login::Entry(entry) if entry.want == Want::Name => Some(t("lng_intro_finish")),
            _ => Some(t("lng_intro_next")),
        };
        // introNextButton at introNextTop. A step without it lets it sink by
        // introNextSlide while it fades: Widget::setupNextButton.
        self.intro.next = label.unwrap_or(self.intro.next);
        let next = active_button("intro-next", self.intro.next).w(px(300.));
        let next = match label {
            Some(_) => key_stop(next, "activeButtonBgOver")
                .on_click(cx.listener(|this, _, window, cx| this.intro_next(window, cx)))
                .into_any_element(),
            None => next.into_any_element(),
        };
        let next = across(0.).child(next);
        let next = anim::follow("intro-next", [f32::from(u8::from(label.is_some()))], anim::SLIDE_DURATION, next, move |el, [shown]| {
            el.top(px(next_top + 266. + 200. * (1. - shown))).opacity(shown)
        });
        // introBackButton and introSettingsButton: they stand under the cover
        // while it is there.
        let controls = COVER * cover_shown;
        let back = (!covered(&page)).then(|| {
            div()
                .id("intro-back")
                .absolute()
                .left_0()
                .top(px(controls))
                .size(px(56.))
                .flex()
                .items_center()
                .justify_center()
                .cursor_pointer()
                .child(anim::ripple_of("ripple", anim::Shape::Circle(20.), "windowBgOver"))
                .child(icon("box_button_back", c("menuIconFg"), scale))
                .on_click(cx.listener(|this, _, _, cx| this.intro_back(cx)))
        });
        let settings = (!covered(&page)).then(|| {
            // introSettingsSkip
            div().absolute().right(px(10.)).top(px(controls + 10.)).child(
                button("login-settings", t("lng_menu_settings").to_uppercase(), "lightButtonFg")
                    .on_click(cx.listener(|this, _, window, cx| this.open_settings(window, cx))),
            )
        });
        // introResetBottom and introTermsBottom: they stand by the end of the window.
        let foot = match &page {
            Login::Password { .. } if self.safety.reset => Some(self.reset_button(cx)),
            Login::Entry(Entry { extra: Extra::Name(Name { terms: Some(_), .. }), .. }) => {
                let link = t("lng_terms_signup_link");
                let words = tf("lng_terms_signup", &[("link", link)]);
                let from = words.find(link).unwrap_or(0);
                let look = gpui::HighlightStyle { color: Some(c("windowActiveTextFg")), ..Default::default() };
                let styled = gpui::StyledText::new(words).with_highlights([(from..from + link.len(), look)]);
                let words = div().id("terms-link").cursor_pointer().text_center().line_height(px(20.)).child(styled);
                let words = key_stop(words.text_color(c("introDescriptionFg")), "windowBgOver");
                let words = words.on_click(cx.listener(|this, _, window, cx| this.entry_terms(window, cx)));
                Some(words.into_any_element())
            }
            _ => None,
        };
        let foot = foot.map(|foot| div().absolute().left_0().w_full().bottom(px(20.)).flex().justify_center().child(foot));
        div()
            .flex_1()
            .min_h_0()
            .w_full()
            .relative()
            .overflow_hidden()
            .bg(c("introBg"))
            .children((cover_shown > 0.).then(|| cover(width, cover_shown, !covered(&page), scale)))
            .children(steps)
            .child(next)
            // introNextButton is 42 high, and the link stands its own height below.
            .children((foot.is_none() && label.is_some()).then(|| self.interface_offer(next_top + 266. + 42. + 18., cx)).flatten())
            .children(foot)
            .children(back.map(|back| key_stop(back, "windowBgOver")))
            .children(settings)
    }

    pub fn render_login(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        // The country was chosen, or its code is whole.
        if let Some(Login::Entry(Entry { phone: Some(phone), field, .. })) = &mut self.login
            && self.dialog.is_none()
            && std::mem::take(&mut phone.on)
        {
            window.focus(&field.focus_handle(cx), cx);
        }
        // Enter among the names of a new account goes from one to the other.
        if let Some(Login::Entry(Entry { extra: Extra::Name(name), field, .. })) = &mut self.login
            && let Some(last) = name.to_last.take()
        {
            window.focus(&if last { &name.last } else { &*field }.focus_handle(cx), cx);
        }
        self.safety_pending(window, cx);
        // A new step has a new field, and nothing else could be typed in.
        if self.root_focus.is_focused(window) {
            match &self.login {
                Some(Login::Entry(Entry { code: Some((_, cells)), .. })) => window.focus(cells, cx),
                Some(Login::Entry(entry)) => window.focus(&entry.field.focus_handle(cx), cx),
                Some(Login::Password { input, .. }) => window.focus(&input.focus_handle(cx), cx),
                _ => {}
            }
        }
        let step = match &self.login {
            Some(Login::Qr(_)) if self.intro_covered() => Some(Login::Start),
            Some(login) => login.step().map(|_| login.clone()),
            None => None,
        };
        if let Some(step) = step {
            return self.intro_page(step, window, cx);
        }
        self.intro.leave_steps();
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
            Some(Login::Connecting) => page.child(note(t("lng_connecting"))),
            Some(Login::Failed(message)) => {
                page.child(title(t("lng_url_auth_phone_toast_bad_title"))).child(error(message.clone()))
            }
            Some(Login::NeedConfig(problem)) => page
                .child(title(t("own_an_application_key_is")))
                .child(note(
                    t("own_get_api_id_and"),
                ))
                .children(problem.clone().map(error))
                .child(
                    active_button("retry", t("own_done_connect"))
                        .on_click(cx.listener(|this, _, _, cx| this.connect(cx))),
                )
                .child(
                    div()
                        .id("demo")
                        .cursor_pointer()
                        .text_color(c("windowActiveTextFg"))
                        .child(t("own_look_at_an_example"))
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.show_demo(None, window, cx)
                        })),
                ),
            _ => page,
        };
        // Without a proxy there may be no way in at all.
        let reachable = !matches!(self.login, None | Some(Login::NeedConfig(_)));
        let page = page.when(reachable, |el| {
            el.child(
                div()
                    .id("login-proxy")
                    .cursor_pointer()
                    .text_color(c("windowActiveTextFg"))
                    .child(t("own_proxy"))
                    .on_click(cx.listener(|this, _, window, cx| this.ask_proxies(window, cx))),
            )
        });
        page.when(self.has_neighbours(), |el| {
            el.child(
                div()
                    .id("leave")
                    .cursor_pointer()
                    .text_color(c("windowActiveTextFg"))
                    .child(t("own_back_to_the_other"))
                    .on_click(cx.listener(|_, _, _, cx| cx.emit(Ask::Leave))),
            )
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps_slide_into_the_place_of_each_other() {
        let start = Instant::now();
        let later = |seconds| start + std::time::Duration::from_secs(seconds);
        let mut intro = Intro::default();
        // The first step has nothing before it.
        assert!(intro.follow(&Login::Start, start).is_none() && !intro.started);
        // The next one slides into its place, however long the first was
        // looked at: the answer of Telegram takes its time.
        let leaving = intro.follow(&Login::Qr("a".into()), later(6));
        assert!(matches!(leaving, Some((Login::Start, _, false))) && !intro.started);
        // And back, after the slide is over.
        intro.before = None;
        let leaving = intro.follow(&Login::Start, later(60));
        assert!(matches!(leaving, Some((Login::Qr(_), _, true))));
        // A new code is the same step.
        intro.before = None;
        intro.follow(&Login::Qr("b".into()), later(61));
        intro.before = None;
        assert!(intro.follow(&Login::Qr("c".into()), later(62)).is_none());
        // After a page that is no step, a step only appears.
        intro.leave_steps();
        assert!(intro.follow(&Login::Start, later(63)).is_none());
        // introHeight in the middle, not higher than introStepTopMin, and
        // lower by up to introContentTopAdd under the cover of a low window.
        assert_eq!((content_top(744., false), content_top(480., false)), (169., 76.));
        assert_eq!((content_top(480., true), content_top(744., true), content_top(1000., true)), (106., 199., 297.));
    }
}
