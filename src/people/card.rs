//! The short card of a profile, over what is open: peer_short_info_box.cpp and
//! prepare_short_info_box.cpp

use crate::{
    kit::{boxes::{Dialog, button}, emoji, lang::t, theme::c},
    people::profile::{BIRTHDAY, NAMES, PERSONAL, Profile},
    settings::account::NOTE,
    telegram::model::ChatKind,
    ui::{Rustgram, list_room, popup, rounded_avatar},
};
use gpui::{
    AnyElement, Context, Div, FontWeight, MouseButton, MouseDownEvent, ObjectFit, Pixels, Point, Stateful, Window, div,
    img, linear_color_stop, linear_gradient, prelude::*, px,
};

/// shortInfoWidth, which is the side of the photo too, and boxRadius
pub const SIDE: f32 = 304.;
const ROUND: f32 = 8.;

pub struct Card {
    pub profile: Profile,
    /// Which of the photos is shown
    at: usize,
    /// Where its menu is open
    pub menu: Option<Point<Pixels>>,
}

/// Where a line of a profile stands on the card, and what it is called there.
/// The others are only on the whole page.
fn place(what: &str) -> Option<(usize, &'static str)> {
    const LINES: [(&str, &str); 7] = [
        ("lng_create_group_link", "lng_info_link_label"),
        ("lng_contact_details_phone", "lng_info_mobile_label"),
        ("lng_bio_placeholder", "lng_info_bio_label"),
        ("own_description", "lng_info_about_label"),
        (NAMES, "lng_info_username_label"),
        (BIRTHDAY, BIRTHDAY),
        (NOTE, "lng_info_notes_label"),
    ];
    if what == t("lng_info_birthday_today_label") {
        return Some((5, t("lng_info_birthday_today_label")));
    }
    LINES.iter().position(|(known, _)| t(known) == what).map(|at| (at, t(LINES[at].1)))
}

impl Rustgram {
    /// PrepareShortInfoBox
    pub fn card_open(&mut self, peer: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.card = Some(Card { profile: self.profile_new(peer, 0), at: 0, menu: None });
        self.ask(Dialog::Card, window, cx);
        self.load_page(peer, true, cx);
        self.card_photos(cx);
        cx.notify();
    }

    /// Loads the photo that is shown and the ones beside it: Preload
    pub fn card_photos(&mut self, cx: &mut Context<Self>) {
        let Some(card) = &self.card else { return };
        let count = card.profile.photos.len();
        if count == 0 {
            return;
        }
        let near = [card.at, (card.at + 1) % count, (card.at + count - 1) % count];
        let files = near.map(|at| card.profile.photos.get(at).map_or(0, |shot| shot.media.file));
        self.want_files(&files, cx);
    }

