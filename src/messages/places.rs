//! Places on a map and contacts among the messages.

use crate::kit::lang::say;
use crate::{
    kit::boxes::Dialog,
    kit::emoji,
    kit::icons::icon,
    kit::lang::t,
    telegram::model::{self, Card, CardKind, Message},
    kit::theme::c,
    ui::{RowContext, Rustgram, avatar},
};
use gpui::{
    Context, Div, FontWeight, ObjectFit, Stateful, Window, div, img, prelude::*, px,
};
use std::collections::HashSet;
use tdlib_rs::{
    enums::{Chat, File, InputMessageContent, MessageContent},
    functions, types,
};

/// The size of a map; its picture has twice as many pixels.
const MAP: (f32, f32) = (300., 150.);
const ZOOM: i32 = 15;
const CONTACT: f32 = 250.;
/// Telegram counts in seconds, and this many mean without an end.
const ENDLESS: i32 = i32::MAX;

/// The same place always has the same key.
pub type Key = (i64, i64);

pub fn key(latitude: f64, longitude: f64) -> Key {
    let part = |degrees: f64| (degrees * 100_000.).round() as i64;
    (part(latitude), part(longitude))
}

/// Finds a place in what was pasted: two numbers, or the address of a map.
pub fn read(text: &str) -> Option<(f64, f64)> {
    let text = text.trim().replace("%2C", ",").replace("%2c", ",");
    // The first two numbers after a sign
    let after = |sign: &str| {
        let rest = &text[text.find(sign)? + sign.len()..];
        let mut parts = rest.split([',', '/', '&', '!', ';', '?', 'z']);
        let mut next = || parts.next()?.trim_start_matches("4d").trim().parse::<f64>().ok();
        Some((next()?, next()?))
    };
    let fits = |(latitude, longitude): (f64, f64)| {
        (latitude.abs() <= 90. && longitude.abs() <= 180.).then_some((latitude, longitude))
    };
    if !text.contains("://") && !text.starts_with("geo:") {
        let text = text.trim_matches(['(', ')']);
        let (first, second) = match text.split_once([',', ';']) {
            Some(parts) if text.matches(',').count() <= 1 => parts,
            // Commas may stand inside the numbers.
            _ => text.split_once(", ").or_else(|| text.split_once(' '))?,
        };
        let number = |part: &str| {
            part.trim().trim_end_matches('°').replace(',', ".").parse::<f64>().ok()
        };
        return fits((number(first)?, number(second)?));
    }
    // Yandex and 2GIS name the longitude first.
    let turned = text.contains("yandex.") || text.contains("2gis.");
    if turned {
        let signs = ["whatshere[point]=", "whatshere%5Bpoint%5D=", "pt=", "ll=", "/geo/", "?m="];
        let (longitude, latitude) = signs.iter().find_map(|sign| after(sign))?;
        return fits((latitude, longitude));
    }
    let map = || {
        // `#map=17/55.75/37.62`
        let rest = &text[text.find("#map=")? + 5..];
        let mut parts = rest.split('/').skip(1);
        let mut next = || parts.next()?.split('&').next()?.parse::<f64>().ok();
        Some((next()?, next()?))
    };
    let marker = || {
        let value = |name: &str| {
            let rest = &text[text.find(name)? + name.len()..];
            rest.split(['&', '#']).next()?.parse::<f64>().ok()
        };
        Some((value("mlat=")?, value("mlon=")?))
    };
    ["!3d", "geo:", "?q=", "&q=", "query=", "ll=", "/@", "/place/", "/search/"]
        .iter()
        .find_map(|sign| after(sign))
        .or_else(marker)
        .or_else(map)
        .and_then(fits)
}

/// How long a location is shared.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Live {
    /// It stays the same
    No,
    Until(i64),
    Always,
}

impl Live {
    fn new(period: i32, left: i32, now: i64) -> Self {
        match (period, left) {
            (0, _) => Self::No,
            (ENDLESS, 1..) | (_, ENDLESS) => Self::Always,
            // Zero when it is over
            (_, left) => Self::Until(if left > 0 { now + left as i64 } else { 0 }),
        }
    }

