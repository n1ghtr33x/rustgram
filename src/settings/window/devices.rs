//! The devices of the account and the sites that it is used on, each with a
//! card of its own.

use super::*;
use crate::{
    kit::{boxes::Dialog, icons::icon, lang::t, theme::{c, userpic}},
    settings::account::Step,
    telegram::model,
    ui::rounded_avatar,
};
use gpui::{
    AnyElement, App, ClickEvent, Div, FontWeight, RenderOnce, Stateful, div, linear_color_stop, linear_gradient, px,
};
use std::path::PathBuf;
use tdlib_rs::{enums::SessionType, types};

/// The size of the pictures of devices
const DEVICE: f32 = 42.;
/// sessionBigUserpicSize
const BIG: f32 = 70.;

/// An icon in its colour and how many times larger, where the scale of the
/// screen is not at hand
#[derive(IntoElement)]
pub struct Glyph(pub &'static str, pub &'static str, pub f32);

impl RenderOnce for Glyph {
    fn render(self, window: &mut Window, _: &mut App) -> impl IntoElement {
        let Self(name, color, by) = self;
        let image = icon(name, c(color), window.scale_factor() * by);
        if by == 1. { image } else { image.size(px(DEVICE * by)) }
    }
}

/// IconForType, and a number with the colours of GradientForType
fn device_look(kind: &SessionType) -> (&'static str, i64) {
    match kind {
        SessionType::Windows => ("settings_device_desktop_win", 5),
        SessionType::Mac | SessionType::Apple => ("settings_device_desktop_mac", 5),
        SessionType::Ubuntu => ("settings_device_linux_ubuntu", 1),
        SessionType::Linux => ("settings_device_linux", 2),
        SessionType::Iphone => ("settings_device_phone_ios", 4),
        SessionType::Ipad => ("settings_device_tablet_ios", 4),
        SessionType::Android => ("settings_device_phone_android", 3),
        SessionType::Chrome => ("settings_device_web_chrome", 6),
        SessionType::Edge => ("settings_device_web_edge", 6),
        SessionType::Firefox => ("settings_device_web_firefox", 6),
        SessionType::Safari => ("settings_device_web_safari", 6),
        SessionType::Brave | SessionType::Opera | SessionType::Vivaldi => ("settings_device_web_other", 6),
        SessionType::Unknown | SessionType::Xbox => ("settings_device_other", 5),
    }
}

fn device_face(kind: &SessionType, size: f32) -> Div {
    let (name, colors) = device_look(kind);
    let (top, bottom) = userpic(colors);
    div()
        .flex_none()
        .size(px(size))
        .rounded_full()
        .bg(linear_gradient(180., linear_color_stop(top, 0.), linear_color_stop(bottom, 1.)))
        .child(Glyph(name, "historyPeerUserpicFg", size / DEVICE))
}

/// The parts that are there, with dots or commas between them
fn joined(parts: &[&str], by: &str) -> String {
    let there: Vec<&str> = parts.iter().map(|part| part.trim()).filter(|part| !part.is_empty()).collect();
    there.join(by)
}

/// LocationAndDate: the address when the place is not known
fn place_and_date(place: &str, address: &str, when: &str) -> String {
    joined(&[if place.is_empty() { address } else { place }, when], " • ")
}

/// Three lines about a device or a site: sessionListItem
fn listed(id: String, face: Div, height: f32, [name, about, place]: [String; 3]) -> Stateful<Div> {
    let quiet = div().truncate().text_color(c("windowSubTextFg")).child(place);
    plain_row(id).h(px(height)).py(px(0.)).justify_start().gap(px(15.)).child(face).child(
        div()
            .flex_1()
            .min_w_0()
            .pr(px(24.))
            .child(div().truncate().font_weight(FontWeight::SEMIBOLD).child(name))
            .child(div().truncate().child(about))
            .child(quiet),
    )
}

/// sessionTerminate
fn cross(press: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static) -> Stateful<Div> {
    let cross = div().id("cross").absolute().right(px(11.)).top(px(8.)).size(px(34.)).rounded_full();
    cross
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .hover(|s| s.bg(c("windowBgRipple")))
        .child(Glyph("simple_close", "smallCloseIconFg", 1.))
        .on_click(move |event, window, cx| {
            cx.stop_propagation();
            press(event, window, cx)
        })
}

