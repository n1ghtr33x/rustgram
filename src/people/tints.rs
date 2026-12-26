//! The colour behind the photo in a profile, which people choose for themselves.

use crate::{kit::theme::c, ui::Rustgram};
use gpui::{
    Background, Context, Div, Hsla, Window, div, linear_color_stop, linear_gradient, prelude::*,
    px, rgb,
};
use std::{collections::BTreeMap, sync::RwLock};
use tdlib_rs::{functions, types};

/// From the top to the bottom
type Tint = (Hsla, Hsla);

/// The colours Telegram offers, each for the day and for the night, and who has which
static TINTS: RwLock<BTreeMap<i32, [Tint; 2]>> = RwLock::new(BTreeMap::new());
static WORN: RwLock<BTreeMap<i64, i32>> = RwLock::new(BTreeMap::new());

fn read(colors: &[i32]) -> Option<Tint> {
    let color = |value: i32| Hsla::from(rgb(value as u32 & 0xff_ff_ff));
    Some((color(*colors.first()?), color(*colors.last()?)))
}

/// Of the day and of the night: light_theme_colors and dark_theme_colors
fn both(color: &types::ProfileAccentColor) -> Option<[Tint; 2]> {
    let read = |colors: &types::ProfileAccentColors| read(&colors.background_colors);
    Some([read(&color.light_theme_colors)?, read(&color.dark_theme_colors)?])
}

pub fn learn(colors: &[types::ProfileAccentColor]) {
    let known = colors.iter().filter_map(|color| Some((color.id, both(color)?)));
    *TINTS.write().unwrap() = known.collect();
}

/// Whether the theme is one of the night. A test of `kit/theme.rs` holds
/// `Theme::is_dark` to this.
fn night() -> bool {
    c("windowBg").l < 0.5
}

/// Notes the colour of a person or chat; a negative one means none.
pub fn wear(id: i64, color: i32) {
    let mut worn = WORN.write().unwrap();
    if color < 0 {
        worn.remove(&id);
    } else {
        worn.insert(id, color);
    }
}

fn worn(id: i64) -> Option<i32> {
    WORN.read().unwrap().get(&id).copied()
}

fn fill((from, to): Tint) -> Background {
    linear_gradient(180., linear_color_stop(from, 0.), linear_color_stop(to, 1.))
}

/// What is drawn behind the photo, if a colour was chosen
pub fn behind(id: i64) -> Option<Background> {
    TINTS.read().unwrap().get(&worn(id)?).map(|tint| fill(tint[night() as usize]))
}

pub fn make_up(friend: i64) {
    let pairs = [
        (0, [(0xba5650, 0xc27c3e), (0x8a4a3c, 0xb0644a)]),
        (1, [(0xb48b3d, 0xa9a133), (0x6b5a2e, 0x94803f)]),
        (2, [(0x49a355, 0x3f8644), (0x3f6b45, 0x5a8f5c)]),
        (3, [(0x9f55a6, 0xd45393), (0x6a4470, 0x8f5f94)]),
    ];
    let known = pairs.map(|(id, tints)| (id, tints.map(|(from, to)| (rgb(from).into(), rgb(to).into()))));
    *TINTS.write().unwrap() = known.into_iter().collect();
    wear(friend, 2);
}

impl Rustgram {
    /// The colours to choose from, in the box about the colour of the name
    pub fn tints_part(&self, cx: &mut Context<Self>) -> Option<Div> {
        let night = self.layout.themes.theme().is_dark() as usize;
        let tints: Vec<_> = TINTS.read().unwrap().iter().map(|(id, tint)| (*id, tint[night])).collect();
        if tints.is_empty() {
            return None;
        }
        let now = worn(self.me).unwrap_or(-1);
        let circle = |id: i32, tint: Option<Tint>, cx: &mut Context<Self>| {
            let inside = div().size_full().rounded_full().flex().items_center().justify_center();
            div()
                .id(("tint", (id + 1) as usize))
                .size(px(34.))
                .rounded_full()
                .p(px(3.))
                .border_2()
                .border_color(c(if now == id { "windowBgActive" } else { "boxBg" }))
                .cursor_pointer()
                .child(match tint {
                    Some(tint) => inside.bg(fill(tint)),
                    None => inside.bg(c("windowBgOver")).child("—"),
                })
                .on_click(cx.listener(move |this, _, window, cx| this.put_tint(id, window, cx)))
        };
        let mut circles = vec![circle(-1, None, cx)];
        circles.extend(tints.into_iter().map(|(id, tint)| circle(id, Some(tint), cx)));
        let note = "Цвет профиля за вашей фотографией. Менять его можно только с Telegram Premium.";
        Some(
            div()
                .mt(px(20.))
                .child(note)
                .child(div().mt(px(12.)).flex().flex_wrap().gap(px(5.)).children(circles)),
        )
    }

    fn put_tint(&mut self, id: i32, window: &mut Window, cx: &mut Context<Self>) {
        self.close_dialog(window, cx);
        let Some(client) = self.client() else {
            wear(self.me, id);
            return cx.notify();
        };
        // The new colour comes back with an update.
        let request = functions::set_profile_accent_color(id, self.own_backdrop, client);
        self.attempt("Не удалось изменить цвет профиля", cx, request);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_colour_fills_the_whole_place() {
        assert_eq!(read(&[]), None);
        let (from, to) = read(&[0x12_34_56]).unwrap();
        assert_eq!(from, to);
        let (from, to) = read(&[0x12_34_56, 0xff_ff_ff]).unwrap();
        assert_ne!(from, to);
    }

    #[test]
    fn the_day_has_its_own_colours() {
        let colors = |color: i32| types::ProfileAccentColors {
            palette_colors: vec![],
            background_colors: vec![color],
            story_colors: vec![],
        };
        let offered = types::ProfileAccentColor {
            id: 9_001,
            light_theme_colors: colors(0xeeeeee),
            dark_theme_colors: colors(0x222222),
            min_supergroup_chat_boost_level: 0,
            min_channel_chat_boost_level: 0,
        };
        let [day, night] = both(&offered).unwrap().map(|(top, _)| top.l);
        assert!(day > 0.9 && night < 0.2);
        let nothing = types::ProfileAccentColor { dark_theme_colors: colors(0).clone(), light_theme_colors: types::ProfileAccentColors { background_colors: vec![], ..colors(0) }, ..offered };
        assert_eq!(both(&nothing), None);
    }

    #[test]
    fn colours_can_be_taken_off() {
        let id = -77_001;
        wear(id, 5);
        assert_eq!(worn(id), Some(5));
        wear(id, -1);
        assert_eq!(worn(id), None);
    }
}
