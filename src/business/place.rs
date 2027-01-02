//! Where a company is: settings_location.cpp

use super::{Draft, Form, pick};
use crate::{
    kit::{field::field, input::TextInput, lang::{say, t}},
    messages::places,
    settings::window::{gap, note, toggle},
    ui::Rustgram,
};
use gpui::{AnyElement, Context, div, prelude::*, px};
use tdlib_rs::types;

/// TDLib takes an address of so many characters.
const LONGEST: usize = 96;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Place {
    pub address: String,
    /// Whether it is on the map too, and what was typed for that
    pub mapped: bool,
    pub typed: String,
}

impl Place {
    pub fn read(from: Option<&types::BusinessLocation>) -> Self {
        let Some(from) = from else { return Self::default() };
        let point = from.location.as_ref();
        Self {
            address: from.address.clone(),
            mapped: point.is_some(),
            typed: point.map(|at| format!("{}, {}", at.latitude, at.longitude)).unwrap_or_default(),
        }
    }

    /// What is chosen here on top of what was changed on another device since `first`
    pub fn joined(&self, first: &Self, other: &Self) -> Self {
        Self {
            address: pick(&self.address, &first.address, &other.address),
            mapped: pick(&self.mapped, &first.mapped, &other.mapped),
            typed: pick(&self.typed, &first.typed, &other.typed),
        }
    }

    fn point(&self) -> Option<(f64, f64)> {
        places::read(&self.typed).filter(|_| self.mapped)
    }

    /// Without an address there is no place at all: Location::save
    pub fn wire(&self) -> Option<types::BusinessLocation> {
        let address = self.address.trim();
        let at = |(latitude, longitude)| types::Location { latitude, longitude, horizontal_accuracy: 0. };
        (!address.is_empty()).then(|| types::BusinessLocation { location: self.point().map(at), address: address.into() })
    }

    /// Why this cannot be saved as it stands. What was chosen is never left
    /// out without a word.
    pub fn wrong(&self) -> Option<String> {
        let long = self.address.trim().chars().count();
        match (long, self.mapped) {
            (0, true) => Some(t("own_business_address_needed").into()),
            (1.., true) if self.point().is_none() => Some(t("own_no_coordinates_are_found").into()),
            _ if long > LONGEST => Some(say("own_business_too_long", &[("count", &LONGEST)])),
            _ => None,
        }
    }
}

impl Rustgram {
    pub fn business_place_page(&self, draft: &Draft, place: &Place, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let mapped = place.mapped;
        let [address, typed] = draft.fields.as_slice() else { return Vec::new() };
        let input = |input: &gpui::Entity<TextInput>, wrong| div().px(px(20.)).pb(px(8.)).child(field(input).wrong(wrong));
        let long = place.address.trim().chars().count() > LONGEST;
        let mut rows = vec![
            note(t("lng_location_about")).pt(px(14.)).into_any_element(),
            input(address, long).into_any_element(),
            gap().into_any_element(),
            toggle("business-map", t("lng_location_set_map"), mapped)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.business_edit(cx, |form| {
                        if let Form::Place(place) = form {
                            place.mapped = !mapped;
                        }
                    });
                    this.business_want_map(cx);
                }))
                .into_any_element(),
        ];
        if mapped {
            // ponytail: no map to point at, as Telegram Desktop has one from a
            // mini app of its own; coordinates and links to maps do.
            let at = place.point();
            rows.push(input(typed, at.is_none() && !place.typed.trim().is_empty()).into_any_element());
            rows.push(note(t("own_paste_coordinates_or_a")).into_any_element());
            rows.extend(at.map(|at| div().px(px(22.)).pb(px(12.)).child(self.map_preview(at)).into_any_element()));
        }
        rows
    }

    /// The picture of the map for what is typed
    pub fn business_want_map(&mut self, cx: &mut Context<Self>) {
        if let Some(Draft { now: Form::Place(place), .. }) = &self.business.draft
            && let Some(at) = place.point()
        {
            self.want_map_at(at, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_is_sent_only_as_a_whole() {
        let mut place = Place { address: "  12 Example Street ".into(), ..Place::default() };
        let sent = place.wire().unwrap();
        assert_eq!((sent.address.as_str(), &sent.location), ("12 Example Street", &None));
        // A point that cannot be read keeps the whole place from being sent.
        (place.mapped, place.typed) = (true, "somewhere".into());
        assert!(place.wrong().is_some());
        place.typed = "52.5, 13.4".into();
        assert!(place.wrong().is_none());
        let sent = place.wire().unwrap();
        assert_eq!(sent.location.as_ref().map(|at| (at.latitude, at.longitude)), Some((52.5, 13.4)));
        assert_eq!(Place::read(Some(&sent)).wire(), Some(sent));
        // The point is switched off, and what was typed stays in the field.
        place.mapped = false;
        assert_eq!(place.wire().unwrap().location, None);
        // No address is no place; on the map it needs one.
        place.address = " ".into();
        assert!(place.wire().is_none() && place.wrong().is_none());
        place.mapped = true;
        assert!(place.wrong().is_some());
        let long = Place { address: "a".repeat(LONGEST + 1), ..Place::default() };
        assert!(long.wrong().is_some());
    }
}