    pub fn goes_on(self, now: i64) -> bool {
        match self {
            Self::No => false,
            Self::Always => true,
            Self::Until(end) => end > now,
        }
    }

    fn about(self, now: i64) -> Option<String> {
        match self {
            Self::No => None,
            Self::Always => Some(t("own_updates_until_turned_off").into()),
            Self::Until(end) if end > now => {
                Some(say("own_updates_until", &[("value", &model::clock(end))]))
            }
            Self::Until(_) => Some(t("own_the_sharing_is_over").into()),
        }
    }
}

/// What stands in the bubble for such a message.
pub fn card(content: &MessageContent) -> Option<Card> {
    let place = |at: &types::Location, title: &str, about: &str, live| CardKind::Place {
        latitude: at.latitude,
        longitude: at.longitude,
        title: title.into(),
        about: about.into(),
        live,
    };
    let kind = match content {
        MessageContent::MessageLocation(m) => {
            let live = Live::new(m.live_period, m.expires_in, model::now());
            let title = if live == Live::No { t("lng_info_location_label") } else { t("lng_live_location") };
            place(&m.location, title, "", live)
        }
        MessageContent::MessageVenue(m) => {
            let title = if m.venue.title.is_empty() { t("lng_stories_widget_location") } else { &m.venue.title };
            place(&m.venue.location, title, &m.venue.address, Live::No)
        }
        MessageContent::MessageContact(m) => {
            let contact = &m.contact;
            let name = format!("{} {}", contact.first_name, contact.last_name);
            let name = name.trim();
            CardKind::Contact {
                user: contact.user_id,
                name: if name.is_empty() { t("lng_in_dlg_contact") } else { name }.into(),
                phone: phone(&contact.phone_number),
            }
        }
        _ => return None,
    };
    Some(Card { file: 0, size: 0, kind })
}

/// The number with a plus, whether or not it came with one.
fn phone(number: &str) -> String {
    let number = number.trim();
    match number.chars().next() {
        Some(first) if first.is_ascii_digit() => format!("+{number}"),
        _ => number.into(),
    }
}

/// The width such a card wants inside the bubble.
pub fn width(kind: &CardKind) -> Option<f32> {
    match kind {
        CardKind::Place { .. } => Some(MAP.0),
        CardKind::Contact { .. } => Some(CONTACT),
        _ => None,
    }
}

/// The page with a map, as Telegram Desktop opens it.
fn address(latitude: f64, longitude: f64) -> String {
    format!("https://maps.google.com/maps?q={latitude:.6},{longitude:.6}&z=16")
}

/// The inside of the bubble of a place or contact.
pub fn row(message: &Message, kind: &CardKind, out: bool, context: &RowContext) -> Option<Stateful<Div>> {
    match kind {
        CardKind::Place { .. } => Some(place_row(message, kind, out, context)),
        CardKind::Contact { .. } => Some(contact_row(message, kind, out, context)),
        _ => None,
    }
}

fn place_row(message: &Message, kind: &CardKind, out: bool, context: &RowContext) -> Stateful<Div> {
    let id = message.id as u64;
    let base = div().id(("place", id)).flex_none();
    let CardKind::Place { latitude, longitude, title, about, live } = kind else { return base };
    let (latitude, longitude) = (*latitude, *longitude);
    let scale = context.scale;
    let faint = c(if out { "mediaOutFg" } else { "mediaInFg" });
    let picture = context
        .maps
        .get(&key(latitude, longitude))
        .and_then(|file| context.files.get(file))
        .cloned();
    let about = live.about(model::now()).unwrap_or_else(|| match about.as_str() {
        "" => format!("{latitude:.5}, {longitude:.5}"),
        about => about.into(),
    });
    let view = context.view.clone();
    // The point of the pin is in the middle of the picture.
    let pin = |name| {
        let color = c(if name == "map_point" { "windowBgActive" } else { "windowFgActive" });
        icon(name, color, scale)
            .absolute()
            .left(gpui::relative(0.5))
            .top(gpui::relative(0.5))
            .ml(px(-22.))
            .mt(px(-44.))
    };
    base.child(
        div()
            .id(("map", id))
            .relative()
            .w_full()
            .h(px(MAP.1))
            .rounded(px(8.))
            .overflow_hidden()
            .bg(c("windowBgOver"))
            .children(picture.map(|path| {
                img(path).size_full().rounded(px(8.)).object_fit(ObjectFit::Cover)
            }))
            .child(pin("map_point"))
            .child(pin("map_point_inner"))
            .when(context.chosen.is_none(), |el| {
                el.cursor_pointer().on_click(move |_, window, cx| {
                    let _ = view.update(cx, |this, cx| {
                        this.ask(Dialog::Open(address(latitude, longitude)), window, cx)
                    });
                })
            }),
    )
    .child(
        div()
            .mt(px(6.))
            .truncate()
            .font_weight(FontWeight::SEMIBOLD)
            .child(emoji::text(title)),
    )
    // The time stands beside the last line.
    .child(div().mr(px(78.)).truncate().text_color(faint).child(emoji::text(&about)))
}