/// SessionInfoBox and InfoBox: what is said of a device or a site. `window` is
/// the height of the whole window, less of which is left for a box.
fn card(window: f32, face: Div, name: String, about: String, facts: impl IntoIterator<Item = Div>) -> Div {
    /// The title and the buttons, with a little room around the box
    const AROUND: f32 = 136.;
    let line = || div().flex_none().w_full().truncate().text_center();
    let list = div()
        .id("card")
        .px(px(24.))
        .max_h(px((window - AROUND).max(100.)))
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .items_center()
        .child(face.mt(px(10.)).mb(px(7.)))
        .child(
            line()
                .text_size(px(20.))
                .line_height(px(28.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c("boxTitleFg"))
                .child(name),
        )
        .child(line().mb(px(19.)).text_color(c("windowSubTextFg")).child(about))
        .children(facts);
    div().mx(px(-24.)).child(crate::kit::scroll::scrolled("card-scroll", list, |bar| bar.solid().edges()))
}

/// AddSessionInfoRow
fn fact(sign: &'static str, label: &'static str, value: &str) -> Option<Div> {
    (!value.is_empty()).then(|| {
        let words = div().flex_1().min_w_0().child(value.to_string());
        div().flex_none().w_full().mb(px(8.)).flex().gap(px(13.)).child(Glyph(sign, "menuIconFg", 1.)).child(
            words.child(div().text_color(c("windowSubTextFg")).child(t(label))),
        )
    })
}

/// How sure the place is
fn guess(place: &str) -> Option<Div> {
    let about = || div().flex_none().w_full().mb(px(8.)).text_color(c("windowSubTextFg")).child(t("lng_sessions_location_about"));
    (!place.is_empty()).then(about)
}

fn app_of(session: &types::Session) -> String {
    joined(&[&session.application_name, &session.application_version], " ")
}

/// kMaxDeviceModelLength
pub const DEVICE_NAME: usize = 32;

impl Rustgram {
    // Devices

    /// How a device calls itself. This one has the name that it was given here.
    fn device_name(&self, session: &types::Session) -> String {
        match &self.layout.device {
            Some(name) if session.is_current => name.clone(),
            _ => session.device_model.clone(),
        }
    }

    /// ponytail: Telegram is told the name when the program starts, so another
    /// one waits for the next start.
    pub fn rename_device(&mut self, name: &str, cx: &mut Context<Self>) {
        let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(DEVICE_NAME).collect();
        let name = Some(name).filter(|name| !name.is_empty());
        if name != self.layout.device {
            self.change_layout(|layout| layout.device = name, cx);
            self.notify_user(t("own_device_renamed").into(), cx);
        }
    }

    pub fn sessions_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(sessions) = &settings.sessions else {
            return vec![note(t("lng_contacts_loading")).pt(px(14.)).into_any_element()];
        };
        let rename = row_link(
            t("lng_settings_rename_device"),
            cx.listener(|this, _, window, cx| this.ask_form(Step::Device, window, cx)),
        );
        let title = head(t("lng_sessions_header")).flex().justify_between();
        let mut body = vec![title.child(rename.font_weight(FontWeight::NORMAL)).into_any_element()];
        body.extend(self.device_rows(sessions, |session| session.is_current, cx));
        if sessions.iter().any(|session| !session.is_current) {
            body.extend([
                danger("end-sessions", t("lng_sessions_terminate_all"))
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.ask(Dialog::EndSession { id: None }, window, cx)
                    }))
                    .into_any_element(),
                note(t("lng_sessions_terminate_all_about")).into_any_element(),
            ]);
        }
        for (label, about, pending) in [
            ("lng_sessions_incomplete", "lng_sessions_incomplete_about", true),
            ("lng_sessions_other_header", "lng_sessions_about_apps", false),
        ] {
            let which = |session: &types::Session| !session.is_current && session.is_password_pending == pending;
            let rows = self.device_rows(sessions, which, cx);
            if !rows.is_empty() {
                body.extend([gap().into_any_element(), head(t(label)).into_any_element()]);
                body.extend(rows);
                body.push(note(t(about)).pt(px(8.)).into_any_element());
            } else if !pending {
                body.push(gap().into_any_element());
                body.push(note(t("lng_sessions_other_desc")).pt(px(14.)).into_any_element());
            }
        }
        let ttl = settings.idle.get(&Idle::Session).map_or("...".into(), |days| idle_name(*days));
        body.extend([
            gap().into_any_element(),
            head(t("lng_settings_terminate_title")).into_any_element(),
            row("session-ttl", t("lng_settings_terminate_if"), ttl)
                .on_click(cx.listener(|this, _, window, cx| this.ask(Dialog::Idle(Idle::Session), window, cx)))
                .into_any_element(),
        ]);
        body
    }

    fn device_rows(
        &self,
        sessions: &[types::Session],
        which: impl Fn(&types::Session) -> bool,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let row = |session: &types::Session| {
            let (id, own) = (session.id, session.is_current);
            let when = if own { String::new() } else { model::list_date(session.last_active_date as i64) };
            let words = [
                self.device_name(session),
                app_of(session),
                place_and_date(&session.location, &session.ip_address, &when),
            ];
            let end = cx.listener(move |this, _, window, cx| {
                this.ask(Dialog::EndSession { id: Some(id) }, window, cx)
            });
            listed(format!("session-{id}"), device_face(&session.r#type, DEVICE), 84., words)
                .when(!own, |el| el.child(cross(end)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.ask_form(Step::Session { id, own }, window, cx)
                }))
                .into_any_element()
        };
        sessions.iter().filter(|session| which(session)).map(row).collect()
    }

    pub fn session_card(&self, id: i64, cx: &mut Context<Self>) -> Option<Div> {
        let settings = self.settings.as_ref()?;
        let session = settings.sessions.iter().flatten().find(|session| session.id == id)?;
        // The reference has no such choice, the apps for phones do.
        let allowed = [
            ("session-calls", "own_session_calls", true, session.can_accept_calls),
            ("session-secrets", "own_session_secrets", false, session.can_accept_secret_chats),
        ]
        .map(|(row, label, calls, on)| {
            toggle(row, t(label), on)
                .on_click(cx.listener(move |this, _, _, cx| this.allow_session(id, calls, !on, cx)))
        });
        let facts = [
            fact("menu_devices", "lng_sessions_application", &app_of(session)),
            fact("menu_info", "lng_sessions_system", &joined(&[&session.platform, &session.system_version], " ")),
            fact("menu_ip_address", "lng_sessions_ip", &session.ip_address),
            fact("menu_payment_address", "lng_sessions_location", &session.location),
            guess(&session.location),
            (!session.is_password_pending).then(|| div().flex_none().w(px(320.)).mx(px(-24.)).children(allowed)),
        ];
        Some(card(
            settings.layer.window.get(),
            device_face(&session.r#type, BIG),
            self.device_name(session),
            model::date_time(session.last_active_date as i64),
            facts.into_iter().flatten(),
        ))
    }

    // Sites

    /// The picture of a person, a group or a channel
    pub fn face_of(&self, id: i64) -> Option<&PathBuf> {
        let photo = self.people.get(&id).and_then(|person| self.files.get(&person.photo));
        photo.or(self.chat(id).and_then(|chat| chat.photo.as_ref()))
    }

    fn site_look(&self, site: &types::ConnectedWebsite, size: f32) -> (Div, String) {
        let name = self.chat_name(site.bot_user_id);
        let name = if name.is_empty() { site.domain_name.clone() } else { name };
        // As a forum: PeerUserpicShape::Forum
        let face = rounded_avatar(site.bot_user_id, &name, self.face_of(site.bot_user_id), size, size * 0.3);
        (face, name)
    }

    pub fn sites_page(&self, settings: &Settings, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(sites) = &settings.sites else {
            return vec![note(t("lng_contacts_loading")).pt(px(14.)).into_any_element()];
        };
        if sites.is_empty() {
            return vec![note(t("lng_settings_logged_in_description")).pt(px(14.)).into_any_element()];
        }
        let mut body = vec![
            danger("leave-sites", t("lng_settings_disconnect_all"))
                .on_click(cx.listener(|this, _, window, cx| {
                    this.ask(Dialog::LeaveSite { id: 0, name: String::new() }, window, cx)
                }))
                .into_any_element(),
            note(t("lng_settings_logged_in_description")).into_any_element(),
            gap().into_any_element(),
            head(t("lng_settings_connected_title")).into_any_element(),
        ];
        body.extend(sites.iter().map(|site| {
            let id = site.id;
            let (face, name) = self.site_look(site, 32.);
            let words = [
                name,
                joined(&[&site.domain_name, &site.browser, &site.platform], ", "),
                place_and_date(&site.location, &site.ip_address, &model::list_date(site.last_active_date as i64)),
            ];
            listed(format!("site-{id}"), face, 72., words)
                .child(cross(cx.listener(move |this, _, window, cx| this.ask_leave_site(id, window, cx))))
                .on_click(cx.listener(move |this, _, window, cx| this.ask_form(Step::Site { id }, window, cx)))
                .into_any_element()
        }));
        body
    }

    pub fn ask_leave_site(&mut self, id: i64, window: &mut Window, cx: &mut Context<Self>) {
        let Some(site) = self.site(id) else { return };
        let (domain, bot) = (site.domain_name.clone(), site.bot_user_id);
        self.ask_form(Step::LeaveSite { id, domain, bot, block: false }, window, cx);
    }

    fn site(&self, id: i64) -> Option<&types::ConnectedWebsite> {
        self.settings.as_ref()?.sites.as_ref()?.iter().find(|site| site.id == id)
    }

    pub fn site_card(&self, id: i64) -> Option<Div> {
        let window = self.settings.as_ref()?.layer.window.get();
        let site = self.site(id)?;
        let (face, name) = self.site_look(site, BIG);
        let facts = [
            fact("menu_devices", "lng_sessions_browser", &joined(&[&site.browser, &site.platform], ", ")),
            fact("menu_ip_address", "lng_sessions_ip", &site.ip_address),
            fact("menu_payment_address", "lng_sessions_location", &site.location),
            guess(&site.location),
        ];
        Some(card(window, face, name, site.domain_name.clone(), facts.into_iter().flatten()))
    }
}