    /// The photo and the words over it: PeerShortInfoCover
    fn card_cover(&self, card: &Card, cx: &mut Context<Self>) -> Stateful<Div> {
        let peer = card.profile.peer;
        let (name, status, _, small) = self.peer(peer);
        let count = card.profile.photos.len();
        let shot = card.profile.photos.get(card.at);
        let filled = |picture: gpui::Img| {
            picture.absolute().size_full().object_fit(ObjectFit::Cover).rounded_t(px(ROUND)).into_any_element()
        };
        let full = shot.and_then(|shot| self.files.get(&shot.media.file)).cloned();
        let blurred = shot.and_then(|shot| shot.media.preview.clone());
        let photo = match (full, small.filter(|_| card.at == 0), blurred) {
            (Some(path), ..) | (None, Some(path), _) => filled(img(path)),
            (None, None, Some(preview)) => filled(img(preview)),
            _ => rounded_avatar(peer, &name, None, SIDE, ROUND).rounded_b(px(0.)).into_any_element(),
        };
        // kShadowMaxAlpha
        let shade = |angle| {
            let stop = |alpha, at| linear_color_stop(gpui::black().opacity(alpha), at);
            div().absolute().left_0().right_0().bg(linear_gradient(angle, stop(80. / 255., 0.), stop(0., 1.)))
        };
        let words = |bottom: f32| {
            let words = div().absolute().left(px(25.)).right(px(16.)).bottom(px(bottom)).truncate();
            words.text_color(c("groupCallVideoSubTextFg"))
        };
        let bars = (count > 1).then(|| {
            let bar = |at| {
                let bar = div().flex_1().h(px(2.)).rounded_full().bg(c("groupCallVideoTextFg"));
                bar.opacity(if at == card.at { 1. } else { 0.5 }) // kInactiveBarOpacity
            };
            let bars = div().absolute().left(px(8.)).right(px(8.)).top(px(8.)).flex().gap(px(4.)).children((0..count).map(bar));
            div().child(shade(180.).top_0().h(px(18.)).rounded_t(px(ROUND))).child(bars)
        });
        // additionalStatus: whose photo it is, over the name
        let (mine, public) = card.profile.marked;
        let note = match card.at {
            0 if mine => Some("lng_profile_photo_by_you"),
            at if public && at + 1 == count => Some("lng_profile_public_photo"),
            _ => None,
        };
        let name_at = if note.is_some() { 59. } else { 37. };
        div()
            .id("card-cover")
            .relative()
            .flex_none()
            .size(px(SIDE))
            .when(count > 1, |el| el.cursor_pointer())
            .child(photo)
            .children(bars)
            .child(shade(0.).bottom_0().h(px(80.)))
            .child(
                words(name_at)
                    .text_size(px(15.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(c("groupCallVideoTextFg"))
                    .child(emoji::text(&name)),
            )
            .children(note.map(|note| words(36.).child(t(note))))
            .child(words(14.).child(status))
            // A press on the left third goes back, on the rest forward, and round.
            .on_mouse_down(MouseButton::Left, cx.listener(move |this, event: &MouseDownEvent, window, cx| {
                let Some(card) = this.card.as_mut().filter(|_| count > 1) else { return };
                let left = (window.viewport_size().width - px(SIDE)) / 2.;
                let back = event.position.x - left < px(SIDE / 3.);
                card.at = (card.at + if back { count - 1 } else { 1 }) % count;
                this.card_photos(cx);
                cx.notify();
            }))
    }

    fn card_lines(&self, card: &Card, scale: f32, cx: &mut Context<Self>) -> Vec<Stateful<Div>> {
        let profile = &card.profile;
        let mut lines: Vec<(usize, String, &'static str)> = profile
            .lines
            .iter()
            .filter_map(|(value, what)| place(what).map(|(at, label)| (at + 1, value.clone(), label)))
            .collect();
        if let Some(channel) = self.chat(profile.personal).filter(|_| profile.personal != 0) {
            lines.push((0, channel.title.clone(), t(PERSONAL)));
        }
        lines.sort_by_key(|(at, ..)| *at);
        let line = |(at, value, label): (usize, String, &'static str)| {
            let said = matches!(at, 3 | 4);
            let link = matches!(at, 0 | 1 | 5);
            let words = match said {
                true => self.profile_said((profile.peer, &profile.about), &value, scale, cx),
                false => div().child(emoji::text(&value)),
            };
            let personal = profile.personal;
            div()
                .id(("card-line", at))
                // shortInfoLabeledPadding
                .px(px(24.))
                .pt(px(16.))
                .child(words.when(link, |el| el.text_color(c("windowActiveTextFg"))))
                .child(div().mt(px(3.)).text_color(c("windowSubTextFg")).child(label))
                .when(!said, |el| {
                    el.cursor_pointer().on_click(cx.listener(move |this, _, window, cx| match at {
                        0 => this.card_leave(personal, window, cx),
                        _ => this.copy_field(value.clone(), cx),
                    }))
                })
        };
        lines.into_iter().map(line).collect()
    }

    pub fn card_box(&self, scale: f32, cx: &mut Context<Self>) -> Div {
        let Some(card) = &self.card else { return div() };
        let lines = self.card_lines(card, scale, cx);
        let gap = (!lines.is_empty()).then(|| div().h(px(8.)));
        // The buttons are under it in a low window too.
        let page = div()
            .id("card-page")
            .max_h(px(list_room(64., f32::MAX)))
            .overflow_y_scroll()
            .child(self.card_cover(card, cx))
            .children(lines)
            .children(gap)
            .on_mouse_down(MouseButton::Right, cx.listener(|this, event: &MouseDownEvent, _, cx| {
                if let Some(card) = &mut this.card {
                    card.menu = Some(event.position);
                }
                cx.notify();
            }));
        div().child(page)
    }

    /// The button at the left: to write to the person, or to look at the group or the channel
    pub fn card_button(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let peer = self.card.as_ref()?.profile.peer;
        let words = match self.chat(peer).map(|chat| chat.kind) {
            _ if peer == self.me => return None,
            Some(ChatKind::Group) => "lng_view_button_group",
            Some(ChatKind::Channel) => "lng_profile_view_channel",
            _ => "lng_profile_send_message",
        };
        let button = button("card-open", t(words), "lightButtonFg");
        Some(button.on_click(cx.listener(move |this, _, window, cx| this.card_leave(peer, window, cx))))
    }

    /// The chat opens, and nothing lies over it any more.
    fn card_leave(&mut self, peer: i64, window: &mut Window, cx: &mut Context<Self>) {
        self.close_boxes(window, cx);
        self.close_story(window, cx);
        self.open_peer(peer, window, cx);
    }

    /// Closes the menu. False if it was not open.
    pub fn card_menu_shut(&mut self) -> bool {
        self.card.as_mut().is_some_and(|card| card.menu.take().is_some())
    }

    pub fn card_menu(&self, scale: f32, cx: &mut Context<Self>) -> Option<AnyElement> {
        let card = self.card.as_ref().filter(|_| matches!(self.dialog, Some(Dialog::Card)))?;
        let (at, peer) = (card.menu?, card.profile.peer);
        self.chat(peer)?;
        let words = t("lng_context_new_window");
        let item = crate::ui::menu_item("card-window", "menu_new_window", words, scale);
        let item = item.on_click(cx.listener(move |this, _, window, cx| {
            this.card_menu_shut();
            this.room_ask_chat(peer, window, cx);
            cx.notify();
        }));
        Some(popup(at, vec![item], cx.listener(|this, _, _, cx| {
            this.card_menu_shut();
            cx.notify();
        })))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_lines_of_a_card_stand_in_their_order() {
        let of = |key: &'static str| place(t(key)).map(|(at, _)| at);
        let order = ["lng_create_group_link", "lng_contact_details_phone", "lng_bio_placeholder", NAMES, BIRTHDAY, NOTE];
        let places: Vec<_> = order.iter().map(|key| of(key).unwrap()).collect();
        assert!(places.is_sorted_by(|a, b| a < b), "{places:?}");
        // The hours of a shop are only on the whole page.
        assert_eq!(place("09:00 – 18:00"), None);
        assert_eq!(place(t("lng_info_birthday_today_label")).map(|(at, _)| at), of(BIRTHDAY));
    }
}