fn contact_row(
    message: &Message,
    kind: &CardKind,
    out: bool,
    context: &RowContext,
) -> Stateful<Div> {
    let id = message.id as u64;
    let base = div().id(("contact", id)).flex_none();
    let CardKind::Contact { user, name, phone } = kind else { return base };
    let user = *user;
    let faint = c(if out { "mediaOutFg" } else { "mediaInFg" });
    let accent = c(if out { "msgOutServiceFg" } else { "windowActiveTextFg" });
    let free = context.chosen.is_none();
    let button = |key: &'static str, label: &'static str| {
        div()
            .id((key, id))
            .flex_1()
            .h(px(32.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(accent)
            .bg(accent.opacity(0.12))
            .child(label)
            .when(free, |el| el.cursor_pointer().hover(|s| s.opacity(0.8)))
    };
    let mut buttons = Vec::new();
    if user != 0 {
        let (write, show) = (context.view.clone(), context.view.clone());
        buttons.push(button("contact-write", t("lng_contact_send_message")).when(free, |el| {
            el.on_click(move |_, window, cx| {
                let _ = write.update(cx, |this, cx| {
                    this.section_forward();
                    this.write_to(user, window, cx)
                });
            })
        }));
        let add = context.strangers.contains(&user);
        buttons.push(button("contact-show", if add { t("lng_contact_add") } else { t("lng_settings_color_tab_profile") }).when(free, |el| {
            el.on_click(move |_, window, cx| {
                let _ = show.update(cx, |this, cx| match add {
                    true => this.ask_contact(user, window, cx),
                    false => this.open_profile(user, cx),
                });
            })
        }));
    } else if !phone.is_empty() {
        let (view, number) = (context.view.clone(), phone.clone());
        buttons.push(button("contact-copy", t("lng_collectible_phone_copy")).when(free, |el| {
            el.on_click(move |_, _, cx| {
                let _ = view.update(cx, |this, cx| this.copy_text(number.clone(), cx));
            })
        }));
    }
    let about = match (phone.as_str(), user) {
        ("", _) => t("lng_contact_mobile_hidden").to_string(),
        (phone, 0) => say("own_not_on_telegram", &[("phone", &phone)]),
        (phone, _) => phone.to_string(),
    };
    let view = context.view.clone();
    base.child(
        div()
            .id(("contact-person", id))
            .flex()
            .items_center()
            .gap(px(11.))
            .when(free && user != 0, |el| {
                el.cursor_pointer().on_click(move |_, _, cx| {
                    let _ = view.update(cx, |this, cx| this.open_profile(user, cx));
                })
            })
            .child(avatar(user, name, None, 44.))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .truncate()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(emoji::text(name)),
                    )
                    .child(div().truncate().text_color(faint).child(about)),
            ),
    )
    // Room for the time below the buttons
    .child(div().mt(px(9.)).mb(px(18.)).flex().gap(px(8.)).children(buttons))
}

impl Rustgram {
    /// The people on the cards of the open chat who are not contacts yet
    pub fn strangers_shown(&self) -> HashSet<i64> {
        let cards = self.rows.iter().filter_map(|row| match row {
            crate::ui::Row::Message { message, .. } => message.card.as_ref(),
            _ => None,
        });
        let users = cards.filter_map(|card| match card.kind {
            CardKind::Contact { user, .. } => Some(user),
            _ => None,
        });
        users.filter(|id| *id != self.me && self.people.get(id).is_some_and(|person| !person.contact)).collect()
    }

    /// Asks for the picture of a map, once for each place.
    pub fn want_map(&mut self, content: &MessageContent, cx: &mut Context<Self>) {
        let at = match content {
            MessageContent::MessageLocation(m) => &m.location,
            MessageContent::MessageVenue(m) => &m.venue.location,
            _ => return,
        };
        self.want_map_at((at.latitude, at.longitude), cx);
    }

    pub fn want_map_at(&mut self, (latitude, longitude): (f64, f64), cx: &mut Context<Self>) {
        let at = types::Location { latitude, longitude, horizontal_accuracy: 0. };
        let key = key(latitude, longitude);
        let Some(client) = self.td.as_ref().map(|td| td.client) else { return };
        if self.maps.contains_key(&key) {
            return;
        }
        // Zero while the answer is on its way
        std::rc::Rc::make_mut(&mut self.maps).insert(key, 0);
        cx.spawn(async move |this, cx| {
            let (width, height) = (MAP.0 as i32, MAP.1 as i32);
            let answer =
                functions::get_map_thumbnail_file(at, ZOOM, width, height, 2, 0, client).await;
            let _ = this.update(cx, |this, cx| {
                let maps = std::rc::Rc::make_mut(&mut this.maps);
                match answer {
                    Ok(File::File(file)) => {
                        maps.insert(key, file.id);
                        this.fetch(&file, cx);
                    }
                    Err(error) => {
                        eprintln!("TDLib: {} {}", error.code, error.message);
                        // Another message may try again.
                        maps.remove(&key);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// The map in the box where a place is chosen
    pub fn map_preview(&self, (latitude, longitude): (f64, f64)) -> Div {
        let file = self.maps.get(&key(latitude, longitude));
        let picture = file.and_then(|file| self.files.get(file)).cloned();
        div()
            .mt(px(12.))
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .relative()
                    .w_full()
                    .h(px(MAP.1))
                    .rounded(px(8.))
                    .overflow_hidden()
                    .bg(c("windowBgOver"))
                    .children(picture.map(|path| {
                        img(path).size_full().rounded(px(8.)).object_fit(ObjectFit::Cover)
                    }))
                    .child(
                        div()
                            .absolute()
                            .left(gpui::relative(0.5))
                            .ml(px(-7.))
                            .top(px(MAP.1 / 2. - 7.))
                            .size(px(14.))
                            .rounded_full()
                            .border_2()
                            .border_color(gpui::white())
                            .bg(c("windowBgActive")),
                    ),
            )
            .child(
                div()
                    .text_color(c("windowSubTextFg"))
                    .child(format!("{latitude:.5}, {longitude:.5}")),
            )
    }

    pub fn send_place(&mut self, chat: i64, at: (f64, f64), cx: &mut Context<Self>) {
        // Another chat may have been opened by a notification.
        if self.selected != Some(chat) || !self.can_write() {
            return;
        }
        let location =
            types::Location { latitude: at.0, longitude: at.1, horizontal_accuracy: 0. };
        if self.td.is_none() {
            let content = MessageContent::MessageLocation(types::MessageLocation {
                location,
                ..Default::default()
            });
            self.add_demo_message(chat, String::new(), None, card(&content), None);
            cx.notify();
            return;
        }
        let content = InputMessageContent::InputMessageLocation(types::InputMessageLocation {
            location,
            ..Default::default()
        });
        self.post(chat, vec![content], None, cx);
    }

    fn chat_with(&self, user: i64) -> Option<i64> {
        let known = self.chats.iter().find(|chat| {
            chat.peer == user && chat.kind == model::ChatKind::Private && chat.secret.is_none()
        });
        known.map(|chat| chat.id)
    }

    /// The same in a window of its own. A chat that is not there yet is opened
    /// here.
    pub fn write_to_apart(&mut self, user: i64, window: &mut Window, cx: &mut Context<Self>) {
        match self.chat_with(user) {
            Some(id) => self.room_ask_chat(id, window, cx),
            None => self.write_to(user, window, cx),
        }
    }

    /// Opens the chat with a person, which may not exist yet.
    pub fn write_to(&mut self, user: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.write_to_then(user, |_, _, _| {}, window, cx)
    }

    /// The same, and `then` when the chat was opened.
    pub fn write_to_then(
        &mut self,
        user: i64,
        then: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(id) = self.chat_with(user) {
            self.open(id, window, cx);
            return then(self, window, cx);
        }
        let Some(client) = self.td.as_ref().map(|td| td.client) else {
            if let Some(chat) = self.begin_demo_chat(user) {
                self.open(chat, window, cx);
                then(self, window, cx);
            }
            return;
        };
        let way = self.sections.next;
        cx.spawn_in(window, async move |this, cx| {
            let answer = functions::create_private_chat(user, false, client).await;
            let _ = this.update_in(cx, |this, window, cx| match answer {
                // Another account was chosen meanwhile.
                _ if this.client() != Some(client) => {}
                Ok(Chat::Chat(chat)) => {
                    let id = chat.id;
                    if this.chat(id).is_none() {
                        this.on_new_chat(chat, cx);
                    }
                    this.sections.next = way;
                    this.open(id, window, cx);
                    then(this, window, cx);
                }
                Err(error) => {
                    eprintln!("TDLib: {} {}", error.code, error.message);
                    this.notify_user(say("own_could_not_open_the_chat", &[("message", &error.message)]), cx);
                }
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_are_read_from_text_and_links() {
        let red_square = Some((55.7539, 37.6208));
        for text in [
            "55.7539, 37.6208",
            " 55.7539 37.6208 ",
            "55,7539, 37,6208",
            "55.7539;37.6208",
            "geo:55.7539,37.6208",
            "https://www.google.com/maps/@55.7539,37.6208,17z",
            "https://www.google.com/maps/place/X/@1.0,2.0,17z/data=!3d55.7539!4d37.6208",
            "https://maps.google.com/maps?q=55.7539,37.6208&z=16",
            "https://yandex.ru/maps/?ll=37.6208%2C55.7539&z=16",
            "https://yandex.ru/maps/213/?ll=1%2C2&pt=37.6208,55.7539&z=16",
            "https://2gis.ru/moscow/geo/37.6208,55.7539",
            "https://www.openstreetmap.org/#map=17/55.7539/37.6208",
            "https://www.openstreetmap.org/?mlat=55.7539&mlon=37.6208#map=17/1/2",
        ] {
            assert_eq!(read(text), red_square, "{text}");
        }
        for text in ["", "привет", "91, 10", "55.7", "https://maps.app.goo.gl/abc", "https://ya.ru/"] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn a_shared_location_ends() {
        let now = 1_800_000_000;
        assert_eq!(Live::new(0, 0, now), Live::No);
        assert_eq!(Live::new(900, 60, now), Live::Until(now + 60));
        assert_eq!(Live::new(ENDLESS, ENDLESS, now), Live::Always);
        assert_eq!(Live::new(900, 0, now).about(now).unwrap(), "Трансляция завершена");
        assert!(Live::Until(now + 60).about(now).unwrap().starts_with("Обновляется до"));
        assert_eq!(Live::Until(now).about(now).unwrap(), "Трансляция завершена");
    }

    #[test]
    fn numbers_begin_with_a_plus() {
        assert_eq!(phone("1555010"), "+1555010");
        assert_eq!(phone("+1555010"), "+1555010");
        assert_eq!(phone(""), "");
    }

    #[test]
    fn a_place_opens_on_a_map() {
        assert_eq!(address(1.5, -2.25), "https://maps.google.com/maps?q=1.500000,-2.250000&z=16");
        assert_eq!(key(1.500001, -2.25), key(1.5, -2.25));
        assert_ne!(key(1.501, -2.25), key(1.5, -2.25));
    }

    #[test]
    fn a_contact_without_a_name_is_still_shown() {
        let content = MessageContent::MessageContact(types::MessageContact {
            contact: types::Contact { phone_number: "1555010".into(), ..Default::default() },
        });
        let kind = card(&content).unwrap().kind;
        assert!(matches!(&kind, CardKind::Contact { name, .. } if name == "Контакт"));
        assert_eq!(width(&kind), Some(CONTACT));
    }
}
